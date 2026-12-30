//! Manual transcript compaction. Summary prompts are from MIT-licensed Pi 1.0.
use crate::{
    Error, connection::Connection, context, events::Events, provider, session::Session,
    session_message, stream::Stream,
};
use json::{JsonValue as Value, object};
use std::collections::BTreeSet;

pub(crate) const MANUAL_PROMPT_BLOCKED: &str = "Cannot submit a prompt while compaction is in progress. Wait for compaction to finish and retry.";

#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub from_extension: bool,
    pub cancelled_by_extension: bool,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(f)
    }
}
impl std::error::Error for Failure {}
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self { message: error.to_string(), from_extension: false, cancelled_by_extension: false }
    }
}
impl Failure {
    pub fn aborted(&self, cancel: &provider::Cancellation) -> bool {
        cancel.aborted() || self.cancelled_by_extension
    }
    pub fn event(&self, reason: &str, aborted: bool, will_retry: bool) -> Value {
        let mut event = object! {"type":"session_compact_failed",reason:reason,aborted:aborted,willRetry:will_retry,fromExtension:self.from_extension};
        if !aborted {
            let prefix = match reason {
                "overflow" => "Context overflow recovery failed",
                "threshold" => "Auto-compaction failed",
                _ => "Compaction failed",
            };
            event["errorMessage"] = format!("{prefix}: {}", self.message).into();
        }
        event
    }
}
pub struct Settings {
    pub compaction: Value,
    pub context_budget: Value,
}

impl Settings {
    pub fn new(compaction: Value, context_budget: Value) -> Self {
        Self {
            compaction,
            context_budget,
        }
    }

    #[cfg(test)]
    pub fn from_compaction(compaction: Value) -> Self {
        Self {
            compaction,
            context_budget: Value::Null,
        }
    }

    pub fn resolve_policy(
        &self,
        connection: &Connection,
    ) -> Result<crate::context_budget::ResolvedPolicy, Error> {
        let model = format!("{}/{}", connection.provider, connection.model);
        crate::context_budget::resolve(
            &self.context_budget,
            &self.compaction,
            &model,
            &connection.descriptor,
        )
    }

    pub fn tokens(&self, field: &str, connection: &Connection) -> Result<u64, Error> {
        let policy = self.resolve_policy(connection)?;
        Ok(if field == "reserveTokens" {
            policy.reserve_tokens
        } else {
            policy.keep_recent_tokens
        })
    }

    fn model_tokens(&self, field: &str, model: &str, descriptor: &Value) -> Result<u64, Error> {
        let policy = crate::context_budget::resolve(
            &self.context_budget,
            &self.compaction,
            model,
            descriptor,
        )?;
        Ok(if field == "reserveTokens" {
            policy.reserve_tokens
        } else {
            policy.keep_recent_tokens
        })
    }
}

type Row<'a> = (&'a Value, Value);

fn summarize(
    connection: &Connection,
    prompt: String,
    limit: u64,
    cancel: &provider::Cancellation,
    route: &impl Fn(&Connection, &Value) -> Result<Connection, Error>,
    label: &str,
    mut retry: Option<&mut SummaryRetry>,
) -> Result<(String, Value), Error> {
    let system_text = include_str!("../assets/compaction/system.txt").trim_end();
    let limit = limit.max(1).min(
        connection.descriptor["maxTokens"]
            .as_u64()
            .unwrap_or(16384)
            .max(1),
    );
    let context_window = connection.descriptor["contextWindow"].as_u64().unwrap_or(0);
    let fitted_prompt =
        crate::context_budget::fit_summarization_prompt(system_text, prompt, limit, context_window);
    let messages = json::array![
        object! {role:"system",content:system_text},
        object! {role:"user",content:fitted_prompt.as_str()}
    ];
    let connection = route(connection, &messages)?;
    let mut stream = Stream::default();
    let mut events = Events::new(false);
    events.cancel = cancel.clone();
    let limit = limit.min(
        connection.descriptor["maxTokens"]
            .as_u64()
            .unwrap_or(16384)
            .max(1),
    );
    let options = provider::RequestOptions {
        observer: None,
        message_start: None,
        output_limit: limit,
        block_images: true,
        cache_retention: Some("none"),
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    };
    let mut attempt = 0;
    let (reply, reason) = loop {
        let error = match provider::complete(
            &connection,
            &messages,
            &Value::new_array(),
            &options,
            &mut stream,
            &mut events,
        ) {
            Ok(done) => {
                if attempt > 0
                    && let Some(retry) = retry.as_deref_mut()
                {
                    (retry.notify)(object! {"type":"summarization_retry_finished"});
                }
                break done;
            }
            Err(error) => error.to_string(),
        };
        let Some(retry) = retry.as_deref_mut() else {
            return Err(error.into());
        };
        let error = retry.policy.with_wait(error, stream.retry_after_ms);
        let timp_unknown = stream.timp_unknown;
        let delay = (!cancel.aborted())
            .then(|| retry.policy.delay(attempt, &error))
            .flatten();
        let proceed = delay.is_some_and(|delay| {
            attempt += 1;
            cancel.begin_retry();
            (retry.notify)(
                object! {"type":"summarization_retry_scheduled",attempt:attempt,
                maxAttempts:retry.policy.max,delayMs:delay,errorMessage:error.as_str()},
            );
            cancel.wait_for_retry(delay)
        });
        if !proceed {
            if attempt > 0 {
                (retry.notify)(object! {"type":"summarization_retry_finished"});
            }
            return Err(format!("{label} failed: {error}").into());
        }
        let mut started = retry.source.clone();
        started["type"] = "summarization_retry_attempt_start".into();
        (retry.notify)(started);
        stream = Stream::default();
        stream.timp_unknown = timp_unknown;
    };
    if reason == "length" {
        return Err(format!(
            "{label} failed: generation hit the token cap and the summary is incomplete"
        )
        .into());
    }
    if !reply["tool_calls"].is_empty() {
        return Err(format!("{label} attempted to call a tool").into());
    }
    if !matches!(reason.as_str(), "stop" | "end") {
        return Err(format!("{label} failed: {reason}").into());
    }
    // Pi accepts a successful summary reply that carries no text.
    let text = reply["content"].as_str().unwrap_or("");
    let mut msg =
        object! {usage:session_message::normalized_usage(&Value::Null,&connection.descriptor)};
    stream.finish_message(&mut msg, &connection.descriptor);
    Ok((text.into(), msg["usage"].clone()))
}

const FREEPI_RECOVERY_MAX_TOKENS: u64 = 6_553;
const FREEPI_RECOVERY_MAX_CHUNKS: usize = 3;
const FREEPI_BRIEF_INSTRUCTIONS: &str = "Write the shortest accurate summary that preserves the active request, decisions, current state, blockers, and file changes. Omit minor details and long quotes.";

#[derive(Clone, Copy)]
enum SummaryKind {
    History,
    TurnPrefix,
}

fn freepi_recovery_eligible(provider: &str, reason: &str, error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    if !crate::freepi::is_freepi_provider(provider)
        || !matches!(reason, "threshold" | "overflow")
        || lower.contains("cancel")
        || lower.contains("abort")
    {
        return false;
    }
    if [
        "unauthorized",
        "forbidden",
        "billing",
        "credit",
        "quota",
        "policy",
        "permission",
        "user denied",
        "user declined",
        "not approved",
        "secret",
        "privacy",
        "credential",
        "shield",
    ]
    .iter()
    .any(|term| lower.contains(term))
    {
        return false;
    }
    overflow_error(error, provider)
        || lower.contains("token cap")
        || lower.contains("summarization returned an empty summary")
        || lower.contains("summarization attempted to call a tool")
}

fn weighted_chunk_ranges(weights: &[u64], max_chunks: usize) -> Vec<std::ops::Range<usize>> {
    if weights.is_empty() || max_chunks == 0 {
        return Vec::new();
    }
    let count = max_chunks.min(weights.len());
    let total = weights
        .iter()
        .map(|weight| u128::from((*weight).max(1)))
        .sum::<u128>();
    let target = total.div_ceil(count as u128);
    let mut ranges = Vec::with_capacity(count);
    let mut start = 0;
    let mut current = 0u128;
    for (index, weight) in weights.iter().enumerate() {
        current += u128::from((*weight).max(1));
        let remaining_items = weights.len() - index - 1;
        let remaining_chunks = count - ranges.len() - 1;
        if remaining_chunks > 0 && current >= target && remaining_items >= remaining_chunks {
            ranges.push(start..index + 1);
            start = index + 1;
            current = 0;
        }
    }
    if start < weights.len() {
        ranges.push(start..weights.len());
    }
    ranges
}

fn summary_prompt(
    rows: &[Row<'_>],
    kind: SummaryKind,
    previous: Option<&str>,
    instructions: &str,
) -> Result<String, Error> {
    let transcript = conversation(rows)?;
    let mut prompt = match kind {
        SummaryKind::History => {
            let mut prompt = format!("<conversation>\n{transcript}\n</conversation>\n\n");
            if let Some(previous) = previous {
                prompt.push_str(&format!("<previous-summary>\n{previous}\n</previous-summary>\n\nThe messages above are NEW conversation messages to incorporate into the existing summary provided in <previous-summary> tags.\n\n"));
                prompt.push_str(include_str!("../assets/compaction/update.txt").trim_end());
            } else {
                prompt.push_str(include_str!("../assets/compaction/summary.txt").trim_end());
            }
            prompt
        }
        SummaryKind::TurnPrefix => format!(
            "# Conversation\n{transcript}\n\n# Instructions\n{}",
            include_str!("../assets/compaction/prefix.txt").trim_end()
        ),
    };
    if !instructions.is_empty() {
        prompt.push_str("\n\nAdditional focus: ");
        prompt.push_str(instructions);
    }
    Ok(prompt)
}

fn summary_text(message: &Value) -> String {
    let content = &message["content"];
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .members()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn deterministic_checkpoint(rows: &[Row<'_>], previous: Option<&str>) -> String {
    let mut sections = Vec::new();
    if let Some(previous) = previous.map(str::trim).filter(|text| !text.is_empty()) {
        let clipped = previous.chars().take(1_500).collect::<String>();
        sections.push(format!("## Previous summary\n{clipped}"));
    }
    let mut requests = Vec::new();
    for (_, message) in rows.iter().rev() {
        if message["role"] != "user" {
            continue;
        }
        let text = summary_text(message)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            continue;
        }
        let text = text.chars().take(220).collect::<String>();
        requests.push(text);
        if requests.len() == 3 {
            break;
        }
    }
    requests.reverse();
    if !requests.is_empty() {
        sections.push(format!(
            "## Recent requests\n{}",
            requests
                .iter()
                .map(|request| format!("- {request}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    sections.push(format!(
        "## Checkpoint\nThe model could not produce a usable summary. {} earlier messages were dropped to keep the session active.",
        rows.len()
    ));
    sections.join("\n\n")
}

fn summarize_segment(
    connection: &Connection,
    rows: &[Row<'_>],
    kind: SummaryKind,
    previous: Option<&str>,
    instructions: &str,
    limit: u64,
    label: &str,
    reason: &str,
    cancel: &provider::Cancellation,
    route: &impl Fn(&Connection, &Value) -> Result<Connection, Error>,
    retry: &mut Option<SummaryRetry<'_>>,
) -> Result<(String, Value), Error> {
    if cancel.aborted() {
        return Err("Compaction cancelled".into());
    }
    let prompt = summary_prompt(rows, kind, previous, instructions)?;
    let initial = summarize(
        connection,
        prompt.clone(),
        limit,
        cancel,
        route,
        label,
        retry.as_mut(),
    );
    if cancel.aborted() {
        return Err("Compaction cancelled".into());
    }
    let initial_error = match initial {
        Ok((text, usage)) if text.trim().is_empty() => {
            let error = "Summarization returned an empty summary";
            if !freepi_recovery_eligible(&connection.provider, reason, error) {
                return Ok((text, usage));
            }
            error.into()
        }
        Ok(result) => return Ok(result),
        Err(error) => error,
    };
    let initial_message = initial_error.to_string();
    if cancel.aborted() || !freepi_recovery_eligible(&connection.provider, reason, &initial_message)
    {
        return Err(initial_error);
    }

    let tight_limit = (limit.saturating_mul(3) / 4)
        .min(FREEPI_RECOVERY_MAX_TOKENS)
        .max(1);
    let context_overflow = overflow_error(&initial_message, &connection.provider);
    if !context_overflow {
        if cancel.aborted() {
            return Err("Compaction cancelled".into());
        }
        let mut tight_prompt = prompt;
        tight_prompt.push_str("\n\n");
        tight_prompt.push_str(FREEPI_BRIEF_INSTRUCTIONS);
        match summarize(
            connection,
            tight_prompt,
            tight_limit,
            cancel,
            route,
            "Brief summarization",
            retry.as_mut(),
        )
        .and_then(|(text, usage)| {
            if text.trim().is_empty() {
                Err("Summarization returned an empty summary".into())
            } else {
                Ok((text, usage))
            }
        }) {
            Ok(_) if cancel.aborted() => return Err("Compaction cancelled".into()),
            Ok(result) => return Ok(result),
            Err(error) if cancel.aborted() => return Err(error),
            Err(error)
                if !freepi_recovery_eligible(&connection.provider, reason, &error.to_string()) =>
            {
                return Err(error);
            }
            Err(_) => {}
        }
    }

    let weights: Vec<_> = rows
        .iter()
        .map(|(_, message)| context::message_tokens(message))
        .collect();
    let ranges = weighted_chunk_ranges(&weights, FREEPI_RECOVERY_MAX_CHUNKS);
    if ranges.len() < 2 {
        if cancel.aborted() {
            return Err("Compaction cancelled".into());
        }
        return Ok((
            deterministic_checkpoint(rows, previous),
            session_message::normalized_usage(&Value::Null, &connection.descriptor),
        ));
    }

    let mut rolling = previous.map(str::to_owned);
    let mut usage = session_message::normalized_usage(&Value::Null, &connection.descriptor);
    for range in ranges {
        if cancel.aborted() {
            return Err("Compaction cancelled".into());
        }
        let prompt = summary_prompt(
            &rows[range],
            SummaryKind::History,
            rolling.as_deref(),
            instructions,
        )?;
        match summarize(
            connection,
            prompt,
            tight_limit,
            cancel,
            route,
            "Chunked summarization",
            retry.as_mut(),
        )
        .and_then(|(text, part_usage)| {
            if text.trim().is_empty() {
                Err("Summarization returned an empty summary".into())
            } else {
                Ok((text, part_usage))
            }
        }) {
            Ok((text, part_usage)) => {
                if cancel.aborted() {
                    return Err("Compaction cancelled".into());
                }
                rolling = Some(text);
                for field in ["input", "output", "cacheRead", "cacheWrite", "totalTokens"] {
                    usage[field] = usage[field]
                        .as_u64()
                        .unwrap_or(0)
                        .saturating_add(part_usage[field].as_u64().unwrap_or(0))
                        .into();
                }
                crate::timp::add_unknown(&mut usage, &part_usage);
                for field in ["input", "output", "cacheRead", "cacheWrite", "total"] {
                    usage["cost"][field] = (usage["cost"][field].as_f64().unwrap_or(0.0)
                        + part_usage["cost"][field].as_f64().unwrap_or(0.0))
                    .into();
                }
            }
            Err(error) if cancel.aborted() => return Err(error),
            Err(error)
                if !freepi_recovery_eligible(&connection.provider, reason, &error.to_string()) =>
            {
                return Err(error);
            }
            Err(_) => {
                return Ok((deterministic_checkpoint(rows, rolling.as_deref()), usage));
            }
        }
    }
    if cancel.aborted() {
        return Err("Compaction cancelled".into());
    }
    Ok((
        rolling.unwrap_or_else(|| deterministic_checkpoint(rows, previous)),
        usage,
    ))
}

fn conversation(rows: &[Row]) -> Result<String, Error> {
    serialize_conversation(rows.iter().map(|(_, m)| m))
}

pub(crate) fn serialize_conversation<'a>(
    messages: impl Iterator<Item = &'a Value>,
) -> Result<String, Error> {
    let mut parts = Vec::new();
    for message in messages {
        let Some(wire) = session_message::decode(message)? else {
            continue;
        };
        if let Some(reasoning) = wire["reasoning"].as_str() {
            parts.push(format!("[Assistant thinking]: {reasoning}"));
        }
        let label = match wire["role"].as_str() {
            Some("user") => "User",
            Some("assistant") => "Assistant",
            Some("tool") => "Tool result",
            _ => continue,
        };
        let mut text = wire["content"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                wire["content"]
                    .members()
                    .filter_map(|part| part["text"].as_str())
                    .collect()
            });
        if label == "Tool result" && text.encode_utf16().count() > 2000 {
            let count = text.encode_utf16().count() - 2000;
            text = format!(
                "{}\n\n[... {count} more characters truncated]",
                String::from_utf16_lossy(&text.encode_utf16().take(2000).collect::<Vec<_>>())
            );
        }
        if !text.is_empty() {
            parts.push(format!("[{label}]: {text}"));
        }
        let calls: Vec<_> = message["content"]
            .members()
            .filter(|b| b["type"] == "toolCall")
            .map(|b| {
                let args = b["arguments"]
                    .entries()
                    .map(|(k, v)| format!("{k}={}", v.dump()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{}({args})", b["name"])
            })
            .collect();
        if !calls.is_empty() {
            parts.push(format!("[Assistant tool calls]: {}", calls.join("; ")));
        }
    }
    Ok(parts.join("\n\n"))
}

/// The configured retry policy and a receiver for `summarization_retry_*` events.
/// `source` holds the fields that identify the summary in attempt-start events.
pub(crate) struct SummaryRetry<'a> {
    pub policy: &'a crate::retry::Retry,
    pub source: Value,
    pub notify: &'a mut dyn FnMut(Value),
}

/// Turn a successful summary reply into the entry appended to the session.
/// Only the summary, its details and its usage are persisted, as in Pi.
pub(crate) fn branch_summary_entry(value: &Value, from: &Value, from_hook: bool) -> Option<Value> {
    value["summary"].as_str().filter(|s| !s.is_empty())?;
    let mut entry = object! {type:"branch_summary",fromId:from.as_str().unwrap_or("root"),
    summary:value["summary"].clone()};
    for key in ["details", "usage"] {
        if value.has_key(key) {
            entry[key] = value[key].clone();
        }
    }
    entry["fromHook"] = from_hook.into();
    Some(entry)
}

#[cfg(any(unix, windows))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn branch_summary(
    entries: &[&Value],
    connection: &Connection,
    instructions: &str,
    replace: bool,
    reserve: u64,
    cancel: &provider::Cancellation,
    route: impl Fn(&Connection, &Value) -> Result<Connection, Error>,
    retry: SummaryRetry,
) -> Result<Value, Error> {
    let mut rows = Vec::new();
    let mut read = BTreeSet::new();
    let mut modified = BTreeSet::new();
    for e in entries
        .iter()
        .filter(|e| e["type"] == "branch_summary" && e["fromHook"] != true)
    {
        read.extend(
            e["details"]["readFiles"]
                .members()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
        modified.extend(
            e["details"]["modifiedFiles"]
                .members()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    let budget = connection.descriptor["contextWindow"]
        .as_u64()
        .unwrap_or(128000)
        .saturating_sub(reserve);
    let mut total = 0u64;
    for e in entries.iter().rev() {
        let Some((_, message)) = session_message::project_with_sources(vec![*e]).pop() else {
            continue;
        };
        for call in message["content"]
            .members()
            .filter(|c| c["type"] == "toolCall" && calls_ran(&message))
        {
            if let Some(path) = call["arguments"]["path"].as_str() {
                match call["name"].as_str() {
                    Some("read") => {
                        read.insert(path.to_owned());
                    }
                    Some("edit" | "write") => {
                        modified.insert(path.to_owned());
                    }
                    _ => {}
                }
            }
        }
        let cost = context::message_tokens(&message);
        if budget > 0 && total.saturating_add(cost) > budget {
            if matches!(e["type"].as_str(), Some("compaction" | "branch_summary"))
                && total < budget.saturating_mul(9) / 10
            {
                rows.push((*e, message));
            }
            break;
        }
        rows.push((*e, message));
        total = total.saturating_add(cost);
    }
    if rows.is_empty() {
        return Ok(object! {summary:"No content to summarize"});
    }
    rows.reverse();
    let mut prompt = format!(
        "<conversation>\n{}\n</conversation>\n\n",
        conversation(&rows)?
    );
    if replace && !instructions.is_empty() {
        prompt.push_str(instructions);
    } else {
        prompt.push_str(include_str!("../assets/compaction/branch.txt").trim_end());
        if !instructions.is_empty() {
            prompt.push_str(&format!("\n\nAdditional focus: {instructions}"));
        }
    }
    let mut retry = retry;
    let (summary, usage) = summarize(
        connection,
        prompt,
        4096,
        cancel,
        &route,
        "Branch summarization",
        Some(&mut retry),
    )?;
    let mut summary = format!(
        "The user explored a different conversation branch before returning here.\nSummary of that exploration:\n\n{summary}"
    );
    read.retain(|p| !modified.contains(p));
    let read: Vec<_> = read.into_iter().collect();
    let modified: Vec<_> = modified.into_iter().collect();
    for (tag, files) in [("read-files", &read), ("modified-files", &modified)] {
        if !files.is_empty() {
            summary.push_str(&format!("\n\n<{tag}>\n{}\n</{tag}>", files.join("\n")));
        }
    }
    Ok(object! {summary:summary,usage:usage,details:{readFiles:read,modifiedFiles:modified}})
}

pub(crate) struct Hooks<'a, Start, Before, Route> {
    pub idle: bool,
    pub retry: Option<SummaryRetry<'a>>,
    pub on_start: Start,
    pub before: Option<Before>,
    pub route: Route,
}

/// A custom message between a call and its result is otherwise a legal cut.
/// Walk back to the matching call, including any other pairs the move crosses.
/// Consume IDs at their nearest call so later turns can reuse them.
fn keep_tool_pairs(rows: &[Row<'_>], mut cut: usize) -> usize {
    let mut results = std::collections::HashMap::new();
    for (i, (_, message)) in rows.iter().enumerate().rev() {
        if i < cut && results.is_empty() {
            break;
        }
        match message["role"].as_str() {
            Some("toolResult") => {
                if let Some(id) = message["toolCallId"].as_str() {
                    results.entry(id).or_insert(i);
                }
            }
            Some("assistant") => {
                for call in message["content"].members().filter(|b| b["type"] == "toolCall") {
                    if let Some(id) = call["id"].as_str()
                        && results.remove(id).is_some_and(|end| end >= cut)
                    {
                        cut = cut.min(i);
                    }
                }
            }
            _ => {}
        }
    }
    cut
}

pub fn checkpoint(
    session: &Session,
    connection: Option<&Connection>,
    settings: &Settings,
    instructions: &str,
    cancel: &provider::Cancellation,
    hooks: Hooks<
        '_,
        impl FnOnce() -> Result<(), Error>,
        impl FnOnce(Value, &[&Value]) -> Result<Option<Value>, Error>,
        impl Fn(&Connection, &Value) -> Result<Connection, Error>,
    >,
) -> Result<Value, Error> {
    let Hooks {
        idle,
        mut retry,
        on_start,
        before,
        route,
    } = hooks;
    let mut branch: Vec<_> = session.branch_entries().collect();
    branch.reverse();
    if branch.last().is_some_and(|e| e["type"] == "compaction") {
        return Err("Already compacted".into());
    }
    let projection = session_message::project_with_sources(branch.clone());
    let model = connection.map(|c| format!("{}/{}", c.provider, c.model));
    let model = model.as_deref().unwrap_or("unknown/unknown");
    let descriptor = connection.map(|c| &c.descriptor).unwrap_or(&Value::Null);
    let keep = settings.model_tokens("keepRecentTokens", model, descriptor)?;
    let reserve = settings.model_tokens("reserveTokens", model, descriptor)?;
    let tokens_before = context::projected_usage(&branch, &projection).tokens;
    // Projected entries in context order, for the cut-point scan over
    // context-invisible entries (upstream findProjectedCutPoint).
    let context_entries = session_message::context_entries(branch.clone());
    let mut projected_counts: std::collections::HashMap<usize, usize> =
        std::collections::HashMap::new();
    for (source, _) in &projection {
        *projected_counts
            .entry(std::ptr::from_ref(*source) as usize)
            .or_insert(0) += 1;
    }
    let previous = projection
        .first()
        .map(|r| r.0)
        .filter(|e| e["type"] == "compaction");
    let rows: Vec<_> = projection
        .into_iter()
        .skip_while(|r| r.0["type"] == "compaction")
        .filter(|(_, m)| !idle || m["role"] != "bashExecution" || m["excludeFromContext"] != true)
        .filter(|(_, message)| message["role"] != "system")
        .collect();
    let candidates: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, (_, m))| {
            matches!(
                m["role"].as_str(),
                Some(
                    "user"
                        | "custom"
                        | "assistant"
                        | "bashExecution"
                        | "branchSummary"
                        | "compactionSummary"
                )
            )
        })
        .map(|(i, _)| i)
        .collect();
    let mut cut = *candidates
        .first()
        .ok_or("Nothing to compact (session too small)")?;
    let mut tokens = 0u64;
    for (i, (_, message)) in rows.iter().enumerate().rev() {
        let size = context::message_tokens(message);
        if size == 0 {
            continue;
        }
        tokens = tokens.saturating_add(size);
        if tokens >= keep {
            cut = *candidates
                .iter()
                .find(|n| **n >= i)
                .unwrap_or(candidates.last().unwrap());
            break;
        }
    }
    cut = keep_tool_pairs(&rows, cut);
    let raw_index = branch
        .iter()
        .position(|e| e["id"] == rows[cut].0["id"])
        .unwrap();
    let suffix = &branch[raw_index + 1..];
    // An oversized final user message can itself be summarized when the only following
    // messages are failed attempts explicitly removed from the projection.
    let omitted: BTreeSet<_> = suffix
        .iter()
        .filter(|e| e["type"] == "context_edit" && e["replacement"].is_null())
        .filter_map(|e| e["targetId"].as_str())
        .collect();
    let closed = tokens >= keep
        && cut + 1 == rows.len()
        && suffix.iter().any(|e| {
            e["message"]["role"] == "assistant"
                && e["id"].as_str().is_some_and(|id| omitted.contains(id))
        })
        && suffix.iter().all(|e| match e["type"].as_str() {
            Some("context_edit") => {
                e["replacement"].is_null()
                    || e["targetId"]
                        .as_str()
                        .is_some_and(|id| omitted.contains(id))
            }
            Some("message" | "custom_message" | "branch_summary") => {
                e["id"].as_str().is_some_and(|id| omitted.contains(id))
            }
            Some("compaction") => false,
            _ => true,
        });
    let kept_entry: &Value = if closed { suffix[0] } else { rows[cut].0 };
    let original_cut = cut;
    if closed {
        cut += 1;
    }
    let mut first_kept = kept_entry["id"].clone();
    // Scan backwards over adjacent context-invisible entries, as upstream
    // findProjectedCutPoint does, so a label or other metadata entry directly
    // before the first kept message becomes the boundary (regression #8989).
    let mut boundary_moved = false;
    if let Some(mut context_index) = context_entries
        .iter()
        .position(|entry| std::ptr::eq(*entry, kept_entry))
    {
        let boundary = previous
            .and_then(|entry| {
                context_entries
                    .iter()
                    .position(|candidate| std::ptr::eq(*candidate, entry))
            })
            .map_or(0, |index| index + 1);
        while context_index > boundary {
            let prev = context_entries[context_index - 1];
            if prev["type"] == "compaction"
                || projected_counts
                    .get(&(std::ptr::from_ref(prev) as usize))
                    .copied()
                    .unwrap_or(0)
                    > 0
            {
                break;
            }
            context_index -= 1;
            boundary_moved = true;
        }
        if boundary_moved {
            first_kept = context_entries[context_index]["id"].clone();
        }
    }
    if cut == 0 {
        return Err("Nothing to compact (session too small)".into());
    }
    // A local summary is capped at 6 KiB. Only replace a materially larger
    // prefix. The normal cut point already honors keepRecentTokens and tools.
    if idle
        && rows[..cut]
            .iter()
            .map(|(_, m)| context::message_tokens(m))
            .sum::<u64>()
            < 4096
    {
        return Err("Nothing to compact (session too small)".into());
    }
    on_start()?;
    if cancel.aborted() {
        return Err("Compaction cancelled".into());
    }
    let mut prefix = if closed || rows.get(cut).is_some_and(|r| r.1["role"] == "assistant") {
        rows[..cut]
            .iter()
            .rposition(|(_, m)| {
                matches!(
                    m["role"].as_str(),
                    Some(
                        "user" | "custom" | "bashExecution" | "branchSummary" | "compactionSummary"
                    )
                )
            })
            .unwrap_or(cut)
    } else {
        cut
    };
    if boundary_moved && !closed {
        // The entry now kept first is context-invisible, so upstream treats the
        // cut as splitting the turn that starts before it.
        if let Some(earlier) = rows[..original_cut].iter().rposition(|(_, m)| {
            matches!(
                m["role"].as_str(),
                Some("user" | "custom" | "bashExecution" | "branchSummary" | "compactionSummary")
            )
        }) {
            prefix = earlier;
        }
    }
    let mut read = BTreeSet::new();
    let mut written = BTreeSet::new();
    let mut edited = BTreeSet::new();
    let mut modified = BTreeSet::new();
    if let Some(e) = previous.filter(|entry| entry["fromHook"] != true) {
        read.extend(
            e["details"]["readFiles"]
                .members()
                .filter_map(Value::as_str),
        );
        edited.extend(
            e["details"]["modifiedFiles"]
                .members()
                .filter_map(Value::as_str),
        );
        modified.extend(
            e["details"]["modifiedFiles"]
                .members()
                .filter_map(Value::as_str),
        );
    }
    for (_, message) in &rows[..cut] {
        let calls = message["content"]
            .members()
            .filter(|c| message["role"] == "assistant" && c["type"] == "toolCall" && calls_ran(message))
            .chain(
                message["nestedCalls"]["calls"]
                    .members()
                    .filter(|_| message["role"] == "toolResult"),
            );
        for call in calls {
            let Some(path) = call["arguments"]["path"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            match call["name"].as_str() {
                Some("read") => {
                    read.insert(path);
                }
                Some("write") => {
                    written.insert(path);
                    modified.insert(path);
                }
                Some("edit") => {
                    edited.insert(path);
                    modified.insert(path);
                }
                _ => {}
            }
        }
    }
    let previous_text = previous.and_then(|p| p["summary"].as_str());
    if let Some(before) = before {
        let messages = |rows: &[Row<'_>]| {
            rows.iter()
                .map(|(_, message)| message.clone())
                .collect::<Vec<_>>()
        };
        let ops = object! {
            read:read.iter().copied().collect::<Vec<_>>(),
            written:written.into_iter().collect::<Vec<_>>(),
            edited:edited.into_iter().collect::<Vec<_>>()
        };
        let mut preparation = object! {
            firstKeptEntryId:first_kept.clone(),
            messagesToSummarize:messages(&rows[..prefix]),
            turnPrefixMessages:messages(&rows[prefix..cut]),
            isSplitTurn:prefix<cut, tokensBefore:tokens_before,
            fileOps:ops, settings:object!{reserveTokens:reserve,keepRecentTokens:keep}
        };
        if let Some(previous) = previous_text {
            preparation["previousSummary"] = previous.into();
        }
        if let Some(mut result) = before(preparation, &branch)? {
            if idle {
                let (_, document) =
                    crate::idle_handoff::build(previous_text, &rows[..cut], &rows[cut..]);
                result["workDocument"] = document.into();
            }
            return Ok(result);
        }
        if cancel.aborted() {
            return Err("Compaction cancelled".into());
        }
    }
    if idle {
        let (summary, document) =
            crate::idle_handoff::build(previous_text, &rows[..cut], &rows[cut..]);
        read.retain(|p| !modified.contains(p));
        return Ok(object! {
            summary:summary, firstKeptEntryId:first_kept, tokensBefore:tokens_before,
            workDocument:document, details:{
                readFiles:read.into_iter().collect::<Vec<_>>(),
                modifiedFiles:modified.into_iter().collect::<Vec<_>>()
            }
        });
    }
    let connection = connection.ok_or("No model selected")?;
    let mut summary = previous_text.unwrap_or("No prior history.").to_owned();
    let mut usage = session_message::normalized_usage(&Value::Null, &connection.descriptor);
    let reason = retry
        .as_ref()
        .and_then(|summary_retry| summary_retry.source["reason"].as_str())
        .unwrap_or("")
        .to_owned();
    if prefix > 0 {
        (summary, usage) = summarize_segment(
            connection,
            &rows[..prefix],
            SummaryKind::History,
            previous_text,
            instructions,
            reserve.saturating_mul(4) / 5,
            "Summarization",
            &reason,
            cancel,
            &route,
            &mut retry,
        )?;
    }
    if prefix < cut {
        let (text, extra) = summarize_segment(
            connection,
            &rows[prefix..cut],
            SummaryKind::TurnPrefix,
            None,
            "",
            reserve / 2,
            "Turn prefix summarization",
            &reason,
            cancel,
            &route,
            &mut retry,
        )?;
        summary.push_str(&format!(
            "\n\n---\n\n**Turn Context (split turn):**\n\n{text}"
        ));
        for (k, v) in extra.entries() {
            if let Some(n) = v.as_u64() {
                usage[k] = usage[k].as_u64().unwrap_or(0).saturating_add(n).into();
            }
        }
        for (k, v) in extra["cost"].entries() {
            usage["cost"][k] =
                (usage["cost"][k].as_f64().unwrap_or(0.) + v.as_f64().unwrap_or(0.)).into();
        }
    }
    read.retain(|p| !modified.contains(p));
    let read: Vec<_> = read.into_iter().collect();
    let modified: Vec<_> = modified.into_iter().collect();
    for (tag, files) in [("read-files", &read), ("modified-files", &modified)] {
        if !files.is_empty() {
            summary.push_str(&format!("\n\n<{tag}>\n{}\n</{tag}>", files.join("\n")));
        }
    }
    Ok(
        object! {summary:summary,firstKeptEntryId:first_kept.clone(),tokensBefore:tokens_before,usage:usage,details:object!{readFiles:read,modifiedFiles:modified}},
    )
}

/// Whether a reply's tool calls actually ran.
///
/// A reply keeps its tool-call blocks whether or not the calls were dispatched, and three stop
/// reasons mean they were not: the agent skips dispatch entirely for `error` and `aborted`
/// (`if reply["tool_calls"].is_empty() || matches!(stop.as_str(), "error" | "aborted")` in
/// `src/agent.rs`), and a call cut off at the output limit is deliberately refused, which is
/// also how the spent truncated-call bound reports itself. Paths in those blocks describe
/// nothing that happened, so listing them tells the model a file changed when it did not
/// (#127). `provider_stream_error_preserves_transcript_and_resumes_without_failed_tool_calls`
/// in `tests/events.rs` is the recorded case: a streamed `write` survives a provider
/// disconnect in the transcript while the file is never created.
fn calls_ran(message: &Value) -> bool {
    !matches!(
        message["stopReason"].as_str(),
        Some("length" | "error" | "aborted")
    )
}

/// Match Pi's context-limit errors, excluding throttling messages with similar wording.
pub fn overflow_error(error: &str, provider: &str) -> bool {
    static PATTERN: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r"(?i)prompt (?:is )?too long|prompt exceeds max length|request_too_large|input is too long for requested model|exceeds the context window|exceeds (?:the )?(?:model'?s )?maximum context length(?: of [\d,]+ tokens?|\s*\([\d,]+\))|input token count.*exceeds the maximum|maximum prompt length is \d+|reduce the length of the messages|maximum context length is \d+ tokens|exceeds (?:the )?maximum allowed input length of [\d,]+ tokens?|input \(\d+ tokens\) is longer than the model'?s context length \(\d+ tokens\)|exceeds the limit of \d+|exceeds the available context size|exceed_context_size_error|greater than the context length|context window exceeds limit|exceeded model token limit|too large for model with \d+ maximum context length|prompt has [\d,]+ tokens?, but the configured context size is [\d,]+ tokens?|model_context_window_exceeded|prompt too long; exceeded (?:max )?context length|range of input length should be|context[_ ]length[_ ]exceeded|too many tokens|token limit exceeded").unwrap()
    });
    if crate::timp::keep_request(error) {
        return false;
    }
    let lower = error.to_ascii_lowercase();
    if lower.starts_with("throttling error:")
        || lower.starts_with("service unavailable:")
        || lower.contains("rate limit")
        || lower.contains("too many requests")
    {
        return false;
    }
    static CEREBRAS_BODYLESS: std::sync::LazyLock<regex_lite::Regex> =
        std::sync::LazyLock::new(|| {
            regex_lite::Regex::new(r"(?i)^4(?:00|13)\s*(?:status code)?\s*\(no body\)").unwrap()
        });
    PATTERN.is_match(error) || (provider == "cerebras" && CEREBRAS_BODYLESS.is_match(error))
}

/// Match Pi's `isContextOverflow` for error messages, silent usage overflow, and
/// length stops where the provider filled the context window with no output.
pub fn is_context_overflow(message: &Value, context_window: Option<u64>) -> bool {
    let stop = message["stopReason"].as_str().unwrap_or("");
    if stop == "error"
        && let Some(error) = message["errorMessage"].as_str()
        && overflow_error(error, message["provider"].as_str().unwrap_or(""))
    {
        return true;
    }
    let Some(window) = context_window.filter(|window| *window > 0) else {
        return false;
    };
    let input = message["usage"]["input"]
        .as_u64()
        .unwrap_or(0)
        .saturating_add(message["usage"]["cacheRead"].as_u64().unwrap_or(0));
    if stop == "stop" {
        return input > window;
    }
    stop == "length"
        && message["usage"]["output"].as_u64() == Some(0)
        && input as f64 >= window as f64 * 0.99
}

/// Match Pi's `isRecoverableLength`: a length stop below the caller's desired
/// output limit may recover with one bounded compact-and-retry attempt.
pub fn is_recoverable_length(message: &Value, desired_max_output: u64) -> bool {
    message["stopReason"].as_str() == Some("length")
        && desired_max_output > 0
        && message["usage"]["output"]
            .as_u64()
            .is_some_and(|output| output < desired_max_output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_text_does_not_determine_whether_compaction_was_cancelled() {
        let cancel = provider::Cancellation::default();
        let mut failure = Failure {
            message: "Compaction cancelled".into(),
            from_extension: false,
            cancelled_by_extension: false,
        };
        assert!(!failure.aborted(&cancel));
        assert_eq!(
            failure.event("threshold", failure.aborted(&cancel), false)["errorMessage"],
            "Auto-compaction failed: Compaction cancelled"
        );
        failure.cancelled_by_extension = true;
        assert!(failure.aborted(&cancel));
        failure.cancelled_by_extension = false;
        cancel.abort();
        assert!(failure.aborted(&cancel));
    }

    #[test]
    fn calls_ran_is_false_for_every_reply_whose_tool_calls_were_never_dispatched() {
        // Only a completed reply dispatches its calls. The agent skips dispatch for `error` and
        // `aborted`, and refuses a call cut off at the output limit, so none of those three
        // describe a file that changed (#127).
        assert!(calls_ran(&object! {role:"assistant",stopReason:"stop"}));
        assert!(calls_ran(&object! {role:"assistant",stopReason:"toolUse"}));
        assert!(!calls_ran(&object! {role:"assistant",stopReason:"length"}));
        assert!(!calls_ran(&object! {role:"assistant",stopReason:"aborted"}));
        // A transport failure records the reply and exits before dispatch, which is what
        // `provider_stream_error_preserves_transcript_and_resumes_without_failed_tool_calls`
        // pins: the `write` stays in the transcript and the file is never created. The wording
        // of the error does not matter, so this does not depend on any message text.
        assert!(!calls_ran(
            &object! {role:"assistant",stopReason:"error",errorMessage:"network unreachable"}
        ));
    }

    fn idle_checkpoint(session: &Session, keep: u64) -> Value {
        checkpoint(
            session,
            None,
            &Settings::from_compaction(object! {keepRecentTokens:keep}),
            "",
            &provider::Cancellation::default(),
            Hooks {
                idle: true,
                retry: None,
                on_start: || Ok(()),
                before: None::<fn(Value, &[&Value]) -> Result<Option<Value>, Error>>,
                route: |conn: &Connection, _: &Value| Ok(conn.clone()),
            },
        )
        .unwrap()
    }

    #[test]
    fn idle_checkpoint_preserves_recent_messages_without_a_model() {
        let mut session = Session::memory(None).unwrap();
        let old = "Inspect the original work. ".repeat(1200);
        session.record(&object! {role:"user",content:old}).unwrap();
        session
            .record(&object! {role:"user",content:"Keep this recent question"})
            .unwrap();
        let recent = session.leaf_id().clone();
        let result = idle_checkpoint(&session, 1);
        assert_eq!(result["firstKeptEntryId"], recent);
        assert!(
            result["summary"]
                .as_str()
                .unwrap()
                .contains("Inspect the original work")
        );
        assert!(
            !result["summary"]
                .as_str()
                .unwrap()
                .contains("Keep this recent question")
        );
        assert!(
            result["workDocument"]
                .as_str()
                .unwrap()
                .contains("Keep this recent question")
        );
        assert_eq!(session.leaf_id(), &recent);
    }

    #[test]
    fn checkpoint_stops_before_hooks_when_cancelled_at_start() {
        let mut session = Session::memory(None).unwrap();
        for content in ["old question", "keep this"] {
            session
                .record(&object! {role:"user",content:content})
                .unwrap();
        }
        let cancel = provider::Cancellation::default();
        let error = checkpoint(
            &session,
            None,
            &Settings::from_compaction(object! {keepRecentTokens:1}),
            "",
            &cancel,
            Hooks {
                idle: false,
                retry: None,
                on_start: || {
                    cancel.abort();
                    Ok(())
                },
                before: Some(|_: Value, _: &[&Value]| panic!("called hook after cancellation")),
                route: |_: &Connection, _: &Value| panic!("routed model after cancellation"),
            },
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "Compaction cancelled");
    }

    fn appended(session: &mut Session, entry: Value) -> String {
        session.append_entry(entry).unwrap();
        session.branch_entries().next().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn appended_message(session: &mut Session, message: Value) -> String {
        appended(session, object! {"type":"message",message:message})
    }

    fn user(session: &mut Session, content: &str) -> String {
        appended_message(session, object! {role:"user",content:content})
    }

    fn assistant(session: &mut Session, content: &str) -> String {
        appended_message(
            session,
            object! {role:"assistant",content:json::array![object!{"type":"text",text:content}],stopReason:"stop"},
        )
    }

    fn capture(session: &Session, keep: u64) -> Value {
        let captured = std::cell::RefCell::new(None);
        let cancel = provider::Cancellation::default();
        checkpoint(
            session,
            None,
            &Settings::from_compaction(object! {keepRecentTokens:keep,reserveTokens:16}),
            "",
            &cancel,
            Hooks {
                idle: false,
                retry: None,
                on_start: || Ok(()),
                before: Some(|preparation: Value, _: &[&Value]| {
                    *captured.borrow_mut() = Some(preparation.clone());
                    Ok(Some(object! {summary:"captured",firstKeptEntryId:preparation["firstKeptEntryId"].clone(),tokensBefore:preparation["tokensBefore"].clone()}))
                }),
                route: |_: &Connection, _: &Value| panic!("routed model during capture"),
            },
        )
        .unwrap();
        captured.into_inner().unwrap()
    }

    // Upstream: compaction.test.ts findCutPoint scans back over context-invisible
    // entries; suite/regressions/8989 notes a label can become the boundary.
    #[test]
    fn cut_moves_back_over_context_invisible_label() {
        let mut session = Session::memory(None).unwrap();
        let old = user(&mut session, "old request");
        assistant(&mut session, "old answer");
        let label = appended(
            &mut session,
            object! {"type":"label",targetId:old.as_str(),label:"checkpoint"},
        );
        appended(
            &mut session,
            object! {"type":"model_change",provider:"fixture",modelId:"small"},
        );
        user(&mut session, "kept request");
        assistant(&mut session, "kept answer");
        let preparation = capture(&session, 5);
        assert_eq!(preparation["firstKeptEntryId"], label);
        assert_eq!(preparation["isSplitTurn"], true);
        assert!(preparation["messagesToSummarize"].is_empty());
        let prefix = preparation["turnPrefixMessages"].dump();
        assert!(
            prefix.contains("old request") && prefix.contains("old answer"),
            "{prefix}"
        );
        assert!(!prefix.contains("kept request"), "{prefix}");
    }

    // Upstream: compaction.test.ts "should budget context-visible custom message entries".
    #[test]
    fn cut_budgets_custom_messages() {
        let build = || {
            let mut session = Session::memory(None).unwrap();
            user(&mut session, "hi");
            assistant(&mut session, "hello");
            let custom = appended(
                &mut session,
                object! {"type":"custom_message",customType:"test",content:"x".repeat(4000),display:true},
            );
            let last = assistant(&mut session, "ok");
            (session, custom, last)
        };
        let (session, _, last) = build();
        let preparation = capture(&session, 1);
        assert_eq!(preparation["firstKeptEntryId"], last);
        assert_eq!(preparation["isSplitTurn"], true);
        assert_eq!(preparation["turnPrefixMessages"].len(), 1);
        let (session, custom, _) = build();
        let preparation = capture(&session, 2);
        assert_eq!(preparation["firstKeptEntryId"], custom);
        assert_eq!(preparation["isSplitTurn"], false);
        assert!(preparation["turnPrefixMessages"].is_empty());
    }

    // Upstream: compaction.test.ts regression #9740 oversized trailing tool results.
    #[test]
    fn cut_keeps_tool_call_before_oversized_tool_result() {
        let mut session = Session::memory(None).unwrap();
        user(&mut session, "old history");
        assistant(&mut session, "old answer");
        user(&mut session, "read the large file");
        let call = appended_message(
            &mut session,
            object! {role:"assistant",content:json::array![object!{"type":"toolCall",id:"call-1",name:"read",arguments:object!{path:"big.txt"}}],stopReason:"toolUse"},
        );
        appended_message(
            &mut session,
            object! {role:"toolResult",toolCallId:"call-1",toolName:"read",content:json::array![object!{"type":"text",text:"x".repeat(8000)}],isError:false},
        );
        let preparation = capture(&session, 1000);
        assert_eq!(preparation["firstKeptEntryId"], call);
        assert_eq!(preparation["isSplitTurn"], true);
        assert_eq!(preparation["messagesToSummarize"].len(), 2);
        assert_eq!(preparation["turnPrefixMessages"].len(), 1);
        assert!(
            preparation["turnPrefixMessages"]
                .dump()
                .contains("read the large file")
        );
    }

    #[test]
    fn cut_keeps_a_tool_call_across_a_custom_progress_message() {
        let mut session = Session::memory(None).unwrap();
        user(&mut session, &"past ".repeat(4000));
        user(&mut session, "read file");
        let call = appended_message(
            &mut session,
            object! {role:"assistant",stopReason:"toolUse",content:json::array![
                object! {type:"toolCall",id:"r",name:"read",arguments:{path:"one"}}
            ]},
        );
        appended(
            &mut session,
            object! {type:"custom_message",customType:"progress",content:"progress",display:true},
        );
        appended_message(
            &mut session,
            object! {role:"toolResult",toolCallId:"r",toolName:"read",isError:false,
                content:json::array![object! {type:"text",text:"result".repeat(1000)}]},
        );
        let result = idle_checkpoint(&session, 1000);
        assert_eq!(result["firstKeptEntryId"], call);
    }

    // Upstream: session-context-edit.test.ts omitted-assistant recovery suffix.
    #[test]
    fn cut_advances_past_input_for_omitted_assistant_suffix() {
        let mut session = Session::memory(None).unwrap();
        user(&mut session, &"recovery input ".repeat(100));
        let attempt = assistant(&mut session, "failed attempt");
        appended(
            &mut session,
            object! {"type":"context_edit",targetId:attempt.as_str(),replacement:Value::Null},
        );
        appended(
            &mut session,
            object! {"type":"custom",customType:"bookkeeping",data:object!{source:"test"}},
        );
        let preparation = capture(&session, 1);
        assert_eq!(preparation["firstKeptEntryId"], attempt);
        assert_eq!(preparation["tokensBefore"], 375);
        assert!(preparation["messagesToSummarize"].is_empty());
        assert_eq!(preparation["turnPrefixMessages"].len(), 1);
        assert!(
            preparation["turnPrefixMessages"]
                .dump()
                .contains("recovery input")
        );
    }

    // Upstream: session-context-edit.test.ts boundary replacement and unsent input.
    #[test]
    fn cut_does_not_advance_past_replaced_or_unsent_input() {
        let mut session = Session::memory(None).unwrap();
        user(&mut session, "old request");
        assistant(&mut session, "old answer");
        let replaced = user(&mut session, "original input");
        let attempt = assistant(&mut session, "answered original input");
        appended(
            &mut session,
            object! {"type":"context_edit",targetId:replaced.as_str(),replacement:object!{content:"NEW-INSTRUCTION ".repeat(100)}},
        );
        appended(
            &mut session,
            object! {"type":"context_edit",targetId:attempt.as_str(),replacement:Value::Null},
        );
        appended(
            &mut session,
            object! {"type":"custom",customType:"bookkeeping",data:object!{source:"test"}},
        );
        let preparation = capture(&session, 1);
        assert_eq!(preparation["firstKeptEntryId"], replaced);
        let summarized = format!(
            "{}{}",
            preparation["messagesToSummarize"].dump(),
            preparation["turnPrefixMessages"].dump()
        );
        assert!(!summarized.contains("NEW-INSTRUCTION"), "{summarized}");

        let mut session = Session::memory(None).unwrap();
        user(&mut session, "old request");
        assistant(&mut session, "old answer");
        let instruction = appended(
            &mut session,
            object! {"type":"custom_message",customType:"next-work",content:"UNSENT-INSTRUCTION ".repeat(100),display:false},
        );
        appended(
            &mut session,
            object! {"type":"custom",customType:"bookkeeping",data:object!{source:"test"}},
        );
        let preparation = capture(&session, 1);
        assert_eq!(preparation["firstKeptEntryId"], instruction);
        let summarized = format!(
            "{}{}",
            preparation["messagesToSummarize"].dump(),
            preparation["turnPrefixMessages"].dump()
        );
        assert!(!summarized.contains("UNSENT-INSTRUCTION"), "{summarized}");
    }

    // Upstream: session-context-edit.test.ts omitted custom is not a recovery attempt.
    #[test]
    fn omitted_custom_message_alone_has_nothing_to_compact() {
        let mut session = Session::memory(None).unwrap();
        user(&mut session, &"unanswered input ".repeat(100));
        let custom = appended(
            &mut session,
            object! {"type":"custom_message",customType:"temporary",content:"temporary context",display:false},
        );
        appended(
            &mut session,
            object! {"type":"context_edit",targetId:custom.as_str(),replacement:Value::Null},
        );
        let cancel = provider::Cancellation::default();
        let error = checkpoint(
            &session,
            None,
            &Settings::from_compaction(object! {keepRecentTokens:1}),
            "",
            &cancel,
            Hooks {
                idle: false,
                retry: None,
                on_start: || Ok(()),
                before: Some(|_: Value, _: &[&Value]| {
                    panic!("called hook with nothing to compact")
                }),
                route: |_: &Connection, _: &Value| panic!("routed model with nothing to compact"),
            },
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "Nothing to compact (session too small)");
    }

    #[test]
    fn model_token_settings_validate_both_levels_and_accept_integral_json_numbers() {
        let cfg = Settings::from_compaction(
            json::parse(
                r#"{"reserveTokens":4.2e2,"modelOverrides":{"a/b":{"reserveTokens":3e2}}}"#,
            )
            .unwrap(),
        );
        assert_eq!(
            cfg.model_tokens("reserveTokens", "a/b", &Value::Null)
                .unwrap(),
            300
        );
        assert_eq!(
            cfg.model_tokens("reserveTokens", "a/c", &Value::Null)
                .unwrap(),
            420
        );
        assert_eq!(
            cfg.model_tokens("keepRecentTokens", "a/b", &Value::Null)
                .unwrap(),
            20000
        );
        for cfg in [
            object! {reserveTokens:-1,modelOverrides:{"a/b":{reserveTokens:10}}},
            object! {modelOverrides:{"a/b":null}},
            object! {modelOverrides:{"a/b":{reserveTokens:0.1}}},
            object! {reserveTokens:9007199254740992_u64},
        ] {
            assert!(
                Settings::from_compaction(cfg)
                    .model_tokens("reserveTokens", "a/b", &Value::Null)
                    .is_err()
            );
        }
    }
}

/// Upstream: `packages/ai/test/overflow.test.ts` at Pi 1.0.0
/// (`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`). Each test keeps the pinned
/// input and expectation verbatim, and drives the production detector used by
/// `Agent::check_threshold` and `Agent::recover_overflow`.
#[cfg(test)]
mod overflow_tests {
    use super::*;

    fn error_message(error: &str, provider: &str) -> Value {
        object! {
            role: "assistant",
            content: [],
            api: "openai-completions",
            provider: provider,
            model: "qwen3.5:35b",
            usage: {
                input: 0_u64, output: 0_u64, cacheRead: 0_u64, cacheWrite: 0_u64, totalTokens: 0_u64,
                cost: {input: 0_u64, output: 0_u64, cacheRead: 0_u64, cacheWrite: 0_u64, total: 0_u64}
            },
            stopReason: "error",
            errorMessage: error,
            timestamp: 0_u64
        }
    }

    fn stop_message(
        stop: &str,
        input: u64,
        cache_read: u64,
        cache_write: u64,
        output: u64,
        api: &str,
        provider: &str,
        model: &str,
    ) -> Value {
        object! {
            role: "assistant",
            content: [],
            api: api,
            provider: provider,
            model: model,
            usage: {
                input: input, output: output, cacheRead: cache_read, cacheWrite: cache_write,
                totalTokens: input + cache_read + cache_write + output,
                cost: {input: 0_u64, output: 0_u64, cacheRead: 0_u64, cacheWrite: 0_u64, total: 0_u64}
            },
            stopReason: stop,
            timestamp: 0_u64
        }
    }

    fn length_stop(input: u64, cache_read: u64, output: u64) -> Value {
        stop_message(
            "length",
            input,
            cache_read,
            0,
            output,
            "openai-completions",
            "test-provider",
            "test-model",
        )
    }

    // Overflow.test.ts:33
    #[test]
    fn overflow_detects_explicit_ollama_prompt_too_long_errors() {
        let message = error_message(
            "400 `prompt too long; exceeded max context length by 100918 tokens`",
            "ollama",
        );
        assert!(is_context_overflow(&message, Some(32768)));
    }

    // Overflow.test.ts:38
    #[test]
    fn overflow_detects_z_ai_prompt_too_long_errors() {
        let message = error_message(
            "400 {\"code\":\"1261\",\"message\":\"Prompt too long\"}",
            "zai",
        );
        assert!(is_context_overflow(&message, Some(1048576)));
    }

    #[test]
    fn a_timp_request_that_may_be_paid_is_not_compacted_and_sent_again() {
        for start in [crate::timp::FINAL, crate::timp::BROKE_OFF] {
            let message = error_message(&format!("{start}prompt is too long"), "timp");
            assert!(!is_context_overflow(&message, Some(131_072)), "{start}");
        }
    }

    // Overflow.test.ts:44
    #[test]
    fn overflow_detects_z_ai_cn_endpoint_prompt_exceeds_max_length_errors() {
        let message = error_message(
            "400 {\"code\":\"1261\",\"message\":\"Prompt exceeds max length\"}",
            "zai",
        );
        assert!(is_context_overflow(&message, Some(1048576)));
    }

    // Overflow.test.ts:50
    #[test]
    fn overflow_detects_together_ai_context_length_errors() {
        let message = error_message(
            "400 The input (516368 tokens) is longer than the model's context length (262144 tokens).",
            "ollama",
        );
        assert!(is_context_overflow(&message, Some(262144)));
    }

    // Overflow.test.ts:57
    #[test]
    fn overflow_detects_litellm_wrapped_openai_maximum_context_length_errors() {
        let message = error_message(
            "Error: 503 litellm.ServiceUnavailableError: litellm.MidStreamFallbackError: litellm.APIConnectionError: APIConnectionError: OpenAIException - Requested token count exceeds the model's maximum context length of 131072 tokens.",
            "ollama",
        );
        assert!(is_context_overflow(&message, Some(131072)));
    }

    // Overflow.test.ts:64
    #[test]
    fn overflow_detects_openai_compatible_parenthesized_maximum_context_length_errors() {
        let message = error_message(
            "Error: 400 Input length (265330) exceeds model's maximum context length (262144).",
            "ollama",
        );
        assert!(is_context_overflow(&message, Some(262144)));
    }

    // Overflow.test.ts:71
    #[test]
    fn overflow_detects_openrouter_poolside_maximum_allowed_input_length_errors() {
        let message = error_message(
            "Provider returned error: Input length 131393 exceeds the maximum allowed input length of 131040 tokens.",
            "ollama",
        );
        assert!(is_context_overflow(&message, Some(131072)));
    }

    // Overflow.test.ts:78
    #[test]
    fn overflow_detects_ds4_configured_context_size_errors() {
        assert!(is_context_overflow(
            &error_message(
                "400 Prompt has 256468 tokens, but the configured context size is 256000 tokens",
                "ollama",
            ),
            Some(256000),
        ));
        assert!(is_context_overflow(
            &error_message(
                "Prompt has 5,958,968 tokens, but the configured context size is 256,000 tokens",
                "ollama",
            ),
            Some(256000),
        ));
    }

    // Overflow.test.ts:90
    #[test]
    fn overflow_does_not_treat_generic_non_overflow_ollama_errors_as_overflow() {
        let message = error_message("500 `model runner crashed unexpectedly`", "ollama");
        assert!(!is_context_overflow(&message, Some(32768)));
    }

    // Overflow.test.ts:95
    #[test]
    fn overflow_only_treats_bodyless_400_and_413_errors_as_overflow_for_cerebras() {
        for error in [
            "400 status code (no body)",
            "413 status code (no body)",
            "413\tSTATUS CODE  (no body)",
            "400(no body)",
        ] {
            assert!(is_context_overflow(
                &error_message(error, "cerebras"),
                Some(131072)
            ));
            assert!(!is_context_overflow(
                &error_message(error, "opencode-go"),
                Some(1000000)
            ));
        }
        for error in [
            "500 (no body)",
            "prefix: 413 (no body)",
            "400 status (no body)",
        ] {
            assert!(!overflow_error(error, "cerebras"), "{error}");
        }
    }

    // Overflow.test.ts:103
    #[test]
    fn overflow_does_not_treat_bedrock_throttling_too_many_tokens_as_overflow() {
        let message = error_message(
            "Throttling error: Too many tokens, please wait before trying again.",
            "ollama",
        );
        assert!(!is_context_overflow(&message, Some(200000)));
    }

    // Overflow.test.ts:110
    #[test]
    fn overflow_does_not_treat_bedrock_service_unavailable_as_overflow() {
        let message = error_message(
            "Service unavailable: The service is temporarily unavailable.",
            "ollama",
        );
        assert!(!is_context_overflow(&message, Some(200000)));
    }

    // Overflow.test.ts:115
    #[test]
    fn overflow_does_not_treat_generic_rate_limit_errors_as_overflow() {
        let message = error_message(
            "Rate limit exceeded, please retry after 30 seconds.",
            "ollama",
        );
        assert!(!is_context_overflow(&message, Some(200000)));
    }

    // Overflow.test.ts:120
    #[test]
    fn overflow_does_not_treat_http_429_style_errors_as_overflow() {
        let message = error_message("Too many requests. Please slow down.", "ollama");
        assert!(!is_context_overflow(&message, Some(200000)));
    }

    // Overflow.test.ts:154
    #[test]
    fn overflow_detects_xiaomi_style_length_stop_with_zero_output_and_filled_context() {
        let message = stop_message(
            "length",
            58,
            1048512,
            0,
            0,
            "openai-completions",
            "xiaomi",
            "mimo-v2.5-pro",
        );
        assert!(is_context_overflow(&message, Some(1048576)));
    }

    // Overflow.test.ts:165
    #[test]
    fn recoverable_length_accepts_a_length_stop_below_the_desired_output_limit() {
        let message = stop_message(
            "length",
            3,
            253584,
            25554,
            16,
            "openai-responses",
            "openai",
            "gpt-5.6-sol",
        );
        assert!(is_recoverable_length(&message, 128000));
    }

    // Overflow.test.ts:178
    #[test]
    fn recoverable_length_rejects_a_length_stop_that_reached_the_desired_output_limit() {
        let message = length_stop(4062, 0, 1024);
        assert!(!is_recoverable_length(&message, 1024));
    }

    // Overflow.test.ts:183
    #[test]
    fn recoverable_length_accepts_zero_output_length_stops_without_context_metadata() {
        let message = length_stop(100, 0, 0);
        assert!(is_recoverable_length(&message, 128000));
    }

    // Overflow.test.ts:188
    #[test]
    fn overflow_does_not_treat_normal_length_stops_with_output_as_context_overflow() {
        let message = length_stop(1000, 0, 4096);
        assert!(!is_context_overflow(&message, Some(200000)));
    }

    // Overflow.test.ts:193
    #[test]
    fn overflow_does_not_treat_zero_output_length_stops_far_below_context_as_overflow() {
        let message = length_stop(100, 0, 0);
        assert!(!is_context_overflow(&message, Some(200000)));
    }

    // The silent-overflow branch is documented in overflow.ts but not covered by
    // a literal overflow.test.ts case. Keep the boundary and cacheRead semantics
    // pinned here because check_threshold relies on them.
    #[test]
    fn overflow_detects_silent_successful_usage_above_the_context_window() {
        let at_window = stop_message("stop", 90, 10, 0, 1, "openai-completions", "zai", "glm-5.2");
        assert!(!is_context_overflow(&at_window, Some(100)));
        let above_window =
            stop_message("stop", 90, 11, 0, 1, "openai-completions", "zai", "glm-5.2");
        assert!(is_context_overflow(&above_window, Some(100)));
        assert!(!is_context_overflow(&above_window, None));
        assert!(!is_context_overflow(&above_window, Some(0)));
    }

    // packages/ai/test/context-overflow.test.ts at Pi 1.0.0. The loopback
    // adapter (tests/reference/context-overflow-suite.py) replays every one of
    // these bodies through both hosts; pin the production detector to the same
    // provider-shaped messages so a loopback pass and the native detector agree.
    #[test]
    fn overflow_detects_each_context_overflow_suite_error_shape() {
        for (line, provider, error) in [
            (
                97,
                "anthropic",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"prompt is too long: 213462 tokens > 200000 maximum\"}}",
            ),
            (
                109,
                "anthropic",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"prompt is too long: 213462 tokens > 200000 maximum\"}}",
            ),
            (
                127,
                "github-copilot",
                "400: {\"message\":\"prompt token count of 213462 exceeds the limit of 200000\",\"type\":\"invalid_request_error\"}",
            ),
            (
                143,
                "github-copilot",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"prompt token count of 213462 exceeds the limit of 200000\"}}",
            ),
            (
                164,
                "openai",
                "400: {\"message\":\"Requested token count exceeds the model's maximum context length of 128000 tokens.\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}",
            ),
            (
                177,
                "openai",
                "OpenAI API error (400): {\"message\":\"Your input exceeds the context window of this model\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}",
            ),
            (
                189,
                "azure-openai-responses",
                "Azure OpenAI API error (400): {\"message\":\"Your input exceeds the context window of this model\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}",
            ),
            (
                206,
                "google",
                "{\"error\":{\"code\":400,\"message\":\"The input token count (1196265) exceeds the maximum number of tokens allowed (1048575)\",\"status\":\"INVALID_ARGUMENT\"}}",
            ),
            (
                230,
                "openai-codex",
                "OpenAI API error (400): {\"message\":\"Your input exceeds the context window of this model\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}",
            ),
            (
                250,
                "amazon-bedrock",
                "Validation error: Input is too long for requested model",
            ),
            (
                266,
                "xai",
                "xai API error (400): {\"message\":\"This model's maximum prompt length is 131072 but the request contains 537812 tokens\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}",
            ),
            (
                283,
                "groq",
                "400: {\"message\":\"Please reduce the length of the messages.\",\"type\":\"invalid_request_error\"}",
            ),
            (300, "cerebras", "400 status code (no body)"),
            (
                325,
                "huggingface",
                "400: {\"message\":\"This model's maximum context length is 262144 tokens. However, your request has 265330 input tokens.\",\"type\":\"invalid_request_error\"}",
            ),
            (
                341,
                "together",
                "400: {\"message\":\"The input (265330 tokens) is longer than the model's context length (262144 tokens).\",\"type\":\"invalid_request_error\"}",
            ),
            (
                388,
                "mistral",
                "Mistral API error (400): {\"object\": \"error\", \"message\": \"Prompt contains 300000 tokens, which is too large for model with 262144 maximum context length\", \"type\": \"invalid_request_error\"}",
            ),
            (
                405,
                "minimax",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"invalid params, context window exceeds limit\"}}",
            ),
            (
                471,
                "qwen-token-plan",
                "400: {\"message\":\"Range of input length should be [1, 131072]\",\"type\":\"invalid_request_error\"}",
            ),
            (
                483,
                "qwen-token-plan-individual",
                "400: {\"message\":\"Range of input length should be [1, 131072]\",\"type\":\"invalid_request_error\"}",
            ),
            (
                495,
                "qwen-token-plan-cn",
                "400: {\"message\":\"Range of input length should be [1, 131072]\",\"type\":\"invalid_request_error\"}",
            ),
            (
                511,
                "kimi-coding",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"Your request exceeded model token limit: 262144 (requested: 300000)\"}}",
            ),
            (
                526,
                "vercel-ai-gateway",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"This endpoint's maximum context length is 1048576 tokens. However, you requested about 1058576 tokens.\"}}",
            ),
            (
                543,
                "openrouter",
                "400 {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens.\"}}",
            ),
            (
                554,
                "openrouter",
                "400: {\"message\":\"This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens.\",\"type\":\"invalid_request_error\"}",
            ),
            (
                565,
                "openrouter",
                "400: {\"message\":\"This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens.\",\"type\":\"invalid_request_error\"}",
            ),
            (
                576,
                "openrouter",
                "400: {\"message\":\"This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens.\",\"type\":\"invalid_request_error\"}",
            ),
            (
                587,
                "openrouter",
                "400: {\"message\":\"This endpoint's maximum context length is 200000 tokens. However, you requested about 210000 tokens.\",\"type\":\"invalid_request_error\"}",
            ),
            (
                675,
                "ollama",
                "400: {\"message\":\"prompt too long; exceeded max context length by 10000 tokens\",\"type\":\"invalid_request_error\"}",
            ),
            (
                708,
                "lm-studio",
                "400: {\"message\":\"tokens to keep from the initial prompt is greater than the context length\",\"type\":\"invalid_request_error\"}",
            ),
            (
                749,
                "llama.cpp",
                "400: {\"message\":\"the request exceeds the available context size, try increasing it\",\"type\":\"invalid_request_error\"}",
            ),
        ] {
            assert!(
                is_context_overflow(&error_message(error, provider), Some(1_000_000)),
                "context-overflow.test.ts:{line}"
            );
        }
    }

    // z.ai and Xiaomi report overflow through a successful stream instead of
    // an error body. Keep their loopback usage vectors in the production test.
    #[test]
    fn overflow_detects_suite_silent_and_length_stop_signals() {
        let zai = stop_message(
            "stop",
            2_000_000,
            0,
            0,
            1,
            "openai-completions",
            "zai",
            "glm-5.2",
        );
        assert!(is_context_overflow(&zai, Some(1_000_000)));
        for provider in [
            "xiaomi",
            "xiaomi-token-plan-cn",
            "xiaomi-token-plan-ams",
            "xiaomi-token-plan-sgp",
        ] {
            let message = stop_message(
                "length",
                2_000_000,
                0,
                0,
                0,
                "openai-completions",
                provider,
                "mimo-v2.5-pro",
            );
            assert!(is_context_overflow(&message, Some(1_048_576)), "{provider}");
        }
    }

    #[test]
    fn recoverable_length_rejects_non_length_and_unknown_output_messages() {
        let normal = stop_message(
            "stop",
            1,
            0,
            0,
            0,
            "openai-completions",
            "test-provider",
            "test-model",
        );
        assert!(!is_recoverable_length(&normal, 128000));
        let unknown_output = object! {stopReason:"length",usage:{}};
        assert!(!is_recoverable_length(&unknown_output, 128000));
        assert!(!is_recoverable_length(&length_stop(1, 0, 0), 0));
    }
}

#[cfg(test)]
mod freepi_recovery_tests {
    use super::*;

    #[test]
    fn freepi_recovery_is_limited_to_summary_capacity_failures() {
        assert!(freepi_recovery_eligible(
            "free-pi",
            "threshold",
            "Summarization failed: generation hit the token cap and the summary is incomplete"
        ));
        assert!(freepi_recovery_eligible(
            "free-pi",
            "overflow",
            "Summarization failed: prompt is too long"
        ));
        assert!(freepi_recovery_eligible(
            "free-pi",
            "threshold",
            "Summarization returned an empty summary"
        ));
        assert!(freepi_recovery_eligible(
            "free-pi",
            "threshold",
            "Summarization attempted to call a tool"
        ));

        for (provider, reason, error) in [
            ("openai", "threshold", "generation hit the token cap"),
            ("free-pi", "manual", "generation hit the token cap"),
            ("free-pi", "threshold", "Request cancelled"),
            ("free-pi", "threshold", "provider request aborted"),
            ("free-pi", "threshold", "401 unauthorized"),
            ("free-pi", "threshold", "429 insufficient credits"),
            ("free-pi", "threshold", "user denied the request"),
            ("free-pi", "threshold", "secret shield privacy failure"),
            ("free-pi", "threshold", "503 service unavailable"),
            ("free-pi", "threshold", "connection reset by peer"),
            (
                "free-pi",
                "threshold",
                "summarization failed: unknown stop reason",
            ),
        ] {
            assert!(
                !freepi_recovery_eligible(provider, reason, error),
                "unexpected recovery for {provider}/{reason}: {error}"
            );
        }
    }

    #[test]
    fn weighted_chunks_are_bounded_nonempty_and_preserve_order() {
        let weights = [9, 1, 4, 8, 2, 6, 3];
        let ranges = weighted_chunk_ranges(&weights, 3);
        assert_eq!(ranges.len(), 3);
        assert!(ranges.iter().all(|range| !range.is_empty()));
        assert_eq!(ranges.first().unwrap().start, 0);
        assert_eq!(ranges.last().unwrap().end, weights.len());
        assert!(ranges.windows(2).all(|pair| pair[0].end == pair[1].start));

        assert!(weighted_chunk_ranges(&[], 3).is_empty());
        assert!(weighted_chunk_ranges(&weights, 0).is_empty());
        assert_eq!(weighted_chunk_ranges(&weights[..2], 3).len(), 2);
    }
}
