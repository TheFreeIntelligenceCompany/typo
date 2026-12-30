//! Optional periodic & on-demand session journal with cheap-model summarization
//! and terminal-native ANSI + HTML visualization.
//!
//! Disabled by default. Enable with `/journal on` or in `settings.json`, or run on demand
//! via `/journal now`, `/journal html`,
//! or from the CLI via `typo journal [--since 15m|1h|24h|7d] [--model P/M] [--html [FILE]]`.

use crate::{
    Error,
    catalog::{self, ProviderRegistrations},
    connection::Connection,
    events::Events,
    provider::{self, Cancellation},
    resources,
    stream::Stream,
};
use json::{JsonValue as Value, object};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

const HELP: &str = "typo journal [--since 15m|1h|24h|7d|all] [--model PROVIDER/MODEL] [--html [FILE]] [--json] [--dir SESSIONS]

Read recent activity from all sessions in the selected window. Without `--model`, create a local
summary. With `--model`, send session excerpts to that explicitly selected provider. Save the
journal entry under `~/.typo/agent/journal/` and render a terminal status card (or HTML dashboard).

Options:
  --since WINDOW     Time window to summarize: e.g. 15m, 30m, 1h, 24h, 7d, all (default: 1h)
  --model P/M        Explicitly send session excerpts to PROVIDER/MODEL; FreePi requires an active FreePi session
  --html [FILE]      Also export a self-contained HTML dashboard (default: ~/.typo/agent/journal/latest.html)
  --json             Print the structured journal snapshot as JSON
  --dir SESSIONS     Override sessions directory
  -h, --help         Show this help
";

const MIN_MS: u64 = 60_000;
const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 86_400_000;
const MAX_TRANSCRIPT_CHARS: usize = 14_000;

/// Preferred cheap models per provider, ordered cheapest/fastest first.
const CHEAP_CANDIDATES: &[(&str, &[&str])] = &[
    (
        "openrouter",
        &[
            "anthropic/claude-haiku-4.5",
            "anthropic/claude-3.5-haiku",
            "openai/gpt-4o-mini",
            "google/gemini-2.5-flash-lite",
            "google/gemini-2.5-flash",
        ],
    ),
    (
        "anthropic",
        &[
            "claude-haiku-4-5",
            "claude-haiku-4-5-20251001",
            "claude-3-5-haiku-latest",
            "claude-3-5-haiku-20241022",
        ],
    ),
    ("openai", &["gpt-4o-mini", "gpt-4.1-mini", "gpt-5-mini"]),
    (
        "google",
        &["gemini-2.5-flash-lite", "gemini-2.5-flash", "gemini-2.0-flash"],
    ),
    ("free-pi", &["particle", "gemini-2.5-flash"]),
];

#[derive(Clone, Debug)]
pub struct JournalConfig {
    pub enabled: bool,
    pub interval_minutes: u64,
    pub model: Option<String>,
}

impl Default for JournalConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_minutes: 15,
            model: None,
        }
    }
}

impl JournalConfig {
    pub fn from_settings(settings: &Value) -> Self {
        let j = &settings["journal"];
        let enabled = j["enabled"].as_bool().unwrap_or(false);
        let interval_minutes = j["intervalMinutes"]
            .as_u64()
            .filter(|&m| (1..=1440).contains(&m))
            .unwrap_or(15);
        let model = j["model"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
            .map(str::to_owned);
        Self {
            enabled,
            interval_minutes,
            model,
        }
    }

    pub fn load() -> Self {
        let Ok(dir) = resources::agent_dir() else {
            return Self::default();
        };
        let path = dir.join("settings.json");
        let Ok(text) = resources::read_regular(&path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()) else {
            return Self::default();
        };
        let Ok(parsed) = json::parse(&text) else {
            return Self::default();
        };
        Self::from_settings(&parsed)
    }

    pub fn save(&self) -> Result<(), Error> {
        resources::update_global_settings(|s| {
            if !s["journal"].is_object() {
                s["journal"] = Value::new_object();
            }
            s["journal"]["enabled"] = self.enabled.into();
            s["journal"]["intervalMinutes"] = self.interval_minutes.into();
            match &self.model {
                Some(m) => s["journal"]["model"] = m.as_str().into(),
                None => {
                    s["journal"].remove("model");
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct ActivityStats {
    pub sessions: usize,
    pub turns: usize,
    pub tool_calls: usize,
    pub errors: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub tools: BTreeMap<String, usize>,
    pub files: Vec<String>,
    pub projects: Vec<String>,
    pub transcript_excerpt: String,
    pub latest_ts_ms: u64,
}

#[derive(Clone, Debug)]
pub struct JournalSummary {
    pub generated_at_ms: u64,
    pub window_label: String,
    pub model_used: String,
    pub headline: String,
    pub completed: Vec<String>,
    pub in_progress: Vec<String>,
    pub next_steps: Vec<String>,
    pub waiting_on_user: Vec<String>,
    pub notable_decisions: Vec<String>,
    pub stats: ActivityStats,
}

impl JournalSummary {
    /// Every piece of text here was written by a model or read from a file, and is printed.
    fn without_controls(mut self) -> Self {
        let clean = |text: &mut String| *text = crate::interactive::strip_ansi_and_controls(text, false);
        clean(&mut self.window_label);
        clean(&mut self.model_used);
        clean(&mut self.headline);
        for list in [
            &mut self.completed,
            &mut self.in_progress,
            &mut self.next_steps,
            &mut self.waiting_on_user,
            &mut self.notable_decisions,
            &mut self.stats.files,
            &mut self.stats.projects,
        ] {
            list.iter_mut().for_each(clean);
        }
        self
    }

    pub fn to_json(&self) -> Value {
        let mut tools = Value::new_object();
        for (k, v) in &self.stats.tools {
            tools[k.as_str()] = (*v as u64).into();
        }
        object! {
            generatedAtMs: self.generated_at_ms,
            window: self.window_label.as_str(),
            model: self.model_used.as_str(),
            headline: self.headline.as_str(),
            completed: self.completed.clone(),
            inProgress: self.in_progress.clone(),
            nextSteps: self.next_steps.clone(),
            waitingOnUser: self.waiting_on_user.clone(),
            notableDecisions: self.notable_decisions.clone(),
            stats: {
                sessions: self.stats.sessions as u64,
                turns: self.stats.turns as u64,
                toolCalls: self.stats.tool_calls as u64,
                errors: self.stats.errors as u64,
                inputTokens: self.stats.input_tokens,
                outputTokens: self.stats.output_tokens,
                tools: tools,
                files: self.stats.files.clone(),
                projects: self.stats.projects.clone(),
            }
        }
    }

    pub fn from_json(val: &Value) -> Option<Self> {
        let headline = val["headline"].as_str()?.to_owned();
        let str_list = |v: &Value| -> Vec<String> {
            v.members()
                .filter_map(|m| m.as_str().map(str::trim).filter(|s| !s.is_empty()))
                .map(str::to_owned)
                .collect()
        };
        let mut tools = BTreeMap::new();
        for (k, v) in val["stats"]["tools"].entries() {
            tools.insert(k.to_owned(), v.as_usize().unwrap_or(0));
        }
        let waiting = {
            let w = str_list(&val["waitingOnUser"]);
            if w.is_empty() {
                str_list(&val["blockers"])
            } else {
                w
            }
        };
        Some(Self {
            generated_at_ms: val["generatedAtMs"].as_u64().unwrap_or(0),
            window_label: val["window"].as_str().unwrap_or("15m").to_owned(),
            model_used: val["model"].as_str().unwrap_or("local").to_owned(),
            headline,
            completed: str_list(&val["completed"]),
            in_progress: str_list(&val["inProgress"]),
            next_steps: str_list(&val["nextSteps"]),
            waiting_on_user: waiting,
            notable_decisions: str_list(&val["notableDecisions"]),
            stats: ActivityStats {
                sessions: val["stats"]["sessions"].as_usize().unwrap_or(0),
                turns: val["stats"]["turns"].as_usize().unwrap_or(0),
                tool_calls: val["stats"]["toolCalls"].as_usize().unwrap_or(0),
                errors: val["stats"]["errors"].as_usize().unwrap_or(0),
                input_tokens: val["stats"]["inputTokens"].as_u64().unwrap_or(0),
                output_tokens: val["stats"]["outputTokens"].as_u64().unwrap_or(0),
                tools,
                files: str_list(&val["stats"]["files"]),
                projects: str_list(&val["stats"]["projects"]),
                transcript_excerpt: String::new(),
                latest_ts_ms: val["generatedAtMs"].as_u64().unwrap_or(0),
            },
        }.without_controls())
    }
}

pub fn parse_window(text: &str) -> Result<(Option<u64>, String), Error> {
    let trimmed = text.trim().to_ascii_lowercase();
    if trimmed == "all" {
        return Ok((None, "all".to_owned()));
    }
    if trimmed.len() < 2 {
        return Err(format!("Invalid window `{text}`: use e.g. 10m, 15m, 1h, 24h, 7d, or all").into());
    }
    let split = trimmed.char_indices().next_back().map_or(0, |(index, _)| index);
    let (num_str, unit) = trimmed.split_at(split);
    let n: u64 = num_str
        .parse()
        .ok()
        .filter(|&v| v > 0)
        .ok_or_else(|| format!("Invalid window `{text}`: use e.g. 10m, 15m, 1h, 24h, 7d, or all"))?;
    let ms = match unit {
        "m" => n.saturating_mul(MIN_MS),
        "h" => n.saturating_mul(HOUR_MS),
        "d" => n.saturating_mul(DAY_MS),
        _ => {
            return Err(
                format!("Invalid window `{text}`: use m, h, or d (e.g. 15m, 1h, 24h), or all")
                    .into(),
            );
        }
    };
    Ok((Some(ms), trimmed))
}

/// The folder sessions are written to, by the same precedence as at startup: environment, then
/// a trusted project's settings, then global settings, then the agent directory.
pub(crate) fn sessions_dir() -> Result<PathBuf, Error> {
    for name in ["TYPO_SESSION_DIR", "PI_CODING_AGENT_SESSION_DIR"] {
        if let Some(dir) = std::env::var_os(name).filter(|d| !d.is_empty()) {
            return Ok(PathBuf::from(dir));
        }
    }
    let cwd = std::env::current_dir()?;
    let agent = resources::agent_dir()?;
    let global = resources::runtime_settings(&agent);
    let local = crate::startup_session::project_session_dir(None, &cwd, &agent, &global)?;
    if let Some(dir) = local.as_deref().or_else(|| global["sessionDir"].as_str()).filter(|d| !d.is_empty()) {
        return crate::path_input::resolve(&cwd, &crate::path_input::normalize(dir)?);
    }
    Ok(resources::agent_dir()?.join("sessions"))
}

pub fn journal_dir() -> Result<PathBuf, Error> {
    Ok(resources::agent_dir()?.join("journal"))
}

fn session_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("jsonl") && path.is_file() {
            files.push(path);
        } else if path.is_dir()
            && let Ok(sub) = fs::read_dir(&path)
        {
            for item in sub.flatten() {
                let p = item.path();
                if p.extension().and_then(|e| e.to_str()) == Some("jsonl") && p.is_file() {
                    files.push(p);
                }
            }
        }
    }
    files.sort_by_key(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .map(std::cmp::Reverse)
    });
    files
}

fn short_text(s: &str, max_chars: usize) -> String {
    let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = clean.chars().count();
    if count <= max_chars {
        clean
    } else {
        let cut: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn extract_content_text(content: &Value) -> String {
    if let Some(s) = content.as_str() {
        return s.to_owned();
    }
    let mut parts = Vec::new();
    for item in content.members() {
        if item["type"].as_str() == Some("text")
            && let Some(t) = item["text"].as_str()
        {
            parts.push(t);
        }
    }
    parts.join("\n")
}

/// Collect activity statistics and a compact transcript excerpt from session `.jsonl` files
/// within `window_ms` (or all sessions if `None`).
pub fn collect_from_sessions(dir: &Path, window_ms: Option<u64>) -> ActivityStats {
    collect_from_files(session_files(dir), window_ms, None)
}

/// Collect only messages attributed to `provider` from one persisted session.
/// Entries without provider attribution are omitted to avoid crossing accounts.
pub(crate) fn collect_for_provider(
    path: &Path,
    window_ms: Option<u64>,
    provider: &str,
) -> ActivityStats {
    collect_from_files(vec![path.to_owned()], window_ms, Some(provider))
}

/// Add one session's lines, in order, dropping its oldest ones when the excerpt has no room.
fn keep_newest(excerpt: &mut Vec<String>, used: &mut usize, mut session: Vec<String>) {
    let mut start = session.len();
    while start > 0 && *used + session[start - 1].len() < MAX_TRANSCRIPT_CHARS {
        start -= 1;
        *used += session[start].len() + 1;
    }
    excerpt.extend(session.drain(start..));
}

/// A saved `/undo` or `/workflow run` as an excerpt line: what it did to the files.
fn command_line(entry: &Value) -> Option<String> {
    matches!(entry["customType"].as_str(), Some("undo" | "workflow")).then(|| {
        format!("USER COMMAND: {}", short_text(&extract_content_text(&entry["content"]), 1000))
    })
}

fn collect_from_files(
    paths: Vec<PathBuf>,
    window_ms: Option<u64>,
    only_provider: Option<&str>,
) -> ActivityStats {
    let now = crate::bus::now_ms();
    let cutoff = window_ms.map(|w| now.saturating_sub(w));
    let mut stats = ActivityStats::default();
    let mut files_seen: BTreeSet<String> = BTreeSet::new();
    let mut projects_seen: BTreeSet<String> = BTreeSet::new();
    let mut excerpt_lines: Vec<String> = Vec::new();
    let mut excerpt_chars = 0usize;

    for path in paths {
        if let Some(cut) = cutoff
            && let Ok(meta) = fs::metadata(&path)
            && let Ok(modified) = meta.modified()
            && let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH)
            && (dur.as_millis() as u64) < cut
        {
            continue;
        }
        // One bad byte, such as a last line cut mid-character, must not drop the whole session.
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut session_lines: Vec<String> = Vec::new();
        let mut session_had_activity = false;
        let mut session_cwd = String::new();
        let mut current_provider: Option<String> = None;
        let mut pending_user: Option<String> = None;

        for line in text.lines() {
            let Ok(entry) = json::parse(line) else {
                continue;
            };
            if entry["type"].as_str() == Some("session") {
                if let Some(cwd) = entry["cwd"].as_str() {
                    session_cwd = cwd.to_owned();
                }
                continue;
            }
            if entry["type"].as_str() == Some("model_change") {
                current_provider = entry["provider"].as_str().map(str::to_owned);
                pending_user = None;
                continue;
            }
            let ts = entry["timestamp"]
                .as_u64()
                .or_else(|| {
                    entry["timestamp"]
                        .as_str()
                        .and_then(crate::session::parse_timestamp)
                })
                .unwrap_or(0);
            if let Some(cut) = cutoff
                && ts > 0
                && ts < cut
            {
                continue;
            }
            let msg = &entry["message"];
            let role = msg["role"].as_str().unwrap_or("");
            if role == "assistant" {
                current_provider = msg["provider"].as_str().map(str::to_owned);
            }
            if role == "user" && only_provider.is_some() {
                // A router can change providers without recording model_change.
                // Wait for the reply to identify which provider saw this prompt.
                let body = extract_content_text(&msg["content"]);
                let trimmed = body.trim();
                pending_user = (!trimmed.is_empty()).then(|| short_text(trimmed, 240));
                continue;
            }
            let other = only_provider.is_some_and(|wanted| current_provider.as_deref() != Some(wanted));
            // An undo holds only file names, and may take back what any provider's model did.
            if let Some(line) = command_line(&entry).filter(|_| !other || entry["customType"] == "undo") {
                session_had_activity = true;
                stats.turns += 1;
                session_lines.push(line);
                continue;
            }
            if other {
                if role == "assistant" {
                    pending_user = None;
                }
                continue;
            }
            if ts > stats.latest_ts_ms {
                stats.latest_ts_ms = ts;
            }
            match role {
                "user" => {
                    let body = extract_content_text(&msg["content"]);
                    let trimmed = body.trim();
                    if !trimmed.is_empty() {
                        session_had_activity = true;
                        stats.turns += 1;
                        let snippet = format!("USER: {}", short_text(trimmed, 240));
                        session_lines.push(snippet);
                    }
                }
                "assistant" => {
                    session_had_activity = true;
                    if let Some(user) = pending_user.take() {
                        stats.turns += 1;
                        let snippet = format!("USER: {user}");
                        session_lines.push(snippet);
                    }
                    stats.input_tokens += msg["usage"]["input"].as_u64().unwrap_or(0);
                    stats.output_tokens += msg["usage"]["output"].as_u64().unwrap_or(0);
                    let body = extract_content_text(&msg["content"]);
                    let trimmed = body.trim();
                    if !trimmed.is_empty() {
                        let snippet = format!("ASSISTANT: {}", short_text(trimmed, 280));
                        session_lines.push(snippet);
                    }
                    for item in msg["content"].members() {
                        if item["type"].as_str() == Some("toolCall") {
                            let name = item["name"].as_str().unwrap_or("tool");
                            stats.tool_calls += 1;
                            *stats.tools.entry(name.to_owned()).or_insert(0) += 1;
                            for key in ["path", "file_path", "Path", "TargetFile"] {
                                if let Some(fp) = item["arguments"][key].as_str() {
                                    let p = fp.trim();
                                    if !p.is_empty() {
                                        files_seen.insert(p.to_owned());
                                    }
                                }
                            }
                        }
                    }
                }
                "toolResult" => {
                    if msg["isError"].as_bool() == Some(true) {
                        stats.errors += 1;
                    }
                }
                _ => {}
            }
        }
        keep_newest(&mut excerpt_lines, &mut excerpt_chars, session_lines);
        if session_had_activity {
            stats.sessions += 1;
            if !session_cwd.is_empty() {
                projects_seen.insert(session_cwd);
            }
        }
    }

    stats.files = files_seen.into_iter().take(20).collect();
    stats.projects = projects_seen.into_iter().take(8).collect();
    stats.transcript_excerpt = excerpt_lines.join("\n");
    stats
}

/// Also collect from live in-memory chat messages (e.g. when running with `--no-session`).
pub fn collect_from_messages(messages: &Value, cwd: &Path) -> ActivityStats {
    let mut stats = ActivityStats {
        sessions: 1,
        projects: vec![cwd.display().to_string()],
        latest_ts_ms: crate::bus::now_ms(),
        ..ActivityStats::default()
    };
    let mut files_seen: BTreeSet<String> = BTreeSet::new();
    let mut excerpt_lines: Vec<String> = Vec::new();
    let mut excerpt_chars = 0usize;
    let mut session_lines: Vec<String> = Vec::new();

    for msg in messages.members().skip(1) {
        let role = msg["role"].as_str().unwrap_or("");
        match role {
            "user" => {
                let text = extract_content_text(&msg["content"]);
                if !text.trim().is_empty() {
                    stats.turns += 1;
                    let line = format!("USER: {}", short_text(&text, 240));
                    session_lines.push(line);
                }
            }
            "assistant" => {
                let text = extract_content_text(&msg["content"]);
                if !text.trim().is_empty() {
                    let line = format!("ASSISTANT: {}", short_text(&text, 280));
                    session_lines.push(line);
                }
                for tc in msg["tool_calls"].members() {
                    if let Some(name) = tc["function"]["name"].as_str() {
                        stats.tool_calls += 1;
                        *stats.tools.entry(name.to_owned()).or_insert(0) += 1;
                        if let Some(raw_args) = tc["function"]["arguments"].as_str()
                            && let Ok(parsed) = json::parse(raw_args)
                        {
                            for key in ["path", "file_path", "Path", "TargetFile"] {
                                if let Some(fp) = parsed[key].as_str()
                                    && !fp.trim().is_empty()
                                {
                                    files_seen.insert(fp.trim().to_owned());
                                }
                            }
                        }
                    }
                }
            }
            "tool" => {
                if msg["is_error"].as_bool() == Some(true) {
                    stats.errors += 1;
                }
            }
            _ => {}
        }
    }
    keep_newest(&mut excerpt_lines, &mut excerpt_chars, session_lines);
    stats.files = files_seen.into_iter().take(20).collect();
    stats.transcript_excerpt = excerpt_lines.join("\n");
    stats
}

/// Resolve a summary model without selecting a provider other than the active one.
/// A CLI override is explicit, but FreePi is reserved for an explicitly active FreePi session.
fn summary_model_allowed(spec: &str, active_provider: Option<&str>, explicit_cli: bool) -> bool {
    let Some((provider, _)) = spec.split_once('/') else {
        return false;
    };
    let provider = provider.trim();
    if crate::freepi::is_freepi_provider(provider)
        && !active_provider.is_some_and(crate::freepi::is_freepi_provider)
    {
        return false;
    }
    active_provider == Some(provider) || (explicit_cli && active_provider.is_none())
}

pub fn resolve_summary_connection(
    override_model: Option<&str>,
    config: &JournalConfig,
    preferred_provider: Option<&str>,
    fallback_current: Option<(&str, &str)>,
    providers: &ProviderRegistrations,
) -> Option<(Connection, String)> {
    let active_provider = preferred_provider;
    if let Some(spec) = override_model {
        if !summary_model_allowed(spec, active_provider, true) {
            return None;
        }
        let (prov, model) = spec.split_once('/')?;
        let prov = prov.trim();
        let model = model.trim();
        if let Ok(conn) = Connection::load(prov, model, None, providers) {
            return Some((conn, format!("{prov}/{model}")));
        }
        return None;
    }
    if let Some(spec) = config.model.as_deref() {
        if !summary_model_allowed(spec, active_provider, false) {
            return None;
        }
        let (prov, model) = spec.split_once('/')?;
        let prov = prov.trim();
        let model = model.trim();
        if let Ok(conn) = Connection::load(prov, model, None, providers) {
            return Some((conn, format!("{prov}/{model}")));
        }
        return None;
    }

    // Without a known active provider, do not probe other configured accounts.
    let preferred = active_provider?;
    let available = catalog::available(providers).unwrap_or_default();
    if let Some((_, candidates)) = CHEAP_CANDIDATES.iter().find(|(p, _)| *p == preferred) {
        for &cand in *candidates {
            let known = available.iter().any(|m| {
                m["provider"].as_str() == Some(preferred) && m["id"].as_str() == Some(cand)
            });
            if known && let Ok(conn) = Connection::load(preferred, cand, None, providers) {
                return Some((conn, format!("{preferred}/{cand}")));
            }
        }
    }

    // Fall back only to the active provider's current model.
    if let Some((prov, model)) = fallback_current.filter(|(p, _)| *p == preferred && *p != crate::claude_code::PROVIDER)
        && let Ok(conn) = Connection::load(prov, model, None, providers)
    {
        return Some((conn, format!("{prov}/{model}")));
    }

    None
}

fn summarize_with_model(
    conn: &Connection,
    model_label: &str,
    window_label: &str,
    stats: ActivityStats,
    cancel: &Cancellation,
) -> Result<JournalSummary, Error> {
    let system_text = "You are a sharp engineering journal summarizer helping a user catch up after stepping away. Read the session transcript and respond with ONLY a JSON object (no markdown fences) with these keys:\n\
{\n\
  \"headline\": \"1 clear sentence explaining where things stand overall\",\n\
  \"completed\": [\"Specific explanation of what was actually accomplished, changed, or verified (max 5)\"],\n\
  \"in_progress\": [\"What is actively being worked on right now and its current state (max 3)\"],\n\
  \"next_steps\": [\"Concrete next actions queued up (max 3)\"],\n\
  \"waiting_on_user\": [\"Anything blocked on the user: decisions, approvals, credentials, or clarifications (max 3)\"],\n\
  \"notable_decisions\": [\"Any unexpected or non-obvious decisions, assumptions, shortcuts, workarounds, or scope choices the model made on its own that the user should review (max 4)\"]\n\
}\n\
The transcript is an excerpt: a line that ends in … was shortened by the journal, not by the model, so never report it as cut off. USER COMMAND lines say what the user's own /undo or /workflow did to files. Work a later /undo took back is gone: say that it was undone, and do not list it as completed, pending or to be committed.\n\
Be factual, plain-English, specific about files/features, and concise. Use empty arrays when a section has nothing to report.";

    let user_prompt = format!(
        "Window: {window_label}\nSessions: {} | Turns: {} | Tool calls: {} | Errors: {}\nProjects: {}\nFiles touched: {}\n\nTranscript excerpt:\n{}",
        stats.sessions,
        stats.turns,
        stats.tool_calls,
        stats.errors,
        if stats.projects.is_empty() {
            "(none)".to_owned()
        } else {
            stats.projects.join(", ")
        },
        if stats.files.is_empty() {
            "(none)".to_owned()
        } else {
            stats.files.join(", ")
        },
        stats.transcript_excerpt
    );

    let messages = json::array![
        object! { role: "system", content: system_text },
        object! { role: "user", content: user_prompt.as_str() }
    ];
    let mut stream = Stream::default();
    let mut events = Events::new(false);
    events.cancel = cancel.clone();
    let options = provider::RequestOptions {
        observer: None,
        message_start: None,
        output_limit: 2048,
        block_images: true,
        cache_retention: Some("none"),
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    };
    let (reply, reason) = provider::complete(
        conn,
        &messages,
        &Value::new_array(),
        &options,
        &mut stream,
        &mut events,
    )?;
    let raw_text = extract_content_text(&reply["content"]);
    check_reply(&raw_text, &reason)?;
    Ok(parse_summary_reply(
        &raw_text,
        model_label,
        window_label,
        stats,
    ))
}

/// A reply that is empty or was cut off is not a summary, so it is not saved as one.
fn check_reply(raw: &str, reason: &str) -> Result<(), Error> {
    let text = raw.trim();
    let text = text.strip_prefix("```json").or_else(|| text.strip_prefix("```")).unwrap_or(text);
    let text = text.trim_end_matches("```").trim();
    let problem = if reason == "length" {
        "stopped at its output limit before finishing"
    } else if text.is_empty() {
        "returned no text"
    } else if text.starts_with('{') && text.rfind('}').is_none_or(|end| json::parse(&text[..=end]).is_err()) {
        "returned a summary that cannot be read"
    } else {
        return Ok(());
    };
    Err(format!("the model {problem}. Try again, or choose another model with --model.").into())
}

fn parse_summary_reply(
    raw: &str,
    model_label: &str,
    window_label: &str,
    stats: ActivityStats,
) -> JournalSummary {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim_end_matches("```").trim())
        .unwrap_or(trimmed);
    let json_slice = match (stripped.find('{'), stripped.rfind('}')) {
        (Some(start), Some(end)) if end > start => &stripped[start..=end],
        _ => stripped,
    };
    let parsed = json::parse(json_slice).ok();
    let list = |key: &str| -> Vec<String> {
        parsed
            .as_ref()
            .map(|p| {
                p[key]
                    .members()
                    .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let headline = parsed
        .as_ref()
        .and_then(|p| p["headline"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let first = stripped
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with("```") && *l != "{")
                .unwrap_or("Session activity recorded.");
            short_text(first, 140)
        });
    JournalSummary {
        generated_at_ms: crate::bus::now_ms(),
        window_label: window_label.to_owned(),
        model_used: model_label.to_owned(),
        headline,
        completed: list("completed"),
        in_progress: list("in_progress"),
        next_steps: list("next_steps"),
        waiting_on_user: {
            let w = list("waiting_on_user");
            if w.is_empty() { list("blockers") } else { w }
        },
        notable_decisions: list("notable_decisions"),
        stats,
    }
    .without_controls()
}

/// Deterministic fallback when no model is authenticated or there are zero turns.
fn deterministic_summary(window_label: &str, stats: ActivityStats) -> JournalSummary {
    let headline = if stats.turns == 0 {
        format!("No session activity recorded in the last {window_label}.")
    } else {
        format!(
            "{} turn(s) across {} session(s) with {} tool call(s) in the last {window_label}.",
            stats.turns, stats.sessions, stats.tool_calls
        )
    };
    let completed = if stats.files.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "Touched {} file(s): {}",
            stats.files.len(),
            stats
                .files
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )]
    };
    JournalSummary {
        generated_at_ms: crate::bus::now_ms(),
        window_label: window_label.to_owned(),
        model_used: "local (no model)".to_owned(),
        headline,
        completed,
        in_progress: Vec::new(),
        next_steps: Vec::new(),
        waiting_on_user: if stats.errors > 0 {
            vec![format!("{} tool error(s) occurred in this window.", stats.errors)]
        } else {
            Vec::new()
        },
        notable_decisions: Vec::new(),
        stats,
    }
    .without_controls()
}

/// Run a full journal summarization, persist to `~/.typo/agent/journal/`, and return the summary.
pub fn generate_and_save(
    stats: ActivityStats,
    window_label: &str,
    override_model: Option<&str>,
    config: &JournalConfig,
    preferred_provider: Option<&str>,
    fallback_current: Option<(&str, &str)>,
    providers: &ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<(JournalSummary, PathBuf), Error> {
    let summary = if stats.turns == 0 {
        deterministic_summary(window_label, stats)
    } else if let Some(spec) = override_model {
        // A model asked for by name is used or reported, never quietly replaced by the local summary.
        let (conn, label) = resolve_summary_connection(Some(spec), config, preferred_provider, None, providers)
            .ok_or_else(|| format!("Cannot use --model {spec}: give PROVIDER/MODEL for a provider you have set up"))?;
        summarize_with_model(&conn, &label, window_label, stats, cancel)
            .map_err(|error| format!("Summary by {label} failed: {error}"))?
    } else if let Some((conn, label)) = resolve_summary_connection(
        override_model,
        config,
        preferred_provider,
        fallback_current,
        providers,
    ) {
        match summarize_with_model(&conn, &label, window_label, stats.clone(), cancel) {
            Ok(s) => s,
            Err(_) => {
                let mut local = deterministic_summary(window_label, stats);
                local.model_used = format!("local (summary by {label} failed)");
                local
            }
        }
    } else {
        deterministic_summary(window_label, stats)
    };

    // Stopped by the person: the local fallback is not what they asked for, so nothing is saved.
    if cancel.aborted() {
        return Err("Journal stopped. Nothing was saved.".into());
    }
    let md_path = save_journal(&summary)?;
    Ok((summary, md_path))
}

fn today_and_time() -> (String, String) {
    let dt = crate::session::local_datetime(crate::session::millis());
    let date = dt.get(..10).unwrap_or("journal").to_owned();
    let time = dt.get(11..16).unwrap_or("00:00").to_owned();
    (date, time)
}

fn save_journal(summary: &JournalSummary) -> Result<PathBuf, Error> {
    let dir = journal_dir()?;
    fs::create_dir_all(&dir)?;
    let (date, time) = today_and_time();
    let md_path = dir.join(format!("{date}.md"));

    let mut entry = format!(
        "\n## {time} ({} · {})\n\n**{}**\n\n- Sessions: {} | Turns: {} | Tool calls: {} | Errors: {}\n",
        summary.window_label,
        summary.model_used,
        summary.headline,
        summary.stats.sessions,
        summary.stats.turns,
        summary.stats.tool_calls,
        summary.stats.errors,
    );
    let append_list = |out: &mut String, title: &str, items: &[String]| {
        if !items.is_empty() {
            out.push_str(&format!("\n### {title}\n"));
            for item in items {
                out.push_str(&format!("- {item}\n"));
            }
        }
    };
    append_list(&mut entry, "What Was Done", &summary.completed);
    append_list(&mut entry, "Working On", &summary.in_progress);
    append_list(&mut entry, "Up Next", &summary.next_steps);
    append_list(&mut entry, "Waiting on You / Blockers", &summary.waiting_on_user);
    append_list(
        &mut entry,
        "Notable / Unexpected Model Decisions",
        &summary.notable_decisions,
    );
    if !summary.stats.files.is_empty() {
        entry.push_str(&format!(
            "\n**Files:** {}\n",
            summary.stats.files.join(", ")
        ));
    }

    let mut opts = fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&md_path)?;
    f.write_all(entry.as_bytes())?;

    // Replaced in one step: another Typo may be saving or reading it.
    let latest = summary.to_json().pretty(2);
    crate::workflows::write_atomic(&dir.join("latest.json"), latest.as_bytes(), true)?;

    Ok(md_path)
}

pub fn load_latest() -> Option<JournalSummary> {
    let path = journal_dir().ok()?.join("latest.json");
    let text = fs::read_to_string(path).ok()?;
    let val = json::parse(&text).ok()?;
    JournalSummary::from_json(&val)
}

/// Render a crisp, dark-native ANSI terminal visualization card for the journal summary.
pub fn render_ansi_card(summary: &JournalSummary, md_path: Option<&Path>) -> String {
    ansi_card(summary, md_path, crate::interactive::terminal_width())
}

fn ansi_card(summary: &JournalSummary, md_path: Option<&Path>, terminal: usize) -> String {
    let mut out = String::new();
    let (_, time) = today_and_time();
    let header = format!(
        "TYPO JOURNAL · {} · {} · {}",
        summary.window_label, summary.model_used, time
    );
    // Both borders take this width; two cells are left for the notice's indent.
    let width = (crate::width::visible_width(&header) + 6).min(terminal.saturating_sub(2)).max(8);
    let header = crate::session_picker::clipped_ellipsis(&header, width - 6);
    let fill = "─".repeat(width - 6 - crate::width::visible_width(&header));
    out.push_str(&format!(
        "{}\n",
        crate::canvas::bold_accent(&format!("╭─ {header} {fill}─╮"))
    ));
    out.push_str(&format!("  {}\n", crate::canvas::accent(&summary.headline)));
    out.push_str(&format!(
        "  {}\n",
        crate::canvas::muted(&format!(
            "Sessions: {}   Turns: {}   Files touched: {}",
            summary.stats.sessions,
            summary.stats.turns,
            summary.stats.files.len()
        ))
    ));

    let section = |out: &mut String, icon: &str, label: &str, items: &[String], paint: fn(&str) -> String| {
        if items.is_empty() {
            return;
        }
        out.push_str(&format!("\n  {}\n", paint(&format!("{icon} {label}"))));
        for item in items {
            out.push_str(&format!("    • {item}\n"));
        }
    };
    section(&mut out, "✓", "What Was Done", &summary.completed, crate::canvas::success);
    section(&mut out, "◐", "Working On", &summary.in_progress, crate::canvas::accent);
    section(&mut out, "→", "Up Next", &summary.next_steps, crate::canvas::muted);
    section(
        &mut out,
        "!",
        "Waiting on You / Blockers",
        &summary.waiting_on_user,
        crate::canvas::error,
    );
    section(
        &mut out,
        "?",
        "Notable / Unexpected Model Decisions",
        &summary.notable_decisions,
        crate::canvas::warning,
    );

    if !summary.stats.files.is_empty() {
        let shown: Vec<String> = summary
            .stats
            .files
            .iter()
            .take(6)
            .map(|f| {
                Path::new(f)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| f.clone())
            })
            .collect();
        let extra = summary.stats.files.len().saturating_sub(shown.len());
        let suffix = if extra > 0 {
            format!(" (+{extra} more)")
        } else {
            String::new()
        };
        out.push_str(&format!(
            "\n  {} {}{}\n",
            crate::canvas::muted("Files:"),
            shown.join(", "),
            suffix
        ));
    }

    if let Some(p) = md_path {
        out.push_str(&format!(
            "  {}\n",
            crate::canvas::dim(&format!(
                "Saved: {} · run `/journal html` for a browser dashboard",
                p.display()
            ))
        ));
    }
    out.push_str(&crate::canvas::muted(&format!("╰{}╯", "─".repeat(width - 2))));
    out
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Export a self-contained dark-theme HTML dashboard for the journal summary.
pub fn write_html_dashboard(summary: &JournalSummary, target: Option<&Path>) -> Result<PathBuf, Error> {
    let path = match target {
        Some(p) => p.to_path_buf(),
        None => journal_dir()?.join("latest.html"),
    };
    // A name the user gave must not cost them another file.
    if target.is_some()
        && fs::read(&path).is_ok_and(|old| !old.is_empty() && !String::from_utf8_lossy(&old).contains("<title>Typo Journal"))
    {
        return Err(format!("{} already exists and is not a Typo journal. Choose another name.", path.display()).into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let list_html = |items: &[String], empty: &str| -> String {
        if items.is_empty() {
            return format!("<p class=\"muted\">{}</p>", escape_html(empty));
        }
        let mut s = String::from("<ul>");
        for i in items {
            s.push_str(&format!("<li>{}</li>", escape_html(i)));
        }
        s.push_str("</ul>");
        s
    };

    let files_html = if summary.stats.files.is_empty() {
        "<p class=\"muted\">None</p>".to_owned()
    } else {
        summary
            .stats
            .files
            .iter()
            .map(|f| format!("<span class=\"chip\">{}</span>", escape_html(f)))
            .collect::<Vec<_>>()
            .join(" ")
    };

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>Typo Journal — {window}</title>
<style>
  :root {{ --bg:#0d1117; --card:#161b22; --border:#30363d; --fg:#e6edf3; --muted:#8b949e; --accent:#58a6ff; --ok:#3fb950; --warn:#d29922; --err:#f85149; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:32px; background:var(--bg); color:var(--fg); font:14px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,monospace; }}
  .wrap {{ max-width:960px; margin:0 auto; }}
  .header {{ display:flex; justify-content:space-between; align-items:baseline; border-bottom:1px solid var(--border); padding-bottom:12px; margin-bottom:20px; }}
  .title {{ font-size:20px; font-weight:700; color:var(--accent); }}
  .meta {{ color:var(--muted); font-size:12px; }}
  .headline {{ font-size:16px; background:var(--card); border:1px solid var(--border); border-left:3px solid var(--accent); padding:14px 16px; border-radius:8px; margin-bottom:20px; }}
  .kpis {{ display:grid; grid-template-columns:repeat(3,1fr); gap:12px; margin-bottom:20px; }}
  .kpi {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:12px; }}
  .kpi-num {{ font-size:22px; font-weight:700; }}
  .kpi-lbl {{ font-size:11px; color:var(--muted); text-transform:uppercase; }}
  .grid {{ display:grid; grid-template-columns:1fr 1fr; gap:16px; margin-bottom:16px; }}
  .card {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:16px; }}
  .card.decision {{ border-left:3px solid var(--warn); margin-bottom:16px; }}
  .card h3 {{ margin:0 0 10px 0; font-size:13px; text-transform:uppercase; letter-spacing:.04em; }}
  .ok {{ color:var(--ok); }} .warn {{ color:var(--warn); }} .accent {{ color:var(--accent); }} .err {{ color:var(--err); }}
  ul {{ margin:0; padding-left:18px; }} li {{ margin-bottom:6px; }}
  .muted {{ color:var(--muted); margin:0; }}
  .chip {{ display:inline-block; background:#21262d; border:1px solid var(--border); padding:2px 8px; border-radius:12px; font-size:12px; margin:3px 3px 0 0; }}
</style>
</head>
<body>
<div class="wrap">
  <div class="header">
    <div class="title">Typo Journal</div>
    <div class="meta">Window: {window} &middot; Model: {model}</div>
  </div>
  <div class="headline">{headline}</div>
  <div class="kpis">
    <div class="kpi"><div class="kpi-num">{sessions}</div><div class="kpi-lbl">Sessions</div></div>
    <div class="kpi"><div class="kpi-num">{turns}</div><div class="kpi-lbl">Turns</div></div>
    <div class="kpi"><div class="kpi-num">{file_count}</div><div class="kpi-lbl">Files Touched</div></div>
  </div>
  <div class="grid">
    <div class="card"><h3 class="ok">&#10003; What Was Done</h3>{done}</div>
    <div class="card"><h3 class="accent">&#9680; Working On</h3>{in_progress}</div>
    <div class="card"><h3 class="accent">&rarr; Up Next</h3>{next_steps}</div>
    <div class="card"><h3 class="err">! Waiting on You / Blockers</h3>{waiting}</div>
  </div>
  <div class="card decision">
    <h3 class="warn">? Notable / Unexpected Model Decisions</h3>
    {decisions}
  </div>
  <div class="card">
    <h3 class="accent">Files Touched</h3>
    {files}
  </div>
</div>
</body>
</html>
"#,
        window = escape_html(&summary.window_label),
        model = escape_html(&summary.model_used),
        headline = escape_html(&summary.headline),
        sessions = summary.stats.sessions,
        turns = summary.stats.turns,
        file_count = summary.stats.files.len(),
        done = list_html(&summary.completed, "Nothing marked complete yet."),
        in_progress = list_html(&summary.in_progress, "None."),
        next_steps = list_html(&summary.next_steps, "None."),
        waiting = list_html(&summary.waiting_on_user, "Nothing waiting on you."),
        decisions = list_html(&summary.notable_decisions, "No unexpected decisions flagged."),
        files = files_html,
    );

    let mut opts = fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&path)?;
    f.write_all(html.as_bytes())?;
    Ok(path)
}

/// CLI entrypoint: `typo journal [--since 15m|1h|24h|7d|all] [--model P/M] [--html [FILE]] [--json]`
pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let mut since_text = "1h".to_owned();
    let mut model_override: Option<String> = None;
    let mut html_out: Option<Option<PathBuf>> = None;
    let mut json_out = false;
    let mut dir_override: Option<PathBuf> = None;

    let mut it = args.into_iter().peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(ExitCode::SUCCESS);
            }
            "--since" => {
                since_text = it
                    .next()
                    .ok_or("--since requires a window such as 15m, 1h, 24h, 7d, or all")?;
            }
            "--model" => {
                model_override = Some(
                    it.next()
                        .ok_or("--model requires PROVIDER/MODEL (e.g. openrouter/openai/gpt-4o-mini)")?,
                );
            }
            "--html" => {
                let next_path = it
                    .peek()
                    .filter(|s| !s.starts_with('-'))
                    .cloned()
                    .map(|p| {
                        it.next();
                        PathBuf::from(p)
                    });
                html_out = Some(next_path);
            }
            "--json" => json_out = true,
            "--dir" => {
                dir_override = Some(PathBuf::from(
                    it.next().ok_or("--dir requires a sessions directory path")?,
                ));
            }
            other => return Err(format!("Unknown option `{other}`\n\n{HELP}").into()),
        }
    }

    let (window_ms, window_label) = parse_window(&since_text)?;
    let sdir = match dir_override {
        Some(d) => d,
        None => sessions_dir()?,
    };
    let stats = collect_from_sessions(&sdir, window_ms);
    let config = JournalConfig::load();
    let providers = ProviderRegistrations::default();
    let cancel = Cancellation::default();

    let (summary, md_path) = generate_and_save(
        stats,
        &window_label,
        model_override.as_deref(),
        &config,
        None,
        None,
        &providers,
        &cancel,
    )?;

    if let Some(target) = html_out {
        let html_path = write_html_dashboard(&summary, target.as_deref())?;
        if !json_out {
            println!("HTML dashboard saved: {}", html_path.display());
        }
    }

    if json_out {
        println!("{}", summary.to_json().pretty(2));
    } else {
        println!("{}", render_ansi_card(&summary, Some(&md_path)));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_session_is_excerpted_from_its_newest_messages() {
        let mut messages = json::array![{ role: "system", content: "s" }];
        for n in 0..200 {
            messages.push(json::object! { role: "user", content: format!("step-{n:03} {}", "x".repeat(200)) }).unwrap();
        }
        let excerpt = collect_from_messages(&messages, Path::new("/p")).transcript_excerpt;
        assert!(excerpt.len() <= MAX_TRANSCRIPT_CHARS);
        assert!(excerpt.contains("step-199") && !excerpt.contains("step-000"), "{excerpt}");
        assert!(excerpt.find("step-198") < excerpt.find("step-199"), "kept in order");
    }

    #[test]
    fn the_card_borders_are_one_width_within_the_terminal() {
        let summary = JournalSummary::from_json(&json::object! {
            generatedAtMs: 0, window: "last 24 hours", model: "openrouter/openai/gpt-4o-mini", headline: "h"
        })
        .unwrap();
        for terminal in [40, 60, 100] {
            let card = ansi_card(&summary, None, terminal);
            let width = |line: Option<&str>| crate::width::visible_width(line.unwrap());
            let (top, bottom) = (width(card.lines().next()), width(card.lines().last()));
            assert_eq!(top, bottom, "{card}");
            assert!(top <= terminal - 2, "{card}");
        }
    }

    #[test]
    fn an_undo_is_in_the_excerpt_whichever_model_made_the_change() {
        let dir = std::env::temp_dir().join(format!("typo-journal-undo-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let entries = [
            object! {"type":"message","message":{"role":"assistant","provider":"openai","content":"Added power()."}},
            object! {"type":"model_change","provider":"free-pi","modelId":"m"},
            object! {"type":"custom_message","customType":"undo","content":"The user ran /undo.\nRestored: src/calc.py"},
            object! {"type":"custom_message","customType":"workflow","content":"The user ran `/workflow run build`."},
        ];
        fs::write(&path, entries.iter().map(Value::dump).collect::<Vec<_>>().join("\n")).unwrap();
        let said = |only| collect_from_files(vec![path.clone()], None, only).transcript_excerpt;
        assert_eq!(said(Some("openai")), "ASSISTANT: Added power().\nUSER COMMAND: The user ran /undo. Restored: src/calc.py");
        assert!(said(None).ends_with("USER COMMAND: The user ran `/workflow run build`."));
        // Alone they are activity too.
        fs::write(&path, entries[2].dump()).unwrap();
        assert_eq!(collect_from_files(vec![path.clone()], None, None).turns, 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_window_ending_in_a_multibyte_character_is_an_error() {
        for text in ["résumé", "10м", "1д", "é"] {
            assert!(parse_window(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_stopped_journal_saves_nothing() {
        let cancel = Cancellation::default();
        cancel.abort();
        let result = generate_and_save(
            ActivityStats::default(),
            "15m",
            None,
            &JournalConfig::default(),
            None,
            None,
            &ProviderRegistrations::default(),
            &cancel,
        );
        assert_eq!(result.err().map(|e| e.to_string()).as_deref(), Some("Journal stopped. Nothing was saved."));
    }

    #[test]
    fn periodic_journal_is_opt_in_by_default() {
        assert!(!JournalConfig::default().enabled);
        assert!(!JournalConfig::from_settings(&Value::new_object()).enabled);
        assert!(
            JournalConfig::from_settings(&json::parse(r#"{"journal":{"enabled":true}}"#).unwrap())
                .enabled
        );
    }

    #[test]
    fn provider_scoped_collection_uses_only_matching_messages_from_one_session() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "typo-journal-scope-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("active.jsonl");
        let timestamp = crate::session::timestamp(crate::session::millis());
        let entries = [
            object! {"type":"session","cwd":"/project"},
            object! {"type":"message","timestamp":timestamp.as_str(),"message":{"role":"user","content":"personal request"}},
            object! {"type":"message","timestamp":timestamp.as_str(),"message":{"role":"assistant","provider":"openai","model":"gpt-4.1","content":[{"type":"text","text":"personal result"}],"usage":{"input":3,"output":4}}},
            object! {"type":"model_change","provider":"free-pi","modelId":"particle"},
            object! {"type":"message","timestamp":timestamp.as_str(),"message":{"role":"user","content":"freepi request"}},
            object! {"type":"message","timestamp":timestamp.as_str(),"message":{"role":"assistant","provider":"free-pi","model":"particle","content":[{"type":"text","text":"freepi result"}]}},
            // A routed turn can switch providers without an explicit model_change.
            object! {"type":"message","timestamp":timestamp.as_str(),"message":{"role":"user","content":"private routed prompt"}},
            object! {"type":"message","timestamp":timestamp.as_str(),"message":{"role":"assistant","provider":"anthropic","model":"claude-opus-4-8","content":"private response"}},
        ];
        let contents = entries
            .iter()
            .map(Value::dump)
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&path, contents).unwrap();
        fs::write(
            dir.join("other.jsonl"),
            r#"{"type":"message","timestamp":5,"message":{"role":"user","content":"other session"}}"#,
        )
        .unwrap();

        let stats = collect_for_provider(&path, None, "openai");

        let free = collect_for_provider(&path, None, "free-pi");
        assert!(free.transcript_excerpt.contains("freepi request"));
        assert!(!free.transcript_excerpt.contains("private routed prompt"));
        assert_eq!(stats.sessions, 1);
        assert_eq!(stats.turns, 1);
        assert!(stats.transcript_excerpt.contains("personal request"));
        assert!(stats.transcript_excerpt.contains("personal result"));
        assert!(!stats.transcript_excerpt.contains("freepi"));
        assert!(!stats.transcript_excerpt.contains("other session"));
        assert_eq!(stats.input_tokens, 3);
        assert_eq!(stats.output_tokens, 4);
        assert_eq!(
            stats.latest_ts_ms,
            crate::session::parse_timestamp(&timestamp).unwrap()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn summary_model_scope_rejects_other_accounts_and_freepi_personal_sessions() {
        assert!(summary_model_allowed(
            "openai/gpt-4.1",
            Some("openai"),
            false
        ));
        assert!(!summary_model_allowed(
            "free-pi/particle",
            Some("openai"),
            false
        ));
        assert!(!summary_model_allowed(
            "free-pi-defense/particle",
            Some("openai"),
            false
        ));
        assert!(!summary_model_allowed(
            "anthropic/claude-haiku",
            Some("openai"),
            false
        ));
        assert!(!summary_model_allowed("free-pi/particle", None, true));
        assert!(summary_model_allowed("anthropic/claude-haiku", None, true));
    }

    #[test]
    fn parses_minutes_hours_days_and_all() {
        assert_eq!(
            parse_window("15m").unwrap(),
            (Some(15 * MIN_MS), "15m".into())
        );
        assert_eq!(parse_window("1h").unwrap(), (Some(HOUR_MS), "1h".into()));
        assert_eq!(parse_window("7d").unwrap(), (Some(7 * DAY_MS), "7d".into()));
        assert_eq!(parse_window("all").unwrap(), (None, "all".into()));
        assert!(parse_window("0m").is_err());
        assert!(parse_window("bad").is_err());
    }

    #[test]
    fn a_summary_prints_no_control_codes() {
        let bad = "a\u{1b}]0;title\u{7}\u{1b}[2Jb";
        let stats = ActivityStats { turns: 1, sessions: 1, files: vec![bad.into()], ..ActivityStats::default() };
        let raw = object! { headline: bad, completed: [bad] }.dump();
        for summary in [
            parse_summary_reply(&raw, bad, "15m", stats.clone()),
            deterministic_summary("15m", stats),
            JournalSummary::from_json(&object! { headline: bad, nextSteps: [bad] }).unwrap(),
        ] {
            let saved = summary.to_json().dump();
            assert!(!saved.contains("title") && !saved.contains("u001b") && !saved.contains("u0007"), "{saved}");
        }
    }

    #[test]
    fn a_session_cut_mid_character_is_still_counted() {
        let dir = std::env::temp_dir().join(format!("typo-journal-cut-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut text = b"{\"type\":\"session\",\"cwd\":\"/w\"}\n{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n{\"type\":\"".to_vec();
        text.push(0xc3);
        fs::write(&path, text).unwrap();
        let stats = collect_from_files(vec![path], None, None);
        assert_eq!((stats.sessions, stats.turns), (1, 1));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cut_or_empty_summary_reply_is_an_error() {
        for (raw, reason) in [("", "stop"), ("```json\n```", "stop"), ("{\"headline\": \"Shi", "stop"), ("{\"headline\":\"x\"}", "length")] {
            assert!(check_reply(raw, reason).is_err(), "{raw:?} {reason}");
        }
        for raw in ["```json\n{\"headline\":\"x\"}\n```", "{\"headline\":\"x\"}", "Work went well."] {
            assert!(check_reply(raw, "stop").is_ok(), "{raw:?}");
        }
    }

    /// The agent directory comes from the environment, so this runs again in a child process.
    #[cfg(unix)]
    #[test]
    fn latest_json_is_replaced_not_rewritten() {
        const CHILD: &str = "TYPO_TEST_JOURNAL_LATEST";
        if std::env::var_os(CHILD).is_some() {
            save_journal(&deterministic_summary("15m", ActivityStats::default())).unwrap();
            // A reader that already has the file open keeps a whole summary.
            let mut held = fs::File::open(journal_dir().unwrap().join("latest.json")).unwrap();
            save_journal(&deterministic_summary("1h", ActivityStats::default())).unwrap();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut held, &mut text).unwrap();
            assert_eq!(json::parse(&text).unwrap()["window"], "15m");
            assert_eq!(load_latest().unwrap().window_label, "1h");
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-journal-latest-{}", std::process::id()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "journal::tests::latest_json_is_replaced_not_rewritten"])
            .env(CHILD, "1")
            .env("TYPO_AGENT_DIR", &dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_fenced_json_summary_and_renders_ansi_and_html() {
        let raw = "```json\n{\"headline\":\"Shipped journal feature\",\"completed\":[\"Added src/journal.rs\"],\"in_progress\":[\"Testing\"],\"next_steps\":[\"Release\"],\"waiting_on_user\":[\"Approve npm publish\"],\"notable_decisions\":[\"Defaulted interval to 15m\"]}\n```";
        let stats = ActivityStats {
            sessions: 2,
            turns: 6,
            tool_calls: 12,
            errors: 1,
            files: vec!["src/journal.rs".into()],
            ..ActivityStats::default()
        };
        let summary = parse_summary_reply(raw, "openrouter/openai/gpt-4o-mini", "15m", stats);
        assert_eq!(summary.headline, "Shipped journal feature");
        assert_eq!(summary.completed, vec!["Added src/journal.rs"]);
        assert_eq!(summary.waiting_on_user, vec!["Approve npm publish"]);
        assert_eq!(summary.notable_decisions, vec!["Defaulted interval to 15m"]);

        let card = render_ansi_card(&summary, None);
        assert!(card.contains("TYPO JOURNAL"));
        assert!(card.contains("Shipped journal feature"));
        assert!(card.contains("Notable / Unexpected Model Decisions"));
        assert!(card.contains("Defaulted interval to 15m"));

        let tmp = std::env::temp_dir().join(format!("typo-journal-test-{}.html", std::process::id()));
        let written = write_html_dashboard(&summary, Some(&tmp)).unwrap();
        let html = fs::read_to_string(&written).unwrap();
        assert!(html.contains("Shipped journal feature"));
        assert!(html.contains("Defaulted interval to 15m"));
        let _ = fs::remove_file(&written);
    }
}
