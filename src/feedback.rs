//! Post-session `/feedback` triage & skill generator.
//!
//! Analyzes the current session transcript using the active/default model to
//! identify failures, wasted loops, user corrections, and friction points,
//! writes a shareable Markdown triage report to `~/.typo/agent/feedback/`, and
//! can turn the findings into a reusable `SKILL.md` so the same mistakes do
//! not happen again.

use crate::{
    Error,
    agent::Agent,
    connection::Connection,
    events::Events,
    provider,
    stream::Stream,
};
use json::{JsonValue as Value, array, object};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct TriageReport {
    pub title: String,
    pub markdown: String,
    pub suggested_skill_name: String,
    pub suggested_skill_description: String,
    pub saved_path: PathBuf,
    pub model_used: String,
}

/// Build a compact, token-bounded digest of the current session transcript
/// emphasizing user messages, tool errors, retries, denials, and corrections.
pub(crate) fn build_session_digest(transcript: &[Value], max_chars: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut tool_calls = 0usize;
    let mut tool_errors = 0usize;
    let mut user_turns = 0usize;

    for entry in transcript {
        if entry["type"].as_str() != Some("message") {
            continue;
        }
        let msg = &entry["message"];
        match msg["role"].as_str() {
            Some("user") => {
                user_turns += 1;
                let text = preview_content(&msg["content"], 320);
                if !text.is_empty() {
                    lines.push(format!("[USER #{user_turns}] {text}"));
                }
            }
            Some("assistant") => {
                let stop = msg["stopReason"].as_str().unwrap_or("");
                let err_msg = msg["errorMessage"].as_str().unwrap_or("");
                if !err_msg.is_empty() {
                    lines.push(format!("[ASSISTANT ERROR stop={stop}] {}", truncate(err_msg, 240)));
                }
                if msg["content"].is_array() {
                    let mut calls = Vec::new();
                    let mut text_parts = Vec::new();
                    for block in msg["content"].members() {
                        match block["type"].as_str() {
                            Some("toolCall") => {
                                tool_calls += 1;
                                let name = block["name"].as_str().unwrap_or("tool");
                                let arg_hint = block["arguments"]["path"]
                                    .as_str()
                                    .or_else(|| block["arguments"]["command"].as_str())
                                    .or_else(|| block["arguments"]["agent"].as_str())
                                    .unwrap_or("");
                                if arg_hint.is_empty() {
                                    calls.push(name.to_owned());
                                } else {
                                    calls.push(format!("{name}({})", truncate(arg_hint, 80)));
                                }
                            }
                            Some("text") => {
                                if let Some(t) = block["text"].as_str() {
                                    let clean = collapse(t);
                                    if !clean.is_empty() {
                                        text_parts.push(truncate(&clean, 240));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if !calls.is_empty() {
                        lines.push(format!("[ASSISTANT CALLS] {}", calls.join(", ")));
                    }
                    if !text_parts.is_empty() {
                        lines.push(format!("[ASSISTANT] {}", text_parts.join(" ")));
                    }
                } else {
                    let text = preview_content(&msg["content"], 240);
                    if !text.is_empty() {
                        lines.push(format!("[ASSISTANT] {text}"));
                    }
                }
            }
            Some("toolResult") => {
                let name = msg["toolName"].as_str().unwrap_or("tool");
                let is_err = msg["isError"] == true;
                if is_err {
                    tool_errors += 1;
                    let text = preview_content(&msg["content"], 360);
                    lines.push(format!("[TOOL ERROR {name}] {text}"));
                } else {
                    let text = preview_content(&msg["content"], 120);
                    if !text.is_empty() {
                        lines.push(format!("[tool ok {name}] {text}"));
                    }
                }
            }
            _ => {}
        }
    }

    let header = format!(
        "Session stats: {user_turns} user turns, {tool_calls} tool calls, {tool_errors} tool errors.\n\n"
    );
    let mut out = header;
    // Keep the tail if the digest exceeds `max_chars`, always preserving errors.
    let mut kept: Vec<String> = Vec::new();
    let mut used = out.len();
    for line in lines.into_iter().rev() {
        if used + line.len() + 1 > max_chars {
            if line.starts_with("[TOOL ERROR") || line.starts_with("[ASSISTANT ERROR") {
                if used + line.len() + 1 <= max_chars + 4000 {
                    used += line.len() + 1;
                    kept.push(line);
                }
            }
            continue;
        }
        used += line.len() + 1;
        kept.push(line);
    }
    kept.reverse();
    out.push_str(&kept.join("\n"));
    out
}

/// Run the model over the current session transcript to produce a structured
/// postmortem / triage Markdown document and save it under `~/.typo/agent/feedback/`.
pub(crate) fn triage_session(agent: &Agent, focus: &str) -> Result<TriageReport, Error> {
    let transcript = agent
        .session
        .as_ref()
        .map(|s| s.transcript.as_slice())
        .unwrap_or(&[]);
    if transcript.is_empty() {
        return Err("Current session has no messages to triage yet.".into());
    }

    let conn = crate::coordinator::audit::resolve_default_connection(agent)?;
    let model_used = format!("{}/{}", conn.provider, conn.model);
    let digest = build_session_digest(transcript, 28_000);
    let focus_note = if focus.trim().is_empty() {
        String::new()
    } else {
        format!("\nUser focus note: {}\n", focus.trim())
    };

    let system = "You are a senior engineering postmortem analyst reviewing an AI coding-agent session transcript from Typo. Identify concrete things that went wrong (tool failures, wasted loops, misunderstandings, UI/harness bugs, permission friction, wrong assumptions, or missed requirements). Respond ONLY with a valid JSON object matching:\n{\"title\": string, \"suggestedSkillName\": string, \"suggestedSkillDescription\": string, \"markdown\": string}\n- `suggestedSkillName` must be lowercase kebab-case (e.g. `verify-before-claiming`).\n- `markdown` must be a crisp, ready-to-share Markdown document with sections: `# <title>`, `## Summary`, `## What Went Wrong` (numbered, concrete with evidence from the transcript), `## Root Causes`, `## Recommended Fixes`, and `## Prevention Checklist`.";

    let user_msg = format!(
        "Triage everything that went wrong in this Typo session and produce a shareable postmortem document.{focus_note}\n\
         Workspace: {}\n\n\
         Transcript digest:\n{}",
        agent.settings.shell.cwd.display(),
        digest
    );

    let raw = run_one_shot(&conn, system, &user_msg, 2800)?;
    let parsed = parse_json_object(&raw)?;
    let title = parsed["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Session Feedback & Triage")
        .to_owned();
    let markdown = parsed["markdown"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Model did not return a `markdown` triage document: {raw}"))?
        .to_owned();
    let suggested_skill_name = sanitize_skill_name(
        parsed["suggestedSkillName"]
            .as_str()
            .unwrap_or("session-lessons"),
    );
    let suggested_skill_description = parsed["suggestedSkillDescription"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Prevent recurring issues identified during session triage.")
        .to_owned();

    let saved_path = save_feedback_doc(&title, &markdown)?;
    Ok(TriageReport {
        title,
        markdown,
        suggested_skill_name,
        suggested_skill_description,
        saved_path,
        model_used,
    })
}

/// Generate a reusable `SKILL.md` from a triage report and write it to either
/// user scope (`~/.typo/agent/skills/<name>/SKILL.md`) or project scope
/// (`<cwd>/.pi/skills/<name>/SKILL.md`).
pub(crate) fn create_prevention_skill(
    agent: &Agent,
    report: &TriageReport,
    skill_name: &str,
    project_scope: bool,
) -> Result<PathBuf, Error> {
    let clean_name = sanitize_skill_name(skill_name);
    let conn = crate::coordinator::audit::resolve_default_connection(agent)?;

    let system = "You write concise, high-signal Typo `SKILL.md` files (YAML frontmatter with `name` and `description`, followed by crisp actionable Markdown rules and anti-patterns). Output ONLY the complete `SKILL.md` file starting with `---`.";
    let user_msg = format!(
        "Turn this session triage report into a reusable `SKILL.md` named `{clean_name}` so the coding agent avoids these mistakes in future sessions.\n\n\
         Suggested description: {}\n\n\
         Triage report:\n{}",
        report.suggested_skill_description, report.markdown
    );

    let raw = run_one_shot(&conn, system, &user_msg, 1800)?;
    let skill_md = normalize_skill_markdown(
        &raw,
        &clean_name,
        &report.suggested_skill_description,
    );

    let root = if project_scope {
        agent.settings.shell.cwd.join(".pi").join("skills")
    } else {
        crate::resources::agent_dir()?.join("skills")
    };
    let dir = root.join(&clean_name);
    fs::create_dir_all(&dir)?;
    let path = dir.join("SKILL.md");
    fs::write(&path, skill_md)?;
    Ok(path)
}

fn save_feedback_doc(title: &str, markdown: &str) -> Result<PathBuf, Error> {
    let dir = crate::resources::agent_dir()?.join("feedback");
    fs::create_dir_all(&dir)?;
    let ts = crate::session::millis();
    let slug = sanitize_skill_name(title);
    let path = dir.join(format!("feedback-{ts}-{slug}.md"));
    fs::write(&path, markdown)?;
    Ok(path)
}

pub fn sanitize_skill_name(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "session-lessons".to_owned()
    } else {
        trimmed
    }
}

fn normalize_skill_markdown(raw: &str, name: &str, description: &str) -> String {
    let trimmed = raw
        .trim()
        .strip_prefix("```markdown")
        .or_else(|| raw.trim().strip_prefix("```md"))
        .or_else(|| raw.trim().strip_prefix("```"))
        .map(str::trim_start)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or_else(|| raw.trim());
    if trimmed.starts_with("---\n") {
        format!("{trimmed}\n")
    } else {
        let safe_desc = description.replace('"', "'");
        format!("---\nname: {name}\ndescription: \"{safe_desc}\"\n---\n\n{trimmed}\n")
    }
}

fn run_one_shot(
    conn: &Connection,
    system: &str,
    user_prompt: &str,
    output_limit: u64,
) -> Result<String, Error> {
    let messages = array![
        object! { role: "system", content: system },
        object! { role: "user", content: user_prompt }
    ];
    let defs = Value::new_array();
    let options = provider::RequestOptions {
        message_start: None,
        observer: None,
        output_limit,
        block_images: true,
        cache_retention: Some("none"),
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    };
    let mut stream = Stream::default();
    let sink = Events::new(false);
    let (reply, _) = provider::complete(conn, &messages, &defs, &options, &mut stream, &sink)?;
    let text = extract_text(&reply);
    if text.trim().is_empty() {
        return Err("Model returned an empty triage response.".into());
    }
    Ok(text)
}

fn extract_text(reply: &Value) -> String {
    if let Some(s) = reply["content"].as_str() {
        return s.to_owned();
    }
    if reply["content"].is_array() {
        let mut out = String::new();
        for block in reply["content"].members() {
            if block["type"].as_str() == Some("text")
                && let Some(t) = block["text"].as_str()
            {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(t);
            }
        }
        return out;
    }
    String::new()
}

fn parse_json_object(raw: &str) -> Result<Value, Error> {
    let trimmed = raw.trim();
    if let Ok(v) = json::parse(trimmed)
        && v.is_object()
    {
        return Ok(v);
    }
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim_start)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    if let Ok(v) = json::parse(unfenced)
        && v.is_object()
    {
        return Ok(v);
    }
    if let (Some(start), Some(end)) = (unfenced.find('{'), unfenced.rfind('}'))
        && start < end
        && let Ok(v) = json::parse(&unfenced[start..=end])
        && v.is_object()
    {
        return Ok(v);
    }
    Err("Could not parse JSON triage report from model response.".into())
}

fn preview_content(content: &Value, max_chars: usize) -> String {
    if let Some(s) = content.as_str() {
        return truncate(&collapse(s), max_chars);
    }
    if content.is_array() {
        let mut buf = String::new();
        for b in content.members() {
            if let Some(t) = b["text"].as_str() {
                if !buf.is_empty() {
                    buf.push(' ');
                }
                buf.push_str(t);
            }
        }
        return truncate(&collapse(&buf), max_chars);
    }
    String::new()
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_skill_names_and_normalizes_frontmatter() {
        assert_eq!(sanitize_skill_name("Fix Swift 6 @Sendable!"), "fix-swift-6-sendable");
        assert_eq!(sanitize_skill_name("   "), "session-lessons");

        let md = normalize_skill_markdown("# Always run tests", "verify-tests", "Run tests first");
        assert!(md.starts_with("---\nname: verify-tests\n"));
        assert!(md.contains("# Always run tests"));
    }

    #[test]
    fn digest_captures_user_turns_and_tool_errors() {
        let entries = vec![
            object! {
                type: "message",
                message: { role: "user", content: "Fix the build" }
            },
            object! {
                type: "message",
                message: {
                    role: "toolResult",
                    toolName: "bash",
                    isError: true,
                    content: [{ type: "text", text: "error: cannot find value" }]
                }
            },
        ];
        let digest = build_session_digest(&entries, 4000);
        assert!(digest.contains("1 user turns, 0 tool calls, 1 tool errors"));
        assert!(digest.contains("[USER #1] Fix the build"));
        assert!(digest.contains("[TOOL ERROR bash] error: cannot find value"));
    }
}
