//! Post-session `/feedback` triage & prevention skill generator.
//!
//! Analyzes the active session branch using the session's active model (never
//! exfiltrating a local/private session to a different cloud provider), redacts
//! secrets before sending and before saving, writes reports with owner-only
//! permissions (`0600` on Unix), and drafts reusable `SKILL.md` files for user
//! review before writing.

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
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct TriageReport {
    pub title: String,
    pub markdown: String,
    pub suggested_skill_name: String,
    pub suggested_skill_description: String,
    pub saved_path: PathBuf,
    pub model_used: String,
}

#[derive(Clone, Debug)]
pub struct DraftSkill {
    pub name: String,
    pub description: String,
    pub content: String,
}

/// Redact vault secrets and common API key/token patterns before truncation or
/// persistence so secrets never leak to models, saved docs, or clipboard.
pub fn redact_text(input: &str) -> String {
    let after_vault = crate::secret_command::redact(input).unwrap_or_else(|| input.to_owned());
    crate::freepi::ads::redact_secrets(&after_vault)
}

/// Build a compact, redacted, token-bounded digest of the current session branch
/// emphasizing user messages, tool errors, retries, denials, and corrections.
pub(crate) fn build_session_digest<'a>(
    entries: impl Iterator<Item = &'a Value>,
    max_chars: usize,
) -> (String, usize) {
    let mut lines: Vec<String> = Vec::new();
    let mut tool_calls = 0usize;
    let mut tool_errors = 0usize;
    let mut user_turns = 0usize;
    let mut message_count = 0usize;

    for entry in entries {
        if entry["type"].as_str() != Some("message") {
            continue;
        }
        message_count += 1;
        let msg = &entry["message"];
        match msg["role"].as_str() {
            Some("user") => {
                user_turns += 1;
                let text = preview_content_redacted(&msg["content"], 320);
                if !text.is_empty() {
                    lines.push(format!("[USER #{user_turns}] {text}"));
                }
            }
            Some("assistant") => {
                let stop = msg["stopReason"].as_str().unwrap_or("");
                let err_msg = msg["errorMessage"].as_str().unwrap_or("");
                if !err_msg.is_empty() {
                    let red = redact_text(err_msg);
                    lines.push(format!("[ASSISTANT ERROR stop={stop}] {}", truncate(&red, 240)));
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
                                    let red = redact_text(arg_hint);
                                    calls.push(format!("{name}({})", truncate(&red, 80)));
                                }
                            }
                            Some("text") => {
                                if let Some(t) = block["text"].as_str() {
                                    let clean = collapse(&redact_text(t));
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
                    let text = preview_content_redacted(&msg["content"], 240);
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
                    let text = preview_content_redacted(&msg["content"], 360);
                    lines.push(format!("[TOOL ERROR {name}] {text}"));
                } else {
                    let text = preview_content_redacted(&msg["content"], 120);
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
    let mut kept: Vec<String> = Vec::new();
    let mut used = out.len();
    for line in lines.into_iter().rev() {
        if used + line.len() + 1 > max_chars {
            if (line.starts_with("[TOOL ERROR") || line.starts_with("[ASSISTANT ERROR"))
                && used + line.len() + 1 <= max_chars + 4000
            {
                used += line.len() + 1;
                kept.push(line);
            }
            continue;
        }
        used += line.len() + 1;
        kept.push(line);
    }
    kept.reverse();
    out.push_str(&kept.join("\n"));
    (out, message_count)
}

/// Use the session's active model connection so a local or private session is
/// never unexpectedly sent to a different cloud provider.
fn active_session_connection(agent: &Agent) -> Result<Connection, Error> {
    agent.connection.clone().ok_or_else(|| {
        "No active model in this session. Run /model to pick one first.".into()
    })
}

/// Run the active model over the current session branch to produce a structured
/// postmortem / triage Markdown document and save it (`0600`) under
/// `~/.typo/agent/feedback/`.
pub(crate) fn triage_session(
    agent: &Agent,
    focus: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<TriageReport, Error> {
    let Some(session) = agent.session.as_ref() else {
        return Err("Current session has no messages to triage yet.".into());
    };
    let branch: Vec<&Value> = session.branch_entries().collect();
    let (digest, message_count) = build_session_digest(branch.into_iter().rev(), 28_000);
    if message_count == 0 {
        return Err("Current session has no messages to triage yet.".into());
    }

    let conn = active_session_connection(agent)?;
    let model_used = format!("{}/{}", conn.provider, conn.model);
    let focus_note = if focus.trim().is_empty() {
        String::new()
    } else {
        format!("\nUser focus note: {}\n", redact_text(focus.trim()))
    };

    let system = "You are a senior engineering postmortem analyst reviewing an AI coding-agent session transcript from Typo. Identify concrete things that went wrong (tool failures, wasted loops, misunderstandings, UI/harness bugs, permission friction, wrong assumptions, or missed requirements). Never include secrets or credentials. Respond ONLY with a valid JSON object matching:\n{\"title\": string, \"suggestedSkillName\": string, \"suggestedSkillDescription\": string, \"markdown\": string}\n- `suggestedSkillName` must be lowercase kebab-case (e.g. `verify-before-claiming`).\n- `markdown` must be a crisp, ready-to-share Markdown document with sections: `# <title>`, `## Summary`, `## What Went Wrong`, `## Root Causes`, `## Recommended Fixes`, and `## Prevention Checklist`.";

    let user_msg = format!(
        "Triage everything that went wrong in this Typo session and produce a shareable postmortem document.{focus_note}\n\
         Workspace: {}\n\n\
         Transcript digest:\n{}",
        agent.settings.shell.cwd.display(),
        digest
    );

    let raw = run_one_shot(&conn, system, &user_msg, 3500, cancel)?;
    let parsed = parse_json_object(&raw)?;
    let title = redact_text(
        parsed["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Session feedback & triage"),
    );
    let raw_md = parsed["markdown"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Model did not return a `markdown` triage document.")?;
    let markdown = redact_text(raw_md);
    let suggested_skill_name = sanitize_skill_name(
        parsed["suggestedSkillName"]
            .as_str()
            .unwrap_or("session-lessons"),
    );
    let suggested_skill_description = redact_text(
        parsed["suggestedSkillDescription"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Prevent recurring issues identified during session triage."),
    );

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

/// Draft a reusable `SKILL.md` in memory (with canonical code-generated YAML
/// frontmatter) so the user can preview and approve it before writing to disk.
pub(crate) fn draft_prevention_skill(
    agent: &Agent,
    report: &TriageReport,
    skill_name: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<DraftSkill, Error> {
    let clean_name = sanitize_skill_name(skill_name);
    let conn = active_session_connection(agent)?;

    let system = "You write concise, high-signal Markdown skill instructions for Typo coding agents. Output ONLY the Markdown body (rules, checklist, and anti-patterns) with NO YAML frontmatter.";
    let user_msg = format!(
        "Turn this session triage report into reusable prevention instructions for skill `{clean_name}` so the coding agent avoids these mistakes in future sessions.\n\n\
         Description: {}\n\n\
         Triage report:\n{}",
        report.suggested_skill_description, report.markdown
    );

    let raw = run_one_shot(&conn, system, &user_msg, 2000, cancel)?;
    let body = strip_fences_and_frontmatter(&redact_text(&raw));
    let safe_desc = report
        .suggested_skill_description
        .replace(['\r', '\n'], " ")
        .replace('"', "'");
    let content = format!("---\nname: {clean_name}\ndescription: \"{safe_desc}\"\n---\n\n{body}\n");
    Ok(DraftSkill {
        name: clean_name,
        description: safe_desc,
        content,
    })
}

/// Resolve the destination path for a prevention skill, refusing untrusted
/// projects and symlinked directories/files.
pub(crate) fn resolve_skill_path(
    agent: &Agent,
    skill_name: &str,
    project_scope: bool,
) -> Result<PathBuf, Error> {
    let clean_name = sanitize_skill_name(skill_name);
    if project_scope && !agent.prompt_resources.trusted {
        return Err(
            "This project folder is not trusted. Run /trust first or save the skill to User scope."
                .into(),
        );
    }
    let root = if project_scope {
        agent.settings.shell.cwd.join(".pi").join("skills")
    } else {
        crate::resources::agent_dir()?.join("skills")
    };
    reject_symlink(&root)?;
    let dir = root.join(&clean_name);
    reject_symlink(&dir)?;
    let path = dir.join("SKILL.md");
    reject_symlink(&path)?;
    Ok(path)
}

/// Write a previously previewed skill to disk (`overwrite` must be explicitly
/// confirmed by the user when the file already exists).
pub(crate) fn write_prevention_skill(
    path: &Path,
    content: &str,
    overwrite: bool,
) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        reject_symlink(parent)?;
        fs::create_dir_all(parent)?;
    }
    reject_symlink(path)?;
    if overwrite {
        fs::write(path, content)?;
    } else {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        f.write_all(content.as_bytes())?;
    }
    Ok(())
}

fn reject_symlink(path: &Path) -> Result<(), Error> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(format!("Refusing to follow symlink at {}", path.display()).into());
    }
    Ok(())
}

fn save_feedback_doc(title: &str, markdown: &str) -> Result<PathBuf, Error> {
    let dir = crate::resources::agent_dir()?.join("feedback");
    fs::create_dir_all(&dir)?;
    let ts = crate::session::millis();
    let slug = sanitize_skill_name(title);
    let path = dir.join(format!("feedback-{ts}-{slug}.md"));
    write_private_file(&path, markdown.as_bytes())?;
    Ok(path)
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(bytes)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes)?;
        Ok(())
    }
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

fn strip_fences_and_frontmatter(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(rest) = s
        .strip_prefix("```markdown")
        .or_else(|| s.strip_prefix("```md"))
        .or_else(|| s.strip_prefix("```"))
    {
        s = rest.trim_start();
        if let Some(stripped) = s.strip_suffix("```") {
            s = stripped.trim();
        }
    }
    // Strip any model-emitted YAML frontmatter so our code-generated frontmatter is authoritative.
    if let Some(rest) = s.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---\n")
    {
        s = rest[end + 5..].trim();
    }
    s.to_owned()
}

fn run_one_shot(
    conn: &Connection,
    system: &str,
    user_prompt: &str,
    output_limit: u64,
    cancel: &crate::provider::Cancellation,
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
    let mut sink = Events::new(false);
    sink.cancel = cancel.clone();
    let (reply, _) = provider::complete(conn, &messages, &defs, &options, &mut stream, &sink)?;
    if reply["stopReason"].as_str() == Some("length") {
        return Err("Model response was truncated at output limit; try narrowing the focus with `/feedback triage <topic>`.".into());
    }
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

fn preview_content_redacted(content: &Value, max_chars: usize) -> String {
    if let Some(s) = content.as_str() {
        return truncate(&collapse(&redact_text(s)), max_chars);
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
        return truncate(&collapse(&redact_text(&buf)), max_chars);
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
    fn sanitizes_skill_names_and_strips_model_frontmatter() {
        assert_eq!(sanitize_skill_name("Fix Swift 6 @Sendable!"), "fix-swift-6-sendable");
        assert_eq!(sanitize_skill_name("   "), "session-lessons");

        let stripped = strip_fences_and_frontmatter(
            "```markdown\n---\nname: rogue\n---\n\n# Always verify\n```",
        );
        assert_eq!(stripped, "# Always verify");
    }

    #[test]
    fn digest_redacts_secrets_and_counts_messages() {
        let entries = vec![
            object! { type: "model_change", model: "x" },
            object! {
                type: "message",
                message: { role: "user", content: "Key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456" }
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
        let (digest, count) = build_session_digest(entries.iter(), 4000);
        assert_eq!(count, 2);
        assert!(!digest.contains("sk-ant-api03-abcdefghijklmnopqrstuvwxyz"));
        assert!(digest.contains("[TOOL ERROR bash] error: cannot find value"));
    }

    #[test]
    fn write_prevention_skill_refuses_overwrite_unless_confirmed() {
        let dir = std::env::temp_dir().join(format!(
            "typo-fb-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("demo").join("SKILL.md");
        write_prevention_skill(&path, "first", false).unwrap();
        assert!(write_prevention_skill(&path, "second", false).is_err());
        write_prevention_skill(&path, "second", true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        let _ = fs::remove_dir_all(&dir);
    }
}
