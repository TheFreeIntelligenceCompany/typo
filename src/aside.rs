//! Live "Aside" companion model: streams periodic plain-English progress
//! narrations during long turns and answers ad-hoc user questions (`/aside <q>`
//! or `? <q>`) without interrupting, steering, or mutating the main agent.

use crate::{
    Error,
    catalog::ProviderRegistrations,
    connection::Connection,
    events::Events,
    provider,
    stream::Stream,
    subagent::SubagentManager,
    tasks_loop::{GoalState, TodoList},
};
use json::{JsonValue as Value, array, object};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_INTERVAL_SECS: u64 = 20;
const MIN_INTERVAL_SECS: u64 = 10;
const MAX_INTERVAL_SECS: u64 = 120;
const MAX_QA_HISTORY: usize = 6;

/// Fast/cheap model name substrings preferred when auto-selecting an Aside model.
const CHEAP_MODEL_HINTS: &[&str] = &[
    "haiku",
    "flash-lite",
    "flash",
    "mini",
    "nano",
    "small",
    "fast",
    "deepseek-chat",
    "llama-3.1-8b",
    "qwen-2.5-7b",
];

#[derive(Clone, Debug)]
pub struct AsideConfig {
    pub enabled: bool,
    pub model: Option<(String, String)>,
    pub interval_secs: u64,
}

impl Default for AsideConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            model: None,
            interval_secs: DEFAULT_INTERVAL_SECS,
        }
    }
}

impl AsideConfig {
    pub fn from_settings(settings: &Value) -> Self {
        let enabled = settings["asideEnabled"].as_bool().unwrap_or(false);
        let model = settings["asideModel"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| s.split_once('/'))
            .map(|(p, m)| (p.trim().to_owned(), m.trim().to_owned()));
        let interval_secs = settings["asideIntervalSecs"]
            .as_u64()
            .unwrap_or(DEFAULT_INTERVAL_SECS)
            .clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS);
        Self {
            enabled,
            model,
            interval_secs,
        }
    }
}

/// Live snapshot of what the main agent is doing right now.
#[derive(Clone, Debug, Default)]
pub struct AsideContextSnapshot {
    pub cwd: PathBuf,
    pub working_status: String,
    pub main_model: String,
    pub goal_summary: String,
    pub todos_summary: String,
    pub subagents_summary: String,
    pub token_summary: String,
    pub recent_activity: String,
    pub changed_files: String,
}

impl AsideContextSnapshot {
    pub fn format_for_prompt(&self) -> String {
        let mut out = String::new();
        if !self.main_model.is_empty() {
            out.push_str(&format!("Main model: {}\n", self.main_model));
        }
        if !self.working_status.is_empty() {
            out.push_str(&format!("Current status: {}\n", self.working_status));
        }
        if !self.token_summary.is_empty() {
            out.push_str(&format!("Tokens: {}\n", self.token_summary));
        }
        if !self.goal_summary.is_empty() {
            out.push_str(&format!("Active goal: {}\n", self.goal_summary));
        }
        if !self.todos_summary.is_empty() {
            out.push_str(&format!("Todos:\n{}\n", self.todos_summary));
        }
        if !self.subagents_summary.is_empty() {
            out.push_str(&format!("Subagents:\n{}\n", self.subagents_summary));
        }
        if !self.changed_files.is_empty() {
            out.push_str(&format!("Git changed files:\n{}\n", self.changed_files));
        }
        if !self.recent_activity.is_empty() {
            out.push_str(&format!("Recent transcript activity:\n{}\n", self.recent_activity));
        }
        out
    }
}

/// Shared source handles that allow background Aside threads to inspect the
/// live session without locking or interrupting the main agent worker.
#[derive(Clone)]
pub(crate) struct AsideRuntimeContext {
    pub(crate) cwd: PathBuf,
    pub(crate) providers: ProviderRegistrations,
    pub(crate) fallback_connection: Option<Connection>,
    pub(crate) todos: Arc<Mutex<TodoList>>,
    pub(crate) goal: Arc<Mutex<Option<GoalState>>>,
    pub(crate) subagents: Arc<SubagentManager>,
    pub(crate) live_session: Option<Arc<Mutex<crate::agent::ActiveRun>>>,
    pub(crate) idle_transcript_tail: String,
    pub(crate) idle_token_summary: String,
    pub(crate) main_model_label: String,
    /// What may not go to a model, for comments on a document.
    pub(crate) permissions: crate::permissions::PermissionPolicy,
}

impl AsideRuntimeContext {
    pub(crate) fn capture_snapshot(&self) -> AsideContextSnapshot {
        let working_status = crate::working_indicator::current_phase_summary()
            .unwrap_or_else(|| "Idle".to_owned());

        let goal_summary = {
            let goal_guard = self.goal.lock().unwrap();
            goal_guard
                .as_ref()
                .map(|g| {
                    format!(
                        "{}{}",
                        truncate_chars(&g.objective, 160),
                        g.follow_up().map_or_else(String::new, |at| format!(" ({at})"))
                    )
                })
                .unwrap_or_default()
        };
        let todos_summary = {
            let todo_guard = self.todos.lock().unwrap();
            todo_guard
                .items
                .iter()
                .take(12)
                .map(|item| format!("- [{}] {}", item.status.as_str(), item.title))
                .collect::<Vec<_>>()
                .join("\n")
        };

        let subagents_summary = {
            let records = self.subagents.live_panel_records();
            records
                .iter()
                .take(8)
                .map(|r| {
                    let tool = r
                        .active_tool
                        .as_deref()
                        .map(|t| format!(" · {t}"))
                        .unwrap_or_default();
                    format!(
                        "- {} ({}, {:?}, {} tok){tool}",
                        r.handle, r.role, r.status, r.usage.total_tokens
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let (recent_activity, token_summary, main_model) = if let Some(active) = &self.live_session
        {
            let active_guard = active.lock().unwrap();
            let model_desc = active_guard.model_description();
            let model_label = format!(
                "{}/{}",
                model_desc["provider"].as_str().unwrap_or(""),
                model_desc["id"].as_str().unwrap_or("")
            );
            let session = active_guard.journal.writer.lock().unwrap();
            let (activity, tokens) = summarize_transcript_entries(&session.transcript);
            (activity, tokens, model_label)
        } else {
            (
                self.idle_transcript_tail.clone(),
                self.idle_token_summary.clone(),
                self.main_model_label.clone(),
            )
        };

        let changed_files = capture_git_status(&self.cwd);

        AsideContextSnapshot {
            cwd: self.cwd.clone(),
            working_status,
            main_model,
            goal_summary,
            todos_summary,
            subagents_summary,
            token_summary,
            recent_activity,
            changed_files,
        }
    }
}

#[derive(Clone, Debug)]
struct AsideEntry {
    text: String,
    model: String,
    updated_at: Instant,
}

#[derive(Default)]
struct AsideState {
    config: AsideConfig,
    latest_narration: Option<AsideEntry>,
    latest_qa: Option<(String, String, String, Instant)>,
    qa_history: Vec<(String, String)>,
    in_flight: usize,
    busy_label: Option<String>,
    last_error: Option<String>,
    /// The auto-picked model was refused, so the session model answers from now on.
    use_session_model: bool,
    /// Counts the times the box was cleared: an answer asked for before that is dropped.
    cleared: u64,
}

impl AsideState {
    /// Empty the box, and let no request still running put anything back in it.
    fn clear(&mut self) {
        self.latest_narration = None;
        self.latest_qa = None;
        self.qa_history.clear();
        self.last_error = None;
        self.in_flight = 0;
        self.busy_label = None;
        self.cleared += 1;
    }

    /// A request started when `cleared` was `since` has ended. Whether its result still counts.
    fn finish(&mut self, since: u64) -> bool {
        if self.cleared != since {
            return false;
        }
        self.in_flight = self.in_flight.saturating_sub(1);
        if self.in_flight == 0 {
            self.busy_label = None;
        }
        true
    }
}

pub struct AsideManager {
    state: Mutex<AsideState>,
    dirty: AtomicBool,
    wake: Condvar,
}

impl AsideManager {
    pub fn new(config: AsideConfig) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(AsideState {
                config,
                ..Default::default()
            }),
            dirty: AtomicBool::new(false),
            wake: Condvar::new(),
        })
    }

    pub fn config(&self) -> AsideConfig {
        self.state.lock().unwrap().config.clone()
    }

    pub fn is_enabled(&self) -> bool {
        self.state.lock().unwrap().config.enabled
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut st = self.state.lock().unwrap();
        st.config.enabled = enabled;
        if !enabled {
            st.clear();
        }
        self.dirty.store(true, Ordering::SeqCst);
        self.wake.notify_all();
    }

    pub fn set_model(&self, model: Option<(String, String)>) {
        let mut st = self.state.lock().unwrap();
        st.config.model = model;
        self.dirty.store(true, Ordering::SeqCst);
    }

    pub fn set_interval_secs(&self, secs: u64) {
        let mut st = self.state.lock().unwrap();
        st.config.interval_secs = secs.clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS);
        self.dirty.store(true, Ordering::SeqCst);
        self.wake.notify_all();
    }

    pub fn clear(&self) {
        self.state.lock().unwrap().clear();
        self.dirty.store(true, Ordering::SeqCst);
    }

    /// Publish a direct progress update (e.g. from internal self-build mode)
    /// into the live Aside panel without interrupting the main agent.
    pub fn publish_status(&self, label: impl Into<String>, text: impl Into<String>, active: bool) {
        let mut st = self.state.lock().unwrap();
        let label = label.into();
        st.last_error = None;
        st.latest_narration = Some(AsideEntry {
            text: text.into(),
            model: label.clone(),
            updated_at: Instant::now(),
        });
        st.busy_label = active.then_some(label);
        self.dirty.store(true, Ordering::SeqCst);
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::SeqCst)
    }

    pub fn is_busy(&self) -> bool {
        self.state.lock().unwrap().in_flight > 0
    }

    pub fn has_visible_content(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.config.enabled
            || st.in_flight > 0
            || st.latest_qa.is_some()
            || st.latest_narration.is_some()
            || st.last_error.is_some()
    }

    /// Spawn a detached background narrator thread for the duration of one turn.
    /// Exits cleanly as soon as `done` becomes `true` without blocking turn completion.
    pub(crate) fn spawn_turn_narrator(
        self: &Arc<Self>,
        ctx: AsideRuntimeContext,
        done: Arc<AtomicBool>,
    ) {
        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("typo-aside-narrator".into())
            .spawn(move || {
                // First check happens quickly (8-12s) so long thinking pauses
                // immediately show a reassuring status update.
                let initial_wait = Duration::from_secs(
                    mgr.config().interval_secs.min(12).max(6),
                );
                if !wait_or_done(&mgr, &done, initial_wait) {
                    return;
                }
                while !done.load(Ordering::SeqCst) {
                    let cfg = mgr.config();
                    if cfg.enabled {
                        mgr.run_narration_once(&ctx, Some(&done));
                    }
                    let wait = Duration::from_secs(cfg.interval_secs);
                    if !wait_or_done(&mgr, &done, wait) {
                        break;
                    }
                }
            });
    }

    /// Trigger an immediate status narration on a background thread.
    pub(crate) fn narrate_async(self: &Arc<Self>, ctx: AsideRuntimeContext) {
        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("typo-aside-status".into())
            .spawn(move || {
                mgr.run_narration_once(&ctx, None);
            });
    }

    /// Ask the Aside model a question on a background thread without
    /// interrupting the main agent.
    pub(crate) fn ask_async(self: &Arc<Self>, ctx: AsideRuntimeContext, question: String) {
        let q = crate::interactive::strip_ansi_and_controls(question.trim(), false);
        if q.is_empty() {
            return;
        }
        let since = {
            let mut st = self.state.lock().unwrap();
            st.in_flight += 1;
            st.busy_label = Some(format!("Answering: {}", truncate_chars(&q, 48)));
            st.last_error = None;
            st.latest_qa = Some((
                q.clone(),
                "Thinking...".to_owned(),
                String::new(),
                Instant::now(),
            ));
            st.cleared
        };
        self.dirty.store(true, Ordering::SeqCst);

        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("typo-aside-ask".into())
            .spawn(move || {
                let outcome = mgr.run_question(&ctx, &q);
                let mut st = mgr.state.lock().unwrap();
                if !st.finish(since) {
                    return;
                }
                match outcome {
                    Ok((answer, model_label)) => {
                        st.last_error = None;
                        st.latest_qa = Some((q.clone(), answer.clone(), model_label, Instant::now()));
                        st.qa_history.push((q, answer));
                        if st.qa_history.len() > MAX_QA_HISTORY {
                            let excess = st.qa_history.len() - MAX_QA_HISTORY;
                            st.qa_history.drain(0..excess);
                        }
                    }
                    // The question stays on screen, with the failure as its answer.
                    Err(err) => {
                        st.latest_qa = Some((q, failure_text(&err.to_string()), String::new(), Instant::now()));
                    }
                }
                mgr.dirty.store(true, Ordering::SeqCst);
            });
    }

    /// Notify any waiting narrator thread that the turn finished.
    pub fn notify_turn_end(&self) {
        self.wake.notify_all();
    }

    fn run_narration_once(&self, ctx: &AsideRuntimeContext, done: Option<&AtomicBool>) {
        if done.is_some_and(|d| d.load(Ordering::SeqCst)) {
            return;
        }
        let since = {
            let mut st = self.state.lock().unwrap();
            if st.in_flight > 0 {
                return;
            }
            st.in_flight += 1;
            st.busy_label = Some("Summarizing progress...".to_owned());
            st.cleared
        };
        self.dirty.store(true, Ordering::SeqCst);

        let cfg = self.config();
        let snapshot = ctx.capture_snapshot();
        let result = {
            let system = "You are a concise, calm progress narrator watching an AI coding agent work in a terminal. Give a 1-2 sentence plain-English update on what the agent is currently doing, what files/tests changed recently, and whether it looks healthy or stalled. Keep it under 220 characters. No markdown formatting or bullet lists.";
            let user_msg = format!(
                "Summarize what the main coding agent is currently doing based on this live telemetry:\n\n{}",
                snapshot.format_for_prompt()
            );
            self.ask(&cfg, ctx, system, &user_msg, 180)
        };

        let mut st = self.state.lock().unwrap();
        if !st.finish(since) {
            return;
        }
        match result {
            Ok((text, model)) => {
                st.last_error = None;
                st.latest_narration = Some(AsideEntry {
                    text,
                    model,
                    updated_at: Instant::now(),
                });
            }
            Err(err) => {
                st.last_error = Some(failure_text(&err.to_string()));
            }
        }
        self.dirty.store(true, Ordering::SeqCst);
    }

    fn run_question(
        &self,
        ctx: &AsideRuntimeContext,
        question: &str,
    ) -> Result<(String, String), Error> {
        let cfg = self.config();
        let snapshot = ctx.capture_snapshot();
        let history = self.state.lock().unwrap().qa_history.clone();

        let system = "You are the 'Aside' companion assistant in Typo. The user is asking a side question while the main coding agent works in the background. Answer directly, accurately, and concisely (2-4 sentences max, plain text) using the live telemetry below. Do not claim to have edited files or interrupted the main agent.";
        let mut user_msg = format!(
            "Live telemetry of the main coding agent:\n{}\n",
            snapshot.format_for_prompt()
        );
        if !history.is_empty() {
            user_msg.push_str("\nPrevious Aside Q&A:\n");
            for (pq, pa) in &history {
                user_msg.push_str(&format!("Q: {pq}\nA: {pa}\n"));
            }
        }
        user_msg.push_str(&format!("\nUser's side question: {question}"));

        self.ask(&cfg, ctx, system, &user_msg, 400)
    }

    /// One Aside request: the reply and the model that wrote it. A model the person chose is
    /// never swapped; an auto-picked one that fails gives way to the session model.
    fn ask(
        &self,
        cfg: &AsideConfig,
        ctx: &AsideRuntimeContext,
        system: &str,
        user: &str,
        limit: u64,
    ) -> Result<(String, String), Error> {
        let session = ctx.fallback_connection.clone().filter(|_| cfg.model.is_none());
        let first = match &session {
            Some(conn) if self.state.lock().unwrap().use_session_model => conn.clone(),
            _ => resolve_aside_connection(cfg, ctx)?,
        };
        let second = session.filter(|s| (&s.provider, &s.model) != (&first.provider, &first.model));
        let (reply, used_second) = try_in_turn(first, second, |conn| {
            let text = run_one_shot(conn, system, user, limit)?;
            let clean = crate::interactive::strip_ansi_and_controls(&collapse_whitespace(&text), false);
            Ok((clean, short_model_label(conn)))
        });
        if used_second && reply.is_ok() {
            self.state.lock().unwrap().use_session_model = true;
        }
        reply
    }

    /// Render the compact Aside panel lines to place above the prompt box.
    pub fn render_panel_lines(&self, width: usize) -> Vec<String> {
        let st = self.state.lock().unwrap();
        let has_content = st.config.enabled
            || st.in_flight > 0
            || st.latest_qa.is_some()
            || st.latest_narration.is_some()
            || st.last_error.is_some();
        if !has_content || width < 24 {
            return Vec::new();
        }

        let inner_w = width.saturating_sub(4).max(16);
        let model_tag = st
            .latest_qa
            .as_ref()
            .map(|(_, _, m, _)| m.as_str())
            .filter(|m| !m.is_empty())
            .or_else(|| st.latest_narration.as_ref().map(|e| e.model.as_str()))
            .map(str::to_owned)
            .or_else(|| {
                st.config
                    .model
                    .as_ref()
                    .map(|(_, m)| m.clone())
            })
            .unwrap_or_else(|| "auto".to_owned());

        let age_tag = if st.in_flight > 0 {
            format!(" · {}", st.busy_label.as_deref().unwrap_or("updating..."))
        } else if let Some(ref n) = st.latest_narration {
            format!(" · {}s ago", n.updated_at.elapsed().as_secs())
        } else {
            String::new()
        };

        let raw_title = format!(" Aside ({model_tag}{age_tag}) · ? <q> to ask ");
        let title = crate::session_picker::clipped_ellipsis(&raw_title, width.saturating_sub(3));
        let top_fill = width.saturating_sub(crate::width::visible_width(&title) + 3);
        let mut lines = Vec::new();
        lines.push(crate::canvas::border_accent(&format!(
            "╭─{title}{}╮",
            "─".repeat(top_fill)
        )));

        let push_wrapped = |lines: &mut Vec<String>, text: &str, style: fn(&str) -> String, max_rows: usize| {
            let safe = crate::interactive::strip_ansi_and_controls(text, false);
            for chunk in wrap_plain(&safe, inner_w).into_iter().take(max_rows) {
                let clipped = crate::session_picker::clipped_ellipsis(&chunk, inner_w);
                let pad = inner_w.saturating_sub(crate::width::visible_width(&clipped));
                lines.push(format!(
                    "{} {}{} {}",
                    crate::canvas::border_accent("│"),
                    style(&clipped),
                    " ".repeat(pad),
                    crate::canvas::border_accent("│")
                ));
            }
        };

        if let Some(ref nar) = st.latest_narration {
            push_wrapped(&mut lines, &nar.text, |s| s.to_owned(), 2);
        } else if st.config.enabled && st.in_flight == 0 && st.latest_qa.is_none() {
            push_wrapped(
                &mut lines,
                "Listening — live updates will stream here during active turns.",
                crate::canvas::muted,
                1,
            );
        }

        if let Some((ref q, ref a, _, _)) = st.latest_qa {
            push_wrapped(&mut lines, &format!("Q: {q}"), crate::canvas::accent, 1);
            if a.starts_with(FAILED) {
                push_wrapped(&mut lines, a, crate::canvas::warning, 3);
                push_wrapped(&mut lines, WAY_OUT, crate::canvas::muted, 2);
            } else {
                push_wrapped(&mut lines, &format!("A: {a}"), |s| s.to_owned(), 3);
            }
        }

        if let Some(ref err) = st.last_error {
            push_wrapped(&mut lines, err, crate::canvas::warning, 3);
            push_wrapped(&mut lines, WAY_OUT, crate::canvas::muted, 2);
        }

        // On its own edge: a model name and what is being answered can fill the title.
        let hide = if st.config.enabled {
            " /aside off to hide "
        } else if width >= 32 {
            " Esc · /aside clear to hide "
        } else {
            " /aside clear to hide "
        };
        let hide = if crate::width::visible_width(hide) + 3 <= width { hide } else { "" };
        lines.push(crate::canvas::border_accent(&format!(
            "╰─{hide}{}╯",
            "─".repeat(width.saturating_sub(3 + crate::width::visible_width(hide)))
        )));
        lines
    }
}

const FAILED: &str = "Aside error: ";
const WAY_OUT: &str = "/aside model to choose another";

/// A failed request in words: the provider's own message instead of its JSON.
fn failure_text(error: &str) -> String {
    let said = error.find('{').and_then(|at| {
        let body = json::parse(&error[at..]).ok()?;
        let said = body["message"].as_str().or(body["error"]["message"].as_str())?;
        Some(format!("{}{said}", &error[..at]))
    });
    let text = said.as_deref().unwrap_or(error);
    format!("{FAILED}{}", crate::interactive::strip_ansi_and_controls(text, false))
}

/// Run `first`; if it fails, `second`. Says whether the second one was used.
fn try_in_turn<C, T>(first: C, second: Option<C>, run: impl Fn(&C) -> Result<T, Error>) -> (Result<T, Error>, bool) {
    match (run(&first), second) {
        (Err(_), Some(second)) => (run(&second), true),
        (result, _) => (result, false),
    }
}

fn wait_or_done(mgr: &AsideManager, done: &AtomicBool, dur: Duration) -> bool {
    let deadline = Instant::now() + dur;
    let mut guard = mgr.state.lock().unwrap();
    while !done.load(Ordering::SeqCst) {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return true;
        }
        let (next, timeout) = mgr.wake.wait_timeout(guard, rem).unwrap();
        guard = next;
        if timeout.timed_out() {
            return !done.load(Ordering::SeqCst);
        }
    }
    false
}

/// Resolve the configured small/cheap Aside model, or auto-pick a fast model
/// from the user's authenticated catalog, falling back to the session connection.
pub(crate) fn resolve_aside_connection(
    cfg: &AsideConfig,
    ctx: &AsideRuntimeContext,
) -> Result<Connection, Error> {
    if let Ok(models) = crate::catalog::available(&ctx.providers) {
        if let Some((ref p, ref m)) = cfg.model
            && let Some(found) = models.iter().find(|entry| {
                entry["provider"]
                    .as_str()
                    .is_some_and(|ep| ep.eq_ignore_ascii_case(p))
                    && entry["id"]
                        .as_str()
                        .is_some_and(|em| em.eq_ignore_ascii_case(m))
            })
            && let Ok(conn) = Connection::catalog_model(found, &ctx.providers)
        {
            return Ok(conn);
        }

        // Auto-pick a cheap/fast model, preferring the active provider first.
        let active_provider = ctx
            .fallback_connection
            .as_ref()
            .map(|c| c.provider.as_str());
        for hint in CHEAP_MODEL_HINTS {
            if let Some(ap) = active_provider
                && let Some(found) = models.iter().find(|entry| {
                    entry["provider"].as_str() == Some(ap)
                        && entry["id"]
                            .as_str()
                            .is_some_and(|id| id.to_ascii_lowercase().contains(hint))
                })
                && let Ok(conn) = Connection::catalog_model(found, &ctx.providers)
            {
                return Ok(conn);
            }
        }
        for hint in CHEAP_MODEL_HINTS {
            if let Some(found) = models.iter().find(|entry| {
                entry["id"]
                    .as_str()
                    .is_some_and(|id| id.to_ascii_lowercase().contains(hint))
            }) && let Ok(conn) = Connection::catalog_model(found, &ctx.providers)
            {
                return Ok(conn);
            }
        }
    }
    ctx.fallback_connection.clone().ok_or_else(|| {
        "No authenticated model available for Aside. Run /aside model or /setup.".into()
    })
}

fn short_model_label(conn: &Connection) -> String {
    conn.model
        .rsplit('/')
        .next()
        .unwrap_or(&conn.model)
        .to_owned()
}

pub(crate) fn run_one_shot(
    conn: &Connection,
    system: &str,
    user_prompt: &str,
    output_limit: u64,
) -> Result<String, Error> {
    Ok(run_one_shot_stopped(conn, system, user_prompt, output_limit)?.0)
}

/// `run_one_shot`, also saying whether the reply ran into its limit and is only a part.
pub(crate) fn run_one_shot_stopped(
    conn: &Connection,
    system: &str,
    user_prompt: &str,
    output_limit: u64,
) -> Result<(String, bool), Error> {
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
    let (reply, reason) = provider::complete(conn, &messages, &defs, &options, &mut stream, &sink)?;
    let cut = reason == "length" || reply["stopReason"] == "length";
    let text = extract_reply_text(&reply);
    if text.trim().is_empty() {
        return Err("Aside model returned an empty response.".into());
    }
    Ok((text, cut))
}

pub(crate) fn extract_reply_text(reply: &Value) -> String {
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
                    out.push(' ');
                }
                out.push_str(t);
            }
        }
        return out;
    }
    String::new()
}

pub fn summarize_transcript_entries(transcript: &[Value]) -> (String, String) {
    let mut input_tok: u64 = 0;
    let mut output_tok: u64 = 0;
    let mut cache_read: u64 = 0;
    let mut items: Vec<String> = Vec::new();

    for entry in transcript {
        if entry["type"].as_str() != Some("message") {
            continue;
        }
        let msg = &entry["message"];
        if msg["usage"].is_object() {
            input_tok = input_tok.saturating_add(msg["usage"]["input"].as_u64().unwrap_or(0));
            output_tok = output_tok.saturating_add(msg["usage"]["output"].as_u64().unwrap_or(0));
            cache_read = cache_read.saturating_add(msg["usage"]["cacheRead"].as_u64().unwrap_or(0));
        }
    }

    for entry in transcript.iter().rev().take(24).collect::<Vec<_>>().into_iter().rev() {
        if entry["type"].as_str() != Some("message") {
            continue;
        }
        let msg = &entry["message"];
        match msg["role"].as_str() {
            Some("user") => {
                let t = extract_content_preview(&msg["content"], 120);
                if !t.is_empty() {
                    items.push(format!("user: {t}"));
                }
            }
            Some("assistant") => {
                let mut parts = Vec::new();
                if msg["content"].is_array() {
                    for b in msg["content"].members() {
                        match b["type"].as_str() {
                            Some("toolCall") => {
                                let name = b["name"].as_str().unwrap_or("tool");
                                let target = b["arguments"]["path"]
                                    .as_str()
                                    .or_else(|| b["arguments"]["command"].as_str())
                                    .or_else(|| b["arguments"]["agent"].as_str())
                                    .unwrap_or("");
                                if target.is_empty() {
                                    parts.push(format!("call {name}"));
                                } else {
                                    parts.push(format!("call {name}({})", truncate_chars(target, 60)));
                                }
                            }
                            Some("text") => {
                                if let Some(t) = b["text"].as_str() {
                                    let clean = collapse_whitespace(t);
                                    if !clean.is_empty() {
                                        parts.push(truncate_chars(&clean, 120));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    let t = extract_content_preview(&msg["content"], 120);
                    if !t.is_empty() {
                        parts.push(t);
                    }
                }
                if !parts.is_empty() {
                    items.push(format!("assistant: {}", parts.join("; ")));
                }
            }
            Some("toolResult") => {
                let name = msg["toolName"].as_str().unwrap_or("tool");
                let err = if msg["isError"] == true { " [ERROR]" } else { "" };
                let preview = extract_content_preview(&msg["content"], 90);
                items.push(format!("tool {name}{err}: {preview}"));
            }
            _ => {}
        }
    }

    if items.len() > 14 {
        items.drain(0..items.len() - 14);
    }
    let token_summary = format!(
        "in={}, out={}, cache_read={}",
        fmt_tok(input_tok),
        fmt_tok(output_tok),
        fmt_tok(cache_read)
    );
    (items.join("\n"), token_summary)
}

fn extract_content_preview(content: &Value, max_chars: usize) -> String {
    if let Some(s) = content.as_str() {
        return truncate_chars(&collapse_whitespace(s), max_chars);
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
        return truncate_chars(&collapse_whitespace(&buf), max_chars);
    }
    String::new()
}

fn capture_git_status(cwd: &PathBuf) -> String {
    let Ok(out) = Command::new("git")
        .args(["status", "--short"])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().take(20).collect();
    if lines.is_empty() {
        "clean working tree".to_owned()
    } else {
        lines.join("\n")
    }
}

fn fmt_tok(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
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

fn wrap_plain(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for word in text.split_whitespace() {
        let w = crate::width::visible_width(word);
        if cur_w == 0 {
            if w <= width {
                cur.push_str(word);
                cur_w = w;
            } else {
                lines.push(crate::session_picker::clipped_ellipsis(word, width));
                cur_w = 0;
            }
        } else if cur_w + 1 + w <= width {
            cur.push(' ');
            cur.push_str(word);
            cur_w += 1 + w;
        } else {
            lines.push(std::mem::take(&mut cur));
            if w <= width {
                cur.push_str(word);
                cur_w = w;
            } else {
                lines.push(crate::session_picker::clipped_ellipsis(word, width));
                cur_w = 0;
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parses_settings_and_clamps_interval() {
        let cfg = AsideConfig::from_settings(&object! {
            asideEnabled: true,
            asideModel: "anthropic/claude-haiku-4-5",
            asideIntervalSecs: 3
        });
        assert!(cfg.enabled);
        assert_eq!(
            cfg.model,
            Some(("anthropic".to_owned(), "claude-haiku-4-5".to_owned()))
        );
        assert_eq!(cfg.interval_secs, MIN_INTERVAL_SECS);
    }

    #[test]
    fn renders_panel_when_enabled_or_has_qa() {
        let mgr = AsideManager::new(AsideConfig {
            enabled: true,
            model: Some(("anthropic".into(), "claude-haiku-4-5".into())),
            interval_secs: 20,
        });
        let lines = mgr.render_panel_lines(80);
        assert!(lines.len() >= 3);
        assert!(lines[0].contains("Aside (claude-haiku-4-5"));
    }

    #[test]
    fn the_box_says_how_to_hide_it_and_off_drops_a_late_answer() {
        let mgr = AsideManager::new(AsideConfig { enabled: false, model: None, interval_secs: 20 });
        let ask = || {
            let mut st = mgr.state.lock().unwrap();
            st.in_flight += 1;
            st.latest_qa = Some(("q".into(), "Thinking...".into(), String::new(), Instant::now()));
            st.cleared
        };
        let since = ask();
        for width in [24, 25, 40, 100] {
            let lines = mgr.render_panel_lines(width);
            assert_eq!(lines.last().unwrap().contains("/aside clear to hide"), width >= 25, "{lines:?}");
            assert!(lines.iter().all(|line| crate::width::visible_width(line) == width), "{lines:?}");
        }
        mgr.set_enabled(false);
        assert!(!mgr.has_visible_content() && mgr.render_panel_lines(80).is_empty());
        // A question asked after that is not ended by the answer to the first one.
        let next = ask();
        let mut st = mgr.state.lock().unwrap();
        assert!(!st.finish(since) && st.in_flight == 1);
        assert!(st.finish(next) && st.in_flight == 0);
    }

    #[test]
    fn a_refused_first_model_gives_way_to_the_second() {
        let refuse = |model: &&str| if *model == "auto" { Err(Error::from("402")) } else { Ok(model.to_string()) };
        let (reply, second) = try_in_turn("auto", Some("session"), refuse);
        assert_eq!((reply.unwrap().as_str(), second), ("session", true));
        assert!(try_in_turn("auto", None, refuse).0.is_err());
        assert_eq!(
            failure_text(r#"402: {"message":"Not in your plan","type":"x"}"#),
            "Aside error: 402: Not in your plan"
        );
    }

    #[test]
    fn summarizes_transcript_tokens_and_tool_calls() {
        let entries = vec![
            object! {
                type: "message",
                message: {
                    role: "assistant",
                    usage: { input: 1200, output: 300, cacheRead: 5000 },
                    content: [{ type: "toolCall", name: "edit", arguments: { path: "src/main.rs" } }]
                }
            },
            object! {
                type: "message",
                message: {
                    role: "toolResult",
                    toolName: "edit",
                    isError: false,
                    content: [{ type: "text", text: "Edited (+5 -2)" }]
                }
            },
        ];
        let (activity, tokens) = summarize_transcript_entries(&entries);
        assert!(activity.contains("call edit(src/main.rs)"));
        assert!(tokens.contains("in=1.2k"));
        assert!(tokens.contains("out=300"));
        assert!(tokens.contains("cache_read=5.0k"));
    }

    #[test]
    fn concise_headline_strips_conversational_filler() {
        assert_eq!(
            concise_headline("Please read this: Read ~/.config/herdr-app/AGENTS.md, then tell me what you can change"),
            "Read ~/.config/herdr-app/AGENTS.md, then tell me what you can change"
        );
        assert_eq!(
            concise_headline("Can you please fix the login timeout bug?"),
            "Fix the login timeout bug?"
        );
    }

    #[test]
    fn parse_todo_reconcile_updates_handles_fenced_json_and_monotonically_advances() {
        let raw = "```json\n[{\"id\":\"t1\",\"status\":\"done\"},{\"id\":\"t2\",\"status\":\"in_progress\"},{\"id\":\"t3\",\"status\":\"pending\"}]\n```";
        let updates = parse_todo_updates(raw);
        assert_eq!(updates.len(), 3);
        let mut list = TodoList::default();
        list.execute(&object! {
            action: "set",
            items: [
                { title: "One", status: "in_progress" },
                { title: "Two", status: "pending" },
                { title: "Three", status: "done" }
            ]
        })
        .unwrap();
        let changed = apply_monotonic_todo_updates(&mut list, &updates);
        assert!(changed);
        assert_eq!(list.items[0].status, crate::tasks_loop::TodoStatus::Done);
        assert_eq!(list.items[1].status, crate::tasks_loop::TodoStatus::InProgress);
        // Never downgrades an already-done item back to pending.
        assert_eq!(list.items[2].status, crate::tasks_loop::TodoStatus::Done);
    }
}

/// Shared fast-model context registered by the interactive session so background
/// summary helpers (subagent summaries in `/panel`, concise composer border
/// titles) can run non-blocking one-shot summaries on the fastest available model.
static FAST_CONTEXT: LazyLock<Mutex<Option<(AsideConfig, AsideRuntimeContext)>>> =
    LazyLock::new(|| Mutex::new(None));

pub(crate) fn register_fast_context(cfg: AsideConfig, ctx: AsideRuntimeContext) {
    if let Ok(mut slot) = FAST_CONTEXT.lock() {
        *slot = Some((cfg, ctx));
    }
}

#[derive(Clone, Debug)]
struct CachedSubagentSummary {
    text: Option<String>,
    tool_count: usize,
    transcript_len: usize,
    was_working: bool,
    updated_at: Option<Instant>,
    in_flight: bool,
}

static SUBAGENT_SUMMARIES: LazyLock<Mutex<HashMap<String, CachedSubagentSummary>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const SUBAGENT_SUMMARY_REFRESH: Duration = Duration::from_secs(20);

/// Return the cached fast-model summary for a subagent (if any) and trigger a
/// non-blocking background refresh when missing or stale.
pub(crate) fn subagent_summary_for(
    record: &crate::subagent::SubagentRecord,
) -> Option<(Option<String>, bool)> {
    let working = matches!(
        record.status,
        crate::subagent::SubagentStatus::Running | crate::subagent::SubagentStatus::Queued
    );
    let tool_count = record.tool_calls.len();
    let transcript_len = record.transcript.len()
        + record.final_output.as_deref().map_or(0, str::len);

    let (fast_ctx, cached_text, should_spawn, is_loading) = {
        let fast_ctx = FAST_CONTEXT
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let Some(fast_ctx) = fast_ctx else {
            return None;
        };
        let Ok(mut map) = SUBAGENT_SUMMARIES.lock() else {
            return None;
        };
        let entry = map
            .entry(record.id.clone())
            .or_insert_with(|| CachedSubagentSummary {
                text: None,
                tool_count: 0,
                transcript_len: 0,
                was_working: working,
                updated_at: None,
                in_flight: false,
            });
        let changed = entry.tool_count != tool_count
            || entry.transcript_len != transcript_len
            || entry.was_working != working;
        let stale = entry
            .updated_at
            .is_none_or(|t| t.elapsed() >= SUBAGENT_SUMMARY_REFRESH);
        let needs_refresh = !entry.in_flight
            && (entry.text.is_none() || (changed && (!working || stale)));
        if needs_refresh {
            entry.in_flight = true;
            entry.tool_count = tool_count;
            entry.transcript_len = transcript_len;
            entry.was_working = working;
        }
        (fast_ctx, entry.text.clone(), needs_refresh, entry.in_flight)
    };

    if should_spawn {
        let id = record.id.clone();
        let role = record.role.clone();
        let status = record.status.as_str().to_owned();
        let task: String = crate::feedback::redact_text(&record.task)
            .chars()
            .take(600)
            .collect();
        let recent_steps: String = record
            .tool_calls
            .iter()
            .rev()
            .take(8)
            .rev()
            .map(|t| {
                format!(
                    "- [{}] {} {}",
                    t.status,
                    t.name,
                    crate::feedback::redact_text(&t.summary)
                        .chars()
                        .take(100)
                        .collect::<String>()
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let tail_raw = if !record.transcript.trim().is_empty() {
            record.transcript.as_str()
        } else {
            record.final_output.as_deref().unwrap_or("")
        };
        let tail_chars: Vec<char> = crate::feedback::redact_text(tail_raw).chars().collect();
        let tail: String = tail_chars
            [tail_chars.len().saturating_sub(700)..]
            .iter()
            .collect();
        let (cfg, ctx) = fast_ctx;
        let _ = std::thread::Builder::new()
            .name("typo-subagent-summary".into())
            .spawn(move || {
                let result = resolve_aside_connection(&cfg, &ctx).and_then(|conn| {
                    let system = "You write ultra-concise live status summaries for a coding subagent.\n\
                                  Reply in 1-2 short plain-English sentences (under 30 words total) explaining WHAT the agent is currently accomplishing or just finished.\n\
                                  Focus on high-level intent and progress—do NOT list shell commands, file paths, or step-by-step tool calls.";
                    let prompt = format!(
                        "Subagent: {role} ({status})\nTask: {task}\n\nRecent steps:\n{recent_steps}\n\nLatest output:\n{tail}"
                    );
                    run_one_shot(&conn, system, &prompt, 120)
                });
                if let Ok(mut map) = SUBAGENT_SUMMARIES.lock()
                    && let Some(entry) = map.get_mut(&id)
                {
                    entry.in_flight = false;
                    entry.updated_at = Some(Instant::now());
                    if let Ok(text) = result {
                        let cleaned = text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if !cleaned.is_empty() {
                            entry.text = Some(cleaned);
                        }
                    }
                }
            });
    }

    Some((cached_text, is_loading))
}

#[derive(Clone, Debug)]
struct CachedSessionHeadline {
    text: Option<String>,
    source_len: usize,
    updated_at: Option<Instant>,
    in_flight: bool,
}

static SESSION_HEADLINES: LazyLock<Mutex<HashMap<String, CachedSessionHeadline>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const SESSION_HEADLINE_REFRESH: Duration = Duration::from_secs(45);

/// Strip conversational lead-in filler from a raw user prompt so fallback titles
/// on the composer rule read cleanly even before the fast model replies.
pub(crate) fn concise_headline(raw: &str) -> String {
    let mut s = raw.trim();
    for prefix in [
        "please read this:",
        "please read this ",
        "please ",
        "can you please ",
        "could you please ",
        "can you ",
        "could you ",
        "hey, ",
        "hi, ",
    ] {
        if s.len() > prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            s = s[prefix.len()..].trim_start();
        }
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {
            format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
        }
        _ => s.to_owned(),
    }
}

/// Return a cached concise 3-7 word AI summary of what's happening in the
/// session (refreshed asynchronously on the fastest available model).
pub(crate) fn session_headline_for(session_key: &str, recent_context: &str) -> Option<String> {
    let source_len = recent_context.len();
    if source_len == 0 {
        return None;
    }
    let (fast_ctx, cached, should_spawn) = {
        let fast_ctx = FAST_CONTEXT.lock().ok().and_then(|g| g.clone());
        let Ok(mut map) = SESSION_HEADLINES.lock() else {
            return None;
        };
        let entry = map
            .entry(session_key.to_owned())
            .or_insert_with(|| CachedSessionHeadline {
                text: None,
                source_len: 0,
                updated_at: None,
                in_flight: false,
            });
        let changed = entry.source_len != source_len;
        let stale = entry
            .updated_at
            .is_none_or(|t| t.elapsed() >= SESSION_HEADLINE_REFRESH);
        let needs_refresh = fast_ctx.is_some()
            && !entry.in_flight
            && (entry.text.is_none() || (changed && stale));
        if needs_refresh {
            entry.in_flight = true;
            entry.source_len = source_len;
        }
        (fast_ctx, entry.text.clone(), needs_refresh)
    };

    if should_spawn
        && let Some((cfg, ctx)) = fast_ctx
    {
        let key = session_key.to_owned();
        let redacted: String = crate::feedback::redact_text(recent_context)
            .chars()
            .take(1200)
            .collect();
        let _ = std::thread::Builder::new()
            .name("typo-session-headline".into())
            .spawn(move || {
                let result = resolve_aside_connection(&cfg, &ctx).and_then(|conn| {
                    let system = "Write a concise 3-7 word status title summarizing what is currently happening in this coding session.\n\
                                  Output ONLY the title—no quotes, no prefix, no trailing period, no file paths or step-by-step details.";
                    run_one_shot(&conn, system, &redacted, 32)
                });
                if let Ok(mut map) = SESSION_HEADLINES.lock()
                    && let Some(entry) = map.get_mut(&key)
                {
                    entry.in_flight = false;
                    entry.updated_at = Some(Instant::now());
                    if let Ok(text) = result {
                        let cleaned = text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '.'));
                        if !cleaned.is_empty() {
                            entry.text = Some(cleaned.chars().take(64).collect());
                        }
                    }
                }
            });
    }

    cached
}

#[derive(Default)]
struct TodoReconcileGate {
    in_flight: bool,
    last_run: Option<Instant>,
}

static TODO_RECONCILE_GATE: LazyLock<Mutex<TodoReconcileGate>> =
    LazyLock::new(|| Mutex::new(TodoReconcileGate::default()));

const TODO_RECONCILE_COOLDOWN: Duration = Duration::from_secs(15);

fn parse_todo_updates(raw: &str) -> Vec<(String, crate::tasks_loop::TodoStatus)> {
    let trimmed = raw.trim();
    let candidate = if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']'))
        && end > start
    {
        &trimmed[start..=end]
    } else {
        trimmed
    };
    let Ok(parsed) = json::parse(candidate) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in parsed.members() {
        let Some(id) = item["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(status_raw) = item["status"].as_str() else {
            continue;
        };
        if let Ok(status) = crate::tasks_loop::TodoStatus::parse(status_raw) {
            out.push((id.to_owned(), status));
        }
    }
    out
}

/// Apply reconciled statuses monotonically (`pending -> in_progress -> done`),
/// never downgrading an already-`done` item.
fn apply_monotonic_todo_updates(
    list: &mut TodoList,
    updates: &[(String, crate::tasks_loop::TodoStatus)],
) -> bool {
    use crate::tasks_loop::TodoStatus;
    let rank = |s: TodoStatus| match s {
        TodoStatus::Pending => 0u8,
        TodoStatus::InProgress => 1,
        TodoStatus::Done => 2,
        TodoStatus::Blocked => 1,
    };
    let mut changed = false;
    for (id, next_status) in updates {
        if let Some(item) = list.items.iter_mut().find(|i| i.id == *id)
            && rank(*next_status) > rank(item.status)
        {
            item.status = *next_status;
            changed = true;
        }
    }
    changed
}

/// Automatically reconcile unfinished todos in the background using the fastest
/// available model so todos reliably advance even when the main model forgets
/// to call the `todo` tool.
pub(crate) fn reconcile_todos_async(
    todos: Arc<Mutex<TodoList>>,
    subagents: Arc<SubagentManager>,
    recent_activity: String,
    force: bool,
) {
    let items_snapshot: Vec<(String, String, String)> = {
        let guard = todos.lock().unwrap();
        let has_unfinished = guard.items.iter().any(|i| {
            matches!(
                i.status,
                crate::tasks_loop::TodoStatus::Pending | crate::tasks_loop::TodoStatus::InProgress
            )
        });
        if !has_unfinished {
            return;
        }
        guard
            .items
            .iter()
            .map(|i| (i.id.clone(), i.status.as_str().to_owned(), i.title.clone()))
            .collect()
    };

    let Some((cfg, ctx)) = FAST_CONTEXT.lock().ok().and_then(|g| g.clone()) else {
        return;
    };

    {
        let Ok(mut gate) = TODO_RECONCILE_GATE.lock() else {
            return;
        };
        if gate.in_flight {
            return;
        }
        if !force
            && gate
                .last_run
                .is_some_and(|t| t.elapsed() < TODO_RECONCILE_COOLDOWN)
        {
            return;
        }
        gate.in_flight = true;
    }

    let subagents_text: String = subagents
        .snapshot()
        .records
        .iter()
        .rev()
        .take(12)
        .rev()
        .map(|r| {
            let tail = r
                .final_output
                .as_deref()
                .or(r.active_tool.as_deref())
                .unwrap_or("");
            let tail: String = crate::feedback::redact_text(tail)
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(140)
                .collect();
            format!("- {} ({}) [{}]: {}", r.role, r.handle, r.status.as_str(), tail)
        })
        .collect::<Vec<_>>()
        .join("\n");

    let todos_text: String = items_snapshot
        .iter()
        .map(|(id, st, title)| format!("- [{id}] ({st}) {title}"))
        .collect::<Vec<_>>()
        .join("\n");

    let recent_redacted: String = crate::feedback::redact_text(&recent_activity)
        .chars()
        .take(2500)
        .collect();

    let _ = std::thread::Builder::new()
        .name("typo-todo-reconcile".into())
        .spawn(move || {
            let result = resolve_aside_connection(&cfg, &ctx).and_then(|conn| {
                let system = "You reconcile a coding session's todo list against what has actually happened.\n\
                              Given the current todos, subagent statuses, and recent activity, return ONLY a JSON array of items whose status should advance to `in_progress` or `done`, e.g.:\n\
                              [{\"id\":\"t1\",\"status\":\"done\"},{\"id\":\"t2\",\"status\":\"in_progress\"}]\n\
                              Only mark an item `done` when there is clear evidence it finished (e.g. a subagent finished/committed it or the activity confirms completion). Return `[]` if no changes are clearly evidenced. Output ONLY valid JSON.";
                let prompt = format!(
                    "Current todos:\n{todos_text}\n\nSubagents:\n{subagents_text}\n\nRecent activity:\n{recent_redacted}"
                );
                run_one_shot(&conn, system, &prompt, 256)
            });

            if let Ok(reply) = result {
                let updates = parse_todo_updates(&reply);
                if !updates.is_empty() {
                    let mut guard = todos.lock().unwrap();
                    let _ = apply_monotonic_todo_updates(&mut guard, &updates);
                }
            }

            if let Ok(mut gate) = TODO_RECONCILE_GATE.lock() {
                gate.in_flight = false;
                gate.last_run = Some(Instant::now());
            }
        });
}
