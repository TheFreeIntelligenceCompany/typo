//! Pi 1.0 tool-call ID conversion and repair for provider request histories.
use json::{JsonValue as Value, object};
use std::{borrow::Cow, collections::HashMap};

fn base36(mut value: u32) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit(value % 36, 36).unwrap());
        value /= 36;
        if value == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

// Matches Pi's shortHash, including JavaScript's UTF-16 code units and 32-bit arithmetic.
pub(super) fn short_hash(id: &str) -> String {
    let mut first = 0xdeadbeef_u32;
    let mut second = 0x41c6ce57_u32;
    for unit in id.encode_utf16().map(u32::from) {
        first = (first ^ unit).wrapping_mul(2654435761);
        second = (second ^ unit).wrapping_mul(1597334677);
    }
    let mix = |a: u32, b: u32| {
        (a ^ (a >> 16)).wrapping_mul(2246822507) ^ (b ^ (b >> 13)).wrapping_mul(3266489909)
    };
    first = mix(first, second);
    second = mix(second, first);
    format!("{}{}", base36(second), base36(first))
}

fn safe_chars(id: &str) -> impl Iterator<Item = char> + '_ {
    id.encode_utf16().map(|unit| match u8::try_from(unit) {
        Ok(b) if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') => char::from(b),
        _ => '_',
    })
}

fn normalize(id: &str, model: &Value, source: &Value) -> String {
    if crate::responses::uses_api(model) {
        let part = |s: &str| {
            safe_chars(s)
                .take(64)
                .collect::<String>()
                .trim_end_matches('_')
                .to_owned()
        };
        if matches!(
            model["provider"].as_str(),
            Some("openai" | "openai-codex" | "opencode" | "azure-openai-responses")
        ) && let Some((call, item)) = id.split_once('|')
        {
            let item = if source["api"] != model["api"] || source["provider"] != model["provider"] {
                format!("fc_{}", short_hash(item))
            } else if !item.starts_with("fc_") {
                part(&format!("fc_{item}"))
            } else {
                part(item)
            };
            return format!("{}|{item}", part(call));
        }
        return part(id);
    }
    if crate::google::uses_api(model)
        && !crate::google::requires_id(model["id"].as_str().unwrap_or(""))
    {
        return id.to_owned();
    }
    if matches!(
        model["api"].as_str(),
        Some(
            "anthropic-messages"
                | "bedrock-converse-stream"
                | "google-generative-ai"
                | "google-vertex"
        )
    ) {
        return safe_chars(id).take(64).collect();
    }
    if let Some((call, item)) = id.split_once('|') {
        let call: String = safe_chars(call).take(41).collect();
        let item: String = safe_chars(item).take(41).collect();
        let combined = if item.is_empty() {
            call.clone()
        } else {
            format!("{call}_{item}")
        };
        if combined.len() <= 40 {
            return combined;
        }
        let hash: String = short_hash(id).chars().take(8).collect();
        return format!("{}_{}", &call[..call.len().min(39 - hash.len())], hash);
    }
    if model["provider"] == "openai" {
        return String::from_utf16_lossy(&id.encode_utf16().take(40).collect::<Vec<_>>());
    }
    id.to_owned()
}

#[derive(Default)]
struct Pending<'a> {
    active: bool,
    calls: Vec<(String, &'a Value)>,
    held_system: Vec<Value>,
}

impl Pending<'_> {
    fn close(&mut self, output: &mut Vec<Value>) {
        for (id, name) in self.calls.drain(..) {
            output.push(object! {role:"tool",tool_call_id:id,name:name.clone(),content:"No result provided",is_error:true});
        }
        self.active = false;
        output.append(&mut self.held_system);
    }
}

pub fn prepare<'a>(history: &'a Value, model: &Value) -> Cow<'a, Value> {
    if !history.members().any(|m| !m["tool_calls"].is_empty()) {
        return Cow::Borrowed(history);
    }

    let mut mapped = HashMap::new();
    let mut mistral_ids = HashMap::new();
    let mut pending = Pending::default();
    let mut output = Vec::with_capacity(history.len());
    for message in history.members() {
        let mut wire = message.clone();
        match message["role"].as_str() {
            Some("assistant") => {
                pending.close(&mut output);
                pending.active = !message["tool_calls"].is_empty();
                let source = &message["_sourceBlocks"];
                let same = source["provider"] == model["provider"]
                    && source["model"] == model["id"]
                    && source["api"] == model["api"];
                for (index, call) in message["tool_calls"].members().enumerate() {
                    let Some(id) = call["id"].as_str() else {
                        continue;
                    };
                    let new_id = if same {
                        id.to_owned()
                    } else if model["api"] == "mistral-conversations" {
                        let mut attempt = 0;
                        loop {
                            let candidate = crate::mistral::call_id(id, attempt);
                            if mistral_ids.get(&candidate).is_none_or(|owner| *owner == id) {
                                mistral_ids.insert(candidate.clone(), id);
                                break candidate;
                            }
                            attempt += 1;
                        }
                    } else {
                        normalize(id, model, source)
                    };
                    if new_id != id {
                        wire["tool_calls"][index]["id"] = new_id.clone().into();
                        mapped.insert(id, new_id.clone());
                    }
                    pending.calls.push((new_id, &call["function"]["name"]));
                }
                if wire["_sourceBlocks"]["blocks"].is_array() && !same {
                    for block in wire["_sourceBlocks"]["blocks"].members_mut() {
                        if block["type"] == "toolCall"
                            && let Some(id) = block["id"].as_str().and_then(|s| mapped.get(s))
                        {
                            block["id"] = id.clone().into();
                        }
                    }
                }
            }
            Some("tool") => {
                if let Some(id) = wire["tool_call_id"].as_str().and_then(|s| mapped.get(s)) {
                    wire["tool_call_id"] = id.clone().into();
                }
                pending
                    .calls
                    .retain(|(id, _)| wire["tool_call_id"] != id.as_str());
            }
            Some("system") if pending.active => {
                pending.held_system.push(wire);
                continue;
            }
            Some("user") => pending.close(&mut output),
            _ => {}
        }
        output.push(wire);
    }
    pending.close(&mut output);
    Cow::Owned(output.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_model_ids_survive_and_system_updates_follow_all_results() {
        let model = object! {id:"m",api:"anthropic-messages",provider:"test"};
        let source = object! {model:"m",api:"anthropic-messages",provider:"test"};
        let id = "some/😀|call";
        let history = json::array![
            object! {role:"assistant",_sourceBlocks:source.clone(),tool_calls:json::array![object!{
            id:id,function:object!{name:"read"}}]},
            object! {role:"system",content:"updated instructions"},
            object! {role:"tool",tool_call_id:id,content:"answer"},
            object! {role:"user",content:"continue"}
        ];
        let same = prepare(&history, &model);
        assert_eq!(same[0]["tool_calls"][0]["id"], id);
        assert_eq!(same[1]["tool_call_id"], id);
        assert_eq!(same[2]["content"], "updated instructions");
        assert_eq!(same.len(), history.len());
        let mut other = model;
        other["id"] = "other".into();
        let cross = prepare(&history, &other);
        assert_eq!(cross[0]["tool_calls"][0]["id"], "some____call");
        assert_eq!(cross[1]["tool_call_id"], "some____call");
        assert_eq!(cross.len(), history.len());
    }
}
