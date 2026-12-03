use json::{JsonValue as Value, object};
use regex_lite::Regex;
use std::{collections::HashMap, sync::LazyLock};

pub(super) const NAME: &str = "tool_search";
pub(super) fn definition() -> Value {
    let description = "# Tool discovery\n\nSearches over deferred tool metadata with BM25 and exposes matching tools for the next model call.\n\nSome of the tools, such as tools of MCP servers, may not have been provided to you upfront, and you should use this tool (`tool_search`) to search for the required tools. For MCP tool discovery, always use `tool_search`.";
    object! {"type":"function",function:{name:NAME,description:description,parameters:{"type":"object",properties:{query:{"type":"string",description:"Search query for deferred tools."},limit:{"type":"number",description:"Maximum number of tools to return. Defaults to 8."}},required:["query"]}}}
}

fn terms(input: &str) -> Vec<String> {
    static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new("([a-z0-9])([A-Z])").unwrap());
    static ACRONYM: LazyLock<Regex> = LazyLock::new(|| Regex::new("([A-Z]+)([A-Z][a-z])").unwrap());
    let spaced = CAMEL.replace_all(input, "$1 $2");
    let spaced = ACRONYM.replace_all(&spaced, "$1 $2").to_ascii_lowercase();
    spaced
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| {
            !matches!(
                *s,
                "" | "a"
                    | "an"
                    | "and"
                    | "are"
                    | "as"
                    | "at"
                    | "be"
                    | "by"
                    | "for"
                    | "from"
                    | "in"
                    | "is"
                    | "it"
                    | "of"
                    | "on"
                    | "or"
                    | "that"
                    | "the"
                    | "this"
                    | "to"
                    | "with"
            )
        })
        .map(|s| {
            if s.len() > 4 && s.ends_with("ies") {
                return format!("{}y", &s[..s.len() - 3]);
            }
            if s.len() > 4
                && ["ches", "shes", "sses", "xes", "zes"]
                    .iter()
                    .any(|suffix| s.ends_with(suffix))
            {
                return s[..s.len() - 2].to_owned();
            }
            if s.len() > 3 && s.ends_with('s') && !s.ends_with("ss") {
                return s[..s.len() - 1].to_owned();
            }
            s.to_owned()
        })
        .collect()
}

fn schema_text<'a>(value: &'a Value, parts: &mut Vec<&'a str>) {
    if !value.is_object() {
        return;
    }
    if let Some(desc) = value["description"].as_str() {
        parts.push(desc);
    }
    for (key, property) in value["properties"].entries() {
        parts.push(key);
        schema_text(property, parts);
    }
    schema_text(&value["items"], parts);
    for key in ["anyOf", "oneOf", "allOf"] {
        for variant in value[key].members() {
            schema_text(variant, parts);
        }
    }
}

pub(crate) struct Document {
    counts: HashMap<String, usize>,
    length: usize,
}
impl Document {
    pub fn new(function: &Value, namespace: &str, description: &str, instructions: &str) -> Self {
        let name = function["name"].as_str().unwrap_or("");
        let mut parts = vec![
            name,
            name,
            function["description"].as_str().unwrap_or(""),
            namespace,
            description,
            instructions,
        ];
        schema_text(&function["parameters"], &mut parts);
        let words = terms(&parts.join(" "));
        let length = words.len();
        let mut counts = HashMap::new();
        for w in words {
            *counts.entry(w).or_default() += 1;
        }
        Self { counts, length }
    }
}

// Okapi BM25, with Pi's k1=1.2, b=0.75 and registration-order tie break.
pub(crate) fn rank(query: &str, docs: &[&Document], limit: usize) -> Vec<usize> {
    if docs.is_empty() {
        return Vec::new();
    }
    let mut query = terms(query);
    query.sort();
    query.dedup();
    let n = docs.len() as f64;
    let average = (docs.iter().map(|d| d.length).sum::<usize>() as f64 / n).max(f64::MIN_POSITIVE);
    let mut scores = vec![0.; docs.len()];
    for word in query {
        let df = docs.iter().filter(|d| d.counts.contains_key(&word)).count() as f64;
        let idf = (1. + (n - df + 0.5) / (df + 0.5)).ln();
        for (i, doc) in docs.iter().enumerate() {
            if let Some(&count) = doc.counts.get(&word) {
                let norm = 1.2 * (0.25 + 0.75 * doc.length as f64 / average);
                scores[i] += idf * (count as f64 * 2.2) / (count as f64 + norm);
            }
        }
    }
    let mut order: Vec<_> = (0..docs.len()).filter(|&i| scores[i] > 0.).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    order.truncate(limit);
    order
}

pub(super) fn servers_section(servers: &mut [(String, String, &str)]) -> String {
    if servers.is_empty() {
        return String::new();
    }
    servers.sort_by(|a, b| a.0.cmp(&b.0));
    let mut intro = String::from("MCP servers you can use. Their tools are not loaded up front.");
    if servers.iter().any(|s| s.2 == "codemode") {
        intro.push_str(" Call the tools of `codemode` servers from codemode scripts.");
    }
    if servers.iter().any(|s| s.2 == "tool_search") {
        intro.push_str(" Load the tools of `tool_search` servers with `tool_search`.");
    }
    let heads: Vec<_> = servers
        .iter()
        .map(|(name, _, reach)| format!("- {name} ({reach})"))
        .collect();
    let mut kept = heads.len();
    let mut size = intro.len() + heads.iter().map(|line| 1 + line.len()).sum::<usize>();
    let mut omitted = String::new();
    while size + omitted.chars().count() > 4096 && kept > 0 {
        kept -= 1;
        size -= 1 + heads[kept].len();
        let count = heads.len() - kept;
        omitted = format!(
            "\n- … {count} more server{}; find their tools with searchTools()",
            if count == 1 { "" } else { "s" }
        );
    }
    let budget = if kept == 0 {
        0
    } else {
        ((4096 - size - omitted.chars().count()) / kept)
            .saturating_sub(2)
            .min(250)
    };
    let mut result = intro;
    for (head, (_, desc, _)) in heads.iter().zip(servers.iter()).take(kept) {
        result.push('\n');
        result.push_str(head);
        if budget > 1 && !desc.is_empty() {
            result.push_str(": ");
            if desc.chars().count() <= budget {
                result.push_str(desc);
            } else {
                result.push_str(desc.chars().take(budget - 1).collect::<String>().trim_end());
                result.push('…');
            }
        }
    }
    result.push_str(&omitted);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upstream_relevance_and_schema_cases() {
        let functions = [
            object! {name:"mcp__github__list_issues",description:"List issues in a repository.",parameters:{properties:{state:{description:"open or closed"}}}},
            object! {name:"mcp__github__create_pull_request",description:"Open a pull request."},
            object! {name:"mcp__linear__search_issues",description:"Search Linear issues by text."},
            object! {name:"mcp__docs__search",description:"Search the documentation."},
        ];
        let docs = functions.map(|f| Document::new(&f, "", "", ""));
        let refs = docs.iter().collect::<Vec<_>>();
        assert_eq!(rank("issue", &refs, 8), [2, 0]);
        assert_eq!(rank("pull requests", &refs, 1), [1]);
        assert_eq!(rank("closed", &refs, 8), [0]);
        for query in ["the", "kubernetes", "tickets"] {
            assert!(rank(query, &refs, 8).is_empty());
        }
    }
    #[test]
    fn upstream_tokenization_cases() {
        assert_eq!(
            terms("listIssues for the GitHub_repo"),
            ["list", "issue", "git", "hub", "repo"]
        );
        assert_eq!(
            terms("searches queries HTTPServer"),
            ["search", "query", "http", "server"]
        );
    }
}
