//! Freehand mode: minimal-harness execution inspired by Microsoft Research's
//! "Freehand: The Bitter Lesson Comes to Agent Harnesses" (arXiv:2612.02442).
//!
//! When enabled (`--freehand` or `/freehand`), Typo gives the model three primitives
//! and gets out of the way:
//! 1. A ~160-word descriptive prompt explaining only how the runtime works.
//! 2. A single shell tool (`bash` / `powershell`) with model-chosen timeouts.
//! 3. Self-managed context (`<session>.freehand.json`) with automatic rollback on
//!    API rejection, plus a one-line per-turn meter (`[harness] turn ...`).

use json::{JsonValue as Value, object};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

static INSTANCE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Result of adopting a model-edited context file.
#[derive(Clone, Debug)]
pub struct TranscriptEdit {
    pub harness_note: String,
    pub tui_notice: String,
}

/// Session-scoped Freehand mode state owned by `Agent`.
#[derive(Debug)]
pub struct FreehandState {
    pub enabled: bool,
    pub transcript_path: PathBuf,
    pub last_good_path: PathBuf,
    saved_sha: Option<String>,
    last_good_sha: Option<String>,
    saved_len: usize,
    pub edited_pending: bool,
    pub edit_count: u64,
    pub turn_count: u64,
    pub last_context_tokens: u64,
    pub total_input_tokens: u64,
    pub total_cached_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cost_usd: f64,
    started_at: Instant,
}

impl FreehandState {
    pub fn new(enabled: bool, session_path: Option<&Path>) -> Self {
        let (transcript_path, last_good_path) = derive_paths(session_path);
        Self {
            enabled,
            transcript_path,
            last_good_path,
            saved_sha: None,
            last_good_sha: None,
            saved_len: 0,
            edited_pending: false,
            edit_count: 0,
            turn_count: 0,
            last_context_tokens: 0,
            total_input_tokens: 0,
            total_cached_tokens: 0,
            total_output_tokens: 0,
            total_cost_usd: 0.0,
            started_at: Instant::now(),
        }
    }

    /// Re-bind transcript paths when the session file changes (e.g., `/new`, `/resume`, `/fork`).
    pub fn rebind_session(&mut self, session_path: Option<&Path>) {
        let (transcript_path, last_good_path) = derive_paths(session_path);
        self.transcript_path = transcript_path;
        self.last_good_path = last_good_path;
        self.saved_sha = None;
        self.last_good_sha = None;
        self.saved_len = 0;
        self.edited_pending = false;
    }

    fn file_label(&self) -> String {
        self.transcript_path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("freehand.json")
            .to_owned()
    }

    /// Descriptive ~160-word prompt describing only the minimal runtime contract.
    pub fn system_prompt(&self) -> String {
        let tool = if cfg!(windows) { "powershell" } else { "bash" };
        let path = self.transcript_path.display();
        format!(
            "You are a coding agent. You run inside a minimal framework: one loop that sends this conversation to you, executes the tools you call, and appends their results. Nothing else is decided for you. How you approach the task, how you use your context, and so on are all yours to manage. We do not restrict how you complete the task; your goal is to complete it as efficiently and accurately as possible, giving it your best effort.\n\
\n\
Tool: {tool} (you may set `timeout` in seconds per call; for long jobs you can also detach or set a longer timeout).\n\
\n\
Your editable context is stored in {path}. The framework writes it after every turn as `{{\"items\": [...]}}`. You can edit it to remove, shorten, or reorganize anything; if the file changes, your version is what gets sent next (and if the provider API rejects an edit, the framework reverts to the last accepted version and shows you the error). Good context management reduces overhead and removes irrelevant information so you stay focused and do better work. To view an image, add `{{\"type\": \"image_url\", \"image_url\": {{\"url\": \"data:<mime>;base64,<b64>\"}}}}` to a user message in {path}; you will see it on the next turn.\n\
\n\
After each turn the framework appends one `[harness]` line with the turn number, current context size, tokens and cost so far, and elapsed time. When the task is done, reply without calling a tool: that reply ends the task, so say what was produced and where."
        )
    }

    /// Filter tool definitions down to the single shell tool (`bash` / `powershell`).
    pub fn filter_definitions(definitions: &Value) -> Value {
        let preferred = if cfg!(windows) { "powershell" } else { "bash" };
        let mut out = Value::new_array();
        for def in definitions.members() {
            if def["function"]["name"].as_str() == Some(preferred) {
                let _ = out.push(def.clone());
                break;
            }
        }
        if out.is_empty() {
            for def in definitions.members() {
                if matches!(def["function"]["name"].as_str(), Some("bash" | "powershell")) {
                    let _ = out.push(def.clone());
                    break;
                }
            }
        }
        out
    }

    /// Persist `messages[1..]` (all non-system items) to `transcript_path`.
    /// When `good && !self.edited_pending`, also snapshots `last_good_path`.
    pub fn save_transcript(&mut self, messages: &Value, good: bool) {
        if !self.enabled {
            return;
        }
        let items = non_system_items(messages);
        let payload = object! { items: items.clone() };
        let raw = json::stringify_pretty(payload, 2);
        let digest = sha256_hex(raw.as_bytes());
        let need_main = self.saved_sha.as_deref() != Some(digest.as_str());
        let need_good =
            good && !self.edited_pending && self.last_good_sha.as_deref() != Some(digest.as_str());
        if !need_main && !need_good {
            return;
        }
        if let Some(parent) = self.transcript_path.parent() {
            let _ = create_private_dir(parent);
        }
        if need_main {
            if write_atomic_0600(&self.transcript_path, raw.as_bytes()).is_err() {
                return;
            }
            self.saved_sha = Some(digest.clone());
            self.saved_len = items.len();
        }
        if need_good && write_atomic_0600(&self.last_good_path, raw.as_bytes()).is_ok() {
            self.last_good_sha = Some(digest);
        }
    }

    /// Check whether `transcript_path` was modified since our last write.
    /// If so, adopt the edited items while preserving any tail items appended
    /// during the current turn (`messages[1 + saved_len..]`).
    pub fn adopt_if_edited(&mut self, messages: &mut Value) -> Option<TranscriptEdit> {
        if !self.enabled {
            return None;
        }
        let raw = fs::read(&self.transcript_path).ok()?;
        let digest = sha256_hex(&raw);
        if self.saved_sha.as_deref() == Some(digest.as_str()) {
            return None;
        }
        let label = self.file_label();
        let text = match std::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(err) => {
                self.saved_sha = Some(digest);
                return Some(parse_error_notice(&label, &err.to_string()));
            }
        };
        let parsed = match json::parse(text) {
            Ok(v) => v,
            Err(err) => {
                self.saved_sha = Some(digest);
                return Some(parse_error_notice(&label, &err.to_string()));
            }
        };
        let edited_items = if parsed.is_object() && parsed["items"].is_array() {
            parsed["items"].clone()
        } else if parsed.is_array() {
            parsed
        } else {
            self.saved_sha = Some(digest);
            return Some(parse_error_notice(
                &label,
                "expected {\"items\": [{...}, ...]}",
            ));
        };
        if let Err(reason) = validate_items(&edited_items) {
            self.saved_sha = Some(digest);
            return Some(parse_error_notice(&label, reason));
        }

        let system_msg = if !messages.is_empty() {
            messages[0].clone()
        } else {
            object! { role: "system", content: self.system_prompt() }
        };
        let current_non_system = non_system_items(messages);
        let split_at = self.saved_len.min(current_non_system.len());
        let old_slice: Vec<Value> = current_non_system.members().take(split_at).cloned().collect();
        let tail_slice: Vec<Value> = current_non_system.members().skip(split_at).cloned().collect();

        let before_items = old_slice.len();
        let after_items = edited_items.len();
        let before_chars = approx_chars(&old_slice);
        let after_chars = approx_chars(&edited_items.members().cloned().collect::<Vec<_>>());
        let kept_tail = tail_slice.len();

        let mut rebuilt = Value::new_array();
        let _ = rebuilt.push(system_msg);
        for item in edited_items.members() {
            let _ = rebuilt.push(item.clone());
        }
        for item in tail_slice {
            let _ = rebuilt.push(item);
        }
        *messages = rebuilt;
        self.saved_sha = Some(digest);
        self.saved_len = after_items;
        self.edited_pending = true;
        self.edit_count = self.edit_count.saturating_add(1);

        let kept = if kept_tail > 0 {
            format!("; kept {kept_tail} current-turn item(s) after them")
        } else {
            String::new()
        };
        let harness_note = format!(
            "[harness] loaded your edited {label} ({before_items} -> {after_items} items{kept})."
        );
        let tui_notice = format!(
            "Freehand: model edited {label} ({before_items} -> {after_items} items, ~{} -> ~{} chars)",
            format_compact(before_chars),
            format_compact(after_chars)
        );
        Some(TranscriptEdit {
            harness_note,
            tui_notice,
        })
    }

    /// Mark an edited transcript as accepted by the provider API and snapshot `last_good`.
    pub fn mark_accepted(&mut self, messages: &Value) {
        if !self.enabled {
            return;
        }
        self.edited_pending = false;
        self.save_transcript(messages, true);
    }

    /// Roll back to `last_good_path` if the provider API rejected a model-edited transcript.
    pub fn rollback_last_good(&mut self, messages: &mut Value, api_error: &str) -> Option<String> {
        if !self.enabled || !self.edited_pending {
            return None;
        }
        let raw = fs::read_to_string(&self.last_good_path).ok()?;
        let parsed = json::parse(&raw).ok()?;
        let items = if parsed.is_object() && parsed["items"].is_array() {
            parsed["items"].clone()
        } else {
            return None;
        };
        let label = self.file_label();
        let system_msg = if !messages.is_empty() {
            messages[0].clone()
        } else {
            object! { role: "system", content: self.system_prompt() }
        };
        let mut rebuilt = Value::new_array();
        let _ = rebuilt.push(system_msg);
        for item in items.members() {
            let _ = rebuilt.push(item.clone());
        }
        *messages = rebuilt;
        self.edited_pending = false;
        self.save_transcript(messages, false);
        Some(format!(
            "[harness] provider rejected your edited {label} ({api_error}); reverted to last accepted transcript (tool output from the editing turn was also dropped)."
        ))
    }

    /// Record turn usage and return the one-line `[harness]` meter string.
    pub fn record_turn_and_meter(
        &mut self,
        assistant: &Value,
        context_window: Option<u64>,
    ) -> String {
        self.turn_count = self.turn_count.saturating_add(1);
        let usage = &assistant["usage"];
        let inp = usage["input"].as_u64().unwrap_or(0);
        let cache_read = usage["cacheRead"].as_u64().unwrap_or(0);
        let cache_write = usage["cacheWrite"].as_u64().unwrap_or(0);
        let out = usage["output"].as_u64().unwrap_or(0);
        let cost = usage["cost"]["total"].as_f64().unwrap_or(0.0);

        let ctx = inp.saturating_add(cache_read).saturating_add(cache_write);
        if ctx > 0 {
            self.last_context_tokens = ctx;
        }
        self.total_input_tokens = self.total_input_tokens.saturating_add(ctx);
        self.total_cached_tokens = self.total_cached_tokens.saturating_add(cache_read);
        self.total_output_tokens = self.total_output_tokens.saturating_add(out);
        self.total_cost_usd += cost;

        let window = context_window
            .filter(|&w| w > 0)
            .map(|w| format!(" / {}", format_commas(w)))
            .unwrap_or_default();
        let cost_part = if self.total_cost_usd > 0.0 {
            if self.total_cost_usd < 0.001 {
                format!(" | {}", crate::usage::money(self.total_cost_usd))
            } else {
                format!(" | ${:.2}", self.total_cost_usd)
            }
        } else {
            String::new()
        };
        let mins = self.started_at.elapsed().as_secs_f64() / 60.0;
        format!(
            "[harness] turn {} | context {}{} tokens | total in {} (cached {}) out {}{} | {:.1} min elapsed",
            self.turn_count,
            format_commas(self.last_context_tokens),
            window,
            format_commas(self.total_input_tokens),
            format_commas(self.total_cached_tokens),
            format_commas(self.total_output_tokens),
            cost_part,
            mins
        )
    }

    /// Human-readable status summary for `/freehand status`.
    pub fn status_summary(&self) -> String {
        let state = if self.enabled { "ON" } else { "OFF" };
        format!(
            "Freehand mode: {state}\n  Transcript: {}\n  Turns: {} · Context edits: {} · Last context: {} tokens",
            self.transcript_path.display(),
            self.turn_count,
            self.edit_count,
            format_commas(self.last_context_tokens),
        )
    }
}

fn derive_paths(session_path: Option<&Path>) -> (PathBuf, PathBuf) {
    if let Some(p) = session_path
        && !p.as_os_str().is_empty()
    {
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("session");
        let dir = p.parent().unwrap_or_else(|| Path::new("."));
        return (
            dir.join(format!("{stem}.freehand.json")),
            dir.join(format!("{stem}.freehand.last_good.json")),
        );
    }
    let pid = std::process::id();
    let seq = INSTANCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let base = crate::resources::agent_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join(format!("typo-freehand-{pid}")));
    let dir = base.join("freehand");
    (
        dir.join(format!("ephemeral-{pid}-{seq}.freehand.json")),
        dir.join(format!("ephemeral-{pid}-{seq}.freehand.last_good.json")),
    )
}

fn validate_items(items: &Value) -> Result<(), &'static str> {
    for item in items.members() {
        if !item.is_object() {
            return Err("each item must be a JSON object");
        }
        let Some(role) = item["role"].as_str() else {
            return Err("each item must have a string \"role\"");
        };
        if !matches!(role, "user" | "assistant" | "tool" | "system") {
            return Err("item \"role\" must be one of user, assistant, tool, or system");
        }
        let content = &item["content"];
        if !(content.is_null()
            || content.is_string()
            || (content.is_array() && content.members().all(|part| part.is_object())))
        {
            return Err("item \"content\" must be a string, null, or array of content objects");
        }
    }
    Ok(())
}

fn non_system_items(messages: &Value) -> Value {
    let mut items = Value::new_array();
    for msg in messages.members().skip(1) {
        let _ = items.push(msg.clone());
    }
    items
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_atomic_0600(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let seq = INSTANCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

fn approx_chars(items: &[Value]) -> usize {
    items.iter().map(|v| v.dump().len()).sum()
}

fn parse_error_notice(label: &str, err: &str) -> TranscriptEdit {
    let harness_note = format!(
        "[harness] {label} was edited but could not be loaded ({err}); the previous transcript is used."
    );
    TranscriptEdit {
        harness_note: harness_note.clone(),
        tui_notice: harness_note,
    }
}

fn format_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_compact(n: usize) -> String {
    if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_definitions_keeps_only_shell_tool() {
        let defs = json::array![
            object! { "type": "function", function: { name: "read" } },
            object! { "type": "function", function: { name: "bash" } },
            object! { "type": "function", function: { name: "edit" } },
            object! { "type": "function", function: { name: "write" } },
        ];
        let filtered = FreehandState::filter_definitions(&defs);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0]["function"]["name"], "bash");
    }

    #[test]
    fn save_adopt_and_rollback_transcript_roundtrip() {
        let dir = std::env::temp_dir().join(format!("typo-freehand-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let sess = dir.join("test.jsonl");
        let mut fh = FreehandState::new(true, Some(&sess));

        let mut msgs = json::array![
            object! { role: "system", content: "sys" },
            object! { role: "user", content: "first" },
            object! { role: "assistant", content: "huge noisy output" },
        ];
        fh.save_transcript(&msgs, true);
        assert!(fh.adopt_if_edited(&mut msgs).is_none());

        // Simulate model pruning the noisy output via bash and appending a mid-turn item.
        msgs.push(object! { role: "user", content: "mid-turn tail" }).unwrap();
        let edited = object! {
            items: json::array![
                object! { role: "user", content: "first" },
                object! { role: "assistant", content: "short" },
            ]
        };
        fs::write(&fh.transcript_path, json::stringify_pretty(edited, 2)).unwrap();

        let notice = fh.adopt_if_edited(&mut msgs).expect("should adopt edit");
        assert!(notice.harness_note.contains("test.freehand.json"));
        assert!(notice.harness_note.contains("2 -> 2 items; kept 1 current-turn item(s)"));
        assert!(fh.edited_pending);
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[2]["content"], "short");
        assert_eq!(msgs[3]["content"], "mid-turn tail");

        // Malformed content shape is rejected without setting edited_pending.
        let rolled = fh.rollback_last_good(&mut msgs, "400 bad tool pair");
        assert!(rolled.is_some());
        assert!(!fh.edited_pending);
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["content"], "huge noisy output");

        let bad = object! { items: json::array![object! { role: "user", content: 12345 }] };
        fs::write(&fh.transcript_path, json::stringify_pretty(bad, 2)).unwrap();
        let err_notice = fh.adopt_if_edited(&mut msgs).expect("should report validation error");
        assert!(err_notice.harness_note.contains("could not be loaded"));
        assert!(!fh.edited_pending);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn meter_formats_tokens_cost_and_window() {
        let mut fh = FreehandState::new(true, None);
        let assistant = object! {
            usage: {
                input: 12000,
                cacheRead: 6000,
                cacheWrite: 420,
                output: 800,
                cost: { total: 0.14 }
            }
        };
        let line = fh.record_turn_and_meter(&assistant, Some(200_000));
        assert!(line.contains("[harness] turn 1"));
        assert!(line.contains("context 18,420 / 200,000 tokens"));
        assert!(line.contains("cached 6,000"));
        assert!(line.contains("$0.14"));
    }
}
