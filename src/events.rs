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

pub enum EditorChange {
    Set(String),
    Paste(String),
    /// Replace the draft and place the cursor, keeping the text a live turn
    /// has already shown in its frame.
    Restore { text: String, cursor: usize },
}
#[derive(Default)]
pub(crate) struct Draft {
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
#[derive(Default)]
pub(crate) struct PrintRun {
    pub(crate) active: std::sync::atomic::AtomicBool,
    pub(crate) rejected: std::sync::atomic::AtomicBool,
    pub(crate) late: Mutex<Option<Result<Value, String>>>,
}

impl PrintRun {
    pub(crate) fn reset(&self) {
        self.active
            .store(false, std::sync::atomic::Ordering::Release);
        self.rejected
            .store(false, std::sync::atomic::Ordering::Release);
        self.late.lock().unwrap().take();
    }
    pub(crate) fn finish(&self) {
        self.active
            .store(false, std::sync::atomic::Ordering::Release);
    }
}

pub struct Events {
    enabled: bool,
    terminal: bool,
    fullscreen: bool,
    terminal_output: std::sync::Mutex<()>,
    transcript: Option<std::sync::Mutex<crate::interactive::transcript::Live>>,
    pub hide_thinking: bool,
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
    pub(crate) preflight_turn: bool,
    pub(crate) print_preflight_collisions: usize,
    pub(crate) print_run: std::sync::Arc<PrintRun>,
    pub(crate) preflight_request: Option<Value>,
    pub queue: Option<crate::rpc::SharedQueue>,
    pub cancel: crate::provider::Cancellation,
}
impl Events {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            terminal: false,
            fullscreen: false,
            terminal_output: Default::default(),
            transcript: None,
            hide_thinking: false,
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
            preflight_turn: false,
            print_preflight_collisions: 0,
            print_run: Default::default(),
            preflight_request: None,
            queue: Some(Default::default()),
            cancel: Default::default(),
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
        }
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
        if let Some(sender) = &self.channel {
            sender
                .send(crate::rpc::Input::Event(v))
                .map_err(|_| "RPC output closed")?;
            return Ok(());
        }
        if self.terminal && !v.has_key("parentToolCallId") {
            // Preserve the renderer's event order when tools publish concurrently.
            let _output = self.terminal_output.lock().unwrap();
            #[cfg(any(unix, windows))]
            match v["type"].as_str() {
                Some("turn_start") => crate::working_indicator::active(true)?,
                Some("agent_end" | "compaction_start") => {
                    crate::working_indicator::active(false)?
                }
                Some("auto_retry_start") => crate::working_indicator::retry_start(
                    v["attempt"].as_u64().unwrap_or(0),
                    v["maxAttempts"].as_u64().unwrap_or(0),
                    v["delayMs"].as_u64().unwrap_or(0),
                    &self.interrupt_key,
                )?,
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
                if let Some(renderer) = &self.transcript {
                    let display = self.transcript_display.lock().unwrap().clone();
                    renderer.lock().unwrap().render(
                        &v,
                        self.fullscreen,
                        self.hide_thinking,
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
            v.write(&mut out)?;
            out.write_all(b"\n")?;
            out.flush()?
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
    pub(crate) fn dequeue(&self, allow_follow: bool) -> Result<Vec<crate::rpc::TurnInput>, Error> {
        let Some(queue) = &self.queue else {
            return Ok(vec![]);
        };
        let mut q = queue.lock().unwrap();
        let items = q.take(allow_follow);
        if !items.is_empty() {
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
    pub fn end(&self, msg: &Value) -> Result<(), Error> {
        self.emit(object! {"type":"message_end",message:msg.clone()})
    }

    pub fn turn_end(&self, msg: &Value, results: Value) -> Result<(), Error> {
        self.emit(object! {"type":"turn_end",message:msg.clone(),toolResults:results})
    }
}
