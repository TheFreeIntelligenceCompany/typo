use super::workflow::TEXT_LIMIT;
use json::{JsonValue as Value, object};

pub(super) const TRUNCATION_MARKER: &str = "\n… [truncated]";

pub(super) fn bounded(text: &str) -> String {
    bounded_to(text, TEXT_LIMIT)
}

pub(super) fn bounded_to(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }

    let mut end = limit.saturating_sub(TRUNCATION_MARKER.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut bounded = String::with_capacity(limit);
    bounded.push_str(&text[..end]);
    bounded.push_str(TRUNCATION_MARKER);
    bounded
}

/// The error of work that Esc or "stop all" ended.
pub(super) const ABORTED: &str = "Operation aborted";

pub(super) fn row(agent: &str, outcome: Result<Value, crate::Error>) -> Value {
    let (result, thrown_error) = match outcome {
        Ok(result) => (Some(result), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let details = result
        .as_ref()
        .map(|result| &result["details"])
        .unwrap_or(&Value::Null);
    let native_status = details["status"]
        .as_str()
        .filter(|status| !status.is_empty());
    let is_error = thrown_error.is_some()
        || result
            .as_ref()
            .is_some_and(|result| result["isError"] == true)
        || matches!(native_status, Some("failed" | "aborted"));
    let agent = bounded(agent);
    let name = bounded(
        details["handle"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or(&agent),
    );
    let status = if native_status == Some("aborted") || thrown_error.as_deref() == Some(ABORTED) {
        "aborted".to_owned()
    } else if is_error {
        "failed".to_owned()
    } else {
        native_status
            .map(bounded)
            .unwrap_or_else(|| "completed".to_owned())
    };
    let elapsed_ms = details["elapsedMs"].as_u64().unwrap_or(0);

    let title = bounded(details["role"].as_str().unwrap_or(""));
    let mut row = object! {
        "agent": agent,
        "name": name,
        "title": title,
        "status": status,
        "elapsedMs": elapsed_ms,
    };
    if let Some(id) = details["subagentId"].as_str().filter(|id| !id.is_empty()) {
        row["subagentId"] = bounded(id).into();
    }
    if let Some(model) = details["model"].as_str().filter(|model| !model.is_empty()) {
        row["modelId"] = bounded(model).into();
    }

    if is_error {
        let error = thrown_error
            .or_else(|| {
                details["error"]
                    .as_str()
                    .filter(|error| !error.is_empty())
                    .map(str::to_owned)
            })
            .or_else(|| first_text(result.as_ref()).map(str::to_owned))
            .unwrap_or_else(|| "Subagent failed without an error message.".to_owned());
        row["error"] = bounded(&error).into();
    } else {
        let preview = details["finalOutput"]
            .as_str()
            .or_else(|| first_text(result.as_ref()))
            .unwrap_or("");
        row["preview"] = bounded(preview).into();
    }
    row
}

fn first_text(result: Option<&Value>) -> Option<&str> {
    let result = result?;
    result["content"].members().next()?["text"].as_str()
}

/// `planned` is how many steps a chain was given; a step that never started has no run.
pub(super) fn finish(mode: &str, goal: Option<&str>, runs: Vec<Value>, planned: usize, elapsed_ms: u64) -> Value {
    let total = planned.max(runs.len());
    let completed = runs
        .iter()
        .filter(|run| run["status"] == "completed")
        .count();
    let title = match mode {
        "parallel" => "Parallel tasks",
        "chain" => "Task chain",
        _ => "Workflow",
    };
    let mut lines = vec![format!(
        "{title} · {completed} of {total} completed ({elapsed_ms} ms)"
    )];
    if let Some(goal) = goal.filter(|goal| !goal.is_empty()) {
        lines.push(format!("Goal: {}", bounded(goal)));
    }
    if runs.is_empty() {
        lines.push("No subagent runs were completed.".to_owned());
    } else {
        for run in &runs {
            let name = run["name"].as_str().unwrap_or("subagent");
            let role = run["agent"].as_str().unwrap_or("worker");
            let status = run["status"].as_str().unwrap_or("failed");
            let model = run["modelId"].as_str().unwrap_or("");
            let elapsed = run["elapsedMs"].as_u64().unwrap_or(0);
            let detail = run["preview"]
                .as_str()
                .or_else(|| run["error"].as_str())
                .unwrap_or("");
            // A large group shares the room of eight full reports.
            let detail = bounded_to(detail, 8 * TEXT_LIMIT / runs.len().max(8));
            let model_suffix = if model.is_empty() {
                String::new()
            } else {
                format!(", model {model}")
            };
            // Named first, so it survives when the report below it is shortened.
            let full = run["subagentId"].as_str().map_or_else(String::new, |id| {
                format!(" [full report: wait_subagent {{\"subagent_id\":\"{id}\"}}]")
            });
            lines.push(format!(
                "- {name} ({role}, {status}{model_suffix}, {elapsed} ms){full}: {detail}"
            ));
        }
    }
    match total - runs.len() {
        0 => {}
        1 => lines.push("The remaining step did not run.".to_owned()),
        left => lines.push(format!("The remaining {left} steps did not run.")),
    }
    // Each child has an independent output cap and its own block, so a long first
    // reply cannot crowd later workers or the final review out of the response.
    let content: Vec<Value> = lines
        .iter()
        .map(|text| object! {"type":"text", "text":text.as_str()})
        .collect();
    let mut details = object! {
        "kind": "freepi_subagent",
        "handle": title,
        "role": format!("{completed}/{total} completed"),
        "mode": bounded(mode),
        "elapsedMs": elapsed_ms,
        "runs": runs,
    };
    if let Some(goal) = goal.filter(|goal| !goal.is_empty()) {
        details["goal"] = bounded(goal).into();
    }
    object! {
        "isError": completed == 0,
        "content": content,
        "details": details,
    }
}

#[cfg(test)]
mod tests {
    use super::super::workflow::TEXT_LIMIT;
    use super::{bounded, finish};
    use json::{JsonValue as Value, array, object};

    #[test]
    fn a_large_group_does_not_flood_the_conversation() {
        let run = json::object! {name: "sa", subagentId: "sa-1", status: "completed", preview: "x".repeat(TEXT_LIMIT)};
        let size = |runs: usize| super::finish("parallel", None, vec![run.clone(); runs], 0, 1)["content"]
            .members().map(|block| block["text"].as_str().unwrap().len()).sum::<usize>();
        assert!(size(8) > 8 * TEXT_LIMIT);
        assert!(size(100) < 9 * TEXT_LIMIT);
    }

    #[test]
    fn a_small_context_window_shortens_every_agent_instead_of_dropping_one() {
        let report = "x".repeat(TEXT_LIMIT);
        let runs: Vec<Value> = (1..=3)
            .map(|n| object! {
                "name": format!("sa-{n}"), "agent": "reviewer", "status": "completed",
                "subagentId": format!("sa-{n}"), "preview": report.as_str(),
            })
            .collect();
        let content = finish("parallel", None, runs, 0, 1)["content"].clone();
        let messages = array![object! {role: "tool", tool_call_id: "c", content: content.clone()}];
        let model = object! {contextWindow: 16_384, maxTokens: 2_048};
        let policy = crate::context_budget::resolve(&Value::Null, &Value::Null, "local/small", &model)
            .unwrap();
        let (shortened, _, _) = crate::context_budget::fit_outbound_request(
            &messages, &Value::new_array(), &policy, None,
        );
        let shortened = shortened.expect("three full reports do not fit").dump();
        for n in 1..=3 {
            assert!(shortened.contains(&format!("[full report: wait_subagent {{\\\"subagent_id\\\":\\\"sa-{n}")), "{shortened}");
        }
    }

    #[test]
    fn a_chain_that_stops_early_counts_the_steps_that_did_not_run() {
        let runs = vec![object! {status: "completed"}, object! {status: "failed"}];
        let result = finish("chain", None, runs, 3, 1);
        let text = result["content"].members().map(|block| block["text"].as_str().unwrap()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("1 of 3 completed") && text.contains("The remaining step did not run."), "{text}");
    }

    #[test]
    fn bounded_preserves_text_at_the_limit_and_marks_long_text() {
        let at_limit = "x".repeat(TEXT_LIMIT);
        assert_eq!(bounded(&at_limit), at_limit);

        let over_limit = "x".repeat(TEXT_LIMIT + 1);
        let shortened = bounded(&over_limit);
        assert!(shortened.len() <= TEXT_LIMIT);
        assert!(shortened.ends_with("\n… [truncated]"));
    }

    #[test]
    fn bounded_truncates_only_at_utf8_boundaries() {
        let text = "🌿".repeat(TEXT_LIMIT / "🌿".len() + 2);
        let shortened = bounded(&text);
        assert!(shortened.len() <= TEXT_LIMIT);
        assert!(shortened.ends_with("\n… [truncated]"));
        assert!(shortened.is_char_boundary(shortened.len()));
    }
}
