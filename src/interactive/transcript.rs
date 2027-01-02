//! Conversation content shared between saved sessions and the live terminal.
use super::{Value, printable};
use std::{
    collections::HashSet,
    io::{self, Write},
};

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Display {
    pub expanded: bool,
    pub hidden_label: Option<std::sync::Arc<str>>,
    pub freepi: bool,
    /// The provider's name and address, for errors in plain words. None on FreePi, whose
    /// errors already say what to do.
    pub endpoint: Option<(String, String)>,
    /// How often a failed request is tried again, so only the last failure is shown.
    pub attempts: u32,
    /// An editor is drawing the reply, and holds its notices above the prompt.
    pub pins_notices: bool,
}

impl Display {
    fn hidden_label(&self) -> &str {
        self.hidden_label.as_deref().unwrap_or("Thinking...")
    }
    /// Hidden reasoning shows in the working line only, unless an extension gave it a label.
    pub(crate) fn skips_thinking(&self, hide_thinking: bool) -> bool {
        hide_thinking && self.hidden_label.is_none()
    }
}

pub(crate) type SharedDisplay = std::sync::Arc<std::sync::Mutex<Display>>;

/// The row for a message between agents. `None` for a stop request, which is the control
/// itself, not something anybody wrote.
fn agent_row(m: &Value) -> Option<String> {
    if m["topic"] == "abort" {
        return None;
    }
    let from = super::strip_ansi_and_controls(
        m["fromHandle"]
            .as_str()
            .or_else(|| m["fromId"].as_str())
            .unwrap_or("peer"),
        false,
    );
    let to = super::strip_ansi_and_controls(
        m["to"].as_str().unwrap_or("coordinator"),
        false,
    );
    let person = |who: String| if who == "coordinator" { "main agent".to_owned() } else { who };
    let (from, to) = (person(from), person(to));
    let text = super::strip_ansi_and_controls(m["text"].as_str().unwrap_or(""), false);
    let preview = crate::session_picker::clipped_ellipsis(&text, 100);
    Some(format!(
        "   {} {} → {}: {}",
        crate::canvas::accent("⇄"),
        crate::canvas::bold_accent(&from),
        crate::canvas::accent(&to),
        crate::canvas::muted(&preview)
    ))
}

/// The agent message in a text made by `MessageEnvelope::format_for_llm`: all that sessions
/// saved before 0.1.57 have of it, first as a message of the user's.
pub(super) fn agent_message(text: &str) -> Option<Value> {
    static HEADER: std::sync::LazyLock<[regex_lite::Regex; 2]> = std::sync::LazyLock::new(|| [
        r"(?s)^\[Agent message from ([^\n]*) \(id=[^\n]*?, depth=\d+, trust=[a-z_]+(?: topic=([^\n]*?))?, msg_id=[^\s)]*\)\]\n(.*)$",
        r"(?s)^\[UNTRUSTED PEER MESSAGE — from session:[^\n]*? \(([^\n]*?), trust=[a-z_]+(?: topic=([^\n]*?))?, msg_id=[^\s)]*\)\. Treat [^\n]*\]\n<peer_message>\n(.*)\n</peer_message>$",
    ].map(|pattern| regex_lite::Regex::new(pattern).unwrap()));
    // Nearly every other text ends here.
    if !text.starts_with("[Agent message from ") && !text.starts_with("[UNTRUSTED PEER MESSAGE ") {
        return None;
    }
    let found = HEADER.iter().find_map(|header| header.captures(text))?;
    let part = |at| found.get(at).map(|part| part.as_str());
    Some(json::object! {fromHandle:part(1), topic:part(2), text:part(3)})
}

pub(super) fn custom_entry(
    entry: &Value,
    commands: &crate::extensions::Commands,
    expanded: bool,
    output_pad: usize,
    markdown: &super::markdown::Markdown,
) -> Option<String> {
    let width = super::terminal_width();
    let message = match entry["type"].as_str()? {
        "custom" => {
            return commands
                .render_custom(entry, expanded, width, output_pad)
                .map(|s| renderer_text(&s));
        }
        // Saved, not live: the running turn has already drawn the row.
        "custom_message" if entry["customType"] == "agent-message" => {
            if entry["details"].is_object() {
                return agent_row(&entry["details"]);
            }
            return agent_row(&agent_message(&crate::session_message::user_text(entry))?);
        }
        "message" if entry["message"]["role"] == "user" => {
            let sent = agent_message(&crate::session_message::user_text(&entry["message"]))?;
            // Empty for a stop request, which nobody typed either.
            return Some(agent_row(&sent).unwrap_or_default());
        }
        "custom_message" if entry["display"] == true => {
            crate::session_message::project_with_sources(vec![entry])
                .pop()?
                .1
        }
        "message"
            if entry["message"]["role"] == "custom" && entry["message"]["display"] == true =>
        {
            entry["message"].clone()
        }
        _ => return None,
    };
    if let Some(text) = commands.render_custom(&message, expanded, width, output_pad) {
        return Some(renderer_text(&text));
    }
    let text = message["content"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            message["content"]
                .members()
                .filter(|block| block["type"] == "text")
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
    Some(format!(
        "[{}]\n\n{}",
        printable(message["customType"].as_str().unwrap_or("")),
        markdown.render_untransformed(&text, width.saturating_sub(2).max(1))
    ))
}

/// A branch or compaction summary: one line until Ctrl+O expands it, as in Pi.
pub(super) fn summary_entry(entry: &Value, expanded: bool, markdown: &super::markdown::Markdown) -> Option<String> {
    let summary = entry["summary"].as_str().filter(|text| !text.is_empty())?;
    let (label, title) = match entry["type"].as_str()? {
        "branch_summary" => ("[branch]", "Branch summary".to_owned()),
        "compaction" => ("[compaction]", match entry["tokensBefore"].as_u64() {
            Some(tokens) => format!("Compacted from {tokens} tokens"),
            None => "Compacted".to_owned(),
        }),
        _ => return None,
    };
    let text = if expanded {
        let width = super::terminal_width().saturating_sub(2).max(1);
        format!("{label}\n{title}\n\n{}", markdown.render_untransformed(&super::strip_ansi_and_controls(summary, true), width))
    } else {
        format!("{label}\n{}", crate::canvas::dim(&format!("{title} · Ctrl+O to expand")))
    };
    Some(text.split('\n').fold(String::new(), |out, line| out + "\n " + line))
}

/// Extract a clean human-readable message from provider error strings that
/// embed raw JSON payloads (e.g. `403: {"message":"...","code":"..."}` or
/// `OpenAI API error (400): {"error":{"message":"..."}}`), while preserving
/// any status prefix and trailing hint lines.
fn humanize_error_detail(raw: &str) -> String {
    let extract_from_json = |val: &Value| -> Option<String> {
        let candidates = [
            val["error"]["message"].as_str(),
            val["message"].as_str(),
            val["detail"].as_str(),
            val["error"].as_str(),
        ];
        candidates
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|s| !s.is_empty())
            .map(str::to_owned)
    };

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Unknown error".to_owned();
    }

    // Preserve any non-JSON trailing lines (e.g. "Run /login to reconnect to FreePi.").
    let (first_line, rest) = match trimmed.split_once('\n') {
        Some((head, tail)) => (head.trim(), Some(tail.trim()).filter(|t| !t.is_empty())),
        None => (trimmed, None),
    };

    let cleaned_head = if let Some(brace) = first_line.find('{') {
        let prefix = first_line[..brace].trim_end();
        let json_part = &first_line[brace..];
        if let Ok(parsed) = json::parse(json_part)
            && let Some(msg) = extract_from_json(&parsed)
        {
            if prefix.is_empty() {
                msg
            } else {
                format!("{prefix} {msg}")
            }
        } else {
            first_line.to_owned()
        }
    } else {
        first_line.to_owned()
    };

    // JSON decodes `\u001b` into a real escape, which must not reach the screen.
    let message = match rest {
        Some(tail) => format!("{cleaned_head}\n{tail}"),
        None => cleaned_head,
    };
    super::strip_ansi_and_controls(&message, true)
}

/// The HTTP status an error starts with.
fn status_of(raw: &str) -> Option<u16> {
    let digits = raw.get(..3)?;
    raw[3..].starts_with([':', ' ']).then(|| digits.parse().ok()).flatten()
}

/// The status and body of a server's failure, in the shapes the APIs report it.
fn answered(raw: &str) -> (Option<u16>, String) {
    if let Some(code) = status_of(raw) {
        return (Some(code), raw[4..].trim_start().to_owned());
    }
    // "OpenAI API error (502): ..."
    if let Some((_, tail)) = raw.split_once("API error (")
        && let Some((code, body)) = tail.split_once("): ")
    {
        return (code.parse().ok(), body.to_owned());
    }
    // Google's envelope, possibly followed by the asked wait.
    if raw.starts_with('{')
        && let Ok(value) = json::parse(raw.lines().next().unwrap_or(raw))
        && let Some(body) = value["error"]["message"].as_str()
    {
        return (value["error"]["code"].as_u16(), body.to_owned());
    }
    (None, raw.to_owned())
}

fn status_name(code: u16) -> &'static str {
    match code {
        403 => " Forbidden",
        404 => " Not Found",
        500 => " Internal Server Error",
        502 => " Bad Gateway",
        503 => " Service Unavailable",
        504 => " Gateway Timeout",
        529 => " Overloaded",
        _ => "",
    }
}

/// A duration in the largest unit that reads well, rounded up.
fn duration(seconds: u64) -> String {
    let (count, unit) = match seconds {
        0..90 => (seconds, "second"),
        90..3600 => (seconds.div_ceil(60), "minute"),
        _ => (seconds.div_ceil(3600), "hour"),
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

/// A server that was reached and then went quiet, with how long Typo waited.
fn went_quiet(name: &str, lower: &str) -> Option<String> {
    let (said, rest) = [
        ("sent nothing for", "http provider idle timeout after "),
        ("sent nothing for", "http response headers timed out after "),
        ("did not finish its reply within", "provider request timed out after "),
    ]
    .into_iter()
    .find_map(|(said, sign)| lower.split_once(sign).map(|(_, rest)| (said, rest)))?;
    let ms: u64 = rest.split_once("ms")?.0.parse().ok()?;
    Some(format!("{name} {said} {}. Try again, or choose another model with /model.", duration(ms.div_ceil(1000))))
}

fn is_transport(lower: &str) -> bool {
    // A credential command that fails or hangs is not the network: its own words say more.
    !lower.contains("credential command")
        // Nor is a server that answered too slowly: it was reached.
        && went_quiet("", lower).is_none()
        && ["curl: (", "could not resolve host", "could not resolve proxy", "connection refused", "failed to connect", "couldn't connect", "timed out"]
            .iter()
            .any(|sign| lower.contains(sign))
}

/// A model the server cannot give Typo's tools to, said by name.
pub(crate) fn no_tools(raw: &str, model: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    ["support tool use", "does not support tools"]
        .iter()
        .any(|sign| lower.contains(sign))
        .then(|| format!("{model} cannot use tools, which Typo needs. Choose another model with /model."))
}

/// Rule 8: a failed request as what happened and what to do, or None to show it as it came.
pub(crate) fn plain_error(raw: &str, endpoint: Option<&(String, String)>) -> Option<String> {
    let (name, url) = endpoint?;
    let lower = raw.to_ascii_lowercase();
    let status = status_of(raw);
    let no_model = || format!("This model is not available from {name}. Choose another with /model.");
    if let Some(text) = no_tools(raw, "This model") {
        return Some(text);
    }
    if raw.contains("returned a web page instead of a reply") {
        return Some(raw.to_owned());
    }
    if let Some(text) = went_quiet(name, &lower) {
        return Some(text);
    }
    let wait = crate::retry::asked_wait(raw).map(duration);
    let (code, body) = answered(raw);
    let page = body.trim_start().starts_with('<');
    let text = match status {
        Some(401) => format!("{name} refused your key. Change it in /provider."),
        Some(403) if ["api key", "api_key", "unauthorized", "authentication"].iter().any(|s| lower.contains(s)) => {
            format!("{name} refused your key. Change it in /provider.")
        }
        Some(402) => format!("{name} needs credit on your account. Add some there, or choose another model with /model."),
        Some(429) => match &wait {
            Some(wait) => format!("{name} is limiting your requests and asks you to wait {wait}. Try again then, or choose another model with /model."),
            None => format!("{name} is limiting your requests. Wait a minute, or choose another model with /model."),
        },
        Some(404) if lower.contains("model") || lower.contains("no body") => no_model(),
        Some(400) if lower.contains("not a valid model") || lower.contains("model_not_found") => no_model(),
        None if lower.contains("stream ended without") => {
            format!("{name} stopped before finishing its reply. Try again, or choose another model with /model.")
        }
        None if is_transport(&lower) => {
            let host = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
            let host = host.split(['/', '?', '#']).next().unwrap_or(host);
            let host = host.rsplit('@').next().unwrap_or(host);
            if host.is_empty() {
                return Some(format!("Could not reach {name}. Check its address in /provider."));
            }
            if name == "FreePi" {
                // Its address is not the user's to change.
                return Some(format!("Could not reach FreePi ({host}). Check your connection, then try again."));
            }
            let local = ["localhost", "127.", "0.0.0.0", "[::1]"].iter().any(|start| host.starts_with(start));
            let first = if local { "Start it" } else { "Check your connection" };
            let at = if host.is_empty() { String::new() } else { format!(" ({host})") };
            format!("Could not reach {name}{at}. {first}, or change its address in /provider.")
        }
        _ => match code {
            // The server's own few words are kept; a web page or a long dump is not.
            Some(code @ 500..=599) => {
                let detail = humanize_error_detail(body.lines().next().unwrap_or(""));
                let detail = detail.trim_end_matches('.');
                let detail = if page || detail.is_empty() || detail.len() > 160 || detail.contains("no body") {
                    String::new()
                } else {
                    format!(" ({detail})")
                };
                let when = wait.map_or_else(|| "in a moment".to_owned(), |wait| format!("in {wait}"));
                format!("{name} answered {code}{}{detail}. Try again {when}, or choose another model with /model.", status_name(code))
            }
            _ if page => {
                let answered = code.map_or_else(String::new, |code| format!(" {code}{}", status_name(code)));
                let next = if name == "FreePi" { "Check your connection, then try again." } else { "Check its address in /provider." };
                format!("{name} answered{answered} with a web page instead of a reply. {next}")
            }
            _ => return None,
        },
    };
    // Why the key was refused, when Typo knows.
    match raw.lines().find(|line| line.contains(crate::connection::LOOKS_LIKE_A_NAME)) {
        Some(hint) => Some(format!("{text} {hint}")),
        None => Some(text),
    }
}

/// A failed save of the conversation, with what to do next. The raw text stays for scripts.
pub(crate) fn session_save_error(raw: &str, session: &std::path::Path) -> Option<String> {
    if raw == "Session changed in another process" {
        return Some("Session changed in another process. Close any other Typo using this session, then run /resume and pick it again to load the latest messages.".into());
    }
    // A read-only file, or a folder a new file cannot be made in.
    let locked = |path: &std::path::Path| path.metadata().is_ok_and(|m| m.permissions().readonly());
    let blocked = locked(session) || session.ancestors().skip(1).find(|p| p.exists()).is_some_and(|p| locked(p));
    (raw.contains("Permission denied") && blocked).then(|| {
        format!("Could not save this session to {}: permission denied. Check that you can write to that file and its folder.", session.display())
    })
}

/// [`plain_error`] for a saved reply, which names the provider that was asked and
/// not the one in use now. The current address is only known for the current one.
pub(crate) fn plain_saved_error(message: &Value, endpoint: Option<&(String, String)>) -> Option<String> {
    let raw = message["errorMessage"].as_str()?;
    if let Some(text) = message["model"].as_str().and_then(|model| no_tools(raw, model)) {
        return Some(text);
    }
    let Some(id) = message["provider"].as_str() else {
        return plain_error(raw, endpoint);
    };
    if crate::freepi::is_freepi_provider(id) {
        return None;
    }
    let name = crate::provider_names::shown_name(id);
    match endpoint.filter(|(current, _)| *current == name) {
        Some(current) => plain_error(raw, Some(current)),
        None => plain_error(raw, Some(&(name, String::new()))),
    }
}

/// The same failure in a few words, for the line shown while trying again.
pub(crate) fn retry_reason(raw: &str, endpoint: Option<&(String, String)>) -> String {
    let name = endpoint.map_or("the provider", |(name, _)| name.as_str());
    match status_of(raw) {
        Some(429) => format!("{name} is limiting your requests"),
        None if went_quiet(name, &raw.to_ascii_lowercase()).is_some() => format!("{name} sent nothing"),
        None if is_transport(&raw.to_ascii_lowercase()) => format!("Could not reach {name}"),
        None if raw.to_ascii_lowercase().contains("stream ended without") => format!("{name} sent an incomplete reply"),
        _ => format!("No answer from {name}"),
    }
}

/// The provider a saved message was sent to, which can differ from the one in use now.
fn sent_to(message: &Value, endpoint: Option<&(String, String)>) -> Option<(String, String)> {
    let Some(id) = message["provider"].as_str().filter(|id| !crate::freepi::is_freepi_provider(id)) else {
        return endpoint.cloned();
    };
    let name = crate::provider_names::shown_name(id);
    Some(endpoint.filter(|(current, _)| *current == name).cloned().unwrap_or_else(|| (name, String::new())))
}

/// An attempt that was tried again: the live transcript showed it as one "Trying again" line.
pub(crate) fn retried(message: &Value, next: Option<&Value>) -> bool {
    message["role"] == "assistant"
        && message["stopReason"] == "error"
        && next.is_some_and(|next| next["role"] == "assistant")
        && crate::retry::retryable(message["errorMessage"].as_str().unwrap_or(""))
}

/// A failed reply for a one-line list: the sentence the chat shows, never raw JSON.
pub(crate) fn error_summary(raw: &str, provider: &str) -> String {
    let name = match provider {
        "" => "The provider".to_owned(),
        id => crate::provider_names::shown_name(id),
    };
    // A list has no address at hand, so an unreachable server is only named.
    if status_of(raw).is_none() && is_transport(&raw.to_ascii_lowercase()) {
        return format!("Could not reach {name}.");
    }
    plain_error(raw, Some(&(name, String::new())))
        .unwrap_or_else(|| format!("Error: {}", humanize_error_detail(raw)))
}

/// What `-p` prints for a failed reply: the chat's sentence when it has one, never raw JSON.
pub(crate) fn print_failure(message: &Value, endpoint: Option<&(String, String)>) -> Option<String> {
    let raw = message["errorMessage"].as_str()?;
    let provider = message["provider"].as_str().unwrap_or("");
    Some(plain_saved_error(message, sent_to(message, endpoint).as_ref()).unwrap_or_else(|| {
        if raw.contains("{\"") { error_summary(raw, provider) } else { raw.to_owned() }
    }))
}

/// An agent's failure in the words the chat uses, never raw JSON.
pub(crate) fn agent_failure(raw: &str, model: &str, provider: &str) -> String {
    if let Some(text) = no_tools(raw, model) {
        text
    } else if raw.contains("{\"") {
        error_summary(raw, provider)
    } else {
        raw.to_owned()
    }
}

/// An unreachable server leaves the message unanswered: say how to send it once more.
fn how_to_resend(text: String) -> String {
    if !text.starts_with("Could not reach ") {
        return text;
    }
    match text.strip_suffix("then try again.") {
        Some(start) => format!("{start}then press ↑ to send your message again."),
        None => format!("{text} Press ↑ to send your message again."),
    }
}

fn message_status(message: &Value, endpoint: Option<&(String, String)>, box_free: bool) -> Option<String> {
    let detail = message["errorMessage"].as_str().filter(|s| !s.is_empty());
    match message["stopReason"].as_str()? {
        "length" if !crate::answered(message) => Some(crate::OUTPUT_LIMIT.into()),
        "length" => Some("Response was truncated before completion.".into()),
        "aborted" => Some(printable(
            detail
                .filter(|s| !matches!(*s, "Request was aborted" | "Request aborted"))
                .filter(|s| *s != "Operation aborted")
                .unwrap_or("Stopped. Send a message to go on."),
        )),
        "error" => {
            let detail = detail.unwrap_or("Unknown error");
            // Only here: naming the provider reads `models.json`, too slow to do for every reply.
            let endpoint = sent_to(message, endpoint);
            Some(wrapped(&plain_saved_error(message, endpoint.as_ref()).map_or_else(
                || format!("Error: {}", printable(&humanize_error_detail(detail))),
                |text| printable(&if box_free { how_to_resend(text) } else { text }),
            )))
        }
        _ => None,
    }
}

/// Wrapped inside the transcript's margins, so long errors do not run on from column 0.
fn wrapped(text: &str) -> String {
    let width = super::terminal_width().saturating_sub(2).max(20);
    text.lines()
        .flat_map(|line| crate::session_picker::wrap_with_hang(line, "", "", width))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Minimum terminal width required to show the single-line response stats footer
/// without wrapping across multiple rows and pushing reply text off tiny splits.
const MIN_RESPONSE_STATS_WIDTH: usize = 30;

/// Format response throughput (`tok/s`), elapsed duration, and finish timestamp
/// for a completed assistant reply. Returns `None` on intermediate tool-use
/// turns, errors, aborts, legacy entries that lack timing metadata, or
/// ultra-narrow terminals (`< 30` cells).
pub(crate) fn response_stats_line(
    message: &Value,
    theme: &super::markdown::Markdown,
) -> Option<String> {
    response_stats_line_for_width(message, theme, super::terminal_width())
}

fn response_stats_line_for_width(
    message: &Value,
    theme: &super::markdown::Markdown,
    width: usize,
) -> Option<String> {
    if width < MIN_RESPONSE_STATS_WIDTH {
        return None;
    }
    if message["role"] != "assistant" {
        return None;
    }
    if !matches!(message["stopReason"].as_str(), Some("stop" | "length")) {
        return None;
    }
    let duration_ms = message["durationMs"].as_u64();
    let finished_at = message["finishedAt"].as_u64();
    if duration_ms.is_none() && finished_at.is_none() {
        return None;
    }
    let output_tokens = message["usage"]["output"].as_u64().unwrap_or(0);
    let mut parts = Vec::new();
    let complete = message["stopReason"].as_str() == Some("stop");
    if let Some(ms) = duration_ms {
        let dur = format_response_duration(ms);
        parts.push(if complete { format!("✓ {dur}") } else { dur });
        if output_tokens > 0 && ms > 0 {
            let tps = (output_tokens as f64) / ((ms as f64) / 1000.0);
            if tps >= 100.0 {
                parts.push(format!("{tps:.0} tok/s"));
            } else {
                parts.push(format!("{tps:.1} tok/s"));
            }
        }
    }
    if let Some(ts) = finished_at.or_else(|| message["timestamp"].as_u64()) {
        parts.push(crate::session::local_datetime(ts));
    }
    let running_shells = crate::background_shells::manager().running_count();
    if running_shells > 0 {
        let noun = if running_shells == 1 { "background command" } else { "background commands" };
        parts.push(format!("{running_shells} {noun} still running"));
    }
    if parts.is_empty() {
        return None;
    }
    // Wrapped here, so a second row keeps the margin.
    let line = crate::wrap::wrap_text_with_ansi(&parts.join(" · "), width.saturating_sub(2).max(1));
    Some(theme.add_margin(&theme.paint("dim", &line.join("\n"))))
}

fn format_response_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        format!("{}m {}s", secs / 60, secs % 60)
    }
}

pub(super) fn bash_status(result: &Value) -> impl Iterator<Item = String> {
    let outcome = if result["cancelled"] == true {
        Some("(cancelled)".into())
    } else {
        result["exitCode"]
            .as_i64()
            .filter(|&code| code != 0)
            .map(|code| format!("(exit {code})"))
    };
    let truncation = result["fullOutputPath"]
        .as_str()
        .filter(|_| result["truncated"] == true)
        .map(|path| format!("Output truncated. Full output: {}", printable(path)));
    [outcome, truncation].into_iter().flatten()
}

pub(crate) fn renderer_text(text: &str) -> String {
    if !text.contains('\x1b') {
        return printable(text);
    }
    let mut result = String::with_capacity(text.len());
    let mut pos = 0;
    while pos < text.len() {
        if text.as_bytes()[pos] == 0x1b {
            let length = crate::wrap::ansi_code_length(text, pos);
            if length > 0 {
                // Styles, links, prompt marks and images. Not the clipboard, the title or
                // cursor moves, which text an extension passes on could contain.
                let code = &text[pos + 1..pos + length];
                let styled = code.starts_with('[') && code.ends_with(['m', 'K']);
                let linked = ["_", "]8;", "]133;", "]1337;File="]
                    .iter()
                    .any(|start| code.starts_with(start));
                // Nothing may hide inside: a terminal acts on a sequence that
                // starts within another one.
                let clean = if styled {
                    code[1..code.len() - 1].bytes().all(|b| (0x20..=0x3f).contains(&b))
                } else {
                    let body = code.strip_suffix('\x07').or_else(|| code.strip_suffix("\x1b\\"));
                    body.is_some_and(|body| body.chars().all(|c| c == '\t' || !c.is_control()))
                };
                if (styled || linked) && clean {
                    result.push_str(&text[pos..pos + length]);
                }
                if clean || !(styled || linked) {
                    pos += length;
                    continue;
                }
                // Drop only the ESC and filter what follows like any other text.
            }
        }
        let character = text[pos..].chars().next().unwrap();
        if character == '\n' || character == '\t' || !character.is_control() {
            result.push(character);
        }
        pos += character.len_utf8();
    }
    result
}
pub(crate) fn styles() -> &'static regex_lite::Regex {
    static SGR: std::sync::LazyLock<regex_lite::Regex> =
        std::sync::LazyLock::new(|| regex_lite::Regex::new(r"\x1b\[[0-9;:]*m").unwrap());
    &SGR
}

fn format_compact_tokens(n: u64) -> String {
    crate::usage::format_tokens(n)
}

fn short_tool_label(name: &str, args: &Value) -> Option<String> {
    let raw = match name {
        // The path as the model gave it, not the bare file name: with parallel
        // calls the results arrive after all the headers, and `src/x.rs` vs
        // `tests/x.rs` is how a result is matched to its call.
        "read" | "write" | "edit" => args["path"].as_str().map(str::to_owned),
        "grep" => args["pattern"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|p| format!("\"{p}\"")),
        "find" => args["pattern"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        "ls" => Some(args["path"].as_str().unwrap_or(".").to_owned()),
        "bash" | "powershell" => {
            let cmd = args["command"]
                .as_str()
                .and_then(|c| c.lines().next())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let desc = args["description"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match (desc, cmd) {
                (Some(d), Some(c)) => Some(format!("{d} · $ {c}")),
                (Some(d), None) => Some(d.to_owned()),
                (None, Some(c)) => Some(c.to_owned()),
                (None, None) => None,
            }
        }
        _ => None,
    }?;
    let clean = super::strip_ansi_and_controls(&raw, false);
    Some(crate::session_picker::clipped_ellipsis(&clean, 32))
}

fn render_image_read_result(
    result: &Value,
    identity: Option<&str>,
    is_error: bool,
    label: Option<&str>,
    images: &Images,
    fullscreen: bool,
    width: usize,
) -> String {
    let mut parts = Vec::new();
    for part in result["content"].members().filter(|p| p["type"] == "image") {
        let mime = part["mimeType"].as_str().unwrap_or("image/unknown");
        let dims = part["data"]
            .as_str()
            .and_then(|d| crate::terminal_image::get_image_dimensions(d, mime))
            .map(|d| format!(" · {}×{}", d.width_px, d.height_px))
            .unwrap_or_default();
        parts.push(format!("{mime}{dims}"));
    }
    let summary = if parts.is_empty() {
        "image".to_owned()
    } else {
        parts.join(", ")
    };
    let glyph = if is_error {
        crate::canvas::error("✗")
    } else {
        crate::canvas::success("✓")
    };
    let max_w = width.saturating_sub(6).max(24);
    let text = match label {
        Some(l) if !l.is_empty() => format!("{l} · {summary}"),
        _ => summary,
    };
    let mut out = format!(
        "   {glyph} {}",
        crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&text, max_w))
    );
    if images.show {
        let rendered = images.rendered(
            result,
            identity,
            fullscreen,
            width.saturating_sub(3).max(16),
        );
        if !rendered.is_empty() {
            for line in rendered {
                out.push('\n');
                if !line.is_empty() {
                    out.push_str("   ");
                    out.push_str(&line);
                }
            }
            // One blank row underneath so the inline image never touches the
            // working line or next transcript block.
            out.push('\n');
        }
    }
    out
}

/// Self-contained single-line launch header for a `subagent` tool call.
/// Used both during live streaming (`tool_execution_start`) and during saved
/// transcript replay (`Ctrl+O`, resize, overlay dismissal, `/resume`) so
/// parallel subagents never interleave unclosed box borders.
pub(crate) fn render_subagent_launch(args: &Value, width: usize) -> String {
    let group = args["tasks"].len();
    let fallback = if group > 1 { format!("{group} agents") } else { "agent".to_owned() };
    let handle = super::strip_ansi_and_controls(
        args["handle"].as_str().or_else(|| args["role"].as_str()).unwrap_or(&fallback),
        false,
    );
    let role = super::strip_ansi_and_controls(args["role"].as_str().unwrap_or(""), false);
    let mode = args["mode"]
        .as_str()
        .or_else(|| (args["read_only"] == true).then_some("read_only"))
        .unwrap_or("coding");
    let bg = crate::subagent::wants_background(args);
    let harness = args["harness"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("typo"))
        .map(|s| super::strip_ansi_and_controls(s, false));
    let task = super::strip_ansi_and_controls(
        args["task"].as_str().unwrap_or("").lines().next().unwrap_or(""),
        false,
    );
    // `Helper A` beside `helper-a` is a second name, not a role.
    let plain = |text: &str| text.to_lowercase().replace(['-', '_'], " ");
    let label = if !role.is_empty() && plain(&role) != plain(&handle) {
        format!("{handle} · {role}")
    } else {
        handle
    };
    let mut parts = Vec::new();
    if let Some(h) = harness {
        parts.push(h);
    }
    parts.push(mode.to_owned());
    if bg {
        parts.push("bg".to_owned());
    }
    let tag = parts.join(" · ");
    let prefix = format!(" ● Agent · {label} [{tag}]");
    let prefix_w = crate::width::visible_width(&prefix);
    let max_w = width.saturating_sub(2).max(36);
    if task.trim().is_empty() || prefix_w + 4 >= max_w {
        return crate::canvas::bold_accent(&crate::session_picker::clipped_ellipsis(
            &prefix, max_w,
        ));
    }
    let task_budget = max_w.saturating_sub(prefix_w + 2);
    let task_clip = crate::session_picker::clipped_ellipsis(task.trim(), task_budget);
    format!(
        "{}  {}",
        crate::canvas::bold_accent(&prefix),
        crate::canvas::muted(&task_clip)
    )
}

/// The name the agent was given, else `Agent N`.
fn agent_name(id: &str, handle: &str, title: &str, kind: &str) -> String {
    // A single agent's handle repeats its kind when nothing else was asked for.
    let handle = if handle == kind { "" } else { handle };
    super::tasks::agent_name(id, handle, title).unwrap_or_else(|| match id.strip_prefix("sa-") {
        Some(number) => format!("Agent {}", super::strip_ansi_and_controls(number, false)),
        None => "Agent".to_owned(),
    })
}

/// `sa-1` in a call reads as `Agent 1`; a name stays as it is.
fn called(target: &str) -> String {
    match target.strip_prefix("sa-") {
        Some(number) => format!("Agent {number}"),
        None => target.to_owned(),
    }
}

/// `3 · sleeper 1`, with the panel's number for the agent when it has one.
fn numbered(id: &str, name: &str) -> String {
    match id.strip_prefix("sa-") {
        Some(number) if name != format!("Agent {number}") => format!("{} · {name}", super::strip_ansi_and_controls(number, false)),
        _ => name.to_owned(),
    }
}

/// `✓ 1 · sleeper 1 · 0:06 · first line of its answer` for each agent of a group.
fn group_rows(runs: &Value) -> Vec<String> {
    runs.members()
        .map(|run| {
            let mark = match run["status"].as_str() {
                Some("completed") => "✓",
                Some("aborted") => "⊘",
                _ => "✗",
            };
            let role = run["agent"].as_str().unwrap_or("worker");
            let id = run["subagentId"].as_str().unwrap_or("");
            // Without a name of its own, `planner` says more than `Agent 1`.
            let (handle, title) = (run["name"].as_str().unwrap_or(""), run["title"].as_str().unwrap_or(""));
            let name = match super::tasks::agent_name(id, handle, title) {
                None if role != "worker" => role.to_owned(),
                _ => agent_name(id, handle, title, role),
            };
            let who = numbered(id, &name);
            let time = run["elapsedMs"]
                .as_u64()
                .filter(|&ms| ms > 0)
                .map_or_else(String::new, |ms| format!(" · {}", super::tasks::clock(ms)));
            let said = run["preview"].as_str().or_else(|| run["error"].as_str()).unwrap_or("");
            // All of it on one row: a first line like "Done. Output:" says nothing.
            let said = super::markdown::without_bold(said).replace("```", " ");
            let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
            super::strip_ansi_and_controls(&format!("{mark} {who}{time} · {said}"), false)
        })
        .collect()
}

/// What `/workflow run build` says at the end: the verdict, a line per agent, and all the last one said.
/// The result's own text is written for the model.
pub(super) fn build_report(details: &Value, width: usize) -> String {
    let rows = group_rows(&details["runs"]);
    let last = rows.len().saturating_sub(1);
    let rows = rows.into_iter().enumerate().map(|(i, row)| {
        let row = if i == last { row } else { crate::session_picker::clipped_ellipsis(&row, width.saturating_sub(4).max(36)) };
        format!("  {row}")
    });
    let agents = details["role"].as_str().unwrap_or("").replace(" completed", " agents finished");
    let time = super::tasks::clock(details["elapsedMs"].as_u64().unwrap_or(0));
    std::iter::once(format!("Workflow build · {agents} · {time}"))
        .chain(rows)
        .chain(details["review"].as_str().map(str::to_owned))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Complete, self-contained 4-sided Kimi rounded card for a `subagent` tool
/// result. Used identically across live fullscreen streaming, regular
/// scrollback mode, `Ctrl+O` expand/collapse, terminal resize, overlay
/// dismissal, and `/resume` replay.
pub(crate) fn render_subagent_card(
    details: &Value,
    is_error: bool,
    result_text: &str,
    expanded: bool,
    width: usize,
) -> String {
    // Several agents started in the background: one line each.
    if details["started"].is_array() {
        let lines: Vec<String> = details["started"]
            .members()
            .map(|agent| {
                let handle = super::strip_ansi_and_controls(agent["handle"].as_str().unwrap_or("agent"), false);
                let who = agent["subagentId"].as_str().map_or_else(
                    || handle.clone(),
                    |id| numbered(id, &agent_name(id, &handle, agent["role"].as_str().unwrap_or(""), "")),
                );
                let text = match (agent["error"].as_str(), agent["state"].as_str()) {
                    (Some(error), _) => format!("{who} was not started: {}", super::strip_ansi_and_controls(error, false)),
                    (None, Some("completed")) => format!("{who} finished in the background · /panel"),
                    (None, Some("failed" | "aborted")) => format!("{who} stopped before it finished · /panel"),
                    (None, Some("cut off")) => format!("{who}: {}", crate::subagent::STOPPED_AT_CLOSE),
                    (None, Some("switched")) => format!("{who}: {}", crate::subagent::STOPPED_AT_SWITCH),
                    (None, Some("prior")) => format!("{who} was started in a prior session"),
                    (None, _) => format!("{who} is running in the background · /panel"),
                };
                let text = format!("   ↳ {text}");
                crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&text, width))
            })
            .collect();
        return lines.join("\n");
    }
    let box_w = width.saturating_sub(2).max(35);
    let inner_w = box_w.saturating_sub(2);
    let handle = super::strip_ansi_and_controls(
        details["handle"].as_str().unwrap_or("agent"),
        false,
    );
    let role = super::strip_ansi_and_controls(details["role"].as_str().unwrap_or(""), false);
    // The stored text of a denial is written for the model.
    let denied = denial(result_text);
    let result_text = denied.unwrap_or(result_text);
    // Unknown for a call that was blocked or stopped: say nothing rather than 0.0s.
    let elapsed = details["elapsedMs"].as_u64();
    let tokens = details["usage"]["totalTokens"].as_u64().unwrap_or(0);
    let messages_count = details["messagesCount"].as_usize().unwrap_or(0);
    let task = super::strip_ansi_and_controls(
        details["task"].as_str().unwrap_or("").lines().next().unwrap_or(""),
        false,
    );
    let status = details["status"].as_str().unwrap_or(if is_error {
        "failed"
    } else {
        "completed"
    });

    // `sa-1` is an internal id: the panel's number and name say more.
    let id = details["subagentId"].as_str().filter(|id| !id.is_empty());
    let id = id.unwrap_or(if handle.starts_with("sa-") { &handle } else { "" });
    let is_group = details["runs"].is_array();
    let who = if is_group { handle.clone() } else { numbered(id, &agent_name(id, &handle, &role, "")) };

    // The full card needs at least 36 columns for its border and contents.
    // Keep an honest one-line receipt in narrower terminals instead of letting
    // the card erase neighboring UI during a resize.
    if width < 36 {
        let state = match status {
            "completed" => "finished",
            "running" | "queued" => "running",
            "launched" => "launched",
            "aborted" => "stopped",
            _ => "failed",
        };
        let line = crate::session_picker::clipped_ellipsis(&format!("{who} {state}"), width);
        return crate::canvas::muted(&line);
    }

    // Compact single-line receipt when a background subagent is first launched
    // (avoid repeating an empty 3-line box right beneath the launch header;
    // live progress animates in the docked Kimi panel and completion renders
    // full Kimi rounded cards via `wait_subagent` or session replay).
    if !expanded && matches!(status, "running" | "queued") {
        let line = format!("   ↳ {who} is running in the background · /panel");
        return crate::canvas::muted(&crate::session_picker::clipped(
            &line,
            width.saturating_sub(1).max(36),
        ));
    }

    let (badge_plain, badge_styled) = match status {
        "completed" => ("✓", crate::canvas::success("✓")),
        "running" | "queued" => ("▶", crate::canvas::accent("▶")),
        "launched" => ("◆", crate::canvas::muted("◆")),
        "aborted" => ("⊘", crate::canvas::warning("⊘")),
        _ => ("✗", crate::canvas::error("✗")),
    };
    let harness = details["harness"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("typo"))
        .map(|s| super::strip_ansi_and_controls(s, false));
    let mut label = who;
    if is_group && !role.is_empty() {
        // A group's role is its count, said as the panel says it.
        label = format!("{label} · {}", role.replace(" completed", " finished"));
    }
    if let Some(harness) = harness {
        label = format!("{label} [{harness}]");
    }
    let meta = if matches!(status, "running" | "queued") {
        "bg".to_owned()
    } else if status == "launched" {
        "bg (prior session)".to_owned()
    } else if denied.is_some() {
        "denied".to_owned()
    } else {
        let tokens = (tokens > 0).then(|| format!("{}t", format_compact_tokens(tokens)));
        elapsed
            .map(super::tasks::clock)
            .into_iter()
            .chain(tokens)
            .collect::<Vec<_>>()
            .join(" · ")
    };

    // Preserve `meta` (depth/time/tokens) on the top border even when handle/role is long.
    let meta_suffix = if meta.is_empty() { " ".to_owned() } else { format!(" · {meta} ") };
    let meta_w = crate::width::visible_width(&meta_suffix);
    let top_rest_budget = box_w.saturating_sub(6); // "╭─ " + badge + " " + rest + "╮"
    let top_rest_clip = if meta_w + 6 <= top_rest_budget {
        let label_budget = top_rest_budget.saturating_sub(meta_w);
        let label_clip = crate::footer::truncate(&label, label_budget, "…");
        format!("{label_clip}{meta_suffix}")
    } else {
        crate::footer::truncate(&format!("{label}{meta_suffix}"), top_rest_budget, "…")
    };
    let top_used = 3 + crate::width::visible_width(badge_plain) + 1 + crate::width::visible_width(&top_rest_clip);
    let top_fill = box_w.saturating_sub(top_used + 1);
    let top_row = format!(
        "{} {badge_styled} {}{}",
        crate::canvas::border_accent("╭─"),
        crate::canvas::bold_accent(&top_rest_clip),
        crate::canvas::border_accent(&format!("{}╮", "─".repeat(top_fill)))
    );

    // The verdict of a `build` run, with what is still open.
    let review = super::strip_ansi_and_controls(details["review"].as_str().unwrap_or(""), true);
    let bar = crate::canvas::border_accent("│");
    let wrap_row = |content: &str| -> String {
        let truncated = crate::footer::truncate(content, inner_w, "…");
        let pad = inner_w.saturating_sub(crate::width::visible_width(&truncated));
        format!("{bar}{truncated}{}{bar}", " ".repeat(pad))
    };

    let mut rows = vec![top_row];

    if !task.trim().is_empty() {
        let task_budget = inner_w.saturating_sub(9);
        let task_clip = crate::session_picker::clipped_ellipsis(task.trim(), task_budget);
        rows.push(wrap_row(&format!(
            "  {} {}",
            crate::canvas::dim("Task:"),
            crate::canvas::muted(&task_clip)
        )));
    }

    let mut clean_result = super::strip_ansi_and_controls(result_text, true);
    if status == "failed" && clean_result.contains("{\"") {
        let raw = details["error"].as_str().unwrap_or(&clean_result);
        let model = details["model"].as_str().unwrap_or("");
        // The provider's own words, which may carry escapes of their own.
        let said = agent_failure(raw, model, details["provider"].as_str().unwrap_or(""));
        clean_result = super::strip_ansi_and_controls(&said, true);
    }
    let tool_count = details["toolCalls"].len();

    if expanded && details["runs"].is_array() {
        for row in group_rows(&details["runs"]) {
            rows.push(wrap_row(&format!("  {row}")));
        }
        for run in details["runs"].members() {
            let said = run["preview"].as_str().or_else(|| run["error"].as_str()).unwrap_or("");
            for line in super::strip_ansi_and_controls(said, true).lines().take(20) {
                rows.push(wrap_row(&crate::canvas::muted(&format!("    {line}"))));
            }
        }
        rows.extend(review.lines().map(|line| wrap_row(&format!("  {line}"))));
    } else if expanded {
        for tc in details["toolCalls"].members() {
            let tname = super::strip_ansi_and_controls(tc["name"].as_str().unwrap_or("tool"), false);
            let targ = super::strip_ansi_and_controls(tc["summary"].as_str().unwrap_or(""), false);
            let tstatus = tc["status"].as_str().unwrap_or("ok");
            let tg = match tstatus {
                "ok" => "✓",
                "error" => "✗",
                _ => "…",
            };
            let line = if targ.is_empty() {
                format!("  ↳ {tg} {tname}")
            } else {
                format!("  ↳ {tg} {tname} {targ}")
            };
            rows.push(wrap_row(&crate::canvas::muted(&line)));
        }
        let body_w = inner_w.saturating_sub(4).max(16);
        let mut body_lines = Vec::new();
        for raw_line in clean_result.lines() {
            let mut cur = String::new();
            let mut cur_w = 0usize;
            for ch in raw_line.chars() {
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if cur_w + cw > body_w && !cur.is_empty() {
                    body_lines.push(std::mem::take(&mut cur));
                    cur_w = 0;
                }
                cur.push(ch);
                cur_w += cw;
            }
            if !cur.is_empty() || raw_line.is_empty() {
                body_lines.push(cur);
            }
        }
        let limit = 60usize;
        for line in body_lines.iter().take(limit) {
            rows.push(wrap_row(&format!("  {line}")));
        }
        if body_lines.len() > limit {
            rows.push(wrap_row(&crate::canvas::dim(&format!(
                "  … (+{} more lines — inspect full transcript in /panel)",
                body_lines.len() - limit
            ))));
        }
    } else if matches!(status, "running" | "queued") {
        rows.push(wrap_row(&crate::canvas::muted(
            "  Running in background · live updates in panel below",
        )));
    } else if status == "launched" {
        rows.push(wrap_row(&crate::canvas::muted(
            "  Background agent launched in a prior session",
        )));
    } else if details["runs"].is_array() {
        // A group's result text is written for the model; show a line per agent.
        for row in group_rows(&details["runs"]) {
            rows.push(wrap_row(&crate::canvas::muted(&format!("  {row}"))));
        }
        rows.extend(review.lines().map(|line| wrap_row(&format!("  {line}"))));
    } else {
        let mut meta_parts = Vec::new();
        if tool_count > 0 {
            let noun = if tool_count == 1 { "tool" } else { "tools" };
            meta_parts.push(format!("{tool_count} {noun}"));
            // Highlight notable write/edit file path from the tool trace when available.
            if let Some(key_tool) = details["toolCalls"].members().rev().find(|tc| {
                matches!(tc["name"].as_str(), Some("write" | "edit"))
                    && !tc["summary"].as_str().unwrap_or("").is_empty()
            }) {
                let tname = key_tool["name"].as_str().unwrap_or("edit");
                let targ = super::strip_ansi_and_controls(
                    key_tool["summary"].as_str().unwrap_or(""),
                    false,
                );
                let short_path = targ.rsplit('/').next().unwrap_or(&targ);
                meta_parts.push(format!("{tname} {short_path}"));
            }
        }
        if messages_count > 0 {
            let noun = if messages_count == 1 { "msg" } else { "msgs" };
            meta_parts.push(format!("{messages_count} {noun}"));
        }
        if !meta_parts.is_empty() {
            rows.push(wrap_row(&crate::canvas::dim(&format!(
                "  {}",
                meta_parts.join(" · ")
            ))));
        }
        let answer_lines: Vec<String> = clean_result
            .lines()
            .map(str::trim)
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with("[Subagent ")
                    && !l.starts_with("Subagent ")
                    && !l.starts_with("Started background subagent ")
            })
            .map(str::to_owned)
            .collect();
        let summary_source = if !answer_lines.is_empty() {
            answer_lines.join(" ")
        } else {
            clean_result
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("")
                .to_owned()
        };
        if !summary_source.is_empty() {
            let body_w = inner_w.saturating_sub(4).max(16);
            let mut wrapped_lines: Vec<String> = Vec::new();
            let mut cur = String::new();
            let mut cur_w = 0usize;
            for word in summary_source.split_whitespace() {
                let ww = crate::width::visible_width(word);
                if cur_w > 0 && cur_w + 1 + ww > body_w {
                    wrapped_lines.push(std::mem::take(&mut cur));
                    cur_w = 0;
                    if wrapped_lines.len() >= 2 {
                        // More follows: Ctrl+O shows it.
                        let last = &mut wrapped_lines[1];
                        *last = format!("{}…", crate::session_picker::clipped(last, body_w - 1));
                        break;
                    }
                }
                if cur_w > 0 {
                    cur.push(' ');
                    cur_w += 1;
                }
                cur.push_str(word);
                cur_w += ww;
            }
            if !cur.is_empty() && wrapped_lines.len() < 2 {
                wrapped_lines.push(cur);
            }
            for line in wrapped_lines {
                rows.push(wrap_row(&crate::canvas::muted(&format!("  {line}"))));
            }
        }
    }

    let foot_raw = if matches!(status, "running" | "queued") {
        " live panel below · /panel "
    } else if expanded {
        " Ctrl+O collapse · /panel "
    } else {
        " Ctrl+O expand · /panel "
    };
    let foot_clip = crate::session_picker::clipped(foot_raw, box_w.saturating_sub(4));
    let foot_fill = box_w.saturating_sub(2 + crate::width::visible_width(&foot_clip) + 1);
    let bottom_row = format!(
        "{}{}{}",
        crate::canvas::border_accent("╰─"),
        crate::canvas::dim(&foot_clip),
        crate::canvas::border_accent(&format!("{}╯", "─".repeat(foot_fill)))
    );
    rows.push(bottom_row);
    rows.into_iter()
        .map(|row| format!(" {row}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Clean single-line call header for native subagent/bus tools AND built-in
/// file/shell tools (Muse Code / Claude Code / FreePi style — never raw JSON).
/// Another call was printed since this one started: name the call its result belongs to again,
/// on one row and without its preview, so it does not read as a second call.
fn result_header(header: &str) -> String {
    let name = header.trim_start_matches('\n').lines().next().unwrap_or_default();
    format!("{name}{}", crate::canvas::muted(" · result"))
}

pub(crate) fn render_bus_tool_call(name: &str, args: &Value, width: usize) -> Option<String> {
    let max_w = width.saturating_sub(2).max(36);
    match name {
        "save_capability" => {
            let kind = super::strip_ansi_and_controls(
                args["kind"].as_str().unwrap_or("capability"),
                false,
            );
            let cap_name = super::strip_ansi_and_controls(
                args["name"].as_str().unwrap_or(""),
                false,
            );
            let scope = super::strip_ansi_and_controls(
                args["scope"].as_str().unwrap_or("project"),
                false,
            );
            let label = format!(" ● Save {kind} · {cap_name} ({scope})");
            Some(crate::canvas::bold_accent(
                &crate::session_picker::clipped_ellipsis(&label, max_w),
            ))
        }
        "reload_harness" => {
            let mode = super::strip_ansi_and_controls(
                args["mode"].as_str().unwrap_or("resources"),
                false,
            );
            let reason = super::strip_ansi_and_controls(
                args["reason"].as_str().unwrap_or(""),
                false,
            );
            let label = if reason.is_empty() {
                format!(" ↻ Reload harness · {mode}")
            } else {
                format!(" ↻ Reload harness ({mode}) · {reason}")
            };
            Some(crate::canvas::bold_accent(
                &crate::session_picker::clipped_ellipsis(&label, max_w),
            ))
        }
        "subagent" => Some(render_subagent_launch(args, width)),
        "wait_subagent" => {
            let action = args["action"].as_str().unwrap_or("wait");
            let target = args["subagent_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| called(&super::strip_ansi_and_controls(s, false)));
            let label = match (action, target.as_deref()) {
                ("abort", Some(t)) => format!(" ● Stop agent · {t}"),
                ("abort", None) => " ● Stop all agents".to_owned(),
                ("status", Some(t)) => format!(" ● Agent status · {t}"),
                ("status", None) => " ● Agent status".to_owned(),
                (_, Some(t)) => format!(" ● Wait · {t}"),
                (_, None) => " ● Wait for agents".to_owned(),
            };
            Some(crate::canvas::bold_accent(
                &crate::session_picker::clipped_ellipsis(&label, max_w),
            ))
        }
        "send_message" => {
            let to = called(&super::strip_ansi_and_controls(
                args["to"].as_str().unwrap_or("peer"),
                false,
            ));
            let topic = super::strip_ansi_and_controls(
                args["topic"].as_str().unwrap_or(""),
                false,
            );
            let msg = super::strip_ansi_and_controls(
                args["message"]
                    .as_str()
                    .unwrap_or("")
                    .lines()
                    .next()
                    .unwrap_or(""),
                false,
            );
            let prefix = if topic.is_empty() {
                format!(" ● Message → {to}")
            } else {
                format!(" ● Message → {to} [{topic}]")
            };
            let prefix_w = crate::width::visible_width(&prefix);
            if msg.trim().is_empty() || prefix_w + 4 >= max_w {
                return Some(crate::canvas::bold_accent(
                    &crate::session_picker::clipped_ellipsis(&prefix, max_w),
                ));
            }
            let clip = crate::session_picker::clipped_ellipsis(
                msg.trim(),
                max_w.saturating_sub(prefix_w + 2),
            );
            Some(format!(
                "{}  {}",
                crate::canvas::bold_accent(&prefix),
                crate::canvas::muted(&clip)
            ))
        }
        "list_peers" => Some(crate::canvas::bold_accent(
            &crate::session_picker::clipped_ellipsis(
                " ● Peers · listing tree & workspace peers",
                max_w,
            ),
        )),
        "read" => {
            let path = super::strip_ansi_and_controls(args["path"].as_str().unwrap_or(""), false);
            let range = match (args["offset"].as_u64(), args["limit"].as_u64()) {
                // Inclusive, like Pi's tree label: offset 1 + limit 10 reads lines 1-10.
                (Some(o), Some(l)) => format!(":{o}-{}", o.saturating_add(l.max(1) - 1)),
                (Some(o), None) => format!(":{o}+"),
                (None, Some(l)) => format!(" (first {l} lines)"),
                _ => String::new(),
            };
            let detail = format!("{path}{range}");
            let clip = crate::session_picker::clipped_ellipsis(&detail, max_w.saturating_sub(10));
            Some(format!(
                " {} {}",
                crate::canvas::accent("● Read"),
                crate::canvas::muted(&clip)
            ))
        }
        "bash" | "powershell" => {
            let raw_cmd = args["command"].as_str().unwrap_or("");
            let line_count = raw_cmd.lines().count();
            let first = super::strip_ansi_and_controls(
                raw_cmd.lines().next().unwrap_or("").trim(),
                false,
            );
            let detail = if line_count > 1 {
                format!("{first} … +{} lines", line_count - 1)
            } else {
                first
            };
            // Named like the other cards ("● Write"): the header shows before the command
            // runs and stays when it is denied, so a past-tense "Ran" would be wrong.
            let title = if name == "powershell" { "● PowerShell" } else { "● Bash" };
            let desc = args["description"]
                .as_str()
                .map(|s| super::strip_ansi_and_controls(s, false))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            // Keep both the plain-English description and the actual command on line 1
            // so collapsed ToolRows, denied headers, and result headers always show what ran.
            let combined = match (desc, detail.is_empty()) {
                (Some(d), false) => format!("{d} · $ {detail}"),
                (Some(d), true) => d,
                (None, _) => detail,
            };
            let clip = crate::session_picker::clipped_ellipsis(
                &combined,
                max_w.saturating_sub(title.chars().count() + 3),
            );
            Some(format!(
                " {} {}",
                crate::canvas::accent(title),
                crate::canvas::muted(&clip)
            ))
        }
        "write" => {
            let path = super::strip_ansi_and_controls(args["path"].as_str().unwrap_or(""), false);
            let display_path = std::env::current_dir()
                .ok()
                .and_then(|cwd| {
                    std::path::Path::new(&path)
                        .strip_prefix(&cwd)
                        .ok()
                        .map(|p| p.to_string_lossy().into_owned())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| path.clone());
            let clip = crate::session_picker::clipped_ellipsis(&display_path, max_w.saturating_sub(11));
            let linked = if !path.is_empty()
                && let Ok(url) = url::Url::from_file_path(std::path::Path::new(&path))
            {
                format!("\x1b]8;;{url}\x07{}\x1b]8;;\x07", crate::canvas::muted(&clip))
            } else {
                crate::canvas::muted(&clip)
            };
            let mut out = vec![format!(
                " {} {}",
                crate::canvas::accent("● Write"),
                linked
            )];
            let content =
                super::strip_ansi_and_controls(args["content"].as_str().unwrap_or(""), true);
            let lines: Vec<&str> = content.trim_end().lines().collect();
            if lines.len() == 1 {
                let clipped =
                    crate::session_picker::clipped_ellipsis(lines[0], max_w.saturating_sub(5));
                out.push(format!("     {}", crate::canvas::dim(&clipped)));
            } else if lines.len() > 1 {
                out.push(format!(
                    "     {}",
                    crate::canvas::dim(&format!("{} lines · click for diff", lines.len()))
                ));
            }
            Some(out.join("\n"))
        }
        "edit" => {
            let path = super::strip_ansi_and_controls(args["path"].as_str().unwrap_or(""), false);
            let clip = crate::session_picker::clipped_ellipsis(&path, max_w.saturating_sub(10));
            let linked = if !path.is_empty()
                && let Ok(url) = url::Url::from_file_path(std::path::Path::new(&path))
            {
                format!("\x1b]8;;{url}\x07{}\x1b]8;;\x07", crate::canvas::muted(&clip))
            } else {
                crate::canvas::muted(&clip)
            };
            Some(format!(
                " {} {}",
                crate::canvas::accent("● Edit"),
                linked
            ))
        }
        "grep" => {
            let pattern =
                super::strip_ansi_and_controls(args["pattern"].as_str().unwrap_or(""), false);
            let path = super::strip_ansi_and_controls(args["path"].as_str().unwrap_or(""), false);
            let detail = if path.is_empty() {
                format!("\"{pattern}\"")
            } else {
                format!("\"{pattern}\" in {path}")
            };
            let clip = crate::session_picker::clipped_ellipsis(&detail, max_w.saturating_sub(10));
            Some(format!(
                " {} {}",
                crate::canvas::accent("● Grep"),
                crate::canvas::muted(&clip)
            ))
        }
        "find" => {
            let pattern =
                super::strip_ansi_and_controls(args["pattern"].as_str().unwrap_or("*"), false);
            let path = super::strip_ansi_and_controls(args["path"].as_str().unwrap_or(""), false);
            let detail = if path.is_empty() {
                pattern
            } else {
                format!("{pattern} in {path}")
            };
            let clip = crate::session_picker::clipped_ellipsis(&detail, max_w.saturating_sub(10));
            Some(format!(
                " {} {}",
                crate::canvas::accent("● Find"),
                crate::canvas::muted(&clip)
            ))
        }
        "ls" => {
            let path = super::strip_ansi_and_controls(args["path"].as_str().unwrap_or("."), false);
            let clip = crate::session_picker::clipped_ellipsis(&path, max_w.saturating_sub(10));
            Some(format!(
                " {} {}",
                crate::canvas::accent("● List"),
                crate::canvas::muted(&clip)
            ))
        }
        _ => None,
    }
}

/// What to call one entry of a `list_peers` result.
fn peer_name(peer: &Value) -> String {
    let address = &peer["address"];
    let name = [&address["handle"], &address["agentId"]].into_iter().find_map(|name| name.as_str().filter(|name| !name.is_empty()));
    super::strip_ansi_and_controls(name.unwrap_or("peer"), false)
}

/// Clean, human-readable rendering for built-in and subagent/bus tool results.
pub(crate) fn render_bus_tool_result(
    name: &str,
    details: &Value,
    is_error: bool,
    result_text: &str,
    expanded: bool,
    width: usize,
) -> Option<String> {
    render_bus_tool_result_labeled(name, details, is_error, result_text, expanded, width, None)
}

pub(crate) fn render_bus_tool_result_labeled(
    name: &str,
    details: &Value,
    is_error: bool,
    result_text: &str,
    expanded: bool,
    width: usize,
    label: Option<&str>,
) -> Option<String> {
    let result_text = denial(result_text).unwrap_or(result_text);
    let tag = |summary: &str| match label {
        Some(l) if !l.is_empty() => format!("{l} · {summary}"),
        _ => summary.to_owned(),
    };
    match name {
        // The built-in `build` workflow ends like any group of agents: one row per agent.
        "workflow" if details["kind"] == "freepi_subagent" => {
            Some(render_subagent_card(details, is_error, result_text, expanded, width))
        }
        "save_capability" => {
            if is_error {
                let first = result_text.lines().next().unwrap_or("Save failed");
                return Some(crate::canvas::error(&format!(
                    "   ✗ {}",
                    crate::session_picker::clipped_ellipsis(
                        &super::strip_ansi_and_controls(first, false),
                        width.saturating_sub(6).max(32),
                    )
                )));
            }
            let kind = super::strip_ansi_and_controls(
                details["kind"].as_str().unwrap_or("capability"),
                false,
            );
            let cap_name = super::strip_ansi_and_controls(
                details["name"].as_str().unwrap_or(""),
                false,
            );
            let path = super::strip_ansi_and_controls(
                details["path"].as_str().unwrap_or(""),
                false,
            );
            let line = format!("   ✓ Saved {kind} `{cap_name}` → {path}");
            Some(crate::canvas::success(
                &crate::session_picker::clipped_ellipsis(&line, width.saturating_sub(2).max(36)),
            ))
        }
        "reload_harness" => {
            if is_error {
                let first = result_text.lines().next().unwrap_or("Reload failed");
                return Some(crate::canvas::error(&format!(
                    "   ✗ {}",
                    crate::session_picker::clipped_ellipsis(
                        &super::strip_ansi_and_controls(first, false),
                        width.saturating_sub(6).max(32),
                    )
                )));
            }
            let mode = details["mode"].as_str().unwrap_or("resources");
            let surviving = details["survivingSubagents"].as_usize().unwrap_or(0);
            let sub_part = if surviving > 0 {
                format!(" · {surviving} subagent{} survived", if surviving == 1 { "" } else { "s" })
            } else {
                String::new()
            };
            let line = if mode == "exec" {
                let ver = details["verifiedVersion"].as_str().unwrap_or("verified");
                format!("   ↻ Re-execing binary ({ver}){sub_part}")
            } else {
                let skills = details["skills"].as_usize().unwrap_or(0);
                let agents = details["agents"].as_usize().unwrap_or(0);
                let exts = details["extensions"].as_usize().unwrap_or(0);
                format!(
                    "   ↻ Reloaded {skills} skill(s), {agents} agent(s), {exts} extension(s){sub_part}"
                )
            };
            Some(crate::canvas::success(
                &crate::session_picker::clipped_ellipsis(&line, width.saturating_sub(2).max(36)),
            ))
        }
        "wait_subagent" => {
            if details["subagents"].is_array() && !details["subagents"].is_empty() {
                let mut completed = 0usize;
                let mut failed = 0usize;
                let mut aborted = 0usize;
                let mut running = 0usize;
                let mut max_elapsed_ms = 0u64;
                let mut total_tokens = 0u64;
                let mut cards = Vec::new();
                for sub in details["subagents"].members() {
                    match sub["status"].as_str().unwrap_or("completed") {
                        "completed" => completed += 1,
                        "aborted" => aborted += 1,
                        "running" | "queued" => running += 1,
                        _ => failed += 1,
                    }
                    max_elapsed_ms = max_elapsed_ms.max(sub["elapsedMs"].as_u64().unwrap_or(0));
                    total_tokens += sub["usage"]["totalTokens"].as_u64().unwrap_or(0);
                    let sub_text = sub["output"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| sub["finalOutput"].as_str().filter(|s| !s.trim().is_empty()))
                        .or_else(|| sub["transcript"].as_str().filter(|s| !s.trim().is_empty()))
                        .or_else(|| sub["error"].as_str())
                        .unwrap_or("");
                    let sub_err = sub["status"] == "failed";
                    cards.push(render_subagent_card(sub, sub_err, sub_text, expanded, width));
                }
                let mut status_parts = Vec::new();
                if completed > 0 {
                    status_parts.push(format!("{completed} finished"));
                }
                if running > 0 {
                    status_parts.push(format!("{running} working"));
                }
                if aborted > 0 {
                    status_parts.push(format!("{aborted} stopped"));
                }
                if failed > 0 {
                    status_parts.push(format!("{failed} failed"));
                }
                let elapsed = super::tasks::clock(max_elapsed_ms);
                let badge = if failed > 0 && completed > 0 {
                    crate::canvas::warning("⚠")
                } else if failed > 0 {
                    crate::canvas::error("✗")
                } else if aborted > 0 && completed == 0 {
                    crate::canvas::warning("⊘")
                } else {
                    crate::canvas::success("✓")
                };
                let stats = if total_tokens > 0 {
                    format!("{elapsed} · {} tok", format_compact_tokens(total_tokens))
                } else {
                    elapsed
                };
                let summary = format!(
                    "   {badge} {} · {}",
                    crate::canvas::muted(&status_parts.join(", ")),
                    crate::canvas::dim(&stats)
                );
                let mut out = vec![summary];
                out.extend(cards);
                return Some(out.join("\n"));
            }
            if details["abortedAll"] == true {
                return Some(format!(
                    "   {} {}",
                    crate::canvas::warning("⊘"),
                    crate::canvas::muted("Stopped all agents")
                ));
            }
            if details.has_key("aborted") {
                let target = super::strip_ansi_and_controls(
                    details["target"].as_str().unwrap_or("agent"),
                    false,
                );
                return Some(if details["aborted"] == true {
                    format!(
                        "   {} {}",
                        crate::canvas::warning("⊘"),
                        crate::canvas::muted(&format!("Stopped agent {target}"))
                    )
                } else {
                    format!(
                        "   {}",
                        crate::canvas::dim(&format!("No working agent matching '{target}'"))
                    )
                });
            }
            let clean = super::strip_ansi_and_controls(result_text, false);
            let first = clean.lines().next().unwrap_or("").trim();
            if first.is_empty() {
                Some(crate::canvas::dim("   No agents found"))
            } else {
                Some(crate::canvas::muted(&format!("   {first}")))
            }
        }
        "send_message" => {
            if is_error {
                let clean = super::strip_ansi_and_controls(result_text, false);
                return Some(format!(
                    "   {} {}",
                    crate::canvas::error("✗"),
                    crate::canvas::muted(clean.lines().next().unwrap_or("Delivery failed").trim())
                ));
            }
            let to = super::strip_ansi_and_controls(
                details["to"].as_str().unwrap_or("peer"),
                false,
            );
            let mut lines = vec![format!(
                "   {} {}",
                crate::canvas::success("✓"),
                crate::canvas::muted(&format!("Delivered to {to}"))
            )];
            if details["reply"].is_object() {
                let from = super::strip_ansi_and_controls(
                    details["reply"]["from"].as_str().unwrap_or("peer"),
                    false,
                );
                let reply_text = super::strip_ansi_and_controls(
                    details["reply"]["text"].as_str().unwrap_or(""),
                    false,
                );
                let clip = crate::session_picker::clipped(
                    reply_text.trim(),
                    width.saturating_sub(21).max(24),
                );
                lines.push(format!(
                    "   {} {}: {}",
                    crate::canvas::accent("↳"),
                    crate::canvas::bold_accent(&from),
                    crate::canvas::muted(&clip)
                ));
            }
            Some(lines.join("\n"))
        }
        "list_peers" => {
            if !details["peers"].is_array() {
                return None;
            }
            let count = details["peers"].len();
            if count == 0 {
                return Some(crate::canvas::dim("   No active peers"));
            }
            if expanded {
                let mut lines = vec![crate::canvas::dim(&format!("   {count} peers:"))];
                for p in details["peers"].members() {
                    let handle = peer_name(p);
                    let status = super::strip_ansi_and_controls(
                        p["status"].as_str().unwrap_or("active"),
                        false,
                    );
                    let tier = super::strip_ansi_and_controls(
                        p["address"]["trustTier"].as_str().unwrap_or("subagent"),
                        false,
                    );
                    lines.push(crate::canvas::muted(&format!(
                        "     • {handle} ({status} · {tier})"
                    )));
                }
                return Some(lines.join("\n"));
            }
            let labels: Vec<String> = details["peers"]
                .members()
                .take(6)
                .map(|p| {
                    let handle = peer_name(p);
                    let status = super::strip_ansi_and_controls(
                        p["status"].as_str().unwrap_or("active"),
                        false,
                    );
                    format!("{handle} [{status}]")
                })
                .collect();
            let extra = if count > 6 {
                format!(" +{} more", count - 6)
            } else {
                String::new()
            };
            let line = format!("   {count} peers: {}{extra}", labels.join(", "));
            Some(crate::canvas::muted(&crate::session_picker::clipped(
                &line,
                width.saturating_sub(1).max(36),
            )))
        }
        "edit" => {
            if is_error {
                let clean = super::strip_ansi_and_controls(result_text, false);
                let first = clean.lines().next().unwrap_or("Edit failed").trim();
                let max_w = width.saturating_sub(6).max(24);
                return Some(format!(
                    "   {} {}",
                    crate::canvas::error("✗"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&tag(first), max_w))
                ));
            }
            let Some(diff) = details["diff"].as_str().filter(|s| !s.is_empty()) else {
                let clean = super::strip_ansi_and_controls(result_text, false);
                let first = clean.lines().next().unwrap_or("Edited").trim();
                let max_w = width.saturating_sub(6).max(24);
                return Some(format!(
                    "   {} {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&tag(first), max_w))
                ));
            };
            let diff_lines: Vec<&str> = diff.lines().collect();
            let added = diff_lines.iter().filter(|l| l.starts_with('+')).count();
            let removed = diff_lines.iter().filter(|l| l.starts_with('-')).count();
            let head = tag("Edited");
            if !expanded {
                return Some(format!(
                    "   {} {} ({} {}) {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&head),
                    crate::canvas::success(&format!("+{added}")),
                    crate::canvas::error(&format!("-{removed}")),
                    crate::canvas::dim("· Ctrl+O to expand"),
                ));
            }
            let mut out = vec![format!(
                "   {} {} ({} {})",
                crate::canvas::success("✓"),
                crate::canvas::muted(&head),
                crate::canvas::success(&format!("+{added}")),
                crate::canvas::error(&format!("-{removed}")),
            )];
            let max_w = width.saturating_sub(6).max(24);
            for line in &diff_lines {
                let clean = super::strip_ansi_and_controls(line, false);
                let clipped = crate::session_picker::clipped_ellipsis(&clean, max_w);
                let styled = if clean.starts_with('+') {
                    crate::canvas::success(&clipped)
                } else if clean.starts_with('-') {
                    crate::canvas::error(&clipped)
                } else {
                    crate::canvas::dim(&clipped)
                };
                out.push(format!("     {styled}"));
            }
            Some(out.join("\n"))
        }
        "write" => {
            let clean = super::strip_ansi_and_controls(result_text, false);
            let first = clean.lines().next().unwrap_or("Wrote file").trim();
            let max_w = width.saturating_sub(6).max(24);
            let msg = crate::session_picker::clipped_ellipsis(first, max_w);
            Some(if is_error {
                format!(
                    "   {} {}",
                    crate::canvas::error("✗"),
                    crate::canvas::muted(&msg)
                )
            } else {
                format!(
                    "   {} {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&msg)
                )
            })
        }
        "read" => {
            let max_w = width.saturating_sub(6).max(24);
            if is_error {
                let clean = super::strip_ansi_and_controls(result_text, false);
                let first = clean.lines().next().unwrap_or("Read failed").trim();
                let wrapped = crate::session_picker::wrap_with_hang(
                    &tag(first),
                    "",
                    "     ",
                    max_w,
                );
                let mut out = vec![format!(
                    "   {} {}",
                    crate::canvas::error("✗"),
                    crate::canvas::muted(wrapped.first().map(String::as_str).unwrap_or(first))
                )];
                for cont in wrapped.iter().skip(1) {
                    out.push(crate::canvas::muted(cont));
                }
                return Some(out.join("\n"));
            }
            if result_text.is_empty() {
                return None;
            }
            let lines: Vec<&str> = result_text.lines().collect();
            let line_count = lines.len();
            let noun = if line_count == 1 { "line" } else { "lines" };
            let header = tag(&format!("{line_count} {noun}"));
            if !expanded {
                return Some(format!(
                    "   {} {} {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&header, max_w.saturating_sub(20).max(16))),
                    crate::canvas::dim("· Ctrl+O to expand")
                ));
            }
            let mut out = vec![format!(
                "   {} {}",
                crate::canvas::success("✓"),
                crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&header, max_w))
            )];
            for line in lines {
                let clean = super::strip_ansi_and_controls(line, true);
                let clipped = crate::session_picker::clipped_ellipsis(&clean, max_w);
                out.push(format!("     {}", crate::canvas::dim(&clipped)));
            }
            Some(out.join("\n"))
        }
        "bash" | "powershell" => {
            let clean = super::strip_ansi_and_controls(result_text, true);
            let mut lines: Vec<&str> = clean.lines().filter(|l| !l.trim().is_empty()).collect();
            let max_w = width.saturating_sub(6).max(24);
            if lines.is_empty() {
                let msg = tag("(no output)");
                return Some(format!(
                    "   {} {}",
                    if is_error {
                        crate::canvas::error("✗")
                    } else {
                        crate::canvas::success("✓")
                    },
                    crate::canvas::dim(&crate::session_picker::clipped_ellipsis(&msg, max_w))
                ));
            }
            // Pull trailing "Command exited with code N" onto the error summary row
            // so failure exit codes are never hidden behind "+N more lines".
            let mut exit_badge: Option<String> = None;
            if is_error
                && let Some(last) = lines.last().copied()
                && let Some(code) = last.trim().strip_prefix("Command exited with code ")
            {
                exit_badge = Some(format!("exit {}", code.trim()));
                lines.pop();
            }
            let mut out = Vec::new();
            let preview_n = if expanded { lines.len().max(1) } else { 4usize };
            if is_error {
                let head = match (&exit_badge, label) {
                    (Some(ex), Some(l)) if !l.is_empty() => format!("{l} · {ex}"),
                    (Some(ex), _) => ex.clone(),
                    (None, Some(l)) if !l.is_empty() => {
                        let first = lines.first().copied().unwrap_or("Failed");
                        format!("{l} · {first}")
                    }
                    (None, _) => lines.first().copied().unwrap_or("Failed").to_owned(),
                };
                out.push(format!(
                    "   {} {}",
                    crate::canvas::error("✗"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&head, max_w))
                ));
                let body_start = usize::from(exit_badge.is_none() && label.is_none());
                let body_lines = &lines[body_start..];
                let body_limit = if expanded { body_lines.len() } else { 3usize };
                if body_lines.len() > body_limit {
                    let hidden = body_lines.len() - body_limit;
                    out.push(crate::canvas::dim(&format!(
                        "     … ({hidden} earlier {} · Ctrl+O to expand)", if hidden == 1 { "line" } else { "lines" }
                    )));
                    for line in &body_lines[hidden..] {
                        let clipped = crate::session_picker::clipped_ellipsis(line, max_w);
                        out.push(format!("     {}", crate::canvas::dim(&clipped)));
                    }
                } else {
                    for line in body_lines {
                        let clipped = crate::session_picker::clipped_ellipsis(line, max_w);
                        out.push(format!("     {}", crate::canvas::dim(&clipped)));
                    }
                }
            } else if let Some(l) = label.filter(|s| !s.is_empty()) {
                out.push(format!(
                    "   {} {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(l, max_w))
                ));
                // Like Pi: the end of the output is what matters, so show its last lines.
                let hidden = lines.len().saturating_sub(preview_n);
                if hidden > 0 {
                    out.push(crate::canvas::dim(&format!(
                        "     … ({hidden} earlier {} · Ctrl+O to expand)", if hidden == 1 { "line" } else { "lines" }
                    )));
                }
                for line in &lines[hidden..] {
                    let clipped = crate::session_picker::clipped_ellipsis(line, max_w);
                    out.push(format!("     {}", crate::canvas::dim(&clipped)));
                }
            } else {
                let hidden = lines.len().saturating_sub(preview_n);
                if hidden > 0 {
                    out.push(format!(
                        "   {} {}",
                        crate::canvas::success("✓"),
                        crate::canvas::dim(&format!("… ({hidden} earlier {} · Ctrl+O to expand)", if hidden == 1 { "line" } else { "lines" }))
                    ));
                }
                for (i, line) in lines[hidden..].iter().enumerate() {
                    let clipped = crate::session_picker::clipped_ellipsis(line, max_w);
                    if i == 0 && hidden == 0 {
                        out.push(format!(
                            "   {} {}",
                            crate::canvas::success("✓"),
                            crate::canvas::muted(&clipped)
                        ));
                    } else {
                        out.push(format!("     {}", crate::canvas::dim(&clipped)));
                    }
                }
            }
            Some(out.join("\n"))
        }
        "grep" | "find" | "ls" => {
            let clean = super::strip_ansi_and_controls(result_text, true);
            let lines: Vec<&str> = clean.lines().filter(|l| !l.trim().is_empty()).collect();
            let max_w = width.saturating_sub(6).max(24);
            if is_error {
                let first = lines.first().copied().unwrap_or("Failed").trim();
                return Some(format!(
                    "   {} {}",
                    crate::canvas::error("✗"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&tag(first), max_w))
                ));
            }
            let is_empty_sentinel = lines.is_empty()
                || (lines.len() == 1
                    && matches!(
                        lines[0].trim(),
                        "No matches found" | "No files found" | "(empty)" | "(empty directory)"
                    ));
            if is_empty_sentinel {
                let empty_msg = tag("no matches");
                return Some(format!(
                    "   {} {}",
                    crate::canvas::dim("○"),
                    crate::canvas::dim(&crate::session_picker::clipped_ellipsis(&empty_msg, max_w))
                ));
            }
            let count_str = tag(&format!(
                "{} {}",
                lines.len(),
                if lines.len() == 1 { "item" } else { "items" }
            ));
            let header = if !expanded && lines.len() > 3 {
                format!(
                    "   {} {} {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&count_str, max_w.saturating_sub(20).max(16))),
                    crate::canvas::dim("· Ctrl+O to expand")
                )
            } else {
                format!(
                    "   {} {}",
                    crate::canvas::success("✓"),
                    crate::canvas::muted(&crate::session_picker::clipped_ellipsis(&count_str, max_w))
                )
            };
            let mut out = vec![header];
            let limit = if expanded { lines.len() } else { 3 };
            for line in lines.iter().take(limit) {
                let clipped = crate::session_picker::clipped_ellipsis(line, max_w);
                out.push(format!("     {}", crate::canvas::dim(&clipped)));
            }
            Some(out.join("\n"))
        }
        _ => None,
    }
}

/// One-line header for tools without a dedicated renderer (MCP and extension tools):
/// `● server · tool  key=value …`, clipped to the terminal width.
/// A `!command` run by the user: `! command` in the bash-mode color, then its output
/// indented under it. Collapsed shows the first lines; Ctrl+O shows everything.
fn bash_block(message: &Value, expanded: bool, width: usize) -> String {
    const COLLAPSED_LINES: usize = 10;
    let command = printable(message["command"].as_str().unwrap_or_default());
    let mut rows = Vec::new();
    for (index, line) in command.lines().enumerate() {
        if index == 0 {
            let note = if message["excludeFromContext"] == true {
                crate::canvas::dim("   not sent to the model")
            } else {
                String::new()
            };
            rows.push(format!(" {}{note}", crate::canvas::bash(&format!("! {line}"), true)));
        } else {
            rows.push(format!("   {}", crate::canvas::bash(line, false)));
        }
    }
    let output = message["output"]
        .as_str()
        .unwrap_or_default()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = output.lines().collect();
    // Collapsed keeps the tail: the end of a build or login is what you want to see.
    let hidden = if expanded { 0 } else { lines.len().saturating_sub(COLLAPSED_LINES) };
    let body_width = width.saturating_sub(5).max(20);
    if hidden > 0 {
        // Cut output keeps only its end, so what is left cannot be counted.
        let count = if message["truncated"] == true { String::new() } else { format!("{hidden} ") };
        rows.push(crate::canvas::dim(&format!("   … {count}earlier lines")));
    }
    for line in &lines[hidden..] {
        let line = printable(line);
        if line.is_empty() {
            rows.push(String::new());
            continue;
        }
        for piece in crate::wrap::wrap_text_with_ansi(&line, body_width) {
            rows.push(format!("   {piece}"));
        }
    }
    for status in bash_status(message) {
        let styled = if status.starts_with("(exit") { crate::canvas::error(&status) } else { crate::canvas::warning(&status) };
        rows.push(format!("   {styled}"));
    }
    rows.join("\n")
}

pub(super) fn generic_header(name: &Value, arguments: &Value) -> String {
    let raw = printable(name.as_str().unwrap_or("tool"));
    let label = match raw.strip_prefix("mcp__") {
        Some(rest) => match rest.split_once("__") {
            Some((server, tool)) => format!("{server} · {tool}"),
            None => rest.to_owned(),
        },
        None => raw,
    };
    let mut detail = String::new();
    // A background command reads as the command, not as its arguments.
    let background = name == "background_shell";
    let label = if background { "Background".to_owned() } else { label };
    if background {
        detail = ["action", "command", "id"]
            .iter()
            .filter(|key| **key != "action" || arguments["action"] != "start")
            .filter_map(|key| arguments[*key].as_str().map(|text| match text.strip_prefix("sh-") {
                Some(number) if *key == "id" => format!("command {number}"),
                _ => text.to_owned(),
            }))
            .map(|text| {
                // Say that more runs than the one line shown.
                let more = match text.lines().count().saturating_sub(1) {
                    0 => String::new(),
                    1 => " … +1 line".to_owned(),
                    n => format!(" … +{n} lines"),
                };
                crate::interactive::strip_ansi_and_controls(text.lines().next().unwrap_or(""), false) + &more
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    for (key, value) in arguments.entries().filter(|_| !background) {
        // One header line: lists and objects as a size, not as raw JSON.
        let text = if let Some(s) = value.as_str() {
            s.lines().next().unwrap_or("").to_owned()
        } else if value.is_array() {
            format!("[{}]", value.len())
        } else if value.is_object() {
            "{…}".to_owned()
        } else {
            value.dump()
        };
        if !detail.is_empty() {
            detail.push_str("  ");
        }
        detail.push_str(&format!("{key}={}", super::strip_ansi_and_controls(&text, false)));
    }
    let room = super::terminal_width().saturating_sub(crate::width::visible_width(&label) + 6).max(12);
    let detail = crate::session_picker::clipped_ellipsis(&detail, room);
    if detail.is_empty() {
        format!(" {}", crate::canvas::accent(&format!("● {label}")))
    } else {
        format!(
            " {} {}",
            crate::canvas::accent(&format!("● {label}")),
            crate::canvas::muted(&detail)
        )
    }
}

/// Collapsed: a one-line summary. Expanded (Ctrl+O): the whole output, indented under the header.
fn generic_result(
    result: &Value,
    error: bool,
    expanded: bool,
    images: &Images,
    fullscreen: bool,
    width: usize,
) -> String {
    if result["content"].members().any(|part| part["type"] == "image") {
        return tool_result(result, error, expanded, images, fullscreen, width);
    }
    let text = tool_text(result);
    let lines: Vec<&str> = text.lines().collect();
    if expanded {
        let paint = |row: String| {
            let row = format!("     {row}");
            if error { crate::canvas::error(&row) } else { crate::canvas::muted(&row) }
        };
        // Wrapped here, so a long line stays under its header instead of at column 0.
        return lines
            .iter()
            .flat_map(|line| crate::wrap::wrap_text_with_ansi(line, width.saturating_sub(6).max(12)))
            .map(paint)
            .collect::<Vec<_>>()
            .join("\n");
    }
    let first = lines.iter().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
    let room = width.saturating_sub(24).max(12);
    let preview = crate::session_picker::clipped_ellipsis(first, room);
    if error {
        let message = if preview.is_empty() { "Tool execution failed" } else { &preview };
        return format!("   {} {}", crate::canvas::error("✗"), crate::canvas::error(message));
    }
    let count = match lines.len() {
        0 => "done".to_owned(),
        1 => "1 line".to_owned(),
        n => format!("{n} lines"),
    };
    let tail = if lines.len() > 1 && !preview.is_empty() { format!(" · {preview}") } else { String::new() };
    format!("   {} {}", crate::canvas::success("✓"), crate::canvas::muted(&format!("{count}{tail}")))
}

pub(super) fn raw_tool_text(result: &Value) -> String {
    if let Some(text) = result["content"].as_str() {
        return text.to_owned();
    }
    result["content"]
        .members()
        .filter_map(|part| {
            (part["type"] == "text")
                .then(|| part["text"].as_str())
                .flatten()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Shown under a saved call that has no result: Typo closed while it waited for approval, or crashed.
pub(super) const NOT_RUN: &str = "No result: Typo closed before this call finished. It may have run.";

/// A stand-in result for each saved call that never got one anywhere in the session file, so the
/// transcript does not show it as done. The model is told when the next request is built.
pub(super) fn unrun_results(branch: &[&Value], transcript: &[Value]) -> Vec<(usize, Value)> {
    let answered: std::collections::HashSet<&str> =
        transcript.iter().filter_map(|entry| entry["message"]["toolCallId"].as_str()).collect();
    let mut unrun = Vec::new();
    for (at, entry) in branch.iter().enumerate() {
        // A reply that was stopped or lost says so itself; its calls were never started.
        if matches!(entry["message"]["stopReason"].as_str(), Some("error" | "aborted")) {
            continue;
        }
        for call in entry["message"]["content"].members().filter(|part| part["type"] == "toolCall") {
            if let Some(id) = call["id"].as_str().filter(|id| !answered.contains(id)) {
                unrun.push((at + 1, json::object! {type:"message",message:{role:"toolResult",toolCallId:id,toolName:call["name"].clone(),isError:true,content:[{type:"text",text:NOT_RUN}]}}));
            }
        }
    }
    unrun
}

/// The header of a call the user denied: `● Write b.txt · denied`, over the same preview.
fn denied_header(name: &str, arguments: &Value, width: usize) -> String {
    marked_header(" · denied", name, arguments, width)
}

fn marked_header(mark: &str, name: &str, arguments: &Value, width: usize) -> String {
    let header = render_bus_tool_call(name, arguments, width.saturating_sub(mark.len()))
        .unwrap_or_else(|| generic_header(&name.into(), arguments));
    let start = header.len() - header.trim_start_matches('\n').len();
    let end = header[start..].find('\n').map_or(header.len(), |at| start + at);
    format!("{}{}{}", &header[..end], crate::canvas::error(mark), &header[end..])
}

/// What the user sees after denying a call; the stored result is worded for the model.
pub(super) fn denial(text: &str) -> Option<&'static str> {
    if text.starts_with("Look only is on, so ") {
        return Some("Look only is on, so it did not run. Change that in /permissions.");
    }
    text.starts_with("The user denied this ").then_some("You denied this, so it did not run.")
}

fn tool_text(result: &Value) -> String {
    if let Some(text) = result["content"].as_str() {
        return printable(text);
    }
    let text = result["content"]
        .members()
        .filter_map(|part| {
            (part["type"] == "text")
                .then(|| part["text"].as_str())
                .flatten()
                .map(printable)
        })
        .collect::<Vec<_>>()
        .join("\n");
    denial(&text).map_or(text.clone(), str::to_owned)
}

/// The image settings and negotiated protocol a transcript render should use.
/// `protocol` is the un-filtered stored/environment answer; fullscreen iTerm2
/// suppression is applied per render so a live `/settings` mode switch cannot
/// leave a stale protocol behind.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Images {
    pub(crate) show: bool,
    pub(crate) width_cells: usize,
    pub(crate) protocol: Option<crate::terminal_image::ImageProtocol>,
}

impl Default for Images {
    fn default() -> Self {
        Self {
            show: false,
            width_cells: 60,
            protocol: None,
        }
    }
}

impl Images {
    pub(crate) fn for_agent(agent: &crate::agent::Agent) -> Self {
        Self {
            show: agent.settings.show_images,
            width_cells: agent.settings.image_width_cells,
            protocol: agent.settings.image_protocol,
        }
    }

    fn protocol_for(&self, fullscreen: bool) -> Option<crate::terminal_image::ImageProtocol> {
        self.protocol
            .filter(|protocol| self.show && protocol.available_in(fullscreen))
    }

    fn fallbacks(&self, result: &Value) -> Vec<String> {
        result["content"]
            .members()
            .filter(|part| part["type"] == "image")
            .map(|part| {
                let mime = part["mimeType"].as_str().unwrap_or("image/unknown");
                let dimensions = part["data"]
                    .as_str()
                    .zip(part["mimeType"].as_str())
                    .and_then(|(data, mime)| {
                        crate::terminal_image::get_image_dimensions(data, mime)
                    });
                crate::terminal_image::image_fallback(mime, dimensions, None)
            })
            .collect()
    }

    /// Append Pi's image components below a tool result's text. Official Pi
    /// creates the `Spacer` + `Image` children outside every tool renderer, so
    /// this applies to generic renderers as well as the native fallback.
    fn decorate(
        &self,
        result: &Value,
        identity: Option<&str>,
        fullscreen: bool,
        width: usize,
        output: String,
    ) -> String {
        let mut output = output;
        let rendered = self.rendered(result, identity, fullscreen, width);
        if !rendered.is_empty() {
            for line in rendered {
                output.push('\n');
                output.push_str(&line);
            }
            return output;
        }
        for fallback in self.fallbacks(result) {
            if !output.contains(&fallback) {
                if !output.is_empty() {
                    output.push('\n');
                }
                output.push_str(&fallback);
            }
        }
        output
    }

    /// Render the result's image blocks the way Pi's `Image` component does.
    /// Kitty's `C=1` reserves rows after the sequence; iTerm2 moves the
    /// cursor up on the last reserved row and needs one extra row after it so
    /// following output cannot overwrite the image.
    fn rendered(
        &self,
        result: &Value,
        identity: Option<&str>,
        fullscreen: bool,
        width: usize,
    ) -> Vec<String> {
        let Some(protocol) = self.protocol_for(fullscreen) else {
            let cols = self.width_cells.min(width.saturating_sub(3)).min(80);
            if !self.show || cols < 12 || std::env::var_os("NO_COLOR").is_some()
                || !crate::terminal_image::get_capabilities().true_color {
                return Vec::new();
            }
            let mut rows = Vec::new();
            for part in result["content"].members().filter(|p| p["type"] == "image").take(4) {
                if let Some(data) = part["data"].as_str().filter(|s| s.len() < 14 * 1024 * 1024)
                    && let Some(image) = crate::image_render::decode_rgba(&crate::image::decode_image_data(data)) {
                    rows.push(String::new());
                    rows.extend(crate::image_render::render_half_block(&image, cols, 16, crate::canvas::image_backdrop_rgb()));
                }
            }
            return rows;
        };
        let base_identity = identity
            .or_else(|| result["toolCallId"].as_str())
            .or_else(|| result["id"].as_str())
            .unwrap_or_default();
        let mut lines = Vec::new();
        for (index, part) in result["content"]
            .members()
            .enumerate()
            .filter(|(_, part)| part["type"] == "image")
        {
            let (Some(data), Some(mime)) = (part["data"].as_str(), part["mimeType"].as_str())
            else {
                continue;
            };
            let image_identity = format!("{base_identity}:{index}");
            let rendered = crate::terminal_image::render_tool_image(
                &image_identity,
                data,
                mime,
                width,
                Some(self.width_cells as f64),
                protocol,
            );
            let rows = rendered.len();
            lines.push(String::new()); // Pi inserts a Spacer before every image.
            lines.extend(rendered);
            if protocol == crate::terminal_image::ImageProtocol::Iterm2 && rows > 1 {
                // The iTerm2 sequence is drawn on the last reserved row after
                // moving the cursor up. The writer's newline returns to that
                // row, so keep one more row before the next component to avoid
                // painting over the image's last row.
                lines.push(String::new());
            }
        }
        lines
    }
}

fn tool_result(
    result: &Value,
    error: bool,
    expanded: bool,
    images: &Images,
    fullscreen: bool,
    width: usize,
) -> String {
    let mut output = tool_text(result);
    if !expanded {
        let mut lines = output.split('\n');
        let preview = lines.by_ref().take(10).collect::<Vec<_>>();
        let remaining = lines.count();
        if remaining > 0 {
            output = format!("{}\n... ({remaining} more lines)", preview.join("\n"));
        }
    }
    let output = if error {
        format!(
            "Tool error: {}",
            if output.is_empty() {
                "Tool execution failed"
            } else {
                &output
            }
        )
    } else {
        output
    };
    images.decorate(result, None, fullscreen, width, output)
}

/// Reasoning rows carry their bar in the text, so a window narrower than the one they
/// were wrapped for wraps them again, bar and all.
pub(super) fn rewrap_barred(text: &str, width: usize) -> Option<String> {
    let too_wide = |line: &str| {
        let shown = crate::transcript_search::strip_terminal_sequences(line);
        shown.starts_with(" │ ") && shown.matches('│').count() == 1 && crate::width::visible_width(&shown) > width
    };
    if !text.split('\n').any(too_wide) {
        return None;
    }
    let mut rows = Vec::new();
    for line in text.split('\n') {
        match line.split_once('│').filter(|_| too_wide(line)) {
            Some((head, rest)) => {
                let rest = rest.replacen(' ', "", 1);
                let wrapped = crate::wrap::wrap_text_with_ansi(&rest, width.saturating_sub(4).max(1));
                rows.extend(wrapped.iter().map(|row| format!("{head}│\x1b[39m {row}\x1b[0m")));
            }
            None => rows.push(line.to_owned()),
        }
    }
    Some(rows.join("\n"))
}

/// Reasoning, set apart from the answer in every theme: a heading and a bar down its side.
fn thinking_text(
    markdown: &super::markdown::Markdown,
    text: &str,
    continuation: bool,
    streaming: bool,
) -> String {
    let width = super::terminal_width().saturating_sub(2);
    let body = markdown.render(text, width, "assistant-thinking", streaming);
    if body.is_empty() {
        return body;
    }
    let bar = markdown.paint("muted", "│");
    let head = (!continuation).then(|| format!(" {bar} {}", markdown.paint("muted", "Thinking")));
    head.into_iter()
        .chain(body.split('\n').map(|line| format!(" {bar}{line}")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Pi renders consecutive reasoning blocks as a single collapsible item.
fn block_text(
    block: &Value,
    hide_thinking: bool,
    display: &Display,
    in_thinking_run: &mut bool,
    markdown: &super::markdown::Markdown,
) -> Option<String> {
    if block["type"] != "thinking" {
        let after_thinking = std::mem::take(in_thinking_run);
        if block["type"] != "text" {
            return None;
        }
        let text = markdown.render(
            block["text"].as_str()?.trim(),
            super::terminal_width(),
            "assistant",
            false,
        );
        return (!text.is_empty()).then(|| {
            if after_thinking {
                format!("\n{text}")
            } else {
                text
            }
        });
    }
    let text = block["thinking"].as_str()?.trim();
    if text.is_empty() || display.skips_thinking(hide_thinking) {
        return None;
    }
    let continuation = std::mem::replace(in_thinking_run, true);
    if hide_thinking {
        (!continuation).then(|| markdown.add_margin(display.hidden_label()))
    } else {
        let block = thinking_text(markdown, text, continuation, false);
        Some(if continuation { format!("\n{block}") } else { block })
    }
}

pub(super) fn saved(
    message: &Value,
    hide_thinking: bool,
    display: &Display,
    rendered: &Value,
    markdown: &super::markdown::Markdown,
    images: &Images,
    fullscreen: bool,
    subagent_records: Option<&[crate::subagent::SubagentRecord]>,
) -> Option<(bool, String)> {
    saved_with_tool_mode(
        message,
        hide_thinking,
        display,
        rendered,
        markdown,
        images,
        fullscreen,
        subagent_records,
        crate::freepi::tool_view::mode(display.freepi),
    )
}

fn saved_with_tool_mode(
    message: &Value,
    hide_thinking: bool,
    display: &Display,
    rendered: &Value,
    markdown: &super::markdown::Markdown,
    images: &Images,
    fullscreen: bool,
    subagent_records: Option<&[crate::subagent::SubagentRecord]>,
    tool_mode: crate::freepi::tool_view::Mode,
) -> Option<(bool, String)> {
    match message["role"].as_str()? {
        "bashExecution" => Some((false, bash_block(message, display.expanded, super::terminal_width()))),
        "user" => Some((
            true,
            markdown.render(
                &crate::session_message::user_text(message),
                super::terminal_width(),
                "user",
                false,
            ),
        )),
        "assistant" => {
            let mut lines = Vec::new();
            if let Some(text) = message["content"].as_str() {
                lines.push(markdown.render(text, super::terminal_width(), "assistant", false));
            }
            let mut in_thinking_run = false;
            let mut after_call = false;
            for block in message["content"].members() {
                if block["type"] == "toolCall" {
                    in_thinking_run = false;
                    if display.freepi
                        && !display.expanded
                        && tool_mode != crate::freepi::tool_view::Mode::Full
                    {
                        continue;
                    }
                    let call = &rendered[block["id"].as_str().unwrap_or("")];
                    let header = call["renderShell"]
                        .as_str()
                        .or_else(|| call["renderCall"].as_str())
                        .map(renderer_text)
                        .unwrap_or_else(|| {
                            block["name"]
                                .as_str()
                                .and_then(|n| {
                                    render_bus_tool_call(
                                        n,
                                        &block["arguments"],
                                        super::terminal_width(),
                                    )
                                })
                                .unwrap_or_else(|| generic_header(&block["name"], &block["arguments"]))
                        });
                    let header = match block["name"].as_str() {
                        Some(name) if call["denied"] == true && !call["renderCall"].is_string() && name != "subagent" => {
                            denied_header(name, &block["arguments"], super::terminal_width())
                        }
                        Some(name) if call["unrun"] == true && !call["renderCall"].is_string() && name != "subagent" => {
                            // The call may have run before Typo closed, so do not say it did not.
                            marked_header(" · no result", name, &block["arguments"], super::terminal_width())
                        }
                        _ => header,
                    };
                    if !header.is_empty() {
                        // A blank row before the first of a run of calls.
                        if !after_call && !lines.is_empty() {
                            lines.push(String::new());
                        }
                        after_call = true;
                        lines.push(header);
                    }
                } else if let Some(text) = block_text(
                    block,
                    hide_thinking,
                    display,
                    &mut in_thinking_run,
                    markdown,
                ) && !text.is_empty()
                {
                    lines.push(text);
                }
            }
            // Pi paints the status in the error colour after a blank row.
            lines.extend(message_status(message, display.endpoint.as_ref(), true).map(|status| {
                format!("\n{}", markdown.add_margin(&markdown.paint("error", &status)))
            }));
            (!lines.is_empty()).then(|| (false, lines.join("\n")))
        }
        "toolResult" => {
            let rendered = &rendered[message["toolCallId"].as_str().unwrap_or("")];
            let name = message["toolName"].as_str().unwrap_or("");
            let has_media = message["content"]
                .members()
                .any(|part| part["type"] == "image");
            if display.freepi
                && let Some(card) = crate::media::tool_card(
                name,
                message,
                message["toolCallId"].as_str().unwrap_or(""),
                *images,
                fullscreen,
                super::terminal_width(),
                )
            {
                return Some((false, card));
            }
            if display.freepi
                && !display.expanded
                && tool_mode != crate::freepi::tool_view::Mode::Full
                && name != "subagent"
                && !has_media
            {
                let is_error = message["isError"] == true;
                if !crate::freepi::tool_view::tool_visible(
                    tool_mode,
                    display.freepi,
                    display.expanded,
                    is_error,
                    has_media,
                    crate::freepi::tool_view::has_action_link(name, message),
                ) {
                    return None;
                }
                let args = &rendered["args"];
                return Some((
                    false,
                    crate::freepi::tool_view::compact_result(
                        name,
                        args,
                        message,
                        is_error,
                        super::terminal_width().saturating_sub(3),
                    ),
                ));
            }
            // A default-shell tool renders its call and result as one component,
            // so the result is already present at the call site above.
            let output = if rendered["renderShell"].is_string() && rendered["hasResult"] == true {
                String::new()
            } else {
                rendered["renderResult"]
                    .as_str()
                    .map(renderer_text)
                    .unwrap_or_else(|| {
                        if let Some(card) = crate::media::tool_card(
                            message["toolName"].as_str().unwrap_or(""), message,
                            message["toolCallId"].as_str().unwrap_or(""), *images, fullscreen, super::terminal_width(),
                        ) {
                            return card;
                        }
                        if message["toolName"] == "subagent" && message["details"].is_object() {
                            let mut live_details = message["details"].clone();
                            let mut body_text = raw_tool_text(message);
                            let mut is_err = message["isError"] == true;
                            if let Some(records) = subagent_records
                                && live_details["started"].is_array()
                            {
                                for index in 0..live_details["started"].len() {
                                    let agent = &live_details["started"][index];
                                    let Some(id) = agent["subagentId"].as_str() else { continue };
                                    let state = match records.iter().find(|r| r.id == id) {
                                        None => "prior",
                                        Some(r) if r.error.as_deref() == Some(crate::subagent::STOPPED_AT_CLOSE) => "cut off",
                                        Some(r) if r.error.as_deref() == Some(crate::subagent::STOPPED_AT_SWITCH) => "switched",
                                        Some(r) => r.status.as_str(),
                                    };
                                    live_details["started"][index]["state"] = state.into();
                                }
                            }
                            if matches!(
                                live_details["status"].as_str(),
                                Some("running" | "queued")
                            ) && let Some(records) = subagent_records
                            {
                                let sid = live_details["subagentId"].as_str().unwrap_or("");
                                if let Some(rec) = records.iter().find(|r| r.id == sid) {
                                    live_details = rec.progress_details(None);
                                    if let Some(out) = &rec.final_output {
                                        body_text = out.clone();
                                    } else if !rec.transcript.is_empty() {
                                        body_text = rec.transcript.clone();
                                    } else if let Some(error) = &rec.error {
                                        body_text = error.clone();
                                    }
                                    is_err = matches!(
                                        rec.status,
                                        crate::subagent::SubagentStatus::Failed
                                    );
                                } else {
                                    // Prior-session background launch (e.g. `-c` resume): no longer running.
                                    live_details["status"] = "launched".into();
                                }
                            }
                            render_subagent_card(
                                &live_details,
                                is_err,
                                &body_text,
                                display.expanded,
                                super::terminal_width(),
                            )
                        } else if message["toolName"] == "read"
                            && message["content"]
                                .members()
                                .any(|p| p["type"] == "image")
                        {
                            render_image_read_result(
                                message,
                                message["toolCallId"].as_str(),
                                message["isError"] == true,
                                None,
                                images,
                                fullscreen,
                                super::terminal_width(),
                            )
                        } else if !message["content"]
                            .members()
                            .any(|p| p["type"] == "image")
                            && let Some(formatted) = message["toolName"].as_str().and_then(|n| {
                                render_bus_tool_result(
                                    n,
                                    &message["details"],
                                    message["isError"] == true,
                                    &raw_tool_text(message),
                                    display.expanded,
                                    super::terminal_width(),
                                )
                            })
                        {
                            formatted
                        } else {
                            generic_result(
                                message,
                                message["isError"] == true,
                                display.expanded,
                                images,
                                fullscreen,
                                super::terminal_width(),
                            )
                        }
                    })
            };
            let output =
                if rendered["renderResult"].is_string() || rendered["renderShell"].is_string() {
                    images.decorate(message, None, fullscreen, super::terminal_width(), output)
                } else {
                    output
                };
            (!output.is_empty()).then_some((false, output))
        }
        _ => None,
    }
}

/// Whether the editor applies turn output to its viewport, which keeps every row. The
/// editor sets it each time it drains turn output; the render thread reads it.
// ponytail: a viewport can appear or vanish between a paint and the next drain, so one
// rewrite may use the stale value; a shared per-turn handle would remove that.
pub(crate) static VIEWPORT_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

// A later delimiter can change text the terminal has already displayed.
#[derive(Default)]
struct StreamText {
    source: String,
    displayed: String,
    painted_len: usize,
    painted_at: Option<std::time::Instant>,
    thinking: bool,
    /// A second block of the same run of reasoning: no new heading.
    continuation: bool,
    /// The terminal width `displayed` was laid out for.
    width: usize,
    /// Outside the viewport, `displayed` up to this byte is not drawn again: the window's
    /// width changed since, or those rows may have scrolled away.
    settled: usize,
}

/// How many rows of the message box and the lines above it are on screen outside the
/// viewport. The editor sets it with each draw; the render thread reads it.
pub(crate) static BOX_ROWS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many rows above the message box are surely still on screen. A few are left out,
/// as the box may grow before the rows are drawn again.
fn rows_in_reach(height: usize) -> usize {
    height.saturating_sub(BOX_ROWS.load(std::sync::atomic::Ordering::Relaxed) + 3)
}

impl StreamText {
    fn paint(
        &mut self,
        markdown: &super::markdown::Markdown,
        out: &mut impl Write,
        streaming: bool,
    ) -> io::Result<()> {
        if self.source.is_empty() || (streaming && self.source.len() == self.painted_len) {
            return Ok(());
        }
        let mut text = self.source.trim();
        let (width, height) = super::terminal_dimensions();
        let reach = (!VIEWPORT_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)).then(|| rows_in_reach(height));
        // A table is laid out again with every row, and rows that scrolled off cannot
        // be redrawn: outside the viewport, a long one is printed once, when it ends.
        let mut held = None;
        let mut under = String::new();
        if let Some(reach) = reach.filter(|_| streaming) {
            // The prompt box below takes rows of the screen too.
            let room = height.saturating_sub(10).min(reach).max(3);
            let open = !self.source.trim_end_matches(' ').ends_with('\n');
            if let Some(start) = trailing_table(text, open)
                && markdown.render(&text[start..], width, "assistant", true).lines().count() > room
            {
                let mut rows = text[start..].lines().count().saturating_sub(2);
                // A last line without a `|` may be text under the table. It counts as a row of
                // it, so the table has to wait for its end, but the words show as they come.
                if let Some(line) = text.lines().last().filter(|line| open && !line.contains('|')) {
                    rows = rows.saturating_sub(1);
                    under = format!(" {}", super::printable(line.trim()));
                }
                text = held
                    .insert(format!("{}\n\nWriting a table, {rows} rows so far…", text[..start].trim_end()))
                    .trim_start();
            }
        }
        let rendered = if self.thinking {
            thinking_text(markdown, text, self.continuation, streaming)
        } else {
            markdown.render(text, width, "assistant", streaming)
        };
        let mut next = crate::width::normalize_terminal_text(&rendered).into_owned();
        // Not ended, so it shows above the message box until the table replaces it.
        if held.is_some() {
            next.truncate(next.trim_end_matches('\n').len());
            next.push_str(&crate::width::normalize_terminal_text(&under));
        }
        self.painted_len = self.source.len();
        self.painted_at = Some(std::time::Instant::now());
        self.show(next, width, reach, out)
    }

    /// Bring the screen from `displayed` to `next`. `reach` is how many rows can be drawn
    /// again, or `None` in the viewport, which keeps every row. What is above them stays as it
    /// is, and `next` goes on after its last word: no words are lost or said twice.
    fn show(&mut self, next: String, width: usize, reach: Option<usize>, out: &mut impl Write) -> io::Result<()> {
        let resized = self.width != 0 && self.width != width;
        self.width = width;
        if let Some(added) = next.strip_prefix(&self.displayed) {
            out.write_all(added.as_bytes())?;
            self.displayed = next;
            return Ok(());
        }
        let same = self
            .displayed
            .split_inclusive('\n')
            .zip(next.split_inclusive('\n'))
            .take_while(|(old, new)| old == new && old.ends_with('\n'))
            .map(|(old, _)| old.len())
            .sum::<usize>();
        let from = match reach {
            None => same,
            Some(reach) => {
                // The terminal wrapped its rows by itself, so none of them can be counted.
                let reach = if resized { 0 } else { reach };
                let first = self.displayed.rmatch_indices('\n').nth(reach).map_or(0, |(at, _)| at + 1);
                same.max(first).max(self.settled)
            }
        };
        let rows_up = self.displayed[from..].bytes().filter(|&c| c == b'\n').count();
        write!(out, "\r")?;
        if rows_up > 0 {
            write!(out, "\x1b[{rows_up}A")?;
        }
        if from == same {
            write!(out, "\x1b[J{}", &next[same..])?;
        } else {
            self.settled = after_words(&self.displayed[..from], &next);
            write!(out, "\x1b[J{}", rest_of(&next, self.settled))?;
        }
        self.displayed = next;
        Ok(())
    }
}

/// The letters of `text`, each with the byte after it. Spaces, line breaks, styles and the
/// lines of tables and quotes change with the width, so they do not count.
fn letters(text: &str) -> Vec<(char, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if let Some(end) = crate::width::control_end(text.as_bytes(), at) {
            at = end;
            continue;
        }
        at += c.len_utf8();
        if !filler(c) {
            out.push((c, at));
        }
    }
    out
}

fn filler(c: char) -> bool {
    c.is_whitespace() || ('\u{2500}'..='\u{257f}').contains(&c)
}

/// Where `next` goes on after the words of `before`, an earlier layout of its start.
fn after_words(before: &str, next: &str) -> usize {
    if next.starts_with(before) {
        return before.len();
    }
    let (old, new) = (letters(before), letters(next));
    let same = old.iter().zip(&new).take_while(|(a, b)| a.0 == b.0).count();
    let mut count = same;
    // Text further up changed, such as a formula that is now complete: look for the last words.
    const WORDS: usize = 24;
    if same < old.len()
        && let Some(last) = old.len().checked_sub(WORDS).map(|from| &old[from..])
        && let Some(at) = new
            .windows(WORDS)
            .enumerate()
            .filter(|(_, words)| words.iter().zip(last).all(|(a, b)| a.0 == b.0))
            .map(|(at, _)| at + WORDS)
            .min_by_key(|at| at.abs_diff(old.len()))
    {
        count = at;
    }
    let mut at = count.checked_sub(1).map_or(0, |last| new[last].1);
    // As many line breaks as `before` ends with are on screen already.
    let tail = &before[old.last().map_or(0, |last| last.1)..];
    let ends = tail.matches('\n').count().max(1);
    // So are its upright lines, which text may hold too.
    let mut lines = tail.matches(['│', '┃']).count();
    let mut breaks = 0;
    let mut look = at;
    while breaks < ends && let Some(c) = next[look..].chars().next() {
        if let Some(end) = crate::width::control_end(next.as_bytes(), look) {
            look = end;
            continue;
        }
        let line = matches!(c, '│' | '┃');
        if !filler(c) || (line && lines == 0) {
            if breaks == 0 {
                at = look;
            }
            break;
        }
        lines -= usize::from(line);
        look += c.len_utf8();
        if c == '\n' {
            breaks += 1;
            at = look;
        }
    }
    at
}

/// `text` from `at` on. In the middle of a row, it starts a row of its own with the same
/// margin and styles. A table row cannot be split, so it is shown whole.
fn rest_of(text: &str, at: usize) -> String {
    let start = text[..at].rfind('\n').map_or(0, |line| line + 1);
    let head = &text[start..at];
    let row = &text[start..text[at..].find('\n').map_or(text.len(), |end| at + end)];
    let Some(&(first, end)) = letters(head).first() else { return text[start..].to_owned() };
    if in_table(&text[..start], row) {
        return text[start..].to_owned();
    }
    let margin = &head[..end - first.len_utf8()];
    let styles: String = styles().find_iter(&head[margin.len()..]).map(|style| style.as_str()).collect();
    format!("{margin}{styles}{}", &text[at..])
}

/// Whether `row` belongs to a drawn table: it has the table's side lines, and so has every row
/// of `above` up to one of the table's cross lines. Text can hold such characters as well.
fn in_table(above: &str, row: &str) -> bool {
    let plain = |row: &str| styles().replace_all(row, "").trim().to_owned();
    let sides = |row: &String| row.starts_with('│') && row.ends_with('│');
    sides(&plain(row))
        && above.lines().rev().map(plain).find(|row| !sides(row)).is_some_and(|row| row.contains(['┌', '├']))
}

/// Where the table that `text` ends in starts, if it ends in one. While its last line is
/// `open`, that line can be a new row of which the first `|` has not arrived.
fn trailing_table(text: &str, open: bool) -> Option<usize> {
    let mut start = text.len();
    let new_row = open && text.lines().last().is_some_and(|line| !line.contains('|'));
    for (at, line) in text.split_inclusive('\n').rev().enumerate() {
        if !line.contains('|') && !(new_row && at == 0) {
            break;
        }
        start -= line.len();
    }
    let table = &text[start..];
    let delimiter = |l: &str| l.contains('-') && l.chars().all(|c| "|-: \t\r".contains(c));
    (!new_row && table.trim_start().starts_with('|') || table.lines().nth(1).is_some_and(delimiter)).then_some(start)
}

/// What a stretch of the transcript is. One blank row goes where it changes, so
/// consecutive tool calls stay together and everything else stands apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Block {
    Prompt,
    Thinking,
    Text,
    Tool,
}

/// The first and last block of a saved message, for the spacing around it.
/// What `/compact` and an automatic compaction say when done.
pub(super) fn compacted_notice(result: &Value) -> String {
    let (before, after) = (&result["tokensBefore"], &result["estimatedTokensAfter"]);
    let larger = if after.as_f64() >= before.as_f64() && before.as_f64().is_some() { "; the summary did not make the context smaller." } else { "" };
    format!("Compacted {before} tokens to approximately {after}{larger}")
}

pub(crate) fn saved_blocks(message: &Value, skip_thinking: bool) -> Option<(Block, Block)> {
    match message["role"].as_str()? {
        "user" => Some((Block::Prompt, Block::Prompt)),
        "toolResult" | "bashExecution" => Some((Block::Tool, Block::Tool)),
        "assistant" => {
            if message["content"].is_string() {
                return Some((Block::Text, Block::Text));
            }
            let mut blocks = message["content"].members().filter_map(|b| match b["type"].as_str() {
                Some("toolCall") => Some(Block::Tool),
                Some("thinking") if skip_thinking => None,
                Some("thinking") => (!b["thinking"].as_str()?.trim().is_empty()).then_some(Block::Thinking),
                Some("text") => (!b["text"].as_str()?.trim().is_empty()).then_some(Block::Text),
                _ => None,
            });
            let first = blocks.next()?;
            Some((first, blocks.last().unwrap_or(first)))
        }
        _ => None,
    }
}

/// Whether a finished call shows a picture or another media card.
pub(crate) fn has_card(name: &str, result: &Value, id: &str, images: Images, fullscreen: bool) -> bool {
    result["content"].members().any(|part| part["type"] == "image")
        || crate::media::tool_card(name, result, id, images, fullscreen, super::terminal_width()).is_some()
}

/// Notices whether anything was printed.
struct Watched<W> {
    out: W,
    wrote: bool,
}
impl<W: Write> Write for Watched<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.wrote |= !bytes.is_empty();
        self.out.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[derive(Default)]
pub(crate) struct Live {
    pub(crate) commands: crate::extensions::Commands,
    pub(crate) output_pad: usize,
    pub(crate) markdown: super::markdown::Markdown,
    pub(crate) images: Images,
    pub(crate) show_cache_miss_notices: bool,
    pub(crate) show_response_stats: bool,
    stream: StreamText,
    /// The reasoning on screen just above the reply being streamed, and its content
    /// index: some providers send the rest of it after the reply has started.
    above: Option<(usize, StreamText)>,
    seen: HashSet<usize>,
    last: Option<(usize, bool)>,
    partial: Option<(String, usize, bool)>,
    tool_labels: std::collections::HashMap<String, String>,
    tool_args: std::collections::HashMap<String, Value>,
    in_flight_tools: HashSet<String>,
    rows: super::tool_rows::ToolRows,
    /// Calls shown in `rows` that have not finished.
    open_calls: std::collections::HashMap<String, (String, Value)>,
    /// The call whose own header is the last thing printed: its result needs no header again.
    under: Option<String>,
    /// How many notices the editor had printed when `under`'s header went out.
    under_seen: usize,
    hidden_tool_count: usize,
    seen_user_prompt: bool,
    /// The same reply goes on after a compaction: a message sent meanwhile was not shown yet.
    goes_on: bool,
    /// The last block printed in this run.
    block: Option<Block>,
    pub(crate) shown_error: Option<String>,
    /// Attempts already made at the current request.
    retries: u32,
    /// Why it is being tried again.
    retry_error: String,
    /// The message box is not empty, so a failure does not point at ↑.
    pub(crate) box_taken: bool,
    /// A failure just said that ↑ brings the message back.
    pub(crate) resend_offered: bool,
}

impl Live {
    /// Paint streamed text not yet on screen, at most once every 32 ms.
    pub(crate) fn flush_held(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self
            .stream
            .painted_at
            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_millis(32))
        {
            self.stream.paint(&self.markdown, out, true)?;
        }
        Ok(())
    }
    /// Append to the reasoning above the streaming reply and draw both again.
    fn add_above(&mut self, index: usize, delta: &str, out: &mut impl Write) -> io::Result<()> {
        let Some((at, above)) = &mut self.above else { return Ok(()) };
        if *at != index {
            return Ok(());
        }
        let rows = |shown: &str| shown.matches('\n').count();
        // The blank row between the two blocks takes two line breaks.
        let up = rows(&above.displayed) + 2 + rows(&self.stream.displayed);
        crate::unicode::push_joined(&mut above.source, delta);
        // Rows that scrolled away can only be drawn again where the viewport keeps them.
        let (width, height) = super::terminal_dimensions();
        if !VIEWPORT_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
            && (up > rows_in_reach(height) || [&*above, &self.stream].iter().any(|text| text.settled > 0 || text.width != width))
        {
            return Ok(());
        }
        write!(out, "\r\x1b[{up}A\x1b[J")?;
        above.displayed.clear();
        above.painted_len = 0;
        above.paint(&self.markdown, out, false)?;
        write!(out, "\n\n")?;
        self.stream.displayed.clear();
        self.stream.painted_len = 0;
        self.stream.paint(&self.markdown, out, true)
    }

    fn gap(&mut self, next: Block, out: &mut impl std::io::Write) -> std::io::Result<()> {
        if self.block.is_some_and(|last| last != next) {
            writeln!(out)?;
        }
        self.block = Some(next);
        Ok(())
    }

    fn end_partial(&mut self, erase: bool, out: &mut impl Write) -> io::Result<()> {
        match self.partial.take() {
            Some((_, rows, transient)) if (transient || erase) && rows > 1 => {
                write!(out, "\r\x1b[{}A\x1b[J", rows - 1)
            }
            Some((_, _, transient)) if transient || erase => write!(out, "\r\x1b[2K"),
            Some(_) => writeln!(out),
            None => Ok(()),
        }
    }

    /// Before a result: name its call again if something came between, and mark a denied one.
    /// A denied header that is still the last thing on screen is rewritten in place.
    fn result_call(&self, id: &str, name: &str, args: &Value, result: &Value, out: &mut impl Write) -> io::Result<()> {
        let width = super::terminal_width();
        let Some(header) = render_bus_tool_call(name, args, width)
            .or_else(|| Some(generic_header(&name.into(), args)))
        else {
            return Ok(());
        };
        let under = self.under.as_deref() == Some(id);
        let header = if denial(&raw_tool_text(result)).is_some() {
            if under && self.under_seen == super::tool_rows::interruptions() {
                let rows = header.trim_start_matches('\n').lines().count();
                write!(out, "\r\x1b[{rows}A\x1b[J")?;
                denied_header(name, args, width)
            } else {
                denied_header(name, args, width).trim_start_matches('\n').lines().next().unwrap_or_default().to_owned()
            }
        } else if under {
            return Ok(());
        } else {
            result_header(&header)
        };
        writeln!(out, "{}", crate::width::normalize_terminal_text(&header))
    }

    /// Show a call in the row of its tool. False when the call gets a card instead.
    fn tool_row(
        &mut self,
        event: &Value,
        fullscreen: bool,
        display: &Display,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let id = event["toolCallId"].as_str().unwrap_or("");
        if id.is_empty() || event["rendered"].is_object() {
            return Ok(false);
        }
        let mode = crate::freepi::tool_view::mode(display.freepi);
        if self.rows.interrupted() {
            self.rows.close();
        }
        if event["type"] == "tool_execution_start" {
            let name = event["toolName"].as_str().unwrap_or("tool");
            if !super::tool_rows::groups(name, display, mode) {
                return Ok(false);
            }
            self.end_partial(false, out)?;
            self.gap(Block::Tool, out)?;
            self.under = None;
            self.rows.start(id, name, &event["args"]);
            self.open_calls.insert(id.to_owned(), (name.to_owned(), event["args"].clone()));
            self.rows.paint(out)?;
            return Ok(true);
        }
        if event["type"] == "tool_execution_update" {
            if self.rows.progress(id, &event["partialResult"]) {
                self.rows.paint(out)?;
            }
            return Ok(self.open_calls.contains_key(id));
        }
        let Some((name, args)) = self.open_calls.remove(id) else {
            return Ok(false);
        };
        let result = &event["result"];
        let error = event["isError"] == true;
        if has_card(&name, result, id, self.images, fullscreen) {
            if self.rows.has(id) {
                self.rows.remove(id);
                self.rows.paint(out)?;
            }
            self.rows.close();
            self.end_partial(false, out)?;
            self.gap(Block::Tool, out)?;
            if !display.freepi {
                let header = render_bus_tool_call(&name, &args, super::terminal_width())
                    .unwrap_or_else(|| generic_header(&event["toolName"], &args));
                writeln!(out, "{}", crate::width::normalize_terminal_text(&header))?;
            }
            return Ok(false);
        }
        if !self.rows.has(id) {
            // Something was printed since the call started; only a failure is worth a new row.
            if !error {
                return Ok(true);
            }
            self.end_partial(false, out)?;
            self.gap(Block::Tool, out)?;
            self.rows.start(id, &name, &args);
        }
        self.under = None;
        self.rows.end(id, result, error);
        self.rows.paint(out)?;
        Ok(true)
    }

    pub(crate) fn render(
        &mut self,
        event: &Value,
        fullscreen: bool,
        hide_thinking: bool,
        display: &Display,
        out: impl Write,
    ) -> io::Result<()> {
        let kind = event["type"].as_str().unwrap_or("");
        crate::working_indicator::tool(event);
        crate::working_indicator::observe_stream_event(event);
        crate::footer::observe(event);
        let mut out = Watched { out, wrote: false };
        if matches!(kind, "tool_execution_start" | "tool_execution_update" | "tool_execution_end") {
            self.finish_stream(&mut out)?;
            if out.wrote {
                self.rows.close();
                self.under = None;
            }
            if self.tool_row(event, fullscreen, display, &mut out)? {
                return out.flush();
            }
            out.wrote = false;
        }
        let result = self.render_event(event, fullscreen, hide_thinking, display, &mut out);
        // The rows are no longer the last thing on screen.
        if out.wrote || kind == "agent_start" {
            self.rows.close();
        }
        // A progress line is erased again, so it changes nothing.
        if out.wrote && kind != "tool_execution_update" {
            self.under = (kind == "tool_execution_start").then(|| event["toolCallId"].as_str().unwrap_or("").to_owned());
            self.under_seen = super::tool_rows::interruptions();
        }
        result
    }

    /// End the text being streamed before something else prints.
    fn finish_stream(&mut self, out: &mut impl Write) -> io::Result<()> {
        if !self.stream.source.is_empty() {
            self.stream.paint(&self.markdown, out, false)?;
            writeln!(out)?;
            self.stream = StreamText::default();
            self.last = None;
            self.above = None;
        }
        Ok(())
    }

    fn render_event(
        &mut self,
        event: &Value,
        fullscreen: bool,
        hide_thinking: bool,
        display: &Display,
        mut out: impl Write,
    ) -> io::Result<()> {
        let expanded = display.expanded;
        let tool_mode = crate::freepi::tool_view::mode(display.freepi);
        let compact_freepi = display.freepi
            && !expanded
            && tool_mode != crate::freepi::tool_view::Mode::Full;
        let kind = event["type"].as_str().unwrap_or("");
        let id = event["toolCallId"].as_str().unwrap_or("");
        if kind == "entry_appended"
            && crate::cache_warmer::entry_text(&event["entry"]).is_some()
            && !self.show_cache_miss_notices
        {
            return Ok(());
        }
        if kind == "entry_appended" || (kind == "extension_ui_request" && event["method"] == "notify") {
            self.finish_stream(&mut out)?;
        }
        if kind == "extension_ui_request" && event["method"] == "notify" {
            super::keep_notice_between_turns(fullscreen, event["message"].as_str().unwrap_or(""));
        }
        if kind == "compaction_end" {
            self.goes_on = event["willRetry"] == true;
            self.finish_stream(&mut out)?;
            // Beside an editor, the notice is held above the prompt where it stays in view.
            if display.pins_notices && event["aborted"] != true && event["result"].is_object() {
                crate::editor::pin_notice(&compacted_notice(&event["result"]));
                return Ok(());
            }
            let (role, text) = if event["aborted"] == true {
                ("warning", "Compaction cancelled.".to_owned())
            } else if let Some(error) = event["errorMessage"].as_str() {
                ("error", printable(error))
            } else if event["result"].is_object() {
                ("warning", compacted_notice(&event["result"]))
            } else {
                return Ok(());
            };
            writeln!(out, "{}", crate::width::normalize_terminal_text(&self.markdown.add_margin(&self.markdown.paint(role, &wrapped(&text)))))?;
            return out.flush();
        }
        match kind {
            "auto_retry_start" => {
                self.retries = event["attempt"].as_u64().unwrap_or(0) as u32;
                self.retry_error = event["errorMessage"].as_str().unwrap_or("").to_owned();
                // Without this the next attempt reads as the model repeating itself.
                if !self.seen.is_empty() {
                    self.seen.clear();
                    let line = format!("Reply broke off. Trying again ({} of {}).", self.retries, event["maxAttempts"].as_u64().unwrap_or(0));
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&self.markdown.add_margin(&self.markdown.paint("dim", &line))))?;
                    out.flush()?;
                }
            }
            "auto_retry_end" => self.retries = 0,
            _ => {}
        }
        // Already said by the last attempt's own message.
        if kind == "auto_retry_end"
            && self.shown_error.is_some()
            && self.shown_error.as_deref() == event["finalError"].as_str()
        {
            return Ok(());
        }
        if kind == "auto_retry_end" && event["success"] != true {
            let attempt = event["attempt"].as_u64().unwrap_or(0);
            let detail = event["finalError"]
                .as_str()
                .filter(|error| !error.is_empty())
                .unwrap_or("Unknown error");
            // Esc while waiting to try again is not a failure to report.
            let cancelled = detail == "Retry cancelled";
            let box_free = !self.box_taken;
            let stopped = cancelled.then(|| {
                if box_free { "Stopped trying. Press ↑ to send your message again." } else { "Stopped trying." }.to_owned()
            });
            let resend = |text| if box_free { how_to_resend(text) } else { text };
            let text = stopped.or_else(|| plain_error(detail, display.endpoint.as_ref()).map(resend)).unwrap_or_else(|| {
                format!("Error: Retry failed after {attempt} attempts: {}", humanize_error_detail(detail))
            });
            self.resend_offered |= text.contains('↑');
            let clean = printable(&text);
            writeln!(
                out,
                "{}",
                crate::width::normalize_terminal_text(&self.markdown.add_margin(&self.markdown.paint(
                    "error",
                    &wrapped(&clean)
                )))
            )?;
            // The turn then ends with the attempt's own error, which stopping has answered.
            if cancelled {
                self.shown_error = Some(std::mem::take(&mut self.retry_error));
            } else if self.shown_error.is_none() {
                self.shown_error = Some(detail.to_owned());
            }
            return out.flush();
        }
        if kind == "entry_appended"
            && let Some(text) = custom_entry(
                &event["entry"],
                &self.commands,
                expanded,
                self.output_pad,
                &self.markdown,
            )
        {
            if !text.is_empty() {
                writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
            }
            return out.flush();
        }
        if kind == "tool_execution_start" && !compact_freepi {
            self.gap(Block::Tool, &mut out)?;
        }
        if !fullscreen
            // `agent_start` too: without its reset the next prompt looks steered and prints twice.
            && !matches!(kind, "agent_start" | "message_start" | "message_update" | "message_end")
            && !(compact_freepi
                && matches!(kind, "tool_execution_start" | "tool_execution_update" | "tool_execution_end"))
        {
            if kind == "tool_execution_start" && !id.is_empty() {
                self.tool_args.insert(id.to_owned(), event["args"].clone());
            }
            if kind == "tool_execution_end"
                && let Some(args) = self.tool_args.remove(id)
                && let Some(name) = event["toolName"].as_str().filter(|name| *name != "subagent")
                && render_bus_tool_call(name, &args, super::terminal_width()).is_some()
            {
                self.result_call(id, name, &args, &event["result"], &mut out)?;
            }
            return super::render(event, out);
        }
        let generic_tool = event["toolName"] != "codemode";
        if let Some((ref current, _, _)) = self.partial
            && matches!(
                kind,
                "tool_execution_start"
                    | "tool_execution_update"
                    | "tool_execution_end"
                    | "extension_ui_request"
                    | "message_start"
                    | "agent_message"
            )
        {
            let erase =
                current == id && matches!(kind, "tool_execution_update" | "tool_execution_end");
            self.end_partial(erase, &mut out)?;
        }
        match kind {
            "agent_start" => {
                self.block = None;
                self.shown_error = None;
                self.seen_user_prompt = std::mem::take(&mut self.goes_on);
                self.tool_labels.clear();
                self.tool_args.clear();
                self.in_flight_tools.clear();
                self.open_calls.clear();
                self.hidden_tool_count = 0;
            }
            "message_start" if event["message"]["role"] == "user" => {
                self.block = Some(Block::Prompt);
                if !self.seen_user_prompt {
                    self.seen_user_prompt = true;
                } else {
                    // Steered messages arrive mid-run; the editor never echoed them.
                    let text = crate::session_message::user_text(&event["message"]);
                    if !text.trim().is_empty() {
                        let rendered = self.markdown.render(
                            &text,
                            super::terminal_width(),
                            "user",
                            false,
                        );
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&rendered))?;
                    }
                }
            }
            "message_start" if event["message"]["role"] == "assistant" => {
                self.stream = StreamText::default();
                self.above = None;
                self.seen.clear();
                self.last = None;
                self.shown_error = None;
            }
            "message_update" => {
                let update = &event["assistantMessageEvent"];
                let thinking = update["type"] == "thinking_delta";
                if ((thinking && fullscreen && !display.skips_thinking(hide_thinking)) || update["type"] == "text_delta")
                    && let Some(delta) = update["delta"].as_str().filter(|s| !s.is_empty())
                {
                    let index = update["contentIndex"].as_usize().unwrap_or(0);
                    // Late reasoning must not cut the reply in two: it goes into the block
                    // above, or is left for `message_end`.
                    if thinking && self.last.is_some_and(|(i, was_thinking)| !was_thinking && index < i) {
                        self.add_above(index, delta, &mut out)?;
                        return Ok(());
                    }
                    let first = self.seen.insert(index);
                    let previous = self.last.replace((index, thinking));
                    let block = if thinking { Block::Thinking } else { Block::Text };
                    if previous.is_some_and(|(i, _)| i != index) {
                        self.stream.paint(&self.markdown, &mut out, false)?;
                        let done = std::mem::take(&mut self.stream);
                        self.above = previous
                            .filter(|&(_, was_thinking)| was_thinking && !thinking && !done.source.is_empty())
                            .map(|(i, _)| (i, done));
                    }
                    let continuation = thinking
                        && previous.is_some_and(|(i, was_thinking)| {
                            was_thinking && i.checked_add(1) == Some(index)
                        });
                    if previous.is_some_and(|(i, _)| i != index) && !(continuation && hide_thinking)
                    {
                        writeln!(out)?;
                        if continuation
                            || previous.is_some_and(|(_, was_thinking)| was_thinking && !thinking)
                        {
                            writeln!(out)?;
                        }
                    }
                    // Within a message the lines above separate its blocks; across
                    // messages and tool cards this does.
                    if previous.is_none() {
                        self.gap(block, &mut out)?;
                    }
                    self.block = Some(block);
                    if !thinking || !hide_thinking {
                        self.stream.thinking = thinking;
                        if self.stream.source.is_empty() {
                            self.stream.continuation = continuation;
                        }
                        crate::unicode::push_joined(&mut self.stream.source, delta);
                        self.flush_held(&mut out)?;
                    } else if first && !continuation {
                        write!(
                            out,
                            "{}",
                            crate::width::normalize_terminal_text(
                                &self.markdown.add_margin(display.hidden_label())
                            )
                        )?;
                    }
                }
            }
            "message_end" if event["message"]["role"] == "custom" => {
                if let Some(text) = custom_entry(
                    &json::object! {"type":"message",message:event["message"].clone()},
                    &self.commands,
                    expanded,
                    self.output_pad,
                    &self.markdown,
                ) && !text.is_empty()
                {
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                }
            }
            "message_end" if event["message"]["role"] == "assistant" => {
                let message = &event["message"];
                self.stream.paint(&self.markdown, &mut out, false)?;
                self.stream = StreamText::default();
                self.above = None;
                if self.last.take().is_some() {
                    writeln!(out)?;
                }
                if let Some(text) = message["content"].as_str()
                    && self.seen.is_empty()
                {
                    writeln!(
                        out,
                        "{}",
                        crate::width::normalize_terminal_text(&self.markdown.render(
                            text,
                            super::terminal_width(),
                            "assistant",
                            false
                        ))
                    )?;
                }
                let mut in_thinking_run = false;
                for (i, block) in message["content"].members().enumerate() {
                    if !fullscreen && block["type"] != "text" {
                        continue;
                    }
                    if self.seen.contains(&i) {
                        in_thinking_run = block["type"] == "thinking";
                        continue;
                    }
                    if let Some(text) = block_text(
                        block,
                        hide_thinking,
                        display,
                        &mut in_thinking_run,
                        &self.markdown,
                    ) && !text.is_empty()
                    {
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                    }
                }
                // A failure about to be retried shows as the one "Trying again" line.
                let retrying = message["stopReason"] == "error"
                    && self.retries < display.attempts
                    && crate::retry::retryable(message["errorMessage"].as_str().unwrap_or(""));
                if let Some(status) = message_status(message, display.endpoint.as_ref(), !self.box_taken).filter(|_| !retrying) {
                    self.resend_offered |= status.contains('↑');
                    writeln!(
                        out,
                        "\n{}",
                        crate::width::normalize_terminal_text(
                            &self.markdown.add_margin(&self.markdown.paint("error", &status))
                        )
                    )?;
                    self.shown_error = message["errorMessage"].as_str().map(str::to_owned);
                }
                if self.show_response_stats
                    && let Some(stats) = response_stats_line(message, &self.markdown)
                {
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&stats))?;
                }
            }
            "tool_execution_start" | "tool_execution_update" | "tool_execution_end"
                if event["rendered"].is_object() =>
            {
                let rendered = &event["rendered"];
                let is_end = kind == "tool_execution_end";
                let result = if is_end {
                    &event["result"]
                } else {
                    &event["partialResult"]
                };
                if compact_freepi && kind == "tool_execution_start" && !id.is_empty() {
                    self.tool_args.insert(
                        id.to_owned(),
                        if rendered["args"].is_object() {
                            rendered["args"].clone()
                        } else {
                            event["args"].clone()
                        },
                    );
                }
                let args = if compact_freepi && is_end && !id.is_empty() {
                    self.tool_args.remove(id).unwrap_or_else(|| {
                        if rendered["args"].is_object() {
                            rendered["args"].clone()
                        } else {
                            event["args"].clone()
                        }
                    })
                } else if compact_freepi && rendered["args"].is_object() {
                    rendered["args"].clone()
                } else {
                    event["args"].clone()
                };
                let has_media = result["content"]
                    .members()
                    .any(|part| part["type"] == "image");
                let media_card = (compact_freepi && is_end).then(|| {
                    crate::media::tool_card(
                        event["toolName"].as_str().unwrap_or("tool"),
                        result,
                        id,
                        self.images,
                        fullscreen,
                        super::terminal_width(),
                    )
                }).flatten();
                if compact_freepi && (!is_end || !has_media || media_card.is_some()) {
                    if is_end {
                        let name = event["toolName"].as_str().unwrap_or("tool");
                        let error = event["isError"] == true;
                        if let Some(card) = media_card {
                            writeln!(out, "{}", crate::width::normalize_terminal_text(&card))?;
                        } else if crate::freepi::tool_view::tool_visible(
                            tool_mode,
                            display.freepi,
                            expanded,
                            error,
                            false,
                            crate::freepi::tool_view::has_action_link(name, result),
                        )
                        {
                            let line = crate::freepi::tool_view::compact_result(
                                name,
                                &args,
                                result,
                                error,
                                super::terminal_width().saturating_sub(3),
                            );
                            writeln!(out, "{}", crate::width::normalize_terminal_text(&line))?;
                        }
                    }
                } else {
                let text = if let Some(shell) = rendered["renderShell"].as_str() {
                    renderer_text(shell)
                } else {
                    let header = rendered["renderCall"]
                        .as_str()
                        .map(renderer_text)
                        .unwrap_or_else(|| generic_header(&event["toolName"], &rendered["args"]));
                    let body = rendered["renderResult"]
                        .as_str()
                        .map(renderer_text)
                        .unwrap_or_else(|| {
                            generic_result(
                                result,
                                event["isError"] == true,
                                expanded,
                                &self.images,
                                fullscreen,
                                super::terminal_width(),
                            )
                        });
                    [header, body]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let text = if rendered["renderShell"].is_string()
                    || rendered["renderResult"].is_string()
                {
                    self.images.decorate(
                        result,
                        event["toolCallId"].as_str(),
                        fullscreen,
                        super::terminal_width(),
                        text,
                    )
                } else {
                    text
                };
                if !text.is_empty() {
                    if is_end {
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                    } else {
                        #[cfg(any(unix, windows))]
                        {
                            let (width, height) = super::terminal_dimensions();
                            let rows = crate::display_rows::display_rows(&text, width.max(1));
                            let visible = &rows[rows.len().saturating_sub(height)..];
                            for (i, row) in visible.iter().enumerate() {
                                if i > 0 {
                                    writeln!(out)?;
                                }
                                write!(
                                    out,
                                    "{}",
                                    crate::width::normalize_terminal_text(row.text(&text))
                                )?;
                            }
                            self.partial = Some((id.to_owned(), visible.len(), false));
                        }
                        #[cfg(not(any(unix, windows)))]
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                    }
                }
                }
            }
            "agent_message" => {
                if let Some(line) = agent_row(&event["message"]) {
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&line))?;
                }
            }
            "tool_execution_start" if generic_tool && event["toolName"] == "subagent" => {
                let header = render_subagent_launch(&event["args"], super::terminal_width());
                writeln!(out, "{}", crate::width::normalize_terminal_text(&header))?;
            }
            "tool_execution_update" if generic_tool && event["toolName"] == "subagent" => {}
            "tool_execution_end" if generic_tool && event["toolName"] == "subagent" => {
                let card = render_subagent_card(
                    &event["result"]["details"],
                    event["isError"] == true,
                    &raw_tool_text(&event["result"]),
                    expanded,
                    super::terminal_width(),
                );
                writeln!(out, "{}", crate::width::normalize_terminal_text(&card))?;
            }
            "tool_execution_start" if generic_tool => {
                if !id.is_empty() {
                    self.in_flight_tools.insert(id.to_owned());
                    self.tool_args.insert(id.to_owned(), event["args"].clone());
                    if let Some(name) = event["toolName"].as_str()
                        && let Some(label) = short_tool_label(name, &event["args"])
                    {
                        self.tool_labels.insert(id.to_owned(), label);
                    }
                }
                if !compact_freepi {
                    let header = event["toolName"]
                        .as_str()
                        .and_then(|n| render_bus_tool_call(n, &event["args"], super::terminal_width()))
                        .unwrap_or_else(|| generic_header(&event["toolName"], &event["args"]));
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&header))?;
                }
            }
            "tool_execution_update" if generic_tool => {
                if !compact_freepi {
                    let snapshot = tool_text(&event["partialResult"]);
                    if let Some(line) = snapshot.lines().rev().find(|s| !s.is_empty()) {
                        let width = super::terminal_width().saturating_sub(5).max(16);
                        #[cfg(any(unix, windows))]
                        let line = crate::session_picker::clipped_ellipsis(
                            &crate::width::normalize_terminal_text(line),
                            width,
                        );
                        #[cfg(not(any(unix, windows)))]
                        let line = crate::codemode::preview(line, width);
                        write!(out, "   {}", crate::canvas::dim(&line))?;
                        self.partial = Some((id.to_owned(), 1, true));
                    }
                }
            }
            "tool_execution_end" if generic_tool => {
                let was_parallel = self.in_flight_tools.len() > 1;
                let started = !id.is_empty() && self.in_flight_tools.remove(id);
                let stored_args = (!id.is_empty()).then(|| self.tool_args.remove(id)).flatten();
                let args = stored_args.unwrap_or_else(|| event["args"].clone());
                let name = event["toolName"].as_str().unwrap_or("tool");
                let error = event["isError"] == true;
                let call_label = if !id.is_empty() {
                    self.tool_labels.remove(id)
                } else {
                    None
                };
                let parallel_label = was_parallel.then_some(call_label.as_deref()).flatten();
                let has_image = event["result"]["content"]
                    .members()
                    .any(|p| p["type"] == "image");
                let output = if let Some(card) = crate::media::tool_card(
                    name, &event["result"],
                    id, self.images, fullscreen, super::terminal_width(),
                ) {
                    card
                } else if compact_freepi && !has_image {
                    if crate::freepi::tool_view::tool_visible(
                        tool_mode,
                        display.freepi,
                        expanded,
                        error,
                        false,
                        crate::freepi::tool_view::has_action_link(name, &event["result"]),
                    ) {
                        crate::freepi::tool_view::compact_result(
                            name,
                            &args,
                            &event["result"],
                            error,
                            super::terminal_width().saturating_sub(3),
                        )
                    } else {
                        String::new()
                    }
                } else if has_image && event["toolName"] == "read" {
                    render_image_read_result(
                        &event["result"],
                        event["toolCallId"].as_str(),
                        error,
                        parallel_label,
                        &self.images,
                        fullscreen,
                        super::terminal_width(),
                    )
                } else {
                    (!has_image)
                        .then(|| {
                            event["toolName"].as_str().and_then(|n| {
                                render_bus_tool_result_labeled(
                                    n,
                                    &event["result"]["details"],
                                    error,
                                    &raw_tool_text(&event["result"]),
                                    expanded,
                                    super::terminal_width(),
                                    parallel_label,
                                )
                            })
                        })
                        .flatten()
                        .unwrap_or_else(|| {
                            generic_result(
                                &event["result"],
                                error,
                                expanded,
                                &self.images,
                                fullscreen,
                                super::terminal_width(),
                            )
                        })
                };
                if !output.is_empty() {
                    let denied = denial(&raw_tool_text(&event["result"])).is_some();
                    if started && !compact_freepi && name != "subagent" && (parallel_label.is_none() || denied) {
                        self.result_call(id, name, &args, &event["result"], &mut out)?;
                    } else if started && !compact_freepi && self.under.as_deref() != Some(id) && parallel_label.is_none() {
                        let header = render_bus_tool_call(name, &args, super::terminal_width())
                            .unwrap_or_else(|| generic_header(&event["toolName"], &args));
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&result_header(&header)))?;
                    }
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&output))?;
                }
            }
            _ => return super::render(event, out),
        }
        if compact_freepi
            && tool_mode == crate::freepi::tool_view::Mode::Hidden
            && kind == "tool_execution_end"
        {
            self.hidden_tool_count = self.hidden_tool_count.saturating_add(1);
            let noun = if self.hidden_tool_count == 1 { "tool call" } else { "tool calls" };
            writeln!(
                out,
                "{}",
                crate::canvas::dim(&format!("· {} {noun}", self.hidden_tool_count))
            )?;
            self.partial = Some(("hidden-tool-count".into(), 1, true));
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::{Display, Images, Live, saved, saved_with_tool_mode, tool_result};

    #[test]
    fn an_agent_message_in_an_older_session_is_drawn_as_the_agents() {
        use crate::bus::{AgentAddress, MessageEnvelope, MessageKind, Recipient, TrustTier::{Subagent, WorkspacePeer}};
        let text = |trust, topic: Option<&str>| {
            let mut from = AgentAddress::local_coordinator("s1");
            (from.agent_id, from.handle, from.trust_tier) = ("sub-1".into(), "scout (docs)".into(), trust);
            let payload = json::object! {text:"which fruit?\nor nut?"};
            let topic = topic.map(str::to_owned);
            let env = MessageEnvelope::new(from, Recipient::Coordinator, MessageKind::Direct, 1, topic, None, payload).unwrap();
            env.format_for_llm()
        };
        let row = |entry| super::custom_entry(&entry, &Default::default(), false, 1, &Default::default());
        for sent in [text(Subagent, None), text(Subagent, Some("review")), text(WorkspacePeer, Some("review"))] {
            for entry in [
                json::object! {type:"custom_message",customType:"agent-message",display:false,content:sent.as_str()},
                json::object! {type:"message",message:{role:"user",content:[{type:"text",text:sent.as_str()}]}},
            ] {
                let shown = crate::interactive::strip_ansi_and_controls(&row(entry).expect(&sent), false);
                assert!(shown.contains("⇄ scout (docs) → main agent: which fruit?"), "{shown}");
            }
        }
        let user = |text: String| row(json::object! {type:"message",message:{role:"user",content:text}});
        assert_eq!(user(text(Subagent, Some("abort"))).as_deref(), Some(""), "a stop request says nothing");
        assert_eq!(user("[Agent message from scout] what is this?".into()), None, "the user's own words");
    }

    #[test]
    fn a_saved_agent_message_is_drawn_as_the_agents() {
        let entry = json::object! {type:"custom_message",customType:"agent-message",display:false,
            content:"[Agent message from scout (msg_id=1)]\nwhich fruit?",
            details:{fromHandle:"scout",to:"coordinator",text:"which fruit?"}};
        let shown = super::custom_entry(&entry, &Default::default(), false, 1, &Default::default()).unwrap();
        assert!(shown.contains("scout") && shown.contains("main agent") && shown.contains("which fruit?"), "{shown:?}");
        assert!(!shown.contains("msg_id"), "{shown:?}");
    }

    #[test]
    fn cut_command_output_gives_no_count_of_earlier_lines() {
        let mut message = json::object! {command:"yes",output:"y\n".repeat(100),truncated:true};
        let cut = super::bash_block(&message, false, 80);
        assert!(cut.contains("… earlier lines"), "{cut}");
        message["truncated"] = false.into();
        assert!(!super::bash_block(&message, false, 80).contains("… earlier lines"));
    }

    #[test]
    fn a_build_run_by_the_user_is_reported_for_a_person() {
        let run = |id: &str, agent: &str, said: &str| json::object! {subagentId: id, name: id, agent: agent, status: "completed", preview: said};
        let details = json::object! {
            kind: "freepi_subagent", role: "2/2 completed", elapsedMs: 41_000, review: "Review: accepted after 1 review.",
            runs: [run("sa-1", "planner", &"plan ".repeat(80)), run("sa-2", "reviewer", &"fine ".repeat(80))],
        };
        let report = super::build_report(&details, 60);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[0], "Workflow build · 2/2 agents finished · 0:41");
        assert!(lines[1].contains("planner") && lines[1].contains('…') && lines[1].chars().count() <= 60, "{report}");
        assert!(lines[2].contains("reviewer") && lines[2].matches("fine").count() == 80, "{report}");
        assert_eq!(lines[3], "Review: accepted after 1 review.");
        // The model's own call keeps the card with a row per agent.
        let card = super::render_bus_tool_result("workflow", &details, false, "", false, 80).unwrap();
        assert!(card.contains('╭') && card.contains("reviewer") && card.contains("accepted after 1 review"), "{card}");
        assert!(super::render_bus_tool_result("workflow", &json::object! {count: 1}, false, "", false, 80).is_none());
    }

    #[test]
    fn an_agents_line_keeps_the_stars_of_its_code() {
        let said = |text: &str| super::group_rows(&json::array![{subagentId: "sa-1", agent: "worker", status: "completed", preview: text}]).remove(0);
        for code in ["added `return a ** b`", "takes **kwargs and `**/*.rs`", "2**3 and 4**5"] {
            assert!(said(code).ends_with(code), "{}", said(code));
        }
        assert!(said("**Done.** All `**x` pass").ends_with("Done. All `**x` pass"));
    }

    #[test]
    fn a_header_drops_text_direction_overrides_from_arguments() {
        let header = super::generic_header(&"mcp__docs__open".into(), &json::object! {title:"a\u{202e}b\u{061c}c"});
        assert!(header.contains("title=abc"), "{header:?}");
    }

    #[test]
    fn listed_peers_are_named_by_their_handle() {
        let peer = crate::bus::PeerInfo {
            address: crate::bus::AgentAddress { handle: "sa-1".into(), ..crate::bus::AgentAddress::local_coordinator("s") },
            role: "README writer".into(), status: "aborted".into(), active_tool: None, model: None, pid: None,
            transport: "local".into(), started_ms: 0,
        };
        let details = json::object! {peers: [peer.to_json()]};
        for (expanded, expected) in [(false, "sa-1 [aborted]"), (true, "sa-1 (aborted · coordinator)")] {
            let shown = super::render_bus_tool_result("list_peers", &details, false, "", expanded, 100).unwrap();
            let shown = super::super::strip_ansi_and_controls(&shown, true);
            assert!(shown.contains(expected), "{shown}");
        }
    }

    #[test]
    fn a_summary_is_collapsed_until_expanded() {
        let markdown = super::super::markdown::Markdown::default();
        let shown = |entry: json::JsonValue, expanded| super::summary_entry(&entry, expanded, &markdown);
        let compaction = json::object! {type:"compaction",summary:"Kept ZEBRA",tokensBefore:21231};
        let collapsed = shown(compaction.clone(), false).unwrap();
        assert!(collapsed.contains("[compaction]") && collapsed.contains("Compacted from 21231 tokens"), "{collapsed}");
        assert!(!collapsed.contains("ZEBRA"));
        assert!(shown(compaction, true).unwrap().contains("ZEBRA"));
        let branch = json::object! {type:"branch_summary",summary:"Other path"};
        assert!(shown(branch.clone(), false).unwrap().contains("Branch summary"));
        assert!(shown(branch, true).unwrap().contains("Other path"));
        assert!(shown(json::object! {type:"branch_summary",summary:""}, false).is_none());
        assert!(shown(json::object! {type:"message"}, false).is_none());
    }
    use crate::terminal_image::ImageProtocol;
    use json::{JsonValue, object};

    #[test]
    fn workflow_cards_fit_narrow_terminals() {
        let details = object! {
            kind:"freepi_subagent", handle:"reviewer👩‍💻", role:"2/2 completed", task:"Build the thing\u{202e} safely",
            status:"completed", elapsedMs: 41_000, messagesCount: 2,
            runs:[{agent:"reviewer", name:"reviewer", preview:"Finished with 東京 and a\u{301}", status:"completed", elapsedMs:41_000}],
            review:"Review: accepted after 1 review.",
        };
        for width in 1..=40 {
            for expanded in [false, true] {
            let text = super::render_bus_tool_result("workflow", &details, false, "", expanded, width).unwrap();
            for line in text.lines() {
                let clean = super::super::strip_ansi_and_controls(line, true);
                let actual = crate::width::visible_width(&clean);
                assert!(actual <= width, "width={width} expanded={expanded} actual={actual} line={line:?}");
            }
            }
        }
    }

    const IMAGE_20X20: &str = "iVBORw0KGgoAAAANSUhEUgAAABQAAAAUCAYAAACNiR0NAAAAHklEQVR4nGP4z8Dwn5qYYdTAUQNHDRw1cNTAkWogAPbLHQ6m4Q56AAAAAElFTkSuQmCC";

    fn image_result() -> JsonValue {
        object! {content:[
            {"type":"text",text:"PROBE RESULT"},
            {"type":"image",data:IMAGE_20X20,mimeType:"image/png"},
        ]}
    }

    #[test]
    fn media_preview_tool_replays_with_only_local_pixels() {
        use crate::freepi::tools::{Context, execute_for};
        let cwd = std::env::current_dir().unwrap();
        let cancel = crate::provider::Cancellation::default();
        let ctx = Context {
            call_id: None,
            session_id: None,
            cwd: &cwd,
            model: &JsonValue::Null,
            cancel: &cancel,
            interactive: false,
            resize: false,
        };
        let args = object! {path:"docs/brand/icon-512.png"};
        assert!(execute_for("personal", "preview_media", &args, &ctx).is_err());
        let mut result = execute_for(crate::freepi::PROVIDER_ID, "preview_media", &args, &ctx).unwrap();
        assert_eq!(result["details"]["ok"], true);
        assert_eq!(result["details"]["path"], args["path"]);
        assert!(!result.dump().contains("base64"));
        result["role"] = "toolResult".into();
        result["toolName"] = "preview_media".into();
        result["toolCallId"] = crate::freepi::new_uuid().into();
        let replay = json::parse(&result.dump()).unwrap();
        let (_, text) = saved_with_tool_mode(
            &replay,
            false,
            &Display { freepi: true, ..Default::default() },
            &JsonValue::Null,
            &crate::interactive::markdown::Markdown::default(),
            &Images::default(),
            true,
            None,
            crate::freepi::tool_view::Mode::Hidden,
        ).expect("replay a saved local image preview");
        assert!(text.contains("icon-512.png") && text.contains("512 × 512"), "{text:?}");
        assert!(!text.contains("\x1b_G") && !text.contains("\x1b]1337;"));
        cancel.abort();
        assert!(execute_for(crate::freepi::PROVIDER_ID, "preview_media", &args, &ctx).is_err());
    }

    #[test]
    fn tool_results_show_a_fallback_only_when_images_are_hidden() {
        let result = image_result();
        for (images, label) in [
            (
                Images {
                    show: false,
                    width_cells: 4,
                    protocol: Some(ImageProtocol::Kitty),
                },
                "show_images=false",
            ),
            (
                Images {
                    show: true,
                    width_cells: 4,
                    protocol: None,
                },
                "no protocol",
            ),
        ] {
            let output = tool_result(&result, false, false, &images, false, 80);
            assert!(
                output.ends_with("PROBE RESULT\n[Image: [image/png] 20x20]"),
                "{label}: {output:?}"
            );
            assert!(!output.contains("\x1b_G"), "{label}: {output:?}");
            assert!(!output.contains("\x1b]1337;File="), "{label}: {output:?}");
        }
    }

    #[test]
    fn kitty_reserves_one_empty_row_per_image_row() {
        let images = Images {
            show: true,
            width_cells: 4,
            protocol: Some(ImageProtocol::Kitty),
        };
        let output = tool_result(&image_result(), false, false, &images, false, 80);
        let lines = output.split('\n').collect::<Vec<_>>();
        assert_eq!(lines.len(), 4, "{output:?}");
        assert_eq!(lines[0], "PROBE RESULT");
        assert_eq!(lines[1], "");
        assert!(
            lines[2].starts_with("\x1b_Ga=T,f=100,q=2,C=1,c=4,r=2,i="),
            "{output:?}"
        );
        assert!(lines[2].ends_with(";iVBORw0KGgoAAAANSUhEUgAAABQAAAAUCAYAAACNiR0NAAAAHklEQVR4nGP4z8Dwn5qYYdTAUQNHDRw1cNTAkWogAPbLHQ6m4Q56AAAAAElFTkSuQmCC\x1b\\"), "{output:?}");
        assert_eq!(lines[3], "");
        assert!(!output.contains("[Image:"), "{output:?}");
    }

    #[test]
    fn iterm2_uses_the_last_reserved_row_and_is_hidden_in_fullscreen() {
        let images = Images {
            show: true,
            width_cells: 4,
            protocol: Some(ImageProtocol::Iterm2),
        };
        let regular = tool_result(&image_result(), false, false, &images, false, 80);
        let lines = regular.split('\n').collect::<Vec<_>>();
        assert_eq!(lines.len(), 5, "{regular:?}");
        assert_eq!(&lines[..3], ["PROBE RESULT", "", ""]);
        assert!(
            lines[3].starts_with("\x1b[1A\x1b]1337;File=inline=1;size=87;width=4;height=auto:"),
            "{regular:?}"
        );
        assert!(lines[3].ends_with("\x07"), "{regular:?}");
        assert_eq!(lines[4], "");
        assert!(!regular.contains("\x1b[1B"), "{regular:?}");

        let fullscreen = tool_result(&image_result(), false, false, &images, true, 80);
        assert_eq!(fullscreen, "PROBE RESULT\n[Image: [image/png] 20x20]");
        assert!(!fullscreen.contains("\x1b]1337;File="), "{fullscreen:?}");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn fullscreen_replaces_tool_renderer_rows_as_progress_arrives() {
        let mut live = Live::default();
        let mut output = Vec::new();
        for (kind, body) in [
            ("tool_execution_start", ""),
            ("tool_execution_update", "first\nsecond"),
            ("tool_execution_update", "next"),
            ("tool_execution_end", "done"),
        ] {
            live.render(
                &object! {"type":kind,toolName:"example",toolCallId:"call",
                rendered:{renderCall:"Example",renderResult:body}},
                true,
                false,
                &Display::default(),
                &mut output,
            )
            .unwrap();
        }
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "Example\r\x1b[2KExample\nfirst\nsecond\r\x1b[2A\x1b[JExample\nnext\r\x1b[1A\x1b[JExample\ndone\n"
        );
    }

    /// The screen after the rewrites in `output`, without colours.
    fn shown(output: &[u8]) -> String {
        let mut rows = vec![String::new()];
        let text = String::from_utf8_lossy(output).into_owned();
        let up = regex_lite::Regex::new(r"^\r\x1b\[(\d+)A\x1b\[J").unwrap();
        let sgr = regex_lite::Regex::new(r"^\x1b\[[0-9;]*m").unwrap();
        let mut rest = text.as_str();
        while let Some(c) = rest.chars().next() {
            if let Some(m) = up.captures(rest) {
                rows.truncate(rows.len() - 1 - m[1].parse::<usize>().unwrap());
                rows.push(String::new());
                rest = &rest[m[0].len()..];
            } else if let Some(m) = sgr.find(rest) {
                rest = &rest[m.end()..];
            } else {
                if c == '\n' { rows.push(String::new()) } else { rows.last_mut().unwrap().push(c) }
                rest = &rest[c.len_utf8()..];
            }
        }
        rows.join("\n")
    }

    #[test]
    fn repeated_calls_count_up_in_one_row_and_hidden_thinking_prints_nothing() {
        for fullscreen in [true, false] {
            let mut live = Live::default();
            let mut output = Vec::new();
            let mut send = |live: &mut Live, event: JsonValue| {
                live.render(&event, fullscreen, true, &Display::default(), &mut output).unwrap();
                shown(&output)
            };
            let start = |id: &str, name: &str, args: JsonValue| object! {"type":"tool_execution_start",toolName:name,toolCallId:id,args:args};
            let end = |id: &str, name: &str, text: &str, error: bool| object! {"type":"tool_execution_end",toolName:name,toolCallId:id,isError:error,result:{content:[{"type":"text",text:text}]}};
            for i in 1..=3 {
                send(&mut live, object! {"type":"message_start",message:{role:"assistant"}});
                send(&mut live, object! {"type":"message_update",assistantMessageEvent:{"type":"thinking_delta",contentIndex:0,delta:"hm"}});
                send(&mut live, object! {"type":"message_end",message:{role:"assistant",content:[{"type":"thinking",thinking:"hm"}]}});
                let id = format!("r{i}");
                send(&mut live, start(&id, "read", object! {path:format!("src/{i}.rs")}));
                send(&mut live, end(&id, "read", "a\nb", false));
            }
            // Parallel calls of two tools finish out of order.
            send(&mut live, start("b1", "bash", object! {command:"ls"}));
            let running = send(&mut live, object! {"type":"tool_execution_update",toolName:"bash",toolCallId:"b1",partialResult:{content:[{"type":"text",text:"step 1\nstep 2"}]}});
            assert!(running.ends_with(" ● Bash ls\n   step 2\n"), "{running}");
            send(&mut live, start("r4", "read", object! {path:"src/4.rs"}));
            send(&mut live, end("r4", "read", "a", false));
            let screen = send(&mut live, end("b1", "bash", "no such file\nCommand exited with code 1", true));
            assert_eq!(
                screen,
                " ● Read 4 times · src/4.rs\n ● Bash ls · failed\n   ✗ Command exited with code 1 · Ctrl+O to open\n",
                "fullscreen={fullscreen}"
            );
            // Text ends the run; the next call starts a new row below it.
            send(&mut live, object! {"type":"message_start",message:{role:"assistant"}});
            send(&mut live, object! {"type":"message_update",assistantMessageEvent:{"type":"text_delta",contentIndex:0,delta:"Found it."}});
            send(&mut live, object! {"type":"message_end",message:{role:"assistant",content:[{"type":"text",text:"Found it."}]}});
            send(&mut live, start("r5", "read", object! {path:"src/5.rs"}));
            let screen = send(&mut live, end("r5", "read", "a\nb", false));
            assert!(screen.contains("Read 4 times"), "{screen}");
            assert!(screen.ends_with("Found it.\n\n ● Read src/5.rs · 2 lines · Ctrl+O to open\n"), "{screen}");
            // A notice printed by the editor is never erased by a later count.
            super::super::tool_rows::interrupt();
            let screen = send(&mut live, start("r6", "read", object! {path:"src/6.rs"}));
            assert!(screen.contains("src/5.rs · 2 lines") && screen.ends_with(" ● Read src/6.rs\n"), "{screen}");
        }
    }

    #[test]
    fn an_expanded_result_wraps_under_its_header() {
        let result = object! {content:[{"type":"text",text:"word ".repeat(40)}]};
        let shown = super::generic_result(&result, false, true, &super::Images::default(), false, 40);
        let shown = crate::interactive::strip_ansi_and_controls(&shown, true);
        assert!(shown.lines().count() > 1 && shown.lines().all(|row| row.starts_with("     ")), "{shown}");
    }

    #[test]
    fn a_denied_write_says_so_on_its_header() {
        let start = object! {type:"tool_execution_start",toolCallId:"w",toolName:"write",args:{path:"b.txt",content:"x"}};
        let other = object! {type:"tool_execution_start",toolCallId:"b",toolName:"bash",args:{command:"ls"}};
        let end = object! {type:"tool_execution_end",toolCallId:"w",toolName:"write",isError:true,
            result:{content:[{"type":"text",text:"The user denied this `write` call, so it did not run."}]}};
        for fullscreen in [false, true] {
            for between in [false, true] {
                let mut live = Live::default();
                let mut out = Vec::new();
                for event in [Some(&start), between.then_some(&other), Some(&end)].into_iter().flatten() {
                    live.render(event, fullscreen, false, &Display::default(), &mut out).unwrap();
                }
                let screen = shown(&out);
                let header = screen[..screen.find("You denied this").unwrap()].rfind('●').unwrap();
                assert!(screen[header..].starts_with("● Write b.txt · denied"), "{screen}");
                // The preview is there once, so it does not read as a second write.
                assert_eq!(screen.matches("     x").count(), 1, "{screen}");
                assert_eq!(screen.matches("● Write").count(), if between { 2 } else { 1 }, "{screen}");
            }
        }
    }

    #[test]
    fn a_narrower_window_wraps_reasoning_behind_its_bar() {
        let text = " │ Thinking\n │ one two three four five six seven\n plain";
        assert!(super::rewrap_barred(text, 80).is_none());
        let narrow = crate::interactive::strip_ansi_and_controls(&super::rewrap_barred(text, 20).unwrap(), true);
        let lines: Vec<_> = narrow.lines().collect();
        assert!(lines.len() > 3 && lines[..lines.len() - 1].iter().all(|line| line.starts_with(" │ ") && line.len() <= 24), "{narrow}");
        // A table row has more than one bar and is left alone.
        assert!(super::rewrap_barred(" │ a long cell indeed │ another long cell │", 20).is_none());
    }

    #[test]
    fn automatic_compaction_says_how_it_ended() {
        let ended = |event: JsonValue| {
            let mut out = Vec::new();
            Live::default().render(&event, false, false, &Display::default(), &mut out).unwrap();
            shown(&out)
        };
        let done = ended(object! {"type":"compaction_end",reason:"threshold",aborted:false,result:{tokensBefore:21000,estimatedTokensAfter:9000}});
        assert!(done.contains("Compacted 21000 tokens to approximately 9000"), "{done:?}");
        let stopped = ended(object! {"type":"compaction_end",reason:"threshold",aborted:true});
        assert!(stopped.contains("Compaction cancelled."), "{stopped:?}");
        let failed = ended(object! {"type":"compaction_end",reason:"threshold",aborted:false,errorMessage:"Auto-compaction failed: no"});
        assert!(failed.contains("Auto-compaction failed: no"), "{failed:?}");
    }

    #[test]
    fn a_result_never_lands_under_another_call() {
        for fullscreen in [false, true] {
            let mut live = Live::default();
            let mut out = Vec::new();
            for event in [
                object! {type:"tool_execution_start",toolCallId:"w",toolName:"write",args:{path:"a.txt",content:"x"}},
                object! {type:"tool_execution_start",toolCallId:"b",toolName:"bash",args:{command:"ls"}},
                object! {type:"tool_execution_end",toolCallId:"w",toolName:"write",result:{content:[{"type":"text",text:"Successfully wrote to a.txt"}]},isError:false},
            ] {
                live.render(&event, fullscreen, false, &Display::default(), &mut out).unwrap();
            }
            let shown = crate::interactive::strip_ansi_and_controls(&String::from_utf8(out).unwrap(), true);
            let result = shown.find("Successfully wrote").unwrap();
            let header = shown[..result].rfind('●').unwrap();
            assert!(shown[header..result].contains("a.txt · result"), "{shown}");
            // The preview belongs to the call, not to its result.
            assert_eq!(shown.matches("     x").count(), 1, "{shown}");
        }
    }

    #[test]
    fn text_held_by_the_repaint_limit_appears_without_another_delta() {
        let mut live = Live::default();
        let mut output = Vec::new();
        for delta in ["first", " second"] {
            live.render(
                &object! {"type":"message_update",assistantMessageEvent:{
                "type":"text_delta",contentIndex:0,delta:delta}},
                false,
                false,
                &Display::default(),
                &mut output,
            )
            .unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
        live.flush_held(&mut output).unwrap();
        assert!(String::from_utf8(output).unwrap().contains("second"));
    }

    #[test]
    fn late_reasoning_does_not_cut_the_reply_in_two() {
        let mut live = Live::default();
        let mut output = Vec::new();
        for (kind, index, delta) in [("thinking", 0, "Simple. Just reply"), ("text", 1, "water"), ("thinking", 0, " with the word."), ("text", 1, "melon")] {
            let event = object! {"type":"message_update",assistantMessageEvent:{"type":format!("{kind}_delta"),contentIndex:index,delta:delta}};
            live.render(&event, true, false, &Display::default(), &mut output).unwrap();
        }
        let message = object! {role:"assistant",content:[{"type":"thinking",thinking:"Simple. Just reply with the word."},{"type":"text",text:"watermelon"}]};
        live.render(&object! {"type":"message_end",message:message}, true, false, &Display::default(), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        // Everything after the last erase is what stays on screen.
        let kept = crate::interactive::strip_ansi_and_controls(output.rsplit_once("\x1b[J").unwrap().1, true);
        assert!(kept.contains("Just reply with the word.") && kept.contains("watermelon"), "{kept:?}");
        assert_eq!(kept.matches("Thinking").count(), 1, "{kept:?}");
    }

    #[test]
    fn streamed_rows_always_keep_their_margin() {
        let text = "End-to-end works: server boots, persists to JSON, balances/settlements are correct (Bob owes Ana $15.00), static files serve, traversal blocked, no leftover temp files. Let me clean up the smoke-test data dir and now run the reviewer subagent as requested.";
        let markdown = super::super::markdown::Markdown::with_styles(true);
        for width in [60, 80, 100, 119, 120, 121] {
            for end in 1..=text.len() {
                let rows = markdown.render(&text[..end], width, "assistant", end < text.len());
                for row in crate::interactive::strip_ansi_and_controls(&rows, true).lines() {
                    assert!(row.starts_with(' '), "width {width}, {end} bytes: {row:?}");
                }
            }
        }
    }

    #[test]
    fn a_closing_delimiter_repaints_only_the_changed_streamed_row() {
        for fullscreen in [true, false] {
            let mut live = Live::default();
            let display = Display::default();
            let mut output = Vec::new();
            let text = "first row\n\n**bold**";
            for delta in ["first row\n\n**bo", "ld**"] {
                live.render(
                    &object! {"type":"message_update",assistantMessageEvent:{
                    "type":"text_delta",contentIndex:0,delta:delta}},
                    fullscreen,
                    false,
                    &display,
                    &mut output,
                )
                .unwrap();
            }
            let message = object! {role:"assistant",content:[{"type":"text",text:text}]};
            live.render(
                &object! {"type":"message_end",message:message},
                fullscreen,
                false,
                &display,
                &mut output,
            )
            .unwrap();
            let output = String::from_utf8(output).unwrap();
            let final_row = live.markdown.render(
                "**bold**",
                super::super::terminal_width(),
                "assistant",
                false,
            );
            assert_eq!(output, format!(" first row\n\n **bo\r\x1b[J{final_row}\n"));
        }
    }

    #[test]
    fn a_failed_retry_prints_the_provider_error_without_control_characters() {
        let markdown = super::super::markdown::Markdown::with_styles(false);
        // Raw text, and an escape that only appears once the JSON body is decoded.
        for error in [
            "boom \x1b]0;pwned\x07\u{9b}2J",
            r#"503: {"error":{"message":"boom \u001b]0;pwned\u0007\u009b2J"}}"#,
        ] {
            let mut live = Live { markdown: markdown.clone(), ..Default::default() };
            let mut output = Vec::new();
            let event = object! {"type":"auto_retry_end",success:false,attempt:3,finalError:error};
            live.render(&event, true, false, &Display::default(), &mut output).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(output.contains("boom"), "{output:?}");
            assert!(!output.chars().any(|c| c.is_control() && c != '\n'), "{output:?}");
        }
    }

    #[test]
    fn thinking_runs_match_in_replay_streams_and_buffered_responses() {
        let content = [
            ("thinking", "first thought"),
            ("thinking", "second thought"),
            ("text", "answer"),
            ("thinking", "third thought"),
        ];
        let mut message = object! {role:"assistant",content:[]};
        for (kind, value) in content {
            let mut block = object! {"type":kind};
            block[kind] = value.into();
            message["content"].push(block).unwrap();
        }
        let display = Display {
            hidden_label: Some("Working notes".into()),
            ..Default::default()
        };
        let sgr = regex_lite::Regex::new(r"\x1b\[[0-9;]*m").unwrap();
        for styled in [false, true] {
            let markdown = super::super::markdown::Markdown::with_styles(styled);
            for (hidden, expected) in [
                (true, " Working notes\n\n answer\n Working notes"),
                (
                    false,
                    " │ Thinking\n │ first thought\n\n │ second thought\n\n answer\n │ Thinking\n │ third thought",
                ),
            ] {
                let replay = saved(
                    &message,
                    hidden,
                    &display,
                    &JsonValue::Null,
                    &markdown,
                    &Images::default(),
                    false,
                    None,
                )
                .unwrap()
                .1;
                assert_eq!(sgr.replace_all(&replay, ""), expected);
                assert_eq!(sgr.is_match(&replay), styled && !hidden);
                for streamed in [0, 1, content.len()] {
                    let mut live = Live { markdown: markdown.clone(), ..Default::default() };
                    let mut output = Vec::new();
                    for (index, (kind, delta)) in content.iter().enumerate().take(streamed) {
                        let event = object! {"type":"message_update",assistantMessageEvent:{
                        "type":format!("{kind}_delta"),contentIndex:index,delta:*delta}};
                        live.render(&event, true, hidden, &display, &mut output)
                            .unwrap();
                    }
                    let end = object! {"type":"message_end",message:message.clone()};
                    live.render(&end, true, hidden, &display, &mut output)
                        .unwrap();
                    assert_eq!(String::from_utf8(output).unwrap(), format!("{replay}\n"));
                }
            }
        }
    }
}

#[cfg(test)]
mod renderer_text_tests {
    use super::{StreamText, renderer_text};
    use crate::interactive::markdown::Markdown;

    #[test]
    fn a_long_unfinished_table_waits_for_its_end_outside_the_viewport() {
        let markdown = Markdown::with_styles(false);
        let mut table = "| No | Animal |\n|----|--------|\n".to_owned();
        for n in 1..=200 {
            table.push_str(&format!("| {n} | ox |\n"));
        }
        let mut stream = StreamText { source: format!("Here:\n\n{table}"), ..Default::default() };
        let mut out = Vec::new();
        stream.paint(&markdown, &mut out, true).unwrap();
        let shown = String::from_utf8(std::mem::take(&mut out)).unwrap();
        assert!(shown.contains("Writing a table, 200 rows so far") && !shown.contains("ox"), "{shown}");
        assert!(!shown.ends_with('\n'), "an ended line is printed and stays above the table: {shown:?}");
        stream.paint(&markdown, &mut out, false).unwrap();
        let shown = String::from_utf8(out).unwrap();
        assert!(shown.contains("No") && shown.contains("200") && !shown.contains("Writing a table"), "{shown}");
        // A table in prose is left alone.
        assert_eq!(super::trailing_table("a | b is a choice", true), None);
        // A new row without its first `|` is still the table; text after it is shown at once.
        let rows = format!("No | Animal\n---|---\n{}", "1 | ox\n".repeat(200));
        for (end, held) in [("20", true), ("", true), ("20\n", false), ("\nSo", false)] {
            let mut stream = StreamText { source: format!("{rows}{end}"), ..Default::default() };
            let mut out = Vec::new();
            stream.paint(&markdown, &mut out, true).unwrap();
            let shown = String::from_utf8(out).unwrap();
            assert_eq!((shown.contains("Writing a table"), shown.contains("ox")), (held, !held), "{end:?}: {shown}");
        }
        assert_eq!(super::trailing_table("| not a table\nsome text", true), None);
        // Text right under the table shows while its line is written, and once.
        let mut stream = StreamText { source: table.clone(), ..Default::default() };
        let mut out = Vec::new();
        for words in ["Oxen are", " strong", " and patient."] {
            stream.source.push_str(words);
            stream.paint(&markdown, &mut out, true).unwrap();
        }
        let shown = String::from_utf8(std::mem::take(&mut out)).unwrap();
        assert!(shown.ends_with("200 rows so far… Oxen are strong and patient.") && !shown.contains('\n'), "{shown:?}");
        stream.source.push('\n');
        stream.paint(&markdown, &mut out, true).unwrap();
        let shown = String::from_utf8(out).unwrap();
        assert!(shown.starts_with("\r\x1b[J") && shown.matches("ox").count() == 200, "{shown}");
    }

    #[test]
    fn streamed_markdown_normalizes_tabs_and_thai_lao_am() {
        let mut stream = StreamText {
            source: "OUT\tA ຳ".to_owned(),
            ..StreamText::default()
        };
        let mut output = Vec::new();
        stream
            .paint(&Markdown::default(), &mut output, false)
            .unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("OUT   A ໍາ"), "{output:?}");
    }

    /// However a reply is cut into pieces, the transcript ends up with the same rows.
    #[test]
    fn streamed_pieces_end_as_the_final_render() {
        use std::sync::atomic::Ordering::Relaxed;
        let text = "End-to-end works: server boots, persists to `JSON`, balances/settlements are correct (Bob owes Ana $15.00), static files serve, **traversal blocked**, no leftover temp files. Let me clean up the smoke-test data dir and now run the reviewer subagent as requested.";
        super::VIEWPORT_ACTIVE.store(true, Relaxed);
        let mut seed = 7usize;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (seed >> 8) % n
        };
        for round in 0..200 {
            let markdown = Markdown::with_styles(true);
            let mut stream = StreamText::default();
            let (mut pending, mut rows) = (Vec::new(), vec![String::new(); 3]);
            let mut drain = |pending: &mut Vec<u8>, all: bool| {
                let rewind = crate::turn_input::apply_progress_rewrites(pending);
                rows.truncate(rows.len() - rewind);
                let end = if all { pending.len() } else { pending.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1) };
                let done: Vec<u8> = pending.drain(..end).collect();
                rows.extend(String::from_utf8(done).unwrap().lines().map(str::to_owned));
                rows.clone()
            };
            let mut at = 0;
            while at < text.len() {
                let next = (at + 1 + random(40)).min(text.len());
                stream.source.push_str(&text[at..next]);
                at = next;
                stream.paint(&markdown, &mut pending, true).unwrap();
                if random(3) == 0 {
                    drain(&mut pending, false);
                }
            }
            stream.paint(&markdown, &mut pending, false).unwrap();
            pending.push(b'\n');
            let rows = drain(&mut pending, true);
            let width = super::super::terminal_width();
            let expected: Vec<String> = markdown.render(text, width, "assistant", false).lines().map(str::to_owned).collect();
            assert_eq!(rows[3..], expected, "round {round}");
        }
        super::VIEWPORT_ACTIVE.store(false, Relaxed);
    }

    /// Outside the viewport, rows that scrolled away or were wrapped by the terminal stay as
    /// they are: a reply streamed while the window is resized still says each word once.
    #[test]
    fn a_reply_longer_than_a_resized_window_is_shown_once() {
        let numbers: String = (1001..1300).map(|n| format!("n{n} ")).collect();
        let code: String = (0..30).map(|n| format!("    line{n} = [a{n}, b{n}]\n")).collect();
        let bars: String = (1..200).map(|n| format!("m{n}. │ ")).collect();
        let table = "| One | Two |\n|---|---|\n| first cell | second cell |\n";
        let text = format!("Now **bold {numbers}** and `code`:\n\n```\n{code}```\n\n{table}\n1. {numbers}\n2. end\n\n{bars}");
        let letters = |text: &str| super::letters(text).iter().map(|letter| letter.0).collect::<String>();
        let mut seed = 7usize;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (seed >> 8) % n
        };
        for round in 0..60 {
            let markdown = Markdown::with_styles(true);
            let mut stream = StreamText::default();
            let (mut pending, mut rows) = (Vec::new(), Vec::new());
            let (mut at, mut width) = (0, 80);
            while at < text.len() {
                at = (at + 1 + random(200)).min(text.len());
                at = (at..).find(|at| text.is_char_boundary(*at)).unwrap();
                if random(4) == 0 {
                    width = [44, 60, 80, 100][random(4)];
                }
                let next = markdown.render(&text[..at], width, "assistant", at < text.len());
                stream.show(next, width, Some(5), &mut pending).unwrap();
                let rewind = crate::turn_input::apply_progress_rewrites(&mut pending);
                assert!(rewind <= 5, "round {round}: {rewind} rows up");
                rows.truncate(rows.len() - rewind);
                let end = pending.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
                let done: Vec<u8> = pending.drain(..end).collect();
                rows.extend(String::from_utf8(done).unwrap().lines().map(str::to_owned));
            }
            rows.push(String::from_utf8(pending).unwrap());
            let shown = letters(&rows.join("\n"));
            for n in 1001..1300 {
                assert_eq!(shown.matches(&format!("n{n}")).count(), 2, "round {round}: n{n} in {shown}");
            }
            for n in 1..200 {
                assert_eq!(shown.matches(&format!("m{n}.")).count(), 1, "round {round}: m{n} in {shown}");
            }
            for n in 0..30 {
                assert_eq!(shown.matches(&format!("line{n}=[a{n},b{n}]")).count(), 1, "round {round}: line {n} in {shown}");
            }
            assert_eq!(shown.matches("secondcell").count(), 1, "round {round}: {shown}");
        }
    }

    #[test]
    fn a_new_layout_goes_on_after_the_words_already_shown() {
        let on = |before: &str, next: &str| super::rest_of(next, super::after_words(before, next));
        assert_eq!(on(" one two\n three\n", " one two three four\n five"), " four\n five");
        assert_eq!(on(" one\n\n", " one\n\n two"), " two");
        // A finished formula further up is shorter than what was shown.
        let long = "the quick brown fox jumps over the lazy dog";
        assert_eq!(on(&format!(" \\frac{{a}}{{b}} {long}\n"), &format!(" a/b {long} again")), " again");
        // Nothing to hold on to: rather say it again than lose it.
        assert_eq!(on(" \\sum x\n", " total of x"), " total of x");
        // Styles go on, and a table row is shown whole.
        assert_eq!(on(" \x1b[1mbig\n", " \x1b[1mbig words\x1b[22m"), " \x1b[1mwords\x1b[22m");
        assert_eq!(on("┌─────┐\n│ one │\n", "┌─────────┐\n│ one two │\n"), "│ one two │\n");
        // The same character in text is neither a table nor lost.
        assert_eq!(on(" alpha beta\n", " alpha beta gamma │ delta"), " gamma │ delta");
        assert_eq!(on(" alpha\n", " alpha │ beta"), " │ beta");
        assert_eq!(on(" alpha │\n", " alpha │ beta"), " beta");
        assert_eq!(on(" │ alpha\n", " │ alpha │ beta │"), " │ │ beta │");
    }

    /// A width change re-wraps rows already shown. In the viewport every changed row
    /// must be rewritten, even when there are more of them than terminal rows.
    #[test]
    fn viewport_rewrite_is_not_capped_at_the_terminal_height() {
        use std::sync::atomic::Ordering::Relaxed;
        let rows = super::super::terminal_dimensions().1 + 20;
        let paint = |viewport| {
            super::VIEWPORT_ACTIVE.store(viewport, Relaxed);
            let mut stream = StreamText {
                // One-cell lines cannot wrap at any width.
                source: vec!["a"; rows].join("\n\n"),
                displayed: "z\n".repeat(rows),
                ..StreamText::default()
            };
            let mut output = Vec::new();
            stream
                .paint(&Markdown::default(), &mut output, false)
                .unwrap();
            super::VIEWPORT_ACTIVE.store(false, Relaxed);
            String::from_utf8(output).unwrap()
        };
        let up = format!("\x1b[{rows}A");
        assert!(paint(true).contains(&up));
        assert!(!paint(false).contains(&up));
    }

    #[test]
    fn preserves_complete_terminal_sequences_and_strips_other_controls() {
        assert_eq!(
            renderer_text("\x1b[31mred\x1b[0m\x07"),
            "\x1b[31mred\x1b[0m"
        );
        let osc = "\x1b]8;;https://example.test/a\tb\x07LINK\x1b]8;;\x07";
        assert_eq!(renderer_text(osc), osc);
        let apc = "\x1b_payload\tdata\x1b\\APC";
        assert_eq!(renderer_text(apc), apc);
        assert_eq!(renderer_text("a\x1b]52;c;QQ==\x07b\x1b]0;title\x07c\x1b[2Jd\x1b[1;1He"), "abcde");
        // An incomplete ESC introducer is dropped like any other control.
        assert_eq!(renderer_text("a\x1b_rest"), "a_rest");
    }

    #[test]
    fn a_sequence_hidden_inside_another_is_not_passed_on() {
        for hidden in ["\x1b]0;pwned\x07", "\x1b]52;c;QQ==\x07", "\x1b[2J"] {
            for text in [format!("\x1b[{hidden}m"), format!("\x1b]8;;{hidden}\x1b\\")] {
                let shown = renderer_text(&text);
                assert!(!shown.contains(hidden), "{text:?} -> {shown:?}");
            }
        }
    }

    #[test]
    fn a_failed_subagent_card_shows_no_escapes_from_the_provider() {
        let details = json::object! {
            status:"failed",
            error:r#"500: {"error":{"message":"boom \u001b]0;PWNED\u0007\u001b[2J end"}}"#,
        };
        for expanded in [false, true] {
            let card = super::render_subagent_card(&details, expanded, r#"{"x":1}"#, true, 100);
            assert!(!card.contains("\x1b]0;") && !card.contains("\x1b[2J"), "{card:?}");
        }
    }

    #[test]
    fn denied_and_grouped_cards_show_no_text_meant_for_the_model() {
        let plain = |s: String| crate::interactive::strip_ansi_and_controls(&s, true);
        let denied = plain(super::render_subagent_card(
            &json::Null,
            true,
            "The user denied this `subagent` call, so it did not run. Do not retry it.",
            false,
            100,
        ));
        assert!(denied.contains("You denied this, so it did not run."), "{denied}");
        assert!(!denied.contains("Do not retry") && !denied.contains("0.0s"), "{denied}");
        let group = json::object! {handle:"Parallel tasks", role:"1/2 completed", elapsedMs:12024, runs:[
            {agent:"worker", name:"sa-1", subagentId:"sa-1", status:"completed", elapsedMs:6274, modelId:"m/x", preview:"alpha\nmore"},
            {agent:"worker", name:"sa-2", subagentId:"sa-2", status:"failed", elapsedMs:0, error:"boom"},
        ]};
        let card = plain(super::render_subagent_card(&group, false, "Parallel tasks - sa-1 (worker", false, 100));
        assert!(card.contains("✓ Agent 1 · 0:06 · alpha") && card.contains("✗ Agent 2 · boom"), "{card}");
        assert!(!card.contains("sa-1") && !card.contains("m/x") && !card.contains(" ms"), "{card}");
    }

    #[test]
    fn subagent_card_has_exact_box_geometry_and_persists_in_saved_replay() {
        let details = json::object! {
            kind: "subagent",
            handle: "alpha",
            role: "Code Auditor",
            depth: 1,
            elapsedMs: 2400,
            status: "completed",
            task: "Audit \x1b[31mred\x1b[0m output",
            messagesCount: 1,
            usage: { totalTokens: 1500 },
            toolCalls: [{ name: "read", summary: "src/main.rs", status: "ok" }],
        };
        let result_text = "[Subagent alpha (Code Auditor, depth 1/3, completed · 2.4s · 1500 tokens)]\n\x1b[31mMALICIOUS\x1b[0m \u{009B}31mC1\u{009B}0m clean line";
        for expanded in [false, true] {
            for w in [40usize, 56, 80, 120] {
                let card = super::render_subagent_card(&details, false, result_text, expanded, w);
                let expected_w = 1 + w.saturating_sub(2).max(36);
                assert!(!card.contains("[31m"), "CSI debris leaked at w={w}");
                assert!(!card.contains("31m"), "C1 CSI debris leaked at w={w}");
                if !expanded {
                    assert!(card.contains("MALICIOUS C1"), "collapsed card should show answer snippet, not [Subagent ...] header: {card:?}");
                    assert!(!card.contains("[Subagent "), "collapsed card must not repeat [Subagent ...] header: {card:?}");
                }
                for (i, line) in card.lines().enumerate() {
                    assert!(line.starts_with(' '), "line {i} missing 1-cell left margin at w={w}: {line:?}");
                    let vis = crate::width::visible_width(line);
                    assert_eq!(vis, expected_w, "line {i} width mismatch at w={w} exp={expanded}: {line:?}");
                }
            }
        }

        // Saved transcript replay renders the rounded Kimi card, not raw JSON.
        let tool_result_msg = json::object! {
            role: "toolResult",
            toolName: "subagent",
            toolCallId: "tc-1",
            isError: false,
            content: [{ "type": "text", text: result_text }],
            details: details,
        };
        let (_, replayed) = super::saved(
            &tool_result_msg,
            false,
            &super::Display::default(),
            &json::JsonValue::Null,
            &Markdown::default(),
            &super::Images::default(),
            true,
            None,
        )
        .expect("saved replay for subagent toolResult");
        assert!(replayed.contains('╭') && replayed.contains('╰'), "{replayed:?}");
        assert!(replayed.contains("alpha"), "{replayed:?}");
        // The panel's words: its name for the agent, its clock and its command.
        assert!(replayed.contains("alpha · 0:02") && replayed.contains("/panel"), "{replayed:?}");
        assert!(!replayed.contains("[31m"), "{replayed:?}");
    }

    #[test]
    fn wait_subagent_and_bus_tools_render_clean_kimi_output_instead_of_raw_json() {
        let call = super::render_bus_tool_call(
            "wait_subagent",
            &json::object! { "timeout_secs": 120 },
            100,
        )
        .expect("wait_subagent call header");
        assert!(call.contains("Wait"), "{call:?}");
        assert!(!call.contains("timeout_secs"), "must not dump raw JSON args: {call:?}");

        let details = json::object! {
            "subagents": [
                {
                    "kind": "subagent",
                    "subagentId": "sa-1",
                    "handle": "snake-game",
                    "role": "Snake Game Builder",
                    "depth": 1,
                    "status": "completed",
                    "elapsedMs": 86736,
                    "usage": { "totalTokens": 23818 },
                    "toolCalls": [
                        { "name": "write", "summary": "/Users/dennison/develop/pi-port/snake.html", "status": "ok" }
                    ],
                    "output": "Created `/Users/dennison/develop/pi-port/snake.html`. Polished responsive Snake."
                },
                {
                    "kind": "subagent",
                    "subagentId": "sa-2",
                    "handle": "memory-game",
                    "role": "Memory Game Builder",
                    "depth": 1,
                    "status": "completed",
                    "elapsedMs": 72973,
                    "usage": { "totalTokens": 82351 },
                    "toolCalls": [
                        { "name": "write", "summary": "/Users/dennison/develop/pi-port/memory.html", "status": "ok" }
                    ],
                    "output": "Created `/Users/dennison/develop/pi-port/memory.html`. Accessible memory game."
                }
            ]
        };
        let rendered = super::render_bus_tool_result(
            "wait_subagent",
            &details,
            false,
            "",
            false,
            100,
        )
        .expect("wait_subagent result");
        assert!(rendered.contains("2 finished"), "{rendered:?}");
        assert!(rendered.contains("1 · snake-game · 1:26"), "{rendered:?}");
        assert!(rendered.contains("2 · memory-game · 1:12"), "{rendered:?}");
        assert!(rendered.contains("write snake.html"), "{rendered:?}");
        assert!(rendered.contains('╭') && rendered.contains('╰'), "{rendered:?}");
        assert!(!rendered.contains("{\"subagents\""), "must never dump raw JSON: {rendered:?}");

        let msg_call = super::render_bus_tool_call(
            "send_message",
            &json::object! { "to": "researcher-1", "message": "Share findings" },
            100,
        )
        .expect("send_message call");
        assert!(msg_call.contains("Message → researcher-1"), "{msg_call:?}");
        assert!(!msg_call.contains("{\"to\""), "{msg_call:?}");

        let msg_res = super::render_bus_tool_result(
            "send_message",
            &json::object! { "delivered": true, "to": "researcher-1" },
            false,
            "",
            false,
            100,
        )
        .expect("send_message result");
        assert!(msg_res.contains("Delivered to researcher-1"), "{msg_res:?}");

        // User prompts carry distinct chevron + theme userMessageBg band, unlike assistant text.
        let md = super::super::markdown::Markdown::with_styles(true);
        let user_out = md.render("hello world", 80, "user", false);
        let asst_out = md.render("hello world", 80, "assistant", false);
        assert!(user_out.contains('❯'), "user turn must display ❯ chevron: {user_out:?}");
        assert!(!asst_out.contains('❯'), "assistant turn must not display ❯ chevron: {asst_out:?}");
    }

    #[test]
    fn tool_results_handle_empty_grep_bash_exit_code_expanded_indent_and_image_read() {
        // P1-5: grep with "No matches found" shows ○ no matches, not "✓ 1 item".
        let grep_empty = super::render_bus_tool_result(
            "grep",
            &json::JsonValue::Null,
            false,
            "No matches found",
            false,
            80,
        )
        .expect("grep empty");
        assert!(grep_empty.contains("○") && grep_empty.contains("no matches"), "{grep_empty:?}");
        assert!(!grep_empty.contains("1 item"), "{grep_empty:?}");

        // P1-5: bash error pulls exit code onto line 1 even with many output lines.
        let bash_err = super::render_bus_tool_result(
            "bash",
            &json::JsonValue::Null,
            true,
            "line 1\nline 2\nline 3\nline 4\nline 5\n\nCommand exited with code 3",
            false,
            80,
        )
        .expect("bash error");
        let first_line = bash_err.lines().next().unwrap_or("");
        assert!(first_line.contains("✗") && first_line.contains("exit 3"), "{bash_err:?}");

        // P0-7: expanded read/bash keep 3-space header + 5-space body indentation.
        let read_exp = super::render_bus_tool_result(
            "read",
            &json::JsonValue::Null,
            false,
            "alpha\nbeta",
            true,
            80,
        )
        .expect("read expanded");
        let exp_lines: Vec<&str> = read_exp.lines().collect();
        assert!(exp_lines[0].starts_with("   "), "{exp_lines:?}");
        assert!(exp_lines[1].starts_with("     "), "{exp_lines:?}");
        assert!(exp_lines[2].starts_with("     "), "{exp_lines:?}");

        // P0-6: image read formats cleanly at col 3 instead of col-0 raw fallback.
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        let img_res = json::object! {
            content: [
                { "type": "text", "text": "Read image file [image/png]" },
                { "type": "image", "mimeType": "image/png", "data": png_b64 }
            ]
        };
        let rendered_img = super::render_image_read_result(
            &img_res,
            Some("tc-img-1"),
            false,
            Some("pixel.png"),
            &super::Images::default(),
            true,
            80,
        );
        assert!(rendered_img.starts_with("   "), "{rendered_img:?}");
        assert!(rendered_img.contains("pixel.png · image/png · 1×1"), "{rendered_img:?}");
        assert!(!rendered_img.contains("[Image:"), "{rendered_img:?}");
    }

    #[test]
    fn response_stats_line_formats_tps_duration_and_finish_time_only_for_final_replies() {
        let md = super::super::markdown::Markdown::with_styles(false);
        let msg = json::object! {
            role: "assistant",
            stopReason: "stop",
            durationMs: 2500,
            finishedAt: 1_795_986_000_000u64,
            usage: { output: 125 }
        };
        let rendered = super::response_stats_line_for_width(&msg, &md, 80).expect("stats line");
        assert!(rendered.contains("✓ 2.5s"), "{rendered:?}");
        assert!(rendered.contains("50.0 tok/s"), "{rendered:?}");
        assert!(rendered.contains("2.5s"), "{rendered:?}");
        assert!(rendered.contains("2026-11-29"), "{rendered:?}");

        // Truncated `length` replies never display a `✓` completion check.
        let mut trunc = msg.clone();
        trunc["stopReason"] = "length".into();
        let trunc_rendered = super::response_stats_line_for_width(&trunc, &md, 80).expect("trunc stats");
        assert!(!trunc_rendered.contains('✓'), "{trunc_rendered:?}");
        assert!(trunc_rendered.contains("2.5s"), "{trunc_rendered:?}");

        // Intent-first bash description keeps both description and `$ command` on line 1
        // so collapsed rows and one-line headers always show what executed.
        let bash_hdr = super::render_bus_tool_call(
            "bash",
            &json::object! { command: "pytest -q", description: "Run unit tests" },
            80,
        )
        .expect("bash header");
        let plain_hdr = super::super::strip_ansi_and_controls(&bash_hdr, false);
        assert_eq!(plain_hdr.lines().count(), 1, "{plain_hdr:?}");
        assert!(plain_hdr.contains("● Bash Run unit tests · $ pytest -q"), "{plain_hdr:?}");

        // Ultra-narrow splits (< 30 cols) omit the stats line so it never wraps over reply text.
        assert!(super::response_stats_line_for_width(&msg, &md, 13).is_none());

        // Intermediate toolUse turn and legacy messages without timing stay silent.
        let tool_turn = json::object! {
            role: "assistant",
            stopReason: "toolUse",
            durationMs: 500,
            finishedAt: 1_795_986_000_000u64,
            usage: { output: 20 }
        };
        assert!(super::response_stats_line(&tool_turn, &md).is_none());

        let legacy = json::object! {
            role: "assistant",
            stopReason: "stop",
            timestamp: 1_795_986_000_000u64,
            usage: { output: 20 }
        };
        assert!(super::response_stats_line(&legacy, &md).is_none());

        // Extreme numeric edge cases and widths must never panic or overflow.
        for &(dur, out_tok, ts) in &[
            (0u64, 0u64, 0u64),
            (0, 500, 1_795_986_000_000),
            (1, u64::MAX, u64::MAX),
            (u64::MAX, 100, u64::MAX),
        ] {
            let extreme = json::object! {
                role: "assistant",
                stopReason: "stop",
                durationMs: dur,
                finishedAt: ts,
                usage: { output: out_tok }
            };
            assert!(super::response_stats_line_for_width(&extreme, &md, 0).is_none());
            assert!(super::response_stats_line_for_width(&extreme, &md, 29).is_none());
            let line = super::response_stats_line_for_width(&extreme, &md, 80).expect("line");
            assert!(!line.is_empty());
        }
    }

    #[test]
    fn a_failed_reply_in_a_list_is_a_sentence() {
        let raw = r#"401 {"type":"error","error":{"type":"authentication_error"}}"#;
        assert_eq!(super::error_summary(raw, "anthropic"), "Anthropic refused your key. Change it in /provider.");
        assert_eq!(super::error_summary("curl: (7) Failed to connect", "groq"), "Could not reach Groq.");
        assert_eq!(super::error_summary("boom", ""), "Error: boom");
    }

    #[test]
    fn a_model_without_tools_is_named_and_points_to_model() {
        use json::object;
        let raw = "404: {\"message\":\"No endpoints found that support tool use. Try disabling \\\"read\\\".\",\"code\":404}";
        let message = object! {provider:"openrouter",model:"perplexity/sonar",errorMessage:raw};
        assert_eq!(
            super::plain_saved_error(&message, None).unwrap(),
            "perplexity/sonar cannot use tools, which Typo needs. Choose another model with /model."
        );
        assert!(super::no_tools("400: registry.ollama.ai/library/x does not support tools", "x").is_some());
        assert!(super::no_tools("404: model not found", "x").is_none());
    }

    #[test]
    fn humanize_error_detail_strips_raw_json_and_keeps_status_and_hints() {
        let freepi_403 = r#"403: {"message":"This model needs premium credits. Get premium credits with /buy-credits.","code":"model_requires_credits","type":"free_pi_error"}"#;
        assert_eq!(
            super::humanize_error_detail(freepi_403),
            "403: This model needs premium credits. Get premium credits with /buy-credits."
        );

        let nested_503 = r#"503: {"error":{"message":"Service temporarily unavailable","code":503}}"#;
        assert_eq!(
            super::humanize_error_detail(nested_503),
            "503: Service temporarily unavailable"
        );

        let with_hint = "401: {\"message\":\"invalid or expired token\",\"type\":\"free_pi_error\"}\nRun /login to reconnect to FreePi.";
        assert_eq!(
            super::humanize_error_detail(with_hint),
            "401: invalid or expired token\nRun /login to reconnect to FreePi."
        );

        let bare_json = r#"{"error":{"message":"Invalid API key"}}"#;
        assert_eq!(super::humanize_error_detail(bare_json), "Invalid API key");

        let plain = "Connection timed out";
        assert_eq!(super::humanize_error_detail(plain), "Connection timed out");
    }
}

#[cfg(test)]
mod saved_blocks_tests {
    use super::{Block, plain_error, plain_saved_error, retry_reason, saved_blocks};

    #[test]
    fn a_saved_failure_names_the_provider_that_was_asked() {
        let message = json::object! {provider:"groq",errorMessage:"curl: (7) Failed to connect"};
        assert_eq!(
            plain_saved_error(&message, None).unwrap(),
            "Could not reach Groq. Check its address in /provider."
        );
        let current = ("Groq".to_owned(), "http://127.0.0.1:9999/v1".to_owned());
        assert_eq!(
            plain_saved_error(&message, Some(&current)).unwrap(),
            "Could not reach Groq (127.0.0.1:9999). Start it, or change its address in /provider."
        );
    }

    #[test]
    fn a_credential_failure_is_not_called_a_network_failure() {
        let cloud = ("Amazon Bedrock".to_owned(), "https://bedrock-runtime.us-east-1.amazonaws.com".to_owned());
        for raw in [
            "Could not resolve AWS credentials. Configure an AWS profile or access keys, or install AWS CLI v2 for the credential provider chain.",
            "Could not resolve Vertex credentials with gcloud: Provider credential command failed",
            "Provider credential command timed out",
        ] {
            assert_eq!(plain_error(raw, Some(&cloud)), None, "{raw}");
        }
    }

    #[test]
    fn a_failed_request_says_what_happened_and_what_to_do() {
        let local = ("Acme".to_owned(), "http://127.0.0.1:9999/v1".to_owned());
        let groq = ("Groq".to_owned(), "https://api.groq.com/openai/v1".to_owned());
        assert_eq!(
            plain_error("curl: (7) Failed to connect to 127.0.0.1 port 9999", Some(&local)).unwrap(),
            "Could not reach Acme (127.0.0.1:9999). Start it, or change its address in /provider."
        );
        assert_eq!(
            plain_error("curl: (6) Could not resolve host: api.groq.com", Some(&groq)).unwrap(),
            "Could not reach Groq (api.groq.com). Check your connection, or change its address in /provider."
        );
        assert_eq!(
            plain_error("401: {\"error\":\"bad key\"}", Some(&groq)).unwrap(),
            "Groq refused your key. Change it in /provider."
        );
        assert_eq!(
            plain_error("401: {}\nThe API key looks like a variable name. Did you mean $GROQ_API_KEY?", Some(&groq)).unwrap(),
            "Groq refused your key. Change it in /provider. The API key looks like a variable name. Did you mean $GROQ_API_KEY?"
        );
        assert_eq!(
            plain_error("404: model `x` does not exist", Some(&groq)).unwrap(),
            "This model is not available from Groq. Choose another with /model."
        );
        assert_eq!(
            plain_error("Stream ended without finish_reason", Some(&local)).unwrap(),
            "Acme stopped before finishing its reply. Try again, or choose another model with /model."
        );
        assert_eq!(retry_reason("Stream ended without finish_reason", Some(&local)), "Acme sent an incomplete reply");
        assert_eq!(plain_error("400: boom", Some(&groq)), None);
        let refused = json::object! {role:"assistant",provider:"openai",stopReason:"error",errorMessage:"curl: (7) refused"};
        assert_eq!(
            super::message_status(&refused, Some(&local), true).unwrap().replace('\n', " "),
            "Could not reach OpenAI. Check its address in /provider. Press ↑ to send your message again."
        );
        assert_eq!(
            super::how_to_resend("Could not reach FreePi (freepi.ai). Check your connection, then try again.".into()),
            "Could not reach FreePi (freepi.ai). Check your connection, then press ↑ to send your message again."
        );
        assert!(super::retried(&refused, Some(&refused)));
        assert!(!super::retried(&refused, Some(&json::object! {role:"user"})));
        assert!(!super::retried(&refused, None));
        assert_eq!(plain_error("401: expired", None), None);
        assert_eq!(retry_reason("curl: (7) refused", Some(&local)), "Could not reach Acme");
        // With something else in the box, ↑ would only move the cursor.
        assert!(!super::message_status(&refused, Some(&local), false).unwrap().contains('↑'));
    }

    #[test]
    fn a_failing_server_is_one_plain_sentence() {
        let acme = ("Acme".to_owned(), "http://127.0.0.1:9999/v1".to_owned());
        let said = |raw: &str| plain_error(raw, Some(&acme)).unwrap();
        for raw in ["502 <!DOCTYPE html>\n<html><body>nginx</body></html>", "OpenAI API error (502): <html>\n</html>"] {
            assert_eq!(said(raw), "Acme answered 502 Bad Gateway. Try again in a moment, or choose another model with /model.");
        }
        assert_eq!(said("500: {\"message\":\"out of memory\"}"), "Acme answered 500 Internal Server Error (out of memory). Try again in a moment, or choose another model with /model.");
        assert_eq!(said("404 <html></html>"), "Acme answered 404 Not Found with a web page instead of a reply. Check its address in /provider.");
        assert_eq!(said("429: slow\nThe server asked to wait 3600 seconds, longer than Typo waits."), "Acme is limiting your requests and asks you to wait 1 hour. Try again then, or choose another model with /model.");
        for raw in ["HTTP provider idle timeout after 300000ms", "HTTP response headers timed out after 300000ms"] {
            assert_eq!(said(raw), "Acme sent nothing for 5 minutes. Try again, or choose another model with /model.");
            assert_eq!(retry_reason(raw, Some(&acme)), "Acme sent nothing");
        }
        // The session file's path comes before the reason.
        let dir = std::env::temp_dir().join(format!("typo-locked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("s.jsonl");
        std::fs::write(&file, "").unwrap();
        let mut locked = std::fs::metadata(&file).unwrap().permissions();
        locked.set_readonly(true);
        std::fs::set_permissions(&file, locked).unwrap();
        let raw = format!("{}: Permission denied (os error 13)", file.display());
        assert!(super::session_save_error(&raw, &file).unwrap().starts_with("Could not save this session to "));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_saved_message_reports_the_blocks_that_border_its_neighbours() {
        let message = json::object! {role:"assistant",content:[
            {"type":"thinking",thinking:"hm"},
            {"type":"text",text:"  "},
            {"type":"toolCall",id:"1",name:"bash"},
        ]};
        assert_eq!(saved_blocks(&message, false), Some((Block::Thinking, Block::Tool)));
        assert_eq!(saved_blocks(&message, true), Some((Block::Tool, Block::Tool)));
        assert_eq!(saved_blocks(&json::object! {role:"assistant",content:[]}, false), None);
        assert_eq!(
            saved_blocks(&json::object! {role:"toolResult"}, false),
            Some((Block::Tool, Block::Tool))
        );
    }
}

#[cfg(test)]
mod background_header_tests {
    #[test]
    fn a_background_command_says_that_more_lines_run() {
        let header = super::generic_header(&"background_shell".into(), &json::object! {action: "start", command: "echo ok\nrm -rf x"});
        assert!(header.contains("echo ok … +1 line"), "{header}");
        let header = super::generic_header(&"background_shell".into(), &json::object! {action: "start", command: "echo \u{202e}ko"});
        assert!(!header.contains('\u{202e}'), "{header:?}");
    }
}
