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
    /// Ticks the spinner and stream flushes.
    next_frame: Arc<Mutex<Instant>>,
    hint: String,
}
impl Hooks {
    fn new(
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
            next_frame: Arc::new(Mutex::new(Instant::now())),
            hint: String::new(),
        }
    }
    fn stream(&self) -> MutexGuard<'_, Vec<u8>> {
        self.stream.lock().unwrap()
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
    /// An extension dialog is drawing and reading the console itself.
    pub(crate) fn blocked(&self) -> bool {
        crate::working_indicator::open_dialogs() > 0
    }
    /// True when streamed output or the spinner needs the frame repainted.
    pub(crate) fn needs_redraw(&self) -> bool {
        let streaming = crate::working_indicator::pending_output();
        let now = Instant::now();
        let mut next = self.next_frame.lock().unwrap();
        if streaming || now >= *next {
            *next = now + crate::working_indicator::turn_interval();
            return true;
        }
        false
    }
    /// Escape means "abort this turn" while it is streaming.
    pub(crate) fn intercept(&self, key: Key) -> Key {
        if key == Key::Cancel {
            Key::Edit(EditKey::App(EditorEvent::AbortTurn))
        } else {
            key
        }
    }
    /// Rows the frame owner draws above the prompt.
    pub(crate) fn rows(&self, width: usize, height: usize) -> Vec<String> {
        let mut rows = self.tail_rows(width, height);
        if let Some(line) = crate::working_indicator::turn_line_frame() {
            rows.push(line);
        }
        let (steering, follow_up) = self
            .queue
            .lock()
            .map(|queue| queue.previews())
            .unwrap_or_default();
        let dim = |text: String| format!("\x1b[90m{text}\x1b[39m");
        let mut queued = 0;
        for message in &steering {
            rows.push(crate::editor_layout::status_line(
                &dim(format!("Steering: {}", one_line(message))),
                width,
            ));
            queued += 1;
        }
        for message in &follow_up {
            rows.push(crate::editor_layout::status_line(
                &dim(format!("Follow-up: {}", one_line(message))),
                width,
            ));
            queued += 1;
        }
        if queued > 0 {
            rows.push(crate::editor_layout::status_line(
                &dim(format!("↳ {} to edit all queued messages", self.hint)),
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
        let layout = crate::editor_layout::Layout::new(&plain, plain.len(), width.max(1), &pastes);
        let budget = height.saturating_sub(6).max(1);
        let ranges = layout.row_ranges();
        ranges[ranges.len().saturating_sub(budget)..]
            .iter()
            .map(|range| plain[range.clone()].to_owned())
            .collect()
    }
    fn tail(&self) -> String {
        let stream = self.stream();
        String::from_utf8_lossy(&stream).into_owned()
    }
    /// Streamed bytes that can be written above the frame without splitting a
    /// line, merged from the indicator's queue.
    pub(crate) fn take_output(&self, viewport: bool, finish: bool) -> (usize, Vec<u8>) {
        let mut stream = self.stream();
        stream.extend(crate::working_indicator::take_output());
        let rewind = if viewport {
            apply_progress_rewrites(&mut stream)
        } else {
            0
        };
        if finish {
            if !stream.is_empty() && !stream.ends_with(b"\n") {
                stream.push(b'\n');
            }
            return (rewind, std::mem::take(&mut *stream));
        }
        let mut output = Vec::new();
        if let Some(end) = stream.iter().rposition(|byte| *byte == b'\n') {
            output.extend(stream.drain(..=end));
        }
        (rewind, output)
    }
    pub(crate) fn needs_flush(&self) -> bool {
        if crate::working_indicator::pending_output() {
            return true;
        }
        self.stream().contains(&b'\n')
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
    fn clear_draft(&self) {
        let mut draft = self.draft.lock().unwrap();
        draft.before.clear();
        draft.after.clear();
        draft.changes.push(EditorChange::Restore {
            text: String::new(),
            cursor: 0,
        });
    }
    /// Upstream `restoreQueuedMessagesToEditor`: queued text first, then the
    /// draft that was already in the editor.
    fn restore(&self, current: &str) -> Option<(String, usize)> {
        let restored = self.queue.lock().unwrap().restore();
        if restored.is_empty() {
            return None;
        }
        let text = restored_editor_text(restored.join("\n\n"), current);
        let cursor = text.len();
        Some((text, cursor))
    }
}

pub(crate) fn restored_editor_text(queued: String, current: &str) -> String {
    if current.trim_matches(pi_port::ecmascript_whitespace).is_empty() {
        queued
    } else {
        format!("{queued}\n\n{current}")
    }
}

/// Live::render overwrites a partial tool result using a carriage return and
/// erase-line, or cursor-up and erase-display. Apply those edits to the view's
/// text and return how many previously published lines the replacement spans.
fn apply_progress_rewrites(stream: &mut Vec<u8>) -> usize {
    if !stream.contains(&b'\r') {
        return 0;
    }
    let bytes = std::mem::take(stream);
    let mut rest = bytes.as_slice();
    let mut rewind = 0usize;
    while let Some(at) = rest.iter().position(|&b| b == b'\r') {
        stream.extend_from_slice(&rest[..at]);
        rest = &rest[at + 1..];
        let rows = if let Some(next) = rest.strip_prefix(b"\x1b[2K") {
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
        for remaining in (1..=rows).rev() {
            if stream.is_empty() {
                rewind = rewind.saturating_add(remaining);
                break;
            }
            stream.pop();
            let start = stream
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1);
            stream.truncate(start);
        }
    }
    stream.extend_from_slice(rest);
    rewind
}

fn one_line(text: &str) -> String {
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
    images: Vec<Value>,
) -> Result<Turn, Error> {
    let markdown = crate::interactive::markdown::Markdown::for_agent(agent);
    editor.set_scrollbar(
        agent.settings.fullscreen_scrollbar,
        markdown.scrollbar_styles(),
    );
    editor.set_padding_x(agent.settings.editor_padding_x);
    editor.markdown = Some(markdown);
    editor.commands = crate::editor_completion::Catalog::load(agent);
    editor.set_shortcuts(&agent.extension_commands().shortcuts);
    editor.set_widget_host(agent.extension_commands().widget_host());
    editor.set_footer(crate::footer::Footer::from_agent(agent));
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
    hooks.shutdown = sink.shutdown_handle();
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
    editor.set_turn(Some(hooks.clone()));
    editor.show_turn_prompt(&prompt);

    let (result, mut commands) = std::thread::scope(|scope| {
        let done = Done(Arc::clone(&hooks.done));
        let worker_sink = &mut *sink;
        let terminal = crate::terminal::ParentTerminal::capture();
        let worker = scope.spawn(move || {
            let _done = done;
            terminal.enter_turn_thread();
            agent
                .prompt(prompt, images, worker_sink)
                .map_err(|error| error.to_string())
        });
        let commands = drive(editor, &hooks, &external);
        let result = match worker.join() {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(message)) => Err(Error::from(message)),
            Err(_) => Err(Error::from("Agent turn panicked")),
        };
        (result, commands)
    });
    editor.set_turn(None);
    hooks.finish();
    let leftover = crate::working_indicator::framed(false);
    hooks.stream().extend(leftover);
    editor.finish_turn_output(&hooks)?;
    sink.frame_terminal_progress(false)?;
    // Hand the draft the turn kept alive to the idle editor, cursor included.
    if !hooks.shutdown_requested() {
        let remaining = queue.lock().unwrap().restore();
        let queued = if hooks.cancel.aborted() {
            remaining.join("\n\n")
        } else {
            // The agent may have completed its last queue check just before Enter.
            commands.extend(remaining);
            String::new()
        };
        editor.finish_turn_input(&mut hooks.draft.lock().unwrap(), queued);
    }
    if installing {
        sink.queue = None;
    }
    Ok(Turn { result, commands })
}

/// Keep reading keys for the editor until the worker finishes.
///
/// Return local commands to dispatch once the agent is available.
fn drive(editor: &mut Editor, hooks: &Hooks, external: &str) -> Vec<String> {
    let mut commands = Vec::new();
    loop {
        let read = editor.read(
            Vec::new(),
            external,
            || hooks.finished(),
            || (false, false),
            |editor, event, before, after| match event {
                EditorEvent::AbortTurn => {
                    if hooks.cancel.retry_pending() {
                        // Escape during a retry backoff only cancels that
                        // backoff, as upstream `abortRetry()` does. The turn
                        // then unwinds with "Retry cancelled"; the draft and
                        // cursor stay exactly as the editor shows them.
                        hooks.cancel.abort_retry();
                        return Vec::new();
                    }
                    let restored = hooks.restore(&format!("{before}{after}"));
                    hooks.cancel.abort();
                    restored
                        .map(|(text, cursor)| vec![EditorChange::Restore { text, cursor }])
                        .unwrap_or_default()
                }
                EditorEvent::Dequeue => {
                    let combined = format!("{before}{after}");
                    match hooks.restore(&combined) {
                        Some((text, cursor)) => vec![EditorChange::Restore { text, cursor }],
                        None => {
                            // A closed terminal surfaces on the next draw.
                            let _ = editor.write_turn_output(b"No queued messages to restore\n");
                            Vec::new()
                        }
                    }
                }
                EditorEvent::Debug => {
                    commands.push("/debug".to_owned());
                    Vec::new()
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
                if editor.commands.immediate_command(&text) {
                    if text == "/quit" {
                        hooks.shutdown.store(true, Ordering::SeqCst);
                        hooks.cancel.abort();
                        break;
                    }
                    commands.push(text);
                    hooks.clear_draft();
                    continue;
                }
                if hooks.cancel.aborted() || hooks.finished() {
                    // Input submitted while the canceled stream unwinds belongs
                    // to the next prompt, with a fresh cancellation token.
                    commands.push(text);
                } else {
                    hooks.push(&text, editor.submitted_follow_up);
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
    commands
}

#[cfg(test)]
mod progress_rewrite_tests {
    use super::apply_progress_rewrites;

    #[test]
    fn replaces_progress_within_and_across_published_chunks() {
        let mut single = b"first\r\x1b[2Ksecond\r\x1b[2Kdone\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut single), 0);
        assert_eq!(single, b"done\n");

        let mut same_chunk = b"untouched\na\nb\nc\r\x1b[2A\x1b[Jfinal\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut same_chunk), 0);
        assert_eq!(same_chunk, b"untouched\nfinal\n");

        let mut split = b"c\r\x1b[2A\x1b[J\x1b[39mfinal\n".to_vec();
        assert_eq!(apply_progress_rewrites(&mut split), 2);
        assert_eq!(split, b"\x1b[39mfinal\n");
    }
}
