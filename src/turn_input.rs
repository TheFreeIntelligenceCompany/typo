//! Prompt input while a model turn is streaming.
//!
//! Upstream Pi keeps one editor alive across a turn: the draft, the cursor,
//! Escape, Ctrl+C, Enter (steer), Alt+Enter (follow-up) and Alt+Up (dequeue)
//! all keep working while the model runs. A blocking `Agent::prompt` cannot do
//! that, so the turn runs on a scoped worker thread while the main thread keeps
//! driving the same `Editor`. Streamed output reaches the screen through the
//! working indicator's queue and is placed above the live prompt frame.
use crate::Error;
use crate::editor::Editor;
use crate::events::{Draft, EditorChange, Events};
use crate::rpc::SharedQueue;
use crate::terminal::{EditKey, EditorEvent, Key};
use json::JsonValue as Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Shared with the editor for the duration of one turn.
#[derive(Clone)]
pub(crate) struct Hooks {
    queue: SharedQueue,
    cancel: crate::provider::Cancellation,
    draft: Arc<Mutex<Draft>>,
    shutdown: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    /// Bytes streamed by the turn that are not yet on screen.
    stream: Arc<Mutex<Vec<u8>>>,
    /// The end of a running `!command`'s output, redrawn in place until the turn ends.
    shell: Arc<Mutex<ShellTail>>,
    /// Command output waiting for the streamed reply to finish a paragraph,
    /// and when it started waiting.
    deferred: Arc<Mutex<(Vec<u8>, Option<Instant>)>>,
    /// Command notices written during the turn, so a fullscreen view can keep them
    /// when a resize reloads the transcript (the session does not record them).
    notes: Arc<Mutex<Vec<String>>>,
    /// Ticks the spinner and stream flushes.
    next_frame: Arc<Mutex<Instant>>,
    hint: String,
    /// Not a reply: a `!command`, `/compact` or a workflow the person started.
    pub(crate) own_work: bool,
    /// Ctrl+C in an empty box stops it too, as it stops other commands.
    pub(crate) interrupt_stops: bool,
    /// The person's `!` lines that wait for the turn to end, for the rows above the prompt.
    shell_lines: Arc<Mutex<Vec<String>>>,
    subagents: Option<Arc<crate::subagent::SubagentManager>>,
    aside: Option<Arc<crate::aside::AsideManager>>,
    aside_ctx: Option<crate::aside::AsideRuntimeContext>,
    doc_panel: Option<Arc<crate::doc_panel::DocPanelManager>>,
    /// What `/panel` shows while the turn runs.
    panel: Option<Arc<crate::interactive::panel::Source>>,
    hide_thinking: Arc<AtomicBool>,
    transcript_display: crate::interactive::transcript::SharedDisplay,
    flush_held_text: Option<Arc<dyn Fn() + Send + Sync>>,
}
impl Hooks {
    pub(crate) fn new(
        queue: SharedQueue,
        cancel: crate::provider::Cancellation,
        draft: Arc<Mutex<Draft>>,
    ) -> Self {
        Self {
            queue,
            cancel,
            draft,
            shutdown: Arc::default(),
            done: Arc::default(),
            stream: Arc::default(),
            shell: Arc::default(),
            deferred: Arc::default(),
            notes: Arc::default(),
            next_frame: Arc::new(Mutex::new(Instant::now())),
            hint: String::new(),
            own_work: false,
            interrupt_stops: false,
            shell_lines: Arc::default(),
            subagents: None,
            aside: None,
            aside_ctx: None,
            doc_panel: None,
            panel: None,
            hide_thinking: Arc::new(AtomicBool::new(false)),
            transcript_display: Default::default(),
            flush_held_text: None,
        }
    }
    fn stream(&self) -> MutexGuard<'_, Vec<u8>> {
        self.stream.lock().unwrap()
    }
    /// Take a chunk of `!command` output. It is trimmed here, on the thread that reads the
    /// command, so a flood never queues up for the screen.
    pub(crate) fn shell_output(&self, chunk: &str) {
        self.shell.lock().unwrap().push(chunk);
    }
    /// The worker signals completion, including on unwind.
    pub(crate) fn finish(&self) {
        self.done.store(true, Ordering::SeqCst);
    }
    pub(crate) fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }
    pub(crate) fn shutdown_requested(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }
    pub(crate) fn stop_from_remote(&self) {
        self.cancel.abort();
        // A remote stop cannot press Esc twice, so it takes background agents too.
        if let Some(subagents) = self.subagents.clone() {
            let _ = std::thread::Builder::new()
                .name("typo-abort-subagents".into())
                .spawn(move || subagents.abort_all());
        }
    }
    /// An extension dialog is drawing and reading the console itself.
    pub(crate) fn blocked(&self) -> bool {
        crate::working_indicator::open_dialogs() > 0
    }
    /// True when streamed output or the spinner needs the frame repainted.
    pub(crate) fn needs_redraw(&self) -> bool {
        if let Some(flush) = &self.flush_held_text {
            flush();
        }
        let streaming = crate::working_indicator::pending_output();
        let aside_dirty = self.aside.as_ref().is_some_and(|a| a.take_dirty());
        let doc_dirty = self.doc_panel.as_ref().is_some_and(|d| d.take_dirty());
        let now = Instant::now();
        // Read `deferred` before taking `next_frame`: `write_output` holds
        // `deferred` while it takes `next_frame`, so the reverse order deadlocks.
        let overdue = self.deferred.lock().unwrap().1.is_some_and(|since| {
            since.elapsed() >= std::time::Duration::from_secs(2)
        });
        let mut next = self.next_frame.lock().unwrap();
        if streaming || aside_dirty || doc_dirty || overdue || now >= *next {
            *next = now + crate::working_indicator::turn_interval();
            return true;
        }
        false
    }
    /// Escape means "abort this turn" while it is streaming, unless the user
    /// is currently navigating/composing inside the shared document panel.
    pub(crate) fn intercept(&self, key: Key) -> Key {
        let stops = key == Key::Interrupt && self.interrupt_stops && !self.cancel.aborted() && {
            let draft = self.draft.lock().unwrap();
            draft.before.is_empty() && draft.after.is_empty()
        };
        if stops {
            return Key::Edit(EditKey::App(EditorEvent::AbortTurn));
        }
        if key == Key::Cancel {
            if self.doc_panel.as_ref().is_some_and(|d| d.is_focused()) {
                return Key::Cancel;
            }
            Key::Edit(EditKey::App(EditorEvent::AbortTurn))
        } else {
            key
        }
    }
    pub(crate) fn aside_context(&self) -> Option<crate::aside::AsideRuntimeContext> {
        self.aside_ctx.clone()
    }
    /// Rows the frame owner draws above the prompt.
    /// In fullscreen viewport mode, pass `include_tail = false` because the
    /// live streaming response is rendered directly inside the transcript
    /// viewport under the last message (avoiding any bottom-to-top jump).
    pub(crate) fn rows_for(&self, width: usize, height: usize, include_tail: bool) -> Vec<String> {
        let mut rows = if include_tail {
            self.tail_rows(width, height)
        } else {
            Vec::new()
        };
        crate::working_indicator::agents_running(
            self.subagents.as_ref().is_some_and(|s| s.running_agents() > 0),
        );
        // Full screen already streams the whole reasoning into the transcript.
        if include_tail {
            for row in crate::working_indicator::live_thinking_rows(width) {
                rows.push(crate::editor_layout::status_line(&row, width));
            }
        }
        if let Some(line) = crate::working_indicator::turn_line_frame() {
            rows.push(crate::editor_layout::status_line(&line, width));
        } else if !include_tail {
            // Keep a steady 1-row status slot in fullscreen so the transcript
            // doesn't bounce when `Waiting for model…` appears and disappears.
            rows.push(crate::editor_layout::status_line("", width));
        }
        // In regular (non-fullscreen) mode show wait tips; in fullscreen omit the
        // popping tip row so the transcript layout never jumps vertically.
        if include_tail
            && let Some(tip) = crate::working_indicator::wait_tip_row(width)
        {
            rows.push(crate::editor_layout::status_line(&tip, width));
        }
        // Live Aside companion panel (streaming progress narrations + side Q&A).
        if let Some(aside) = &self.aside {
            for row in aside.render_panel_lines(width) {
                rows.push(crate::editor_layout::status_line(&row, width));
            }
        }
        // Kimi-style graphical rounded subagent Updates Panel drawn above the prompt
        // whenever subagents are actively running or recently completed during this turn.
        if let Some(subagents) = &self.subagents {
            let records = subagents.live_panel_records();
            for row in crate::interactive::tasks::render_live_panel(&records, width, false) {
                rows.push(crate::editor_layout::status_line(&row, width));
            }
        }
        let (steering, follow_up) = self
            .queue
            .lock()
            .map(|queue| queue.previews())
            .unwrap_or_default();
        let dim = |text: String| format!(" {}", crate::canvas::dim(&text));
        // A long list must not push the other list, its hint or the message box off the screen.
        // In a very short window each list is only a count.
        let most = if height < 14 { 0 } else { (height.saturating_sub(10) / 3).clamp(1, 5) };
        let more = |count: usize| {
            let text = if most == 0 { format!("{count} waiting") } else { format!("+{count} more waiting") };
            crate::editor_layout::status_line(&format!(" {}", crate::canvas::dim(&text)), width)
        };
        let mut queued = 0;
        for message in steering.iter().take(most) {
            rows.push(crate::editor_layout::status_line(
                &dim(format!("Queued: {}", one_line(message))),
                width,
            ));
            queued += 1;
        }
        for message in follow_up.iter().take(most) {
            rows.push(crate::editor_layout::status_line(
                &dim(format!("Follow-up: {}", one_line(message))),
                width,
            ));
            queued += 1;
        }
        let hidden = steering.len() + follow_up.len() - queued;
        if hidden > 0 {
            rows.push(more(hidden));
        }
        if queued + hidden > 0 {
            rows.push(crate::editor_layout::status_line(
                // Says when a steering message is read; it can be minutes away.
                &dim(if self.own_work {
                    format!("↳ Sent when this ends · {} to edit all queued messages", self.hint)
                } else if steering.is_empty() {
                    format!("↳ {} to edit all queued messages", self.hint)
                } else if let Some(stop) = crate::working_indicator::slow_command() {
                    format!("↳ Read when the command ends · {stop} stops it and keeps your message · {} to edit", self.hint)
                } else {
                    format!("↳ Read after this step · {} to edit all queued messages", self.hint)
                }),
                width,
            ));
        }
        let shell_lines = self.shell_lines.lock().unwrap();
        for line in shell_lines.iter().take(most) {
            rows.push(crate::editor_layout::status_line(&dim(format!("Queued: {}", one_line(line))), width));
        }
        if shell_lines.len() > most {
            rows.push(more(shell_lines.len() - most));
        }
        if !shell_lines.is_empty() {
            let ends = if self.own_work { "this ends" } else { "the reply ends" };
            rows.push(crate::editor_layout::status_line(
                &dim(if shell_lines.len() == 1 && !shell_lines[0].starts_with(['!', '/']) {
                    format!("↳ Sent when {ends} · {} to edit", self.hint)
                } else if shell_lines.len() == 1 {
                    format!("↳ Your own command, runs when {ends} · {} to edit", self.hint)
                } else {
                    format!("↳ In this order when {ends} · {} to edit the last", self.hint)
                }),
                width,
            ));
        }
        rows.retain(|row| !row.is_empty());
        rows
    }
    /// The unterminated part of the streamed text, wrapped into frame rows.
    /// Complete lines go to the conversation above the frame instead.
    fn tail_rows(&self, width: usize, height: usize) -> Vec<String> {
        let tail = self.tail();
        if tail.is_empty() {
            return Vec::new();
        }
        let plain = crate::interactive::transcript::styles().replace_all(&tail, "");
        let plain = crate::interactive::transcript::renderer_text(&plain);
        if plain.is_empty() {
            return Vec::new();
        }
        let pastes = crate::editor::Pastes::default();
        let budget = height.saturating_sub(6).max(1);
        // Only the last lines can show, so only they are wrapped.
        let from = plain.rmatch_indices('\n').nth(budget).map_or(0, |(at, _)| at + 1);
        let plain = &plain[from..];
        let layout = crate::editor_layout::Layout::new(plain, plain.len(), width.max(1), &pastes);
        let ranges = layout.row_ranges();
        ranges[ranges.len().saturating_sub(budget)..]
            .iter()
            .map(|range| plain[range.clone()].to_owned())
            .collect()
    }
    fn tail(&self) -> String {
        let stream = self.stream();
        let mut tail = String::from_utf8_lossy(&stream).into_owned();
        tail.push_str(self.shell.lock().unwrap().shown());
        tail
    }
    /// Styled unterminated streaming text for in-place fullscreen viewport display.
    pub(crate) fn live_tail_text(&self) -> String {
        let tail = self.tail();
        if tail.is_empty() {
            return String::new();
        }
        crate::interactive::transcript::renderer_text(&tail)
    }
    /// Streamed bytes that can be written above the frame without splitting a
    /// line, merged from the indicator's queue.
    pub(crate) fn take_notes(&self) -> Vec<String> {
        std::mem::take(&mut *self.notes.lock().unwrap())
    }
    pub(crate) fn take_output(&self, viewport: bool, finish: bool) -> (usize, Vec<u8>) {
        let mut stream = self.stream();
        stream.extend(crate::working_indicator::take_output());
        let mut rewind = apply_progress_rewrites(&mut stream);
        let mut output = Vec::new();
        if !viewport && rewind > 0 {
            // Text replaced before it was printed is gone already; the rows above are on screen.
            output = format!("\r\x1b[{rewind}A\x1b[J").into_bytes();
            rewind = 0;
        }
        if finish {
            if !stream.is_empty() && !stream.ends_with(b"\n") {
                stream.push(b'\n');
            }
            output.append(&mut stream);
            let mut deferred = self.deferred.lock().unwrap();
            output.append(&mut deferred.0);
            deferred.1 = None;
            let shell = std::mem::take(&mut *self.shell.lock().unwrap());
            if !shell.text.is_empty() {
                output.extend_from_slice(shell.shown().as_bytes());
                output.push(b'\n');
            }
            return (rewind, output);
        }
        self.shell.lock().unwrap().changed = false;
        if let Some(end) = stream.iter().rposition(|byte| *byte == b'\n') {
            output.extend(stream.drain(..=end));
        }
        // Hold notices until the reply finishes a paragraph, so they don't split
        // one; a reply that stalls mid-paragraph shows them after two seconds.
        let mut deferred = self.deferred.lock().unwrap();
        if let Some(since) = deferred.1 {
            if let Some(at) = paragraph_end(&output) {
                let mut notice = std::mem::take(&mut deferred.0);
                notice.extend_from_slice(LIVE_NOTE.as_bytes());
                notice.push(b'\n');
                output.splice(at..at, notice);
                deferred.1 = None;
            } else if since.elapsed() >= std::time::Duration::from_secs(2) {
                output.append(&mut deferred.0);
                deferred.1 = None;
            }
        }
        (rewind, output)
    }
    pub(crate) fn needs_flush(&self) -> bool {
        if crate::working_indicator::pending_output() {
            return true;
        }
        let stream = self.stream();
        stream.contains(&b'\n')
            || self.shell.lock().unwrap().changed
            || self.deferred.lock().unwrap().1.is_some()
    }
    /// Publish the live cursor and collect extension draft edits.
    pub(crate) fn sync_draft(&self, before: String, after: String) -> Vec<EditorChange> {
        let mut draft = self.draft.lock().unwrap();
        draft.before = before;
        draft.after = after;
        std::mem::take(&mut draft.changes)
    }
    /// Queue a submitted message: Enter steers, Alt+Enter is a follow-up.
    fn push(&self, text: &str, follow_up: bool) {
        let mut queue = self.queue.lock().unwrap();
        let delivery = if follow_up { "followUp" } else { "steer" };
        let _ = queue.push_user((text.to_owned(), Vec::new()), &Value::from(delivery));
    }
    fn show_shell_lines(&self, commands: &[String]) {
        *self.shell_lines.lock().unwrap() = commands.to_vec();
    }
    fn clear_draft(&self) {
        let mut draft = self.draft.lock().unwrap();
        draft.before.clear();
        draft.after.clear();
        draft.changes.push(EditorChange::Restore {
            text: String::new(),
            cursor: 0,
        });
    }
    /// Put command output above the prompt without waiting for the worker. The
    /// next editor frame flushes complete lines, just like streamed text.
    fn write_output(&self, text: &str) {
        crate::interactive::tool_rows::interrupt();
        let mut stream = self.stream();
        // A reply is streaming a paragraph; `take_output` adds the notice
        // after it.
        let mut deferred = self.deferred.lock().unwrap();
        let idle = (stream.is_empty() || stream.ends_with(b"\n"))
            && !crate::working_indicator::pending_output();
        let target: &mut Vec<u8> = if idle && deferred.1.is_none() {
            &mut stream
        } else {
            deferred.1.get_or_insert_with(Instant::now);
            &mut deferred.0
        };
        for line in text.strip_suffix('\n').unwrap_or(text).split('\n') {
            target.extend_from_slice(LIVE_NOTE.as_bytes());
            target.extend_from_slice(line.as_bytes());
            target.push(b'\n');
        }
        *self.next_frame.lock().unwrap() = Instant::now();
    }
    /// Upstream `restoreQueuedMessagesToEditor`: queued text first, then the
    /// draft that was already in the editor. `later`: messages that waited behind a command.
    fn restore(&self, later: Vec<String>, current: &str) -> Option<(EditorChange, usize)> {
        let mut restored = self.queue.lock().unwrap().restore();
        restored.extend(later);
        if restored.is_empty() {
            return None;
        }
        let text = restored_editor_text(restored.join("\n\n"), current);
        let cursor = text.len();
        Some((EditorChange::Restore { text, cursor }, restored.len()))
    }
}

/// Something for the model, not a `!` line or a command Typo runs itself.
fn is_message(editor: &Editor, line: &str) -> bool {
    !line.starts_with('!')
        && !crate::builtin_files::plan_off(line)
        && !matches!(line.split_whitespace().next(), Some("/connect" | "/disconnect"))
        && line.trim() != "/plan"
        && !editor.commands.immediate_command(line)
}

/// The messages that wait among commands, taken out in the order they were entered.
fn take_messages(commands: &mut Vec<String>, is_message: impl Fn(&str) -> bool) -> Vec<String> {
    let (messages, lines) = std::mem::take(commands).into_iter().partition(|line| is_message(line));
    *commands = lines;
    messages
}

/// Alt+Up: the last waiting command or `!` line, for an empty message box only. Joined with a
/// message it would be sent to the model.
fn take_queued_line(commands: &mut Vec<String>, current: &str) -> Option<String> {
    if current.trim().is_empty() { commands.pop() } else { None }
}

/// An unsent `!` line does not join returned messages: that would send it to the model.
fn is_shell_draft(current: &str) -> bool {
    current.trim_start().starts_with('!')
}

/// Esc or a failed reply: nothing that waits runs. A single line goes back to the message box
/// when that is empty and no message is `returning` to it; otherwise they are returned to be
/// named, with an unsent `!` line that makes room for the messages.
fn stop_queued_lines(commands: &mut Vec<String>, returning: bool, current: &str) -> (Option<String>, Vec<String>) {
    let mut lines = std::mem::take(commands);
    let back = if !returning && current.trim().is_empty() && lines.len() == 1 { lines.pop() } else { None };
    if returning && is_shell_draft(current) {
        lines.push(current.to_owned());
    }
    (back, lines)
}

fn not_run_note(lines: &[String]) -> String {
    let lines: Vec<_> = lines.iter().map(|line| one_line(line)).collect();
    format!("Not run: {}. Press ↑ in an empty message box to find it again.", lines.join(" · "))
}

/// What a failed reply says about what waited for it.
fn held_note(in_box: bool, not_run: &[String]) -> Option<String> {
    let mut note = String::new();
    if in_box {
        note.push_str(" What was waiting is back in the message box, not sent.");
    }
    if !not_run.is_empty() {
        note.push_str(&format!(" {}", not_run_note(not_run)));
    }
    (!note.is_empty()).then(|| format!("The reply failed.{note}"))
}

fn put_back(text: String) -> EditorChange {
    EditorChange::Restore { cursor: text.len(), text }
}

/// As much as the saved message keeps.
const SHELL_BYTES: usize = 50 * 1024;
const SHELL_LINES: usize = 2000;

/// The end of a `!command`'s output: all the live view keeps of it, so a flood of output costs
/// a fixed amount of memory and of drawing per frame.
#[derive(Default)]
struct ShellTail {
    text: String,
    changed: bool,
}

impl ShellTail {
    fn push(&mut self, chunk: &str) {
        // Only the unfinished line and the new piece can hold a carriage return.
        let open = self.text.rfind('\n').map_or(0, |at| at + 1);
        self.text.push_str(chunk);
        if let std::borrow::Cow::Owned(line) = crate::shell::fold_cr(&self.text[open..]) {
            self.text.replace_range(open.., &line);
        }
        self.changed = true;
        if self.text.len() > 2 * SHELL_BYTES {
            let mut cut = self.text.len() - SHELL_BYTES - 4;
            while !self.text.is_char_boundary(cut) {
                cut -= 1;
            }
            self.text.drain(..cut);
        }
    }
    /// The last whole lines within both limits, without the final line break.
    fn shown(&self) -> &str {
        let text = self.text.strip_suffix('\n').unwrap_or(&self.text).trim_end_matches('\r');
        let mut from = text.len().saturating_sub(SHELL_BYTES);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        if from > 0
            && !text[..from].ends_with('\n')
            && let Some(at) = text[from..].find('\n')
        {
            from += at + 1;
        }
        let kept = &text[from..];
        kept.rmatch_indices('\n').nth(SHELL_LINES - 1).map_or(kept, |(at, _)| &kept[at + 1..])
    }
}

/// The live half of one turn: commands run here while the worker streams.
///
/// Upstream Pi dispatches a command from the same event loop that is awaiting
/// the agent. The Rust turn moves the agent to a worker, so a command cannot
/// borrow it. `ActiveRun` is the same journal-and-selection handle RPC uses: it
/// keeps the durable append position, model and thinking selection, and the
/// session tree visible while the worker owns `Agent`.
#[derive(Clone)]
struct LiveTurn {
    active: Arc<Mutex<crate::agent::ActiveRun>>,
    commands: crate::extensions::Commands,
    queue: SharedQueue,
    cancel: crate::provider::Cancellation,
    draft: Arc<Mutex<Draft>>,
    hooks: Hooks,
    mode: String,
    external_editor: String,
    system_prompt: Value,
    system_prompt_options: Value,
    trusted: bool,
    cache_mode: &'static str,
    command_threads: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>>,
    /// Templates, skills and extension commands by name.
    known: Vec<String>,
    /// `/skill:name` can also name a guide that is looked up when sent.
    guides: bool,
}

/// What to say instead of sending a `/word` that is no command, by the idle prompt's
/// rule, and whether more than the name was typed, so a second Enter may send it.
fn mistyped(text: &str, known: &[String], guides: bool) -> Option<(String, bool)> {
    let word = text.split_whitespace().next()?;
    let bare = word.strip_prefix('/')?;
    if bare.is_empty() || bare.contains('/') || text.contains('\n')
        || crate::interactive::is_builtin_name(bare)
        || matches!(bare, "debug" | "?")
        || crate::editor_completion::builtin_names().any(|name| name == bare)
        || known.iter().any(|name| name == bare)
        || guides && crate::freepi::skill_lookup::command(text).is_some()
    {
        return None;
    }
    let others: Vec<&str> = known.iter().map(String::as_str).collect();
    let suggestion = crate::interactive::unknown_command(bare, &others);
    let more = text != word;
    if more && suggestion.is_none() {
        return None;
    }
    let message = suggestion.unwrap_or_else(|| format!("Unknown command \"{word}\". Type /help to see commands."));
    Some((message, more))
}

impl LiveTurn {
    /// The context a command receives from Pi: the live session tree, current
    /// entries, queue state, busy flag and editor draft.
    fn context(&self) -> Value {
        let active = self.active.lock().unwrap();
        let session = active.journal.writer.lock().unwrap();
        let window = active.context_window(&session);
        let leaf = Some(session.leaf_id());
        let mut context = json::object! {
            mode:self.mode.as_str(),header:session.header.clone(),entries:session.transcript.clone(),leafId:session.leaf_id().clone(),
            projection:crate::session_message::extension_projection(&session.transcript,leaf,window),
            labels:crate::session::resolved_labels(&session.transcript),
            file:session.path.to_str().filter(|path|!path.is_empty()),sessionName:active.journal.name(&session),
            thinkingLevel:active.thinking(),model:active.model_description(),
            systemPrompt:self.system_prompt.clone(),busy:!self.hooks.finished(),
            pending:self.queue.lock().map(|queue|queue.has_messages()).unwrap_or(false),
            trusted:self.trusted,systemPromptOptions:self.system_prompt_options.clone()
        };
        if self.mode == "tui" {
            let (width, height) = crate::interactive::terminal_dimensions();
            context["terminalSize"] = json::object! {columns:width,rows:height};
            let draft = self.draft.lock().unwrap();
            context["editorDraft"] = json::object! {before:draft.before.as_str(),after:draft.after.as_str()};
            context["externalEditor"] = self.external_editor.as_str().into();
        }
        context
    }
    fn is_extension_command(&self, text: &str) -> bool {
        self.commands.resolve(text).is_some()
    }
    /// Dispatch an extension command now and keep listening for editor keys.
    fn spawn_command(&self, text: &str) {
        let Some((name, args)) = self
            .commands
            .resolve(text)
            .map(|(name, args)| (name.to_owned(), args.to_owned()))
        else {
            return;
        };
        let live = self.clone();
        let context = live.context();
        let command_threads = Arc::clone(&self.command_threads);
        let thread = std::thread::spawn(move || {
            let commands = live.commands.clone();
            let update_live = live.clone();
            let mut select_session = |request| live.handle_action(request);
            let result = commands.invoke(
                &name,
                &args,
                context,
                &live.cancel,
                |event| update_live.update(event),
                &mut select_session,
            );
            if let Err(error) = result {
                let error = crate::interactive::strip_ansi_and_controls(&error.to_string(), true);
                update_live.write(&format!("Extension command /{name}: {error}"));
            }
        });
        command_threads.lock().unwrap().push(thread);
    }
    /// Extension commands can outlive the model response. Wait for the ones
    /// this turn started before merging the journal back into the agent, so a
    /// final `appendEntry` or `setSessionName` is not written to an orphaned
    /// writer.
    fn join_commands(&self) {
        let threads = std::mem::take(&mut *self.command_threads.lock().unwrap());
        for thread in threads {
            let _ = thread.join();
        }
    }
    fn update(&self, event: Value) -> Result<(), Error> {
        match event["type"].as_str() {
            Some("wait_for_idle") => {
                self.wait_for_idle(&event["id"]);
                Ok(())
            }
            Some("extension_abort") => {
                self.cancel.abort();
                Ok(())
            }
            Some("extension_shutdown") => {
                self.hooks.shutdown.store(true, Ordering::SeqCst);
                self.cancel.abort();
                Ok(())
            }
            Some("extension_error") => {
                self.write(
                    event["error"]
                        .as_str()
                        .unwrap_or("Extension command failed"),
                );
                Ok(())
            }
            Some("extension_ui_request") if event["method"] == "notify" => {
                if let Some(message) = event["message"].as_str() {
                    self.write(message);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    /// `Shift+Tab` during a reply: the request under way keeps its level, the next
    /// model call gets the new one.
    fn cycle_thinking(&self, editor: &mut Editor) {
        let mut active = self.active.lock().unwrap();
        let Some(level) = active.next_thinking() else {
            drop(active);
            self.write("Current model does not support thinking");
            return;
        };
        let changed = active.set_thinking(level);
        let model = active.selected_name();
        drop(active);
        let saved = changed.and_then(|_| {
            model.map_or(Ok(()), |model| crate::interactive::save_thinking_level(&model, level, &self.commands))
        });
        match saved {
            Ok(()) => {
                editor.set_footer_thinking(level);
                self.write(&format!("Thinking level: {level}, from the next model call."));
            }
            Err(error) => self.write(&error.to_string()),
        }
    }
    /// `ctx.waitForIdle()` resolves with a fresh context after the turn's
    /// settlement. The worker sets `done` before it is joined, so the new
    /// context already has the final assistant entry and `busy:false`.
    fn wait_for_idle(&self, id: &Value) {
        while !self.hooks.finished() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = self.commands.ui_response(&json::object! {
            id:id.clone(),value:self.context()
        });
    }
    fn handle_action(
        &self,
        request: crate::extensions::SessionAction,
    ) -> Result<Value, Error> {
        use crate::extensions::SessionAction;
        match request {
            SessionAction::Model(model) => {
                let mut active = self.active.lock().unwrap();
                let Some((description, events)) = active.apply_extension_model(&model)? else {
                    return Ok(Value::Null);
                };
                drop(active);
                for event in events {
                    if event["type"] == "model_select" {
                        self.write(&format!(
                            "Model: {}",
                            event["model"]["id"].as_str().unwrap_or("unknown")
                        ));
                    }
                }
                Ok(description)
            }
            SessionAction::Thinking(level) => {
                let mut active = self.active.lock().unwrap();
                let event = active.set_thinking(&level)?;
                let current = active.thinking().to_owned();
                drop(active);
                if let Some(event) = event {
                    self.write(&format!(
                        "Thinking: {}",
                        event["level"].as_str().unwrap_or(&current)
                    ));
                }
                Ok(current.into())
            }
            SessionAction::AppendEntry(entry) => self
                .active
                .lock()
                .unwrap()
                .append_extension_entry_value(entry),
            SessionAction::SendMessage {
                draft,
                options,
                busy,
                ..
            } => {
                if busy
                    && options["deliverAs"] != "nextTurn"
                    && options["triggerTurn"] != false
                {
                    let message = crate::agent::Agent::custom_turn_input(&draft)?;
                    let mut queue = self.queue.lock().unwrap();
                    queue.push_custom(message, options["deliverAs"] == "followUp");
                    return Ok(Value::Null);
                }
                Err("Custom messages are unavailable after the turn settles".into())
            }
            SessionAction::SendUserMessage {
                content,
                options,
                busy,
                ..
            } => {
                if busy {
                    let prompt = crate::input::extension_prompt(&content)?;
                    let mut queue = self.queue.lock().unwrap();
                    queue.push_user(prompt, &options["deliverAs"])?;
                    return Ok(Value::Null);
                }
                Err("User messages are unavailable after the turn settles".into())
            }
            _ => Err("This session action is unavailable during a live turn".into()),
        }
    }
    /// `/session` and `/name` only need the live session, not the worker's
    /// `Agent`, so they can answer at the moment they are submitted.
    fn local(&self, text: &str) -> bool {
        if text == "/session" || text == "/status" {
            self.write_session_info(false);
            true
        } else if text == "/name" || text.starts_with("/name ") {
            let name = text.strip_prefix("/name").unwrap_or("").trim();
            if name.is_empty() {
                let active = self.active.lock().unwrap();
                let writer = active.journal.writer.lock().unwrap();
                match active.journal.name(&writer) {
                    Some(name) => self.write(&format!(
                        "Session name: {}",
                        crate::interactive::printable(name)
                    )),
                    None => self.write("Usage: /name <name>"),
                }
            } else if let Err(error) = self.rename(name) {
                self.write(&format!("Could not set session name: {error}"));
            } else {
                self.write(&format!(
                    "Session name set: {}",
                    crate::interactive::printable(name)
                ));
            }
            true
        } else {
            false
        }
    }
    fn write_session_info(&self, cost_first: bool) {
        let active = self.active.lock().unwrap();
        let session = active.journal.whole(&active.journal.writer.lock().unwrap());
        let file = session.path.to_string_lossy();
        let stats = crate::session::stats(
            &session.header["id"],
            (!file.is_empty()).then_some(&file),
            &session.transcript,
        );
        let report = crate::usage::Report::from_entries(&session.transcript, |provider, model| {
            active.cache_read_price(provider, model)
        });
        let status = active.cache_warming_status(self.cache_mode);
        let selected = active.selected_name();
        let text = crate::interactive::session_info_block(&crate::interactive::SessionInfo {
            stats: &stats,
            name: session.name(),
            cache_mode: self.cache_mode,
            cache_status: &status,
            report: &report,
            cost: stats["cost"].as_f64().unwrap_or(0.),
            selected: selected.as_deref(),
            cost_first,
        });
        drop(active);
        self.write(&text);
    }
    fn rename(&self, name: &str) -> Result<(), Error> {
        self.active.lock().unwrap().rename(name)?;
        Ok(())
    }
    fn write(&self, text: &str) {
        let block = crate::interactive::notice_block(text);
        self.hooks.notes.lock().unwrap().push(block.trim_end_matches('\n').to_owned());
        self.hooks.write_output(&block);
    }
}

/// The byte offset just past the last blank row (ignoring styling) in
/// flushed rows: where a paragraph ended.
fn paragraph_end(output: &[u8]) -> Option<usize> {
    let mut end = None;
    let mut start = 0;
    for (i, &byte) in output.iter().enumerate() {
        if byte == b'\n' {
            let row = String::from_utf8_lossy(&output[start..i]);
            if crate::interactive::strip_ansi_and_controls(&row, false).trim().is_empty() {
                end = Some(i + 1);
            }
            start = i + 1;
        }
    }
    end
}

pub(crate) fn restored_editor_text(queued: String, current: &str) -> String {
    if current.trim_matches(typo::ecmascript_whitespace).is_empty() {
        queued
    } else {
        format!("{queued}\n\n{current}")
    }
}

/// Invisible, on every line of a notice written into a running reply: the reply rewrites
/// its own last lines by count, and those counts must pass over notices.
// ponytail: fullscreen only. Inline mode leaves those rewrites to the terminal, which
// cannot skip a line; holding notices to the end of the block would cover it.
pub(crate) const LIVE_NOTE: &str = "\x1b]typo-live\x07";

/// Live::render overwrites a partial tool result using a carriage return and
/// erase-line, or cursor-up and erase-display. Apply those edits to the view's
/// text and return how many previously published lines the replacement spans.
pub(crate) fn apply_progress_rewrites(stream: &mut Vec<u8>) -> usize {
    if !stream.contains(&b'\r') {
        return 0;
    }
    let bytes = std::mem::take(stream);
    let mut rest = bytes.as_slice();
    let mut rewind = 0usize;
    while let Some(at) = rest.iter().position(|&b| b == b'\r') {
        stream.extend_from_slice(&rest[..at]);
        rest = &rest[at + 1..];
        let rows = if let Some(next) = rest
            .strip_prefix(b"\x1b[2K")
            .or_else(|| rest.strip_prefix(b"\x1b[J"))
        {
            rest = next;
            0
        } else if let Some(csi) = rest.strip_prefix(b"\x1b[")
            && let Some(n) = csi.iter().position(|b| !b.is_ascii_digit())
            && let Some(next) = csi[n..].strip_prefix(b"A\x1b[J")
            && let Some(rows) = std::str::from_utf8(&csi[..n])
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
        {
            rest = next;
            rows
        } else {
            stream.push(b'\r');
            continue;
        };
        let line_start = stream
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        stream.truncate(line_start);
        let mut notices = Vec::new();
        let mut remaining = rows;
        while remaining > 0 {
            if stream.is_empty() {
                rewind = rewind.saturating_add(remaining);
                break;
            }
            stream.pop();
            let start = stream
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1);
            let line = stream.split_off(start);
            if line.windows(LIVE_NOTE.len()).any(|w| w == LIVE_NOTE.as_bytes()) {
                notices.push(line);
            } else {
                remaining -= 1;
            }
        }
        for line in notices.into_iter().rev() {
            stream.extend(line);
            stream.push(b'\n');
        }
    }
    stream.extend_from_slice(rest);
    rewind
}

pub(crate) fn one_line(text: &str) -> String {
    crate::interactive::transcript::renderer_text(text).replace(['\t', '\r', '\n'], " ")
}

/// One live turn: the worker owns the agent, the main thread the editor.

struct Done(Arc<AtomicBool>);
impl Drop for Done {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// What one live turn produced.
pub(crate) struct Turn {
    pub(crate) result: Result<String, Error>,
    /// Submissions to dispatch once the agent is available.
    pub(crate) commands: Vec<String>,
}

/// Run one prompt, keeping the prompt live until the turn ends.
pub(crate) fn run(
    agent: &mut crate::agent::Agent,
    sink: &mut Events,
    editor: &mut Editor,
    prompt: String,
    commands_allowed: bool,
    images: Vec<Value>,
    prepared: Option<crate::rpc::Prompt>,
) -> Result<Turn, Error> {
    let markdown = crate::interactive::markdown::Markdown::for_agent(agent);
    editor.set_scrollbar(
        agent.settings.fullscreen_scrollbar,
        markdown.scrollbar_styles(),
    );
    editor.set_search_styles(markdown.search_styles());
    editor.set_padding_x(agent.settings.editor_padding_x);
    editor.set_bottom_margin(agent.settings.fullscreen_bottom_margin);
    editor.markdown = Some(markdown);
    editor.commands = crate::editor_completion::Catalog::load(agent);
    editor.set_shortcuts(&agent.extension_commands().shortcuts);
    editor.set_widget_host(agent.extension_commands().widget_host());
    let mut footer = crate::footer::Footer::from_agent(agent);
    // The conversation does not hold this message yet, and it may start or end planning.
    if prompt.starts_with("/plan ") {
        footer.planning = true;
    } else if crate::builtin_files::go_ahead(&prompt) {
        footer.planning = false;
    }
    footer.title_from(&prompt);
    editor.set_footer(footer);
    let external = agent.settings.external_editor.clone();
    sink.hide_thinking = agent.settings.hide_thinking;
    sink.transcript_display = agent.settings.transcript_display.clone();
    sink.set_transcript_renderers(agent);
    // Interactive mode has no steering queue of its own; a live turn needs one
    // so Enter/Alt+Enter can hand the message to the running prompt.
    let installing = sink.queue.is_none();
    if installing {
        let modes = agent.settings.queue_modes;
        sink.queue = Some(std::sync::Arc::new(Mutex::new(
            crate::rpc::Queues::with_modes(modes),
        )));
    }
    let queue = sink.queue.clone().unwrap_or_default();
    let mut hooks = Hooks::new(queue.clone(), sink.cancel.clone(), sink.draft_handle());
    let live_hide_thinking = Arc::new(AtomicBool::new(agent.settings.hide_thinking));
    sink.hide_thinking_live = Some(Arc::clone(&live_hide_thinking));
    hooks.hide_thinking = live_hide_thinking;
    hooks.transcript_display = agent.settings.transcript_display.clone();
    hooks.transcript_display.lock().unwrap().pins_notices = true;
    editor.sync_display();
    hooks.subagents = Some(agent.subagents.clone());
    let mut source = crate::interactive::panel::Source::from_agent(agent);
    source.turn = Some(Arc::clone(&hooks.done));
    hooks.panel = Some(Arc::new(source));
    hooks.shutdown = sink.shutdown_handle();
    hooks.flush_held_text = sink.held_text_flusher();
    hooks.hint = editor
        .turn_key_label(Key::Edit(EditKey::App(EditorEvent::Dequeue)), "Alt+Up")
        .to_owned();
    // Any streamed output still buffered belongs above the new frame.
    sink.frame_terminal_progress(true)?;
    let interrupt = editor.turn_key_label(Key::Cancel, "escape");
    sink.interrupt_key = if interrupt == "unbound" {
        String::new()
    } else {
        crate::keybindings::format_keys(interrupt, false)
    };
    let pending = crate::working_indicator::framed(true);
    hooks.stream().extend(pending);
    // Working from the moment the message is sent, not from the first event.
    crate::working_indicator::stop_key(&sink.interrupt_key);
    let shell = commands_allowed && prepared.is_none() && prompt.starts_with('!');
    let long = if commands_allowed && prepared.is_none() { crate::interactive::long_command(&prompt) } else { None };
    hooks.own_work = shell || long.is_some();
    hooks.interrupt_stops = long.is_some();
    let view = hooks.clone();
    if shell {
        crate::freepi::checkpoints::settle();
    }
    let message = long.or(shell.then_some("Running")).map(crate::working_indicator::swap_message);
    crate::working_indicator::active(true)?;
    // RPC uses the same handle to keep selection and session writes live while
    // its worker owns the agent. The interactive turn needs exactly that.
    let active = Arc::new(Mutex::new(crate::agent::ActiveRun::begin(agent)));
    let aside_mgr = agent.aside.clone();
    let aside_ctx = agent.aside_runtime_context(Some(Arc::clone(&active)));
    hooks.aside = Some(Arc::clone(&aside_mgr));
    hooks.aside_ctx = Some(aside_ctx.clone());
    hooks.doc_panel = Some(agent.doc_panel.clone());
    let live = LiveTurn {
        active,
        commands: agent.extension_commands().clone(),
        queue: queue.clone(),
        cancel: sink.cancel.clone(),
        draft: sink.draft_handle(),
        hooks: hooks.clone(),
        mode: sink.mode().to_owned(),
        external_editor: external.clone(),
        system_prompt: agent.system_prompt_value(),
        system_prompt_options: agent.system_prompt_options_public(),
        trusted: agent.prompt_resources.trusted,
        cache_mode: agent.settings.cache_warming_mode,
        command_threads: Arc::new(Mutex::new(Vec::new())),
        known: agent.commands().iter().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect(),
        guides: agent.accepts_guide_command("/skill:guide"),
    };
    editor.set_turn(Some(hooks.clone()));
    editor.show_turn_prompt(&prompt);
    let sent = prompt.clone();
    sink.take_resend_offer();
    aside_mgr.spawn_turn_narrator(aside_ctx, Arc::clone(&hooks.done));

    let (result, (mut commands, stopped_note)) = std::thread::scope(|scope| {
        let done = Done(Arc::clone(&hooks.done));
        let worker_sink = &mut *sink;
        agent.prompt_blocked = false;
        let worker_agent = &mut *agent;
        let terminal = crate::terminal::ParentTerminal::capture();
        terminal.publish();
        let worker = scope.spawn(move || {
            let _done = done;
            terminal.enter_turn_thread();
            match prepared {
                None if long.is_some() => crate::interactive::run_long_command(worker_agent, &prompt, worker_sink),
                None if shell => crate::interactive::run_shell(worker_agent, &prompt, worker_sink, move |chunk| view.shell_output(chunk))
                    .map(|()| String::new()),
                Some(input) => worker_agent.send_prepared_prompt(input, worker_sink),
                None => worker_agent.prompt(prompt, images, worker_sink),
            }.map_err(|error| error.to_string())
        });
        let commands = drive(editor, &hooks, &external, &live);
        let result = match worker.join() {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(message)) => Err(Error::from(message)),
            Err(_) => Err(Error::from("Agent turn panicked")),
        };
        (result, commands)
    });
    live.join_commands();
    agent.settings.hide_thinking = hooks.hide_thinking.load(Ordering::SeqCst);
    sink.hide_thinking = agent.settings.hide_thinking;
    sink.hide_thinking_live = None;
    agent.finish_rpc_run();
    crate::editor::unpin_exit_notice();
    editor.set_turn(None);
    hooks.finish();
    aside_mgr.notify_turn_end();
    // A turn that failed before it started never reports `agent_end`.
    crate::working_indicator::active(false)?;
    if let Some(message) = message {
        crate::working_indicator::swap_message(&message);
    }
    let leftover = crate::working_indicator::framed(false);
    hooks.stream().extend(leftover);
    // A failed write must not bypass progress cleanup or lose queued commands.
    let output = editor.finish_turn_output(&hooks);
    // Said only now: a line printed while the tool row still runs would draw that row twice.
    if let Some(note) = stopped_note {
        editor.show_status(&note);
    }
    let progress = sink.frame_terminal_progress(false);
    let result = result.and_then(|reply| {
        output?;
        progress?;
        Ok(reply)
    });
    // Hand the draft the turn kept alive to the idle editor, cursor included.
    if !hooks.shutdown_requested() {
        let remaining = queue.lock().unwrap().restore();
        let mut draft = hooks.draft.lock().unwrap();
        let mut queued = std::mem::take(&mut draft.declined_prompts);
        let current = format!("{}{}", draft.before, draft.after);
        let mut held = Vec::new();
        // A failed reply sends nothing more: what waited goes back to the box, unsent.
        let blocked = result.is_ok() && agent.prompt_blocked;
        let failed = (result.is_err() || blocked) && !hooks.own_work && !hooks.cancel.aborted();
        if hooks.cancel.aborted() {
            queued.extend(remaining);
        } else if failed {
            let messages = take_messages(&mut commands, |line| is_message(editor, line));
            queued.extend(remaining);
            queued.extend(messages);
            held = std::mem::take(&mut commands);
        } else {
            // The agent may have completed its last queue check just before Enter. A message
            // joins the queue only while no command waits, so all of these were entered first.
            commands.splice(0..0, remaining);
        }
        let (back, not_run) = stop_queued_lines(&mut held, !queued.is_empty(), &current);
        if !queued.is_empty() && is_shell_draft(&current) {
            draft.changes.push(EditorChange::Set(String::new()));
        }
        queued.extend(back);
        not_run.iter().for_each(|line| editor.recall_next(line));
        if failed && let Some(note) = held_note(!queued.is_empty(), &not_run) {
            editor.show_status(&if blocked { note.replacen("The reply failed.", "A hook refused the message.", 1) } else { note });
        } else if !failed && !not_run.is_empty() {
            editor.show_status(&not_run_note(&not_run));
        }
        editor.finish_turn_input(&mut draft, queued.join("\n\n"));
    }
    // The chat said ↑ brings the message back, so it must be newer than lines entered since.
    if sink.take_resend_offer() {
        editor.recall_next(&sent);
    }
    if installing {
        sink.queue = None;
    }
    Ok(Turn { result, commands })
}

/// Open the panel over the running turn. Returns changes to the draft.
fn open_panel(
    editor: &mut Editor,
    hooks: &Hooks,
    live: &LiveTurn,
    target: Option<Result<(crate::interactive::panel::Section, crate::interactive::tasks::TaskFilter), &'static str>>,
    draft: (&str, &str),
    commands: &mut Vec<String>,
) -> Vec<EditorChange> {
    let asked = match target.transpose() {
        Ok(asked) => asked,
        Err(usage) => {
            editor.show_turn_error(&crate::canvas::warning(usage));
            return Vec::new();
        }
    };
    let Some(source) = &hooks.panel else { return Vec::new() };
    let cost = {
        let active = live.active.lock().unwrap();
        let session = active.journal.whole(&active.journal.writer.lock().unwrap());
        crate::interactive::panel::Cost::of(&session, |provider, model| active.cache_read_price(provider, model))
    };
    // One total: the footer's. The panel adds the running agents back itself.
    let mut cost = cost;
    if let Some(total) = editor.footer_cost() {
        let agents = hooks.subagents.as_ref().and_then(|s| s.uncounted_usage(false));
        cost.total = total - agents.and_then(|u| u["cost"]["total"].as_f64()).unwrap_or(0.0);
    }
    let changes = crate::interactive::panel::live(source, cost, asked, draft, commands);
    editor.mark_viewport_dirty();
    changes
}

/// Keep reading keys for the editor until the worker finishes.
///
/// Return local commands to dispatch once the agent is available.
fn drive(editor: &mut Editor, hooks: &Hooks, external: &str, live: &LiveTurn) -> (Vec<String>, Option<String>) {
    // Lines still waiting from before this turn wait in it, so Esc stops them too.
    let mut commands = std::mem::take(&mut editor.waiting_lines);
    hooks.show_shell_lines(&commands);
    let mut asked_to_leave = false;
    let mut stopped_note = None;
    let mut held: Option<String> = None;
    // It was open when this turn started, for example because a scheduled prompt was due.
    let mut changes = if crate::interactive::panel::kept() {
        open_panel(editor, hooks, live, None, ("", ""), &mut commands)
    } else {
        Vec::new()
    };
    loop {
        if hooks.finished() {
            break;
        }
        let read = editor.read(
            std::mem::take(&mut changes),
            external,
            || hooks.finished(),
            || (false, false),
            None,
            |editor, event, before, after| match event {
                EditorEvent::AbortTurn => {
                    // Escape during a retry backoff only cancels that backoff, as upstream
                    // `abortRetry()` does; the turn then unwinds with "Retry cancelled".
                    // What was waiting stops all the same.
                    let retrying = hooks.cancel.retry_pending();
                    // With agents running, the first press only offers: the turn goes on.
                    if !retrying && editor.escape_agents() == crate::editor::AgentEsc::Offer {
                        return Vec::new();
                    }
                    let current = format!("{before}{after}");
                    let messages = take_messages(&mut commands, |line| is_message(editor, line));
                    let restored = hooks.restore(messages, if is_shell_draft(&current) { "" } else { &current });
                    let (back, not_run) = stop_queued_lines(&mut commands, restored.is_some(), &current);
                    hooks.show_shell_lines(&commands);
                    if !not_run.is_empty() {
                        // Not every waiting line was typed, and ↑ must find each one named.
                        not_run.iter().for_each(|line| editor.add_history(line));
                        live.write(&not_run_note(&not_run));
                    }
                    if retrying {
                        hooks.cancel.abort_retry();
                    } else {
                        hooks.cancel.abort();
                    }
                    let shells = crate::background_shells::manager().running_count();
                    if shells > 0 {
                        let what = if shells == 1 { "1 background command still running".to_owned() } else { format!("{shells} background commands still running") };
                        stopped_note = Some(format!("{what}. /shells stops it."));
                    }
                    restored.map(|(change, _)| change).or(back.map(put_back)).into_iter().collect()
                }
                EditorEvent::Dequeue => {
                    let current = format!("{before}{after}");
                    let shell_draft = is_shell_draft(&current);
                    // Messages first. A `!` line never shares the box with a message.
                    let restored = if shell_draft { None } else { hooks.restore(Vec::new(), &current) }
                        .or_else(|| Some((put_back(take_queued_line(&mut commands, &current)?), 1)));
                    hooks.show_shell_lines(&commands);
                    if restored.is_none() && (shell_draft || !hooks.shell_lines.lock().unwrap().is_empty()) {
                        editor.show_status("Send or clear what is in the message box first, then press it again.");
                        return Vec::new();
                    }
                    editor.show_dequeue_status(restored.as_ref().map_or(0, |(_, count)| *count));
                    restored.into_iter().map(|(change, _)| change).collect()
                }
                EditorEvent::RoomActivity | EditorEvent::DreamActivity => Vec::new(),
                EditorEvent::PasteImage => {
                    match crate::clipboard_image::paste_changes(&before, &after) {
                        Ok(changes) => changes,
                        Err(error) => {
                            editor.show_turn_error(&format!(
                                "Failed to paste from clipboard: {error}"
                            ));
                            Vec::new()
                        }
                    }
                }
                EditorEvent::ToggleThinking => {
                    let hidden = !hooks.hide_thinking.load(Ordering::SeqCst);
                    hooks.hide_thinking.store(hidden, Ordering::SeqCst);
                    let _ = crate::resources::update_global_settings(|s| {
                        s["hideThinkingBlock"] = hidden.into();
                        Ok(())
                    });
                    crate::sound::play_max(crate::sound::Cue::Toggle);
                    editor.show_status(if hidden {
                        "Thinking hidden (Ctrl+T to show)"
                    } else {
                        "Thinking shown (Ctrl+T to hide)"
                    });
                    Vec::new()
                }
                EditorEvent::ExpandTools => {
                    let expanded = {
                        let mut display = hooks.transcript_display.lock().unwrap();
                        display.expanded = !display.expanded;
                        display.expanded
                    };
                    crate::sound::play_max(crate::sound::Cue::Toggle);
                    editor.show_status(if expanded {
                        "Tool details open for new calls; earlier ones open when the turn ends (Ctrl+O to close)"
                    } else {
                        "Tool details closed (Ctrl+O to open)"
                    });
                    Vec::new()
                }
                EditorEvent::CycleThinking => {
                    live.cycle_thinking(editor);
                    Vec::new()
                }
                EditorEvent::Debug => {
                    commands.push("/debug".to_owned());
                    Vec::new()
                }
                EditorEvent::SessionCommand(cmd @ ("/panel" | "/shells")) => {
                    open_panel(editor, hooks, live, crate::interactive::panel::parse(cmd), (&before, &after), &mut commands)
                }
                EditorEvent::RefreshHeader | EditorEvent::RefreshTranscript => {
                    // Fullscreen redraws come from the session after the turn;
                    // keep the frame stable while it streams.
                    Vec::new()
                }
                _ => Vec::new(),
            },
        );
        match read {
            Ok(Some(text)) => {
                let text = text.trim().to_owned();
                // Any new input takes the exit warning off the screen, so it starts over.
                let asked = !text.is_empty() && std::mem::take(&mut asked_to_leave);
                let follow_up = editor.submitted_follow_up;
                // Extensions are dispatched immediately, even with Alt+Enter:
                // upstream sends the submission through `session.prompt`, which
                // checks extension commands before deciding to queue it.
                let text = crate::interactive::canonical_command(&text).to_owned();
                // The person's own shell command, never a message to the model.
                if text.starts_with('!') {
                    if crate::interactive::shell_script(&text).is_none() {
                        editor.show_turn_error(&crate::canvas::warning(&format!(" {}", crate::interactive::SHELL_USAGE)));
                    } else {
                        commands.push(text.clone());
                        hooks.show_shell_lines(&commands);
                    }
                    editor.add_history(&text);
                    hooks.clear_draft();
                    continue;
                }
                if live.is_extension_command(&text) {
                    live.spawn_command(&text);
                    editor.add_history(&text);
                    hooks.clear_draft();
                    continue;
                }
                if !follow_up
                    && let Some(warning) =
                        crate::interactive::reject_invalid_typo_command_args(&text)
                {
                    editor.show_turn_error(&crate::canvas::warning(&warning));
                    editor.add_history(&text);
                    hooks.clear_draft();
                    if hooks.finished() {
                        break;
                    }
                    continue;
                }
                if !follow_up {
                    // Non-interrupting Aside shorthand (`? <question>`) or `/aside ...`
                    if let Some(question) = text.strip_prefix("? ").map(str::trim).filter(|q| !q.is_empty()) {
                        if let (Some(aside), Some(ctx)) = (hooks.aside.as_ref(), hooks.aside_ctx.as_ref()) {
                            aside.ask_async(ctx.clone(), question.to_owned());
                        }
                        editor.add_history(&text);
                        hooks.clear_draft();
                        if hooks.finished() {
                            break;
                        }
                        continue;
                    }
                    let (cmd_name, cmd_arg) =
                        text.split_once(' ').unwrap_or((text.as_str(), ""));
                    if cmd_name.eq_ignore_ascii_case("/doc")
                        || cmd_name.eq_ignore_ascii_case("/document")
                    {
                        if let Some(doc_panel) = hooks.doc_panel.as_ref() {
                            let arg = cmd_arg.trim();
                            let (sub, rest) = arg.split_once(' ').unwrap_or((arg, ""));
                            match sub.to_ascii_lowercase().as_str() {
                                "" => {
                                    let _ = doc_panel.reopen();
                                }
                                "save" if rest.trim().is_empty() => {
                                    let message = match doc_panel.save() {
                                        Ok(done) => crate::canvas::success(&done),
                                        Err(err) => crate::canvas::warning(&err.to_string()),
                                    };
                                    editor.show_turn_error(&message);
                                }
                                "top" | "bottom" | "up" | "down" if !doc_panel.is_open() => {
                                    editor.show_turn_error(&crate::canvas::muted(
                                        "No shared document open. Use `/doc <path>` to view a file.",
                                    ));
                                }
                                "close" | "clear" | "off" | "hide" => {
                                    doc_panel.close();
                                }
                                "top" => {
                                    doc_panel.scroll_to_top();
                                }
                                "bottom" => {
                                    let (w, h) = editor.dimensions();
                                    doc_panel.scroll_to_bottom(w, h);
                                }
                                "up" => {
                                    let (w, h) = editor.dimensions();
                                    let n = rest.trim().parse::<i64>().unwrap_or(5).max(1);
                                    doc_panel.scroll_by(-n, w, h);
                                }
                                "down" => {
                                    let (w, h) = editor.dimensions();
                                    let n = rest.trim().parse::<i64>().unwrap_or(5).max(1);
                                    doc_panel.scroll_by(n, w, h);
                                }
                                _ => {
                                    let cwd = std::env::current_dir().unwrap_or_default();
                                    let withheld = |file: &std::path::Path| {
                                        hooks.aside_ctx.as_ref()?.permissions.withheld("share_document", file)
                                    };
                                    let said = match doc_panel.open_file(&cwd, arg, None) {
                                        Ok(doc) => doc.path.as_deref().and_then(withheld)
                                            .map(|why| format!("Only you can see it. {why}")),
                                        Err(err) => Some(err.to_string()),
                                    };
                                    if let Some(said) = said {
                                        editor.show_turn_error(&crate::canvas::warning(&said));
                                    }
                                }
                            }
                        }
                        editor.add_history(&text);
                        hooks.clear_draft();
                        if hooks.finished() {
                            break;
                        }
                        continue;
                    }
                    if cmd_name.eq_ignore_ascii_case("/aside") {
                        if let (Some(aside), Some(ctx)) = (hooks.aside.as_ref(), hooks.aside_ctx.as_ref()) {
                            let arg = cmd_arg.trim();
                            let mut parts = arg.splitn(2, char::is_whitespace);
                            let sub = parts.next().unwrap_or("").to_ascii_lowercase();
                            let rest = parts.next().unwrap_or("").trim();
                            match sub.as_str() {
                                "on" if rest.is_empty() => {
                                    aside.set_enabled(true);
                                    aside.narrate_async(ctx.clone());
                                }
                                "off" if rest.is_empty() => {
                                    aside.set_enabled(false);
                                }
                                "clear" if rest.is_empty() => {
                                    aside.clear();
                                }
                                "" | "status" if rest.is_empty() => {
                                    aside.narrate_async(ctx.clone());
                                }
                                "interval" => {
                                    if let Ok(secs) = rest.parse::<u64>() {
                                        aside.set_interval_secs(secs);
                                        editor.show_status(&format!(
                                            "Aside update interval set to {}s.",
                                            aside.config().interval_secs
                                        ));
                                    } else {
                                        editor.show_turn_error(&crate::canvas::warning(
                                            "Usage: /aside interval <seconds> (10..=120)",
                                        ));
                                    }
                                }
                                "model" => {
                                    editor.show_status(
                                        "Run `/aside model` once this turn finishes to open the model picker.",
                                    );
                                }
                                _ => {
                                    aside.ask_async(ctx.clone(), arg.to_owned());
                                }
                            }
                        }
                        editor.add_history(&text);
                        hooks.clear_draft();
                        if hooks.finished() {
                            break;
                        }
                        continue;
                    }
                    if let Some(target) = crate::interactive::panel::parse(&text) {
                        editor.add_history(&text);
                        hooks.clear_draft();
                        // After the cleared draft, so what the panel puts there stays.
                        let put = open_panel(editor, hooks, live, Some(target), ("", ""), &mut commands);
                        hooks.draft.lock().unwrap().changes.extend(put);
                        continue;
                    }
                }
                if !follow_up && crate::interactive::exit_word(&text) {
                    // With agents or background commands running, or an edit not saved, leaving asks first, and
                    // nothing stops until the answer: stopping the reply would end its agents.
                    let work = crate::interactive::running_work(
                        hooks.subagents.as_ref().map_or(0, |s| s.running_agents()),
                        crate::background_shells::manager().running_count(),
                    );
                    let unsaved = hooks.doc_panel.as_ref().and_then(|d| d.leaving_loses());
                    if !asked && let Some(warning) = crate::interactive::leave_warning(work.is_some(), unsaved) {
                        asked_to_leave = true;
                        crate::editor::pin_notice(&warning);
                        editor.add_history(&text);
                        hooks.clear_draft();
                        continue;
                    }
                    hooks.shutdown.store(true, Ordering::SeqCst);
                    hooks.cancel.abort();
                    break;
                }
                // Not a prompt: as a steering message /plan would expand and plan again.
                // /connect and /disconnect are not in every `/` list: they wait like
                // other commands and are answered there.
                let word = text.split_whitespace().next().unwrap_or_default();
                if crate::builtin_files::plan_off(&text) || text.trim() == "/plan"
                    || matches!(word, "/connect" | "/disconnect")
                        && !live.known.iter().any(|name| *name == word[1..])
                {
                    commands.push(text.clone());
                    hooks.show_shell_lines(&commands);
                    editor.add_history(&text);
                    hooks.clear_draft();
                    continue;
                }
                if editor.commands.immediate_command(&text) {
                    // A built-in command with Alt+Enter is a follow-up prompt in
                    // Pi. Enter runs it now, before the turn settles.
                    if !follow_up {
                        if matches!(text.as_str(), "/new" | "/clear") {
                            if let Some(subagents) = hooks.subagents.clone() {
                                if subagents.has_running() {
                                    subagents.note_stopped_for_session_reset();
                                }
                                let _ = std::thread::Builder::new()
                                    .name("typo-reset-subagents".into())
                                    .spawn(move || subagents.abort_all());
                            }
                            hooks.cancel.abort();
                            // Back to the message box with the others, not sent before /new.
                            for message in take_messages(&mut commands, |line| is_message(editor, line)) {
                                hooks.push(&message, true);
                            }
                            commands.push(text.clone());
                            editor.add_history(&text);
                            hooks.clear_draft();
                            break;
                        }
                        // `/goal clear` must stop the goal now, not after the queued
                        // goal turns finish.
                        if text.strip_prefix("/goal ").is_some_and(crate::tasks_loop::is_goal_clear) {
                            live.write(if editor.clear_goal() {
                                "Goal cleared. Its task list is removed; the current reply finishes first."
                            } else {
                                crate::tasks_loop::NO_GOAL
                            });
                            editor.add_history(&text);
                            hooks.clear_draft();
                            continue;
                        }
                        if live.local(&text) {
                            editor.add_history(&text);
                            hooks.clear_draft();
                            continue;
                        }
                        // Shown above the box, or the command looks lost until the turn ends.
                        commands.push(text.clone());
                        hooks.show_shell_lines(&commands);
                        editor.add_history(&text);
                        hooks.clear_draft();
                        continue;
                    }
                }
                if held.take().as_deref() != Some(text.as_str())
                    && let Some((mut message, more)) = mistyped(&text, &live.known, live.guides)
                {
                    editor.add_history(&text);
                    hooks.clear_draft();
                    if more {
                        message.push_str(" Press Enter again to send it as a message.");
                        // What was typed after it stays in the box to be corrected.
                        hooks.draft.lock().unwrap().changes.push(EditorChange::Set(text.clone()));
                        held = Some(text);
                    }
                    editor.show_turn_error(&crate::canvas::warning(&message));
                    continue;
                }
                if hooks.cancel.aborted() || hooks.finished() {
                    // Input submitted while the canceled stream unwinds belongs
                    // to the next prompt, with a fresh cancellation token.
                    commands.push(text);
                    hooks.show_shell_lines(&commands);
                } else if !commands.is_empty() && (!follow_up || is_message(editor, &text)) {
                    // Everything goes in the order it was entered: not before the command that waits.
                    // Except a command's name sent as a message with Alt+Enter: there it would run.
                    commands.push(text);
                    hooks.show_shell_lines(&commands);
                } else {
                    hooks.push(&text, follow_up);
                }
                hooks.clear_draft();
                if hooks.finished() {
                    break;
                }
            }
            Ok(None) => {
                if hooks.finished() {
                    break;
                }
                // Ctrl+C twice: upstream shuts the session down.
                hooks.shutdown.store(true, Ordering::SeqCst);
                hooks.cancel.abort();
                break;
            }
            Err(_) => {
                hooks.cancel.abort();
                break;
            }
        }
    }
    (commands, stopped_note)
}

#[cfg(test)]
mod shell_line_tests {
    use super::{Hooks, stop_queued_lines, take_messages, take_queued_line};

    #[test]
    fn long_waiting_lists_are_cut_short_and_keep_both_hints() {
        let hooks = Hooks::new(Default::default(), Default::default(), Default::default());
        (1..=14).for_each(|n| hooks.push(&format!("message {n}"), false));
        hooks.show_shell_lines(&(1..=6).map(|n| format!("!echo {n}")).collect::<Vec<_>>());
        let rows = hooks.rows_for(80, 20, false);
        let shown = rows.join("\n");
        assert!(rows.len() <= 10, "{shown}");
        for text in ["message 1", "+11 more waiting", "↳ Read ", "!echo 1", "+3 more waiting", "In this order when the reply ends"] {
            assert!(shown.contains(text), "{text}: {shown}");
        }
    }

    #[test]
    fn messages_behind_a_command_come_back_in_order_after_the_ones_before_it() {
        let hooks = Hooks::new(Default::default(), Default::default(), Default::default());
        hooks.push("one", false);
        let mut commands = ["!ls", "two", "/model", "three"].map(str::to_owned).to_vec();
        let later = take_messages(&mut commands, |line| !line.starts_with(['!', '/']));
        assert_eq!(commands, ["!ls", "/model"]);
        let Some((crate::events::EditorChange::Restore { text, .. }, 3)) = hooks.restore(later, "a draft") else { panic!() };
        assert_eq!(text, "one\n\ntwo\n\nthree\n\na draft");
    }

    #[test]
    fn a_failed_reply_says_where_everything_that_waited_is() {
        assert_eq!(super::held_note(false, &[]), None);
        let note = super::held_note(true, &["!ls".to_owned(), "/model x".to_owned()]).unwrap();
        for text in ["The reply failed.", "back in the message box, not sent", "Not run: !ls · /model x."] {
            assert!(note.contains(text), "{text}: {note}");
        }
    }

    /// A line entered during a reply comes back alone, never joined with a message, and Esc
    /// leaves none of them to run.
    #[test]
    fn waiting_lines_never_join_a_message_or_outlive_esc() {
        let waiting = || ["!one", "/workflow run build", "!!two"].map(str::to_owned).to_vec();
        let mut commands = waiting();
        assert_eq!(take_queued_line(&mut commands, "a draft"), None);
        assert_eq!(take_queued_line(&mut commands, " ").as_deref(), Some("!!two"));
        assert_eq!(take_queued_line(&mut commands, "").as_deref(), Some("/workflow run build"));
        assert_eq!(stop_queued_lines(&mut commands, false, " "), (Some("!one".to_owned()), Vec::new()));
        for draft in ["", "a draft"] {
            let mut commands = waiting();
            let (back, not_run) = stop_queued_lines(&mut commands, false, draft);
            assert_eq!((back, not_run.len(), commands.len()), (None, 3, 0));
        }
        // An unsent `!` line gives the box to returned messages; without any it stays there.
        let mut one = vec!["/model".to_owned()];
        assert_eq!(stop_queued_lines(&mut one, true, " !ls"), (None, vec!["/model".to_owned(), " !ls".to_owned()]));
        assert_eq!(stop_queued_lines(&mut Vec::new(), false, "!ls"), (None, Vec::new()));
    }
}

#[cfg(test)]
mod mistyped_tests {
    use super::mistyped;

    #[test]
    fn only_what_is_no_command_is_held_back_during_a_reply() {
        let known = ["mine", "review", "skill:pdf"].map(str::to_owned);
        let held = |text: &str| mistyped(text, &known, false);
        assert_eq!(held("/modle"), Some(("Unknown command \"/modle\". Did you mean /model?".to_owned(), false)));
        assert!(held("/seetings now").is_some_and(|(_, more)| more));
        assert!(held("/wallet").is_some() || crate::timp::enabled());
        for sent in [
            "/mine", "/review this", "/skill:pdf", "/connect", "/q", "/d 1", "/model x", "/usr/bin",
            "//modle", "/modle\nmore", "/", "plain words", "/zzzzzz is a folder",
        ] {
            assert_eq!(held(sent), None, "{sent}");
        }
        assert!(mistyped("/skill:remote", &known, false).is_some());
        assert_eq!(mistyped("/skill:remote", &known, true), None);
    }
}

#[cfg(test)]
mod progress_rewrite_tests {
    use super::{Hooks, apply_progress_rewrites};

    /// A reply that redraws its last line after a notice was written below it replaces its
    /// own line, not the notice, within one frame or across two.
    #[test]
    fn a_rewritten_reply_line_leaves_the_notice_below_it() {
        for split in [true, false] {
            let hooks = Hooks::new(Default::default(), Default::default(), Default::default());
            let mut viewport = crate::editor_viewport::Viewport::new(Vec::new(), crate::editor_viewport::Scrollbar::Hidden, Default::default(), true);
            let draw = |viewport: &mut crate::editor_viewport::Viewport| {
                let (rewind, output) = hooks.take_output(true, false);
                viewport.rewind_output(rewind);
                viewport.append(std::str::from_utf8(&output).unwrap());
            };
            hooks.stream().extend_from_slice(b"- Event\n");
            if split {
                draw(&mut viewport);
            }
            hooks.write_output("Queued: /undo.");
            if split {
                draw(&mut viewport);
            }
            hooks.stream().extend_from_slice(b"\r\x1b[1A\x1b[J- Event handling\n");
            draw(&mut viewport);
            let shown = viewport.recent().tail(40, 10).iter()
                .map(|row| crate::interactive::strip_ansi_and_controls(row, false))
                .collect::<Vec<_>>().join("\n");
            assert_eq!(shown.matches("Event").count(), 1, "split {split}: {shown}");
            assert!(shown.contains("Event handling") && shown.contains("Queued: /undo."), "split {split}: {shown}");
        }
    }

    #[test]
    fn a_flood_of_command_output_keeps_only_its_end() {
        let hooks = Hooks::new(Default::default(), Default::default(), Default::default());
        let chunk = "abcdefgh\n".repeat(1000);
        for _ in 0..1000 {
            hooks.shell_output(&chunk);
        }
        hooks.shell_output("DONE\n");
        assert!(hooks.shell.lock().unwrap().text.len() <= 2 * super::SHELL_BYTES);
        assert!(hooks.needs_flush());
        let live = hooks.live_tail_text();
        assert!(live.len() <= super::SHELL_BYTES && live.starts_with("abcdefgh\n") && live.ends_with("DONE"));
        assert!(live.lines().count() <= super::SHELL_LINES);
        // Once the command ends, that end joins the conversation, once.
        let (_, output) = hooks.take_output(true, true);
        assert_eq!(output, format!("{live}\n").into_bytes());
        assert!(hooks.take_output(true, true).1.is_empty() && hooks.live_tail_text().is_empty());
    }

    #[test]
    fn replaces_progress_within_and_across_published_chunks() {
        let mut single = b"first\r\x1b[2Ksecond\r\x1b[2Kdone\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut single), 0);
        assert_eq!(single, b"done\n");

        let mut same_line_md = b"hello **bo\r\x1b[Jhello \x1b[1mbold\x1b[22m world\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut same_line_md), 0);
        assert_eq!(same_line_md, b"hello \x1b[1mbold\x1b[22m world\n");

        let mut same_chunk = b"untouched\na\nb\nc\r\x1b[2A\x1b[Jfinal\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut same_chunk), 0);
        assert_eq!(same_chunk, b"untouched\nfinal\n");

        let mut split = b"c\r\x1b[2A\x1b[J\x1b[39mfinal\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut split), 2);
        assert_eq!(split, b"\x1b[39mfinal\n");
    }
}

#[cfg(test)]
mod paragraph_tests {
    use super::paragraph_end;

    #[test]
    fn finds_the_last_blank_row_anywhere_in_a_drain() {
        assert_eq!(paragraph_end(b"last words.\n\n"), Some(13));
        assert_eq!(paragraph_end(b"one.\n\x1b[0m  \nnext line\n"), Some(12));
        assert_eq!(paragraph_end(b"middle of a\nparagraph\n"), None);
        assert_eq!(paragraph_end(b""), None);
        assert_eq!(paragraph_end(b"\n"), Some(1));
    }
}
