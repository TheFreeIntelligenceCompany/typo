use crate::Error;
use json::{JsonValue as Value, object};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::{Arc, Condvar, Mutex};

pub(crate) fn content_end(kind: &str, index: usize, block: &Value) -> Value {
    let mut event =
        object! {"type":format!("{kind}_end"),contentIndex:index,content:block[kind].clone()};
    let signature = if kind == "thinking" {
        "thinkingSignature"
    } else {
        "textSignature"
    };
    if let Some(signature) = block[signature].as_str().filter(|value| !value.is_empty()) {
        event["contentSignature"] = signature.into();
    }
    if block["redacted"] == true {
        event["redacted"] = true.into();
    }
    event
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorChange {
    Set(String),
    Paste(String),
    /// Replace the draft and place the cursor, keeping the text a live turn
    /// has already shown in its frame.
    Restore { text: String, cursor: usize },
}
#[derive(Default)]
pub(crate) struct Draft {
    /// Keep declined submissions out of the live queue. The idle editor
    /// restores them ahead of any text typed while the worker was running.
    pub(crate) declined_prompts: Vec<String>,
    pub(crate) before: String,
    pub(crate) after: String,
    pub(crate) changes: Vec<EditorChange>,
}
#[derive(Default)]
struct ProgressIndicator {
    frame_owned: bool,
    pending_clear: bool,
    worker: Option<(std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>)>,
}

struct MessageUpdates {
    context: Arc<crate::extensions::RetainedContext>,
    initial: Value,
    state: Mutex<MessageUpdateQueue>,
    ready: Condvar,
}

#[derive(Default)]
struct MessageUpdateQueue {
    collecting: Vec<Value>,
    queued: VecDeque<Value>,
    latest: Option<Value>,
    first: Option<Value>,
    started: bool,
    running: bool,
    next_frame: usize,
    chat_sweep_start: Option<usize>,
    replaced_arguments: Vec<usize>,
}
impl ProgressIndicator {
    fn display(active: bool) -> io::Result<()> {
        let mut out = io::stdout().lock();
        out.write_all(if active {
            b"\x1b]9;4;3\x07"
        } else {
            b"\x1b]9;4;0\x07"
        })?;
        out.flush()
    }
    fn stop(&mut self) {
        if let Some((stop, worker)) = self.worker.take() {
            drop(stop);
            let _ = worker.join();
        }
    }
    fn set(&mut self, active: bool) -> io::Result<()> {
        if !active {
            self.stop();
            if self.frame_owned {
                self.pending_clear = true;
                return Ok(());
            }
        } else if std::mem::take(&mut self.pending_clear) {
            Self::display(false)?;
        }
        Self::display(active)?;
        if active && self.worker.is_none() {
            let (stop, rx) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                while rx.recv_timeout(std::time::Duration::from_secs(1))
                    == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                {
                    if Self::display(true).is_err() {
                        break;
                    }
                }
            });
            self.worker = Some((stop, worker));
        }
        Ok(())
    }
}
impl Drop for ProgressIndicator {
    fn drop(&mut self) {
        if self.worker.is_some() {
            self.stop();
            let _ = Self::display(false);
        }
    }
}

/// Lifetime of the inference a print session's original prompt is awaiting.
/// A competing hook that completes while this is active is rejected instead
/// of starting another turn, even when the provider transport is blocked.
///
/// The lifetime and the competing hook's outcome share one lock: a watcher
/// publishes its result and decides collision in the same critical section, so
/// the reader can never observe the result before the decision. Each competing
/// print invocation claims a new epoch, and the invocation guard disarms it on
/// drop, so a hook that outlives its run cannot reject a later prompt.
#[derive(Default)]
pub(crate) struct PrintRun {
    state: Mutex<PrintRunState>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum RequestPhase {
    /// No provider request has begun for the winning inference.
    #[default]
    Idle,
    /// Request headers and payload are being assembled; the pre-send hook has
    /// not started yet. A rejection here still lets the selected winner send.
    BeforeHook,
    /// The `before_provider_request` hook is held before dispatch.
    InHook,
    /// The pre-send hook has returned; the transport is dispatching.
    Ready,
}

#[derive(Default)]
struct PrintRunState {
    epoch: u64,
    armed: bool,
    active: bool,
    rejected: bool,
    /// A rejection observed before the first request started still lets the
    /// already selected winner dispatch; the run is discarded after the
    /// response. Once a request has been dispatched, a rejection ends the run
    /// at the next request boundary instead.
    allow_send: bool,
    /// Whether the winning inference already dispatched a provider request.
    dispatched: bool,
    request: RequestPhase,
    late: Option<Result<Value, String>>,
}

/// What a competing hook's completion means for the invocation it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrintCompletion {
    /// The hook completed while the winning inference still owned the agent.
    Rejected,
    /// The hook completed after the winning inference finished; it runs next.
    Deferred,
    /// The invocation already ended, so this completion must not affect it.
    Stale,
}

impl PrintRun {
    /// Claim a fresh print invocation. Watchers from earlier invocations are
    /// stale from this point on and cannot publish or abort anything. The
    /// guard disarms the invocation on every return path, including early
    /// errors, so a hook that outlives its run cannot reject a later prompt.
    pub(crate) fn begin(run: &Arc<PrintRun>) -> PrintRunGuard {
        let epoch = begin_run(run);
        PrintRunGuard {
            run: run.clone(),
            epoch,
        }
    }
    /// Mark the winning inference's lifetime. Unarmed runs (JSON without a
    /// competing hook, RPC and interactive) keep no lifetime state at all.
    pub(crate) fn start(&self) {
        let mut state = self.state.lock().unwrap();
        if state.armed {
            state.active = true;
        }
    }
    pub(crate) fn finish(&self) {
        self.state.lock().unwrap().active = false;
    }
    pub(crate) fn rejected(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.armed && state.rejected
    }
    /// Publish a hook outcome and atomically decide whether it collides with
    /// the winning run. The reader takes the same outcome only after this.
    #[cfg(test)]
    pub(crate) fn complete(&self, epoch: u64, outcome: Result<Value, String>) -> PrintCompletion {
        self.decide(epoch, outcome).0
    }

    /// Publish a hook outcome and decide, in the same critical section, whether
    /// the winner may still dispatch and whether its transport must be aborted.
    pub(crate) fn decide(
        &self,
        epoch: u64,
        outcome: Result<Value, String>,
    ) -> (PrintCompletion, bool) {
        let mut state = self.state.lock().unwrap();
        if !state.armed || state.epoch != epoch {
            return (PrintCompletion::Stale, false);
        }
        state.late = Some(outcome);
        if !state.active {
            return (PrintCompletion::Deferred, false);
        }
        state.rejected = true;
        match state.request {
            // The original hook completed before the winner dispatched its
            // first provider request. Pi still lets the selected winner send
            // that request; its turn is discarded when the rejected run
            // unwinds.
            RequestPhase::Idle | RequestPhase::BeforeHook if !state.dispatched => {
                state.allow_send = true;
                (PrintCompletion::Rejected, false)
            }
            // Any later rejection lands at a request boundary: the finished
            // request already belongs to the turn, so Pi disposes the run
            // instead of starting another provider turn for it.
            _ => (PrintCompletion::Rejected, true),
        }
    }

    /// Mark the winning inference as preparing its first provider request.
    /// Returns false when a competing hook already rejected the run.
    pub(crate) fn begin_request(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.armed || !state.active {
            return true;
        }
        if state.rejected && !state.allow_send {
            return false;
        }
        state.request = RequestPhase::BeforeHook;
        true
    }

    /// Enter the pre-send hook. A rejection that landed while the payload was
    /// being assembled already allowed this winner to send; one that arrives
    /// while the hook runs cancels the request.
    pub(crate) fn enter_request_hook(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.armed || !state.active {
            return true;
        }
        if state.rejected && !state.allow_send {
            return false;
        }
        state.request = RequestPhase::InHook;
        true
    }

    /// Mark the pre-send hooks as complete. A rejection that arrived while the
    /// request was held before dispatch cancels it here; an earlier rejection
    /// already allowed this winner to send.
    pub(crate) fn request_ready(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.armed || !state.active {
            return true;
        }
        if state.rejected && !state.allow_send {
            return false;
        }
        state.request = RequestPhase::Ready;
        state.dispatched = true;
        true
    }
    /// The provider request finished, so a later rejection belongs to the next
    /// request boundary rather than to the transport that just completed.
    pub(crate) fn end_request(&self) {
        let mut state = self.state.lock().unwrap();
        if state.armed && state.active {
            state.request = RequestPhase::Idle;
        }
    }
    pub(crate) fn take_late(&self) -> Option<Result<Value, String>> {
        self.state.lock().unwrap().late.take()
    }
    /// Whether `epoch` is still the armed invocation. A watcher uses this to
    /// stop waiting for a hook once its run has been disposed or replaced.
    pub(crate) fn current(&self, epoch: u64) -> bool {
        let state = self.state.lock().unwrap();
        state.armed && state.epoch == epoch
    }
    fn end(&self, epoch: u64) {
        let mut state = self.state.lock().unwrap();
        if state.epoch != epoch {
            return;
        }
        state.armed = false;
        state.active = false;
        state.rejected = false;
        state.allow_send = false;
        state.dispatched = false;
        state.request = RequestPhase::Idle;
        state.late = None;
    }
}

fn begin_run(run: &PrintRun) -> u64 {
    let mut state = run.state.lock().unwrap();
    state.epoch += 1;
    state.armed = true;
    state.active = false;
    state.rejected = false;
    state.allow_send = false;
    state.dispatched = false;
    state.request = RequestPhase::Idle;
    state.late = None;
    state.epoch
}

/// Disarms a print invocation on every return path, including early errors.
pub(crate) struct PrintRunGuard {
    run: Arc<PrintRun>,
    epoch: u64,
}

impl PrintRunGuard {
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }
}

impl Drop for PrintRunGuard {
    fn drop(&mut self) {
        self.run.end(self.epoch);
    }
}

pub struct Events {
    /// Another program sends these prompts, so terminal commands are refused.
    pub(crate) from_client: bool,
    enabled: bool,
    /// The program reading `--mode json` output closed the pipe.
    reader_gone: std::sync::atomic::AtomicBool,
    terminal: bool,
    fullscreen: bool,
    terminal_output: Arc<std::sync::Mutex<()>>,
    transcript: Option<Arc<std::sync::Mutex<crate::interactive::transcript::Live>>>,
    pub hide_thinking: bool,
    pub hide_thinking_live: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) interrupt_key: String,
    show_cache_miss_notices: std::sync::atomic::AtomicBool,
    pub(crate) transcript_display: crate::interactive::transcript::SharedDisplay,
    shutdown_requested: Arc<std::sync::atomic::AtomicBool>,
    draft: Arc<std::sync::Mutex<Draft>>,
    progress: std::sync::Mutex<Option<ProgressIndicator>>,
    usage: Mutex<Value>,
    message_updates: Option<MessageUpdates>,
    buffered_updates: Mutex<Option<Vec<Value>>>,
    pub(crate) channel: Option<std::sync::mpsc::SyncSender<crate::rpc::Input>>,
    pub(crate) preflight_turns: Option<crate::rpc::PreflightTurns>,
    /// RPC tree navigation that keeps accepting prompts while a branch summary
    /// is held. Only the navigation's worker may run those turns.
    pub(crate) concurrent_navigation: bool,
    pub(crate) preflight_turn: bool,
    pub(crate) print_preflight_collisions: usize,
    pub(crate) print_run: std::sync::Arc<PrintRun>,
    pub(crate) preflight_request: Option<Value>,
    pub(crate) callback: Option<Arc<Mutex<Box<dyn FnMut(Value) + Send>>>>,
    pub queue: Option<crate::rpc::SharedQueue>,
    pub cancel: crate::provider::Cancellation,
}
impl Events {
    pub fn new(enabled: bool) -> Self {
        Self {
            from_client: false,
            enabled,
            reader_gone: Default::default(),
            terminal: false,
            fullscreen: false,
            terminal_output: Default::default(),
            transcript: None,
            hide_thinking: false,
            hide_thinking_live: None,
            interrupt_key: "escape".into(),
            show_cache_miss_notices: Default::default(),
            transcript_display: Default::default(),
            shutdown_requested: Default::default(),
            draft: Default::default(),
            progress: Default::default(),
            usage: Mutex::new(Value::Null),
            message_updates: None,
            buffered_updates: Mutex::new(None),
            channel: None,
            preflight_turns: None,
            concurrent_navigation: false,
            preflight_turn: false,
            print_preflight_collisions: 0,
            print_run: Default::default(),
            preflight_request: None,
            callback: None,
            queue: Some(Default::default()),
            cancel: Default::default(),
        }
    }

    pub fn with_callback<F>(callback: F) -> Self
    where
        F: FnMut(Value) + Send + 'static,
    {
        Self {
            callback: Some(Arc::new(Mutex::new(Box::new(callback)))),
            ..Self::new(false)
        }
    }
    pub fn mode(&self) -> &'static str {
        if self.channel.is_some() {
            "rpc"
        } else if self.terminal {
            "tui"
        } else if self.enabled {
            "json"
        } else {
            "print"
        }
    }
    pub fn terminal(fullscreen: bool, hide_thinking: bool, show_cache_miss_notices: bool) -> Self {
        Self {
            terminal: true,
            fullscreen,
            transcript: Some(Default::default()),
            hide_thinking,
            hide_thinking_live: None,
            show_cache_miss_notices: show_cache_miss_notices.into(),
            ..Self::new(false)
        }
    }
    pub fn set_transcript_renderers(&self, agent: &crate::agent::Agent) {
        self.set_cache_miss_notices(agent.settings.show_cache_miss_notices);
        if let Some(live) = &self.transcript {
            let mut live = live.lock().unwrap();
            live.markdown = crate::interactive::markdown::Markdown::for_agent(agent);
            live.commands = agent.extension_commands().clone();
            live.output_pad = agent.settings.output_pad;
            live.images = crate::interactive::transcript::Images::for_agent(agent);
            live.show_response_stats = agent.settings.show_response_stats;
        }
    }
    /// Shows streamed text the renderer held back to limit repaints. Without it
    /// the end of a sentence stays hidden while the model pauses.
    #[cfg(any(unix, windows))]
    pub(crate) fn held_text_flusher(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let live = Arc::clone(self.transcript.as_ref()?);
        let order = Arc::clone(&self.terminal_output);
        Some(Arc::new(move || {
            // A busy worker is printing already; the next tick tries again.
            let Ok(_output) = order.try_lock() else {
                return;
            };
            let mut output = Vec::new();
            if live.lock().unwrap().flush_held(&mut output).is_ok() {
                let _ = crate::working_indicator::output(&output);
            }
        }))
    }
    pub fn set_cache_miss_notices(&self, shown: bool) {
        self.show_cache_miss_notices
            .store(shown, std::sync::atomic::Ordering::Relaxed);
        if let Some(live) = &self.transcript {
            live.lock().unwrap().show_cache_miss_notices = shown;
        }
    }
    /// Terminal-only transcript notice. Not persisted and never sent over RPC
    /// or JSON mode, matching Pi's derived cache/warning notices.
    pub fn notice(&self, painted: &str) -> Result<(), Error> {
        if !self.terminal || painted.is_empty() {
            return Ok(());
        }
        let _output = self.terminal_output.lock().unwrap();
        let output = format!("\n{painted}\n");
        #[cfg(any(unix, windows))]
        crate::working_indicator::output(output.as_bytes())?;
        #[cfg(not(any(unix, windows)))]
        {
            let mut out = io::stdout().lock();
            out.write_all(output.as_bytes())?;
            out.flush()?;
        }
        Ok(())
    }
    pub fn fullscreen(&self) -> bool {
        self.fullscreen
    }
    /// `/settings` can switch layouts while the prompt is idle. Events is
    /// shared with the agent for the duration of a turn, so flipping the mode
    /// here is safer than rebuilding the sink and replacing its cancel token.
    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        self.fullscreen = fullscreen;
    }
    pub fn already_rendered_error(&self, error: &str) -> bool {
        self.transcript
            .as_ref()
            .and_then(|s| s.lock().unwrap().shown_error.take())
            .as_deref()
            == Some(error)
    }
    pub fn set_editor_cursor(&self, before: String, after: String) {
        let mut draft = self.draft.lock().unwrap();
        draft.before = before;
        draft.after = after;
    }
    /// A handle a live turn keeps while it owns the editor, so extension draft
    /// edits and the cursor stay live even though the turn holds `Events`.
    pub(crate) fn draft_handle(&self) -> Arc<std::sync::Mutex<Draft>> {
        Arc::clone(&self.draft)
    }
    pub(crate) fn shutdown_handle(&self) -> Arc<std::sync::atomic::AtomicBool> {
        Arc::clone(&self.shutdown_requested)
    }
    pub fn edit_draft(&self, change: EditorChange) {
        let mut draft = self.draft.lock().unwrap();
        match &change {
            EditorChange::Set(text) => {
                draft.before.clone_from(text);
                draft.after.clear();
            }
            EditorChange::Paste(text) => draft.before.push_str(text),
            EditorChange::Restore { text, cursor } => {
                draft.before = text[..*cursor].into();
                draft.after = text[*cursor..].into();
            }
        }
        draft.changes.push(change);
    }
    pub fn take_editor_changes(&self) -> Vec<EditorChange> {
        std::mem::take(&mut *self.draft.lock().unwrap()).changes
    }
    pub fn editor_context(&self) -> Value {
        let draft = self.draft.lock().unwrap();
        object! {before:draft.before.as_str(),after:draft.after.as_str()}
    }
    pub fn configure_terminal_progress(&self, enabled: bool) {
        *self.progress.lock().unwrap() = enabled.then(ProgressIndicator::default);
    }
    pub(crate) fn frame_terminal_progress(&self, owned: bool) -> io::Result<()> {
        if let Some(progress) = self.progress.lock().unwrap().as_mut() {
            progress.frame_owned = owned;
            if !owned && std::mem::take(&mut progress.pending_clear) {
                ProgressIndicator::display(false)?;
            }
        }
        Ok(())
    }

    pub fn set_terminal_progress(&self, active: bool) -> io::Result<()> {
        if let Some(indicator) = self.progress.lock().unwrap().as_mut() {
            indicator.set(active)?;
        }
        Ok(())
    }
    pub fn shutdown_requested(&self) -> bool {
        self.shutdown_requested
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    /// Whether the reader of the JSON output has gone: the run ends quietly, as after `| head`.
    pub(crate) fn reader_gone(&self) -> bool {
        self.reader_gone.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// Every other failed write, such as to a full disk, is still reported.
    fn wrote_stdout(&self, written: io::Result<()>) -> Result<(), Error> {
        if written.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::BrokenPipe) {
            self.reader_gone.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(written?)
    }
    /// What `typo -p` says on stderr, where nothing else shows that a summary was made.
    fn print_note(&self, v: &Value) -> Option<&'static str> {
        let print = self.from_client && !self.enabled && !self.terminal;
        (print && v["type"] == "compaction_start" && v["reason"] == "overflow").then_some(
            "The request did not fit the model's limits. It was summarized; the answer may miss parts of it.",
        )
    }
    pub fn emit(&self, v: Value) -> Result<(), Error> {
        if v["type"] == "extension_abort" {
            self.cancel.abort();
            return Ok(());
        }
        if v["type"] == "extension_shutdown" && self.channel.is_none() {
            self.shutdown_requested
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return Ok(());
        }
        if let Some(callback) = &self.callback {
            if let Ok(mut guard) = callback.lock() {
                guard(v);
            }
            return Ok(());
        }
        if let Some(sender) = &self.channel {
            sender
                .send(crate::rpc::Input::Event(v))
                .map_err(|_| "RPC output closed")?;
            return Ok(());
        }
        if let Some(note) = self.print_note(&v) {
            eprintln!("{note}");
        }
        if self.terminal && !v.has_key("parentToolCallId") {
            // Preserve the renderer's event order when tools publish concurrently.
            let _output = self.terminal_output.lock().unwrap();
            #[cfg(any(unix, windows))]
            match v["type"].as_str() {
                Some("turn_start") => crate::working_indicator::active(true)?,
                Some("agent_end") => crate::working_indicator::active(false)?,
                Some("compaction_start") => crate::working_indicator::compacting(true)?,
                Some("compaction_end") => crate::working_indicator::compacting(false)?,
                Some("auto_retry_start") => {
                    // A crowded account gets more tries than the setting: keep hiding each failure.
                    self.transcript_display.lock().unwrap().attempts = v["maxAttempts"].as_u32().unwrap_or(0);
                    crate::working_indicator::retry_start(
                        v["attempt"].as_u64().unwrap_or(0),
                        v["maxAttempts"].as_u64().unwrap_or(0),
                        &self.interrupt_key,
                        &crate::interactive::transcript::retry_reason(
                            v["errorMessage"].as_str().unwrap_or(""),
                            self.transcript_display.lock().unwrap().endpoint.as_ref(),
                        ),
                    )?
                }
                // `/tree` shows its own countdown, with no working line.
                Some("summarization_retry_scheduled") if crate::working_indicator::on() => crate::working_indicator::retry_start(
                    v["attempt"].as_u64().unwrap_or(0),
                    v["maxAttempts"].as_u64().unwrap_or(0),
                    &self.interrupt_key,
                    &crate::interactive::transcript::retry_reason(
                        v["errorMessage"].as_str().unwrap_or(""),
                        self.transcript_display.lock().unwrap().endpoint.as_ref(),
                    ),
                )?,
                Some("summarization_retry_attempt_start" | "summarization_retry_finished") => crate::working_indicator::retry_end(true)?,
                Some("auto_retry_end") => {
                    crate::working_indicator::retry_end(v["success"] == true)?
                }
                _ => {}
            }
            match v["type"].as_str() {
                Some("turn_start" | "compaction_start") => self.set_terminal_progress(true)?,
                Some("agent_end" | "compaction_end") => self.set_terminal_progress(false)?,
                _ => {}
            }
            if v["type"] == "extension_ui_request" && v["method"] == "set_editor_text" {
                let text = v["text"].as_str().unwrap_or("").to_owned();
                self.edit_draft(if v["paste"] == true {
                    EditorChange::Paste(text)
                } else {
                    EditorChange::Set(text)
                });
                return Ok(());
            }
            let mut output = Vec::new();
            let skip = v["type"] == "entry_appended"
                && crate::cache_warmer::entry_text(&v["entry"]).is_some()
                && !self
                    .show_cache_miss_notices
                    .load(std::sync::atomic::Ordering::Relaxed);
            if !skip {
                if self.fullscreen
                    && self.queue.is_none()
                    && v["type"] == "extension_ui_request"
                    && v["method"] == "notify"
                    && let Some(msg) = v["message"].as_str().filter(|s| !s.is_empty())
                {
                    crate::interactive::emit_notice(
                        true,
                        crate::width::normalize_terminal_text(&crate::interactive::printable(msg)),
                    );
                }
                if let Some(renderer) = &self.transcript {
                    if matches!(v["type"].as_str(), Some("message_end" | "auto_retry_end")) {
                        let busy = self.something_waits();
                        renderer.lock().unwrap().box_taken = busy;
                    }
                    let display = self.transcript_display.lock().unwrap().clone();
                    let hide_thinking = self
                        .hide_thinking_live
                        .as_ref()
                        .map_or(self.hide_thinking, |flag| flag.load(std::sync::atomic::Ordering::SeqCst));
                    renderer.lock().unwrap().render(
                        &v,
                        self.fullscreen,
                        hide_thinking,
                        &display,
                        &mut output,
                    )?;
                } else {
                    crate::interactive::render(&v, &mut output)?;
                }
            }
            #[cfg(any(unix, windows))]
            crate::working_indicator::output(&output)?;
            #[cfg(not(any(unix, windows)))]
            {
                let mut out = io::stdout().lock();
                out.write_all(&output)?;
                out.flush()?;
            }
        }
        if self.enabled {
            let mut out = io::stdout().lock();
            let written = v.write(&mut out).and_then(|()| out.write_all(b"\n")).and_then(|()| out.flush());
            self.wrote_stdout(written)?
        }
        Ok(())
    }
    pub(crate) fn codemode_progress(calls: &[Value]) -> Value {
        object! {content:Value::new_array(),details:{calls:calls.to_vec()}}
    }
    pub fn tool_update(&self, call: &Value, args: &Value, calls: &[Value]) -> Result<(), Error> {
        if !self.enabled && self.channel.is_none() && !self.terminal {
            return Ok(());
        }
        self.emit(object! {
            "type":"tool_execution_update",toolCallId:call["id"].clone(),toolName:call["function"]["name"].clone(),
            args:args.clone(),partialResult:Self::codemode_progress(calls)
        })
    }
    /// Something is in the message box, or on its way back to it, so ↑ would not reach history.
    fn something_waits(&self) -> bool {
        let queued = self.queue.as_ref().is_some_and(|queue| {
            let (steering, follow_up) = queue.lock().unwrap().previews();
            !steering.is_empty() || !follow_up.is_empty()
        });
        let draft = self.draft.lock().unwrap();
        queued || !draft.declined_prompts.is_empty() || !draft.before.is_empty() || !draft.after.is_empty()
    }

    /// Whether the chat has said, since the last call, that ↑ brings the message back.
    pub(crate) fn take_resend_offer(&self) -> bool {
        self.transcript
            .as_ref()
            .is_some_and(|live| std::mem::take(&mut live.lock().unwrap().resend_offered))
    }

    pub(crate) fn dequeue(&self, allow_follow: bool) -> Result<Vec<crate::rpc::TurnInput>, Error> {
        let Some(queue) = &self.queue else {
            return Ok(vec![]);
        };
        let mut q = queue.lock().unwrap();
        let items = q.take(allow_follow);
        // Agent-level custom messages are not reflected in Pi's queue update.
        if items
            .iter()
            .any(|input| matches!(input, crate::rpc::TurnInput::User(_)))
        {
            let event = q.event();
            drop(q);
            self.emit(event)?
        }
        Ok(items)
    }

    pub fn update(&self, event: Value) -> Result<(), Error> {
        let usage = self.usage.lock().unwrap().clone();
        self.emit_update(object! {"type":"message_update",usage:usage,assistantMessageEvent:event})
    }
    fn emit_update(&self, event: Value) -> Result<(), Error> {
        if let Some(updates) = &self.message_updates {
            updates.state.lock().unwrap().collecting.push(event);
            return Ok(());
        }
        self.deliver_update(event)
    }
    pub(crate) fn deliver_update(&self, event: Value) -> Result<(), Error> {
        let mut buffer = self.buffered_updates.lock().unwrap();
        if let Some(buffer) = buffer.as_mut() {
            buffer.push(event);
            Ok(())
        } else {
            drop(buffer);
            self.emit(event)
        }
    }
    pub(crate) fn set_message_update_hook(
        &mut self,
        context: Option<Arc<crate::extensions::RetainedContext>>,
        initial: &Value,
    ) {
        self.message_updates = context.map(|context| {
            let mut initial = initial.clone();
            initial["stopReason"] = "pending".into();
            MessageUpdates {
                context,
                initial,
                state: Default::default(),
                ready: Condvar::new(),
            }
        });
    }
    pub(crate) fn message_update_context_id(&self) -> Value {
        self.message_updates
            .as_ref()
            .map_or(Value::Null, |updates| updates.context.id())
    }
    pub(crate) fn has_pending_messages(&self) -> bool {
        self.queue
            .as_ref()
            .is_some_and(|queue| queue.lock().unwrap().has_messages())
    }
    pub(crate) fn run_with_message_updates<T>(
        &self,
        run: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        let Some(updates) = &self.message_updates else {
            return run();
        };
        struct CloseQueue<'a>(&'a MessageUpdates);
        impl Drop for CloseQueue<'_> {
            fn drop(&mut self) {
                self.0.state.lock().unwrap().running = false;
                self.0.ready.notify_one();
            }
        }
        std::thread::scope(|scope| {
            updates.state.lock().unwrap().running = true;
            let consumer = scope.spawn(|| {
                while let Some((frame, partial)) = self.next_message_update(updates) {
                    if let Err(error) = self.deliver_message_update(frame, &partial) {
                        self.cancel.abort();
                        return Err(error.to_string());
                    }
                }
                Ok(())
            });
            let close = CloseQueue(updates);
            let result = run();
            drop(close);
            consumer.join().expect("message update worker panicked")?;
            result
        })
    }
    fn next_message_update(&self, updates: &MessageUpdates) -> Option<(Value, Value)> {
        let state = updates.state.lock().unwrap();
        let mut state = updates
            .ready
            .wait_while(state, |state| state.queued.is_empty() && state.running)
            .unwrap();
        let frame = state.queued.pop_front()?;
        let partial = state.first.take().or_else(|| state.latest.clone())?;
        Some((frame, partial))
    }
    pub(crate) fn begin_chat_content_sweep(&self) {
        if let Some(updates) = &self.message_updates {
            let mut state = updates.state.lock().unwrap();
            state.chat_sweep_start = Some(state.collecting.len());
        }
    }
    pub(crate) fn record_tool_arguments_replaced(&self, index: usize) {
        if let Some(updates) = &self.message_updates {
            updates.state.lock().unwrap().replaced_arguments.push(index);
        }
    }

    pub(crate) fn publish_message_updates(
        &self,
        snapshot: impl FnOnce(&mut Value),
    ) -> Result<(), Error> {
        let Some(updates) = &self.message_updates else {
            return Ok(());
        };
        let mut state = updates.state.lock().unwrap();
        if state.collecting.is_empty() && state.replaced_arguments.is_empty() && !state.started {
            return Ok(());
        }
        let mut partial = updates.initial.clone();
        snapshot(&mut partial);
        partial.remove("thinkingLevel");
        let mut pending = std::mem::take(&mut state.collecting);
        let mut frames = Vec::with_capacity(pending.len());
        for frame in &mut pending {
            let id = state.next_frame;
            state.next_frame += 1;
            frames.push(object! {id:id,event:frame.remove("assistantMessageEvent")});
            frame["captureId"] = id.into();
        }
        let replaced_arguments = std::mem::take(&mut state.replaced_arguments);
        if state.latest.as_ref() != Some(&partial)
            || !frames.is_empty()
            || !replaced_arguments.is_empty()
        {
            updates.context.publish_assistant_partial(
                &partial,
                frames,
                state.chat_sweep_start.take(),
                replaced_arguments,
            )?;
        }
        if state.running {
            // The initial update satisfies the waiting consumer. Later updates
            // can accumulate while an extension handler is doing async work.
            if !state.started && !pending.is_empty() {
                state.started = true;
                state.first = Some(partial.clone());
            }
            state.latest = Some(partial);
            state.queued.extend(pending);
            updates.ready.notify_one();
            return Ok(());
        }
        state.latest = Some(partial.clone());
        drop(state);
        for frame in pending {
            self.deliver_message_update(frame, &partial)?;
        }
        Ok(())
    }
    fn deliver_message_update(&self, frame: Value, partial: &Value) -> Result<(), Error> {
        let Some(updates) = &self.message_updates else {
            return Ok(());
        };
        let mut message = partial.clone();
        message.remove("content");
        let event =
            object! {"type":"message_update",message:message,captureId:frame["captureId"].clone()};
        updates.context.dispatch(&event, self)?;
        Ok(())
    }
    pub(crate) fn finish_message_updates(&mut self, message: &mut Value) -> Result<bool, Error> {
        if self.message_updates.is_some() {
            self.flush_updates()?;
        }
        let result = self.publish_message_updates(|partial| *partial = message.clone());
        let updates = self.message_updates.take();
        result?;
        if let Some(updates) = updates
            && updates.state.into_inner().unwrap().latest.is_some()
        {
            return updates.context.finish_assistant_partial(message, self);
        }
        Ok(false)
    }
    pub(crate) fn buffer_updates(&self) {
        *self.buffered_updates.lock().unwrap() = Some(Vec::new());
    }
    pub(crate) fn flush_updates(&self) -> Result<(), Error> {
        let buffer = self.buffered_updates.lock().unwrap().take();
        if let Some(buffer) = buffer {
            let usage = self.usage.lock().unwrap().clone();
            for mut event in buffer {
                if event.has_key("usage") {
                    event["usage"] = usage.clone();
                }
                self.emit(event)?;
            }
        }
        Ok(())
    }
    pub(crate) fn signed_content_end(
        &self,
        kind: &str,
        index: usize,
        block: &Value,
    ) -> Result<(), Error> {
        let mut event = content_end(kind, index, block);
        if self.enabled || self.channel.is_none() {
            event.remove("contentSignature");
        }
        self.update(event)
    }
    pub(crate) fn native_tool_delta(
        &self,
        index: usize,
        delta: &str,
        tool_call: impl FnOnce() -> Value,
    ) -> Result<(), Error> {
        let event = object! {"type":"toolcall_delta",contentIndex:index,delta:delta};
        if !self.enabled && self.channel.is_some() {
            self.emit_update(
                object! {"type":"message_update",assistantMessageEvent:event,toolCall:tool_call()},
            )
        } else {
            self.update(event)
        }
    }
    pub(crate) fn scripted_update(&self, mut event: Value) -> Result<(), Error> {
        if !self.enabled {
            return self.emit(object! {"type":"message_update",message:event["partial"].clone(),assistantMessageEvent:event});
        }
        let partial = event.remove("partial");
        if event["type"] == "toolcall_start" {
            let index = event["contentIndex"]
                .as_usize()
                .ok_or("Missing tool call content index")?;
            let call = &partial["content"][index];
            if call["type"] != "toolCall" {
                return Err(
                    format!("toolcall_start content at index {index} is not a tool call").into(),
                );
            }
            event["id"] = call["id"].clone();
            event["toolName"] = call["name"].clone();
        }
        self.deliver_update(
            object! {"type":"message_update",usage:self.usage.lock().unwrap().clone(),assistantMessageEvent:event},
        )
    }
    pub fn set_usage(&self, usage: Value) {
        *self.usage.lock().unwrap() = usage;
    }
    #[cfg(test)]
    pub(crate) fn test_usage(&self) -> Value {
        self.usage.lock().unwrap().clone()
    }
    pub fn end(&self, msg: &Value) -> Result<(), Error> {
        self.emit(object! {"type":"message_end",message:msg.clone()})
    }

    pub fn turn_end(&self, msg: &Value, results: Value) -> Result<(), Error> {
        self.emit(object! {"type":"turn_end",message:msg.clone(),toolResults:results})
    }
}

#[cfg(test)]
mod print_run_tests {
    use super::*;
    use std::sync::Arc;

    fn outcome(text: &str) -> Result<Value, String> {
        Ok(Value::String(text.to_owned()))
    }

    #[test]
    fn print_run_decision_is_atomic_with_the_active_lifetime() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        assert_eq!(
            run.complete(epoch, outcome("during")),
            PrintCompletion::Rejected
        );
        assert!(run.rejected());
        // The same critical section that rejected the hook also published the
        // outcome the main thread reads when it reports the hook's error.
        assert!(matches!(run.take_late(), Some(Ok(value)) if value.as_str() == Some("during")));
        run.finish();
        assert!(run.rejected());
    }

    #[test]
    fn print_run_defers_only_after_the_winner_finished() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        run.finish();
        assert_eq!(
            run.complete(epoch, outcome("after")),
            PrintCompletion::Deferred
        );
        assert!(!run.rejected());
        assert!(matches!(run.take_late(), Some(Ok(value)) if value.as_str() == Some("after")));
    }

    #[test]
    fn stale_print_completion_cannot_reject_a_later_invocation() {
        let run = Arc::new(PrintRun::default());
        let first = PrintRun::begin(&run);
        let stale_epoch = first.epoch();
        let second = PrintRun::begin(&run);
        let current_epoch = second.epoch();
        assert_ne!(stale_epoch, current_epoch);
        // The old guard's drop must not disarm the invocation that replaced it.
        drop(first);
        assert!(!run.current(stale_epoch));
        assert!(run.current(current_epoch));
        run.start();
        assert_eq!(
            run.complete(stale_epoch, outcome("stale")),
            PrintCompletion::Stale
        );
        assert!(!run.rejected());
        assert!(run.take_late().is_none());
        assert_eq!(
            run.complete(current_epoch, outcome("current")),
            PrintCompletion::Rejected
        );
        assert!(run.rejected());
    }

    #[test]
    fn rejection_before_the_pre_send_hook_still_allows_the_winner_to_send() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        let (completion, abort) = run.decide(epoch, outcome("idle"));
        assert_eq!(completion, PrintCompletion::Rejected);
        assert!(!abort);
        assert!(run.rejected());
        assert!(run.begin_request());
        assert!(run.enter_request_hook());
        assert!(run.request_ready());
    }

    #[test]
    fn rejection_while_the_pre_send_hook_holds_the_request_cancels_it() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        assert!(run.begin_request());
        assert!(run.enter_request_hook());
        let (completion, abort) = run.decide(epoch, outcome("held"));
        assert_eq!(completion, PrintCompletion::Rejected);
        assert!(abort);
        assert!(!run.enter_request_hook());
        assert!(!run.request_ready());
    }

    #[test]
    fn rejection_after_a_completed_request_ends_the_next_turn() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        assert!(run.begin_request());
        assert!(run.request_ready());
        run.end_request();
        let (completion, abort) = run.decide(epoch, outcome("between requests"));
        assert_eq!(completion, PrintCompletion::Rejected);
        assert!(abort);
        assert!(!run.begin_request());
    }

    #[test]
    fn rejection_while_a_later_request_is_assembled_ends_the_turn() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        assert!(run.begin_request());
        assert!(run.request_ready());
        run.end_request();
        assert!(run.begin_request());
        let (completion, abort) = run.decide(epoch, outcome("next request"));
        assert_eq!(completion, PrintCompletion::Rejected);
        assert!(abort);
        assert!(!run.enter_request_hook());
        assert!(!run.request_ready());
    }

    #[test]
    fn rejection_after_the_request_was_ready_aborts_the_transport() {
        let run = Arc::new(PrintRun::default());
        let invocation = PrintRun::begin(&run);
        let epoch = invocation.epoch();
        run.start();
        assert!(run.begin_request());
        assert!(run.request_ready());
        let (completion, abort) = run.decide(epoch, outcome("in-flight"));
        assert_eq!(completion, PrintCompletion::Rejected);
        assert!(abort);
    }

    #[test]
    fn unarmed_print_run_keeps_no_lifetime_state() {
        let run = Arc::new(PrintRun::default());
        run.start();
        run.finish();
        assert_eq!(
            run.complete(0, outcome("unarmed")),
            PrintCompletion::Stale
        );
        assert!(!run.rejected());
        assert!(run.take_late().is_none());
    }
}

#[cfg(test)]
#[test]
fn print_mode_says_when_it_summarized_and_json_mode_notes_a_closed_pipe() {
    let overflow = object! {"type":"compaction_start",reason:"overflow"};
    let mut print = Events::new(false);
    assert_eq!(print.print_note(&overflow), None, "a subagent stays quiet");
    print.from_client = true;
    assert!(print.print_note(&overflow).is_some());
    assert_eq!(print.print_note(&object! {"type":"compaction_start",reason:"threshold"}), None);
    let mut json = Events::new(true);
    json.from_client = true;
    assert_eq!(json.print_note(&overflow), None);
    assert!(json.wrote_stdout(Err(io::ErrorKind::StorageFull.into())).is_err());
    assert!(!json.reader_gone());
    assert!(json.wrote_stdout(Err(io::ErrorKind::BrokenPipe.into())).is_err());
    assert!(json.reader_gone());
}
