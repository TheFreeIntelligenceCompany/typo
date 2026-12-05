//! Tools that are not declared to the model up front. Declaring every optional tool on every
//! request costs thousands of tokens that most sessions never use, so the rarely needed ones wait
//! behind `load_tools`: the agent describes what it needs, the best matches are added to its tool
//! list from the next call, and only then can it call them. (MCP tools have their own
//! `tool_search`; this covers Typo's own optional tools.)
use json::{JsonValue as Value, object};

/// Optional tools that are loaded on demand. `todo`, the subagent tools and the file and shell
/// tools stay declared: they are used often enough that an extra call would cost more than it saves.
pub(crate) const DEFERRED: [&str; 8] = [
    "scheduled_job",
    "cron_create",
    "cron_list",
    "cron_update",
    "cron_delete",
    "classify",
    "save_capability",
    "reload_harness",
];

pub(crate) const NAME: &str = "load_tools";

pub(crate) fn is_deferred(name: &str) -> bool {
    DEFERRED.contains(&name)
}

pub(crate) fn definition() -> Value {
    object! {
        "type": "function",
        function: {
            name: NAME,
            description: "Load tools that are not listed yet. Describe what you need in a few words; the best matches are added to your tool list from your next call. Available: scheduled_job (durable jobs that run when no session is open), cron_create/cron_list/cron_update/cron_delete (loops inside this session), classify (fast yes/no or scoring over many items), save_capability and reload_harness (save and activate a skill, plugin, agent or prompt).",
            parameters: {
                "type": "object",
                properties: {
                    query: { "type": "string", description: "What you want to do, e.g. `schedule a daily job`, `classify these items`, `save a skill`." }
                },
                required: ["query"]
            }
        }
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() > 2)
        .map(str::to_owned)
        .collect()
}

/// Indexes of the best matches among `candidates`, best first, at most four. A query that names a
/// tool picks it; otherwise tools are ranked by how many of the query's words their name and
/// description share.
pub(crate) fn search(query: &str, candidates: &[Value]) -> Vec<usize> {
    let lowered = query.to_ascii_lowercase();
    let query_words = words(query);
    let mut scored: Vec<(usize, usize)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(index, def)| {
            let name = def["function"]["name"].as_str()?;
            let described = format!(
                "{name} {}",
                def["function"]["description"].as_str().unwrap_or("")
            );
            let haystack = words(&described);
            let overlap = query_words
                .iter()
                .filter(|w| {
                    haystack
                        .iter()
                        .any(|h| h == *w || h.starts_with(w.as_str()) || w.starts_with(h.as_str()))
                })
                .count();
            let named = lowered.contains(name) as usize * 10;
            let score = overlap + named;
            (score > 0).then_some((index, score))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().take(4).map(|(index, _)| index).collect()
}

/// One line per tool for the result the model reads.
pub(crate) fn describe(def: &Value) -> String {
    let function = &def["function"];
    let first = function["description"]
        .as_str()
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .trim();
    format!("- {}: {first}", function["name"].as_str().unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, description: &str) -> Value {
        object! { "type": "function", function: { name: name, description: description, parameters: { "type": "object" } } }
    }

    #[test]
    fn a_named_tool_wins_and_a_description_finds_the_right_one() {
        let all = vec![
            tool(
                "scheduled_job",
                "Durable scheduled jobs that run on a schedule when no session is open",
            ),
            tool("cron_create", "Schedule a recurring in-session prompt"),
            tool(
                "classify",
                "Run a fast decision model over many items to score or filter them",
            ),
            tool(
                "save_capability",
                "Save a reusable skill, plugin, agent or prompt",
            ),
        ];
        let names = |q: &str| {
            search(q, &all)
                .into_iter()
                .map(|i| all[i]["function"]["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("use scheduled_job")[0], "scheduled_job");
        assert_eq!(
            names("run a job every morning on a schedule")[0],
            "scheduled_job"
        );
        assert_eq!(names("classify these 200 items")[0], "classify");
        assert_eq!(names("save a new skill")[0], "save_capability");
        assert!(names("completely unrelated words here").is_empty());
        assert!(search("schedule", &all).len() <= 4);
    }

    #[test]
    fn the_loader_names_every_deferred_tool_so_the_agent_knows_what_exists() {
        let text = definition()["function"]["description"]
            .as_str()
            .unwrap()
            .to_owned();
        for name in DEFERRED {
            assert!(
                text.contains(name),
                "{name} is missing from the load_tools description"
            );
        }
    }
}
