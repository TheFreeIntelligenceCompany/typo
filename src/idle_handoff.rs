//! Local, deterministic handoff formatting for idle cache compaction.
//!
//! This module does not call a model. It turns the projected transcript into
//! a bounded note for the next request and a longer Markdown record for the
//! user. Only message text, tool names, selected file paths, and tool outcome
//! indicators are included; provider metadata and arbitrary tool arguments are
//! intentionally left out.

use json::JsonValue;

const SUMMARY_LIMIT: usize = 6_000;
const DOCUMENT_LIMIT: usize = 40_000;
const MESSAGE_LIMIT: usize = 4_000;

/// Build a bounded model handoff and a detailed local work document.
///
/// `removed` and `retained` are the source entry and projected message rows in
/// transcript order. The projected message is used for display; source entries
/// are consulted only for stable IDs and native entry fields such as shell
/// execution outcomes.
pub(crate) fn build(
    previous: Option<&str>,
    removed: &[(&JsonValue, JsonValue)],
    retained: &[(&JsonValue, JsonValue)],
) -> (String, String) {
    let mut summary = String::from("Carry-forward summary of earlier work:\n");
    let mut document = String::from("# Work so far\n\n");

    if let Some(previous) = previous.filter(|text| !text.trim().is_empty()) {
        // A checkpoint is Markdown already: escaped again it would double each time and push
        // the history out. Its own headings go, so that they do not pile up either.
        let previous = previous.trim_start();
        let previous = previous.strip_prefix("Carry-forward summary of earlier work:").unwrap_or(previous).trim_start();
        let previous = previous.strip_prefix("## Previous checkpoint").unwrap_or(previous).trim();
        let previous = clean_text(previous, MESSAGE_LIMIT);
        push_section(&mut summary, "Previous checkpoint", &previous);
        push_section(&mut document, "Previous checkpoint", &previous);
    }

    if removed.is_empty() && retained.is_empty() {
        summary.push_str("No earlier conversation is available.\n");
        document.push_str("No earlier conversation is available.\n");
        return (
            bounded(summary, SUMMARY_LIMIT),
            bounded(document, DOCUMENT_LIMIT),
        );
    }

    append_rows(&mut summary, "Earlier conversation", removed, true);
    append_rows(&mut document, "Earlier conversation", removed, false);
    append_rows(&mut document, "Recent retained messages", retained, false);

    if removed.is_empty() && previous.is_none() {
        summary.insert_str(
            "Carry-forward summary of earlier work:\n".len(),
            "No messages were removed during this compaction.\n",
        );
    }
    if removed.is_empty() && previous.is_none() {
        document.push_str("\nNo messages were removed during this compaction.\n");
    }

    (
        bounded(summary, SUMMARY_LIMIT),
        bounded(document, DOCUMENT_LIMIT),
    )
}

fn append_rows(out: &mut String, heading: &str, rows: &[(&JsonValue, JsonValue)], concise: bool) {
    if rows.is_empty() {
        return;
    }
    out.push_str("\n## ");
    out.push_str(heading);
    out.push_str("\n");
    for (source, message) in rows {
        let lines = describe_row(source, message, concise);
        for line in lines {
            out.push_str("- ");
            out.push_str(&line);
            out.push('\n');
        }
    }
}

fn describe_row(source: &JsonValue, message: &JsonValue, concise: bool) -> Vec<String> {
    let role = message["role"].as_str().unwrap_or("");
    let mut lines = Vec::new();
    let max = if concise {
        MESSAGE_LIMIT.min(1_800)
    } else {
        MESSAGE_LIMIT
    };

    if role == "bashExecution" {
        if message["excludeFromContext"] != true {
            lines.push(shell_execution(message));
        }
    } else {
        match role {
            "user" => add_text_line(&mut lines, "User", content_text(&message["content"]), max),
            "assistant" => {
                add_text_line(
                    &mut lines,
                    "Assistant",
                    content_text(&message["content"]),
                    max,
                );
                for call in message["content"]
                    .members()
                    .filter(|block| block["type"] == "toolCall")
                {
                    let name = safe_label(call["name"].as_str().unwrap_or("tool"));
                    let path = tool_path(&call["arguments"]);
                    let mut call_line = format!("Assistant attempted tool {name}");
                    if let Some(path) = path {
                        call_line.push_str(" for ");
                        call_line.push_str(&path);
                    }
                    lines.push(call_line);
                }
                if matches!(message["stopReason"].as_str(), Some("error" | "aborted")) {
                    lines.push(format!(
                        "Assistant turn ended with {}",
                        message["stopReason"].as_str().unwrap_or("unknown")
                    ));
                }
            }
            "toolResult" => {
                let name = safe_label(message["toolName"].as_str().unwrap_or("tool"));
                let state = if message["isError"] == true {
                    "reported an error"
                } else {
                    "returned a result"
                };
                lines.push(format!("Tool {name} {state}"));
            }
            "compactionSummary" => add_text_line(
                &mut lines,
                "Earlier checkpoint",
                message["summary"].as_str().unwrap_or("").to_owned(),
                max,
            ),
            "branchSummary" => add_text_line(
                &mut lines,
                "Branch summary",
                message["summary"].as_str().unwrap_or("").to_owned(),
                max,
            ),
            "custom" => add_text_line(
                &mut lines,
                "Session note",
                content_text(&message["content"]),
                max,
            ),
            _ => {}
        }
    }

    if lines.is_empty() {
        return lines;
    }
    let id = source["id"].as_str().filter(|id| !id.is_empty());
    if let Some(id) = id {
        let safe_id = safe_label(id);
        lines[0].insert_str(0, &format!("[{safe_id}] "));
    }
    lines
}

fn add_text_line(lines: &mut Vec<String>, label: &str, text: String, limit: usize) {
    let text = clean_text(&text, limit);
    if !text.trim().is_empty() {
        lines.push(format!("{label}: {}", markdown_safe(&text)));
    }
}

fn content_text(content: &JsonValue) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .members()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn shell_execution(source: &JsonValue) -> String {
    let mut line = "Shell command ran".to_owned();
    if source["cancelled"] == true {
        line.push_str(" and was cancelled");
    } else if let Some(code) = source["exitCode"].as_i64() {
        if code == 0 {
            line.push_str(" and succeeded");
        } else {
            line.push_str(&format!(" and exited with code {code}"));
        }
    }
    if source["truncated"] == true {
        line.push_str(". Output was truncated");
    }
    if let Some(path) = source["fullOutputPath"].as_str() {
        let path = clean_text(path, 500);
        line.push_str(". Full output saved at ");
        line.push_str(&markdown_safe(&path));
    }
    line
}

fn tool_path(arguments: &JsonValue) -> Option<String> {
    ["path", "filePath", "file_path", "filename"]
        .iter()
        .find_map(|key| arguments[*key].as_str())
        .map(|path| markdown_safe(&clean_text(path, 500)))
        .filter(|path| !path.is_empty())
}

fn safe_label(value: &str) -> String {
    let cleaned = clean_text(value, 120);
    markdown_safe(cleaned.trim())
}

fn push_section(out: &mut String, heading: &str, text: &str) {
    out.push_str("\n## ");
    out.push_str(heading);
    out.push_str("\n");
    out.push_str(text);
    out.push('\n');
}

/// Remove terminal control sequences and redact complete lines that appear to
/// contain credentials. This deliberately prefers omission over guessing at
/// credential boundaries in arbitrary user or tool text.
fn clean_text(input: &str, limit: usize) -> String {
    let plain = crate::interactive::strip_ansi_and_controls(input, true);
    let mut safe = String::new();
    for (index, line) in plain.lines().enumerate() {
        if index > 0 {
            safe.push('\n');
        }
        if looks_sensitive(line) {
            safe.push_str("[Sensitive line omitted]");
        } else {
            safe.push_str(line.trim());
        }
    }
    bounded(safe, limit)
}

fn looks_sensitive(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    [
        "api_key",
        "api-key",
        "apikey",
        "password",
        "client_secret",
        "client-secret",
        "access_token",
        "refresh_token",
        "authorization:",
        "bearer ",
        "ghp_",
        "github_pat_",
        "sk-proj-",
        "sk-ant-",
        "sk_live_",
        "sk_test_",
        "sk-or-",
        "xoxb-",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn markdown_safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => out.push_str(" ↵ "),
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn bounded(text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let notice = "\n[Middle details omitted to keep this handoff bounded.]\n";
    let remaining = limit.saturating_sub(notice.len());
    let mut head_end = remaining / 2;
    while !text.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = text.len().saturating_sub(remaining - head_end);
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    let mut result = String::with_capacity(limit);
    result.push_str(&text[..head_end]);
    result.push_str(notice);
    result.push_str(&text[tail_start..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::{array, object};

    #[test]
    fn formats_removed_work_and_documents_recent_user_assistant_tool_messages() {
        let sources = array![
            object! {type:"message",id:"u1",message:{role:"user",content:"Please inspect src/main.rs."}},
            object! {type:"message",id:"a1",message:{role:"assistant",content:array![
                {type:"text",text:"I will inspect the entry point."},
                {type:"toolCall",id:"call-1",name:"read",arguments:{path:"src/main.rs"}}
            ],stopReason:"toolUse"}},
            object! {type:"message",id:"t1",message:{role:"toolResult",toolCallId:"call-1",toolName:"read",content:array![{type:"text",text:"fn main() {}"}],isError:false}},
            object! {type:"message",id:"a2",message:{role:"assistant",content:array![{type:"text",text:"The entry point is small; next I will check startup behavior."}],stopReason:"stop"}}
        ];
        let removed: Vec<_> = sources
            .members()
            .take(3)
            .map(|source| (source, source["message"].clone()))
            .collect();
        let retained: Vec<_> = sources
            .members()
            .skip(3)
            .map(|source| (source, source["message"].clone()))
            .collect();
        let (summary, document) = build(
            Some("Earlier checkpoint: repository loaded."),
            &removed,
            &retained,
        );

        assert!(summary.contains("Earlier checkpoint"));
        assert!(summary.contains("Please inspect src/main.rs."));
        assert!(summary.contains("read"));
        assert!(document.contains("src/main.rs"));
        assert!(!document.contains("fn main() {}"));
        assert!(!summary.contains("fn main() {}"));
        assert!(document.contains("Tool read returned a result"));
        assert!(document.contains("next I will check startup behavior"));
        assert!(document.contains("Recent retained messages"));
        assert!(!summary.contains("Recent retained messages"));
    }

    #[test]
    fn records_shell_outcomes_without_command_or_excluded_output() {
        let source = object! {"type":"message", id:"shell"};
        let message =
            crate::user_bash::message("exit 2", &object! {exitCode:2,output:"private"}, None);
        let excluded = crate::user_bash::message("exit 3", &object! {exitCode:3}, Some(true));
        let (summary, document) = build(None, &[(&source, message), (&source, excluded)], &[]);
        for text in [summary, document] {
            assert!(text.contains("exited with code 2"));
            assert!(
                !text.contains("code 3") && !text.contains("private") && !text.contains("exit 2")
            );
        }
    }

    #[test]
    fn omits_sensitive_lines_and_unselected_tool_arguments() {
        let sources = array![
            object! {type:"message",id:"u",message:{role:"user",content:"Use this API_KEY: sk-secret-value and inspect the config."}},
            object! {type:"message",id:"a",message:{role:"assistant",content:array![
                {type:"toolCall",id:"c",name:"read",arguments:{path:"config.toml",token:"private-token-value"}}
            ],stopReason:"toolUse"}}
        ];
        let removed: Vec<_> = sources
            .members()
            .map(|source| (source, source["message"].clone()))
            .collect();
        let (summary, document) = build(None, &removed, &[]);
        let output = format!("{summary}\n{document}");

        assert!(!output.contains("sk-secret-value"));
        assert!(!output.contains("private-token-value"));
        assert!(output.contains("Sensitive line omitted"));
        assert!(output.contains("config.toml"));
    }

    #[test]
    fn truncates_long_history_with_an_explicit_notice() {
        let content = "important detail ".repeat(300);
        let sources: Vec<_> = (0..12)
            .map(|index| {
                object! {type:"message",id:format!("u{index}"),message:{role:"user",content:content.as_str()}}
            })
            .collect();
        let removed: Vec<_> = sources
            .iter()
            .map(|source| (source, source["message"].clone()))
            .collect();
        let (summary, document) = build(None, &removed, &[]);

        assert!(summary.len() <= SUMMARY_LIMIT);
        assert!(document.len() <= DOCUMENT_LIMIT);
        assert!(summary.contains("Middle details omitted"));
        assert!(document.contains("Middle details omitted"));
    }

    #[test]
    fn handles_empty_history_and_a_previous_checkpoint() {
        let (summary, document) = build(None, &[], &[]);
        assert!(summary.contains("No earlier conversation is available"));
        assert!(document.contains("No earlier conversation is available"));

        let (summary, document) = build(Some("Completed setup; next inspect tests."), &[], &[]);
        assert!(summary.contains("Completed setup; next inspect tests."));
        assert!(document.contains("Completed setup; next inspect tests."));
    }

    #[test]
    fn a_checkpoint_carried_forward_is_not_escaped_again() {
        let source = object! {type:"message",id:"u1",message:{role:"user",content:"edit src/my_file_name.rs"}};
        let rows = [(&source, source["message"].clone())];
        let mut summary = build(None, &rows, &[]).0;
        for _ in 0..12 {
            summary = build(Some(&summary), &[], &rows).0;
        }
        assert!(summary.contains("my\\_file\\_name.rs") && !summary.contains("\\\\"), "{summary}");
        assert_eq!(summary.matches("## Previous checkpoint").count(), 1, "{summary}");
    }
}
