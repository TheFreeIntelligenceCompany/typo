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
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_INTERVAL_SECS: u64 = 20;
const MIN_INTERVAL_SECS: u64 = 10;
const MAX_INTERVAL_SECS: u64 = 120;
const MAX_QA_HISTORY: usize = 6;
/// Panel rows of an answer; `/aside show` prints the rest.
const ANSWER_ROWS: usize = 6;
/// Starts the answer of a question that failed.
const FAILED: &str = "Aside error: ";

/// Fast/cheap model name substrings preferred when auto-selecting an Aside model.
const CHEAP_MODEL_HINTS: &[&str] = &[
    "haiku",
    "flash-lite",
    "flash",
    "mini",
    "nano",
    "small",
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
            .map(|s| s.split_once('/').unwrap_or((s, "")))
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
    /// The session Aside's requests are billed to.
    pub(crate) session_id: String,
    /// The session spending limit: what was saved as spent when this was made, and the
    /// spending at which to stop. `None` without a limit.
    pub(crate) spend: Option<SpendGate>,
    /// Aborting it stops a request in flight: Esc, for a turn's narrator.
    pub(crate) cancel: crate::provider::Cancellation,
}

#[derive(Clone, Copy)]
pub(crate) struct SpendGate {
    pub(crate) saved: f64,
    pub(crate) baseline: f64,
    pub(crate) ceiling: f64,
}

impl AsideRuntimeContext {
    /// Whether the session has spent its limit; `pending` is Aside's own unsaved cost.
    fn over_spend_limit(&self, pending: f64) -> bool {
        let Some(gate) = self.spend else { return false };
        // A running turn has saved more since this was made.
        let saved = self.live_session.as_ref().map_or(gate.saved, |active| {
            let writer = active.lock().unwrap().journal.writer.clone();
            let session = writer.lock().unwrap();
            crate::usage::saved_cost(&session.transcript)
        });
        let agents = self.subagents.uncounted_usage(false).and_then(|u| u["cost"]["total"].as_f64());
        saved + agents.unwrap_or(0.0) + pending - gate.baseline >= gate.ceiling
    }

    pub(crate) fn connection(&self, cfg: &AsideConfig) -> Result<Connection, Error> {
        resolve_aside_connection(cfg, &self.providers, self.fallback_connection.as_ref())
    }

    pub(crate) fn capture_snapshot(&self) -> AsideContextSnapshot {
        let working_status = crate::working_indicator::current_phase_summary()
            .unwrap_or_else(|| "Idle".to_owned());

        let goal_summary = {
            let goal_guard = self.goal.lock().unwrap();
            goal_guard
                .as_ref()
                .map(|g| {
                    format!(
                        "{} (step {}/{})",
                        truncate_chars(&g.objective, 160),
                        g.continuations_used + 1,
                        g.max_continuations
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

/// What an `/aside` subcommand did, the same whether or not a turn is running.
pub(crate) struct Control {
    /// The setting to keep for the next start.
    save: Option<(&'static str, Value)>,
    said: Result<String, String>,
    narrate: bool,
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
    /// Usage entries no session holds yet, each with its session's id.
    usage: Vec<(String, Value)>,
    /// What the running turn's narrator last summarized.
    narrated: String,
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
            st.last_error = None;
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

    /// Apply `/aside <sub> <rest>`; `None` when it is not one of these, so it is a question.
    fn control(&self, sub: &str, rest: &str) -> Option<Control> {
        let done = |said: String, save, narrate| Some(Control { save, said: Ok(said), narrate });
        match sub.to_ascii_lowercase().as_str() {
            "on" if rest.is_empty() => {
                self.set_enabled(true);
                done("Aside narrator is on.".into(), Some(("asideEnabled", true.into())), true)
            }
            "off" if rest.is_empty() => {
                self.set_enabled(false);
                done("Aside narrator is off.".into(), Some(("asideEnabled", false.into())), false)
            }
            "clear" if rest.is_empty() => {
                self.clear();
                done("Cleared the Aside panel and history.".into(), None, false)
            }
            "status" if rest.is_empty() => done("Refreshing the Aside summary.".into(), None, true),
            "show" if rest.is_empty() => done(self.full_answer(), None, false),
            "interval" => {
                let Ok(secs) = rest.parse::<u64>() else {
                    let said = Err("Usage: /aside interval <seconds> (10..=120)".into());
                    return Some(Control { save: None, said, narrate: false });
                };
                self.set_interval_secs(secs);
                let secs = self.config().interval_secs;
                done(format!("Aside updates every {secs}s."), Some(("asideIntervalSecs", secs.into())), false)
            }
            _ => None,
        }
    }

    /// `control`, then keep the setting and start the summary it asks for.
    pub(crate) fn run_control(
        self: &Arc<Self>,
        ctx: AsideRuntimeContext,
        sub: &str,
        rest: &str,
    ) -> Option<Result<String, String>> {
        let Control { save, said, narrate } = self.control(sub, rest)?;
        let mut said = said;
        if let Ok(text) = &mut said {
            if sub.eq_ignore_ascii_case("on") {
                let cfg = self.config();
                match ctx.connection(&cfg) {
                    Ok(conn) => *text = format!(
                        "Aside narrator is on ({}, every {}s). Ask with `? <question>`.",
                        model_name(&conn.provider, &conn.model),
                        cfg.interval_secs
                    ),
                    Err(error) => *text = format!("{text} {error}"),
                }
            }
            if let Some((key, value)) = save
                && let Err(error) = crate::resources::update_global_settings(|settings| {
                    settings[key] = value.clone();
                    Ok(())
                })
            {
                text.push_str(&format!(" Not saved: {error}"));
            }
        }
        if narrate {
            self.narrate_async(ctx);
        }
        Some(said)
    }

    fn full_answer(&self) -> String {
        match &self.state.lock().unwrap().latest_qa {
            Some((q, a, _, _)) => format!("Q: {q}\nA: {a}"),
            None => "No Aside answer yet. Ask with `? <question>`.".into(),
        }
    }

    fn record_usage(&self, session: &str, provider: &str, model: &str, usage: &Value) {
        if usage.is_object() {
            let entry = object! {"type": "usage", kind: "aside", provider: provider, model: model, usage: usage.clone()};
            self.state.lock().unwrap().usage.push((session.to_owned(), entry));
            self.dirty.store(true, Ordering::SeqCst);
        }
    }

    /// The usage entries still to save, for the footer and the spending limit.
    pub(crate) fn unsaved_usage(&self) -> Vec<(String, Value)> {
        self.state.lock().unwrap().usage.clone()
    }

    /// Hand over the entries of `session` to be saved; another session's are dropped.
    pub(crate) fn take_usage(&self, session: &str) -> Vec<Value> {
        let taken = std::mem::take(&mut self.state.lock().unwrap().usage);
        taken.into_iter().filter(|(id, _)| id == session).map(|(_, entry)| entry).collect()
    }

    pub(crate) fn unsaved_cost(&self, session: &str) -> f64 {
        let usage = &self.state.lock().unwrap().usage;
        usage.iter().filter(|(id, _)| id == session).filter_map(|(_, e)| e["usage"]["cost"]["total"].as_f64()).sum()
    }

    /// One request, within the spending limit, with its cost recorded.
    pub(crate) fn request(
        &self,
        ctx: &AsideRuntimeContext,
        conn: &Connection,
        system: &str,
        user_prompt: &str,
        output_limit: u64,
    ) -> Result<String, Error> {
        let billed = !matches!(crate::footer::not_billed(conn, &ctx.providers), Some((_, false)));
        if billed && ctx.over_spend_limit(self.unsaved_cost(&ctx.session_id)) {
            return Err("The spending limit is reached, so Aside sent nothing. Change it in /settings.".into());
        }
        let reply = run_one_shot(conn, system, user_prompt, output_limit, &ctx.cancel)?;
        self.record_usage(&ctx.session_id, &conn.provider, &conn.model, &reply["usage"]);
        let text = extract_reply_text(&reply);
        if text.trim().is_empty() {
            return Err("Aside model returned an empty response.".into());
        }
        Ok(text)
    }

    /// Whether the narrator has something new to summarize. The status's running time
    /// alone is not.
    fn changed(&self, snapshot: &AsideContextSnapshot) -> Option<String> {
        let mut seen = snapshot.clone();
        seen.working_status = seen.working_status.split(" · ").next().unwrap_or_default().to_owned();
        let seen = seen.format_for_prompt();
        (self.state.lock().unwrap().narrated != seen).then_some(seen)
    }

    pub fn clear(&self) {
        let mut st = self.state.lock().unwrap();
        st.latest_narration = None;
        st.narrated.clear();
        st.latest_qa = None;
        st.qa_history.clear();
        st.last_error = None;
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
        {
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
        }
        self.dirty.store(true, Ordering::SeqCst);

        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("typo-aside-ask".into())
            .spawn(move || {
                let outcome = mgr.run_question(&ctx, &q);
                mgr.finish_question(q, outcome);
            });
    }

    fn finish_question(&self, q: String, outcome: Result<(String, String), Error>) {
        let mut st = self.state.lock().unwrap();
        st.in_flight = st.in_flight.saturating_sub(1);
        if st.in_flight == 0 {
            st.busy_label = None;
        }
        st.last_error = None;
        match outcome {
            Ok((answer, model_label)) => {
                st.latest_qa = Some((q.clone(), answer.clone(), model_label, Instant::now()));
                st.qa_history.push((q, answer));
                if st.qa_history.len() > MAX_QA_HISTORY {
                    let excess = st.qa_history.len() - MAX_QA_HISTORY;
                    st.qa_history.drain(0..excess);
                }
            }
            Err(err) => {
                let why = crate::interactive::strip_ansi_and_controls(&err.to_string(), false);
                st.latest_qa = Some((q, format!("{FAILED}{why}"), String::new(), Instant::now()));
            }
        }
        self.dirty.store(true, Ordering::SeqCst);
    }

    /// Notify any waiting narrator thread that the turn finished.
    pub fn notify_turn_end(&self) {
        self.wake.notify_all();
    }

    fn run_narration_once(&self, ctx: &AsideRuntimeContext, done: Option<&AtomicBool>) {
        if done.is_some_and(|d| d.load(Ordering::SeqCst)) {
            return;
        }
        {
            let mut st = self.state.lock().unwrap();
            if st.in_flight > 0 {
                return;
            }
            st.in_flight += 1;
            st.busy_label = Some("Summarizing progress...".to_owned());
        }
        self.dirty.store(true, Ordering::SeqCst);

        let cfg = self.config();
        let snapshot = ctx.capture_snapshot();
        // The turn's narrator sends nothing when nothing changed; `/aside status` always asks.
        let seen = self.changed(&snapshot);
        if done.is_some() && seen.is_none() {
            let mut st = self.state.lock().unwrap();
            st.in_flight = st.in_flight.saturating_sub(1);
            if st.in_flight == 0 {
                st.busy_label = None;
            }
            self.dirty.store(true, Ordering::SeqCst);
            return;
        }
        let result = ctx.connection(&cfg).and_then(|conn| {
            let model_label = short_model_label(&conn);
            let system = "You are a concise, calm progress narrator watching an AI coding agent work in a terminal. Give a 1-2 sentence plain-English update on what the agent is currently doing, what files/tests changed recently, and whether it looks healthy or stalled. Keep it under 220 characters. No markdown formatting or bullet lists.";
            let user_msg = format!(
                "Summarize what the main coding agent is currently doing based on this live telemetry:\n\n{}",
                snapshot.format_for_prompt()
            );
            let text = self.request(ctx, &conn, system, &user_msg, 180)?;
            let clean = crate::interactive::strip_ansi_and_controls(&collapse_whitespace(&text), false);
            Ok((clean, model_label))
        });

        let mut st = self.state.lock().unwrap();
        st.in_flight = st.in_flight.saturating_sub(1);
        if st.in_flight == 0 {
            st.busy_label = None;
        }
        match result {
            Ok((text, model)) => {
                st.last_error = None;
                if let Some(seen) = seen {
                    st.narrated = seen;
                }
                st.latest_narration = Some(AsideEntry {
                    text,
                    model,
                    updated_at: Instant::now(),
                });
            }
            Err(err) => {
                st.last_error = Some(crate::interactive::strip_ansi_and_controls(
                    &err.to_string(),
                    false,
                ));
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
        let conn = ctx.connection(&cfg)?;
        let model_label = short_model_label(&conn);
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

        let answer = self.request(ctx, &conn, system, &user_msg, 400)?;
        let clean = crate::interactive::strip_ansi_and_controls(&collapse_whitespace(&answer), false);
        Ok((clean, model_label))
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
                    .map(|(p, m)| if m.is_empty() { p.clone() } else { m.clone() })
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

        // Text past `max_rows` is marked: by `more` in its own row, or by `…`.
        let push_wrapped = |lines: &mut Vec<String>, text: &str, style: fn(&str) -> String, max_rows: usize, more: &str| {
            let safe = crate::interactive::strip_ansi_and_controls(text, false);
            let mut chunks = wrap_plain(&safe, inner_w);
            if chunks.len() > max_rows {
                chunks.truncate(if more.is_empty() { max_rows } else { max_rows - 1 });
                if !more.is_empty() {
                    chunks.push(more.to_owned());
                } else if let Some(last) = chunks.last_mut() {
                    last.push_str(" …");
                }
            }
            for chunk in chunks {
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
            push_wrapped(&mut lines, &nar.text, |s| s.to_owned(), 4, "");
        } else if st.config.enabled && st.in_flight == 0 && st.latest_qa.is_none() {
            push_wrapped(
                &mut lines,
                "Listening — live updates will stream here during active turns.",
                crate::canvas::muted,
                2,
                "",
            );
        }

        if let Some((ref q, ref a, _, _)) = st.latest_qa {
            push_wrapped(&mut lines, &format!("Q: {q}"), crate::canvas::accent, 1, "");
            let rest = "… /aside show for the whole answer";
            if a.starts_with(FAILED) {
                push_wrapped(&mut lines, a, crate::canvas::warning, ANSWER_ROWS, rest);
            } else {
                push_wrapped(&mut lines, &format!("A: {a}"), |s| s.to_owned(), ANSWER_ROWS, rest);
            }
        }

        if let Some(ref err) = st.last_error {
            push_wrapped(&mut lines, &format!("{FAILED}{err}"), crate::canvas::warning, 3, "");
        }

        lines.push(crate::canvas::border_accent(&format!(
            "╰{}╯",
            "─".repeat(width.saturating_sub(2))
        )));
        lines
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

/// Whether `id` has `hint` as whole name segments: `mini` is in `gpt-4o-mini`, not `gemini`.
fn has_segment(id: &str, hint: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.match_indices(hint).any(|(at, _)| {
        !id[..at].ends_with(|c: char| c.is_ascii_alphanumeric())
            && !id[at + hint.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
    })
}

/// `provider`'s small models, the most preferred first.
fn cheap_models<'a>(models: &'a [Value], provider: &'a str) -> impl Iterator<Item = &'a Value> {
    CHEAP_MODEL_HINTS.iter().flat_map(move |hint| {
        models.iter().filter(move |entry| {
            entry["provider"].as_str() == Some(provider)
                && entry["id"].as_str().is_some_and(|id| has_segment(id, hint))
        })
    })
}

/// The configured Aside model, or else a small model of the session's provider, or else the
/// session's model. The transcript never goes to a provider the user did not choose.
pub(crate) fn resolve_aside_connection(
    cfg: &AsideConfig,
    providers: &ProviderRegistrations,
    session: Option<&Connection>,
) -> Result<Connection, Error> {
    if let Some((p, m)) = &cfg.model {
        let name = model_name(p, m);
        let unavailable = || {
            Error::from(format!("Aside model {name} is not available. Run /aside model to choose another."))
        };
        let models = crate::catalog::available(providers)?;
        let found = models
            .iter()
            .find(|entry| {
                entry["provider"].as_str().is_some_and(|ep| ep.eq_ignore_ascii_case(p))
                    && entry["id"].as_str().is_some_and(|em| em.eq_ignore_ascii_case(m))
            })
            .ok_or_else(unavailable)?;
        return Connection::catalog_model(found, providers).map_err(|_| unavailable());
    }
    let session = session.ok_or("No authenticated model available for Aside. Run /aside model or /setup.")?;
    if let Ok(models) = crate::catalog::available(providers)
        && let Some(conn) = cheap_models(&models, &session.provider)
            .find_map(|found| Connection::catalog_model(found, providers).ok())
    {
        return Ok(conn);
    }
    Ok(session.clone())
}

/// `provider/model`; a saved value without a `/` is kept whole, to name it in the error.
fn model_name(provider: &str, model: &str) -> String {
    if model.is_empty() {
        provider.to_owned()
    } else {
        format!("{provider}/{model}")
    }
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
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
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
    Ok(reply)
}

fn extract_reply_text(reply: &Value) -> String {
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

fn capture_git_status(cwd: &std::path::Path) -> String {
    // The hardened runner: the repository's config cannot make git run a program,
    // and no optional lock gets in the way of the agent's own git commands.
    let Ok(text) = crate::subagent::git_inspect::Git::open(cwd)
        .and_then(|(git, _)| git.run(&["status", "--short", "--ignore-submodules=all"], 1 << 16))
    else {
        return String::new();
    };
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
    #[cfg(unix)]
    fn git_status_runs_no_program_from_the_repository_config() {
        let dir = std::env::temp_dir().join(format!("typo-aside-git-{}-{}", std::process::id(), crate::session::millis()));
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git").current_dir(&dir).args(args).output().unwrap().status.success());
        };
        git(&["init", "-q"]);
        let marker = dir.join("ran");
        git(&["config", "core.fsmonitor", &format!("touch '{}'; true", marker.display())]);
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        let status = capture_git_status(&dir);
        let ran = marker.exists();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(status.contains("a.txt"), "{status}");
        assert!(!ran, "a configured program ran");
    }

    #[test]
    fn a_configured_model_that_is_unavailable_is_named_not_replaced() {
        for saved in ["nope/zzz", "no-slash"] {
            let cfg = AsideConfig::from_settings(&object! {asideModel: saved});
            let error = resolve_aside_connection(&cfg, &Default::default(), None).err().unwrap().to_string();
            assert!(error.contains(saved) && error.contains("/aside model"), "{error}");
        }
    }

    #[test]
    fn small_models_come_from_the_session_provider_by_whole_name_segments() {
        let models = vec![
            object! {provider: "google", id: "gemini-3-pro"},
            object! {provider: "other", id: "gpt-mini"},
            object! {provider: "google", id: "gemini-3-flash"},
        ];
        let picked: Vec<_> = cheap_models(&models, "google").filter_map(|m| m["id"].as_str()).collect();
        assert_eq!(picked, ["gemini-3-flash"]);
        assert!(cheap_models(&models, "local").next().is_none());
    }

    fn panel(mgr: &AsideManager) -> String {
        crate::interactive::strip_ansi_and_controls(&mgr.render_panel_lines(60).join("\n"), true)
    }

    #[test]
    fn a_failed_question_shows_the_whole_error_in_place_of_thinking() {
        let mgr = AsideManager::new(AsideConfig::default());
        mgr.state.lock().unwrap().latest_qa = Some(("why".into(), "Thinking...".into(), String::new(), Instant::now()));
        mgr.finish_question("why".into(), Err("No authenticated model available for Aside. Run /aside model or /setup.".into()));
        let shown = panel(&mgr);
        assert!(!shown.contains("Thinking") && shown.contains("/setup."), "{shown}");
    }

    #[test]
    fn a_long_answer_says_where_the_rest_is() {
        let mgr = AsideManager::new(AsideConfig::default());
        let answer = format!("{}THE END", "a sentence of the answer. ".repeat(30));
        mgr.finish_question("why".into(), Ok((answer, "m".into())));
        assert!(panel(&mgr).contains("/aside show"), "{}", panel(&mgr));
        let full = mgr.control("show", "").unwrap().said.unwrap();
        assert!(full.ends_with("THE END"), "{full}");
    }

    #[test]
    fn on_off_and_interval_are_saved() {
        let mgr = AsideManager::new(AsideConfig::default());
        let save = |sub: &str, rest: &str| mgr.control(sub, rest).unwrap().save.map(|(k, v)| format!("{k}={v}"));
        assert_eq!(save("on", ""), Some("asideEnabled=true".into()));
        assert_eq!(save("off", ""), Some("asideEnabled=false".into()));
        assert_eq!(save("interval", "30"), Some("asideIntervalSecs=30".into()));
        assert!(mgr.control("off", "topic?").is_none(), "a question");
    }

    #[test]
    fn requests_are_counted_and_stop_at_the_spending_limit() {
        let mgr = AsideManager::new(AsideConfig::default());
        mgr.record_usage("s", "p", "m", &object! {input: 10, output: 5, cost: {total: 0.4}});
        let subagents = SubagentManager::new(Default::default(), std::env::temp_dir(), "sess-aside".into(), None).unwrap();
        let ctx = AsideRuntimeContext {
            cwd: std::env::temp_dir(),
            providers: Default::default(),
            fallback_connection: None,
            todos: Default::default(),
            goal: Default::default(),
            subagents,
            live_session: None,
            idle_transcript_tail: String::new(),
            idle_token_summary: String::new(),
            main_model_label: String::new(),
            session_id: "s".into(),
            spend: Some(SpendGate { saved: 0.6, baseline: 0.0, ceiling: 1.0 }),
            cancel: Default::default(),
        };
        assert!(ctx.over_spend_limit(mgr.unsaved_cost("s")));
        assert!(!ctx.over_spend_limit(mgr.unsaved_cost("other")));
        let entries = mgr.take_usage("s");
        assert_eq!(crate::usage::saved_cost(&entries), 0.4);
        assert!(mgr.take_usage("s").is_empty(), "saved once");
    }

    #[test]
    fn an_unchanged_turn_is_not_summarized_again() {
        let mgr = AsideManager::new(AsideConfig::default());
        let mut now = AsideContextSnapshot { working_status: "Running · 5s".into(), ..Default::default() };
        mgr.state.lock().unwrap().narrated = mgr.changed(&now).unwrap();
        now.working_status = "Running · 25s".into();
        assert!(mgr.changed(&now).is_none());
        now.changed_files = "M a.rs".into();
        assert!(mgr.changed(&now).is_some());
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
}
