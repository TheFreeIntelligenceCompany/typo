//! Serialize the Pi session forest iteratively, including labels from sibling branches.
use crate::session::{parse_signed_timestamp, resolved_labels};
use json::JsonValue as Value;
use std::{
    collections::HashMap,
    io::{self, Write},
};

pub struct Forest {
    pub children: Vec<Vec<usize>>,
    pub roots: Vec<usize>,
}
pub fn forest(entries: &[Value]) -> Forest {
    let ids: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(i, entry)| (entry.has_key("id").then(|| entry["id"].dump()), i))
        .collect();
    let mut children = vec![Vec::new(); entries.len()];
    let mut roots = Vec::new();
    for entry in entries {
        let id = entry.has_key("id").then(|| entry["id"].dump());
        let node = ids[&id];
        // A repeated id means its latest record. An earlier one that disagrees
        // about the parent would let a walk from a root go round for ever.
        if entries[node]["parentId"] != entry["parentId"] {
            continue;
        }
        let parent = entry.has_key("parentId").then(|| entry["parentId"].dump());
        if entry["parentId"].is_null() || parent == id {
            roots.push(node);
        } else if let Some(&parent_index) = ids.get(&parent) {
            children[parent_index].push(node);
        } else {
            roots.push(node);
        }
    }
    for siblings in children.iter_mut().filter(|c| c.len() > 1) {
        siblings.sort_by_cached_key(|&i| {
            entries[i]["timestamp"]
                .as_str()
                .and_then(parse_signed_timestamp)
        });
    }

    Forest { children, roots }
}

pub fn write(entries: &[Value], out: &mut impl Write) -> io::Result<()> {
    let Forest { children, roots } = forest(entries);
    let labels = resolved_labels(entries);
    let mut numeric_labels = HashMap::new();
    for entry in entries.iter().filter(|entry| entry["type"] == "label") {
        let target = &entry["targetId"];
        if target.as_f64().is_none() {
            continue;
        }
        let key = target.dump();
        if entry["label"]
            .as_str()
            .is_some_and(|label| !label.is_empty())
        {
            numeric_labels.insert(key, entry);
        } else {
            numeric_labels.remove(&key);
        }
    }
    out.write_all(b"[")?;
    let mut stack = vec![roots.iter().enumerate()];
    while let Some(siblings) = stack.last_mut() {
        let Some((ordinal, &i)) = siblings.next() else {
            stack.pop();
            if !stack.is_empty() {
                out.write_all(b"]}")?;
            }
            continue;
        };
        if ordinal > 0 {
            out.write_all(b",")?;
        }
        let entry = &entries[i];
        out.write_all(br#"{"entry":"#)?;
        entry.write(out)?;
        let label = entry["id"]
            .as_str()
            .and_then(|id| {
                let label = &labels[id];
                label.is_object().then_some(label)
            })
            .or_else(|| {
                entry["id"]
                    .as_f64()
                    .and_then(|_| numeric_labels.get(&entry["id"].dump()).copied())
            });
        if let Some(label) = label {
            out.write_all(br#","label":"#)?;
            label["label"].write(out)?;
            if label.has_key("timestamp") {
                out.write_all(br#","labelTimestamp":"#)?;
                label["timestamp"].write(out)?;
            }
        }
        out.write_all(br#","children":["#)?;
        stack.push(children[i].iter().enumerate());
    }
    out.write_all(b"]")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_repeated_entry_id_cannot_make_the_tree_loop() {
        let entry = |id: &str, parent: json::JsonValue| json::object! {id:id, parentId:parent};
        let entries = [
            entry("a", json::Null),
            entry("b", "a".into()),
            entry("a", "b".into()),
            entry("z", json::Null),
        ];
        let forest = super::forest(&entries);
        let mut seen = std::collections::HashSet::new();
        let mut open = forest.roots.clone();
        while let Some(node) = open.pop() {
            assert!(seen.insert(node), "node {node} reached twice");
            open.extend(&forest.children[node]);
        }
    }

    use super::*;
    use json::object;

    #[test]
    fn duplicate_tree_nodes_reference_the_latest_entry() {
        let entries = [
            object! {id:"duplicate",parentId:Value::Null,value:"first"},
            object! {id:"duplicate",parentId:Value::Null,value:"second"},
            object! {id:"child",parentId:"duplicate"},
        ];
        let forest = forest(&entries);
        assert_eq!(forest.roots, vec![1, 1]);
        assert_eq!(forest.children[1], vec![2]);
        let mut output = Vec::new();
        write(&entries, &mut output).unwrap();
        let result = json::parse(std::str::from_utf8(&output).unwrap()).unwrap();
        for node in result.members() {
            assert_eq!(node["entry"]["value"], "second");
            assert_eq!(node["children"][0]["entry"]["id"], "child");
        }
    }

    #[test]
    fn numeric_parent_ids_are_distinct_from_string_ids() {
        let entries = [
            object! {id:42,parentId:Value::Null},
            object! {id:"42",parentId:Value::Null},
            object! {id:"numeric-child",parentId:42},
            object! {id:"string-child",parentId:"42"},
            object! {id:0,parentId:Value::Null},
            object! {id:"zero-child",parentId:0},
        ];
        let forest = forest(&entries);
        assert_eq!(forest.roots, vec![0, 1, 4]);
        assert_eq!(forest.children[0], vec![2]);
        assert_eq!(forest.children[1], vec![3]);
        assert_eq!(forest.children[4], vec![5]);
    }

    #[test]
    fn numeric_labels_are_distinct_from_string_labels() {
        let entries = [
            object! {type:"message",id:42,parentId:Value::Null},
            object! {type:"message",id:"42",parentId:42},
            object! {type:"label",id:"label",parentId:"42",targetId:42,label:"numeric"},
        ];
        let mut output = Vec::new();
        write(&entries, &mut output).unwrap();
        let result = json::parse(std::str::from_utf8(&output).unwrap()).unwrap();
        assert_eq!(result[0]["label"], "numeric");
        assert!(!result[0]["children"][0].has_key("label"));
    }

    #[test]
    fn sorts_siblings_by_signed_timestamp_across_the_unix_epoch() {
        let entries = [
            object! {id:"root",parentId:Value::Null},
            object! {id:"before-epoch",parentId:"root",timestamp:"1969-12-31T23:30:00.000Z"},
            object! {id:"oldest",parentId:"root",timestamp:"1960-01-01T00:00:00.000Z"},
            object! {id:"offset",parentId:"root",timestamp:"1970-01-01T00:00:00+01:00"},
            object! {id:"epoch",parentId:"root",timestamp:"1970-01-01T00:00:00.000Z"},
        ];
        let sorted = forest(&entries);
        assert_eq!(sorted.roots, vec![0]);
        assert_eq!(sorted.children[0], vec![2, 3, 1, 4]);
    }

    #[test]
    fn serializes_deep_history_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let mut entries = Vec::new();
                let mut parent = Value::Null;
                for i in 0..20_000 {
                    let id = Value::from(i.to_string());
                    entries.push(object! {"type":"custom",id:id.clone(),parentId:parent});
                    parent = id;
                }
                let mut bytes = Vec::new();
                write(&entries, &mut bytes).unwrap();
                let text = String::from_utf8(bytes).unwrap();
                assert_eq!(text.matches(r#""children":["#).count(), entries.len());
                assert!(text.ends_with(&format!("{}]", "]}".repeat(entries.len()))));
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
