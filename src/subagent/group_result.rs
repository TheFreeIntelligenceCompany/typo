use super::workflow::TEXT_LIMIT;
use json::{JsonValue as Value, array, object};

const TRUNCATION_MARKER: &str = "\n… [truncated]";

pub(super) fn bounded(text: &str) -> String {
    if text.len() <= TEXT_LIMIT {
        return text.to_owned();
    }

    let mut end = TEXT_LIMIT.saturating_sub(TRUNCATION_MARKER.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut bounded = String::with_capacity(TEXT_LIMIT);
    bounded.push_str(&text[..end]);
    bounded.push_str(TRUNCATION_MARKER);
    bounded
}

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
    let status = if native_status == Some("aborted") {
        "aborted".to_owned()
    } else if is_error {
        "failed".to_owned()
    } else {
        native_status
            .map(bounded)
            .unwrap_or_else(|| "completed".to_owned())
    };
    let elapsed_ms = details["elapsedMs"].as_u64().unwrap_or(0);

    let mut row = object! {
        "agent": agent,
        "name": name,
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

pub(super) fn finish(mode: &str, goal: Option<&str>, runs: Vec<Value>, elapsed_ms: u64) -> Value {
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
        "{title} · {completed} of {} completed ({elapsed_ms} ms)",
        runs.len()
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
            let model_suffix = if model.is_empty() {
                String::new()
            } else {
                format!(", model {model}")
            };
            lines.push(format!(
                "- {name} ({role}, {status}{model_suffix}, {elapsed} ms): {detail}"
            ));
        }
    }
    // Each child has an independent output cap, so a long first reply
    // cannot crowd later workers or the final review out of the response.
    let text = lines.join("\n");
    let mut details = object! {
        "kind": "freepi_subagent",
        "handle": title,
        "role": format!("{completed}/{} completed", runs.len()),
        "mode": bounded(mode),
        "elapsedMs": elapsed_ms,
        "runs": runs,
    };
    if let Some(goal) = goal.filter(|goal| !goal.is_empty()) {
        details["goal"] = bounded(goal).into();
    }
    object! {
        "isError": completed == 0,
        "content": array![{"type":"text", "text":text.as_str()}],
        "details": details,
    }
}

#[cfg(test)]
mod tests {
    use super::super::workflow::TEXT_LIMIT;
    use super::bounded;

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
