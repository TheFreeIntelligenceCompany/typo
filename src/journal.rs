//! Optional periodic & on-demand session journal with cheap-model summarization
//! and terminal-native ANSI + HTML visualization.
//!
//! Enabled by default (every 15 minutes). Disable anytime with `/journal off` or in `settings.json`
//! (`"journal": {"enabled": false}`), or run on demand via `/journal now`, `/journal html`,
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

Summarize recent Typo session activity using the cheapest available model (or a configured
`journal.model`), save a concise journal entry under `~/.typo/agent/journal/`, and render a
terminal-native visual status card (or export a self-contained HTML dashboard with `--html`).

Options:
  --since WINDOW     Time window to summarize: e.g. 15m, 30m, 1h, 24h, 7d, all (default: 1h)
  --model P/M        Override summary model (default: journal.model -> cheapest model -> current)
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
            enabled: true,
            interval_minutes: 15,
            model: None,
        }
    }
}

impl JournalConfig {
    pub fn from_settings(settings: &Value) -> Self {
        let j = &settings["journal"];
        let enabled = j["enabled"].as_bool().unwrap_or(true);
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
        let Ok(text) = fs::read_to_string(path) else {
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
    pub blockers: Vec<String>,
    pub stats: ActivityStats,
}

impl JournalSummary {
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
            blockers: self.blockers.clone(),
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
        Some(Self {
            generated_at_ms: val["generatedAtMs"].as_u64().unwrap_or(0),
            window_label: val["window"].as_str().unwrap_or("15m").to_owned(),
            model_used: val["model"].as_str().unwrap_or("local").to_owned(),
            headline,
            completed: str_list(&val["completed"]),
            in_progress: str_list(&val["inProgress"]),
            next_steps: str_list(&val["nextSteps"]),
            blockers: str_list(&val["blockers"]),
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
        })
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
    let (num_str, unit) = trimmed.split_at(trimmed.len() - 1);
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

fn sessions_dir() -> Result<PathBuf, Error> {
    for name in ["TYPO_SESSION_DIR", "PI_CODING_AGENT_SESSION_DIR"] {
        if let Some(dir) = std::env::var_os(name).filter(|d| !d.is_empty()) {
            return Ok(PathBuf::from(dir));
        }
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
    let now = crate::bus::now_ms();
    let cutoff = window_ms.map(|w| now.saturating_sub(w));
    let mut stats = ActivityStats::default();
    let mut files_seen: BTreeSet<String> = BTreeSet::new();
    let mut projects_seen: BTreeSet<String> = BTreeSet::new();
    let mut excerpt_lines: Vec<String> = Vec::new();
    let mut excerpt_chars = 0usize;

    for path in session_files(dir) {
        if let Some(cut) = cutoff
            && let Ok(meta) = fs::metadata(&path)
            && let Ok(modified) = meta.modified()
            && let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH)
            && (dur.as_millis() as u64) < cut
        {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let mut session_had_activity = false;
        let mut session_cwd = String::new();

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
            let ts = entry["timestamp"].as_u64().unwrap_or(0);
            if let Some(cut) = cutoff
                && ts > 0
                && ts < cut
            {
                continue;
            }
            if ts > stats.latest_ts_ms {
                stats.latest_ts_ms = ts;
            }
            let msg = &entry["message"];
            let role = msg["role"].as_str().unwrap_or("");
            match role {
                "user" => {
                    let body = extract_content_text(&msg["content"]);
                    let trimmed = body.trim();
                    if !trimmed.is_empty() {
                        session_had_activity = true;
                        stats.turns += 1;
                        let snippet = format!("USER: {}", short_text(trimmed, 240));
                        if excerpt_chars + snippet.len() < MAX_TRANSCRIPT_CHARS {
                            excerpt_chars += snippet.len() + 1;
                            excerpt_lines.push(snippet);
                        }
                    }
                }
                "assistant" => {
                    session_had_activity = true;
                    stats.input_tokens += msg["usage"]["input"].as_u64().unwrap_or(0);
                    stats.output_tokens += msg["usage"]["output"].as_u64().unwrap_or(0);
                    let body = extract_content_text(&msg["content"]);
                    let trimmed = body.trim();
                    if !trimmed.is_empty() {
                        let snippet = format!("ASSISTANT: {}", short_text(trimmed, 280));
                        if excerpt_chars + snippet.len() < MAX_TRANSCRIPT_CHARS {
                            excerpt_chars += snippet.len() + 1;
                            excerpt_lines.push(snippet);
                        }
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

    for msg in messages.members().skip(1) {
        let role = msg["role"].as_str().unwrap_or("");
        match role {
            "user" => {
                let text = extract_content_text(&msg["content"]);
                if !text.trim().is_empty() {
                    stats.turns += 1;
                    let line = format!("USER: {}", short_text(&text, 240));
                    if excerpt_chars + line.len() < MAX_TRANSCRIPT_CHARS {
                        excerpt_chars += line.len() + 1;
                        excerpt_lines.push(line);
                    }
                }
            }
            "assistant" => {
                let text = extract_content_text(&msg["content"]);
                if !text.trim().is_empty() {
                    let line = format!("ASSISTANT: {}", short_text(&text, 280));
                    if excerpt_chars + line.len() < MAX_TRANSCRIPT_CHARS {
                        excerpt_chars += line.len() + 1;
                        excerpt_lines.push(line);
                    }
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
    stats.files = files_seen.into_iter().take(20).collect();
    stats.transcript_excerpt = excerpt_lines.join("\n");
    stats
}

/// Resolve the cheapest available model for journal summarization:
/// 1. Explicit `override_model` or `config.model` (`provider/model`)
/// 2. Cheapest known model on `preferred_provider` (or any authenticated provider)
/// 3. Fallback to `fallback_current` (`(provider, model)`) if provided.
pub fn resolve_summary_connection(
    override_model: Option<&str>,
    config: &JournalConfig,
    preferred_provider: Option<&str>,
    fallback_current: Option<(&str, &str)>,
    providers: &ProviderRegistrations,
) -> Option<(Connection, String)> {
    // 1. Explicit model override (`provider/model`)
    if let Some(spec) = override_model.or(config.model.as_deref())
        && let Some((prov, model)) = spec.split_once('/')
        && let Ok(conn) = Connection::load(prov.trim(), model.trim(), None, providers)
    {
        return Some((conn, format!("{}/{}", prov.trim(), model.trim())));
    }

    // 2. Cheapest model on preferred provider first, then any configured provider
    let available = catalog::available(providers).unwrap_or_default();
    let mut provider_order: Vec<&str> = Vec::new();
    if let Some(p) = preferred_provider {
        provider_order.push(p);
    }
    for &(p, _) in CHEAP_CANDIDATES {
        if !provider_order.contains(&p) {
            provider_order.push(p);
        }
    }
    for prov in provider_order {
        if let Some((_, candidates)) = CHEAP_CANDIDATES.iter().find(|(p, _)| *p == prov) {
            for &cand in *candidates {
                let known = available.iter().any(|m| {
                    m["provider"].as_str() == Some(prov) && m["id"].as_str() == Some(cand)
                });
                if known && let Ok(conn) = Connection::load(prov, cand, None, providers) {
                    return Some((conn, format!("{prov}/{cand}")));
                }
            }
        }
    }

    // 3. Fallback to current active model
    if let Some((prov, model)) = fallback_current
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
    let system_text = "You are a concise engineering journal summarizer. Read the session activity transcript and respond with ONLY a JSON object (no markdown fences) with keys:\n\
{\"headline\": string (1 crisp sentence), \"completed\": [string] (max 5 short bullets), \"in_progress\": [string] (max 3), \"next_steps\": [string] (max 3), \"blockers\": [string] (max 3)}.\n\
Be factual, specific about files/features/commands, and concise.";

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
        output_limit: 900,
        block_images: true,
        cache_retention: Some("none"),
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    };
    let (reply, _reason) = provider::complete(
        conn,
        &messages,
        &Value::new_array(),
        &options,
        &mut stream,
        &mut events,
    )?;
    let raw_text = extract_content_text(&reply["content"]);
    Ok(parse_summary_reply(
        &raw_text,
        model_label,
        window_label,
        stats,
    ))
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
            let first = trimmed.lines().next().unwrap_or("Session activity recorded.");
            short_text(first, 120)
        });
    JournalSummary {
        generated_at_ms: crate::bus::now_ms(),
        window_label: window_label.to_owned(),
        model_used: model_label.to_owned(),
        headline,
        completed: list("completed"),
        in_progress: list("in_progress"),
        next_steps: list("next_steps"),
        blockers: list("blockers"),
        stats,
    }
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
        blockers: if stats.errors > 0 {
            vec![format!("{} tool error(s) occurred in this window.", stats.errors)]
        } else {
            Vec::new()
        },
        stats,
    }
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
    } else if let Some((conn, label)) = resolve_summary_connection(
        override_model,
        config,
        preferred_provider,
        fallback_current,
        providers,
    ) {
        match summarize_with_model(&conn, &label, window_label, stats.clone(), cancel) {
            Ok(s) => s,
            Err(_) => deterministic_summary(window_label, stats),
        }
    } else {
        deterministic_summary(window_label, stats)
    };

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
    append_list(&mut entry, "Done", &summary.completed);
    append_list(&mut entry, "In Progress", &summary.in_progress);
    append_list(&mut entry, "Next", &summary.next_steps);
    append_list(&mut entry, "Blockers", &summary.blockers);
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

    let latest_path = dir.join("latest.json");
    let mut jopts = fs::OpenOptions::new();
    jopts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        jopts.mode(0o600);
    }
    let mut jf = jopts.open(&latest_path)?;
    jf.write_all(summary.to_json().pretty(2).as_bytes())?;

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
    let mut out = String::new();
    let (_, time) = today_and_time();
    let header = format!(
        "TYPO JOURNAL · {} · {} · {}",
        summary.window_label, summary.model_used, time
    );
    out.push_str(&format!(
        "{}\n",
        crate::canvas::bold_accent(&format!("╭─ {header} ─╮"))
    ));
    out.push_str(&format!("  {}\n", crate::canvas::accent(&summary.headline)));
    out.push_str(&format!(
        "  {}\n",
        crate::canvas::muted(&format!(
            "Sessions: {}   Turns: {}   Tools: {}   Errors: {}   Files: {}",
            summary.stats.sessions,
            summary.stats.turns,
            summary.stats.tool_calls,
            summary.stats.errors,
            summary.stats.files.len()
        ))
    ));

    if !summary.stats.tools.is_empty() {
        let mut ranked: Vec<(&String, &usize)> = summary.stats.tools.iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        let max_val = ranked.first().map(|(_, c)| **c).unwrap_or(1).max(1);
        out.push_str(&format!("\n  {}\n", crate::canvas::muted("Activity by tool")));
        for (name, &count) in ranked.into_iter().take(6) {
            let width = ((count * 22) / max_val).max(1);
            let bar = "█".repeat(width);
            out.push_str(&format!(
                "  {:<14} {} {}\n",
                name,
                crate::canvas::accent(&bar),
                crate::canvas::muted(&count.to_string())
            ));
        }
    }

    let section = |out: &mut String, icon: &str, label: &str, items: &[String], paint: fn(&str) -> String| {
        if items.is_empty() {
            return;
        }
        out.push_str(&format!("\n  {}\n", paint(&format!("{icon} {label}"))));
        for item in items {
            out.push_str(&format!("    • {item}\n"));
        }
    };
    section(&mut out, "✓", "Done", &summary.completed, crate::canvas::success);
    section(&mut out, "◐", "In Progress", &summary.in_progress, crate::canvas::warning);
    section(&mut out, "→", "Next", &summary.next_steps, crate::canvas::accent);
    section(&mut out, "!", "Blockers", &summary.blockers, crate::canvas::error);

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
    out.push_str(&crate::canvas::muted("╰──────────────────────────────────────────────────────────────────╯"));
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
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut ranked: Vec<(&String, &usize)> = summary.stats.tools.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let max_val = ranked.first().map(|(_, c)| **c).unwrap_or(1).max(1);
    let mut bars_html = String::new();
    for (name, &count) in ranked.into_iter().take(10) {
        let pct = (count * 100) / max_val;
        bars_html.push_str(&format!(
            "<div class=\"bar-row\"><span class=\"bar-label\">{}</span><div class=\"bar-track\"><div class=\"bar-fill\" style=\"width:{}%\"></div></div><span class=\"bar-val\">{}</span></div>\n",
            escape_html(name),
            pct.max(3),
            count
        ));
    }
    if bars_html.is_empty() {
        bars_html.push_str("<p class=\"muted\">No tool calls recorded in this window.</p>");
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
  .kpis {{ display:grid; grid-template-columns:repeat(5,1fr); gap:12px; margin-bottom:20px; }}
  .kpi {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:12px; }}
  .kpi-num {{ font-size:22px; font-weight:700; }}
  .kpi-lbl {{ font-size:11px; color:var(--muted); text-transform:uppercase; }}
  .grid {{ display:grid; grid-template-columns:1fr 1fr; gap:16px; margin-bottom:20px; }}
  .card {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:16px; }}
  .card h3 {{ margin:0 0 10px 0; font-size:13px; text-transform:uppercase; letter-spacing:.04em; }}
  .ok {{ color:var(--ok); }} .warn {{ color:var(--warn); }} .accent {{ color:var(--accent); }} .err {{ color:var(--err); }}
  ul {{ margin:0; padding-left:18px; }} li {{ margin-bottom:6px; }}
  .muted {{ color:var(--muted); margin:0; }}
  .bar-row {{ display:grid; grid-template-columns:130px 1fr 40px; gap:10px; align-items:center; margin-bottom:8px; }}
  .bar-label {{ color:var(--fg); overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }}
  .bar-track {{ background:#21262d; height:10px; border-radius:5px; overflow:hidden; }}
  .bar-fill {{ background:var(--accent); height:100%; border-radius:5px; }}
  .bar-val {{ text-align:right; color:var(--muted); }}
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
    <div class="kpi"><div class="kpi-num">{tool_calls}</div><div class="kpi-lbl">Tool Calls</div></div>
    <div class="kpi"><div class="kpi-num">{errors}</div><div class="kpi-lbl">Errors</div></div>
    <div class="kpi"><div class="kpi-num">{file_count}</div><div class="kpi-lbl">Files</div></div>
  </div>
  <div class="grid">
    <div class="card"><h3 class="ok">&#10003; Done</h3>{done}</div>
    <div class="card"><h3 class="warn">&#9680; In Progress</h3>{in_progress}</div>
    <div class="card"><h3 class="accent">&rarr; Next Steps</h3>{next_steps}</div>
    <div class="card"><h3 class="err">! Blockers</h3>{blockers}</div>
  </div>
  <div class="card" style="margin-bottom:16px">
    <h3 class="accent">Tool Activity</h3>
    {bars}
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
        tool_calls = summary.stats.tool_calls,
        errors = summary.stats.errors,
        file_count = summary.stats.files.len(),
        done = list_html(&summary.completed, "Nothing marked complete yet."),
        in_progress = list_html(&summary.in_progress, "None."),
        next_steps = list_html(&summary.next_steps, "None."),
        blockers = list_html(&summary.blockers, "None."),
        bars = bars_html,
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
    fn parses_minutes_hours_days_and_all() {
        assert_eq!(parse_window("15m").unwrap(), (Some(15 * MIN_MS), "15m".into()));
        assert_eq!(parse_window("1h").unwrap(), (Some(HOUR_MS), "1h".into()));
        assert_eq!(parse_window("7d").unwrap(), (Some(7 * DAY_MS), "7d".into()));
        assert_eq!(parse_window("all").unwrap(), (None, "all".into()));
        assert!(parse_window("0m").is_err());
        assert!(parse_window("bad").is_err());
    }

    #[test]
    fn parses_fenced_json_summary_and_renders_ansi_and_html() {
        let raw = "```json\n{\"headline\":\"Shipped journal feature\",\"completed\":[\"Added src/journal.rs\"],\"in_progress\":[\"Testing\"],\"next_steps\":[\"Release\"],\"blockers\":[]}\n```";
        let mut stats = ActivityStats {
            sessions: 2,
            turns: 6,
            tool_calls: 12,
            errors: 1,
            files: vec!["src/journal.rs".into()],
            ..ActivityStats::default()
        };
        stats.tools.insert("read".into(), 7);
        stats.tools.insert("edit".into(), 5);
        let summary = parse_summary_reply(raw, "openrouter/openai/gpt-4o-mini", "15m", stats);
        assert_eq!(summary.headline, "Shipped journal feature");
        assert_eq!(summary.completed, vec!["Added src/journal.rs"]);

        let card = render_ansi_card(&summary, None);
        assert!(card.contains("TYPO JOURNAL"));
        assert!(card.contains("Shipped journal feature"));
        assert!(card.contains("read"));

        let tmp = std::env::temp_dir().join(format!("typo-journal-test-{}.html", std::process::id()));
        let written = write_html_dashboard(&summary, Some(&tmp)).unwrap();
        let html = fs::read_to_string(&written).unwrap();
        assert!(html.contains("Shipped journal feature"));
        assert!(html.contains("Added src/journal.rs"));
        let _ = fs::remove_file(&written);
    }
}
