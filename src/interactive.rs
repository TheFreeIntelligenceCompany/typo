//! Line-oriented terminal frontend using the same agent and transcript as print and RPC.
#[cfg(any(unix, windows))]
pub(crate) mod auth;
#[cfg(any(unix, windows))]
mod bug;
mod changelog;
#[cfg(any(unix, windows))]
mod coordinator;
#[cfg(any(unix, windows))]
mod feedback;
#[cfg(any(unix, windows))]
mod llama;
pub(crate) mod markdown;
#[cfg(any(unix, windows))]
pub(crate) mod provider_setup;
pub(crate) use provider_setup::{crosses_internet_in_clear, is_local_host};
#[cfg(any(unix, windows))]
pub(crate) mod sign_in;
#[cfg(any(unix, windows))]
mod scoped_models;
#[cfg(any(unix, windows))]
pub(crate) mod settings;
#[cfg(any(unix, windows))]
mod settings_thinking;
mod share;
#[cfg(any(unix, windows))]
pub(crate) mod freepi;
#[cfg(any(unix, windows))]
mod shells;
mod startup;
pub(crate) mod tool_rows;
pub(crate) mod transcript;
#[cfg(any(unix, windows))]
pub(crate) mod panel;
#[cfg(any(unix, windows))]
pub(crate) mod tasks;
#[cfg(any(unix, windows))]
mod tree;
use crate::{Error, agent::Agent, events::Events, session::Session};
use json::JsonValue as Value;
use typo::Args;
#[cfg(not(any(unix, windows)))]
use std::io::BufRead;
use std::io::{self, Write};

pub(crate) fn printable(text: &str) -> String {
    // Characters that reverse text go too; an unfinished escape code must not hide what follows it.
    text.chars()
        .filter(|c| !(c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')))
        .collect()
}

/// The `/free` picker: its title, then the notes wrapped under it.
const FREE_PICKER_TITLE: &str = "Choose a FreePi model\nSome models use paid credits. Sessions may be used for training.";

/// The `/model` cost cell of a FreePi model: its badge without the route note.
fn freepi_price(model: &json::JsonValue) -> String {
    crate::freepi::credits::model_badge(model).replace(" · no route", "").trim_start_matches(" · ").to_owned()
}

/// Strip ANSI 7-bit (`ESC`) and 8-bit C1 (`0x9B`/`0x9D`/`0x90`...) CSI/OSC/DCS
/// sequences, BiDi override/isolate controls, and all non-printable control characters
/// (preserving `\n` when `keep_newlines` is true) so untrusted model/tool/bus
/// output can never corrupt terminal boxes or leave `[31m` / `31m` debris behind.
pub(crate) fn strip_ansi_and_controls(text: &str, keep_newlines: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i < bytes.len() {
                match bytes[i] {
                    b'[' => {
                        // 7-bit CSI sequence: ESC [ params intermediate final (0x40..=0x7e)
                        i += 1;
                        while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                            i += 1;
                        }
                        if i < bytes.len() {
                            i += 1;
                        }
                    }
                    b']' => {
                        // 7-bit OSC sequence: ESC ] ... (BEL, ESC \, or UTF-8 C1 ST 0xC2 0x9C)
                        i += 1;
                        while i < bytes.len() {
                            if bytes[i] == 0x07 {
                                i += 1;
                                break;
                            }
                            if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                                i += 2;
                                break;
                            }
                            if bytes[i] == 0xC2 && i + 1 < bytes.len() && bytes[i + 1] == 0x9C {
                                i += 2;
                                break;
                            }
                            i += 1;
                        }
                    }
                    b'P' | b'_' | b'^' | b'X' => {
                        // 7-bit DCS / APC / PM / SOS: terminated by BEL, ST (ESC \), or UTF-8 0xC2 0x9C
                        i += 1;
                        while i < bytes.len() {
                            if bytes[i] == 0x07 {
                                i += 1;
                                break;
                            }
                            if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                                i += 2;
                                break;
                            }
                            if bytes[i] == 0xC2 && i + 1 < bytes.len() && bytes[i + 1] == 0x9C {
                                i += 2;
                                break;
                            }
                            i += 1;
                        }
                    }
                    _ => {
                        // Two-byte escape sequence
                        i += 1;
                    }
                }
            }
            continue;
        }
        while i < bytes.len() && !text.is_char_boundary(i) {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
        match ch {
            // 8-bit C1 CSI (U+009B): consume params + final byte (0x40..=0x7E)
            '\u{009B}' => {
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                continue;
            }
            // 8-bit C1 OSC (U+009D): consume until BEL, ST (ESC \), or UTF-8 C1 ST (0xC2 0x9C)
            '\u{009D}' => {
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    if bytes[i] == 0xC2 && i + 1 < bytes.len() && bytes[i + 1] == 0x9C {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            // 8-bit C1 DCS/SOS/PM/APC: consume until BEL, ST (ESC \), or UTF-8 0xC2 0x9C
            '\u{0090}' | '\u{0098}' | '\u{009E}' | '\u{009F}' => {
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    if bytes[i] == 0xC2 && i + 1 < bytes.len() && bytes[i + 1] == 0x9C {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            // Strip Unicode BiDi overrides/isolates/marks so RLO (U+202E) cannot reverse card borders
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {
                continue;
            }
            '\n' => {
                if keep_newlines {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            '\t' => out.push(' '),
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

/// For text that is printed as it was written: only the control codes go.
pub(crate) fn strip_controls_keep_tabs(text: &str) -> String {
    text.split('\t').map(|part| strip_ansi_and_controls(part, true)).collect::<Vec<_>>().join("\t")
}

thread_local! {
    static PENDING_NOTICES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static BETWEEN_TURNS: std::cell::Cell<BetweenTurns> = const { std::cell::Cell::new(BetweenTurns::No) };
}

/// Whether this thread owns the chat between turns. A turn runs on a thread of its own.
#[derive(Clone, Copy, PartialEq)]
enum BetweenTurns {
    No,
    Yes,
    /// The inline chat is about to be cleared too: a session change draws it again, and quitting
    /// leaves a clean screen.
    Clearing,
}

/// The session is about to change or reload: what the inline chat shows is cleared once it has.
pub(crate) fn session_changes(sink: &Events) {
    if sink.mode() == "tui" && !sink.fullscreen() && BETWEEN_TURNS.get() == BetweenTurns::Yes {
        BETWEEN_TURNS.set(BetweenTurns::Clearing);
    }
}

/// Between turns the full screen is painted again (at start, when a command ends, when the
/// session changes, on the way out), which would wipe what a hook or an extension just said.
fn keep_notice_between_turns(fullscreen: bool, text: &str) {
    let state = BETWEEN_TURNS.get();
    if state == BetweenTurns::Clearing || fullscreen && state == BetweenTurns::Yes {
        emit_notice(true, strip_ansi_and_controls(text, true));
    }
}

/// Emit a slash-command confirmation or warning notice.
///
/// In regular mode this writes directly to stdout scrollback. In fullscreen
/// mode it queues the notice so the main loop renders it via
/// `editor.show_status(...)` *after* redrawing the fullscreen transcript,
/// preventing repaints from wiping confirmation banners.
pub(crate) fn emit_notice(fullscreen: bool, text: impl Into<String>) {
    let text = text.into();
    if fullscreen || BETWEEN_TURNS.get() == BetweenTurns::Clearing {
        PENDING_NOTICES.with(|q| q.borrow_mut().push(text));
    } else {
        println!("{}", notice_block(&text));
    }
}

/// Run long work started by a command while Escape or Ctrl+C can still cancel it.
#[cfg(any(unix, windows))]
fn cancellable<T>(cancel: &crate::provider::Cancellation, work: impl FnOnce() -> T) -> T {
    struct Done<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let done = std::sync::atomic::AtomicBool::new(false);
    // The watcher nests under the editor on its own thread, so a dialog the work
    // opens on this thread still sees the editor as its parent.
    let console = crate::terminal::ParentTerminal::capture();
    std::thread::scope(|scope| {
        let _done = Done(&done);
        let done = &done;
        scope.spawn(move || {
            console.enter_turn_thread();
            watch_for_cancel(cancel, done);
        });
        work()
    })
}

#[cfg(not(any(unix, windows)))]
fn cancellable<T>(_: &crate::provider::Cancellation, work: impl FnOnce() -> T) -> T {
    work()
}

/// Run an extension's command or shortcut. Esc stops it, and the working line appears once it
/// takes long enough to look like a freeze.
#[cfg(any(unix, windows))]
fn run_extension<T>(label: &str, cancel: &crate::provider::Cancellation, work: impl FnOnce() -> T) -> T {
    let (done, finished) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            use std::sync::mpsc::RecvTimeoutError::Timeout;
            if finished.recv_timeout(std::time::Duration::from_millis(700)) == Err(Timeout) {
                let before = crate::working_indicator::swap_message(label);
                let _ = crate::working_indicator::active(true);
                let _ = finished.recv();
                let _ = crate::working_indicator::active(false);
                crate::working_indicator::swap_message(&before);
            }
        });
        let _done = done;
        cancellable(cancel, work)
    })
}

#[cfg(not(any(unix, windows)))]
fn run_extension<T>(_: &str, _: &crate::provider::Cancellation, work: impl FnOnce() -> T) -> T {
    work()
}

/// Change sessions with a working line, so slow session hooks do not look like a freeze.
/// Esc ends the wait for them; the session changes all the same.
/// Returns whether leaving the session stopped agents that were still working.
fn replace_shown(agent: &mut Agent, next: Agent, reason: &str, sink: &Events) -> Result<bool, Error> {
    let stopped = agent.subagents.has_running() || agent.subagents.take_stopped_for_session_reset();
    run_extension("Changing sessions · Esc to stop waiting", &sink.cancel, || {
        agent.replace_session(next, reason, sink)
    })?;
    Ok(stopped)
}

/// `said`, and that the switch stopped the agents when it did.
fn and_agents_stopped(said: impl Into<String>, stopped: bool) -> String {
    let said = said.into();
    if !stopped {
        return said;
    }
    format!("{}. Running agents were stopped.", said.trim_end_matches('.'))
}

/// Read the keyboard until `done`. Other keys are handed back to the editor.
#[cfg(any(unix, windows))]
fn watch_for_cancel(cancel: &crate::provider::Cancellation, done: &std::sync::atomic::AtomicBool) {
    use crate::terminal::{Key, Mode, Terminal};
    let Ok(mut terminal) = Terminal::open(Mode::InlineEditor) else {
        return;
    };
    let mut typed: Vec<(Key, Vec<u8>)> = Vec::new();
    let finished = || done.load(std::sync::atomic::Ordering::SeqCst);
    'watch: while !finished() {
        // A dialog opened by the work reads its own keys.
        while !finished() && crate::working_indicator::open_dialogs() == 0 {
            match terminal.component_input() {
                Ok(Some((Key::Cancel | Key::Interrupt, _))) => cancel.abort(),
                Ok(Some((Key::Eof, _))) => {
                    cancel.abort();
                    break 'watch;
                }
                Ok(Some(key)) => typed.push(key),
                Ok(None) => break,
                Err(_) => break 'watch,
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    terminal.replay_component_input(typed_keys(typed, cancel.aborted()));
}

/// What was typed while the work ran, for the message box. After a stop nothing is sent by
/// itself: Enter becomes a line break, so the text comes back as a draft.
#[cfg(any(unix, windows))]
fn typed_keys(typed: Vec<(crate::terminal::Key, Vec<u8>)>, stopped: bool) -> Vec<u8> {
    use crate::terminal::Key;
    let enter = |(key, raw): &(Key, Vec<u8>)| {
        *key == Key::Enter || *key != Key::Paste && (raw.ends_with(b"\r") || raw.starts_with(b"\x1b[13"))
    };
    let last = if stopped { typed.iter().rposition(|key| !enter(key)).map_or(0, |at| at + 1) } else { typed.len() };
    typed[..last]
        .iter()
        .flat_map(|key| if stopped && enter(key) { b"\x1b[200~\n\x1b[201~".to_vec() } else { key.1.clone() })
        .collect()
}

/// A file that opens with a session header, as `Session::import` requires.
fn is_session_file(path: &std::path::Path) -> bool {
    // Only a plain file: reading a pipe would wait forever.
    path.is_file()
        && std::fs::File::open(path)
            .is_ok_and(|file| crate::session::read_header(&mut io::BufReader::new(file)).is_some())
}

/// A history in the `/import` list: when it was last used, and how it began.
#[cfg(any(unix, windows))]
fn history_label(number: usize, history: &crate::freepi::import::SessionRef) -> String {
    let used = history.modified.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let date = crate::session::timestamp(used.as_millis() as u64);
    let text = if history.first.trim().is_empty() { &history.id } else { &history.first };
    let text = strip_ansi_and_controls(text, false).split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{number}. {}  {}", date.get(..10).unwrap_or(&date), text.chars().take(90).collect::<String>())
}

/// An export error names its path once.
fn export_failure(path: &str, error: &str) -> String {
    if error == "Cannot export in-memory session to HTML" {
        format!("Could not export to {}: {error}. This conversation is not saved; use /export name.jsonl.", printable(path))
    } else if error.starts_with("Could not save") || error.contains(path) {
        printable(error)
    } else {
        format!("Could not export to {}: {error}", printable(path))
    }
}

/// The draft a hot reload hands to the new program.
/// Messages still waiting to be sent come first, as when dequeued.
fn reload_draft(context: &Value, queued: &std::collections::VecDeque<String>) -> String {
    let draft = ["before", "after"]
        .map(|part| context[part].as_str().unwrap_or_default())
        .concat();
    let mut queued: Vec<&str> = queued.iter().map(String::as_str).collect();
    if !draft.trim().is_empty() || queued.is_empty() {
        queued.push(&draft);
    }
    queued.join("\n\n")
}

/// Whether a provider is connected, even if no model is chosen yet.
const MODE_ENTRY: &str = "typo.permission-mode";

fn saved_mode(agent: &Agent) -> Option<crate::permissions::PermissionMode> {
    let session = agent.session.as_ref()?;
    let entry = session.transcript.iter().rev().find(|e| e["type"] == "custom" && e["customType"] == MODE_ENTRY)?;
    crate::permissions::PermissionMode::parse(entry["data"]["mode"].as_str()?)
}

/// Remember the permission mode a turn ran in, so reopening the conversation can keep it.
fn remember_mode(agent: &mut Agent) -> Result<(), Error> {
    use crate::permissions::PermissionMode::Unrestricted;
    let mode = agent.permissions.mode;
    if saved_mode(agent).unwrap_or(Unrestricted) != mode
        && let Some(session) = &mut agent.session
    {
        session.append_custom(MODE_ENTRY, json::object! {mode: mode.as_str()})?;
    }
    Ok(())
}

/// A reopened conversation never runs with fewer questions than it did before.
fn keep_mode(agent: &mut Agent, fullscreen: bool) {
    let Some(saved) = saved_mode(agent) else { return };
    if saved.stricter(agent.permissions.mode) != agent.permissions.mode {
        agent.permissions.mode = saved;
        emit_notice(fullscreen, format!("This conversation used {}, so it still does. /permissions changes it.", saved.named()));
    }
}

/// A new install is asked once how to work. Esc, or a reload while unanswered, asks before
/// changes for this run and leaves the question for the next start.
#[cfg(any(unix, windows))]
fn ask_how_to_work(agent: &mut Agent, reloaded: bool) -> Result<(), Error> {
    use crate::permissions::PermissionMode;
    let dir = crate::resources::agent_dir()?;
    if crate::modal::quit_requested() || !crate::permissions::asks_mode_at_start(&dir, agent.args.permission_mode.as_deref(), &agent.permissions) {
        return Ok(());
    }
    agent.permissions.mode = PermissionMode::Ask;
    if reloaded {
        return Ok(());
    }
    const ASK: &str = "Ask me first";
    const FREE: &str = "Run freely";
    let _esc = crate::modal::esc_says("skip");
    let choice = crate::session_picker::select_dialog_with_message(
        "What may Typo do without asking?",
        Some("Ask me first: Typo asks before it edits files or runs commands.\nRun freely: it does both without asking.\nChange this any time in /settings.\nUntil you choose, Typo asks first and shows this again next start."),
        &[ASK, FREE],
        None,
        false,
    )?;
    let Some(choice) = choice else { return Ok(()) };
    let mode = if choice == FREE { PermissionMode::Unrestricted } else { PermissionMode::Ask };
    agent.permissions.mode = mode;
    agent.permissions.mode_configured = true;
    crate::permissions::choose_first_mode(mode)
}

fn has_models(agent: &Agent) -> bool {
    // An installed Claude Code is not a provider the user connected.
    crate::catalog::available(&agent.prompt_resources.providers)
        .is_ok_and(|models| models.iter().any(|m| m["provider"] != crate::claude_code::PROVIDER))
}

/// Give command output the transcript's one-column margin and wrap long plain lines
/// (paths, ids) instead of letting the terminal edge cut them off. Lines that are
/// already indented keep their indent; continuation rows hang two columns deeper.
pub(crate) fn notice_block(text: &str) -> String {
    notice_block_at(text, terminal_width())
}

/// [`notice_block`] for a terminal `columns` wide. Every row of a notice keeps one margin.
pub(crate) fn notice_block_at(text: &str, columns: usize) -> String {
    let width = columns.saturating_sub(1).max(20);
    text.split('\n')
        .flat_map(|line| {
            if line.is_empty() {
                return vec![String::new()];
            }
            // A coloured line may open with an escape, so its indent is read without them.
            let shown = crate::transcript_search::strip_terminal_sequences(line);
            let lead = " ".repeat(shown.len() - shown.trim_start_matches(' ').len());
            let margin = if lead.is_empty() { " " } else { "" };
            // Wrapping inside a URL would break copying it; the terminal's own wrap does not.
            let long_url = || shown.split_whitespace().any(|word| word.contains("://") && crate::width::visible_width(word) + 4 > width);
            if crate::width::visible_width(line) + margin.len() <= width || long_url() {
                return vec![format!("{margin}{line}")];
            }
            // A coloured line wraps with its colour, inside the same margin.
            if line.contains('\x1b') {
                let hang = if lead.is_empty() { " " } else { lead.as_str() };
                return crate::wrap::wrap_text_with_ansi(line, width.saturating_sub(hang.len()))
                    .into_iter()
                    .enumerate()
                    .map(|(row, text)| format!("{}{text}", if row == 0 { margin } else { hang }))
                    .collect();
            }
            let (first, hang) = if lead.is_empty() {
                (" ".to_owned(), " ".to_owned())
            } else {
                (lead.clone(), format!("{lead}  "))
            };
            crate::session_picker::wrap_with_hang(line.trim_start_matches(' '), &first, &hang, width)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Marks a notice the full-screen view lays out again at its current width.
pub(crate) const NOTE_MARK: &str = "\x1b]typo-note\x07";
/// Marks a one-line tip that is cut at the current width instead of wrapped.
pub(crate) const TIP_MARK: &str = "\x1b]typo-tip\x07";
/// Marks the welcome card, which is drawn again when the screen gets narrower than it.
const CARD_MARK: &str = "\x1b]typo-card\x07";

/// A tip cut to `width`; an example in quotes keeps its closing one.
fn cut_tip(line: &str, width: usize) -> String {
    crate::footer::truncate(line, width, if line.contains('"') { "…\"" } else { "…" })
}

/// A marked transcript entry laid out for `width` columns; `None` for any other text.
pub(crate) fn laid_out(text: &str, width: usize) -> Option<String> {
    if text.contains(HELP_MARK) {
        return Some(help_notice());
    }
    if text.contains(CARD_MARK) {
        return Some(format!("\x1b[0m{}", refit_card(&text.replace(CARD_MARK, ""), width)));
    }
    // Styled rows own their text, so the result must hold an escape.
    if text.contains(NOTE_MARK) {
        return Some(format!("\x1b[0m{}", notice_block_at(&text.replace(NOTE_MARK, ""), width)));
    }
    if text.contains(TIP_MARK) {
        let lines: Vec<String> = text
            .replace(TIP_MARK, "")
            .split('\n')
            .map(|line| cut_tip(line, width.saturating_sub(1).max(1)))
            .collect();
        return Some(format!("\x1b[0m{}", lines.join("\n")));
    }
    if let Some(rows) = transcript::rewrap_barred(text, width) {
        return Some(format!("\x1b[0m{rows}"));
    }
    // The echo of a `!command` wraps inside its margin too.
    let shown = crate::transcript_search::strip_terminal_sequences(text);
    shown
        .trim_start_matches('\n')
        .starts_with(" ! ")
        .then(|| format!("\x1b[0m{}", notice_block_at(text, width)))
}

#[cfg(any(unix, windows))]
fn flush_notices(editor: &mut crate::editor::Editor) {
    let notices = PENDING_NOTICES.with(|q| std::mem::take(&mut *q.borrow_mut()));
    for notice in notices {
        editor.show_status(&notice);
    }
}

/// The new session's header clears the inline chat: draw it first, then what was said.
#[cfg(any(unix, windows))]
fn show_kept_notices(editor: &mut crate::editor::Editor, agent: &Agent, fullscreen: bool) -> Result<(), Error> {
    if BETWEEN_TURNS.replace(BetweenTurns::Yes) == BetweenTurns::Clearing {
        editor.set_widget_host(agent.extension_commands().widget_host());
        editor.sync_header();
        editor.update_header(viewport_messages(agent, fullscreen))?;
        // Drawn as the new session draws: no second redraw, which would drop what is said next.
        editor.sync_display();
    }
    flush_notices(editor);
    Ok(())
}

fn script_preview(out: &mut impl Write, text: &str, limit: usize, width: usize) -> io::Result<()> {
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthStr;
    let text = printable(text.trim_end());
    let text = crate::width::normalize_terminal_text(&text);
    if text.is_empty() {
        return Ok(());
    }
    let mut rows = 1;
    let mut cells = 0;
    let mut end = text.len();
    for (pos, g) in text.grapheme_indices(true) {
        if g == "\n" {
            rows += 1;
            cells = 0;
        } else {
            let next = UnicodeWidthStr::width(g);
            if cells > 0 && cells + next > width {
                rows += 1;
                cells = 0;
            }
            cells += next;
        }
        if rows > limit && end == text.len() {
            end = pos;
        }
    }
    writeln!(out, "{}", &text[..end])?;
    if rows > limit {
        writeln!(out, "... ({} more lines)", rows - limit)?;
    }
    Ok(())
}
pub(crate) fn fallback_terminal_dimensions() -> (usize, usize) {
    let dimension = |name, default| {
        std::env::var(name)
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .filter(|&n| n > 0)
            .map_or(default, usize::from)
    };
    (dimension("COLUMNS", 80), dimension("LINES", 24))
}

pub(crate) fn terminal_dimensions() -> (usize, usize) {
    #[cfg(unix)]
    if let Some((w, h)) = terminal_size::terminal_size() {
        return (usize::from(w.0), usize::from(h.0));
    }
    #[cfg(windows)]
    if let Some(size) = crate::windows_console::dimensions() {
        return size;
    }
    fallback_terminal_dimensions()
}

pub(crate) fn terminal_width() -> usize {
    terminal_dimensions().0
}

/// The data `/session` prints. A live turn renders the same report from its
/// journal so the command can run while the agent still owns the worker.
pub(crate) struct SessionInfo<'a> {
    pub stats: &'a Value,
    pub name: Option<&'a str>,
    pub cache_mode: &'a str,
    pub cache_status: &'a Value,
    pub report: &'a crate::usage::Report,
    pub cost: f64,
    pub selected: Option<&'a str>,
    /// `/usage` and `/cost` were asked: the cost comes first, also when it is nothing.
    pub cost_first: bool,
}

/// `/session` as Pi shows it: bold section headings, dim labels, plain values.
/// Styled after wrapping so long paths still wrap; continuation rows (indented
/// three or more columns) stay plain.
pub(crate) fn session_info_block(info: &SessionInfo<'_>) -> String {
    notice_block(session_info_text(info).trim_end())
        .split('\n')
        .map(|line| {
            let lead = line.len() - line.trim_start_matches(' ').len();
            if line.trim().is_empty() || lead > 2 {
                return line.to_owned();
            }
            let (indent, body) = line.split_at(lead);
            match body.split_once(": ") {
                Some((label, value)) => {
                    format!("{indent}{} {value}", crate::canvas::dim(&format!("{label}:")))
                }
                None if lead <= 1 => format!("{indent}\x1b[1m{body}\x1b[22m"),
                None => line.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn session_info_text(info: &SessionInfo<'_>) -> String {
    use std::fmt::Write as _;
    let stats = info.stats;
    let mut out = String::new();
    let report = info.report;
    let mut cost = String::new();
    if info.cost_first || info.cost > 0. || report.misses > 0 {
        // Nothing recorded for a model with no known price is not the same as nothing spent.
        let unpriced = |row: &crate::usage::ModelUsage| row.cost == 0. && row.tokens > 0 && crate::footer::price_unknown(&row.name);
        let total = match report.models.iter().filter(|row| unpriced(row)).count() {
            0 => crate::usage::money(info.cost),
            _ if info.cost == 0. => "price not known".to_owned(),
            _ => format!("{}, not counting models whose price is not known", crate::usage::money(info.cost)),
        };
        writeln!(cost, "\nCost\nTotal: {total}").unwrap();
        if report.models.len() != 1 || info.selected != report.models.first().map(|r| r.name.as_str()) {
            for row in &report.models {
                writeln!(
                    cost,
                    "  {}: {} ({} tokens)",
                    printable(&row.name),
                    if unpriced(row) { "price not known".to_owned() } else { crate::usage::money(row.cost) },
                    crate::usage::format_tokens(row.tokens)
                )
                .unwrap();
            }
        }
        if report.misses > 0 {
            let label = if report.misses == 1 { "miss" } else { "misses" };
            let detail = format!(
                "{} tokens, {} {label}",
                format_count(report.missed_tokens),
                report.misses
            );
            if report.missed_cost >= 0.0001 {
                writeln!(cost, "Cache Re-billed: {} ({detail})", crate::usage::money(report.missed_cost)).unwrap();
            } else {
                writeln!(cost, "Cache Re-billed: {detail}").unwrap();
            }
        }
    }
    writeln!(out, "Session Info\n").unwrap();
    if info.cost_first {
        writeln!(out, "{}", cost.trim_start_matches('\n')).unwrap();
    }
    if let Some(name) = info.name {
        writeln!(out, "Name: {}", printable(name)).unwrap();
    }
    writeln!(
        out,
        "File: {}",
        printable(stats["sessionFile"].as_str().unwrap_or("In-memory"))
    )
    .unwrap();
    writeln!(
        out,
        "ID: {}\n",
        printable(stats["sessionId"].as_str().unwrap_or(""))
    )
    .unwrap();
    writeln!(
        out,
        "Messages\nUser: {}\nAssistant: {}{}\nTools: {} calls, {} results",
        stats["userMessages"],
        stats["assistantMessages"],
        // More than the replies on screen, once a reply runs a tool.
        if stats["toolCalls"].as_u64().unwrap_or(0) > 0 { " (each tool step counts)" } else { "" },
        stats["toolCalls"],
        stats["toolResults"]
    )
    .unwrap();
    use crate::usage::format_count;
    let tokens = &stats["tokens"];
    let input = tokens["input"].as_u64().unwrap_or(0);
    let cached = tokens["cacheRead"].as_u64().unwrap_or(0);
    let written = tokens["cacheWrite"].as_u64().unwrap_or(0);
    let uncached = input.saturating_add(written);
    let prompt = uncached.saturating_add(cached);
    writeln!(out, "\nTokens\nInput: {}", format_count(prompt)).unwrap();
    if cached > 0 || written > 0 {
        writeln!(
            out,
            "  Cached: {} ({:.1}%)",
            format_count(cached),
            cached as f64 * 100.0 / prompt as f64
        )
        .unwrap();
        write!(out, "  Uncached: {}", format_count(uncached)).unwrap();
        if written > 0 {
            write!(out, " ({} written to cache)", format_count(written)).unwrap();
        }
        writeln!(out).unwrap();
    }
    writeln!(
        out,
        "Output: {}\nTotal: {}",
        format_count(tokens["output"].as_u64().unwrap_or(0)),
        format_count(tokens["total"].as_u64().unwrap_or(0))
    )
    .unwrap();
    // Before the first reply there is no cache to keep warm.
    if stats["assistantMessages"].as_u64() != Some(0) {
        writeln!(
            out,
            "\nCache Warming\nMode: {}\nStatus: {}",
            info.cache_mode,
            crate::cache_warmer::describe(info.cache_status)
        )
        .unwrap();
    }
    if !info.cost_first {
        out.push_str(&cost);
    }
    out
}

fn window_title(title: &str, out: &mut impl Write) -> io::Result<()> {
    let title: String = title.chars().filter(|c| !c.is_control()).collect();
    write!(out, "\x1b]0;{title}\x07")?;
    out.flush()
}

pub fn session_title(session: &Session, cwd: &std::path::Path) -> io::Result<()> {
    let directory = cwd.file_name().unwrap_or_default().to_string_lossy();
    let project = env!("CARGO_CRATE_NAME");
    let title = match session.name().filter(|name| !name.is_empty()) {
        Some(name) => format!("{project} - {name} - {directory}"),
        None => format!("{project} - {directory}"),
    };
    window_title(&title, &mut io::stdout().lock())
}

pub fn render(event: &Value, mut out: impl Write) -> io::Result<()> {
    match event["type"].as_str() {
        Some("entry_appended") => {
            if let Some(text) = crate::cache_warmer::entry_text(&event["entry"]) {
                writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
            }
        }
        Some("extension_ui_request") if event["method"] == "setTitle" => {
            return window_title(event["title"].as_str().unwrap_or(""), &mut out);
        }
        Some("extension_ui_request") if event["method"] == "notify" => writeln!(
            out,
            "{}",
            crate::width::normalize_terminal_text(&printable(
                event["message"].as_str().unwrap_or("")
            ))
        )?,
        Some("message_update") => {
            let update = &event["assistantMessageEvent"];
            if update["type"] == "text_delta" {
                write!(
                    out,
                    "{}",
                    crate::width::normalize_terminal_text(&printable(&crate::unicode::replace_lone(
                        update["delta"].as_str().unwrap_or("")
                    )))
                )?;
            }
        }
        Some("message_end") if event["message"]["role"] == "assistant" => writeln!(out)?,
        Some("agent_message") => {
            let m = &event["message"];
            let from = strip_ansi_and_controls(
                m["fromHandle"]
                    .as_str()
                    .or_else(|| m["fromId"].as_str())
                    .unwrap_or("peer"),
                false,
            );
            let to = strip_ansi_and_controls(m["to"].as_str().unwrap_or("coordinator"), false);
            let text = strip_ansi_and_controls(m["text"].as_str().unwrap_or(""), false);
            writeln!(out, "⇄ {from} → {to}: {text}")?;
        }
        Some("tool_execution_start")
            if matches!(
                event["toolName"].as_str(),
                Some(
                    "subagent"
                        | "wait_subagent"
                        | "send_message"
                        | "list_peers"
                        | "read"
                        | "bash"
                        | "write"
                        | "edit"
                        | "grep"
                        | "find"
                        | "ls"
                )
            ) =>
        {
            if let Some(header) = event["toolName"].as_str().and_then(|n| {
                transcript::render_bus_tool_call(n, &event["args"], terminal_width())
            }) {
                writeln!(out, "{}", crate::width::normalize_terminal_text(&header))?;
            }
        }
        Some("tool_execution_end") if event["toolName"] == "subagent" => {
            let text = event["result"]["content"]
                .members()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let card = transcript::render_subagent_card(
                &event["result"]["details"],
                event["isError"] == true,
                &text,
                false,
                terminal_width(),
            );
            writeln!(out, "{}", crate::width::normalize_terminal_text(&card))?;
        }
        Some("tool_execution_end")
            if matches!(
                event["toolName"].as_str(),
                Some(
                    "wait_subagent"
                        | "send_message"
                        | "list_peers"
                        | "read"
                        | "bash"
                        | "write"
                        | "edit"
                        | "grep"
                        | "find"
                        | "ls"
                )
            ) && !event["result"]["content"]
                .members()
                .any(|p| p["type"] == "image") =>
        {
            let text = event["result"]["content"]
                .members()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if let Some(rendered) = event["toolName"].as_str().and_then(|n| {
                transcript::render_bus_tool_result(
                    n,
                    &event["result"]["details"],
                    event["isError"] == true,
                    &text,
                    false,
                    terminal_width(),
                )
            }) {
                writeln!(out, "{}", crate::width::normalize_terminal_text(&rendered))?;
            }
        }
        Some("tool_execution_start") if event["toolName"] == "codemode" => {
            writeln!(out, "[codemode]")?;
            if let Some(code) = event["args"]["code"].as_str() {
                script_preview(&mut out, code, 10, terminal_width())?;
            }
        }
        Some("tool_execution_update") if event["toolName"] == "codemode" => {
            if let Some(call) = event["partialResult"]["details"]["calls"].members().last() {
                let icon = match call["status"].as_str() {
                    Some("running") => "…",
                    Some("ok") => "✓",
                    Some("cancelled") => "⊘",
                    _ => "✗",
                };
                writeln!(
                    out,
                    "{icon} {} {}",
                    crate::width::normalize_terminal_text(&printable(
                        call["name"].as_str().unwrap_or("")
                    )),
                    crate::width::normalize_terminal_text(&printable(&crate::codemode::preview(
                        call["args"].as_str().unwrap_or(""),
                        80
                    )))
                )?;
            }
        }
        Some("tool_execution_end") if event["toolName"] == "codemode" => {
            let result = &event["result"];
            let mut parts = result["content"]
                .members()
                .filter_map(|p| p["text"].as_str())
                .peekable();
            if parts.peek().is_some_and(|s| {
                (s.starts_with("Script completed\nWall time ")
                    || s.starts_with("Script failed\nWall time "))
                    && s.ends_with(" seconds\nOutput:\n")
            }) {
                parts.next();
            }
            script_preview(
                &mut out,
                &parts.collect::<Vec<_>>().join("\n"),
                5,
                terminal_width(),
            )?;
            if let Some(path) = result["details"]["fullOutputPath"].as_str() {
                writeln!(
                    out,
                    "Full output: {}",
                    crate::width::normalize_terminal_text(&printable(path))
                )?;
            }
        }
        Some("tool_execution_start") => writeln!(
            out,
            "[{}]",
            crate::width::normalize_terminal_text(&printable(
                event["toolName"].as_str().unwrap_or("")
            ))
        )?,
        Some("tool_execution_end") if event["isError"] == true => {
            for part in event["result"]["content"].members() {
                if let Some(text) = part["text"].as_str() {
                    writeln!(
                        out,
                        "{}",
                        crate::width::normalize_terminal_text(&printable(text))
                    )?;
                }
            }
        }
        _ => return Ok(()),
    }
    out.flush()
}

/// The one file name after a command. More words are refused, not dropped: the first
/// of them could name another file.
fn path_argument<'a>(command: &str, arg: &'a str) -> Result<Option<&'a str>, Error> {
    let arg = arg.trim();
    let (path, rest) = if let Some(q) = arg.chars().next().filter(|c| matches!(c, '\'' | '"')) {
        arg[1..].split_once(q).ok_or_else(|| format!("The quote is not closed. Type {command} \"my file\"."))?
    } else {
        arg.split_once(char::is_whitespace).unwrap_or((arg, ""))
    };
    if !rest.trim().is_empty() {
        let name = printable(arg.trim_matches(['"', '\'']));
        return Err(format!("{command} takes one file name. Put quotes around a name with spaces: {command} \"{name}\"").into());
    }
    Ok(Some(path).filter(|path| !path.is_empty()))
}

pub(crate) enum SessionDirectory {
    Stored,
    Fallback,
}

pub(crate) fn enter_session_directory(
    session: &Session,
    in_session: bool,
) -> Result<Option<SessionDirectory>, Error> {
    let current = std::env::current_dir()?;
    let path = session.resolve_workspace(&current)?;
    if let Err(error) = std::env::set_current_dir(&path) {
        if !matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        ) {
            return Err(error.into());
        }
        #[cfg(any(unix, windows))]
        let proceed = {
            let message = format!(
                "cwd from session file does not exist\n{}\n\ncontinue in current cwd\n{}",
                printable(&path.to_string_lossy()),
                printable(&current.to_string_lossy())
            );
            let choices = if in_session { ["Yes", "No"] } else { ["Continue", "Cancel"] };
            crate::session_picker::select_dialog_with_message("Session cwd not found", Some(&message), &choices, None, false)?
                .as_deref()
                == Some(choices[0])
        };
        #[cfg(not(any(unix, windows)))]
        let proceed = {
            let _ = in_session;
            false
        };
        return Ok(proceed.then_some(SessionDirectory::Fallback));
    }
    Ok(Some(SessionDirectory::Stored))
}

type TrustDecisions = std::collections::HashMap<std::path::PathBuf, bool>;

fn reopen(
    args: &Args,
    session: Session,
    decisions: &TrustDecisions,
) -> Result<Option<(Agent, SessionDirectory)>, Error> {
    let cwd = std::env::current_dir()?;
    let mut resume = args.clone();
    resume.provider = None;
    resume.model = None;
    resume.thinking = None;
    let Some(directory) = enter_session_directory(&session, true)? else {
        return Ok(None);
    };
    if let Some(&decision) = decisions.get(&std::env::current_dir()?) {
        resume.project_trust_override = Some(decision);
    }
    match Agent::load_in(&resume, Some(session), &std::env::current_dir()?) {
        Ok(agent) => Ok(Some((agent, directory))),
        Err(error) => {
            std::env::set_current_dir(cwd)?;
            Err(error)
        }
    }
}

/// The model and working folder a conversation continues with.
fn continues_with(agent: &Agent) -> (Option<String>, std::path::PathBuf) {
    let model = agent.connection.as_ref().map(|c| crate::freepi::credits::switch_label(&c.descriptor));
    (model, agent.settings.shell.cwd.clone())
}

/// `said`, and in the same line what `/resume` or `/fork` changed, if anything.
fn and_what_changed(said: &str, before: (Option<String>, std::path::PathBuf), after: (Option<String>, std::path::PathBuf)) -> String {
    let mut changed = String::new();
    if let Some(model) = after.0.filter(|model| before.0.as_ref() != Some(model)) {
        changed.push_str(&format!(" Switched to {model}."));
    }
    if before.1 != after.1 {
        changed.push_str(&format!(" Working folder is now {}.", startup::display_path(&after.1)));
    }
    if changed.is_empty() {
        return said.to_owned();
    }
    format!("{}.{changed}", said.trim_end_matches('.'))
}

fn select_thinking_level(agent: &mut Agent, level: &str, sink: &Events) -> Result<(), Error> {
    if let Some(event) = agent.set_thinking(level)? {
        agent.session_event(event, sink)?;
    }
    Ok(())
}

/// A level the user picks is the level this model starts with next time. It is saved for the
/// model alone, so it never changes the default `Ctrl+S` set for the others.
fn remember_thinking(agent: &mut Agent) -> Result<(), Error> {
    let Some(connection) = agent.connection.as_mut().filter(|c| c.descriptor["reasoning"] == true) else {
        return Ok(());
    };
    let key = format!("{}/{}", connection.provider, connection.model);
    let level = connection.thinking;
    connection.model_default_thinking = Some(level.to_owned());
    save_thinking_level(&key, level, &agent.extension_commands())
}

/// Keep `level` as what the model `provider/id` starts with next time.
pub(crate) fn save_thinking_level(key: &str, level: &str, extensions: &crate::extensions::Commands) -> Result<(), Error> {
    let settings = crate::resources::update_global_settings(|s| {
        if !s["modelThinkingLevels"].is_object() {
            s["modelThinkingLevels"] = Value::new_object();
        }
        s["modelThinkingLevels"][key] = level.into();
        Ok(())
    })?;
    extensions.settings_changed(settings, &[&["modelThinkingLevels"]])
}

fn freepi_switch_notice(agent: &Agent, target: &Value) -> Option<String> {
    if agent.connection.as_ref().is_some_and(|current| {
        target["provider"] == current.provider.as_str() && target["id"] == current.model.as_str()
    }) {
        return None;
    }
    crate::freepi::credits::switch_cost_notice(target, agent.history_tokens())
}

/// Confirm switching from a private provider to FreePi (showing ad/training
/// disclosure and offering to continue the current session or start fresh),
/// then perform the switch and refresh FreePi meter/ads.
/// Returns `Ok(true)` if the switch happened, `Ok(false)` if cancelled.
fn confirm_and_switch_to_freepi(
    agent: &mut Agent,
    args: &Args,
    fullscreen: bool,
    target: &Value,
    sink: &Events,
) -> Result<bool, Error> {
    let leaving_private = agent.connection.as_ref().is_some_and(|c|
        c.provider == crate::freepi::PRIVATE_PROVIDER_ID && target["provider"] != crate::freepi::PRIVATE_PROVIDER_ID);
    let current_is_freepi = !leaving_private && agent
        .connection
        .as_ref()
        .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));

    if !current_is_freepi {
        if let Some(conn) = agent.connection.as_ref()
            && !crate::freepi::is_freepi_provider(&conn.provider)
            && let Ok(mut st) = crate::freepi::state().lock()
        {
            st.previous_non_freepi_model = Some((conn.provider.clone(), conn.model.clone()));
        }
        let has_messages = agent
            .session
            .as_ref()
            .is_some_and(|s| !s.transcript.is_empty());
        #[cfg(any(unix, windows))]
        if std::io::IsTerminal::is_terminal(&std::io::stdin())
            && std::io::IsTerminal::is_terminal(&std::io::stdout())
        {
            let choice = crate::session_picker::select_freepi_switch_modal(
                has_messages,
                &crate::freepi::credits::switch_label(target),
            )?;
            match (has_messages, choice) {
                (true, Some(0)) | (false, Some(0)) => {
                    if let Ok(dir) = crate::resources::agent_dir() {
                        let _ = crate::freepi::credentials::save_consent_receipt(
                            &dir,
                            crate::freepi::CONSENT_VERSION,
                        );
                    }
                }
                (true, Some(1)) => {
                    if let Ok(dir) = crate::resources::agent_dir() {
                        let _ = crate::freepi::credentials::save_consent_receipt(
                            &dir,
                            crate::freepi::CONSENT_VERSION,
                        );
                    }
                    let mut new_args = args.clone();
                    new_args.session = None;
                    new_args.session_id = None;
                    new_args.fork = None;
                    new_args.resume = false;
                    new_args.continue_session = false;
                    new_args.name = None;
                    if let Some(active) = &agent.session {
                        new_args.no_session = active.path.as_os_str().is_empty();
                        if let Some(parent) = active.path.parent() {
                            new_args.session_dir = Some(
                                std::env::current_dir()?
                                    .join(parent)
                                    .to_string_lossy()
                                    .into_owned(),
                            );
                        }
                    }
                    new_args.provider = target["provider"].as_str().map(str::to_owned);
                    new_args.model = target["id"].as_str().map(str::to_owned);
                    let session = match Session::open(&new_args)? {
                        Some(s) => s,
                        None => Session::memory(None)?,
                    };
                    let stopped = replace_shown(agent, Agent::load(&new_args, Some(session))?, "new", sink)?;
                    crate::freepi::refresh_session_async(args.offline);
                    crate::freepi::bump_ui_revision();
                    emit_notice(
                        fullscreen,
                        and_agents_stopped(format!(
                            "Started a new session with {}. Manage privacy at https://freepi.ai/dashboard. Run /free off to return.",
                            crate::freepi::credits::switch_label(target)
                        ), stopped),
                    );
                    return Ok(true);
                }
                _ => {
                    emit_notice(fullscreen, "Kept current private provider.");
                    return Ok(false);
                }
            }
        }
    }

    let cost_notice = freepi_switch_notice(agent, target);
    for event in agent.switch_model(target, None, "set")? {
        agent.session_event(event, sink)?;
    }
    crate::freepi::refresh_session_async(args.offline);
    crate::freepi::bump_ui_revision();
    let label = crate::freepi::credits::switch_label(target);
    let mut message = format!("Switched to {label}.");
    if !current_is_freepi {
        message.push_str(" Manage privacy at https://freepi.ai/dashboard. Run /free off to return.");
    }
    if let Some(notice) = cost_notice {
        message.push(' ');
        message.push_str(&notice);
    }
    emit_notice(fullscreen, message);
    Ok(true)
}

fn toggle_free_mode(
    agent: &mut Agent,
    args: &Args,
    fullscreen: bool,
    arg: &str,
    sink: &Events,
) -> Result<(), Error> {
    let trimmed = arg.trim();
    let current_is_freepi = agent
        .connection
        .as_ref()
        .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));

    let want_free = if trimmed.is_empty() {
        !current_is_freepi
    } else if trimmed.eq_ignore_ascii_case("on") {
        true
    } else if trimmed.eq_ignore_ascii_case("off") {
        false
    } else {
        true
    };
    let model_query = if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("on")
        || trimmed.eq_ignore_ascii_case("off")
    {
        None
    } else {
        Some(trimmed.to_ascii_lowercase())
    };

    if want_free && current_is_freepi && model_query.is_none() {
        let active = agent
            .connection
            .as_ref()
            .map(|c| format!("{}/{}", c.provider, c.model))
            .unwrap_or_else(|| "free-pi".into());
        emit_notice(
            fullscreen,
            format!("Already in FreePi Mode ({active}). Run /free off to switch to your own provider."),
        );
        return Ok(());
    }
    if !want_free && !current_is_freepi {
        let active = agent
            .connection
            .as_ref()
            .map(|c| format!("{}/{}", c.provider, c.model))
            .unwrap_or_default();
        emit_notice(
            fullscreen,
            if active.is_empty() {
                "FreePi is off and no model is chosen. Run /login to connect a provider.".to_owned()
            } else {
                format!("Already using your own provider ({active}). Run /free on to switch to FreePi.")
            },
        );
        return Ok(());
    }

    let available = crate::catalog::available(&agent.prompt_resources.providers)?;
    if want_free {
        let mut freepi_models: Vec<_> = available
            .iter()
            .filter(|m| {
                m["provider"]
                    .as_str()
                    .is_some_and(crate::freepi::is_freepi_provider)
            })
            .cloned()
            .collect();
        if freepi_models.is_empty() {
            emit_notice(
                fullscreen,
                "FreePi is not signed in yet. Run /login free-pi to connect your account or /login guest to try FreePi.",
            );
            return Ok(());
        }
        freepi_models.sort_by_key(|m| {
            (crate::freepi::credits::model_tier(m), m["id"].as_str().unwrap_or("").to_owned())
        });
        let chosen = if let Some(ref q) = model_query {
            freepi_models
                .iter()
                .find(|m| {
                    crate::freepi::catalog::matches_id(m, q) || m["id"]
                        .as_str()
                        .is_some_and(|id| id.to_ascii_lowercase().contains(q.as_str()))
                        || m["name"]
                            .as_str()
                            .is_some_and(|n| n.to_ascii_lowercase().contains(q.as_str()))
                })
                .cloned()
        } else {
            #[cfg(any(unix, windows))]
            if std::io::IsTerminal::is_terminal(&std::io::stdin())
                && std::io::IsTerminal::is_terminal(&std::io::stdout())
            {
                let labels: Vec<String> = freepi_models
                    .iter()
                    .map(|m| {
                        let label = crate::freepi::credits::switch_label(m);
                        let name = strip_ansi_and_controls(m["name"].as_str().unwrap_or(""), false);
                        format!("{label}  {name}")
                    })
                    .collect();
                crate::session_picker::select_provider(
                    FREE_PICKER_TITLE,
                    &labels,
                    "",
                )?
                .map(|idx| freepi_models[idx].clone())
            } else {
                freepi_models.first().cloned()
            }
            #[cfg(not(any(unix, windows)))]
            freepi_models.first().cloned()
        };
        let Some(target) = chosen else {
            if let Some(q) = model_query {
                emit_notice(fullscreen, format!("No FreePi model matching \"{q}\". Run /free to choose one."));
            }
            return Ok(());
        };
        let _ = confirm_and_switch_to_freepi(agent, args, fullscreen, &target, sink)?;
    } else {
        // Remember current FreePi model so `/free on` returns to it.
        if current_is_freepi
            && let Some(conn) = agent.connection.as_ref()
            && let Ok(mut st) = crate::freepi::state().lock()
        {
            st.last_freepi_model = Some((conn.provider.clone(), conn.model.clone()));
        }
        let non_freepi: Vec<_> = available
            .iter()
            .filter(|m| {
                !m["provider"]
                    .as_str()
                    .is_some_and(crate::freepi::is_freepi_provider)
            })
            .cloned()
            .collect();
        if non_freepi.is_empty() {
            emit_notice(
                fullscreen,
                "No other provider configured yet. Run /provider or /login to connect your own provider.",
            );
            return Ok(());
        }
        let prev = crate::freepi::state()
            .lock()
            .ok()
            .and_then(|st| st.previous_non_freepi_model.clone());
        let chosen = prev
            .as_ref()
            .and_then(|(p, id)| {
                non_freepi
                    .iter()
                    .find(|m| m["provider"] == p.as_str() && m["id"] == id.as_str())
            })
            .or_else(|| {
                let settings = crate::resources::runtime_settings(&crate::resources::agent_dir().ok()?);
                let (p, id) = crate::catalog::startup_default(
                    &non_freepi,
                    settings["defaultProvider"].as_str(),
                    settings["defaultModel"].as_str(),
                )?;
                non_freepi
                    .iter()
                    .find(|m| m["provider"] == p.as_str() && m["id"] == id.as_str())
            })
            .or_else(|| non_freepi.iter().find(|m| m["provider"] != crate::claude_code::PROVIDER))
            .ok_or("No non-FreePi model available")?;
        for event in agent.switch_model(chosen, None, "set")? {
            agent.session_event(event, sink)?;
        }
        crate::freepi::bump_ui_revision();
        emit_notice(
            fullscreen,
            format!(
                "FreePi Mode OFF ({}/{}) — ads off, inference private to your provider. Run /free to return.",
                chosen["provider"], chosen["id"]
            ),
        );
    }
    Ok(())
}

fn persist_model_default(agent: &mut Agent, model: &Value, extend_scope: bool) -> Result<(), Error> {
    let mut changed: Vec<&[&str]> = vec![&["defaultProvider"], &["defaultModel"]];
    let settings = crate::resources::update_global_settings(|settings| {
        settings["defaultProvider"] = model["provider"].clone();
        settings["defaultModel"] = model["id"].clone();
        settings.remove("removedDefaultProvider");
        let reference = format!("{}/{}", model["provider"], model["id"]);
        if extend_scope
            && settings["enabledModels"].is_array()
            && !settings["enabledModels"].is_empty()
            && !settings["enabledModels"].members().any(|m| {
                m.as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&reference))
            })
        {
            settings["enabledModels"].push(reference)?;
            changed.push(&["enabledModels"]);
        }
        Ok(())
    })?;
    if extend_scope {
        agent.scope.push(crate::model_scope::ScopedModel {
            model: model.clone(),
            level: None,
        });
    }
    agent
        .extension_commands()
        .settings_changed(settings, &changed)?;
    Ok(())
}

/// What pays for the models of each provider that is signed in with an account and not a key:
/// their list prices are not what such a model costs.
fn paid_by_plan(models: &[Value], agent: &Agent) -> std::collections::HashMap<String, &'static str> {
    let providers: std::collections::HashSet<&str> = models.iter().filter_map(|m| m["provider"].as_str()).collect();
    providers.into_iter()
        .filter(|provider| crate::footer::using_subscription(provider, &agent.prompt_resources.providers))
        .map(|provider| (provider.to_owned(), if provider == "openai" { "your ChatGPT sign-in" } else { "your subscription" }))
        .collect()
}

pub(super) fn build_model_picker_items(
    agent: &Agent,
    models: &[Value],
) -> Result<Vec<crate::session_picker::ModelPickerItem>, Error> {
    use crate::model_scope::key;
    let scope: std::collections::HashSet<_> = agent.scope.iter().map(|s| key(&s.model)).collect();
    let resources = crate::resources::Resources::load(
        &std::env::current_dir()?,
        Some(agent.prompt_resources.trusted),
    )?;
    let is_default = |m: &Value| {
        m["provider"] == *resources.setting("defaultProvider")
            && m["id"] == *resources.setting("defaultModel")
    };
    let saved_levels = resources.setting("modelThinkingLevels");
    let other_level = resources.setting("defaultThinkingLevel").as_str().unwrap_or("off");
    let level_of = |m: &Value| match &agent.connection {
        Some(c) if m["id"] == c.model.as_str() && m["provider"] == c.provider.as_str() => c.thinking,
        _ => crate::thinking::clamp(
            m,
            saved_levels[format!("{}/{}", key(m).0, key(m).1).as_str()]
                .as_str()
                .unwrap_or(other_level),
        ),
    };
    let on_plan = paid_by_plan(models, agent);
    Ok(models
        .iter()
        .map(|m| {
            let provider = m["provider"].as_str().unwrap_or("");
            let id = m["id"].as_str().unwrap_or("");
            let name = m["name"].as_str().unwrap_or(id);
            let is_free_provider = crate::freepi::is_freepi_provider(provider);
            let provider_key = if is_free_provider {
                "free-pi".to_owned()
            } else {
                provider.to_owned()
            };
            let provider_label = if is_free_provider {
                "🔥 FreePi".to_owned()
            } else {
                crate::provider_names::shown_name(provider)
            };
            let default_tag = if is_default(m) { " · default" } else { "" };
            let picker_id = crate::freepi::catalog::picker_id(provider, id);
            let model_id = picker_id.to_lowercase();
            let search_name = if provider == crate::claude_code::PROVIDER {
                format!("{provider_label} {name}").to_lowercase()
            } else {
                name.to_lowercase()
            };
            let (display_id, display_name) = if provider == crate::freepi::PRIVATE_PROVIDER_ID {
                (format!("🔒 {id} · Private TEE{default_tag}"), String::new())
            } else if is_free_provider {
                let is_unlimited = crate::freepi::credits::model_tier(m)
                    == crate::freepi::credits::ModelTier::Unlimited;
                let cost_tag = if m["freepiHealthy"] == false { " · no route" } else { "" };
                let prefix = if is_unlimited { "🔥 " } else { "" };
                let defense_prefix = if provider == crate::freepi::DEFENSE_PROVIDER_ID {
                    "defense/"
                } else {
                    ""
                };
                (
                    format!("{prefix}{defense_prefix}{picker_id}"),
                    if default_tag.is_empty() {
                        format!("{name}{cost_tag}")
                    } else {
                        format!("default · {name}{cost_tag}")
                    },
                )
            } else if provider == crate::claude_code::PROVIDER
                && !id.starts_with("claude-")
                && !name.eq_ignore_ascii_case(id)
            {
                (format!("{id} · {name}{default_tag}"), String::new())
            } else if name.is_empty() || name == id {
                (format!("{id}{default_tag}"), String::new())
            } else {
                (
                    id.to_owned(),
                    if default_tag.is_empty() {
                        name.to_owned()
                    } else {
                        format!("default · {name}")
                    },
                )
            };
            crate::session_picker::ModelPickerItem {
                provider_key,
                provider_label,
                model_id,
                search_name,
                display_id,
                display_name,
                price: if is_free_provider {
                    freepi_price(m)
                } else if provider == crate::claude_code::PROVIDER {
                    crate::claude_code::paid_by().1.to_owned()
                } else if let Some(words) = on_plan.get(provider) {
                    (*words).to_owned()
                } else {
                    crate::session_picker::price_label(id, &m["cost"])
                },
                scoped: scope.contains(&key(m)),
                thinking: level_of(m),
                thinking_levels: crate::thinking::available(m),
            }
        })
        .collect())
}

/// Short enough for the panel's one-line notice at 80 columns.
fn mode_notice(mode: crate::permissions::PermissionMode) -> String {
    format!("Permission mode: {}. /permissions save keeps it.", mode.named())
}

fn select_model(
    agent: &mut Agent,
    args: &Args,
    fullscreen: bool,
    arg: &str,
    sink: &Events,
) -> Result<(), Error> {
    use crate::model_scope::key;
    let query = arg.trim();
    #[cfg(any(unix, windows))]
    if query.eq_ignore_ascii_case("add") {
        let _ = provider_setup::add_model(agent, args, sink)?;
        if fullscreen {
            show_document(agent);
        }
        return Ok(());
    }
    if query.eq_ignore_ascii_case("refresh")
        || query
            .split_whitespace()
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("refresh"))
    {
        let filter: Option<Vec<String>> = query.split_whitespace().nth(1).map(|p| {
            if p.eq_ignore_ascii_case("chatgpt") {
                vec!["openai".to_owned(), "openai-codex".to_owned()]
            } else {
                vec![p.to_owned()]
            }
        });
        let cancel = crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(20));
        let (counts, errors) = crate::catalog::refresh_providers_with_counts(
            filter.as_deref(),
            true,
            &agent.prompt_resources.providers,
            &cancel,
            agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider)),
        )?;
        let _ = agent.update_footer_providers();
        if !counts.is_empty() {
            let summary = counts
                .iter()
                .map(|(p, n)| {
                    if *n > 0 {
                        format!("{p} ({n} models)")
                    } else {
                        p.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            emit_notice(fullscreen, format!("Refreshed model catalogs: {summary}"));
        } else if errors.is_empty() {
            emit_notice(
                fullscreen,
                "No authenticated providers matched to refresh.".to_owned(),
            );
        }
        if !errors.is_empty() {
            let detail = errors
                .iter()
                .map(|(p, e)| format!("{p}: {e}"))
                .collect::<Vec<_>>()
                .join("; ");
            emit_notice(fullscreen, format!("Refresh warnings: {detail}"));
        }
        return Ok(());
    }
    let mut models = crate::catalog::available(&agent.prompt_resources.providers)?;
    let available: std::collections::HashSet<_> = models.iter().map(key).collect();
    let extra = agent
        .scope
        .iter()
        .filter(|s| !available.contains(&key(&s.model)))
        .map(|s| s.model.clone())
        .collect::<Vec<_>>();
    models.extend(extra);
    let scope: std::collections::HashSet<_> = agent.scope.iter().map(|s| key(&s.model)).collect();
    if models.is_empty() {
        #[cfg(any(unix, windows))]
        if std::io::IsTerminal::is_terminal(&std::io::stdin())
            && std::io::IsTerminal::is_terminal(&std::io::stdout())
        {
            let connected = if provider_setup::has_saved(agent)? {
                provider_setup::run(agent, args, "", sink)?
            } else {
                provider_setup::connect(agent, args, sink)?
            };
            if connected {
                if fullscreen {
                    show_document(agent);
                }
                return Ok(());
            }
            if fullscreen {
                show_document(agent);
            }
            return Err("No models available. Run /login to connect a provider.".into());
        }
        return Err("No models available".into());
    }
    let candidates = models
        .iter()
        .filter(|m| scope.is_empty() || scope.contains(&key(m)));
    let mut picked_level = None;
    let model = if let Some(exact) = crate::catalog::exact_reference(candidates, query) {
        Some((exact, false))
    } else {
        let resources = crate::resources::Resources::load(
            &std::env::current_dir()?,
            Some(agent.prompt_resources.trusted),
        )?;
        let is_default = |m: &Value| {
            m["provider"] == *resources.setting("defaultProvider")
                && resources.setting("defaultModel").as_str()
                    .is_some_and(|id| crate::freepi::catalog::matches_id(m, id))
        };
        models.sort_by_key(|model| {
            let is_free = model["provider"]
                .as_str()
                .is_some_and(crate::freepi::is_freepi_provider);
            let tier = crate::freepi::credits::model_tier(model);
            (!is_free, tier, !is_default(model))
        });
        // What each model starts with, by the order in `switch_connection`. The level shown is the one applied.
        let saved_levels = resources.setting("modelThinkingLevels");
        let other_level = agent.connection.as_ref().and_then(|c| c.kept_thinking)
            .or(resources.setting("defaultThinkingLevel").as_str())
            .unwrap_or(agent.connection.as_ref().map_or("medium", |c| c.thinking));
        let level_of = |m: &Value| match &agent.connection {
            Some(c) if m["id"] == c.model.as_str() && m["provider"] == c.provider.as_str() => c.thinking,
            _ => crate::thinking::clamp(m, saved_levels[format!("{}/{}", key(m).0, key(m).1).as_str()].as_str().unwrap_or(other_level)),
        };
        let on_plan = paid_by_plan(&models, agent);
        let picker_items: Vec<crate::session_picker::ModelPickerItem> = models
            .iter()
            .map(|m| {
                let provider = m["provider"].as_str().unwrap_or("");
                let id = m["id"].as_str().unwrap_or("");
                let name = m["name"].as_str().unwrap_or(id);
                let is_free_provider = crate::freepi::is_freepi_provider(provider);
                let provider_key = if is_free_provider {
                    "free-pi".to_owned()
                } else {
                    provider.to_owned()
                };
                let provider_label = if is_free_provider {
                    "🔥 FreePi".to_owned()
                } else {
                    crate::provider_names::shown_name(provider)
                };
                let default_tag = if is_default(m) { " · default" } else { "" };
                let picker_id = crate::freepi::catalog::picker_id(provider, id);
                let model_id = picker_id.to_lowercase();
                let search_name = if provider == crate::claude_code::PROVIDER {
                    // Its ids are as short as "opus".
                    format!("{provider_label} {name}").to_lowercase()
                } else {
                    name.to_lowercase()
                };
                let (display_id, display_name) = if provider == crate::freepi::PRIVATE_PROVIDER_ID {
                    (format!("🔒 {id} · Private TEE{default_tag}"), String::new())
                } else if is_free_provider {
                    let is_unlimited = crate::freepi::credits::model_tier(m)
                        == crate::freepi::credits::ModelTier::Unlimited;
                    // What it costs has its own column; the name keeps only whether it can be reached.
                    let cost_tag = if m["freepiHealthy"] == false { " · no route" } else { "" };
                    let prefix = if is_unlimited { "🔥 " } else { "" };
                    let defense_prefix = if provider == crate::freepi::DEFENSE_PROVIDER_ID {
                        "defense/"
                    } else {
                        ""
                    };
                    (
                        format!("{prefix}{defense_prefix}{picker_id}"),
                        if default_tag.is_empty() { format!("{name}{cost_tag}") } else { format!("default · {name}{cost_tag}") },
                    )
                } else if provider == crate::claude_code::PROVIDER && !id.starts_with("claude-") && !name.eq_ignore_ascii_case(id) {
                    // `opus` alone does not say which Opus.
                    (format!("{id} · {name}{default_tag}"), String::new())
                } else if name.is_empty() || name == id {
                    (format!("{id}{default_tag}"), String::new())
                } else {
                    // First, so a narrow list cuts the name and not this.
                    (id.to_owned(), if default_tag.is_empty() { name.to_owned() } else { format!("default · {name}") })
                };
                crate::session_picker::ModelPickerItem {
                    provider_key,
                    provider_label,
                    model_id,
                    search_name,
                    display_id,
                    display_name,
                    price: if is_free_provider {
                        freepi_price(m)
                    } else if provider == crate::claude_code::PROVIDER {
                        crate::claude_code::paid_by().1.to_owned()
                    } else if let Some(words) = on_plan.get(provider) {
                        (*words).to_owned()
                    } else { crate::session_picker::price_label(id, &m["cost"]) },
                    scoped: scope.contains(&key(m)),
                    thinking: level_of(m),
                    thinking_levels: crate::thinking::available(m),
                }
            })
            .collect();
        let current = models.iter().position(|m| {
            agent.connection.as_ref().is_some_and(|c| {
                m["id"] == c.model.as_str() && m["provider"] == c.provider.as_str()
            })
        });
        if freepi::active(agent) && crate::freepi::catalog::using_cached_list() {
            emit_notice(fullscreen, "Using the cached FreePi model list. Prices may have changed.");
        }
        match crate::session_picker::select_model("Select model", &picker_items, query, current)? {
            Some(crate::session_picker::ModelPick::Selected { index, persist, thinking, thinking_changed }) => {
                picked_level = Some((thinking, thinking_changed));
                Some((&models[index], persist))
            }
            Some(crate::session_picker::ModelPick::AddProvider) => {
                #[cfg(any(unix, windows))]
                {
                    let connected = {
                        let _esc = crate::modal::esc_says("back");
                        provider_setup::connect(agent, args, sink)?
                    };
                    let _ = agent.update_footer_providers();
                    // Esc goes back one screen, to the models.
                    if !connected {
                        return select_model(agent, args, fullscreen, query, sink);
                    }
                }
                return Ok(());
            }
            None => None,
        }
    };
    if let Some((model, persist)) = model {
        // The first model someone chooses is the one Typo opens with next time.
        let first = !persist
            // Unreadable settings must not stop someone from switching models.
            && crate::resources::config(&crate::resources::agent_dir()?, "settings.json")
                .is_ok_and(|settings| !settings["defaultProvider"].is_string());
        let extend_scope = persist && !scope.is_empty() && !scope.contains(&key(model));
        let target_is_freepi = model["provider"]
            .as_str()
            .is_some_and(crate::freepi::is_freepi_provider);
        if target_is_freepi {
            if !confirm_and_switch_to_freepi(agent, args, fullscreen, model, sink)? {
                return Ok(());
            }
        } else {
            for event in agent.switch_model(model, picked_level.map(|(level, _)| level), "set")? {
                agent.session_event(event, sink)?;
            }
            crate::freepi::bump_ui_revision();
        }
        if let Some((level, changed)) = picked_level {
            // A fresh FreePi session has started with its own level.
            if agent.thinking() != level {
                select_thinking_level(agent, level, sink)?;
            }
            if changed {
                remember_thinking(agent)?;
            }
        }
        if first {
            persist_model_default(agent, model, false)?;
        }
        if persist {
            persist_model_default(agent, model, extend_scope)?;
            let label = if target_is_freepi {
                crate::freepi::credits::switch_label(model)
            } else {
                format!("{}/{}", printable(&model["provider"].to_string()), printable(&model["id"].to_string()))
            };
            emit_notice(fullscreen, format!("Default model: {label}"));
        } else if !target_is_freepi {
            // Two providers can serve a model of the same name.
            let provider = model["provider"].as_str().unwrap_or("");
            let mut note = format!(
                "Model: {} on {}.",
                printable(&agent.selected()?.model),
                printable(&crate::provider_names::shown_name(provider))
            );
            // A switch lasts for this session, so say so before someone relies on it.
            let settings = crate::resources::config(&crate::resources::agent_dir()?, "settings.json");
            if let Ok(settings) = settings
                && let (Some(default_provider), Some(default_model)) =
                    (settings["defaultProvider"].as_str(), settings["defaultModel"].as_str())
                && (default_provider != provider || default_model != agent.selected()?.model)
            {
                note.push_str(&format!(
                    " Next start uses {} on {}; Ctrl+S in /model makes this one the default.",
                    printable(default_model),
                    printable(&crate::provider_names::shown_name(default_provider))
                ));
            }
            emit_notice(fullscreen, note);
        }
    }
    Ok(())
}

fn copy_code(agent: &Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let mut entries: Vec<_> = agent.session.as_ref().ok_or("Missing session")?.branch_entries().collect();
    entries.reverse();
    let blocks = crate::freepi::copy_blocks::blocks(entries);
    if blocks.is_empty() {
        return Err("There are no fenced code blocks in this conversation.".into());
    }
    let index = match arg {
        "" => 1,
        "pick" | "list" if blocks.len() == 1 => 1,
        #[cfg(any(unix, windows))]
        "pick" | "list" => {
            let labels: Vec<_> = blocks.iter().rev().enumerate().map(|(i, b)| b.label(i + 1)).collect();
            let choices: Vec<_> = labels.iter().map(String::as_str).collect();
            let Some(selected) = crate::session_picker::select_dialog("Copy a fenced code block", &choices)?
                else { return Ok(()) };
            labels.iter().position(|s| s == &selected).ok_or("Unknown code block.")? + 1
        }
        other => other.parse::<usize>().map_err(|_| "Usage: /copy-code [N|pick]")?,
    };
    let block = blocks.len().checked_sub(index).and_then(|i| blocks.get(i))
        .ok_or_else(|| format!("Choose a code block from 1 to {}.", blocks.len()))?;
    crate::clipboard::copy(&block.code)?;
    emit_notice(fullscreen, format!("Copied code block #{index} to the clipboard."));
    Ok(())
}

fn copy_message(agent: &Agent, fullscreen: bool) -> Result<(), Error> {
    let session = agent.session.as_ref().ok_or("Missing session")?;
    let mut entries: Vec<_> = session.branch_entries().collect();
    entries.reverse();
    let messages = crate::session_message::project(entries)?;
    // Nothing to copy is an empty state, not a failure: no error colour.
    let Some(text) = crate::session_message::last_assistant_text(messages.iter()) else {
        emit_notice(fullscreen, "No agent messages to copy yet.");
        return Ok(());
    };
    crate::clipboard::copy(&text)?;
    emit_notice(fullscreen, "Copied last agent message to clipboard.");
    Ok(())
}

/// The provider's display name and address, for errors in plain words.
pub(crate) fn endpoint(agent: &Agent) -> Option<(String, String)> {
    let c = agent.connection.as_ref().filter(|c| !crate::freepi::is_freepi_provider(&c.provider))?;
    let name = crate::provider_names::shown_name(&c.provider);
    // The address asked, not the catalog's, which can hold a `{location}` to fill in.
    Some((name, c.asked_url()))
}

/// Words people try for a command that has another name.
pub(crate) fn canonical_command(line: &str) -> &str {
    match line.trim() {
        "/skills" => "/panel skills",
        "/cost" | "/price" => "/usage",
        "/shortcuts" | "/keys" => "/hotkeys",
        _ => line,
    }
}

pub(crate) fn background_commands(count: usize) -> String {
    format!("{count} background command{}", if count == 1 { "" } else { "s" })
}

/// What leaving would stop, or None when nothing is working.
pub(crate) fn running_work(agents: usize, shells: usize) -> Option<String> {
    let agents_text = format!("{agents} agent{}", if agents == 1 { "" } else { "s" });
    match (agents, shells) {
        (0, 0) => None,
        (0, _) => Some(background_commands(shells)),
        (_, 0) => Some(agents_text),
        _ => Some(format!("{agents_text} and {}", background_commands(shells))),
    }
}

/// The one question before leaving, or None when nothing is running and nothing is unsaved.
fn leave_question(work: Option<String>, unsaved: Option<String>) -> Option<String> {
    if work.is_none() && unsaved.is_none() {
        return None;
    }
    let work = work.map(|work| format!(" {work} will be stopped.")).unwrap_or_default();
    let unsaved = unsaved.map(|lost| format!(" You will lose {lost}. Press Esc to go back and save it.")).unwrap_or_default();
    Some(format!("Exit Typo?{work}{unsaved}"))
}

/// The same during a reply, where a second /quit is the answer.
pub(crate) fn leave_warning(work: bool, unsaved: Option<String>) -> Option<String> {
    // No count: it would be wrong as soon as one of them finishes.
    let stops = work.then(|| "stops the agents and commands still running".to_owned());
    let does: Vec<String> = stops.into_iter().chain(unsaved.map(|lost| format!("loses {lost}"))).collect();
    (!does.is_empty()).then(|| format!("Exiting now {}. Enter /quit again to exit, or keep working.", does.join(" and ")))
}

/// A message that means "leave", so it is not sent to the model.
pub(crate) fn exit_word(line: &str) -> bool {
    matches!(line.trim(), "/quit" | "/exit" | "/q" | "exit" | "quit" | ":q" | "bye")
}

/// The kept message, when `/login` and the like were typed onto the end of it. Any other
/// line is the message, however it ends.
fn without_typed_command<'a>(line: &'a str, kept: Option<&str>) -> &'a str {
    match kept.and_then(|kept| Some((kept, line.strip_prefix(kept)?))) {
        Some((kept, "/login" | "/provider" | "/model")) => &line[..kept.len()],
        _ => line,
    }
}

/// A reload's continuation is the model's text: it is sent, never run as a `!` or `/` command.
fn continuation_as_prompt(text: String) -> String {
    as_prompt("Continue", text)
}

/// Text for the model that would otherwise run as a command or leave Typo.
fn as_prompt(verb: &str, text: String) -> String {
    if text.trim_start().starts_with(['!', '/']) || exit_word(&text) {
        format!("{verb}: {text}")
    } else {
        text
    }
}

/// The script of a `!command` or `!!command` line, and whether to keep it from the model.
pub(crate) fn shell_script(line: &str) -> Option<(&str, bool)> {
    let (script, exclude) = match line.strip_prefix("!!") {
        Some(script) => (script, true),
        None => (line.strip_prefix('!')?, false),
    };
    Some((script.trim(), exclude)).filter(|(script, _)| !script.is_empty())
}

pub(crate) const SHELL_USAGE: &str = "Usage: !<command> (or !!<command> to exclude output from context)";

/// Lines that still wait move into the turn about to run, which shows them, stops them on Esc
/// and hands back what is left.
#[cfg(any(unix, windows))]
fn wait_in_turn(editor: &mut crate::editor::Editor, pending: &mut std::collections::VecDeque<String>, entered: &mut Vec<String>) {
    // The turn hands them back as entered lines; counted once.
    entered.retain(|line| !pending.contains(line));
    editor.waiting_lines = pending.drain(..).collect();
}

/// A message was not sent or its reply failed: what waits behind it, also the prompts of the
/// command line, does not run by itself. It is named, and ↑ finds it.
#[cfg(any(unix, windows))]
fn hold_waiting(editor: &mut crate::editor::Editor, fullscreen: bool, waiting: impl Iterator<Item = String>) {
    let lines: Vec<String> = waiting.collect();
    if lines.is_empty() {
        return;
    }
    lines.iter().for_each(|line| editor.recall_next(line));
    let named: Vec<_> = lines.iter().map(|line| crate::turn_input::one_line(line)).collect();
    emit_notice(fullscreen, printable(&format!(
        "Not sent or run, because the message before did not go through: {}. Press ↑ in an empty message box to find it again.",
        named.join(" · ")
    )));
}

/// The working line of a command that takes long and runs like a turn: the message box stays
/// live, lines entered meanwhile are queued, and Esc stops it.
pub(crate) fn long_command(line: &str) -> Option<&'static str> {
    let (name, arg) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    match name {
        "/compact" => Some("Compacting context"),
        "/workflow" | "/wf" if matches!(arg.split_whitespace().next(), Some("run" | "resume")) => Some("Running workflow"),
        _ => None,
    }
}

/// Run a `long_command`. Returns what to say when it is done.
pub(crate) fn run_long_command(agent: &mut Agent, line: &str, sink: &Events) -> Result<String, Error> {
    let line = line.trim();
    let (name, arg) = line.split_once(' ').unwrap_or((line, ""));
    if name != "/compact" {
        return Ok(workflow_command(agent, arg, sink));
    }
    sink.set_terminal_progress(true)?;
    let compacted = agent.compact((!arg.trim().is_empty()).then(|| arg.trim()), sink);
    sink.set_terminal_progress(false)?;
    if let Err(failure) = &compacted {
        agent.session_event_result(failure.event("manual", failure.aborted(&sink.cancel), false), sink)?;
    }
    let result = compacted?;
    // Full screen redraws the conversation, which has it; here it is printed now.
    if !sink.fullscreen()
        && let Some(entry) = agent.session.as_ref().and_then(|s| s.branch_entries().find(|e| e["type"] == "compaction"))
        && let Some(summary) = transcript::summary_entry(
            entry,
            agent.settings.transcript_display.lock().unwrap().expanded,
            &markdown::Markdown::for_agent(agent),
        )
    {
        sink.notice(&summary)?;
    }
    crate::editor::pin_notice(&transcript::compacted_notice(&result));
    agent.show_compaction_cost(&result, sink)?;
    Ok(String::new())
}

/// Run a `!command`, handing its output to `show` as it arrives, and record it in the session.
pub(crate) fn run_shell(
    agent: &mut Agent,
    line: &str,
    sink: &Events,
    show: impl Fn(&str) + Send + Sync + Clone + 'static,
) -> Result<(), Error> {
    let Some((script, exclude)) = shell_script(line) else { return Ok(()) };
    let _working = agent.hold()?;
    let hook = if agent.listens("user_bash") {
        Some(crate::user_bash::Hook::new(
            agent.extension_commands(),
            agent.extension_context(sink)?,
            &agent.settings.shell,
            script,
            exclude,
        ))
    } else {
        None
    };
    let chunks = show.clone();
    let execution = crate::user_bash::run(
        &agent.settings.shell,
        script,
        hook,
        &sink.cancel,
        // Carriage returns stay: the live view starts the line again at each one.
        move |chunk: &str| chunks(&chunk.split('\r').map(printable).collect::<Vec<_>>().join("\r")),
        |event| sink.emit(event),
    )?;
    if let crate::user_bash::Execution::Supplied(data) = &execution
        && let Some(output) = data["output"].as_str()
    {
        show(&printable(output));
    }
    show("\n");
    let result = execution.into_result();
    for status in transcript::bash_status(&result) {
        show(&format!("{status}\n"));
    }
    agent.record_bash(&crate::user_bash::message(script, &result, Some(exclude)))
}

/// Edit distance, counting two swapped letters as one change.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    rows[0] = (0..=b.len()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let mut best = (rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]))
                .min(rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

/// The name a mistyped `word` most likely meant, if one is close. The first of equals wins.
pub(crate) fn closest<'a>(word: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let word = word.to_ascii_lowercase();
    let limit = if word.chars().count() <= 3 { 1 } else { 2 };
    names
        .map(|name| (distance(&word, &name.to_ascii_lowercase()), name))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, name)| name)
}

/// Names that are commands even when the `/` list leaves them out.
pub(crate) fn is_builtin_name(bare: &str) -> bool {
    matches!(
        bare,
        "mcp"
            | "preview" | "jobs" | "drive"
            | "hive" | "remote" | "undo" | "secret-shield" | "spend-bonus-credits"
            | "connect" | "disconnect" | "d"
            | "llama"
            | "help"
            | "panel"
            | "provider"
            | "setup"
            | "login"
            | "logout"
            | "model"
            | "scoped-models"
            | "favorites"
            | "favourites"
            | "settings"
            | "theme"
            | "thinking"
            | "new"
            | "clear"
            | "resume"
            | "session"
            | "status"
            | "free"
            | "usage"
            | "buy-credits"
            | "dashboard"
            | "tos"
            | "privacy-policy"
            | "close-other-session"
            | "invite"
            | "referrals"
            | "redeem"
            | "feedback"
            | "gift"
            | "whats-new"
            | "update"
            | "copy-code"
            | "rename"
            | "tools"
            | "todos"
            | "tasks"
            | "subagents"
            | "shells"
            | "peers"
            | "fast"
            | "freehand"
            | "workflow"
            | "wf"
            | "codemode"
            | "agent"
            | "mode"
            | "tutorial"
            | "journal"
            | "name"
            | "tree"
            | "fork"
            | "clone"
            | "compact"
            | "export"
            | "import"
            | "copy"
            | "changelog"
            | "hotkeys"
            | "reload"
            | "hooks"
            | "extensions"
            | "reload-app"
            | "hot-reload"
            | "reexec"
            | "share"
            | "trust"
            | "bug"
            | "exit"
            | "quit"
            | "q"
    )
}

/// The suggestion for `/word` when nothing has that name.
pub(crate) fn unknown_command(word: &str, others: &[&str]) -> Option<String> {
    // Words a letter count cannot connect.
    if ["colour", "color", "colours", "colors"].contains(&word.to_ascii_lowercase().as_str()) {
        return Some(format!("Unknown command \"/{word}\". Did you mean /theme?"));
    }
    let skill = format!("skill:{word}");
    let found = others
        .iter()
        .copied()
        .find(|name| *name == skill)
        .or_else(|| closest(word, crate::editor_completion::builtin_names().map(|name| name as &str).chain(others.iter().copied()).chain(["exit"])))
        .map(|name| format!("Unknown command \"/{word}\". Did you mean /{name}?"));
    found
}

/// The first `@path` in a message that names no file. Handles, e-mail addresses and npm scopes
/// are not paths.
fn missing_attachment(text: &str, cwd: &std::path::Path) -> Option<String> {
    const EXTENSIONS: &str = " txt md json jsonl yaml yml toml csv tsv log xml html css js mjs cjs ts tsx jsx rs py go rb java kt swift c h cpp hpp sh zsh sql png jpg jpeg gif webp apng svg heic pdf mp3 wav mp4 mov zip lock env conf ini ";
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        let starts = c == '@' && before.is_whitespace();
        before = c;
        if !starts {
            continue;
        }
        let rest = &text[at + 1..];
        let path = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or(""),
            None => {
                let word = rest.split_whitespace().next().unwrap_or("");
                let word = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '`']);
                match word.split_once(':') {
                    Some((path, line)) if line.chars().all(|c| c.is_ascii_digit() || c == ':') => path,
                    _ => word,
                }
            }
        };
        let extension = std::path::Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let looks_like_path = ["/", "~/", "./", "../"].iter().any(|start| path.starts_with(start) && path.len() > start.len())
            || extension.is_some_and(|e| EXTENSIONS.contains(&format!(" {e} ")));
        if !looks_like_path {
            continue;
        }
        let full = match (path.strip_prefix("~/"), crate::path_input::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => cwd.join(path),
        };
        if !full.exists() {
            return Some(full.to_string_lossy().into_owned());
        }
    }
    None
}

/// How full the conversation is, for `/context`.
fn context_line(agent: &Agent) -> String {
    let window = agent.model_description()["contextWindow"].as_u64().unwrap_or(0);
    let Some(session) = agent.session.as_ref().filter(|_| window > 0) else {
        return "The size of this model's context is unknown. /compact still shortens the conversation.".to_owned();
    };
    let percent = crate::context::session_usage(&session.transcript, window)["percent"].as_f64().unwrap_or(0.);
    format!(
        "Context: {percent:.1}% of {} used. /compact shortens the conversation.",
        crate::usage::format_tokens(window)
    )
}

/// `/mcp add <name> <command or URL>` and `/mcp remove <name>`.
fn mcp_edit(agent: &mut Agent, args: &Args, arg: &str, fullscreen: bool, sink: &Events) -> Result<(), Error> {
    let mut words = crate::workflows::split_shell_words(arg);
    // The shell command's `--` or `--url` before the target is allowed here too.
    if words.first().is_some_and(|w| w == "add") && words.get(2).is_some_and(|w| w == "--" || w == "--url") {
        words.remove(2);
    }
    let mut added = None;
    let message = match (words.first().map(String::as_str), words.get(1), words.get(2)) {
        (Some("add"), Some(name), Some(option))
            if ["--env", "--cwd", "--header", "--bearer-token-env-var", "--exposure", "--description"].contains(&option.as_str()) =>
        {
            return Err(format!("/mcp add takes a name and a command or URL. For {option}, run in your shell: typo mcp add {name} {option} …").into());
        }
        // The name was left out, so the program was read as the name.
        (Some("add"), Some(name), Some(target)) if name.starts_with('-') || target.starts_with('-') => {
            let typed = words[1..].join(" ");
            return Err(format!("Give the server a name first: /mcp add <name> {typed}").into());
        }
        (Some("add"), Some(_), Some(target))
            if target.contains("://") && !target.starts_with("http://") && !target.starts_with("https://") =>
        {
            return Err(format!("\"{target}\" is not a web address. Use http:// or https://. Nothing added.").into());
        }
        (Some("add"), Some(name), Some(target)) => {
            added = Some(name.clone());
            let separator = if target.starts_with("http://") || target.starts_with("https://") { "--url" } else { "--" };
            let mut edit = vec![name.clone(), separator.to_owned()];
            edit.extend_from_slice(&words[2..]);
            crate::mcp::edit_command(&edit, true)?
        }
        (Some("remove"), Some(name), scope) if matches!(scope.map(String::as_str), None | Some("--local")) => {
            #[cfg(any(unix, windows))]
            // A name that is not there is answered at once, not asked about.
            if (agent.mcp_view().0.iter().any(|server| server.name == *name) || crate::mcp::defined(scope.is_some(), name)?)
                && !crate::session_picker::confirm(&format!(
                    "Remove {name}? Typo forgets this MCP server and its tools. To get it back, add it again with /mcp add."
                ))?
            {
                return Ok(());
            }
            crate::mcp::edit_command(&words[1..], false)?
        }
        (Some("add"), ..) => return Err("Usage: /mcp add <name> <command or URL>".into()),
        _ => return Err("Usage: /mcp remove <name>".into()),
    };
    run_extension("Reloading · Esc to stop", &sink.cancel, || agent.reload(args, sink))
        .map_err(|error| format!("{message}\n{error}"))?;
    agent.settle_mcp(sink)?;
    let mut message = message;
    // Whether it works is the next thing to know.
    if let Some(name) = added {
        // The shell's sign-in hint is replaced by what this server actually answered.
        if let Some(at) = message.find("\nIf it requires sign-in:") {
            message.truncate(at);
        }
        // A few seconds covers a server that fails or answers at once; a slower one is left to start.
        let since = std::time::Instant::now();
        let server = loop {
            let server = agent.mcp_view().0.into_iter().find(|server| server.name == name);
            if server.as_ref().is_none_or(|server| server.state != "starting") || since.elapsed().as_secs() >= 3 {
                break server;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            agent.settle_mcp(sink)?;
        };
        if let Some(server) = server {
            if server.state == "starting" {
                message.push_str(&format!("\n{name} is still starting. /mcp shows its state."));
            } else if let Some(error) = server.error {
                message.push_str(&format!("\n{name}: {error}"));
            } else if server.state == "needs sign-in" {
                message.push_str(&format!("\n{name} needs sign-in. Run /mcp login {name}."));
            }
        }
    }
    emit_notice(fullscreen, message);
    Ok(())
}

/// Skills that were found but could not be loaded, named with the reason.
fn skill_failures(agent: &Agent) -> Option<String> {
    let skills = &agent.prompt_resources.skills;
    let loaded = skills.metadata();
    let failed: Vec<String> = skills
        .diagnostics()
        .iter()
        .filter(|d| d.collision.is_none() && !loaded.iter().any(|skill| skill["filePath"] == d.path.to_string_lossy().as_ref()))
        .map(|d| {
            let path = if d.path.file_name().is_some_and(|n| n == "SKILL.md") { d.path.parent() } else { Some(d.path.as_path()) };
            let name = path.and_then(std::path::Path::file_stem).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let reason = match d.message.split_once(" at line ") {
                Some((head, at)) if head.contains("Nested mappings") => {
                    format!("a value containing \":\" needs quotes, line {}", at.split(',').next().unwrap_or(at))
                }
                _ => d.message.clone(),
            };
            format!("{} ({})", printable(&name), printable(&reason))
        })
        .collect();
    match failed.len() {
        0 => None,
        n => Some(format!(
            "{n} skill{} did not load: {}. Press Ctrl+R, then 6, for details.",
            if n == 1 { "" } else { "s" },
            failed.join(", ")
        )),
    }
}

const RELOADED: &str = "Reloaded keybindings, extensions, skills, prompts, themes, and context files";

/// The reload notice, preceded by any `-e` path that has since disappeared and,
/// like Pi, any models.json error (so a broken file is never reported as reloaded).
fn reload_notice(agent: &Agent) -> String {
    let models_error = crate::resources::agent_dir()
        .and_then(|dir| crate::resources::config(&dir, "models.json"))
        .err()
        .map(|error| format!("models.json error: {error}\n"));
    let keys_error: Vec<String> = match crate::resources::agent_dir().and_then(|dir| crate::keybinding_config::load(&dir)) {
        Ok(keys) => crate::keybindings::problems(&keys),
        Err(error) => vec![format!("keybindings.json error (using defaults): {error}")],
    };
    let project = agent.settings.shell.cwd.join(".pi");
    let settings_errors = [crate::resources::agent_dir().ok(), agent.prompt_resources.project_files_trusted.then_some(project)]
        .into_iter()
        .flatten()
        .filter_map(|dir| crate::resources::config(&dir, "settings.json").err())
        .map(|error| printable(&format!("settings.json error (kept the previous settings): {error}")) + "\nFix it and run /reload again.\n");
    #[cfg(any(unix, windows))]
    let value_problems = settings::file_problems(&agent.settings.shell.cwd, agent.prompt_resources.project_files_trusted);
    #[cfg(not(any(unix, windows)))]
    let value_problems: Vec<String> = Vec::new();
    let project_dir = agent.prompt_resources.project_files_trusted.then(|| agent.settings.shell.cwd.join(".pi"));
    let theme = crate::resources::agent_dir()
        .ok()
        .and_then(|dir| theme_warning(&dir, project_dir.as_deref(), &agent.settings.theme_files));
    // The session keeps its permission mode over a reload, so say when the file now says otherwise.
    let mode = crate::resources::Resources::load(&agent.settings.shell.cwd, Some(agent.prompt_resources.trusted))
        .ok()
        .and_then(|resources| permission_mode_note(resources.setting("permissionMode"), agent.permissions.mode));
    agent
        .missing_extensions
        .iter()
        .map(|path| format!("Extension path does not exist: {}\n", printable(&path.to_string_lossy())))
        .chain(keys_error.iter().map(|line| printable(line) + "\n"))
        .chain(settings_errors)
        .chain(value_problems.into_iter().chain(theme).chain(mode).chain(agent.prompt_resources.coordinators.warnings()).map(|text| printable(&text) + "\n"))
        .chain(crate::mcp_config_errors(agent).map(|text| printable(&text) + "\n"))
        .chain(models_error)
        .chain(agent.prompt_resources.hooks.warnings.iter().map(|warning| printable(&format!("hooks: {warning}")) + "\n"))
        .chain(skill_failures(agent).map(|text| format!("{text}\n")))
        .chain([RELOADED.to_owned()])
        .collect()
}

fn permission_mode_note(saved: &json::JsonValue, session: crate::permissions::PermissionMode) -> Option<String> {
    use crate::permissions::PermissionMode;
    if saved.is_null() {
        return None;
    }
    let session_name = session.as_str();
    match saved.as_str().and_then(PermissionMode::parse) {
        Some(mode) if mode == session => None,
        Some(mode) => Some(format!(
            "settings.json: \"permissionMode\" is {0}, but this session stays on {session_name}. Type /permissions {0} to change it.",
            mode.as_str()
        )),
        None => Some(format!(
            "settings.json: \"permissionMode\" must be unrestricted, ask, auto or read-only; this session stays on {session_name}."
        )),
    }
}

/// The `theme` that wins, when no theme has that name. `project` is a trusted `.pi` folder.
fn theme_warning(
    dir: &std::path::Path,
    project: Option<&std::path::Path>,
    theme_files: &crate::export::ThemeFiles,
) -> Option<String> {
    let read = |dir| crate::resources::config(dir, "settings.json").ok();
    let theirs = project.and_then(read).filter(|doc| !doc["theme"].is_null());
    let (file, fix, doc) = match theirs {
        Some(doc) => (".pi/settings.json", "Fix \"theme\" in that file.", doc),
        None => ("settings.json", "Type /theme to pick one.", read(dir)?),
    };
    let theme = doc["theme"].as_str()?;
    let custom = |name: &str| theme_files.contains_key(name) || dir.join("themes").join(format!("{name}.json")).is_file();
    (!theme_known(theme, custom)).then(|| {
        format!("{file} warning: unknown theme \"{}\" (falling back to default). {fix}", printable(theme))
    })
}

fn builtin_help(line: &str, agent: &Agent) -> bool {
    matches!(line.trim(), "/help" | "/?") && agent.extension_commands().resolve(line.trim()).is_none()
}

fn command(
    line: &str,
    agent: &mut Agent,
    startup_args: &Args,
    decisions: &mut TrustDecisions,
    fullscreen: bool,
    sink: &Events,
) -> Result<bool, Error> {
    let mut scoped;
    let args = if let Some(&decision) = decisions.get(&agent.settings.shell.cwd) {
        scoped = startup_args.clone();
        scoped.project_trust_override = Some(decision);
        &scoped
    } else {
        startup_args
    };
    let line = line.trim();
    if let Some(question) = line.strip_prefix("? ").map(str::trim).filter(|q| !q.is_empty()) {
        let ctx = agent.aside_runtime_context(None);
        agent.aside.ask_async(ctx, question.to_owned());
        return Ok(true);
    }
    let (name, arg) = line.split_once(' ').unwrap_or((line, ""));
    match name {
        #[cfg(any(unix, windows))]
        "/llama"
            if agent.prompt_resources.providers.llama
                && agent.extension_commands().resolve(line).is_none() =>
        {
            llama::run(fullscreen)?
        }
        "/context" if arg.is_empty() && agent.extension_commands().resolve(line).is_none() => {
            emit_notice(fullscreen, context_line(agent));
        }
        "/mcp"
            if matches!(arg.split_whitespace().next(), Some("add" | "remove"))
                && agent.mcp_status().is_some()
                && agent.extension_commands().resolve(line).is_none() =>
        {
            mcp_edit(agent, args, arg, fullscreen, sink)?;
        }
        "/mcp"
            if arg.is_empty()
                && agent.mcp_status().is_some()
                && agent.extension_commands().resolve(line).is_none() =>
        {
            match agent.mcp_command("", sink)? {
                Some(("remove", edit)) => mcp_edit(agent, args, &edit, fullscreen, sink)?,
                Some((_, said)) if !said.is_empty() => emit_notice(fullscreen, said),
                _ => {}
            }
        }
        #[cfg(any(unix, windows))]
        // FreePi takes text reports at its own endpoint, as free-pi-cli does.
        "/bug" if freepi::active(agent) => {
            if crate::resources::offline(args.offline) {
                return Err("Sending a bug report requires online mode.".into());
            }
            let model = agent.connection.as_ref().map(|c| c.model.as_str());
            emit_notice(fullscreen, crate::freepi::commands::bug_report(arg, model)?);
        }
        #[cfg(any(unix, windows))]
        "/bug" => bug::run(agent, arg, args.offline)?,
        #[cfg(any(unix, windows))]
        "/remote" | "/hive" => freepi::room_command(agent, name, arg, args.offline, fullscreen)?,
        #[cfg(any(unix, windows))]
        "/dream" if crate::freepi::dream::available(agent) => {
            let output = crate::freepi::dream::command(agent, args, arg, sink)?;
            emit_notice(fullscreen, strip_ansi_and_controls(&output, true));
        }
        #[cfg(any(unix, windows))]
        "/d" if freepi::active(agent) && arg.trim().is_empty() => crate::freepi::recap::dismiss(),
        #[cfg(any(unix, windows))]
        "/connect" | "/disconnect" if freepi::byo_enabled() => {
            if name == "/connect" {
                if !arg.trim().is_empty() {
                    return Err("Use /connect alone, then paste your key in the masked field.".into());
                }
                auth::byo_connect(agent)?;
            } else {
                auth::byo_disconnect(agent, arg.trim())?;
            }
            agent.update_footer_providers()?;
        }
        // Where they do not apply they are still not messages for the model, unless a
        // template or extension took the name.
        #[cfg(any(unix, windows))]
        "/d" | "/connect" | "/disconnect"
            if agent.extension_commands().resolve(line).is_none()
                && !agent.commands().iter().any(|c| c["name"] == name[1..]) =>
        {
            let said = match name {
                "/d" if freepi::active(agent) => "Use /d on its own.",
                "/d" => "This needs FreePi. Run /free on.",
                _ => "Add or remove keys with /provider.",
            };
            emit_notice(fullscreen, said);
        }
        "/jobs" => emit_notice(fullscreen, crate::freepi::jobs::command(arg)?),
        "/agents" if arg.is_empty() => {
            let registry = crate::harness::HarnessRegistry::load(
                &agent.settings.shell.cwd, &crate::resources::agent_dir()?, agent.prompt_resources.project_files_trusted,
            );
            emit_notice(fullscreen, format!(
                "{}\nLooking for agents working now? Run /tasks.",
                strip_ansi_and_controls(&crate::freepi::external::list(&registry), true),
            ));
        }
        #[cfg(any(unix, windows))]
        "/undo" | "/secret-shield" | "/spend-bonus-credits" => {
            if name != "/undo" && !freepi::active(agent) {
                return Err("This needs FreePi. Run /free on.".into());
            }
            let output = match name {
                "/undo" => freepi::undo(agent, arg)?,
                "/secret-shield" => freepi::shield_command(arg)?,
                _ => crate::freepi::spending::command(arg)?,
            };
            // A finished undo is saved in the conversation, which is drawn again after its dialog.
            let drawn = fullscreen
                && agent.session.as_ref().and_then(|s| s.transcript.last()).is_some_and(|entry| {
                    entry["customType"] == "undo" && entry["details"]["said"] == output.as_str()
                });
            if !output.is_empty() && !drawn { emit_notice(fullscreen, output); }
        }
        "/drive" => {
            if !agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider)) {
                return Err("This needs FreePi. Run /free on.".into());
            }
            if args.offline { return Err("Agent Drive requires an online session.".into()); }
            let output = crate::freepi::drive::command(arg, &agent.settings.shell.cwd, &crate::freepi::base_url(),
                &crate::freepi::tools::active_jwt()?, &sink.cancel)?;
            emit_notice(fullscreen, strip_ansi_and_controls(&output, true));
        }
        "/preview" => {
            let paths = crate::workflows::split_shell_words(arg);
            let output = crate::media::command(&agent.settings.shell.cwd, paths,
                transcript::Images::for_agent(agent), fullscreen, terminal_width())?;
            emit_notice(fullscreen, output);
        }
        "/buy-credits"
        | "/dashboard"
        | "/tos"
        | "/privacy-policy"
        | "/close-other-session"
        | "/invite"
        | "/referrals"
        | "/redeem"
        | "/gift"
        | "/whats-new"
        | "/update"
        | "/tools" => {
            let bare = name.strip_prefix('/').unwrap_or(name);
            let free = agent.connection.as_ref()
                .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));
            if !free && !matches!(bare, "update" | "tos" | "privacy-policy") {
                emit_notice(fullscreen, "This needs FreePi. Run /free on.");
            } else if let Some(output) = crate::freepi::commands::handle_for_mode(bare, arg, free)? {
                emit_notice(fullscreen, output);
            }
        }
        "/copy-code" => copy_code(agent, arg.trim(), fullscreen)?,
        "/changelog" if arg.trim().is_empty() => emit_notice(fullscreen, changelog::show()),
        "/trust" if arg.trim().is_empty() => {
            let current = agent.prompt_resources.trusted;
            if let Some(trusted) =
                crate::session_picker::select_trust(&agent.settings.shell.cwd, Some(current), agent.args.use_theme.as_deref())?
            {
                decisions.insert(agent.settings.shell.cwd.clone(), current);
                emit_notice(fullscreen, freepi::trust_saved(agent, trusted));
            }
        }
        "/share" if arg.trim().is_empty() => share::run(agent, args.use_theme.as_deref(), fullscreen)?,
        "/export" => {
            let path = path_argument("/export", arg)?;
            let exported = if let Some(path) = path.filter(|p| p.ends_with(".jsonl")) {
                crate::export::jsonl(agent.session.as_ref().ok_or("Missing session")?, path)
            } else {
                agent.export_html(path, args.use_theme.as_deref())
            };
            // OS errors ("No such file or directory") don't say which path failed.
            let file = exported.map_err(|e| match path {
                Some(path) => export_failure(path, &e.to_string()),
                None => format!("Could not export: {e}"),
            })?;
            // Alone on its line with no period, so it copies whole.
            let file = std::path::absolute(&file).unwrap_or(file);
            emit_notice(
                fullscreen,
                format!("Session exported to:\n{}", printable(&file.to_string_lossy())),
            );
        }
        #[cfg(any(unix, windows))]
        "/import" if arg.trim().is_empty() || crate::freepi::import::Source::parse(arg.trim()).is_some() => {
            use crate::freepi::import::{self, Source};
            if args.no_session || agent.session.as_ref().is_some_and(|s| s.path.as_os_str().is_empty()) {
                return Err("History import needs session storage. Start Typo without --no-session.".into());
            }
            let source = if let Some(source) = Source::parse(arg.trim()) {
                source
            } else {
                let sources = [Source::Claude, Source::Codex, Source::OpenCode];
                let labels = sources.map(Source::label);
                let Some(choice) = crate::session_picker::select_dialog("Import project history", &labels)?
                    else { return Ok(true) };
                let Some(source) = sources.into_iter().find(|s| s.label() == choice) else { return Ok(true) };
                source
            };
            let cwd = agent.settings.shell.cwd.clone();
            let home = crate::path_input::home_dir().ok_or("Could not find the home directory.")?;
            let histories = import::list(source, &cwd, &home)?;
            if histories.is_empty() {
                emit_notice(fullscreen, format!("No {} histories found for this project.", source.label()));
                return Ok(true);
            }
            let labels: Vec<_> = histories.iter().enumerate().map(|(i, history)| {
                history_label(i + 1, history)
            }).collect();
            let options: Vec<_> = labels.iter().map(String::as_str).collect();
            let title = format!("Import a {} history into a new session · newest first", source.label());
            let Some(choice) = crate::session_picker::select_dialog(&title, &options)?
                else { return Ok(true) };
            let Some(index) = labels.iter().position(|s| *s == choice) else { return Ok(true) };
            if agent.session_event_result(Agent::before_switch(None), sink)?["cancel"] == true {
                emit_notice(fullscreen, "Import cancelled.");
                return Ok(true);
            }
            let directory = Session::directory(args, &cwd.to_string_lossy())?;
            let (session, left_out) = import::import(&histories[index], &cwd, &directory)?;
            if let Some((imported, _)) = reopen(startup_args, session, decisions)? {
                let stopped = replace_shown(agent, imported, "resume", sink)?;
                if !fullscreen { show_document(agent); }
                let older = match left_out {
                    0 => String::new(),
                    n => format!(" The {n} oldest did not fit and were left out."),
                };
                emit_notice(fullscreen, and_agents_stopped(format!("Imported {} messages into a new Typo session.{older}", source.label()), stopped));
            }
        }
        "/import" => {
            let input = path_argument("/import", arg)?
                .ok_or("Usage: /import <path.jsonl>")?;
            // Check the file before asking to replace the session with it.
            let resolved = crate::export::resolve(input)?;
            if !resolved.exists() {
                return Err(format!("Cannot import {}: no such file", printable(input)).into());
            }
            if !is_session_file(&resolved) {
                return Err(format!("Cannot import {}: not a session file.", printable(input)).into());
            }
            let message = format!("Replace current session with {input}?");
            #[cfg(any(unix, windows))]
            let confirmed = crate::session_picker::select_dialog_with_message(
                "Import session",
                Some(&message),
                &["Yes", "No"],
                None,
                false,
            )?
            .as_deref()
                == Some("Yes");
            #[cfg(not(any(unix, windows)))]
            let confirmed = crate::session_picker::confirm(&message)?;
            if !confirmed {
                emit_notice(fullscreen, "Import cancelled.");
                return Ok(true);
            }
            let cwd = std::env::current_dir()?;
            let directory = match agent.session.as_ref().and_then(|s| s.path.parent()) {
                Some(parent) if parent.as_os_str().is_empty() => cwd.clone(),
                Some(parent) => parent.to_owned(),
                None => Session::directory(args, &cwd.to_string_lossy())?,
            };
            let Some(session) = Session::import(
                &resolved,
                &directory,
                |target| {
                    Ok(
                        agent.session_event_result(Agent::before_switch(Some(target)), sink)?["cancel"]
                            != true,
                    )
                },
            )
            .map_err(|e| format!("Cannot import {}: {e}", printable(input)))?
            else {
                emit_notice(fullscreen, "Import cancelled.");
                return Ok(true);
            };
            let Some((imported, _)) = reopen(startup_args, session, decisions)? else {
                emit_notice(fullscreen, "Import cancelled.");
                return Ok(true);
            };
            let stopped = replace_shown(agent, imported, "resume", sink)?;
            keep_mode(agent, fullscreen);
            if !fullscreen {
                show_document(agent);
            }
            emit_notice(
                fullscreen,
                and_agents_stopped(format!("Session imported from: {}", printable(input)), stopped),
            );
        }
        #[cfg(any(unix, windows))]
        "/tree" if arg.is_empty() => tree::run(agent, sink, false)?,
        #[cfg(any(unix, windows))]
        "/panel" | "/tasks" | "/subagents" | "/peers" | "/shells" | "/usage" if let Some(target) = panel::parse(line) => match target {
            Ok((section, filter)) if agent.settle_mcp(sink).is_ok() => panel::idle(agent, sink, section, filter, |agent, line| {
                if let Some(args) = crate::mcp::command_arguments(line) {
                    return match agent.mcp_command(args, sink)? {
                        Some(("error", text)) => Err(text.into()),
                        said => Ok(said.map(|(_, text)| text).unwrap_or_default()),
                    };
                }
                command(line, agent, startup_args, decisions, true, sink)?;
                Ok(PENDING_NOTICES.with(|q| std::mem::take(&mut *q.borrow_mut())).join("\n").trim().to_owned())
            })?,
            Ok(_) => return Err("MCP changes could not be applied. Run /reload.".into()),
            Err(usage) => emit_notice(fullscreen, crate::canvas::warning(usage)),
        },
        #[cfg(any(unix, windows))]
        "/peers" => {
            let _ = tasks::peers_command(agent, arg, fullscreen)?;
        }
        #[cfg(any(unix, windows))]
        "/shells" => {
            shells::run(agent, arg, fullscreen)?;
        }
        "/fast" => {
            fast_command(agent, arg, fullscreen, sink)?;
        }
        "/freehand" => {
            let trimmed = arg.trim().to_ascii_lowercase();
            let msg = match trimmed.as_str() {
                "" | "toggle" => {
                    let next = !agent.freehand.enabled;
                    agent.set_freehand(next)
                }
                "on" | "enable" | "true" | "1" => agent.set_freehand(true),
                "off" | "disable" | "false" | "0" => agent.set_freehand(false),
                "status" => agent.freehand.status_summary(),
                _ => "Usage: /freehand [on|off|status] (omit argument to toggle)".to_owned(),
            };
            emit_notice(fullscreen, printable(&msg));
        }
        "/codemode" => {
            let msg = match crate::resources::agent_dir() {
                Ok(dir) => crate::codemode::library::command(
                    &crate::workflows::split_shell_words(arg), &dir, &agent.settings.shell.cwd, agent.prompt_resources.trusted,
                ),
                Err(error) => error.to_string(),
            };
            emit_notice(fullscreen, printable(&msg));
        }
        "/workflow" | "/wf" => {
            // `run` and `resume` come here only where there is no live message box.
            let msg = workflow_command(agent, arg, sink);
            emit_notice(fullscreen, printable(&msg));
        }
        "/extensions" if arg.trim().is_empty() => {
            emit_notice(fullscreen, crate::extension_command::session_list(agent)?);
        }
        "/hooks" if arg.trim().is_empty() => {
            let hooks = &agent.prompt_resources.hooks;
            let lines = hooks.describe();
            let text = if lines.is_empty() {
                "No hooks configured. Add a `hooks` section to settings.json; see `typo guide hooks`.".to_owned()
            } else {
                format!("{} hook{}:\n{}", lines.len(), if lines.len() == 1 { "" } else { "s" }, lines.iter().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n"))
            };
            // Clean the config-derived text first, then colour the warnings:
            // `printable` would strip the ESC of the colour code and leave
            // `[38;2;…m` showing.
            let mut text = printable(&text);
            for warning in &hooks.warnings {
                text.push_str(&format!("\n{}", crate::canvas::warning(&printable(&format!("  ! {warning}")))));
            }
            if !agent.prompt_resources.trusted {
                text.push_str("\nThis folder is not trusted, so hooks of its own are not loaded. /trust changes that.");
            }
            emit_notice(fullscreen, text);
        }
        "/agent" | "/mode" => {
            agent_command(agent, arg, args, fullscreen, sink)?;
        }
        "/coordinator" => {
            #[cfg(any(unix, windows))]
            coordinator::run(agent, fullscreen, arg, sink)?;
            #[cfg(not(any(unix, windows)))]
            {
                let _ = (arg, sink);
                emit_notice(
                    fullscreen,
                    crate::canvas::muted("Coordinator interactive UI is unavailable on this platform."),
                );
            }
        }
        "/aside" => {
            aside_command(agent, arg, fullscreen)?;
        }
        "/doc" | "/document" => {
            doc_command(agent, arg, fullscreen)?;
        }
        "/feedback" => {
            #[cfg(any(unix, windows))]
            feedback::run(agent, fullscreen, arg, sink)?;
            #[cfg(not(any(unix, windows)))]
            {
                let _ = (arg, sink);
                emit_notice(
                    fullscreen,
                    crate::canvas::muted("Interactive /feedback triage is unavailable on this platform."),
                );
            }
        }
        #[cfg(feature = "self-build")]
        "/self-build" => {
            self_build_command(agent, arg, fullscreen)?;
        }
        "/card" => {
            if !crate::crew::show_next()? {
                emit_notice(fullscreen, "The card needs a larger window, about 80 by 24.");
            }
        }
        "/tutorial" => {
            let trimmed = arg.trim();
            if matches!(
                trimmed.to_ascii_lowercase().as_str(),
                "off" | "exit" | "stop" | "quit" | "default"
            ) {
                agent_command(agent, "off", args, fullscreen, sink)?;
            } else if agent.connection.is_none() {
                // The coach is a model: without one the switch would only look like nothing happened.
                let step = if has_models(agent) { "/model to choose one" } else { "/login to connect one" };
                emit_notice(fullscreen, format!("The tour needs a model. Type {step}, then /tutorial."));
            } else {
                agent_command(agent, "tutorial", args, fullscreen, sink)?;
                {
                    let kickoff = if trimmed.is_empty() {
                        "Start the Typo interactive tutorial and show me the track menu."
                            .to_owned()
                    } else {
                        format!(
                            "Start the Typo interactive tutorial focused on: {trimmed}"
                        )
                    };
                    agent.pending_goal_prompt = Some(kickoff);
                }
            }
        }
        "/journal" => {
            if let Err(error) = journal_command(agent, arg, fullscreen, &sink.cancel) {
                if !sink.cancel.aborted() {
                    return Err(error);
                }
                emit_notice(fullscreen, "Journal stopped. Nothing was saved.");
            }
        }
        "/sound" => {
            sound_command(agent, arg, fullscreen)?;
        }
        "/reload-app" | "/hot-reload" | "/reexec" if arg.trim().is_empty() => {
            // The path from startup: on Linux a replaced executable reads back as `... (deleted)`.
            let current_exe = match agent.binary_fingerprint.as_ref() {
                Some(fingerprint) => fingerprint.path.clone(),
                None => std::env::current_exe()?,
            };
            crate::hot_reload::verify_binary(&current_exe).map_err(|e| -> Error { e.into() })?;
            agent.pending_hot_reload = Some(crate::hot_reload::HotReloadRequest {
                reason: "Manual /reload-app".to_owned(),
                continue_prompt: None,
                binary_path: Some(current_exe),
            });
        }
        "/resume" if arg.is_empty() => {
            if let Some(path) = crate::session_picker::select(args, Some(agent))? {
                let path = std::path::absolute(path)?;
                if agent.session_event_result(Agent::before_switch(Some(&path)), sink)?["cancel"]
                    == true
                {
                    emit_notice(fullscreen, "Resume cancelled");
                    return Ok(true);
                }
                let Some((resumed, directory)) =
                    reopen(startup_args, Session::load(path)?, decisions)?
                else {
                    emit_notice(fullscreen, "Resume cancelled");
                    return Ok(true);
                };
                let before = continues_with(agent);
                let stopped = replace_shown(agent, resumed, "resume", sink)?;
                if !fullscreen {
                    show_document(agent);
                }
                let said = match directory {
                    SessionDirectory::Stored => "Resumed session",
                    SessionDirectory::Fallback => "Resumed session in current cwd",
                };
                emit_notice(fullscreen, and_agents_stopped(and_what_changed(said, before, continues_with(agent)), stopped));
                keep_mode(agent, fullscreen);
            }
        }
        "/thinking" => {
            let model = agent
                .connection
                .as_ref()
                .map_or(&Value::Null, |c| &c.descriptor);
            let levels = crate::thinking::available(model);
            let arg = arg.trim();
            let selection = if arg.is_empty() {
                let resources = crate::resources::Resources::load(
                    &std::env::current_dir()?,
                    Some(agent.prompt_resources.trusted),
                )?;
                let default = resources
                    .setting("defaultThinkingLevel")
                    .as_str()
                    .unwrap_or("medium");
                let labels = levels
                    .iter()
                    .map(|&level| {
                        let check = if level == agent.thinking() {
                            "✓ "
                        } else {
                            "  "
                        };
                        let badge = if level == default { " · default" } else { "" };
                        format!(
                            "{check}{level:<7}  {}{badge}",
                            crate::thinking::description(level)
                        )
                    })
                    .collect::<Vec<_>>();
                let current = levels.iter().position(|&level| level == agent.thinking());
                let selected = crate::session_picker::select_thinking(&labels, current)?;
                selected.map(|(i, persist)| (levels[i], persist))
            } else {
                let level = levels
                    .iter()
                    .copied()
                    .find(|s| s.eq_ignore_ascii_case(arg))
                    .ok_or_else(|| {
                        format!(
                            "Unknown thinking level \"{arg}\". Available levels: {}.",
                            levels.join(", ")
                        )
                    })?;
                Some((level, false))
            };
            if let Some((level, persist)) = selection {
                select_thinking_level(agent, level, sink)?;
                remember_thinking(agent)?;
                if persist {
                    let settings = crate::resources::update_global_settings(|s| {
                        s["defaultThinkingLevel"] = level.into();
                        Ok(())
                    })?;
                    agent
                        .extension_commands()
                        .settings_changed(settings, &[&["defaultThinkingLevel"]])?;
                    emit_notice(fullscreen, format!("Default thinking level: {level}"));
                } else {
                    emit_notice(fullscreen, format!("Thinking level: {level}"));
                }
            }
        }
        #[cfg(any(unix, windows))]
        "/scoped-models" | "/favorites" | "/favourites" if arg.trim().is_empty() => {
            scoped_models::show(agent)?;
            agent.update_footer_providers()?;
        }
        #[cfg(any(unix, windows))]
        "/settings" if arg.trim().is_empty() => settings::show(agent, sink)?,
        #[cfg(any(unix, windows))]
        "/theme" => {
            if let Some(theme) = settings::theme_command(agent, sink, arg)? {
                // Unpainted: a colour baked in here would outlive the theme.
                emit_notice(fullscreen, format!("Theme: {theme}."));
            }
        }
        #[cfg(any(unix, windows))]
        "/provider" | "/setup" => {
            let _ = provider_setup::run(agent, args, arg, sink)?;
        }
        "/help" | "/?" if builtin_help(line, agent) => {
            // Marked, so the full-screen view can lay it out again when the width changes.
            let mark = if fullscreen { HELP_MARK } else { "" };
            emit_notice(fullscreen, format!("{mark}{}", slash_help_text()));
        }
        #[cfg(any(unix, windows))]
        "/login" => {
            crate::freepi::dream::stop();
            crate::freepi::video_notify::stop();
            crate::freepi::video_models::clear();
            crate::freepi::rooms::stop();
            crate::freepi::private::clear_proof();
            crate::freepi::recap::shutdown(false);
            auth::login(agent, args, arg, sink)?;
            agent.sync_provider_tools()?;
            agent.update_footer_providers()?;
        }
        #[cfg(any(unix, windows))]
        "/logout" if arg.trim().is_empty() => {
            crate::freepi::dream::stop();
            crate::freepi::video_notify::stop();
            crate::freepi::rooms::stop();
            crate::freepi::recap::shutdown(false);
            crate::freepi::video_models::clear();
            crate::freepi::private::clear_proof();
            crate::freepi::shield::clear_all();
            crate::media_file::clear_pastes();
            crate::media::clear();
            auth::logout(agent)?;
            agent.sync_provider_tools()?;
            agent.update_footer_providers()?;
        }
        "/model" => select_model(agent, args, fullscreen, arg, sink)?,
        "/timp" => emit_notice(fullscreen, crate::timp_command::render_tui_timp(arg)),
        "/wallet" if crate::timp::enabled() => emit_notice(fullscreen, crate::timp_command::render_tui_timp(arg)),
        "/proof" if agent.connection.as_ref().is_some_and(|c| c.provider == crate::freepi::PRIVATE_PROVIDER_ID) => {
            emit_notice(fullscreen, crate::freepi::private::proof(&agent.selected()?.model));
        }
        "/proof" if crate::timp::enabled() => emit_notice(fullscreen, crate::timp_command::render_tui_proof()),
        "/keeper" if crate::timp::enabled() => emit_notice(fullscreen, crate::timp_command::render_tui_keeper()),
        "/free" => toggle_free_mode(agent, args, fullscreen, arg, sink)?,
        "/todo" | "/todos" => {
            let trimmed = arg.trim();
            if trimmed.eq_ignore_ascii_case("clear") {
                let (summary, snapshot) = {
                    let mut list = agent.todos.lock().unwrap();
                    let (summary, _) = list.execute(&json::object! { action: "clear" })?;
                    (summary, list.to_json())
                };
                if let Some(session) = agent.session.as_mut() {
                    let _ = session.append_custom(crate::tasks_loop::TODO_CUSTOM_TYPE, snapshot);
                }
                emit_notice(fullscreen, summary);
            } else if let Some(title) = trimmed.strip_prefix("add ").map(str::trim).filter(|s| !s.is_empty()) {
                let (summary, snapshot) = {
                    let mut list = agent.todos.lock().unwrap();
                    list.execute(&json::object! { action: "add", title: title })?;
                    // The panel above the editor already lists every item; say only
                    // what was added (the full list stays one `/todo` away).
                    let added = list.items.last().map(|i| format!("Added [{}] {}", i.id, i.title));
                    (added.unwrap_or_default(), list.to_json())
                };
                if let Some(session) = agent.session.as_mut() {
                    let _ = session.append_custom(crate::tasks_loop::TODO_CUSTOM_TYPE, snapshot);
                }
                emit_notice(fullscreen, printable(&summary));
            } else {
                let list = agent.todos.lock().unwrap();
                let mut summary = list.format_summary();
                if list.items.is_empty() {
                    summary.push_str(" Add one with /todo add <title>.");
                }
                drop(list);
                emit_notice(fullscreen, summary);
            }
        }
        "/goal" => {
            let trimmed = arg.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("status") {
                // Lock order everywhere: todos, then goal (the editor draws both).
                let todos = agent.todos.lock().unwrap();
                let g = agent.goal.lock().unwrap();
                let msg = match g.as_ref() {
                    Some(state) => format!(
                        "Active goal: {}\nContinuations used: {}/{}\n{}",
                        state.objective,
                        state.continuations_used,
                        state.max_continuations,
                        todos.format_summary()
                    ),
                    None => crate::tasks_loop::NO_GOAL.to_owned(),
                };
                emit_notice(fullscreen, msg);
            } else if crate::tasks_loop::is_goal_clear(trimmed) {
                let had = crate::tasks_loop::cancel_goal(&agent.todos, &agent.goal);
                agent.save_cancelled_goal()?;
                emit_notice(fullscreen, if had { "Goal cleared. Its task list is removed." } else { crate::tasks_loop::NO_GOAL });
            } else {
                let mut max_cont = crate::tasks_loop::DEFAULT_GOAL_MAX_CONTINUATIONS;
                let mut objective = trimmed;
                if let Some(rest) = trimmed.strip_prefix("--max") {
                    // `--max N` with no objective, or a bad N, is a usage error,
                    // not an objective of "--max 3" that starts spending turns.
                    let mut parts = rest.trim_start().splitn(2, char::is_whitespace);
                    let n = parts.next().and_then(|n| n.parse::<usize>().ok());
                    match (n, parts.next().map(str::trim)) {
                        (Some(n), Some(obj)) if n > 0 => {
                            max_cont = n;
                            objective = obj;
                        }
                        _ => objective = "",
                    }
                }
                if objective.is_empty() {
                    return Err("Usage: /goal [--max N] <objective> | /goal status | /goal clear".into());
                }
                let state = crate::tasks_loop::GoalState::new(objective.to_owned(), max_cont);
                let prompt = state.initial_prompt();
                if agent.goal.lock().unwrap().is_none() {
                    agent.todos.lock().unwrap().remember_before_goal();
                }
                if let Some(old) = agent.goal.lock().unwrap().replace(state) {
                    emit_notice(
                        fullscreen,
                        format!(
                            "Replaced the previous goal: {}",
                            crate::session_picker::clipped_ellipsis(old.objective.trim(), 60)
                        ),
                    );
                }
                agent.pending_goal_prompt = Some(prompt);
                emit_notice(
                    fullscreen,
                    format!("Goal mode started · up to {max_cont} follow-up turns · /goal clear ends it"),
                );
            }
        }
        "/loop" => {
            let trimmed = arg.trim();
            let now_ms = crate::session::millis();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("list") {
                let text = agent.crons.lock().unwrap().format_list(now_ms);
                emit_notice(fullscreen, text);
            } else if matches!(trimmed, "delete" | "stop" | "remove" | "pause" | "resume") {
                emit_notice(fullscreen, crate::tasks_loop::LOOP_WHICH);
            } else if let Some(target) = trimmed
                .strip_prefix("delete ")
                .or_else(|| trimmed.strip_prefix("stop "))
                .or_else(|| trimmed.strip_prefix("remove "))
            {
                let removed = agent.crons.lock().unwrap().delete(&crate::tasks_loop::loop_id(target))?;
                emit_notice(fullscreen, format!("Deleted {removed} loop job(s)."));
            } else if let Some(id) = trimmed.strip_prefix("pause ") {
                let job = agent
                    .crons
                    .lock()
                    .unwrap()
                    .update(&crate::tasks_loop::loop_id(id), None, None, Some(false), None, now_ms)?;
                emit_notice(fullscreen, crate::automation::said_of("Paused", &panel::schedule::title(&job)));
            } else if let Some(id) = trimmed.strip_prefix("resume ") {
                let job = agent
                    .crons
                    .lock()
                    .unwrap()
                    .update(&crate::tasks_loop::loop_id(id), None, None, Some(true), None, now_ms)?;
                emit_notice(fullscreen, crate::automation::said_of("Resumed", &panel::schedule::title(&job)));
            } else {
                let (schedule, prompt) = crate::tasks_loop::parse_loop_command(trimmed)?;
                let job = agent
                    .crons
                    .lock()
                    .unwrap()
                    .create(&schedule, &prompt, None, None, now_ms)?;
                emit_notice(
                    fullscreen,
                    format!(
                        "Loop {} scheduled [{}] (next {}): {}\nStop it in /panel > 4 Schedule > X.",
                        job.id,
                        job.schedule_raw,
                        crate::automation::relative(job.next_fire_ms, now_ms),
                        job.prompt
                    ),
                );
            }
        }
        "/permissions" => {
            let mut trimmed = arg.trim();
            #[cfg(any(unix, windows))]
            if trimmed.is_empty() {
                // `status` keeps the rules and the manual as text.
                let modes = panel::permissions::MODES;
                let classifier = agent.classifier_connected();
                let labels: Vec<_> = modes
                    .iter()
                    .map(|mode| {
                        let mark = if *mode == agent.permissions.mode { "✓" } else { " " };
                        format!("{mark} {:<26} {}", mode.named(), mode.about(classifier))
                    })
                    .collect();
                let current = modes.iter().position(|mode| *mode == agent.permissions.mode);
                let Some(index) = crate::session_picker::select_provider_at(
                    "What may Typo do without asking?\nThis choice lasts until you exit. /permissions save keeps it.",
                    &labels,
                    "",
                    current,
                )?
                else {
                    return Ok(true);
                };
                trimmed = modes[index].as_str();
            }
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("status") {
                emit_notice(
                    fullscreen,
                    format!(
                        "{}\n\n{}",
                        agent.permissions.format_summary(agent.classifier_connected()),
                        crate::permissions::mode_manual()
                    ),
                );
            } else if trimmed.eq_ignore_ascii_case("reload") {
                let agent_dir = crate::resources::agent_dir()?;
                let res = crate::resources::Resources::load(
                    &agent.settings.shell.cwd,
                    Some(agent.prompt_resources.trusted),
                )?;
                let mut loaded = crate::permissions::PermissionPolicy::load(
                    &agent_dir,
                    &agent.settings.shell.cwd,
                    agent.prompt_resources.trusted,
                    // A `--permission-mode` flag outranks settings, as at startup.
                    agent.args.permission_mode.as_deref().or(res.setting("permissionMode").as_str()),
                    res.setting("permissionClassifierModel").as_str(),
                    res.setting("permissionClassifierThreshold").as_f64(),
                );
                let problem = match agent.args.permission_mode {
                    Some(_) => None,
                    None => loaded
                        .ask_if_settings_unreadable(&agent_dir, &agent.settings.shell.cwd, agent.prompt_resources.trusted)
                        .map(str::to_owned),
                };
                let mut said = agent.permissions.reloaded(loaded);
                if let Some(problem) = problem {
                    said.push_str(&format!("\n{problem}"));
                }
                emit_notice(fullscreen, said);
            } else if trimmed.eq_ignore_ascii_case("save") {
                let mode = agent.permissions.mode.as_str();
                crate::resources::update_global_settings(|s| {
                    s["permissionMode"] = mode.into();
                    Ok(())
                })?;
                let mut msg = format!("Saved `{mode}` as permissionMode in settings.json; new typo runs start in it.");
                // Say so when something outranks the saved value in this folder.
                let res = crate::resources::Resources::load(
                    &agent.settings.shell.cwd,
                    Some(agent.prompt_resources.trusted),
                )?;
                if let Some(held) = agent.permissions.project_mode.filter(|held| held.stricter(agent.permissions.mode) != agent.permissions.mode) {
                    // The panel shows one clipped line, so this comes first.
                    msg = format!(
                        "Saved `{mode}`, but this project's files hold the mode at {}.\nNew typo runs in this folder start in that; in other folders they start in `{mode}`.",
                        held.named()
                    );
                } else if let Some(project) = res.setting("permissionMode").as_str().filter(|m| *m != mode) {
                    msg.push_str(&format!("\nThis project's settings set permissionMode to `{project}`, which wins here."));
                }
                if let Some(flag) = agent.args.permission_mode.as_deref().filter(|m| *m != mode) {
                    msg.push_str(&format!("\nThis run was started with --permission-mode `{flag}`."));
                }
                emit_notice(fullscreen, msg);
            } else if let Some(tool) = trimmed.strip_prefix("forget ").map(str::trim) {
                let known = agent.permissions.forget_for_session(tool);
                agent.sync_delegation_policy();
                emit_notice(
                    fullscreen,
                    if known {
                        format!("Typo asks again before it uses {}.", crate::permissions::one_grant(tool).join(" and "))
                    } else {
                        format!("{tool} was not allowed for this session.")
                    },
                );
            } else if let Some(mode) = crate::permissions::PermissionMode::parse(trimmed) {
                agent.permissions.mode = mode;
                emit_notice(
                    fullscreen,
                    mode_notice(mode),
                );
            } else {
                return Err(format!(
                    "Unknown /permissions argument `{trimmed}`. Use `status`, `reload`, `save`, `forget <tool>`, `unrestricted`, `ask`, `auto`, or `read-only`."
                )
                .into());
            }
        }
        "/copy" if arg.trim().is_empty() => {
            copy_message(agent, fullscreen)?;
        }
        "/reload" if arg.trim().is_empty() => {
            // A newer build on disk replaces the running program, keeping the session.
            #[cfg(unix)]
            if let Some(newer) =
                crate::hot_reload::newer_binary(agent.binary_fingerprint.as_ref(), true)
            {
                crate::hot_reload::verify_binary(&newer).map_err(|e| -> Error { e.into() })?;
                agent.pending_hot_reload = Some(crate::hot_reload::HotReloadRequest {
                    reason: "/reload found a new typo binary".to_owned(),
                    continue_prompt: None,
                    binary_path: Some(newer),
                });
                return Ok(true);
            }
            // Loading extensions can take up to 30 seconds.
            run_extension("Reloading · Esc to stop", &sink.cancel, || agent.reload(args, sink)).map_err(|error| -> Error {
                let error = error.to_string();
                if error.contains("Failed to load extension") {
                    let error = error.replace("\": Failed to load extension: ", "\": ");
                    let error = error.split("\nHint:").next().unwrap_or_default();
                    format!("{error}\nNothing was reloaded: the extensions from before are still running. Fix the file and run /reload again.").into()
                } else {
                    error.into()
                }
            })?;
            // Fullscreen prints the notice (including any models.json error) into the transcript, after the chat is
            // rebuilt, so it sits above the prompt and survives repaints.
            if !fullscreen {
                emit_notice(false, reload_notice(agent));
            }
        }
        "/compact" => {
            run_long_command(agent, line, sink)?;
        }
        "/fork" if arg.is_empty() => {
            let session = agent.session.as_ref().ok_or("Missing session")?;
            let messages = crate::session_message::fork_messages(&session.transcript);
            if messages.is_empty() {
                emit_notice(fullscreen, "No messages yet. Send one, then /fork can branch from it.");
            } else if let Some(index) = crate::session_picker::select_fork(&messages)? {
                if agent.session_event_result(Agent::before_fork(messages[index].0, false), sink)?["cancel"]
                    == true
                {
                    emit_notice(fullscreen, "Fork cancelled");
                    return Ok(true);
                }
                let (target, text) =
                    crate::session_message::fork_point(&session.transcript, messages[index].0)?;
                let branch = session.branch_at(target, &agent.settings.shell.cwd)?;
                let mut forked = args.clone();
                forked.provider = None;
                forked.model = None;
                forked.thinking = None;
                let before = continues_with(agent);
                let stopped = replace_shown(agent, Agent::load(&forked, Some(branch))?, "fork", sink)?;
                let mut draft = text
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .replace('\t', "    ");
                draft.retain(|c| c == '\n' || !c.is_control());
                sink.edit_draft(crate::events::EditorChange::Set(draft));
                emit_notice(fullscreen, and_agents_stopped(and_what_changed("Forked to a new session.", before, continues_with(agent)), stopped));
            }
        }
        "/clone" if arg.is_empty() => {
            let session = agent.session.as_ref().ok_or("Missing session")?;
            if let Some(id) = session.leaf_id().as_str() {
                if agent.session_event_result(Agent::before_fork(id, true), sink)?["cancel"] == true
                {
                    emit_notice(fullscreen, "Clone cancelled");
                    return Ok(true);
                }
                let branch = session.branch(Some(id), &agent.settings.shell.cwd)?;
                let mut cloned = args.clone();
                cloned.provider = None;
                cloned.model = None;
                cloned.thinking = None;
                let stopped = replace_shown(agent, Agent::load(&cloned, Some(branch))?, "fork", sink)?;
                emit_notice(fullscreen, and_agents_stopped("Cloned to a new session.", stopped));
            } else {
                emit_notice(fullscreen, "Nothing to clone yet");
            }
        }
        // `/clear` is typo's alias for `/new` (Pi has no `/clear`); an extension may override `/clear` only.
        "/new" | "/clear"
            if arg.is_empty()
                && (name == "/new" || agent.extension_commands().resolve(line).is_none()) =>
        {
            if agent.session_event_result(Agent::before_switch(None), sink)?["cancel"] == true {
                emit_notice(fullscreen, "New session cancelled");
                return Ok(true);
            }
            let mut new_args = args.clone();
            new_args.session = None;
            new_args.session_id = None;
            new_args.fork = None;
            new_args.resume = false;
            new_args.continue_session = false;
            new_args.name = None;
            if let Some(active) = &agent.session {
                new_args.no_session = active.path.as_os_str().is_empty();
                if let Some(parent) = active.path.parent() {
                    new_args.session_dir = Some(
                        std::env::current_dir()?
                            .join(parent)
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
            }
            new_args.provider = agent.connection.as_ref().map(|c| c.provider.clone());
            new_args.model = agent.connection.as_ref().map(|c| c.model.clone());
            let session = match Session::open(&new_args)? {
                Some(s) => s,
                None => Session::memory(None)?,
            };
            let stopped = replace_shown(agent, Agent::load(&new_args, Some(session))?, "new", sink)?;
            emit_notice(fullscreen, and_agents_stopped("New session started.", stopped));
        }
        "/name" | "/rename" if arg.trim().is_empty() => {
            if let Some(name) = agent.session.as_ref().and_then(Session::name) {
                emit_notice(fullscreen, format!("Session name: {}", printable(name)));
            } else {
                emit_notice(fullscreen, "Usage: /name <name>");
            }
        }
        "/name" | "/rename" => {
            let session = agent.rename_session(arg.trim())?;
            let name = session.name().unwrap_or("").to_owned();
            agent.session_event(
                json::object! {"type":"session_info_changed",name:name.as_str()},
                sink,
            )?;
            emit_notice(fullscreen, format!("Session name set: {}.", printable(&name)));
        }
        "/session" | "/status" | "/usage" if arg.is_empty() => {
            // Save what a background agent spent since the last turn, so it is counted here.
            agent.drain_cache_warms();
            if name == "/usage"
                && agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider))
            {
                // Say why credits are missing instead of silently showing only /session.
                match crate::freepi::commands::live_usage_report() {
                    Ok(Some(freepi_usage)) => emit_notice(fullscreen, freepi_usage),
                    Ok(None) => emit_notice(
                        fullscreen,
                        "FreePi credits: not signed in to FreePi (run /login to see credits). Session usage:",
                    ),
                    Err(e) => emit_notice(
                        fullscreen,
                        crate::canvas::warning(&format!(
                            "FreePi credits unavailable. {} Session usage:",
                            printable(&e.to_string())
                        )),
                    ),
                }
            }
            let session = agent.session.as_ref().ok_or("Missing session")?;
            let file = session.path.to_string_lossy();
            let stats = crate::session::stats(
                &session.header["id"],
                (!file.is_empty()).then_some(&file),
                &session.transcript,
            );
            let cost = stats["cost"].as_f64().unwrap_or(0.);
            let report = crate::usage::Report::from_entries(&session.transcript, |provider, model| {
                agent.model_cache_read_price(provider, model)
            });
            let cache_status = agent
                .cache_warmer
                .status(agent.settings.cache_warming_mode);
            let selected = agent
                .connection
                .as_ref()
                .map(|c| format!("{}/{}", c.provider, c.model));
            emit_notice(
                fullscreen,
                session_info_block(&SessionInfo {
                    stats: &stats,
                    name: session.name(),
                    cache_mode: agent.settings.cache_warming_mode,
                    cache_status: &cache_status,
                    report: &report,
                    cost,
                    selected: selected.as_deref(),
                    cost_first: name == "/usage",
                })
            );
        }
        _ if line.starts_with('!') => {
            if shell_script(line).is_none() {
                emit_notice(fullscreen, SHELL_USAGE);
                return Ok(true);
            }
            run_shell(agent, line, sink, |chunk| {
                let mut stdout = io::stdout().lock();
                let _ = write!(stdout, "{chunk}");
                let _ = stdout.flush();
            })?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(crate) fn tool_display(agent: &Agent) -> Value {
    json::object! {session:agent.session.as_ref().map(|s|s.header["id"].clone()),width:terminal_width(),expanded:agent.settings.transcript_display.lock().unwrap().expanded,theme:agent.settings.theme.as_deref(),showImages:agent.settings.show_images,imageWidthCells:agent.settings.image_width_cells,cwd:agent.settings.shell.cwd.to_string_lossy().as_ref()}
}

/// Failed replies that a retry left out of the context.
fn retried_attempts<'a>(entries: &[&'a Value]) -> std::collections::HashSet<&'a str> {
    // Recovery also leaves out a failure it then could not get past: without a later
    // reply, that error is all the user has to read.
    let last_reply = entries.iter().rposition(|e| e["message"]["role"] == "assistant");
    let failed: std::collections::HashSet<&str> = entries
        .iter()
        .take(last_reply.unwrap_or(0))
        .filter(|e| e["message"]["stopReason"] == "error")
        .filter_map(|e| e["id"].as_str())
        .collect();
    // What the user saw stays when no later attempt at the same request said anything.
    let mut kept = std::collections::HashSet::new();
    let mut last_said = None;
    for message in entries.iter().map(|e| (e["id"].as_str(), &e["message"])) {
        match (message.1["role"].as_str(), message.1["stopReason"].as_str()) {
            (Some("assistant"), Some("error" | "aborted")) => {
                if !crate::session_message::user_text(message.1).trim().is_empty() {
                    last_said = message.0;
                }
            }
            (Some("assistant"), _) => last_said = None,
            (Some(_), _) => kept.extend(last_said.take()),
            (None, _) => {}
        }
    }
    kept.extend(last_said);
    entries
        .iter()
        .filter(|e| e["type"] == "context_edit" && e["replacement"].is_null())
        .filter_map(|e| e["targetId"].as_str())
        .filter(|id| failed.contains(id) && !kept.contains(id))
        .collect()
}

fn history_text(agent: &Agent, fullscreen: bool) -> impl Iterator<Item = (bool, String)> {
    let mut entries: Vec<_> = agent
        .session
        .as_ref()
        .into_iter()
        .flat_map(Session::branch_entries)
        .collect();
    entries.reverse();
    let transcript = agent.session.as_ref().map_or(&[][..], |session| &session.transcript);
    let mut unrun = transcript::unrun_results(&entries, transcript);
    let busy = !unrun.is_empty() && agent.session_busy();
    if busy {
        for (_, result) in &mut unrun {
            result["message"]["content"][0]["text"] = "Another Typo is running this.".into();
            result["message"]["isError"] = false.into();
        }
    }
    // Backwards, so the places still to fill do not move.
    for (at, result) in unrun.iter().rev() {
        entries.insert(*at, result);
    }
    let mut calls = Vec::new();
    let mut by_id = std::collections::HashMap::new();
    let renderers = agent.extension_commands();
    if renderers.has_renderers() {
        for entry in &entries {
            let message = &entry["message"];
            if message["role"] == "assistant" {
                for part in message["content"]
                    .members()
                    .filter(|p| p["type"] == "toolCall")
                {
                    if let (Some(name), Some(id)) = (part["name"].as_str(), part["id"].as_str())
                        && renderers.renders_tool(name)
                    {
                        by_id.insert(id, calls.len());
                        calls.push(json::object!{id:id,name:name,args:part["arguments"].clone(),saved:true,partial:false});
                    }
                }
            } else if message["role"] == "toolResult"
                && let Some(id) = message["toolCallId"].as_str()
                && let Some(call) = by_id.get(id).and_then(|&index| calls.get_mut(index))
            {
                call["result"] = json::object! {content:message["content"].clone(),details:message["details"].clone()};
                call["error"] = message["isError"].clone();
            }
        }
    }
    let mut rendered = if calls.is_empty() {
        Value::Null
    } else {
        renderers.render_tools(calls, tool_display(agent))
    };
    let mut display = agent.settings.transcript_display.lock().unwrap().clone();
    display.freepi = agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));
    display.endpoint = endpoint(agent);
    let compact = !display.expanded && crate::freepi::tool_view::mode(display.freepi)
        != crate::freepi::tool_view::Mode::Full;
    let markdown = markdown::Markdown::for_agent(agent);
    let images = transcript::Images::for_agent(agent);
    let misses = if agent.settings.show_cache_miss_notices {
        agent.collect_cache_misses()
    } else {
        Default::default()
    };
    let mut summary_costs = std::collections::HashMap::new();
    if agent.settings.show_cache_miss_notices {
        for entry in crate::session_message::context_entries(entries.clone()) {
            let label = match entry["type"].as_str() {
                Some("branch_summary") if entry["summary"].as_str().is_some_and(|text| !text.is_empty()) => "Branch summary",
                Some("compaction") => "Compaction",
                _ => continue,
            };
            if let Some(cost) = crate::cache_stats::summary_cost(label, &entry["usage"]) {
                summary_costs.insert(std::ptr::from_ref(entry), cost);
            }
        }
    }
    // A failed attempt that was retried showed only as "trying again" while it
    // happened; a redraw must not turn each one into another error.
    let retried = retried_attempts(&entries);
    let mut output = Vec::new();
    let subagent_snap = agent.subagents.snapshot();
    let mut last_block = None;
    let mode = crate::freepi::tool_view::mode(display.freepi);
    let skip_thinking = display.skips_thinking(agent.settings.hide_thinking);
    let results: std::collections::HashMap<&str, &Value> = entries
        .iter()
        .map(|entry| &entry["message"])
        .filter(|message| message["role"] == "toolResult")
        .filter_map(|message| Some((message["toolCallId"].as_str()?, message)))
        .collect();
    // Calls that share one row per tool, like the live transcript.
    let in_row = |name: &str, id: &str| {
        tool_rows::groups(name, &display, mode)
            && !renderers.renders_tool(name)
            && results.get(id).is_none_or(|result| !transcript::has_card(name, result, id, images, fullscreen))
    };
    // A replayed header says `· denied` as the live one does, or `· no result`.
    for (id, result) in &results {
        let said = transcript::raw_tool_text(result);
        if transcript::denial(&said).is_some() {
            rendered[*id]["denied"] = true.into();
        }
        if said == transcript::NOT_RUN {
            rendered[*id]["unrun"] = true.into();
        }
    }
    let show = |message: &Value, rendered: &Value, output: &mut Vec<(bool, String)>, last_block: &mut Option<transcript::Block>| {
        let Some(mut item) = transcript::saved(
            message,
            agent.settings.hide_thinking,
            &display,
            rendered,
            &markdown,
            &images,
            fullscreen,
            Some(&subagent_snap.records),
        ) else {
            return false;
        };
        if let Some((first, after)) = transcript::saved_blocks(message, skip_thinking) {
            // A user prompt brings its own leading row.
            if last_block.is_some_and(|last| last != first) && first != transcript::Block::Prompt {
                item.1.insert(0, '\n');
            }
            *last_block = Some(after);
        }
        output.push(item);
        true
    };
    // The rows that may still count up, and where they are in `output`.
    let mut rows = (usize::MAX, "", tool_rows::ToolRows::default());
    // Failed attempts that were tried again say nothing: only the last one is shown.
    let superseded: std::collections::HashSet<*const Value> = {
        let messages: Vec<&Value> = entries.iter().map(|entry| &entry["message"]).filter(|m| m["role"].is_string()).collect();
        messages
            .windows(2)
            .filter(|pair| transcript::retried(pair[0], Some(pair[1])))
            .map(|pair| std::ptr::from_ref(pair[0]))
            .collect()
    };
    // Results already printed under their calls.
    let mut placed = std::collections::HashSet::<*const Value>::new();
    for (at, &entry) in entries.iter().enumerate() {
        if placed.contains(&std::ptr::from_ref(&entry["message"])) {
            continue;
        }
        if let Some(cost) = summary_costs.remove(&std::ptr::from_ref(entry)) {
            output.push((false, notice_text(&markdown, &cost)));
        }
        if let Some(text) = transcript::summary_entry(entry, display.expanded, &markdown) {
            output.push((false, text));
            continue;
        }
        // What /undo and /workflow said, so a resumed session tells what became of the files.
        if let Some(said) = entry["details"]["said"].as_str().filter(|_| matches!(entry["customType"].as_str(), Some("undo" | "workflow"))) {
            output.push((false, notice_text(&markdown, &strip_ansi_and_controls(said, true))));
            continue;
        }
        if let Some(text) = transcript::custom_entry(
            entry,
            renderers,
            display.expanded,
            agent.settings.output_pad,
            &markdown,
        ) {
            if !text.is_empty() {
                output.push((false, text));
            }
            continue;
        }
        if let Some(text) = crate::cache_warmer::entry_text(entry) {
            if agent.settings.show_cache_miss_notices {
                output.push((false, text));
            }
            continue;
        }
        let mut message = &entry["message"];
        if entry["id"].as_str().is_some_and(|id| retried.contains(id)) {
            continue;
        }
        let without_error;
        if superseded.contains(&std::ptr::from_ref(message)) {
            let mut copy = message.clone();
            copy.remove("stopReason");
            without_error = copy;
            message = &without_error;
        }
        if compact {
            crate::freepi::tool_view::remember_saved_args(&mut rendered, message);
        }
        if message["role"] == "toolResult"
            && in_row(message["toolName"].as_str().unwrap_or(""), message["toolCallId"].as_str().unwrap_or(""))
        {
            continue;
        }
        let shares_row = |part: &Value| {
            part["type"] == "toolCall"
                && in_row(part["name"].as_str().unwrap_or(""), part["id"].as_str().unwrap_or(""))
        };
        let calls = || message["content"].members().filter(|part| part["type"] == "toolCall");
        // With a shared row or several calls, what the model wrote comes first and then
        // each call in the order it was made, its result right under it.
        let split = message["role"] == "assistant" && (calls().any(shares_row) || calls().nth(1).is_some());
        let shown = if split {
            let mut said = json::object! {role:"assistant",content:[]};
            for block in message["content"].members().filter(|part| part["type"] != "toolCall") {
                let _ = said["content"].push(block.clone());
            }
            show(&said, &rendered, &mut output, &mut last_block)
        } else {
            show(message, &rendered, &mut output, &mut last_block)
        };
        if shown {
            if agent.settings.show_response_stats
                && let Some(stats) = transcript::response_stats_line(message, &markdown)
            {
                output.push((false, stats));
            }
            if message["role"] == "assistant"
                && !matches!(message["stopReason"].as_str(), Some("aborted" | "error"))
                && let Some(miss) = misses.get(&std::ptr::from_ref(message))
                && let Some(text) = crate::cache_stats::notice(miss)
            {
                output.push((false, notice_text(&markdown, &text)));
            }
        }
        if split {
            for call in calls() {
                let id = call["id"].as_str().unwrap_or("");
                // This reply's own result: some providers reuse call ids.
                let result = entries[at + 1..]
                    .iter()
                    .map(|entry| &entry["message"])
                    .find(|m| m["role"] == "toolResult" && m["toolCallId"] == id);
                if shares_row(call) {
                    if rows.0.checked_add(1) != Some(output.len()) {
                        let gap = last_block.is_some_and(|last| last != transcript::Block::Tool);
                        rows = (output.len(), if gap { "\n" } else { "" }, Default::default());
                        output.push((false, String::new()));
                        last_block = Some(transcript::Block::Tool);
                    }
                    rows.2.start(id, call["name"].as_str().unwrap_or("tool"), &call["arguments"]);
                    if let Some(result) = result {
                        rows.2.end(id, result, result["isError"] == true);
                    }
                    output[rows.0].1 = format!("{}{}", rows.1, rows.2.lines(terminal_width()).join("\n"));
                } else {
                    show(&json::object! {role:"assistant",content:[call.clone()]}, &rendered, &mut output, &mut last_block);
                    if let Some(result) = result {
                        show(result, &rendered, &mut output, &mut last_block);
                        placed.insert(std::ptr::from_ref(result));
                    }
                }
            }
            let status = json::object! {role:"assistant",content:[],stopReason:message["stopReason"].clone(),errorMessage:message["errorMessage"].clone()};
            show(&status, &rendered, &mut output, &mut last_block);
        }
    }
    if let Some(damage) = agent.session.as_ref().and_then(|session| session.damage.as_deref()) {
        output.push((false, format!("\n{}", notice_text(&markdown, damage))));
    }
    if busy || agent.session_busy() {
        output.push((false, format!("\n{}", notice_text(&markdown, crate::session::BUSY))));
    }
    output.into_iter()
}

pub(crate) fn notice_text(markdown: &markdown::Markdown, text: &str) -> String {
    let width = terminal_width().saturating_sub(2).max(1);
    crate::wrap::wrap_text_with_ansi(text, width)
        .into_iter()
        .map(|line| format!(" {}", markdown.paint("warning", &line)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `theme` in settings.json names themes that exist: one, or a `light/dark` pair.
fn theme_known(theme: &str, custom: impl Fn(&str) -> bool) -> bool {
    let known = |name: &str| {
        matches!(name, "automatic")
            || crate::canvas::is_builtin_theme(name)
            || crate::canvas::CURATED_THEMES.iter().any(|(id, _, _)| *id == name)
            || custom(name)
    };
    match theme.split_once('/') {
        Some((light, dark)) => [light.trim(), dark.trim()]
            .iter()
            .all(|name| !name.is_empty() && !name.contains('/') && known(name)),
        None => known(theme),
    }
}

/// One warning for each custom theme file that does not load.
fn theme_problems(files: &crate::export::ThemeFiles) -> Vec<String> {
    files
        .iter()
        .filter(|(name, _)| !crate::canvas::is_builtin_theme(name) && !name.contains('/'))
        .filter_map(|(name, path)| {
            let mut error = crate::export::theme_vars(Some(name), None, files).err()?.to_string();
            let path = path.display().to_string();
            if !error.contains(&path) {
                error = format!("Cannot read theme {path}: {error}");
            }
            Some(format!("{error}; fix or delete it"))
        })
        .collect()
}

/// What to do about a `settings.json` that could not be used.
fn settings_advice(path: &std::path::Path) -> &'static str {
    if crate::resources::read_regular(path).is_ok() {
        "It must be plain JSON, without comments or trailing commas."
    } else {
        "Check that it is a file you are allowed to read."
    }
}

fn show_model_config_error(
    fullscreen: bool,
    asking: Option<&str>,
    providers: &crate::catalog::ProviderRegistrations,
    theme_files: &crate::export::ThemeFiles,
    project: Option<&std::path::Path>,
) -> Result<(), Error> {
    let dir = crate::resources::agent_dir()?;
    if let Ok(models) = crate::resources::config(&dir, "models.json") {
        for note in providers.unknown_apis(&models) {
            let note = crate::canvas::warning(&printable(&note));
            if fullscreen { emit_notice(true, note) } else { eprintln!("{note}") }
        }
    }
    // Why the file cannot be read, also when that already made the session ask.
    if let Err(error) = crate::resources::config(&dir, "settings.json") {
        let msg = printable(&format!(
            "settings.json error (using defaults): {error}. {}",
            settings_advice(&dir.join("settings.json"))
        ));
        if fullscreen {
            emit_notice(true, crate::canvas::warning(&msg));
        } else {
            eprintln!("{msg}");
        }
    }
    if let Some(msg) = asking {
        if fullscreen {
            emit_notice(true, crate::canvas::warning(msg));
        } else {
            eprintln!("{msg}");
        }
    }
    if let Some(msg) = theme_warning(&dir, project, theme_files) {
        if fullscreen {
            emit_notice(true, crate::canvas::warning(&msg));
        } else {
            eprintln!("{msg}");
        }
    }
    for problem in theme_problems(theme_files) {
        let problem = crate::canvas::warning(&printable(&problem));
        if fullscreen { emit_notice(true, problem) } else { eprintln!("{problem}") }
    }
    let keys = match crate::keybinding_config::load(&dir) {
        Ok(keys) => crate::keybindings::problems(&keys),
        Err(error) => vec![format!("keybindings.json error (using defaults): {error}")],
    };
    for msg in keys {
        let msg = printable(&msg);
        if fullscreen {
            emit_notice(true, crate::canvas::warning(&msg));
        } else {
            eprintln!("{msg}");
        }
    }
    if let Err(error) = crate::resources::config(&dir, "models.json") {
        let msg = format!("models.json error: {error}");
        if fullscreen {
            emit_notice(true, crate::canvas::error(&msg));
        } else {
            eprintln!("{msg}");
        }
    }
    Ok(())
}

fn card_row(inner: usize, content: &str) -> String {
    let truncated = crate::footer::truncate(content, inner, "…");
    let pad = inner.saturating_sub(crate::width::visible_width(&truncated));
    format!(
        "{} {truncated}{} {}",
        crate::canvas::border_accent("│"),
        " ".repeat(pad),
        crate::canvas::border_accent("│")
    )
}

/// Save a finished, failed or stopped `/workflow run` in the conversation: the model and a resumed
/// session know of it, as they do of a run the model started. Returns what is left to say.
fn workflow_ran(agent: &mut Agent, arg: &str, said: String, report: &str, fullscreen: bool) -> String {
    let command = format!("/workflow {}", arg.trim());
    let note = json::object! {customType: "workflow", display: false,
        content: format!("The user ran `{command}` in the terminal. Its agents may have changed files: read them again before relying on what you read earlier. How it ended:\n\n{report}"),
        details: json::object! {said: format!("{command}\n{said}")}};
    match agent.receive_custom_message(note, &json::object! {}, false) {
        // Full screen draws the conversation again, which has it.
        Ok(_) if fullscreen => String::new(),
        Ok(_) => said,
        Err(error) => format!("{said}\nThe model was not told: {error}"),
    }
}

fn workflow_command(agent: &mut Agent, arg: &str, sink: &Events) -> String {
    let cancel = &sink.cancel;
    let Ok(agent_dir) = crate::resources::agent_dir() else {
        return "Could not resolve Typo agent directory.".to_owned();
    };
    let cwd = &agent.settings.shell.cwd.clone();
    let trusted = agent.prompt_resources.trusted;
    let parts = crate::workflows::split_shell_words(arg);
    let sub = parts.first().map(String::as_str).unwrap_or("list");
    match sub {
        "list" | "ls" => crate::workflows::listing(&agent_dir, cwd, trusted)
            .iter()
            .map(|line| format!("  {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
        "show" => {
            let Some(name) = parts.get(1) else {
                return "Usage: /workflow show <name>".to_owned();
            };
            if name == crate::workflows::BUILD {
                return crate::workflows::build_summary();
            }
            match crate::workflows::load_workflow(name, &agent_dir, cwd, trusted) {
                Ok(wf) => format!("{}\n  File: {}", wf.spec.format_summary(), wf.path.display()),
                Err(e) => format!("Error: {e}"),
            }
        }
        "runs" => {
            let runs = crate::workflows::list_runs(&agent_dir, 10);
            if runs.is_empty() {
                "No workflow runs recorded yet.".to_owned()
            } else {
                runs.iter()
                    .map(crate::workflows::WorkflowRun::format_report)
                    .collect::<Vec<_>>()
                    .join("\n\n")
            }
        }
        "status" => {
            let Some(run_id) = parts.get(1) else {
                return "Usage: /workflow status <run-id>".to_owned();
            };
            match crate::workflows::load_run(&agent_dir, run_id) {
                Ok(run) => {
                    let mut out = run.format_report();
                    for s in &run.steps {
                        if !s.output.is_empty() {
                            out.push_str(&format!("\n\n--- {} ---\n{}", s.id, s.output));
                        }
                    }
                    out
                }
                Err(e) => format!("Error: {e}"),
            }
        }
        "delete" | "rm" => {
            let Some(name) = parts.get(1) else {
                return "Usage: /workflow delete <name> [--project]".to_owned();
            };
            let scope = if parts.iter().any(|p| p == "--project" || p == "-p") {
                "project"
            } else {
                "global"
            };
            match crate::workflows::delete_workflow(name, scope, &agent_dir, cwd) {
                Ok(p) => format!("Removed workflow `{name}` ({})", p.display()),
                Err(e) => format!("Error: {e}"),
            }
        }
        "run" | "resume" => {
            let is_resume = sub == "resume";
            let Some(target) = parts.get(1) else {
                return if is_resume {
                    "Usage: /workflow resume <run-id>".to_owned()
                } else {
                    "Usage: /workflow run <name> [key=value ...]".to_owned()
                };
            };
            if !is_resume && target == crate::workflows::BUILD {
                let goal = crate::workflows::parse_inputs(&parts[2..], "goal")
                    .map_err(crate::Error::from)
                    .and_then(|inputs| crate::workflows::build_goal(&inputs));
                let goal = match goal {
                    Ok(goal) => goal,
                    Err(e) => return format!("Workflow error: {e}"),
                };
                let (said, report) = match agent.run_build(&goal, cancel) {
                    Ok(result) => (
                        transcript::build_report(&result["details"], terminal_width()),
                        result["content"].members().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n\n"),
                    ),
                    Err(_) if cancel.aborted() => ("Workflow stopped.".to_owned(), "The user stopped it before any agent had finished.".to_owned()),
                    Err(e) => (format!("Workflow error: {e}"), format!("It failed: {e}")),
                };
                return workflow_ran(agent, arg, said, &report, sink.fullscreen());
            }
            let (wf_name, resume_id, kv_slice) = if is_resume {
                match crate::workflows::load_run(&agent_dir, target) {
                    Ok(prev) if prev.workflow_name.starts_with(crate::workflows::UNSAVED) => {
                        return format!(
                            "Run {target} used steps that were not saved, so it cannot be resumed here. Ask the agent to resume it with the same steps."
                        );
                    }
                    Ok(prev) => (prev.workflow_name, Some(target.as_str()), &parts[2..]),
                    Err(e) => return format!("Error: {e}"),
                }
            } else {
                (target.clone(), None, &parts[2..])
            };
            let saved = match crate::workflows::load_workflow(&wf_name, &agent_dir, cwd, trusted) {
                Ok(wf) => wf,
                Err(e) => return format!("Error: {e}"),
            };
            let key = saved.spec.inputs.first().map_or("name", |input| input.name.as_str());
            let inputs = match crate::workflows::parse_inputs(kv_slice, key) {
                Ok(inputs) => inputs,
                Err(refused) => return format!("Workflow error: {refused}"),
            };
            let said: String = agent.unasked_in_workflow(&saved.spec).iter().map(|s| format!("{s}\n")).collect();
            let (said, report) = match agent.run_workflow_spec(&saved.spec, &inputs, resume_id, cancel) {
                Ok(run) => (
                    format!(
                        "{said}{}\n  Tip: run `/workflow status {}` for full step outputs.",
                        run.format_report(),
                        run.run_id
                    ),
                    format!("{}\n\nThe workflow tool's status action with this run id has the full step outputs.", run.format_report()),
                ),
                Err(e) => (format!("{said}Workflow error: {e}"), format!("It failed: {e}")),
            };
            workflow_ran(agent, arg, said, &report, sink.fullscreen())
        }
        _ => "Usage: /workflow [list|show <name>|run <name> [k=v ...]|runs|status <run-id>|resume <run-id>|delete <name>]".to_owned(),
    }
}

fn fast_command(
    agent: &mut Agent,
    arg: &str,
    fullscreen: bool,
    sink: &Events,
) -> Result<(), Error> {
    let raw = arg.trim().to_ascii_lowercase();
    let provider = agent
        .connection
        .as_ref()
        .map(|c| c.provider.clone())
        .unwrap_or_default();
    let api = agent
        .connection
        .as_ref()
        .and_then(|c| c.descriptor["api"].as_str())
        .unwrap_or("")
        .to_owned();

    // `/fast spark` quick-switches directly to gpt-5.3-codex-spark (Codex or OpenAI)
    if raw == "spark" {
        let available = crate::catalog::available(&agent.prompt_resources.providers)?;
        let chosen = available
            .iter()
            .find(|m| m["provider"] == "openai-codex" && m["id"] == "gpt-5.3-codex-spark")
            .or_else(|| {
                available
                    .iter()
                    .find(|m| m["provider"] == "openai" && m["id"] == "gpt-5.3-codex-spark")
            })
            .or_else(|| {
                available.iter().find(|m| {
                    m["id"]
                        .as_str()
                        .is_some_and(|id| id.contains("codex-spark"))
                })
            });
        let Some(model) = chosen else {
            emit_notice(
                fullscreen,
                crate::canvas::warning(
                    "gpt-5.3-codex-spark is not available in your configured providers. Sign in with `/login` (OpenAI Codex) or add an OpenAI API key via `/provider`.",
                ),
            );
            return Ok(());
        };
        for event in agent.switch_model(model, None, "set")? {
            agent.session_event(event, sink)?;
        }
        emit_notice(
            fullscreen,
            crate::canvas::success(&format!(
                "Switched to ultrafast Spark model: {}/{}",
                model["provider"], model["id"]
            )),
        );
        return Ok(());
    }

    let next_tier: Option<String> = if raw.is_empty() {
        let is_openai = matches!(api.as_str(), "openai-responses" | "openai-codex-responses");
        match agent.settings.service_tier.as_deref() {
            None => Some("fast".into()),
            Some("fast") if is_openai => Some("ultrafast".into()),
            _ => None,
        }
    } else if matches!(raw.as_str(), "off" | "standard" | "auto" | "default" | "none") {
        None
    } else if matches!(raw.as_str(), "fast" | "ultrafast" | "priority" | "flex") {
        Some(raw)
    } else {
        emit_notice(
            fullscreen,
            crate::canvas::warning(
                "Usage: /fast [off|fast|ultrafast|priority|flex|spark]  (no args toggles/cycles fast mode)",
            ),
        );
        return Ok(());
    };

    let stored_value: Value = match &next_tier {
        Some(t) => t.as_str().into(),
        None => "off".into(),
    };
    let saved = crate::resources::update_global_settings(|settings| {
        settings["serviceTier"] = stored_value.clone();
        Ok(())
    })?;
    agent.settings.service_tier = next_tier.clone();
    if let Some(connection) = &mut agent.connection {
        connection.default_service_tier = next_tier.clone();
    }
    agent
        .extension_commands()
        .settings_changed(saved, &[&["serviceTier"]])?;

    let summary = match next_tier.as_deref() {
        None => crate::canvas::muted("Speed mode: standard (off)"),
        Some(tier) => {
            let icon = if tier == "ultrafast" { "⚡⚡" } else { "⚡" };
            if matches!(api.as_str(), "openai-responses" | "openai-codex-responses") {
                crate::canvas::success(&format!(
                    "Speed mode: {icon} {tier} · OpenAI/Codex service_tier=\"{tier}\""
                ))
            } else if api == "anthropic-messages" && matches!(tier, "fast" | "ultrafast" | "priority") {
                crate::canvas::success(&format!(
                    "Speed mode: {icon} {tier} · Anthropic speed=\"fast\" + fast-mode beta"
                ))
            } else {
                crate::canvas::warning(&speed_not_offered(tier, &provider))
            }
        }
    };
    emit_notice(fullscreen, summary);
    Ok(())
}

/// The saved speed does nothing with this provider: say so, and how to turn it off.
fn speed_not_offered(tier: &str, provider: &str) -> String {
    let mut name = tier.to_owned();
    name[..1].make_ascii_uppercase();
    let who = match provider {
        "" => "no provider is connected to offer it".to_owned(),
        id => format!("{} does not offer it", crate::provider_names::display_name(id)),
    };
    let models = if tier == "flex" { "OpenAI and Codex models" } else { "OpenAI, Codex and Anthropic models" };
    format!("{name} mode is saved, but {who}. It works with {models}. /fast off turns it off.")
}

fn agent_command(
    agent: &mut Agent,
    arg: &str,
    args: &Args,
    fullscreen: bool,
    sink: &Events,
) -> Result<(), Error> {
    // Hot-reload agents/*.md from disk so newly created agents appear immediately.
    agent.reload_agents();

    let mut compact_handoff = false;
    let mut keep_history = false;
    let mut non_flag_tokens: Vec<&str> = Vec::new();
    let mut iter = arg.split_whitespace().peekable();
    // Accept flags before the agent name (e.g. `/agent --compact planner ...`).
    while let Some(&tok) = iter.peek() {
        match tok {
            "--compact" | "--carry" => {
                compact_handoff = true;
                iter.next();
            }
            "--keep" => {
                keep_history = true;
                iter.next();
            }
            _ => break,
        }
    }
    if let Some(first) = iter.next() {
        non_flag_tokens.push(first);
        // Also accept flags immediately after the agent name (e.g. `/agent planner --compact ...`).
        while let Some(&tok) = iter.peek() {
            match tok {
                "--compact" | "--carry" => {
                    compact_handoff = true;
                    iter.next();
                }
                "--keep" => {
                    keep_history = true;
                    iter.next();
                }
                _ => break,
            }
        }
        non_flag_tokens.extend(iter);
    }

    let (raw, trailing_prompt) = if non_flag_tokens.is_empty() {
        (String::new(), None)
    } else if non_flag_tokens.len() == 1 {
        (non_flag_tokens[0].to_owned(), None)
    } else {
        let full = non_flag_tokens.join(" ");
        if agent.prompt_resources.agents.find(&full).is_some() {
            (full, None)
        } else {
            (
                non_flag_tokens[0].to_owned(),
                Some(non_flag_tokens[1..].join(" ")),
            )
        }
    };

    let selected_name: Option<Option<String>> = if raw.is_empty() {
        let modes = agent.prompt_resources.agents.modes.clone();
        if modes.is_empty() {
            let current = agent
                .active_agent
                .as_ref()
                .map(|m| format!("Active agent: {}. ", m.name))
                .unwrap_or_default();
            emit_notice(
                fullscreen,
                crate::canvas::muted(&format!(
                    "{current}No agent modes found in .pi/agents/*.md or ~/.typo/agent/agents/*.md (create one or ask Typo to save_capability)."
                )),
            );
            return Ok(());
        }
        #[cfg(any(unix, windows))]
        {
            let active_name = agent.active_agent.as_ref().map(|m| m.name.as_str());
            // The rows stay short; the descriptions above them wrap and scroll, and are never cut.
            let mut names: Vec<Option<String>> = vec![None];
            let mut labels = vec!["default".to_owned()];
            let mut about = vec!["default: standard Typo assistant".to_owned()];
            for m in &modes {
                let desc = if m.description.is_empty() {
                    "Custom agent mode"
                } else {
                    m.description.as_str()
                };
                labels.push(format!("{} [{}]", m.name, m.scope));
                about.push(format!("{}: {desc}", m.name));
                names.push(Some(m.name.clone()));
            }
            let current = names.iter().position(|n| n.as_deref() == active_name).unwrap_or(0);
            for (i, label) in labels.iter_mut().enumerate() {
                label.insert_str(0, if i == current { "✓ " } else { "  " });
            }
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            if let Some(choice) = crate::session_picker::select_dialog_with_message(
                "Agent mode",
                Some(&about.join("\n")),
                &refs,
                Some(current),
                true,
            )? && let Some(pos) = labels.iter().position(|l| l == &choice)
            {
                Some(names[pos].clone())
            } else {
                None
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let list: Vec<&str> = modes.iter().map(|m| m.name.as_str()).collect();
            emit_notice(
                fullscreen,
                crate::canvas::muted(&format!("Available agent modes: {}", list.join(", "))),
            );
            None
        }
    } else {
        let low = raw.to_ascii_lowercase();
        if matches!(low.as_str(), "off" | "default" | "none" | "clear") {
            Some(None)
        } else {
            Some(Some(raw))
        }
    };

    let Some(target) = selected_name else {
        return Ok(());
    };

    // Explicitly validate the target agent exists before resetting the session.
    if let Some(name) = target.as_deref()
        && agent.prompt_resources.agents.find(name).is_none()
    {
        return Err(agent.agent_not_found(name).into());
    }

    if keep_history {
        let activated = agent.set_active_agent(target.as_deref())?;
        let notice = match activated {
            None => crate::canvas::muted("Agent mode: default (off, kept history)"),
            Some(m) => crate::canvas::success(&format!(
                "Agent mode: {} ({}, kept history) — {}",
                m.name,
                m.scope,
                if m.description.is_empty() { "active" } else { m.description.as_str() }
            )),
        };
        emit_notice(fullscreen, notice);
        if let Some(prompt) = trailing_prompt {
            agent.pending_goal_prompt = Some(prompt);
        }
        return Ok(());
    }

    let had_chat = agent.has_conversation_turns() && agent.session.as_ref().is_some_and(|s| !s.path.as_os_str().is_empty());
    // Default: start a clean fresh session with the new agent's dedicated system prompt & tools.
    // With `--compact` / `--carry`, carry over a factual-only summary of what was being worked on.
    let handoff = if compact_handoff {
        agent.factual_handoff_summary()
    } else {
        None
    };

    let mut new_args = args.clone();
    new_args.session = None;
    new_args.session_id = None;
    new_args.fork = None;
    new_args.resume = false;
    new_args.continue_session = false;
    new_args.name = None;
    new_args.agent = target.clone();
    if let Some(active) = &agent.session {
        new_args.no_session = active.path.as_os_str().is_empty();
        if let Some(parent) = active.path.parent() {
            new_args.session_dir = Some(
                std::env::current_dir()?
                    .join(parent)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    new_args.provider = agent.connection.as_ref().map(|c| c.provider.clone());
    new_args.model = agent.connection.as_ref().map(|c| c.model.clone());
    new_args.thinking = agent.connection.as_ref().map(|c| c.thinking.to_owned());
    let session = match Session::open(&new_args)? {
        Some(s) => s,
        None => Session::memory(None)?,
    };
    let mut next_agent = Agent::load(&new_args, Some(session))?;
    if let Some(brief) = &handoff {
        next_agent.hook_context.push(brief.clone());
    }
    let activated = next_agent.active_agent.clone();
    let stopped = replace_shown(agent, next_agent, "new", sink)?;

    let ctx_note = if handoff.is_some() {
        " · fresh session + factual context carried over"
    } else {
        " · fresh session"
    };
    // The chat leaves the screen, so say where it went.
    let ctx_note = if had_chat && handoff.is_none() {
        format!("{ctx_note}. Your earlier chat is saved: /resume")
    } else {
        ctx_note.to_owned()
    };
    let notice = match activated {
        None => crate::canvas::muted(&format!("Agent mode: default (off){ctx_note}")),
        Some(m) => crate::canvas::success(&format!(
            "Agent mode: {} ({}){ctx_note} — {}",
            m.name,
            m.scope,
            if m.description.is_empty() { "active" } else { m.description.as_str() }
        )),
    };
    emit_notice(fullscreen, notice);
    if stopped {
        emit_notice(fullscreen, "Running agents were stopped.");
    }
    if let Some(prompt) = trailing_prompt {
        agent.pending_goal_prompt = Some(prompt);
    } else if target.is_some() && agent.connection.is_some() {
        let kickoff = if handoff.is_some() {
            crate::tasks_loop::MODE_KICKOFF_CARRIED
        } else {
            crate::tasks_loop::MODE_KICKOFF
        };
        agent.pending_goal_prompt = Some(kickoff.to_owned());
    }
    Ok(())
}

fn journal_command(
    agent: &Agent,
    arg: &str,
    fullscreen: bool,
    cancel: &crate::provider::Cancellation,
) -> Result<(), Error> {
    let mut cfg = crate::journal::JournalConfig::load();
    let tokens: Vec<&str> = arg.split_whitespace().collect();
    let sub = tokens.first().copied().unwrap_or("status");

    let run_now = |window_text: &str, cfg: &crate::journal::JournalConfig| -> Result<(crate::journal::JournalSummary, std::path::PathBuf), Error> {
        let (window_ms, window_label) = crate::journal::parse_window(window_text)?;
        let session = agent.session.as_ref().ok_or("Missing session")?;
        let account = agent.connection.as_ref()
            .filter(|_| !session.path.as_os_str().is_empty())
            .map(|c| (c.provider.as_str(), c.model.as_str()));
        let stats = if let Some((provider, _)) = account {
            crate::journal::collect_for_provider(&session.path, window_ms, provider)
        } else {
            // An in-memory session has no reliable record of provider boundaries.
            crate::journal::collect_from_messages(&agent.messages_snapshot(), &agent.settings.shell.cwd)
        };
        let mut config = cfg.clone();
        if account.is_none() {
            config.model = None;
        }
        run_extension("Writing the journal · Esc to stop", cancel, || {
            crate::journal::generate_and_save(
                stats,
                &window_label,
                None,
                &config,
                account.map(|(provider, _)| provider),
                account,
                &agent.prompt_resources.providers,
                cancel,
            )
        })
    };

    match sub.to_ascii_lowercase().as_str() {
        "status" => {
            let state = if cfg.enabled {
                format!("ON (every {}m)", cfg.interval_minutes)
            } else {
                "OFF (optional)".to_owned()
            };
            let model = cfg.model.as_deref().unwrap_or("auto (active provider)");
            let mut text = format!(
                "{}\n{}",
                crate::canvas::bold_accent(&format!("Journal: {state} · model: {model}")),
                crate::canvas::muted(
                    "Commands: /journal now [15m|1h|24h] · /journal on [10m|15m] · /journal off · /journal model <p/m|auto> · /journal html"
                )
            );
            if let Some(latest) = crate::journal::load_latest() {
                text.push('\n');
                text.push_str(&crate::journal::render_ansi_card(&latest, None));
            }
            emit_notice(fullscreen, text);
        }
        "on" => {
            cfg.enabled = true;
            if let Some(win) = tokens.get(1) {
                let (ms, _) = crate::journal::parse_window(win)?;
                if let Some(ms) = ms {
                    cfg.interval_minutes = (ms / 60_000).clamp(1, 1440);
                }
            }
            cfg.save()?;
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!(
                    "✓ Periodic journal enabled (every {}m · model: {}). Run `/journal now` anytime or `/journal off` to disable.",
                    cfg.interval_minutes,
                    cfg.model.as_deref().unwrap_or("auto on active provider")
                )),
            );
        }
        "off" | "disable" | "stop" => {
            cfg.enabled = false;
            cfg.save()?;
            emit_notice(
                fullscreen,
                crate::canvas::muted("Periodic journal disabled. You can still run `/journal now` on demand."),
            );
        }
        "model" => {
            let Some(spec) = tokens.get(1) else {
                return Err("Usage: /journal model <provider/model|auto>".into());
            };
            if spec.eq_ignore_ascii_case("auto") || spec.eq_ignore_ascii_case("default") {
                cfg.model = None;
            } else {
                if !spec.contains('/') {
                    return Err("Model must be `provider/model` (e.g. openrouter/anthropic/claude-haiku-4.5) or `auto`.".into());
                }
                cfg.model = Some((*spec).to_owned());
            }
            cfg.save()?;
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!(
                    "✓ Journal summary model set to: {}",
                    cfg.model.as_deref().unwrap_or("auto (active provider)")
                )),
            );
        }
        "now" | "run" | "summary" => {
            let window = tokens
                .get(1)
                .copied()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}m", cfg.interval_minutes));
            let (summary, md_path) = run_now(&window, &cfg)?;
            emit_notice(
                fullscreen,
                crate::journal::render_ansi_card(&summary, Some(&md_path)),
            );
        }
        "html" | "export" => {
            let target = tokens.get(1).map(std::path::PathBuf::from);
            let summary = match crate::journal::load_latest() {
                Some(s) => s,
                None => run_now(&format!("{}m", cfg.interval_minutes), &cfg)?.0,
            };
            let html_path = crate::journal::write_html_dashboard(&summary, target.as_deref())?;
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!(
                    "✓ Journal HTML dashboard exported to {}",
                    html_path.display()
                )),
            );
        }
        other => {
            // Shorthand: `/journal 10m` or `/journal 15m` enables periodic summaries with that interval.
            if let Ok((Some(ms), _)) = crate::journal::parse_window(other) {
                cfg.enabled = true;
                cfg.interval_minutes = (ms / 60_000).clamp(1, 1440);
                cfg.save()?;
                emit_notice(
                    fullscreen,
                    crate::canvas::success(&format!(
                        "✓ Periodic journal enabled (every {}m). Run `/journal now` to generate a summary immediately.",
                        cfg.interval_minutes
                    )),
                );
            } else {
                return Err(format!(
                    "Unknown `/journal` option `{other}`. Use: /journal [status|now [15m]|on [15m]|off|model <p/m|auto>|html]"
                )
                .into());
            }
        }
    }
    Ok(())
}

fn sound_command(agent: &mut Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let trimmed = arg.trim();
    if trimmed.eq_ignore_ascii_case("status") {
        let cur = crate::sound::level();
        emit_notice(
            fullscreen,
            format!(
                "Interface sounds: {} (use /sound [on|off|max], or set `\"sound\"` in settings.json)",
                cur.as_str()
            ),
        );
        return Ok(());
    }
    let next = if trimmed.is_empty() {
        // Bare /sound toggles on/off; max is explicit (matching vercel-labs/fx).
        if crate::sound::level() == crate::sound::SoundLevel::Off {
            crate::sound::SoundLevel::On
        } else {
            crate::sound::SoundLevel::Off
        }
    } else if let Some(parsed) = crate::sound::SoundLevel::parse(trimmed) {
        parsed
    } else {
        return Err(
            "Usage: /sound [on|off|max|status] (bare /sound toggles on/off)".into(),
        );
    };

    let settings = crate::resources::update_global_settings(|s| {
        s["sound"] = next.as_str().into();
        Ok(())
    })?;
    agent.settings.sound = next;
    crate::sound::set_level(next);
    agent
        .extension_commands()
        .settings_changed(settings, &[&["sound"]])?;
    match next {
        crate::sound::SoundLevel::On => crate::sound::preview(crate::sound::Cue::Toggle),
        crate::sound::SoundLevel::Max => crate::sound::preview(crate::sound::Cue::Bloom),
        crate::sound::SoundLevel::Off => {}
    }
    let detail = match next {
        crate::sound::SoundLevel::Off => "off (silent)",
        crate::sound::SoundLevel::On => "on (startup, turn end, error, cancel, attention)",
        crate::sound::SoundLevel::Max => "max (adds click & toggle interaction cues)",
    };
    emit_notice(fullscreen, format!("Interface sounds: {detail}"));
    Ok(())
}

fn doc_command(agent: &mut Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        if let Some(title) = agent.doc_panel.title() {
            let wheel = if fullscreen { "/wheel" } else { "" };
            emit_notice(
                fullscreen,
                crate::canvas::muted(&format!(
                    "Shared document open: \"{title}\" (Shift+↑↓{wheel} to scroll, → to comment, Alt+X or `/doc close` to close)."
                )),
            );
        } else if agent.doc_panel.reopen() {
            let title = agent
                .doc_panel
                .title()
                .unwrap_or_else(|| "Document".to_owned());
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!("Reopened shared document \"{title}\".")),
            );
        } else {
            emit_notice(
                fullscreen,
                crate::canvas::muted(
                    "No shared document open. Use `/doc <path>` to view a file, or ask the agent to share a document.",
                ),
            );
        }
        return Ok(());
    }

    let (sub, rest) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
    let sub = sub.to_ascii_lowercase();
    if matches!(sub.as_str(), "top" | "bottom" | "up" | "down") && !agent.doc_panel.is_open() {
        emit_notice(
            fullscreen,
            crate::canvas::muted(
                "No shared document open. Use `/doc <path>` to view a file, or ask the agent to share a document.",
            ),
        );
        return Ok(());
    }
    match sub.as_str() {
        "save" if rest.trim().is_empty() => {
            let message = agent.doc_panel.save()?;
            emit_notice(fullscreen, crate::canvas::success(&message));
        }
        "close" | "clear" | "off" | "hide" => {
            if agent.doc_panel.close() {
                emit_notice(fullscreen, crate::canvas::muted("Closed shared document panel."));
            } else {
                emit_notice(
                    fullscreen,
                    crate::canvas::muted("Shared document panel is already closed."),
                );
            }
        }
        "top" => {
            agent.doc_panel.scroll_to_top();
        }
        "bottom" => {
            let (w, h) = agent.doc_panel.view_size();
            agent.doc_panel.scroll_to_bottom(w, h);
        }
        "up" => {
            let n = rest.trim().parse::<i64>().unwrap_or(5).max(1);
            let (w, h) = agent.doc_panel.view_size();
            agent.doc_panel.scroll_by(-n, w, h);
        }
        "down" => {
            let n = rest.trim().parse::<i64>().unwrap_or(5).max(1);
            let (w, h) = agent.doc_panel.view_size();
            agent.doc_panel.scroll_by(n, w, h);
        }
        _ => {
            let doc = agent.doc_panel.open_file(&agent.settings.shell.cwd, trimmed, None)?;
            emit_notice(
                fullscreen,
                // The panel's own footer already lists the shortcuts.
                crate::canvas::success(&format!("Opened \"{}\".", doc.title)),
            );
            if let Some(why) = doc.path.as_deref().and_then(|file| agent.permissions.withheld("share_document", file)) {
                emit_notice(fullscreen, crate::canvas::warning(&format!("Only you can see it. {why}")));
            }
        }
    }
    Ok(())
}

fn aside_command(agent: &mut Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let trimmed = arg.trim();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();
    let low = head.to_ascii_lowercase();

    match low.as_str() {
        "" | "model" => {
            #[cfg(any(unix, windows))]
            {
                let models = crate::catalog::available(&agent.prompt_resources.providers)?;
                if models.is_empty() {
                    return Err("No models available. Run /setup or /provider first.".into());
                }
                let picker_items = build_model_picker_items(agent, &models)?;
                let cur_cfg = agent.aside.config();
                let current = cur_cfg.model.as_ref().and_then(|(p, m)| {
                    models.iter().position(|entry| {
                        entry["provider"]
                            .as_str()
                            .is_some_and(|ep| ep.eq_ignore_ascii_case(p))
                            && entry["id"]
                                .as_str()
                                .is_some_and(|em| em.eq_ignore_ascii_case(m))
                    })
                });
                if let Some(crate::session_picker::ModelPick::Selected { index, .. }) =
                    crate::session_picker::select_model("Model for side questions (/aside)", &picker_items, rest, current)?
                {
                    let chosen = &models[index];
                    let p = chosen["provider"].as_str().unwrap_or("").to_owned();
                    let m = chosen["id"].as_str().unwrap_or("").to_owned();
                    if !p.is_empty() && !m.is_empty() {
                        let full = format!("{p}/{m}");
                        agent.aside.set_model(Some((p, m)));
                        agent.aside.set_enabled(true);
                        let _ = crate::resources::update_global_settings(|s| {
                            s["asideModel"] = full.as_str().into();
                            s["asideEnabled"] = true.into();
                            Ok(())
                        });
                        let ctx = agent.aside_runtime_context(None);
                        agent.aside.narrate_async(ctx);
                        emit_notice(
                            fullscreen,
                            crate::canvas::success(&format!(
                                "Aside enabled using {full} (type `? <question>` anytime without interrupting)."
                            )),
                        );
                    }
                }
            }
            #[cfg(not(any(unix, windows)))]
            {
                emit_notice(
                    fullscreen,
                    crate::canvas::muted("Use `/aside on`, `/aside off`, or `/aside <question>`."),
                );
            }
        }
        "on" if rest.is_empty() => {
            agent.aside.set_enabled(true);
            let _ = crate::resources::update_global_settings(|s| {
                s["asideEnabled"] = true.into();
                Ok(())
            });
            let ctx = agent.aside_runtime_context(None);
            agent.aside.narrate_async(ctx);
            let cfg = agent.aside.config();
            let model_note = cfg
                .model
                .map(|(p, m)| format!("{p}/{m}"))
                .unwrap_or_else(|| "auto cheap/fast model".to_owned());
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!(
                    "Aside live narrator: ON ({model_note}, every {}s). Ask side questions anytime with `? <question>`.",
                    cfg.interval_secs
                )),
            );
        }
        "off" if rest.is_empty() => {
            agent.aside.set_enabled(false);
            let _ = crate::resources::update_global_settings(|s| {
                s["asideEnabled"] = false.into();
                Ok(())
            });
            emit_notice(fullscreen, crate::canvas::muted("Aside live narrator: OFF"));
        }
        "clear" if rest.is_empty() => {
            agent.aside.clear();
            emit_notice(fullscreen, crate::canvas::muted("Cleared Aside panel and Q&A history."));
        }
        "status" if rest.is_empty() => {
            let ctx = agent.aside_runtime_context(None);
            agent.aside.narrate_async(ctx);
            emit_notice(fullscreen, crate::canvas::muted("Refreshing Aside status summary..."));
        }
        "interval" => {
            let secs: u64 = rest
                .parse()
                .map_err(|_| "Usage: /aside interval <seconds> (10..=120)")?;
            agent.aside.set_interval_secs(secs);
            let clamped = agent.aside.config().interval_secs;
            let _ = crate::resources::update_global_settings(|s| {
                s["asideIntervalSecs"] = clamped.into();
                Ok(())
            });
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!("Aside update interval set to {clamped}s.")),
            );
        }
        _ => {
            let ctx = agent.aside_runtime_context(None);
            agent.aside.ask_async(ctx, trimmed.to_owned());
        }
    }
    Ok(())
}

#[cfg(feature = "self-build")]
fn self_build_command(agent: &mut Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let trimmed = arg.trim();
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .map(|(h, r)| (h.to_ascii_lowercase(), r.trim()))
        .unwrap_or_else(|| (trimmed.to_ascii_lowercase(), ""));

    match head.as_str() {
        "" | "status" => {
            emit_notice(fullscreen, agent.self_build.status_summary());
        }
        "on" | "enable" => {
            agent.self_build.set_enabled(true);
            let repo = agent
                .self_build
                .repo_root()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "not detected (run `/self-build repo <path>`)".to_owned());
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!(
                    "Self-build mode enabled (repo: {repo}). Failures and `/feedback <msg>` will dispatch Claude Code in the background."
                )),
            );
        }
        "off" | "disable" => {
            agent.self_build.set_enabled(false);
            emit_notice(fullscreen, crate::canvas::muted("Self-build mode disabled."));
        }
        "repo" => {
            if rest.is_empty() {
                return Err("Usage: /self-build repo <path-to-typo-git-repo>".into());
            }
            let path = agent.self_build.set_repo_root(std::path::PathBuf::from(rest))?;
            emit_notice(
                fullscreen,
                crate::canvas::success(&format!("Self-build repo set to {}", path.display())),
            );
        }
        _ => {
            return Err("Usage: /self-build [on | off | status | repo <path>]".into());
        }
    }
    Ok(())
}

/// Inspect the current session branch since the latest user message for any
/// tool error (`isError: true`) so self-build mode can investigate harness/tool
/// bugs automatically.
#[cfg(feature = "self-build")]
fn latest_turn_tool_error(agent: &Agent) -> Option<(String, String)> {
    let session = agent.session.as_ref()?;
    let entries: Vec<_> = session.branch_entries().collect();
    for entry in entries.into_iter().rev() {
        if entry["type"].as_str() != Some("message") {
            continue;
        }
        let msg = &entry["message"];
        match msg["role"].as_str() {
            Some("user") => break,
            Some("toolResult") if msg["isError"].as_bool() == Some(true) => {
                let tool_name = msg["toolName"].as_str().unwrap_or("tool").to_owned();
                let mut text = String::new();
                if let Some(s) = msg["content"].as_str() {
                    text.push_str(s);
                } else if msg["content"].is_array() {
                    for block in msg["content"].members() {
                        if let Some(t) = block["text"].as_str() {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(t);
                        }
                    }
                }
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some((tool_name, trimmed.to_owned()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Shared check (used by both the idle loop and mid-turn input handler) for
/// Typo built-in commands whose unexpected extra arguments must be rejected
/// locally rather than billed to the LLM as a user prompt.
pub(crate) fn rejects_extra_args_command(bare: &str) -> bool {
    matches!(
        bare.to_ascii_lowercase().as_str(),
        "help"
            | "?"
            | "context"
            | "settings"
            | "scoped-models"
            | "favorites"
            | "favourites"
            | "status"
            | "usage"
            | "panel"
            | "tasks"
            | "subagents"
            | "peers"
            | "fast"
            | "hooks"
            | "extensions"
            | "clear"
            | "changelog"
            | "hotkeys"
            | "reload"
            | "reload-app"
            | "hot-reload"
            | "reexec"
            | "share"
            | "trust"
            | "logout"
            | "copy"
            | "debug"
            | "exit"
            | "quit"
            | "q"
            | "resume"
            | "new"
            | "tree"
            | "fork"
            | "clone"
            | "session"
            | "agents"
            | "skills"
            | "cost"
            | "price"
            | "shortcuts"
            | "keys"
    )
}

/// Validate a slash command line that takes optional sub-arguments (`/fast`,
/// `/peers`, `/tasks`, `/subagents`) or no arguments at all. Returns
/// `Some(warning)` when the command has invalid/unexpected arguments and must
/// NOT be sent to the model.
pub(crate) fn reject_invalid_typo_command_args(trimmed: &str) -> Option<String> {
    if trimmed.contains('\n') || !trimmed.starts_with('/') || trimmed.starts_with("//") {
        return None;
    }
    let (cmd_word, rest) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
    let arg = rest.trim();
    if arg.is_empty() {
        return None;
    }
    let bare = cmd_word.strip_prefix('/').unwrap_or("");
    if !rejects_extra_args_command(bare) {
        return None;
    }
    match bare.to_ascii_lowercase().as_str() {
        #[cfg(any(unix, windows))]
        "panel" | "tasks" | "subagents" => panel::parse(trimmed)?.err().map(str::to_owned),
        "peers" => {
            let low = arg.to_ascii_lowercase();
            if matches!(low.as_str(), "on" | "enable" | "off" | "disable" | "ui" | "open") {
                None
            } else {
                Some("Usage: /peers [on|off|ui]".to_owned())
            }
        }
        "fast" => {
            let low = arg.to_ascii_lowercase();
            if matches!(
                low.as_str(),
                "off" | "standard" | "auto" | "default" | "none" | "fast" | "ultrafast" | "priority" | "flex" | "spark"
            ) {
                None
            } else {
                Some("Usage: /fast [off|fast|ultrafast|priority|flex|spark]".to_owned())
            }
        }
        "resume" => Some("Usage: /resume, then type to search your saved sessions.".to_owned()),
        _ => Some(format!(
            "Unexpected arguments for \"{cmd_word}\". Type /help to see usage."
        )),
    }
}

pub(crate) const HELP_MARK: &str = "\x1b]typo-help\x07";

/// The `/help` notice laid out for the current width.
/// Starts with a reset: styled rows own their text, also in a terminal without colours.
pub(crate) fn help_notice() -> String {
    format!("\x1b[0m\n{}", notice_block(&slash_help_text()))
}

fn slash_help_text() -> String {
    use std::fmt::Write as _;
    let max_w = terminal_width().saturating_sub(2).max(16);
    let col_w = 24usize;
    // Below 60 columns two columns leave the description too little room: stack
    // each row (command, then its description indented) instead.
    let stacked = max_w < 58;
    let desc_w = if stacked { max_w.saturating_sub(4).max(12) } else { max_w.saturating_sub(col_w + 4).max(16) };
    let mut out = String::new();
    let section = |out: &mut String, title: &str| {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(out, "{}", crate::canvas::bold_accent(title));
    };
    let row = |out: &mut String, cmd: &str, desc: &str| {
        let wrapped = crate::session_picker::wrap_with_hang(desc, "", "", desc_w);
        if stacked {
            let _ = writeln!(out, "  {}", crate::canvas::accent(cmd));
            for line in &wrapped {
                let _ = writeln!(out, "    {}", crate::canvas::muted(line));
            }
            return;
        }
        let pad = " ".repeat(col_w.saturating_sub(crate::width::visible_width(cmd)));
        if let Some(first) = wrapped.first() {
            let _ = writeln!(
                out,
                "  {}{pad}  {}",
                crate::canvas::accent(cmd),
                crate::canvas::muted(first)
            );
        }
        let hang = " ".repeat(col_w + 4);
        for cont in wrapped.iter().skip(1) {
            let _ = writeln!(out, "{hang}{}", crate::canvas::muted(cont));
        }
    };
    section(&mut out, "Sessions, Agents & Peers");
    row(&mut out, "/new", "Start a fresh conversation");
    row(&mut out, "/resume", "Search and reopen saved sessions");
    row(&mut out, "/session", "Session info, token counts and cost");
    row(&mut out, "/usage", "Cost of this session, and FreePi credits");
    row(&mut out, "/context", "How full the conversation is");
    row(&mut out, "/compact", "Shorten the conversation");
    row(&mut out, "/tree", "Browse branches (Shift+L labels one)");
    row(&mut out, "/fork", "Start a new session from an earlier message");
    row(&mut out, "/clone", "Copy this session as it is");
    row(&mut out, "/name <name>", "Name this session");
    row(&mut out, "/export", "Save the session as HTML or JSONL");
    row(&mut out, "/import", "Import a session or project history");
    row(&mut out, "/share", "Share the session as a secret gist");
    row(&mut out, "/preview <file>", "View images, video, audio or 3D");
    row(&mut out, "/skill:<name> [task]", "Use a skill for your task");
    row(&mut out, "/skills", "Browse your skills");
    row(&mut out, "/undo", "Restore project files");
    row(&mut out, "/agents", "List external agents set up here");
    row(&mut out, "/panel [section]", "One screen for agents, changes, schedule, MCP, skills, permissions (Ctrl+R)");
    row(&mut out, "/tasks", "Agents at work now: watch, message, stop");
    row(&mut out, "/workflow", "Manage and run saved workflows");
    row(&mut out, "/shells", "Inspect or stop background commands");
    row(&mut out, "/peers [on|off|ui]", "Message other Typo sessions in this folder");
    row(&mut out, "/fast", "Change the speed tier");
    row(&mut out, "/freehand", "Minimal mode: bash only, editable context");
    row(&mut out, "/hive", "Share this session");
    row(&mut out, "/remote", "Link Telegram");
    row(&mut out, "/d", "Dismiss the yearly recap");
    row(&mut out, "/secret-shield", "Mask secrets before they are sent to FreePi");
    row(&mut out, "/spend-bonus-credits", "Choose when FreePi uses saved credits");
    #[cfg(any(unix, windows))]
    if freepi::byo_enabled() {
        row(&mut out, "/connect", "Add your own provider key");
        row(&mut out, "/disconnect", "Remove that key");
    }
    row(&mut out, "/drive", "Set up Agent Drive, list files, manage recovery");
    section(&mut out, "Tools, Shortcuts & Utilities");
    row(&mut out, "@<file>", "Attach a file");
    row(&mut out, "!<command>", "Run a shell command; the model sees the output");
    row(&mut out, "!!<command>", "Run a shell command the model does not see");
    row(&mut out, "/thinking", "Reasoning level (Shift+Tab cycles it)");
    row(&mut out, "/copy", "Copy the last reply (Ctrl+X)");
    row(&mut out, "/copy-code", "Copy a code block by number or picker");
    row(&mut out, "/mcp", "Add, remove and check MCP servers");
    row(&mut out, "/reload", "Reload settings, skills and context files");
    row(&mut out, "/hooks", "List configured hooks");
    row(&mut out, "/extensions", "List loaded extensions");
    row(&mut out, "/hotkeys", "Show keyboard shortcuts");
    row(&mut out, "/changelog", "Show release notes");
    row(&mut out, "/bug", "Report a bug");
    row(&mut out, "/help", "Show this list");
    row(&mut out, "/permissions [mode]", "Run freely (unrestricted), Ask when risky (auto), Ask me first (ask), Look only (read-only), reload");
    row(&mut out, "/agent", "Choose the role the model plays with you");
    row(&mut out, "/goal", "Run until an objective is verified");
    row(&mut out, "/loop", "Schedule prompts in this session");
    row(&mut out, "/todo", "The task checklist");
    row(&mut out, "/tutorial [topic|off]", "Interactive hands-on tutorial");
    row(&mut out, "/journal [now|off]", "Periodic session journal (/journal html)");
    row(&mut out, "/sound [on|off|max]", "Toggle interface sounds");
    row(&mut out, "/plan <what>", "Plan a change with you first; nothing is built until you say so");
    row(&mut out, "/dream", "Review past sessions. On FreePi use status, apply, discard, --dry-run or --reset");
    row(&mut out, "/tools", "Choose compact, full or hidden tool output in FreePi sessions");
    row(&mut out, "/reload-app", "Restart Typo in place, keeping running agents");
    row(&mut out, "/quit", "Exit Typo (or Ctrl+D on an empty box)");
    if crate::timp::enabled() {
        section(&mut out, "TIMP (TEE Inference)");
        row(&mut out, "/wallet [qr]", "TIMP wallet, balances, proxy health, or QR code");
        row(&mut out, "/proof", "TEE attestation, pinned provider, active channel, and latest receipt");
        row(&mut out, "/keeper", "Settlement keeper telemetry or contract events");
    }
    section(&mut out, "FreePi");
    row(&mut out, "/free [on|off|model]", "Switch between FreePi and your own provider for this session");
    row(&mut out, "/buy-credits", "Top-up packs");
    row(&mut out, "/dashboard", "Your account page");
    row(&mut out, "/redeem", "Redeem a code");
    row(&mut out, "/invite", "Your referral code");
    row(&mut out, "/referrals", "Referral counts and bonuses");
    row(&mut out, "/gift", "Gift codes");
    row(&mut out, "/whats-new", "Typo's version and notices");
    row(&mut out, "/update", "Install the latest version (--check only looks)");
    row(&mut out, "/feedback", "Triage session issues into a shareable doc or prevention skill");
    #[cfg(feature = "self-build")]
    row(&mut out, "/self-build", "Internal self-build mode: auto-fix failures & /feedback via Claude Code");
    row(&mut out, "/close-other-session", "Release another active FreePi session");
    row(&mut out, "/tos", "Terms of Service");
    row(&mut out, "/privacy-policy", "Privacy Policy");
    // Last, because a full screen opens at the end of this.
    section(&mut out, "Quick Start & Appearance");
    row(&mut out, "/provider", "What you connected and what is left; models, keys");
    row(&mut out, "/login", "Connect a provider");
    row(&mut out, "/logout", "Sign out: remove a provider's key or sign-in");
    row(&mut out, "/model", "Choose or add a model");
    row(&mut out, "/favourites", "Choose the models Ctrl+P switches between");
    row(&mut out, "/theme [name]", "Colors (obsidian, freepi, freepi-day, ember, nord, paper, system, dark, light, <light>/<dark>)");
    row(&mut out, "/settings", "Open the settings menu");
    row(&mut out, "/trust", "Manage trust for this project folder");
    let scroll = "More above: scroll up with the mouse wheel, or PgUp in full screen.";
    for line in crate::session_picker::wrap_with_hang(scroll, "", "", max_w) {
        let _ = writeln!(out, "{}", crate::canvas::muted(&line));
    }
    out.trim_end().to_owned()
}

/// The top of the Freepi themes. It stays the same once the conversation starts, and leaves
/// the folder and model to the footer.
fn crew_header(agent: &Agent) -> String {
    use crate::canvas::{accent, bold_accent, muted, warning};
    let (cols, height) = terminal_dimensions();
    let next = if agent.connection.is_some() {
        let help = format!("{} {}", accent("/help"), muted("for commands"));
        let plan = format!("{} {}", accent("/plan"), muted("to plan first"));
        let panel = format!("{} {}", accent("/panel"), muted("to see everything"));
        match cols {
            ..50 => help,
            50..90 => format!("{plan}   {help}"),
            _ => format!("{plan}   {panel}   {help}"),
        }
    } else if has_models(agent) {
        warning("Type /model to choose a model.")
    } else {
        warning("Type /login to connect a provider.")
    };
    let name = format!("\x1b[1mTypo\x1b[22m by {} {}", bold_accent("Freepi"), muted(env!("CARGO_PKG_VERSION")));
    let mut rows = if cols < 62 || height < 18 { Vec::new() } else { crate::crew::logo(agent.settings.fullscreen) };
    if rows.is_empty() {
        return format!("\n  {}  {name}\n      {next}\n", bold_accent("›π"));
    }
    // The first row may hold an image, which cannot share it with text.
    rows.resize(rows.len().max(4), String::new());
    for (row, line) in rows[1..].iter_mut().zip([&name, &next]) {
        let gap = crate::crew::LOGO_WIDTH + 3 - crate::width::visible_width(row).min(crate::crew::LOGO_WIDTH);
        row.push_str(&format!("{}{line}", " ".repeat(gap)));
    }
    format!("\n{}\n", rows.iter().map(|row| format!("  {row}")).collect::<Vec<_>>().join("\n"))
}

/// The welcome card, redrawn to fit `width` columns: borders are drawn again and rows are
/// cut, never wrapped.
fn refit_card(card: &str, width: usize) -> String {
    let inner = width.saturating_sub(5);
    let border = |left: char, right: char| {
        let line = format!("{left}{}{right}", "─".repeat(width.saturating_sub(3)));
        format!(" {}", crate::canvas::border_accent(&line))
    };
    card.split('\n')
        .map(|line| {
            if crate::width::visible_width(line) <= width {
                return line.to_owned();
            }
            if line.contains('╭') {
                return border('╭', '╮');
            }
            if line.contains('╰') {
                return border('╰', '╯');
            }
            match line.split_once('│').and_then(|(_, rest)| rest.rsplit_once('│')) {
                Some((body, _)) => {
                    // Drop the gap before the right border and the padding around the text.
                    let body = body.rfind(' ').map_or(body, |at| &body[..at]);
                    let content = body.replacen(' ', "", 1);
                    format!(" {}", card_row(inner, content.trim_end_matches(' ')))
                }
                None => crate::footer::truncate(line, width, "…"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn builtin_header(agent: &Agent) -> String {
    if crate::crew::enabled() {
        return crew_header(agent);
    }
    let md = markdown::Markdown::for_agent(agent);
    let cols = terminal_width();
    if cols < 52 {
        return format!(
            " {}   {}",
            crate::canvas::bold_accent(&format!("typo {}", env!("CARGO_PKG_VERSION"))),
            agent.connection.as_ref().map_or_else(
                || crate::canvas::warning("No model selected"),
                |c| crate::canvas::success(&printable(&format!("{}/{}", c.provider, c.model)))
            )
        );
    }
    // Inset 1 cell on both sides so the welcome card aligns with the transcript
    // gutter and the scrollbar at col W-1 never overwrites the right border.
    let width = cols.saturating_sub(2);
    let inner = width.saturating_sub(4);
    let top = format!(
        " {}",
        crate::canvas::border_accent(&format!("╭{}╮", "─".repeat(width - 2)))
    );
    let bottom = format!(
        " {}",
        crate::canvas::border_accent(&format!("╰{}╯", "─".repeat(width - 2)))
    );
    let padded_card_row = |content: &str| format!(" {}", card_row(inner, content));

    let home = crate::path_input::home_dir();
    let cwd = crate::footer::format_cwd(&agent.settings.shell.cwd, home.as_deref());
    // From settings.json or an extension, so it may hold control characters.
    let theme_name = agent
        .extension_commands()
        .active_theme()
        .or_else(|| agent.settings.theme.clone())
        .unwrap_or_else(|| {
            if agent.settings.default_obsidian {
                "obsidian".into()
            } else {
                "system".into()
            }
        });
    let theme_name = printable(&theme_name);
    let subtitle = if agent.connection.is_some() {
        "A terminal coding assistant."
    } else if has_models(agent) {
        "Type /model to choose a model."
    } else {
        "Coding assistant. Run /login."
    };
    let model_value = match agent.connection.as_ref() {
        Some(c) => crate::canvas::success(&format!(
            "● {}",
            printable(&format!("{}/{}", if crate::provider_names::shown_name(&c.provider) == crate::provider_names::display_name(&c.provider) { c.provider.clone() } else { crate::provider_names::shown_name(&c.provider) }, c.model))
        )),
        None if has_models(agent) => crate::canvas::warning("none chosen, run /model"),
        None => crate::canvas::warning("not connected, run /login"),
    };
    let theme_value = format!(
        "{}  {}",
        crate::canvas::accent(&theme_name),
        md.paint("dim", "(run /theme to change)")
    );
    let badge_top = crate::canvas::bold_accent("▀█▀ █▄█ █▀█ █▀█");
    let badge_bot = crate::canvas::accent(" █   █  █▀▀ █▄█");
    let welcome = format!(
        "{}  {}",
        crate::canvas::bold_accent("Welcome to Typo!"),
        md.paint("dim", &format!("typo {}", env!("CARGO_PKG_VERSION")))
    );
    let key = |label: &str| md.paint("muted", &format!("{label:<11}"));

    // Most useful first: whole hints drop off the end on a narrow terminal.
    let first = if agent.connection.is_some() {
        ("/model", "switch")
    } else if has_models(agent) {
        ("/model", "choose")
    } else {
        ("/login", "connect")
    };
    let mut hint_bar = String::new();
    let mut used = 0;
    for (name, label) in [
        first,
        ("/help", "commands"),
        ("/tutorial", "tour"),
        ("@", "files"),
        ("!", "shell"),
        ("/panel", "control"),
        ("/provider", "manage"),
        ("/theme", "colors"),
    ] {
        used += name.len() + label.len() + 3;
        if used > width {
            break;
        }
        hint_bar.push_str(&format!(" {} {} ", crate::canvas::accent(name), md.paint("dim", label)));
    }

    let mut rows = vec![
        top,
        padded_card_row(&format!(" {badge_top}   {welcome}")),
        padded_card_row(&format!(" {badge_bot}   {}", md.paint("muted", subtitle))),
        padded_card_row(""),
        // The end of a path names the project, so the start is what gets cut.
        padded_card_row(&format!(" {} {}", key("Directory:"), crate::session_picker::tail_ellipsis(&printable(&cwd), inner.saturating_sub(14)))),
        padded_card_row(&format!(" {} {model_value}", key("Model:"))),
        padded_card_row(&format!(" {} {theme_value}", key("Theme:"))),
        bottom,
        hint_bar,
    ];
    if agent
        .connection
        .as_ref()
        .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider))
        && let Some(banner) = crate::freepi::header::update_banner_if_available(cols)
    {
        rows.push(banner);
    }
    rows.push(String::new());
    rows.join("\n")
}

#[cfg(any(unix, windows))]
fn viewport_messages(agent: &Agent, fullscreen: bool) -> Vec<(bool, String)> {
    agent
        .extension_commands()
        .terminal_header()
        .unwrap_or_else(|| {
            let header = agent.settings.show_startup_header.then(|| builtin_header(agent));
            header
                .map(|header| {
                    if fullscreen && !crate::crew::enabled() {
                        format!("{CARD_MARK}{header}")
                    } else {
                        header
                    }
                })
                .into_iter()
                .collect()
        })
        .into_iter()
        .map(|line| (false, line))
        .chain(startup::details(agent))
        .chain(
            agent
                .settings
                .startup_changelog
                .iter()
                .map(|text| (false, text.clone())),
        )
        .chain(history_text(agent, fullscreen))
        .collect()
}

#[cfg(any(unix, windows))]
fn write_debug_log(
    editor: &mut crate::editor::Editor,
    agent: &Agent,
    fullscreen: bool,
    before: &str,
    after: &str,
) -> Result<(), Error> {
    let (width, height) = editor.dimensions();
    let editor_rows = editor.debug_rows(before, after)?;
    let mut rows = if let Some(scrolled) = editor.scrolled_transcript() {
        scrolled
    } else {
        let sections = viewport_messages(agent, fullscreen);
        let mut rows = Vec::new();
        for (_, section) in sections {
            rows.extend(
                crate::display_rows::display_rows(&section, width.max(1))
                    .into_iter()
                    .map(|row| row.text(&section).to_owned()),
            );
        }
        if fullscreen {
            let hidden = rows
                .len()
                .saturating_sub(height.saturating_sub(editor_rows.len()));
            rows.drain(..hidden);
        }
        rows
    };
    rows.extend(editor_rows);
    let messages = agent
        .session
        .as_ref()
        .map(Session::projected_messages)
        .transpose()?
        .unwrap_or_default();
    let dir = crate::resources::agent_dir()?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("pi-debug.log");
    // The log holds the whole conversation: only its owner may read it.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(&path)?;
    // An existing file keeps its old mode unless it is changed.
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let mut out = io::BufWriter::new(file);
    writeln!(
        out,
        "Debug output at {}",
        crate::session::timestamp(crate::session::millis())
    )?;
    writeln!(out, "Terminal: {width}x{height}")?;
    writeln!(out, "Total lines: {}\n", rows.len())?;
    writeln!(out, "=== All rendered lines with visible widths ===")?;
    for (index, row) in rows.into_iter().enumerate() {
        write!(out, "[{index}] (w={}) ", crate::width::visible_width(&row))?;
        Value::from(row).write(&mut out)?;
        writeln!(out)?;
    }
    writeln!(out, "\n=== Agent messages (JSONL) ===")?;
    for message in messages {
        message.write(&mut out)?;
        writeln!(out)?;
    }
    out.flush()?;
    editor.show_status(&format!("✓ Debug log written\n{}", printable(&path.display().to_string())));
    Ok(())
}

fn show_document(agent: &Agent) {
    if let Some(header) = agent.extension_commands().terminal_header() {
        for line in header {
            println!("{}", crate::width::normalize_terminal_text(&line));
        }
    }
    for (_, section) in startup::details(agent) {
        println!("{}", crate::width::normalize_terminal_text(&section));
    }
    if let Some(notice) = &agent.settings.startup_changelog {
        println!("{notice}");
    }
    show_history(agent, false);
}

fn prepare_startup_changelog(agent: &mut Agent) {
    let resumed = agent.session.as_ref().is_some_and(|session| {
        session.branch_entries().any(|entry| entry["type"] == "message")
    });
    match changelog::startup_outcome(
        agent.settings.last_changelog_version.as_deref(),
        resumed,
        changelog::installed_entries,
    ) {
        changelog::Startup::UpToDate => return,
        changelog::Startup::Record => {}
        changelog::Startup::Display { notes, latest } => {
            agent.settings.startup_changelog = Some(changelog::render_startup(
                &notes,
                &latest,
                agent.settings.collapse_changelog,
                terminal_width(),
            ));
        }
    }
    let version = changelog::current_version();
    agent.settings.last_changelog_version = Some(version.to_owned());
    // Pi continues interactive startup when its settings store cannot save.
    let _ = crate::resources::update_global_settings(|settings| {
        settings["lastChangelogVersion"] = version.into();
        Ok(())
    });
}

fn show_history(agent: &Agent, fullscreen: bool) {
    for (_, text) in history_text(agent, fullscreen) {
        println!("{}", crate::width::normalize_terminal_text(&text));
    }
}

/// What the drawn conversation depends on while a list such as `/tree` is open: the session,
/// the place in it and the window. When none of it changed, the rows drawn before still hold,
/// and laying out a long conversation again would only take time.
#[cfg(any(unix, windows))]
fn drawn_state(agent: &Agent) -> (Option<(Value, Value, usize)>, (usize, usize)) {
    let session = agent.session.as_ref().map(|s| (s.header["id"].clone(), s.leaf_id().clone(), s.transcript.len()));
    (session, terminal_dimensions())
}

#[cfg(any(unix, windows))]
fn populate_history(editor: &mut crate::editor::Editor, agent: &Agent) {
    if let Some(session) = &agent.session {
        let mut path: Vec<_> = session.branch_entries().collect();
        path.reverse();
        for entry in crate::session_message::context_entries(path) {
            if entry["type"] == "message" && entry["message"]["role"] == "user" {
                let text = crate::session_message::user_text(&entry["message"]);
                if transcript::agent_message(&text).is_none() {
                    editor.add_history(&printable(&text));
                }
            }
        }
    }
}

#[cfg(any(unix, windows))]
fn cycle_model(
    agent: &mut Agent,
    direction: crate::model_scope::Direction,
    sink: &Events,
) -> Result<String, Error> {
    // Cycling stays in the same mode. Entering FreePi requires the
    // explicit disclosure in /model or /free. Leaving may incur paid usage.
    let free = agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));
    let mut available = crate::catalog::available(&agent.prompt_resources.providers)?;
    let private = agent.connection.as_ref().is_some_and(|c| c.provider == crate::freepi::PRIVATE_PROVIDER_ID);
    available.retain(|m| m["provider"].as_str().is_some_and(crate::freepi::is_freepi_provider) == free
        && (m["provider"] == crate::freepi::PRIVATE_PROVIDER_ID) == private);
    let current = agent
        .connection
        .as_ref()
        .map_or(&Value::Null, |c| &c.descriptor);
    if let Some((next, level)) =
        crate::model_scope::cycle(&available, &agent.scope, current, direction)
    {
        let notice = if free { freepi_switch_notice(agent, next) } else { None };
        for event in agent.switch_model(next, level, "cycle")? {
            agent.session_event(event, sink)?;
        }
        let name = next["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or(next["id"].as_str())
            .unwrap_or("");
        let thinking = if next["reasoning"] == true && agent.thinking() != "off" {
            format!(" (thinking: {})", agent.thinking())
        } else {
            String::new()
        };
        let label = if free { crate::freepi::credits::switch_label(next) } else { printable(name) };
        let notice = notice.map(|notice| format!("\n{notice}")).unwrap_or_default();
        Ok(format!("Switched to {label}{thinking}{notice}"))
    } else if agent.scope.is_empty() {
        Ok("Only one model available".into())
    } else {
        Ok("Only one model in scope".into())
    }
}

pub fn run(
    mut agent: Agent,
    args: &Args,
    prompts: Vec<String>,
    mut images: Vec<Value>,
    migrated_credentials: &[String],
) -> Result<(), Error> {
    #[cfg(windows)]
    let _console = crate::windows_console::VirtualTerminalOutput::enable();
    let _usage = crate::plan_usage::Open;
    if io::IsTerminal::is_terminal(&io::stdin()) && io::IsTerminal::is_terminal(&io::stdout()) {
        crate::claude_code::user_can_answer();
    }
    #[cfg(any(unix, windows))]
    let mut fullscreen = args
        .tui_mode
        .as_deref()
        .map_or(agent.settings.fullscreen, |m| m == "fullscreen");
    #[cfg(any(unix, windows))]
    {
        agent.settings.fullscreen = fullscreen;
    }
    #[cfg(not(any(unix, windows)))]
    let fullscreen = false;
    #[cfg(any(unix, windows))]
    {
        agent.set_interactive_prompt_available(true);
    }
    struct InteractiveGuard;
    impl Drop for InteractiveGuard {
        fn drop(&mut self) {
            #[cfg(any(unix, windows))]
            crate::freepi::dream::stop();
            crate::media::clear();
            crate::media_file::clear_pastes();
            crate::freepi::rooms::stop();
            crate::freepi::recap::shutdown(true);
            crate::freepi::shield::clear_all();
            crate::freepi::video_notify::stop();
            crate::sound::set_interactive(false);
        }
    }
    crate::sound::set_interactive(true);
    let _interactive_guard = InteractiveGuard;
    crate::sound::set_level(agent.settings.sound);
    crate::sound::play(crate::sound::Cue::Bloom);
    let binary_fp = crate::hot_reload::BinaryFingerprint::capture_current();
    agent.binary_fingerprint = binary_fp.clone();
    crate::auto_update::start(crate::auto_update::Mode::resolve(agent.settings.auto_update.as_deref()));
    let mut binary_update_notified = false;
    let handoff_state = args
        .reload_handoff
        .as_deref()
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os(crate::hot_reload::ENV_HANDOFF).map(std::path::PathBuf::from))
        .and_then(|p| crate::hot_reload::HandoffState::take_from_path(&p));
    let mut handoff_notice: Option<String> = None;
    let mut handoff_draft: Option<String> = None;
    let mut handoff_continue: Option<String> = None;
    if let Some(handoff) = handoff_state {
        agent.reload_window = crate::hot_reload::ReloadWindow::from_handoff(
            handoff.reload_count_window,
            handoff.reload_window_start_ms,
        );
        if let Some(ref mode_name) = handoff.active_agent {
            let _ = agent.set_active_agent(Some(mode_name));
        }
        if let Some(ref coord_name) = handoff.active_coordinator {
            let _ = agent.set_active_coordinator(Some(coord_name), None);
        }
        #[cfg(feature = "self-build")]
        if handoff.self_build_enabled {
            agent.self_build.set_enabled(true);
        }
        let surviving = if let Some(ref sa_path) = handoff.subagent_state_path {
            let model = agent
                .connection
                .as_ref()
                .map(|c| format!("{}/{}", c.provider, c.model));
            agent.subagents.reattach_session(sa_path, model).unwrap_or(0)
        } else {
            0
        };
        let reason_part = if handoff.reload_reason.is_empty() {
            String::new()
        } else {
            format!(" · {}", handoff.reload_reason)
        };
        let sub_part = if surviving > 0 {
            format!(
                " · {surviving} subagent{} survived",
                if surviving == 1 { "" } else { "s" }
            )
        } else {
            String::new()
        };
        handoff_notice = Some(crate::canvas::success(&format!(
            "↻ Harness hot-reloaded{reason_part}{sub_part}"
        )));
        if let Some(saved) = &handoff.scheduled {
            *agent.crons.lock().unwrap() = crate::tasks_loop::CronScheduler::from_handoff(saved);
        }
        if let Some(saved) = &handoff.documents {
            agent.doc_panel.restore_handoff(saved);
        }
        if !handoff.composer_draft.is_empty() {
            handoff_draft = Some(handoff.composer_draft);
        }
        handoff_continue = handoff.continue_prompt;
    }
    #[cfg(any(unix, windows))]
    if handoff_notice.is_none() && prompts.is_empty() && !args.no_context_files {
        if let Err(error) = crate::freepi::shield_prompt::maybe_prompt(&agent) {
            eprintln!("Secret Shield preference unchanged. {}", strip_ansi_and_controls(&error.to_string(), false));
        }
    }
    #[cfg(any(unix, windows))]
    let mut editor = crate::editor::Editor::open(if fullscreen {
        crate::terminal::Mode::FullscreenEditor
    } else {
        crate::terminal::Mode::InlineEditor
    })?;
    editor.set_subagents(agent.subagents.clone());
    editor.set_tasks_and_crons(agent.todos.clone(), agent.goal.clone(), agent.crons.clone());
    editor.set_aside(agent.aside.clone());
    let idle_aside_ctx = agent.aside_runtime_context(None);
    crate::aside::register_fast_context(agent.aside.config(), idle_aside_ctx.clone());
    editor.set_aside_idle_context(idle_aside_ctx);
    editor.set_doc_panel(agent.doc_panel.clone());
    editor.query_terminal_colors()?;
    editor.wait_for_terminal_colors()?;
    let theme_markdown = markdown::Markdown::for_agent(&agent);
    agent.doc_panel.set_markdown_theme(theme_markdown.clone());
    editor.set_scrollbar(
        agent.settings.fullscreen_scrollbar,
        theme_markdown.scrollbar_styles(),
    );
    editor.set_search_styles(theme_markdown.search_styles());
    editor.set_border_color(crate::canvas::border_pair());
    editor.media_images = transcript::Images::for_agent(&agent);
    editor.freepi_mode = freepi::active(&agent);
    editor.set_padding_x(agent.settings.editor_padding_x);
    editor.set_bottom_margin(agent.settings.fullscreen_bottom_margin);
    editor.set_show_hardware_cursor(agent.settings.show_hardware_cursor);
    editor.set_copy_on_select(agent.settings.fullscreen_copy_on_select);
    editor.set_wheel_scroll_lines(agent.settings.fullscreen_wheel_scroll_lines);
    if !migrated_credentials.is_empty() {
        println!(
            "Migrated credentials to auth.json: {}",
            migrated_credentials.join(", ")
        );
    }
    let project_dir = agent.prompt_resources.project_files_trusted.then(|| agent.settings.shell.cwd.join(".pi"));
    show_model_config_error(fullscreen, agent.permissions.settings_problem.as_deref(), &agent.prompt_resources.providers, &agent.settings.theme_files, project_dir.as_deref())?;
    for problem in crate::start_problems(&agent) {
        let problem = crate::canvas::warning(&printable(&problem));
        if fullscreen { emit_notice(true, problem) } else { eprintln!("{problem}") }
    }
    if agent.settings.show_startup_details && !agent.scope.is_empty() {
        let models = agent
            .scope
            .iter()
            .map(|entry| {
                let id = entry.model["id"].as_str().unwrap_or("");
                entry
                    .level
                    .map_or_else(|| id.to_owned(), |level| format!("{id}:{level}"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        #[cfg(any(unix, windows))]
        let key = editor.model_cycle_label();
        #[cfg(not(any(unix, windows)))]
        let key = "";
        let hint = if key.is_empty() {
            String::new()
        } else {
            format!(" ({key} to cycle)")
        };
        println!("Model scope: {}{hint}", printable(&models));
    }
    if !fullscreen && agent.settings.show_startup_header {
        println!("{}", builtin_header(&agent));
    }
    if !fullscreen {
        for (_, section) in startup::details(&agent) {
            println!("{section}");
        }
    }
    prepare_startup_changelog(&mut agent);
    if !fullscreen && let Some(notice) = &agent.settings.startup_changelog {
        println!("{notice}");
    }
    if agent.session.is_none() {
        agent.session = Some(Session::memory(args.session_id.as_deref())?);
    }
    let mut sink = Events::terminal(
        fullscreen,
        agent.settings.hide_thinking,
        agent.settings.show_cache_miss_notices,
    );
    #[cfg(any(unix, windows))]
    if fullscreen
        && agent.settings.theme.is_none()
        && !crate::resources::agent_dir().is_ok_and(|dir| {
            let p = dir.join("settings.json");
            p.exists()
                && crate::resources::config(&dir, "settings.json")
                    // A theme that is not a name is reported; choosing one here would overwrite it.
                    .map(|v| !v.is_object() || !v["theme"].is_null())
                    .unwrap_or(true)
        })
        && args.tui_mode.is_none()
        && args.use_theme.is_none()
        && args.session.is_none()
        && args.session_dir.is_none()
        && !args.continue_session
        && !args.resume
        && !args.no_session
        && !args.offline
        && args.extension.is_empty()
        && args.model.is_none()
        && args.provider.is_none()
        && prompts.is_empty()
        && std::env::var_os("PI_CODING_AGENT_DIR").is_none()
        && std::env::var_os("TYPO_SKIP_ONBOARDING").is_none()
    {
        if let Err(error) = settings::onboarding_theme(&mut agent, &sink) {
            eprintln!("{}", printable(&error.to_string()));
        }
        let refreshed = markdown::Markdown::for_agent(&agent);
        agent.doc_panel.set_markdown_theme(refreshed.clone());
        editor.set_scrollbar(
            agent.settings.fullscreen_scrollbar,
            refreshed.scrollbar_styles(),
        );
        editor.set_search_styles(refreshed.search_styles());
        editor.set_border_color(crate::canvas::border_pair());
    }
    #[cfg(any(unix, windows))]
    if let Err(error) = ask_how_to_work(&mut agent, handoff_notice.is_some()) {
        eprintln!("{}", printable(&error.to_string()));
    }
    #[cfg(any(unix, windows))]
    if fullscreen && prompts.is_empty() && !agent.has_conversation_turns() && !crate::modal::quit_requested() {
        // Loads the theme colours the card asks about.
        markdown::Markdown::for_agent(&agent);
        crate::crew::show_release()?;
    }
    #[cfg(any(unix, windows))]
    populate_history(&mut editor, &agent);
    #[cfg(any(unix, windows))]
    if fullscreen {
        editor.show_initial_transcript(viewport_messages(&agent, fullscreen))?;
        flush_notices(&mut editor);
    } else {
        show_history(&agent, fullscreen);
    }
    #[cfg(not(any(unix, windows)))]
    show_history(&agent, fullscreen);
    // Fetch fd and rg if needed. Without this, search silently depends on the user's
    // PATH even though Pi provisions its own copies.
    crate::tools_manager::ensure_interactive();
    // SIGTERM/SIGHUP: upstream disposes the session (session_shutdown) before
    // restoring the terminal and exits 0. Keep the handle alive until the
    // editor has been dropped below; the cell tracks cancel replacement.
    #[cfg(unix)]
    let signal_cancel = std::sync::Arc::new(std::sync::Mutex::new(sink.cancel.clone()));
    #[cfg(unix)]
    let _signal_handle =
        crate::terminal::install_signal_handler(signal_cancel.clone(), false)?;
    BETWEEN_TURNS.set(BetweenTurns::Yes);
    agent.session_event(
        json::object! {"type":"session_start",reason:"startup"},
        &sink,
    )?;
    crate::catalog::refresh_background(&agent.prompt_resources.providers, args.offline);
    #[cfg(any(unix, windows))]
    {
        editor.set_widget_host(agent.extension_commands().widget_host());
        if editor.sync_header() {
            editor.update_header(viewport_messages(&agent, fullscreen))?;
        }
    }
    #[cfg(not(any(unix, windows)))]
    let mut input = io::stdin().lock();
    let mut initial = prompts.into_iter();
    let mut decisions = TrustDecisions::new();
    // A command submitted mid-turn runs as soon as the turn is over.
    let mut pending_commands = std::collections::VecDeque::<String>::new();
    // The ones entered while a turn ran, which the inline chat has not shown yet.
    let mut entered_lines = Vec::<String>::new();
    #[cfg(any(unix, windows))]
    let mut herdr = None::<crate::freepi::herdr::Reporter>;
    if let Some(source) = &args.import_source {
        pending_commands.push_back(format!("/import {source}"));
    }
    #[cfg(any(unix, windows))]
    let mut idle_plan: Option<crate::idle_compaction::Plan> = None;
    if agent.args.permission_mode.is_none() {
        keep_mode(&mut agent, fullscreen);
        #[cfg(any(unix, windows))]
        flush_notices(&mut editor);
    }
    if let Some(draft) = handoff_draft {
        sink.edit_draft(crate::events::EditorChange::Set(draft));
    }
    if let Some(cont) = handoff_continue {
        pending_commands.push_back(continuation_as_prompt(cont));
    }
    // The first-run choice leads straight to connecting that provider.
    if agent.connection.is_none()
        && let Some(provider) = crate::startup_session::FIRST_RUN.get()
    {
        pending_commands.push_back(format!("/login {provider}").trim_end().to_owned());
    }
    if pending_commands.is_empty()
        && initial.len() == 0
        && !agent.has_conversation_turns()
        && agent.connection.is_some()
        && agent
            .active_agent
            .as_ref()
            .is_some_and(|m| m.name.eq_ignore_ascii_case("tutorial"))
    {
        pending_commands.push_back(
            "Start the Typo interactive tutorial and show me the track menu.".to_owned(),
        );
    } else if pending_commands.is_empty()
        && initial.len() == 0
        && !agent.has_conversation_turns()
        && agent.active_agent.is_none()
        && !agent.freehand.enabled
        && !args.resume
        && !args.continue_session
    {
        if let Ok(agent_dir) = crate::resources::agent_dir() {
            let marker = agent_dir.join(".tutorial-offered");
            let current = agent.session.as_ref().map(|s| s.path.clone());
            let earlier = crate::session_list::scan(args, false).ok().and_then(|items| {
                items.into_iter().find(|i| i.message_count > 0 && Some(&i.path) != current.as_ref())
            });
            let resume = earlier.map(|item| {
                // A `/plan` or skill message is saved expanded: name it as it was typed.
                let typed = crate::tasks_loop::goal_label_flat(&item.first);
                let title = if !item.name.is_empty() { &item.name } else { typed.as_ref().unwrap_or(&item.first) };
                let title = crate::session_list::clean(title.lines().next().unwrap_or(""));
                format!(
                    "{} {}",
                    crate::canvas::accent("Type /resume to continue"),
                    // Cut where the line is drawn, so a resize keeps it on one line.
                    crate::canvas::muted(&format!("\"{}\"", title.trim()))
                )
            });
            // The tour needs a model, so it is not offered before there is one.
            if resume.is_some() || (!marker.exists() && agent.connection.is_some()) {
                if let Some(parent) = marker.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&marker, "1\n");
                let tip = resume.unwrap_or_else(|| {
                    format!(
                        "{} {}",
                        crate::canvas::accent("First time in Typo?"),
                        crate::canvas::muted("Type /tutorial for a hands-on tour.")
                    )
                });
                #[cfg(any(unix, windows))]
                if fullscreen {
                    editor.show_status(&format!("{TIP_MARK}{tip}"));
                } else {
                    println!("{}", cut_tip(&format!(" {tip}"), terminal_width().saturating_sub(1)));
                }
                #[cfg(not(any(unix, windows)))]
                println!(" {tip}");
            }
        }
    }
    if let Some(notice) = handoff_notice {
        #[cfg(any(unix, windows))]
        if fullscreen {
            editor.show_status(&notice);
        } else {
            println!(" {notice}");
        }
        #[cfg(not(any(unix, windows)))]
        println!(" {notice}");
    }
    #[cfg(any(unix, windows))]
    freepi::tell_cut_off(&agent, fullscreen);
    #[cfg(any(unix, windows))]
    let mut dream_tips = crate::freepi::dream::Suggestions::default();
    let mut last_journal_tick = std::time::Instant::now();
    // The message held back because its `@path` names no file; sent if submitted again.
    #[cfg(any(unix, windows))]
    let mut unsent_path: Option<String> = None;
    // The message kept in the box while a provider was being connected.
    let mut kept_message: Option<String> = None;
    let mut asked_to_connect = false;
    // A line held because it looked like a mistyped command; Enter again sends it.
    let mut held_command: Option<String> = None;
    let mut last_journal_entry = agent.session.as_ref().map(|s| s.leaf_id().clone());
    let journal_bg_notice: std::sync::Arc<std::sync::Mutex<Option<(std::path::PathBuf, String)>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    crate::modal::first_start_over();
    while !sink.shutdown_requested() && crate::terminal::process_signal() == 0 && !crate::modal::quit_requested() {
        // Also what the start hooks, or a hook on a message that was not sent, said.
        #[cfg(any(unix, windows))]
        show_kept_notices(&mut editor, &agent, fullscreen)?;
        if let Ok(mut slot) = journal_bg_notice.lock()
            && let Some((path, msg)) = slot.take()
            && agent.session.as_ref().is_some_and(|s| s.path == path)
        {
            #[cfg(any(unix, windows))]
            if fullscreen {
                editor.show_status(&msg);
            } else {
                println!(" {msg}");
            }
            #[cfg(not(any(unix, windows)))]
            println!(" {msg}");
        }
        {
            let jcfg = crate::journal::JournalConfig::load();
            if jcfg.enabled && !crate::resources::offline(args.offline)
                && let Some(session) = agent.session.as_ref()
                && !session.path.as_os_str().is_empty()
                && let Some(conn) = agent.connection.as_ref()
                && last_journal_entry.as_ref() != Some(session.leaf_id())
                && last_journal_tick.elapsed()
                    >= std::time::Duration::from_secs(jcfg.interval_minutes.saturating_mul(60))
            {
                last_journal_tick = std::time::Instant::now();
                last_journal_entry = Some(session.leaf_id().clone());
                let path = session.path.clone();
                let providers = agent.prompt_resources.providers.clone();
                let (provider, model) = (conn.provider.clone(), conn.model.clone());
                let notice_slot = std::sync::Arc::clone(&journal_bg_notice);
                let win_label = format!("{}m", jcfg.interval_minutes);
                let win_ms = Some(jcfg.interval_minutes.saturating_mul(60_000));
                std::thread::spawn(move || {
                    let stats = crate::journal::collect_for_provider(&path, win_ms, &provider);
                    if stats.turns == 0 {
                        return;
                    }
                    if let Ok((summary, _)) = crate::journal::generate_and_save(
                        stats,
                        &win_label,
                        None,
                        &jcfg,
                        Some(&provider),
                        Some((&provider, &model)),
                        &providers,
                        &crate::provider::Cancellation::default(),
                    ) && let Ok(mut slot) = notice_slot.lock()
                    {
                        let msg = crate::canvas::muted(&format!(
                            "Journal updated ({}) — {} · run /journal to view",
                            summary.model_used, summary.headline
                        ));
                        *slot = Some((path, msg));
                    }
                });
            }
        }
        if !binary_update_notified
            && !crate::auto_update::active()
            && crate::hot_reload::newer_binary(binary_fp.as_ref(), false).is_some()
        {
            binary_update_notified = true;
            let note = crate::canvas::muted(
                "↻ New typo binary ready on disk · run /reload to switch without losing your session or subagents",
            );
            #[cfg(any(unix, windows))]
            if fullscreen {
                editor.show_status(&note);
            } else {
                println!(" {note}");
            }
            #[cfg(not(any(unix, windows)))]
            println!(" {note}");
        }
        if !crate::auto_update::active()
            && let Some(update) = crate::auto_update::take_notice()
        {
            let note = crate::canvas::muted(&update);
            #[cfg(any(unix, windows))]
            if fullscreen {
                editor.show_status(&note);
            } else {
                println!(" {note}");
            }
            #[cfg(not(any(unix, windows)))]
            println!(" {note}");
        }
        #[cfg(any(unix, windows))]
        if let Some(tip) = dream_tips.check(&agent, args) {
            if fullscreen { editor.show_status(tip); } else { println!(" {tip}"); }
        }
        agent.run_triggered_messages(&mut sink)?;
        if agent.prompt_resources.resolved_project_trust {
            decisions
                .entry(agent.settings.shell.cwd.clone())
                .or_insert(agent.prompt_resources.trusted);
        }
        #[cfg(any(unix, windows))]
        if freepi::active(&agent) {
            if let Some(reporter) = &herdr {
                reporter.switch(agent.session.as_ref());
            } else {
                herdr = crate::freepi::herdr::Reporter::start(agent.session.as_ref());
            }
        } else {
            herdr = None;
            crate::freepi::dream::stop();
            if crate::freepi::video_notify::active() {
                crate::freepi::video_notify::stop();
            }
            crate::freepi::rooms::stop();
            crate::freepi::recap::shutdown(false);
        }
        #[cfg(any(unix, windows))]
        if let Some(asked) = panel::take_asked() {
            pending_commands.push_back(asked);
        }
        // The panel was open when a turn or a scheduled prompt took over: go back to it.
        #[cfg(any(unix, windows))]
        if pending_commands.is_empty()
            && initial.len() == 0
            && panel::kept()
            && !agent.crons.lock().unwrap().has_due(crate::session::millis())
        {
            pending_commands.push_back("/panel".to_owned());
        }
        // A turn that failed to start took none of them.
        #[cfg(any(unix, windows))]
        for line in std::mem::take(&mut editor.waiting_lines).into_iter().rev() {
            pending_commands.push_front(line);
        }
        let initial_prompt = if pending_commands.is_empty() { initial.next() } else { None };
        let mut run_as_shell = false;
        // A prompt from the command line is text for the model, even when it starts with `!`.
        let from_command_line = initial_prompt.is_some();
        let line = match initial_prompt {
            Some(prompt) => prompt,
            None => {
                #[cfg(not(any(unix, windows)))]
                let draft = {
                    let mut draft = String::new();
                    for change in sink.take_editor_changes() {
                        match change {
                            crate::events::EditorChange::Set(text) | crate::events::EditorChange::Restore { text, .. } => draft = text,
                            crate::events::EditorChange::Paste(text) => draft.push_str(&text),
                        }
                    }
                    if !draft.is_empty() {
                        println!(
                            "Draft (Enter to submit, or type a replacement):\n{}",
                            printable(&draft)
                        );
                    }
                    draft
                };
                io::stdout().flush()?;
                #[cfg(any(unix, windows))]
                {
                    let markdown = markdown::Markdown::for_agent(&agent);
                    editor.set_scrollbar(
                        agent.settings.fullscreen_scrollbar,
                        markdown.scrollbar_styles(),
                    );
                    editor.set_search_styles(markdown.search_styles());
                    editor.set_border_color(crate::canvas::border_pair());
                    editor.media_images = transcript::Images::for_agent(&agent);
                    editor.freepi_mode = freepi::active(&agent);
                    editor.set_padding_x(agent.settings.editor_padding_x);
                    editor.set_bottom_margin(agent.settings.fullscreen_bottom_margin);
                    editor.set_show_hardware_cursor(agent.settings.show_hardware_cursor);
                    editor.set_copy_on_select(agent.settings.fullscreen_copy_on_select);
                    editor.set_wheel_scroll_lines(agent.settings.fullscreen_wheel_scroll_lines);
                    editor.markdown = Some(markdown);
                    editor.commands = crate::editor_completion::Catalog::load(&agent);
                    editor.set_shortcuts(&agent.extension_commands().shortcuts);
                    editor.set_widget_host(agent.extension_commands().widget_host());
                    editor.set_subagents(agent.subagents.clone());
                    editor.agent_turns = agent.connection.is_some() && !crate::resources::offline(args.offline);
    editor.set_tasks_and_crons(agent.todos.clone(), agent.goal.clone(), agent.crons.clone());
    editor.set_aside(agent.aside.clone());
    let idle_aside_ctx = agent.aside_runtime_context(None);
    crate::aside::register_fast_context(agent.aside.config(), idle_aside_ctx.clone());
    editor.set_aside_idle_context(idle_aside_ctx);
    editor.set_doc_panel(agent.doc_panel.clone());
                    editor.set_footer(crate::footer::Footer::from_agent(&agent));
                }
                // Built-in help only emits a notice. When it is the last queued
                // command, send it with the resumed draft instead of clearing the
                // screen separately. Extension commands own their own terminal I/O.
                #[cfg(any(unix, windows))]
                if !fullscreen && initial.len() == 0 && pending_commands.len() == 1
                    && pending_commands.front().is_some_and(|line| builtin_help(line, &agent))
                {
                    pending_commands.pop_front();
                    editor.queue_line(&notice_block(&slash_help_text()));
                }
                #[cfg(any(unix, windows))]
                if asked_to_connect && agent.connection.is_some() {
                    asked_to_connect = false;
                    editor.drop_status("Connect a provider to send");
                }
                #[cfg(any(unix, windows))]
                let edited = if let Some(command) = pending_commands.pop_front() {
                    // No prompt draw follows: clear a finished turn's frame
                    // before the command prints where it stood.
                    editor.flush_erase();
                    if let Some(at) = entered_lines.iter().position(|line| *line == command) {
                        entered_lines.remove(at);
                        if !command.starts_with('/') {
                            editor.echo_line(&command)?;
                        }
                    }
                    Some(command)
                } else {
                    // The event callback borrows `sink` mutably.
                    let shutdown = sink.shutdown_handle();
                    let typed_line = editor.read(
                    sink.take_editor_changes(),
                    &agent.settings.external_editor.clone(),
                    || shutdown.load(std::sync::atomic::Ordering::Relaxed) || crate::terminal::process_signal() != 0 || panel::asked(),
                    agent.cache_warmer.monitor(),
                    idle_plan.as_ref().map(|plan| plan.window),
                    |editor, event, before, after| {
                        if event == crate::terminal::EditorEvent::Debug
                            && let Err(error) =
                                write_debug_log(editor, &agent, fullscreen, &before, &after)
                        {
                            eprintln!(
                                "Could not write debug log: {}",
                                printable(&error.to_string())
                            );
                        }
                        sink.set_editor_cursor(before.clone(), after.clone());
                        match event {
                            crate::terminal::EditorEvent::Debug => {}
                            crate::terminal::EditorEvent::RoomActivity => {
                                let idle = before.is_empty() && after.is_empty() && images.is_empty();
                                if let Err(error) = freepi::room_activity(&mut agent, editor, idle) {
                                    editor.show_status(&printable(&error.to_string()));
                                }
                            }
                            crate::terminal::EditorEvent::DreamActivity => {
                                let idle = before.is_empty() && after.is_empty() && images.is_empty();
                                match crate::freepi::dream::poll(&agent, idle) {
                                    Ok(Some(message)) => editor.show_status(&strip_ansi_and_controls(&message, true)),
                                    Ok(None) => {}
                                    Err(error) => editor.show_status(&printable(&error.to_string())),
                                }
                            }
                            crate::terminal::EditorEvent::PasteImage => {
                                match crate::clipboard_image::paste_changes(&before, &after) {
                                    Ok(changes) => {
                                        for change in changes {
                                            sink.edit_draft(change);
                                        }
                                    }
                                    Err(error) => eprintln!(
                                        "{}",
                                        printable(&format!(
                                            "Failed to paste from clipboard: {error}"
                                        ))
                                    ),
                                }
                            }
                            crate::terminal::EditorEvent::Shortcut(index) => {
                                // The last prompt may have been stopped, and its signal with it.
                                let cancel = crate::provider::Cancellation::default();
                                let ran = run_extension("Running a shortcut · Esc to stop", &cancel, || {
                                    agent.extension_shortcut(index, &cancel, &sink)
                                });
                                if let Err(error) = ran {
                                    editor.show_status(&if cancel.aborted() {
                                        "Stopped the shortcut".to_owned()
                                    } else {
                                        printable(&error.to_string())
                                    });
                                }
                            }
                            crate::terminal::EditorEvent::SessionCommand(_)
                            | crate::terminal::EditorEvent::DoubleEscape => {
                                let name = match event {
                                    crate::terminal::EditorEvent::SessionCommand(name) => {
                                        Some(name)
                                    }
                                    // Someone leaving menus with Esc has nothing to go back to yet.
                                    _ if !agent.has_conversation_turns() => None,
                                    _ => match agent.settings.double_escape_action.as_str() {
                                        "none" => None,
                                        "fork" => Some("/fork"),
                                        _ => Some("/tree"),
                                    },
                                };
                                let Some(name) = name else {
                                    return sink.take_editor_changes();
                                };
                                let previous_id =
                                    agent.session.as_ref().map(|s| s.header["id"].clone());
                                let drawn_before = drawn_state(&agent);
                                let result = if name == "/tree" {
                                    let cursor = sink.editor_context();
                                    let has_draft = ["before", "after"].iter().any(|k| {
                                        cursor[*k].as_str().is_some_and(|s| !s.trim().is_empty())
                                    });
                                    tree::run(&mut agent, &sink, has_draft).map(|()| true)
                                } else {
                                    command(
                                        name,
                                        &mut agent,
                                        args,
                                        &mut decisions,
                                        fullscreen,
                                        &sink,
                                    )
                                };
                                if sink.cancel.aborted() {
                                    sink.cancel = Default::default();
                                    #[cfg(unix)]
                                    {
                                        *signal_cancel.lock().unwrap() = sink.cancel.clone();
                                    }
                                }
                                if let Err(error) = result {
                                    if fullscreen {
                                        let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                                        editor.show_status(&crate::canvas::error(&printable(&error.to_string())));
                                    } else {
                                        eprintln!("{}", printable(&error.to_string()));
                                    }
                                } else if fullscreen {
                                    if matches!(name, "/resume" | "/tree") && drawn_state(&agent) == drawn_before {
                                        editor.mark_viewport_dirty();
                                    } else {
                                        let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                                    }
                                    flush_notices(editor);
                                }
                                if agent.session.as_ref().map(|s| &s.header["id"])
                                    != previous_id.as_ref()
                                {
                                    populate_history(editor, &agent);
                                    editor
                                        .set_widget_host(agent.extension_commands().widget_host());
                                    editor.set_shortcuts(&agent.extension_commands().shortcuts);
                                    let _ = show_kept_notices(editor, &agent, fullscreen);
                                }
                            }
                            crate::terminal::EditorEvent::ToggleThinking
                            | crate::terminal::EditorEvent::ExpandTools => {
                                let changed = (|| -> Result<(), Error> {
                                    let status = if matches!(
                                        event,
                                        crate::terminal::EditorEvent::ToggleThinking
                                    ) {
                                        let hidden = !agent.settings.hide_thinking;
                                        let settings =
                                            crate::resources::update_global_settings(|s| {
                                                s["hideThinkingBlock"] = hidden.into();
                                                Ok(())
                                            })?;
                                        agent.settings.hide_thinking = hidden;
                                        agent.extension_commands().settings_changed(
                                            settings,
                                            &[&["hideThinkingBlock"]],
                                        )?;
                                        if hidden {
                                            "Thinking blocks: hidden"
                                        } else {
                                            "Thinking blocks: visible"
                                        }
                                    } else {
                                        let expanded = !agent
                                            .settings
                                            .transcript_display
                                            .lock()
                                            .unwrap()
                                            .expanded;
                                        agent.set_tools_expanded(expanded)?;
                                        if expanded {
                                            "Tool output: expanded"
                                        } else {
                                            "Tool output: collapsed"
                                        }
                                    };
                                    editor.redraw_transcript(viewport_messages(&agent, fullscreen))?;
                                    crate::sound::play_max(crate::sound::Cue::Toggle);
                                    // The final viewport repaint must include the notice
                                    // in both modes, or it can paint over a printed line.
                                    editor.show_status(status);
                                    Ok(())
                                })();
                                if let Err(e) = changed {
                                    editor.print_error(&printable(&e.to_string()));
                                }
                            }
                            crate::terminal::EditorEvent::UpdateReady => {
                                let note = crate::auto_update::take_notice().unwrap_or_else(|| {
                                    "↻ New typo binary ready on disk · run /reload to switch without losing your session or subagents".to_owned()
                                });
                                let note = crate::canvas::muted(&note);
                                if fullscreen {
                                    editor.show_status(&note);
                                } else {
                                    println!(" {note}");
                                }
                            }
                            crate::terminal::EditorEvent::IdleCompaction => {
                                // A switch, branch edit or changed setting invalidates the timer.
                                if let Some(plan) = idle_plan.take()
                                    && Some(plan) == crate::idle_compaction::Plan::for_turn(&agent)
                                {
                                    let cancel = sink.cancel.clone();
                                    let compacted = cancellable(&cancel, || agent.compact_idle(&sink));
                                    if cancel.aborted() {
                                        sink.cancel = Default::default();
                                        #[cfg(unix)]
                                        {
                                            *signal_cancel.lock().unwrap() = sink.cancel.clone();
                                        }
                                    }
                                    match compacted {
                                        Ok(Some(path)) => editor.show_status(&format!(
                                            "Compacted idle context. Work log saved to {}", printable(&path)
                                        )),
                                        Ok(None) => {}
                                        Err(error) => editor.show_status(&format!(
                                            "Idle compaction failed. {}", printable(&error.to_string())
                                        )),
                                    }
                                }
                            }
                            crate::terminal::EditorEvent::CacheWarmed => {
                                if let Err(e) = agent.publish_cache_warms(&sink) {
                                    eprintln!("{}", printable(&e.to_string()));
                                }
                            }
                            crate::terminal::EditorEvent::RefreshHeader => {
                                // A live view only needs its messages replaced; the
                                // editor then draws it with the prompt in one frame.
                                if editor.has_viewport() {
                                    editor.replace_header(viewport_messages(&agent, fullscreen));
                                } else if let Err(e) =
                                    editor.update_header(viewport_messages(&agent, fullscreen))
                                {
                                    editor.print_error(&printable(&e.to_string()));
                                }
                            }
                            crate::terminal::EditorEvent::TerminalColors => {
                                let markdown = markdown::Markdown::for_agent(&agent);
                                editor.set_scrollbar(
                                    agent.settings.fullscreen_scrollbar,
                                    markdown.scrollbar_styles(),
                                );
                                editor.set_border_color(crate::canvas::border_pair());
                                editor.markdown = Some(markdown);
                                editor.set_footer(crate::footer::Footer::from_agent(&agent));
                                if fullscreen
                                    && let Err(e) =
                                        editor.redraw_transcript(viewport_messages(&agent, fullscreen))
                                {
                                    eprintln!("{}", printable(&e.to_string()));
                                }
                            }
                            crate::terminal::EditorEvent::RefreshTranscript => {
                                if let Err(e) = editor.redraw_transcript_keeping_notes(viewport_messages(&agent, fullscreen))
                                {
                                    editor.print_error(&printable(&e.to_string()));
                                }
                            }
                            crate::terminal::EditorEvent::LoadTranscript => {
                                editor.set_transcript(viewport_messages(&agent, fullscreen));
                            }
                            crate::terminal::EditorEvent::CopyCode(pick) => {
                                match copy_code(&agent, if pick { "pick" } else { "" }, true) {
                                    Ok(()) => flush_notices(editor),
                                    Err(error) => editor.show_status(&printable(&error.to_string())),
                                }
                            }
                            crate::terminal::EditorEvent::CopyMessage => {
                                // The editor is live here: report through it, not stdout.
                                match copy_message(&agent, true) {
                                    Ok(()) => flush_notices(editor),
                                    Err(error) => editor.show_status(&printable(&error.to_string())),
                                }
                            }
                            crate::terminal::EditorEvent::Redraw => {
                                if fullscreen {
                                    show_document(&agent);
                                }
                            }
                            crate::terminal::EditorEvent::SelectModel => {
                                if let Err(error) =
                                    select_model(&mut agent, args, fullscreen, "", &sink)
                                {
                                    if fullscreen {
                                        let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                                        editor.show_status(&crate::canvas::error(&printable(&error.to_string())));
                                    } else {
                                        eprintln!("{}", printable(&error.to_string()));
                                    }
                                } else if fullscreen {
                                    let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                                    flush_notices(editor);
                                }
                            }
                            crate::terminal::EditorEvent::CycleThinking => {
                                let level = agent
                                    .connection
                                    .as_ref()
                                    .and_then(|c| crate::thinking::next(&c.descriptor, c.thinking));
                                if let Some(level) = level {
                                    match select_thinking_level(&mut agent, level, &sink)
                                        .and_then(|()| remember_thinking(&mut agent))
                                    {
                                        Ok(_) => {
                                            if fullscreen {
                                                editor.show_status_replacing(
                                                    "Thinking level: ",
                                                    &format!("Thinking level: {level}"),
                                                );
                                            } else {
                                                println!("Thinking level: {level}");
                                            }
                                        }
                                        Err(e) => {
                                            if fullscreen {
                                                editor.show_status(&crate::canvas::error(&printable(&e.to_string())));
                                            } else {
                                                eprintln!("{}", printable(&e.to_string()));
                                            }
                                        }
                                    }
                                } else if fullscreen {
                                    editor.show_status("Current model does not support thinking");
                                } else {
                                    println!("Current model does not support thinking");
                                }
                            }
                            crate::terminal::EditorEvent::CycleModel(direction) => {
                                match cycle_model(&mut agent, direction, &sink) {
                                    // Printed, full screen would paint over it.
                                    Ok(said) if fullscreen => editor.show_status(&said),
                                    Ok(said) => println!("{said}"),
                                    Err(error) => eprintln!("{}", printable(&error.to_string())),
                                }
                            }
                            crate::terminal::EditorEvent::Dequeue => editor.show_dequeue_status(0),
                            crate::terminal::EditorEvent::AbortTurn => {}
                        }
                        #[cfg(any(unix, windows))]
                        {
                            editor.set_subagents(agent.subagents.clone());
    editor.set_tasks_and_crons(agent.todos.clone(), agent.goal.clone(), agent.crons.clone());
    editor.set_aside(agent.aside.clone());
    let idle_aside_ctx = agent.aside_runtime_context(None);
    crate::aside::register_fast_context(agent.aside.config(), idle_aside_ctx.clone());
    editor.set_aside_idle_context(idle_aside_ctx);
    editor.set_doc_panel(agent.doc_panel.clone());
                            editor.set_footer(crate::footer::Footer::from_agent(&agent));
                        }
                        sink.take_editor_changes()
                    },
                    )?;
                    // Asked in the panel: send that first. The editor keeps the draft.
                    if typed_line.is_none() && panel::asked() {
                        sink.set_editor_cursor(String::new(), String::new());
                        continue;
                    }
                    // The editor is empty now; what its events last reported is stale.
                    sink.set_editor_cursor(String::new(), String::new());
                    typed_line
                };
                #[cfg(not(any(unix, windows)))]
                let edited = {
                    let mut line = String::new();
                    let read = input.read_line(&mut line)?;
                    if !draft.is_empty() && line.trim_end_matches(['\r', '\n']).is_empty() {
                        line = draft;
                    }
                    (read != 0).then_some(line)
                };
                let Some(line) = edited else {
                    let _ = writeln!(io::stdout());
                    break;
                };
                let line = canonical_command(line.trim_end_matches(['\r', '\n']));
                if line.trim().is_empty() {
                    continue;
                }
                #[cfg(any(unix, windows))]
                if line.trim() == "/debug" {
                    if let Err(error) = write_debug_log(&mut editor, &agent, fullscreen, "", "") {
                        eprintln!(
                            "Could not write debug log: {}",
                            printable(&error.to_string())
                        );
                    }
                    continue;
                }
                #[cfg(any(unix, windows))]
                if line.trim() == "/hotkeys" {
                    // Through the notice path, so a resize keeps it like other command output.
                    emit_notice(fullscreen, editor.hotkeys_text());
                    flush_notices(&mut editor);
                    continue;
                }
                // Leaving plan mode, or a bare /plan, is answered here, not by the model.
                let planning = agent.session.as_ref().is_some_and(|session| crate::builtin_files::planning(session.branch_entries()));
                // An extension that registers /plan keeps it.
                if (crate::builtin_files::plan_off(line) || line.trim() == "/plan")
                    && agent.extension_commands().resolve(line).is_none()
                {
                    let notice = if planning {
                        match agent.receive_custom_message(crate::builtin_files::plan_off_note(), &json::JsonValue::Null, false) {
                            Ok(_) => "Plan mode is off. Nothing is built from that plan unless you ask.".to_owned(),
                            Err(error) => printable(&error.to_string()),
                        }
                    } else if line.trim() == "/plan" {
                        "What should Typo plan? Type /plan and then what to build.".to_owned()
                    } else {
                        "Typo is not planning.".to_owned()
                    };
                    emit_notice(fullscreen, &notice);
                    flush_notices(&mut editor);
                    continue;
                }
                if line.trim().starts_with("/plan ") {
                    emit_notice(fullscreen, "Planning first: Typo is asked to change nothing until you agree. Then say \"build it\", or what to change. /plan off stops planning.");
                    flush_notices(&mut editor);
                }
                if exit_word(line) {
                    // Leaving stops agents and background commands and drops unsaved edits: it asks first.
                    let agents = agent.subagents.running_agents();
                    let shells = crate::background_shells::manager().running_count();
                    if let Some(question) = leave_question(running_work(agents, shells), agent.doc_panel.leaving_loses())
                        && !crate::session_picker::confirm_leaving(&question)?
                    {
                        continue;
                    }
                    break;
                }
                #[cfg(any(unix, windows))]
                let session_id = agent.session.as_ref().map(|s| s.header["id"].clone());
                #[cfg(any(unix, windows))]
                let drawn_before = drawn_state(&agent);
                #[cfg(any(unix, windows))]
                let theme_before = agent.settings.theme.clone();
                #[cfg(any(unix, windows))]
                let dialogs_before = crate::modal::DRAWS.load(std::sync::atomic::Ordering::Relaxed);
                // In the editor a `!command` or a long command runs like a turn: live, inside
                // the conversation.
                run_as_shell = cfg!(any(unix, windows))
                    && (shell_script(line).is_some() || long_command(line).is_some());
                let handled = if run_as_shell {
                    Ok(false)
                } else {
                    command(line, &mut agent, args, &mut decisions, fullscreen, &sink)
                };
                if sink.cancel.aborted() {
                    sink.cancel = Default::default();
                    #[cfg(unix)]
                    {
                        *signal_cancel.lock().unwrap() = sink.cancel.clone();
                    }
                }
                if crate::terminal::process_signal() != 0 {
                    break;
                }
                match handled {
                    Ok(true) => {
                        #[cfg(any(unix, windows))]
                        if line.trim() == "/settings" {
                            if agent.settings.fullscreen != fullscreen {
                                fullscreen = agent.settings.fullscreen;
                                if fullscreen
                                    && agent.settings.theme.is_none()
                                    && std::env::var_os("PI_CODING_AGENT_DIR").is_none()
                                {
                                    agent.settings.default_obsidian = true;
                                } else if !fullscreen {
                                    agent.settings.default_obsidian = false;
                                }
                                let _ = markdown::Markdown::for_agent(&agent);
                                sink.set_fullscreen(fullscreen);
                                let capabilities = crate::terminal_image::effective_capabilities(fullscreen);
                                if let Err(error) = agent.extension_commands()
                                    .set_terminal_capabilities(crate::terminal_image::capabilities_json(capabilities))
                                {
                                    eprintln!("{}", printable(&error.to_string()));
                                }
                                drop(editor);
                                // The closed settings screen left with the old editor. Clearing for it
                                // would erase what is printed below.
                                crate::modal::take_stale();
                                crate::terminal_image::reset_image_lifecycle();
                                println!(
                                    " TUI mode: {}",
                                    if fullscreen { "fullscreen" } else { "regular" }
                                );
                                editor = crate::editor::Editor::open(if fullscreen {
                                    crate::terminal::Mode::FullscreenEditor
                                } else {
                                    crate::terminal::Mode::InlineEditor
                                })?;
                                editor.set_subagents(agent.subagents.clone());
                                editor.set_tasks_and_crons(agent.todos.clone(), agent.goal.clone(), agent.crons.clone());
    editor.set_aside(agent.aside.clone());
    let idle_aside_ctx = agent.aside_runtime_context(None);
    crate::aside::register_fast_context(agent.aside.config(), idle_aside_ctx.clone());
    editor.set_aside_idle_context(idle_aside_ctx);
    editor.set_doc_panel(agent.doc_panel.clone());
                                populate_history(&mut editor, &agent);
                                if fullscreen {
                                    editor.show_initial_transcript(viewport_messages(&agent, fullscreen))?;
                                } else {
                                    show_history(&agent, fullscreen);
                                }
                            } else if fullscreen {
                                // What was printed (/help, a notice) stays through the settings screen.
                                if theme_before == agent.settings.theme {
                                    editor.redraw_transcript_keeping_notes(viewport_messages(&agent, fullscreen))?;
                                } else {
                                    editor.redraw_transcript_in_new_theme(viewport_messages(&agent, fullscreen))?;
                                }
                                flush_notices(&mut editor);
                            }
                        }
                        #[cfg(any(unix, windows))]
                        {
                            let cmd_name = line.trim().split_whitespace().next().unwrap_or("");
                            let sync_theme = matches!(
                                cmd_name,
                                "/theme"
                                    | "/provider"
                                    | "/connect"
                                    | "/disconnect"
                                    | "/setup"
                                    | "/login"
                                    | "/logout"
                                    | "/model"
                                    | "/free"
                                    | "/new"
                                    | "/clear"
                            );
                            if sync_theme {
                                let md = markdown::Markdown::for_agent(&agent);
                                editor.set_scrollbar(
                                    agent.settings.fullscreen_scrollbar,
                                    md.scrollbar_styles(),
                                );
                                editor.set_search_styles(md.search_styles());
                                editor.set_border_color(crate::canvas::border_pair());
                                editor.media_images = transcript::Images::for_agent(&agent);
                                editor.freepi_mode = freepi::active(&agent);
                                editor.set_padding_x(agent.settings.editor_padding_x);
                                editor.set_bottom_margin(agent.settings.fullscreen_bottom_margin);
                                editor.markdown = Some(md.clone());
                                agent.doc_panel.set_markdown_theme(md);
                                editor.set_aside_idle_context(agent.aside_runtime_context(None));
                            }
                            if let Some(goal_prompt) = agent.pending_goal_prompt.take() {
                                pending_commands.push_front(goal_prompt);
                            }
                            let needs_redraw = sync_theme
                                // Any dialog leaves the screen to be painted again.
                                || crate::modal::DRAWS.load(std::sync::atomic::Ordering::Relaxed) != dialogs_before
                                || line.trim().starts_with('!')
                                || matches!(
                                    cmd_name,
                                    "/scoped-models"
                                        | "/tools"
                                        | "/dream"
                                        | "/hive"
                                        | "/remote"
                                        | "/thinking"
                                        | "/resume"
                                        | "/tree"
                                        | "/panel"
                                        | "/tasks"
                                        | "/subagents"
                                        | "/shells"
                                        | "/peers"
                                        | "/agent"
                                        | "/mode"
                                        | "/tutorial"
                                    | "/card"
                                        | "/fork"
                                        | "/clone"
                                        | "/import"
                                        | "/export"
                                        | "/share"
                                        | "/doc"
                                        | "/document"
                                        | "/trust"
                                        | "/bug"
                                        | "/llama"
                                );
                            if fullscreen && needs_redraw {
                                // Commands that switch the session or branch, or reload the project
                                // (/trust), start from a fresh transcript; the rest only closed a
                                // dialog, so earlier notices stay.
                                let same_transcript = !matches!(
                                    cmd_name,
                                    "/resume" | "/tree" | "/fork" | "/clone" | "/import" | "/trust"
                                ) && agent.session.as_ref().map(|s| &s.header["id"]) == session_id.as_ref();
                                if matches!(cmd_name, "/resume" | "/tree") && drawn_state(&agent) == drawn_before {
                                    editor.mark_viewport_dirty();
                                } else if !same_transcript {
                                    editor.redraw_transcript(viewport_messages(&agent, fullscreen))?;
                                } else if theme_before == agent.settings.theme {
                                    editor.redraw_transcript_keeping_notes(viewport_messages(&agent, fullscreen))?;
                                } else {
                                    editor.redraw_transcript_in_new_theme(viewport_messages(&agent, fullscreen))?;
                                }
                                flush_notices(&mut editor);
                            } else if fullscreen && line.trim() != "/reload" {
                                flush_notices(&mut editor);
                            }
                        }
                        #[cfg(any(unix, windows))]
                        if line.trim() == "/reload" {
                            editor.reload_bindings();
                            // Upstream rebuilds the chat from the session on reload,
                            // which is why earlier messages stay on screen.
                            if fullscreen {
                                editor.redraw_transcript(viewport_messages(&agent, fullscreen))?;
                                flush_notices(&mut editor);
                                editor.show_status(&reload_notice(&agent));
                            }
                        }
                        #[cfg(any(unix, windows))]
                        if agent.session.as_ref().map(|s| &s.header["id"]) != session_id.as_ref() {
                            populate_history(&mut editor, &agent);
                        }
                        #[cfg(feature = "self-build")]
                        {
                            for note in agent.self_build.drain_notices() {
                                emit_notice(fullscreen, crate::canvas::accent(&note));
                            }
                            if agent.pending_hot_reload.is_none() {
                                agent.pending_hot_reload = agent.self_build.take_pending_reload();
                            }
                        }
                        if let Some(req) = agent.take_pending_hot_reload() {
                            let target_bin = req
                                .binary_path
                                .clone()
                                .unwrap_or(std::env::current_exe()?);
                            let session_path = agent.session.as_ref().map(|s| s.path.clone());
                            agent.drain_cache_warms();
                            let subagent_state_path = agent.subagents.detach_for_reload()?;
                            let handoff = crate::hot_reload::HandoffState {
                                version: crate::hot_reload::HANDOFF_VERSION,
                                session_path: session_path.clone(),
                                cwd: agent.settings.shell.cwd.clone(),
                                original_args: args.raw_args.clone(),
                                subagent_state_path,
                                active_agent: agent.active_agent.as_ref().map(|m| m.name.clone()),
                                active_coordinator: agent.active_coordinator.as_ref().map(|c| c.name.clone()),
                                composer_draft: reload_draft(&sink.editor_context(), &pending_commands),
                                scroll_offset: 0,
                                continue_prompt: req.continue_prompt,
                                reload_reason: req.reason,
                                reload_count_window: agent.reload_window.count,
                                reload_window_start_ms: agent.reload_window.window_start_ms,
                                last_error_diagnostic: None,
                                scheduled: Some(agent.crons.lock().unwrap().to_handoff()),
                                documents: agent.doc_panel.to_handoff(),
                                #[cfg(feature = "self-build")]
                                self_build_enabled: agent.self_build.is_enabled(),
                                #[cfg(not(feature = "self-build"))]
                                self_build_enabled: false,
                            };
                            // The new process reads the session file: write waiting entries first.
                            agent.flush_extension_entries(&sink)?;
                            let handoff_path = handoff.write_secure()?;
                            let reexec_args = crate::hot_reload::build_reexec_args(
                                &args.raw_args,
                                session_path.as_deref(),
                            );
                            #[cfg(any(unix, windows))]
                            drop(editor);
                            agent.close_claude();
                            crate::hot_reload::exec_replace(
                                &target_bin,
                                &reexec_args,
                                &handoff_path,
                            )?;
                            return Ok(());
                        }
                        continue;
                    }
                    Err(e) => {
                        #[cfg(any(unix, windows))]
                        {
                            let cmd_name = line.trim().split_whitespace().next().unwrap_or("");
                            let had_overlay = crate::modal::DRAWS.load(std::sync::atomic::Ordering::Relaxed) != dialogs_before
                                || matches!(
                                cmd_name,
                                "/settings"
                                    | "/theme"
                                    | "/provider"
                                    | "/setup"
                                    | "/login"
                                    | "/logout"
                                    | "/model"
                                    | "/scoped-models"
                                    | "/favorites"
                                    | "/favourites"
                                    | "/dream"
                                    | "/resume"
                                    | "/tree"
                                    | "/panel"
                                    | "/tasks"
                                    | "/subagents"
                                    | "/shells"
                                    | "/peers"
                                    | "/agent"
                                    | "/mode"
                                    | "/tutorial"
                                    | "/card"
                                    | "/fork"
                                    | "/import"
                                    | "/trust"
                                    | "/bug"
                                    | "/llama"
                            );
                            let error = e.to_string();
                            let message = printable(&agent.session.as_ref()
                                .and_then(|session| transcript::session_save_error(&error, &session.path))
                                .unwrap_or(error));
                            if fullscreen {
                                if had_overlay {
                                    let _ = editor.redraw_transcript_keeping_notes(viewport_messages(&agent, fullscreen));
                                }
                                flush_notices(&mut editor);
                                // A bare eprintln lands inside the editor frame in fullscreen.
                                editor.show_status(&crate::canvas::error(&message));
                            } else {
                                // Margin only: the terminal wraps, and errors must stay copyable whole.
                                eprintln!("{}", crate::canvas::error(&format!(" {}", message.replace('\n', "\n "))));
                            }
                        }
                        #[cfg(not(any(unix, windows)))]
                        eprintln!("{}", printable(&e.to_string()));
                        continue;
                    }
                    Ok(false) if run_as_shell => line.to_string(),
                    Ok(false) => {
                        let trimmed = line.trim();
                        let cmd_word = trimmed.split_whitespace().next().unwrap_or(trimmed);
                        let bare = cmd_word.strip_prefix('/').unwrap_or("");
                        let is_builtin_name = is_builtin_name(bare);
                        if let Some(msg) = reject_invalid_typo_command_args(trimmed)
                            && agent.extension_commands().resolve(trimmed).is_none()
                        {
                            let warning = crate::canvas::warning(&msg);
                            #[cfg(any(unix, windows))]
                            if fullscreen {
                                editor.show_status(&warning);
                            } else {
                                eprintln!("{warning}");
                            }
                            #[cfg(not(any(unix, windows)))]
                            eprintln!("{warning}");
                            continue;
                        }
                        let known_command = is_builtin_name
                            || crate::editor_completion::builtin_names().any(|name| name == bare)
                            || agent.accepts_guide_command(trimmed)
                            || agent
                                .commands()
                                .iter()
                                .any(|c| c["name"].as_str() == Some(bare));
                        let bare_single_slash = !trimmed.contains('\n')
                            && trimmed == cmd_word
                            && !bare.is_empty()
                            && !bare.contains('/');
                        let suggestion = (!known_command && !trimmed.contains('\n') && !bare.is_empty() && !bare.contains('/'))
                            .then(|| unknown_command(bare, &agent.commands().iter().filter_map(|c| c["name"].as_str()).collect::<Vec<_>>()))
                            .flatten();
                        let confirmed = held_command.take().as_deref() == Some(line);
                        if (agent.connection.is_none() || bare_single_slash || suggestion.is_some())
                            && !confirmed
                            && trimmed.starts_with('/')
                            && !trimmed.starts_with("//")
                            && !known_command
                            && agent.extension_commands().resolve(trimmed).is_none()
                        {
                            // What was typed after it stays in the box to be corrected.
                            if trimmed != cmd_word {
                                sink.edit_draft(crate::events::EditorChange::Set(line.to_owned()));
                                #[cfg(any(unix, windows))]
                                hold_waiting(&mut editor, fullscreen, pending_commands.drain(..).chain(initial.by_ref()));
                            }
                            let mut msg = suggestion.unwrap_or_else(|| {
                                format!("Unknown command \"{cmd_word}\". Type /help to see commands.")
                            });
                            // More than a name may be a message that happens to start with a
                            // slash: it is held once, and a second Enter sends it as it is.
                            if trimmed != cmd_word && agent.connection.is_some() {
                                held_command = Some(line.to_owned());
                                msg.push_str(" Press Enter again to send it as a message.");
                            }
                            let warning = crate::canvas::warning(&msg);
                            #[cfg(any(unix, windows))]
                            if fullscreen {
                                editor.show_status(&warning);
                            } else {
                                eprintln!("{warning}");
                            }
                            #[cfg(not(any(unix, windows)))]
                            eprintln!("{warning}");
                            continue;
                        }
                        #[cfg(any(unix, windows))]
                        if !line.starts_with(['/', '!'])
                            && unsent_path.as_deref() != Some(line)
                            && let Some(path) = missing_attachment(line, &agent.settings.shell.cwd)
                        {
                            unsent_path = Some(line.to_owned());
                            sink.edit_draft(crate::events::EditorChange::Set(line.to_owned()));
                            hold_waiting(&mut editor, fullscreen, pending_commands.drain(..).chain(initial.by_ref()));
                            let warning = crate::canvas::warning(&notice_block(&format!(
                                "No file at {}. Fix the path, or press Enter again to send it as plain text.",
                                printable(&path)
                            )));
                            if fullscreen {
                                editor.show_status(&warning);
                            } else {
                                eprintln!("{warning}");
                            }
                            continue;
                        }
                        line.to_string()
                    }
                }
            }
        };
        let tour_opening = line.starts_with("Start the Typo interactive tutorial");
        sink.hide_thinking = agent.settings.hide_thinking;
        sink.transcript_display = agent.settings.transcript_display.clone();
        sink.transcript_display.lock().unwrap().freepi = agent.connection.as_ref()
            .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));
        {
            let mut display = sink.transcript_display.lock().unwrap();
            display.endpoint = endpoint(&agent);
            display.attempts = agent.settings.retry.attempts();
        }
        sink.set_transcript_renderers(&agent);
        // Upstream resets the abort controller for every prompt, so a turn
        // escaped earlier must not poison this one.
        sink.cancel = Default::default();
        #[cfg(unix)]
        {
            *signal_cancel.lock().unwrap() = sink.cancel.clone();
        }
        let mut ran_turn = false;
        #[cfg(any(unix, windows))]
        let command = agent.extension_commands().resolve(&line).map(|(name, _)| format!("Running /{} · Esc to stop", printable(name)));
        #[cfg(any(unix, windows))]
        let handled = match command {
            _ if run_as_shell => Ok(false),
            Some(label) => {
                let cancel = sink.cancel.clone();
                let handled = run_extension(&label, &cancel, || agent.handle_prompt_command(&line, &mut sink));
                if cancel.aborted() && handled.is_err() {
                    emit_notice(fullscreen, label.replacen("Running", "Stopped", 1).replace(" · Esc to stop", ""));
                    Ok(true)
                } else {
                    handled
                }
            }
            None => agent.handle_prompt_command(&line, &mut sink),
        };
        #[cfg(any(unix, windows))]
        let result = match handled {
            // Local commands (e.g. /mcp, extension commands with custom UI) can open
            // selectors and clear the alternate screen; redraw fullscreen cleanly on return.
            Ok(true) => {
                if fullscreen {
                    let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                    flush_notices(&mut editor);
                }
                Ok(String::new())
            }
            Err(error) => {
                if fullscreen {
                    let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                    flush_notices(&mut editor);
                }
                Err(error)
            }
            // With nothing connected the message cannot go anywhere yet: connect first, keep it.
            // A `!command` needs no provider.
            Ok(false) if !run_as_shell && agent.connection.is_none() && !has_models(&agent)
                && io::IsTerminal::is_terminal(&io::stdin()) && io::IsTerminal::is_terminal(&io::stdout()) =>
            {
                let connected = provider_setup::connect(&mut agent, args, &sink);
                // `/login` typed after the kept message was meant for this list, not the model.
                let kept = without_typed_command(&line, kept_message.as_deref()).to_owned();
                sink.edit_draft(crate::events::EditorChange::Set(kept.clone()));
                kept_message = Some(kept);
                hold_waiting(&mut editor, fullscreen, pending_commands.drain(..).chain(initial.by_ref()));
                match connected {
                    // Saving a server without a model leaves nothing to send to yet.
                    Ok(true) if agent.connection.is_none() => emit_notice(fullscreen, "Your message is still in the box. It needs a model first: clear the box (Ctrl+C) and load one in /provider."),
                    Ok(true) => emit_notice(fullscreen, "Your message is still in the box. Press Enter to send it."),
                    Ok(false) => {
                        asked_to_connect = true;
                        emit_notice(fullscreen, "Connect a provider to send your message. Press Enter to see the list again.");
                    }
                    Err(error) => emit_notice(fullscreen, printable(&error.to_string())),
                }
                if fullscreen {
                    let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                    flush_notices(&mut editor);
                }
                continue;
            }
            // Connected, but no model chosen: nothing is sent, so nothing joins the chat.
            Ok(false) if !run_as_shell && !line.trim_start().starts_with('/') && agent.connection.is_none() && has_models(&agent)
                && io::IsTerminal::is_terminal(&io::stdin()) && io::IsTerminal::is_terminal(&io::stdout()) =>
            {
                sink.edit_draft(crate::events::EditorChange::Set(line));
                hold_waiting(&mut editor, fullscreen, pending_commands.drain(..).chain(initial.by_ref()));
                emit_notice(fullscreen, "Your message is still in the box. Choose a model with Ctrl+L, then press Enter.");
                if fullscreen {
                    let _ = editor.redraw_transcript_keeping_notes(viewport_messages(&agent, fullscreen));
                    flush_notices(&mut editor);
                }
                continue;
            }
            #[cfg(any(unix, windows))]
            Ok(false) if line == crate::editor::ANSWER_AGENTS => {
                ran_turn = true;
                if let Some(h) = &herdr { h.busy(); }
                agent.answer_agents = true;
                wait_in_turn(&mut editor, &mut pending_commands, &mut entered_lines);
                let turn = crate::turn_input::run(&mut agent, &mut sink, &mut editor, String::new(), false, Vec::new(), None);
                if let Some(h) = &herdr { h.settled(); }
                turn.and_then(|turn| {
                    pending_commands.extend(turn.commands);
                    turn.result
                })
            }
            Ok(false) if run_as_shell => {
                let long = long_command(&line).is_some();
                wait_in_turn(&mut editor, &mut pending_commands, &mut entered_lines);
                let turn = crate::turn_input::run(&mut agent, &mut sink, &mut editor, line, true, Vec::new(), None);
                if fullscreen {
                    let _ = editor.redraw_transcript_keeping_notes(viewport_messages(&agent, fullscreen));
                    flush_notices(&mut editor);
                }
                turn.and_then(|turn| {
                    entered_lines.extend_from_slice(&turn.commands);
                    pending_commands.extend(turn.commands);
                    if !long {
                        return turn.result;
                    }
                    // Inline, what is printed next takes the place of the turn's rows.
                    editor.flush_erase();
                    match turn.result {
                        Ok(said) if said.is_empty() => {}
                        Ok(said) => emit_notice(fullscreen, printable(&said)),
                        Err(error) => {
                            let error = error.to_string();
                            let message = printable(&agent.session.as_ref()
                                .and_then(|session| transcript::session_save_error(&error, &session.path))
                                .unwrap_or(error));
                            if fullscreen {
                                editor.show_status(&crate::canvas::error(&message));
                            } else {
                                eprintln!("{}", crate::canvas::error(&format!(" {}", message.replace('\n', "\n "))));
                            }
                        }
                    }
                    flush_notices(&mut editor);
                    Ok(String::new())
                })
            }
            Ok(false) => {
                if let Some(h) = &herdr { h.blocked(); }
                let mut prepared = None;
                let decision = (|| {
                    if agent.connection.as_ref().is_some_and(|c| c.provider == crate::claude_code::PROVIDER)
                        && !crate::claude_code::choose_sign_in()?
                    {
                        return Ok(Some(false));
                    }
                    if freepi::active(&agent) && !crate::resources::offline(args.offline) {
                        prepared = agent.prepare_interactive_prompt((line.clone(), images.clone()), &mut sink)?;
                        if prepared.is_none() {
                            return Ok(None);
                        }
                    }
                    let text = prepared.as_mut().map(|(text, _)| text);
                    freepi::before_send(&mut agent, args, text, &sink, fullscreen, &mut decisions).map(Some)
                })();
                if let Some(h) = &herdr { h.unblocked(); }
                if matches!(decision, Ok(None)) {
                    images.clear();
                    hold_waiting(&mut editor, fullscreen, pending_commands.drain(..).chain(initial.by_ref()));
                    flush_notices(&mut editor);
                    continue;
                }
                if !matches!(decision, Ok(Some(true))) {
                    agent.discard_prepared_guide();
                    crate::freepi::rooms::busy(true);
                    // A goal whose first message was not sent has not started: give the command back.
                    let unstarted = agent.goal.lock().unwrap().as_ref().filter(|goal| goal.initial_prompt() == line)
                        .map(|goal| format!("/goal --max {} {}", goal.max_continuations, goal.objective));
                    if unstarted.is_some() {
                        crate::tasks_loop::cancel_goal(&agent.todos, &agent.goal);
                        agent.save_cancelled_goal()?;
                        emit_notice(fullscreen, "The goal has not started. Press Enter to try again.");
                    }
                    sink.edit_draft(crate::events::EditorChange::Set(unstarted.unwrap_or(line)));
                    hold_waiting(&mut editor, fullscreen, pending_commands.drain(..).chain(initial.by_ref()));
                    if let Err(error) = decision {
                        emit_notice(fullscreen, strip_ansi_and_controls(&error.to_string(), true));
                    }
                    if fullscreen {
                        let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                        flush_notices(&mut editor);
                    }
                    continue;
                }
                ran_turn = true;
                crate::sound::play_max(crate::sound::Cue::Click);
                if let Some(h) = &herdr { h.busy(); }
                if crate::freepi::rooms::active() {
                    crate::freepi::rooms::busy(false);
                    // Share only the submitted line, never expanded files or image data.
                    crate::freepi::rooms::output(
                        crate::freepi::rooms::OutputKind::UserPrompt,
                        &crate::freepi::ads::redact_secrets(&line),
                    );
                }
                let unsent = agent.connection.is_none().then(|| line.clone());
                let expanded = agent.settings.transcript_display.lock().unwrap().expanded;
                wait_in_turn(&mut editor, &mut pending_commands, &mut entered_lines);
                let turn = crate::turn_input::run(&mut agent, &mut sink, &mut editor, line, !from_command_line, std::mem::take(&mut images), prepared);
                // Ctrl+O during the turn changed only later calls. Apply it to the earlier ones.
                if agent.settings.transcript_display.lock().unwrap().expanded != expanded {
                    let _ = editor.redraw_transcript(viewport_messages(&agent, fullscreen));
                }
                // With no model the message went nowhere: put it back in the editor.
                if let Some(line) = unsent
                    && turn.as_ref().is_ok_and(|turn| turn.result.is_err())
                {
                    // In front of what waited behind it, which is there already.
                    let draft = sink.editor_context();
                    let draft = format!("{}{}", draft["before"].as_str().unwrap_or(""), draft["after"].as_str().unwrap_or(""));
                    sink.edit_draft(crate::events::EditorChange::Set(crate::turn_input::restored_editor_text(line, &draft)));
                }
                if let Some(h) = &herdr { h.settled(); }
                turn.and_then(
                    |turn| {
                        entered_lines.extend_from_slice(&turn.commands);
                        pending_commands.extend(turn.commands);
                        turn.result
                    },
                )
            }
        };
        crate::freepi::rooms::busy(true);
        #[cfg(not(any(unix, windows)))]
        let result = {
            ran_turn = true;
            crate::sound::play_max(crate::sound::Cue::Click);
            agent.prompt(line, std::mem::take(&mut images), &mut sink)
        };
        #[cfg(any(unix, windows))]
        if ran_turn || run_as_shell {
            // A session that cannot be written must not take the typed text down with it.
            // `/goal clear` typed during the turn.
            if let Err(error) = agent.save_cancelled_goal() {
                emit_notice(fullscreen, printable(&format!("Could not save the cleared goal: {error}")));
            }
            if let Err(error) = remember_mode(&mut agent) {
                emit_notice(fullscreen, printable(&format!("Could not save the permission mode: {error}")));
            }
        }
        #[cfg(any(unix, windows))]
        if ran_turn {
            freepi::tell_checkpoint(&agent, fullscreen);
            freepi::tell_no_undo(&agent, fullscreen);
            // A proposal that completed during a turn must wait for explicit
            // review. Do not open a selector over the resumed editor.
            if crate::freepi::dream::ready() {
                match crate::freepi::dream::poll(&agent, false) {
                    Ok(Some(message)) => emit_notice(fullscreen, strip_ansi_and_controls(&message, true)),
                    Ok(None) => {}
                    Err(error) => emit_notice(fullscreen, printable(&error.to_string())),
                }
            }
            if agent.connection.as_ref().is_some_and(|connection| connection.provider == crate::plan_usage::CODEX) {
                crate::plan_usage::refresh_codex(&agent.prompt_resources.providers, args.offline);
            }
            // An answer proves the key, whatever could be checked when it was pasted.
            if result.is_ok() && !sink.cancel.aborted() && let Some(connection) = &agent.connection {
                let _ = provider_setup::mark_key(&connection.provider, true);
            }
            idle_plan = if result.is_ok() && !sink.cancel.aborted() && pending_commands.is_empty() {
                crate::idle_compaction::Plan::for_turn(&agent)
            } else {
                None
            };
            if result.is_err() || sink.cancel.aborted() {
                hold_waiting(&mut editor, fullscreen, initial.by_ref());
            }
            // Fullscreen queues notices; show them now, not after the next command.
            flush_notices(&mut editor);
        }
        let was_cancelled = sink.cancel.aborted();
        if let Err(e) = result {
            if was_cancelled {
                crate::sound::play(crate::sound::Cue::Press);
            } else {
                crate::sound::play(crate::sound::Cue::Error);
            }
            sink.set_terminal_progress(false)?;
            #[cfg(any(unix, windows))]
            crate::working_indicator::active(false)?;
            // Without a model there is no key to look for, so say what to do instead.
            let error = if agent.connection.is_none() && has_models(&agent) {
                "Choose a model with /model, then press Enter to send your message.".to_owned()
            } else if agent.connection.is_none() && e.to_string().starts_with("No API key found") {
                "No model is connected yet. Run /login to connect a provider, then press Enter to send your message.".to_owned()
            } else {
                e.to_string()
            };
            #[cfg(any(unix, windows))]
            panel::tell_kept("The turn stopped with an error. Esc shows it in the chat.");
            let plain = agent.session.as_ref()
                .and_then(|session| transcript::session_save_error(&error, &session.path))
                .or_else(|| transcript::no_tools(&error, &agent.connection.as_ref()?.model))
                .or_else(|| transcript::plain_error(&error, endpoint(&agent).as_ref()));
            let lower = error.to_ascii_lowercase();
            let next_step = if plain.is_some() || [" /model", " /login", " /provider"].iter().any(|command| lower.contains(command)) {
                None
            } else if lower.contains("401")
                    || lower.contains("unauthorized")
                    || lower.contains("invalid_api_key")
                    || lower.contains("authentication_error")
                    || lower.contains("user not found")
            {
                Some("The provider refused your key. Run /login to replace it.")
            } else if lower.contains("404") && lower.contains("model")
                || lower.contains("model_not_found")
                || lower.contains("no longer available")
            {
                Some("This model is not available. Run /model to choose another.")
            } else {
                None
            };
            if crate::terminal::process_signal() == 0 && !sink.already_rendered_error(&error) {
                let shown = printable(plain.as_deref().unwrap_or(&error));
                #[cfg(any(unix, windows))]
                editor.show_turn_error(&if fullscreen {
                    crate::wrap::wrap_text_with_ansi(&shown, terminal_width().saturating_sub(2).max(1))
                        .iter()
                        .map(|line| format!(" {}", crate::canvas::error(line)))
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    // Margin only: the terminal wraps, and errors must stay copyable whole.
                    crate::canvas::error(&format!(" {}", shown.replace('\n', "\n ")))
                });
                #[cfg(not(any(unix, windows)))]
                eprintln!("{shown}");
            }
            // The tour's opening message was not typed by the reader: say what became of the tour.
            let next_step = if tour_opening {
                Some("The tour needs a working model. Start it or pick another with /model, then type /tutorial again. /tutorial off leaves the tour.")
            } else {
                next_step
            };
            if crate::terminal::process_signal() == 0
                && let Some(next_step) = next_step
            {
                let tip = notice_block(next_step)
                    .lines()
                    .map(crate::canvas::warning)
                    .collect::<Vec<_>>()
                    .join("\n");
                #[cfg(any(unix, windows))]
                if fullscreen {
                    editor.show_status(&tip);
                } else {
                    eprintln!("{tip}");
                }
                #[cfg(not(any(unix, windows)))]
                eprintln!("{tip}");
            }
            #[cfg(feature = "self-build")]
            if !was_cancelled && crate::terminal::process_signal() == 0 {
                let digest = agent
                    .session
                    .as_ref()
                    .map(|s| crate::feedback::build_session_digest(s.branch_entries(), 10_000).0)
                    .unwrap_or_default();
                agent.self_build.on_failure(
                    crate::self_build::IncidentKind::TurnFailure,
                    &error,
                    &format!("Turn failed with error: {error}"),
                    &digest,
                    agent.aside.clone(),
                );
            }
        } else if was_cancelled {
            crate::sound::play(crate::sound::Cue::Press);
        } else if ran_turn {
            crate::sound::play(crate::sound::Cue::Success);
            let recent = agent
                .session
                .as_ref()
                .map(|s| {
                    let entries: Vec<_> = s.branch_entries().cloned().collect();
                    crate::aside::summarize_transcript_entries(&entries).0
                })
                .unwrap_or_default();
            crate::aside::reconcile_todos_async(
                agent.todos.clone(),
                agent.subagents.clone(),
                recent,
                true,
            );
            #[cfg(feature = "self-build")]
            if let Some((tool_name, tool_err)) = latest_turn_tool_error(&agent) {
                let digest = agent
                    .session
                    .as_ref()
                    .map(|s| crate::feedback::build_session_digest(s.branch_entries(), 10_000).0)
                    .unwrap_or_default();
                agent.self_build.on_failure(
                    crate::self_build::IncidentKind::ToolError,
                    &format!("{tool_name}: {tool_err}"),
                    &format!("Tool `{tool_name}` returned an error during the turn:\n{tool_err}"),
                    &digest,
                    agent.aside.clone(),
                );
            }
        }
        if sink.cancel.aborted() {
            sink.cancel = Default::default();
            #[cfg(unix)]
            {
                *signal_cancel.lock().unwrap() = sink.cancel.clone();
            }
        }
        #[cfg(feature = "self-build")]
        {
            for note in agent.self_build.drain_notices() {
                emit_notice(fullscreen, crate::canvas::accent(&note));
            }
            if agent.pending_hot_reload.is_none() {
                agent.pending_hot_reload = agent.self_build.take_pending_reload();
            }
        }
        if let Some(req) = agent.take_pending_hot_reload() {
            let target_bin = req
                .binary_path
                .clone()
                .unwrap_or(std::env::current_exe()?);
            match crate::hot_reload::verify_binary(&target_bin) {
                Ok(_) => {
                    let session_path = agent.session.as_ref().map(|s| s.path.clone());
                    agent.drain_cache_warms();
                    let subagent_state_path = agent.subagents.detach_for_reload()?;
                    let handoff = crate::hot_reload::HandoffState {
                        version: crate::hot_reload::HANDOFF_VERSION,
                        session_path: session_path.clone(),
                        cwd: agent.settings.shell.cwd.clone(),
                        original_args: args.raw_args.clone(),
                        subagent_state_path,
                        active_agent: agent.active_agent.as_ref().map(|m| m.name.clone()),
                                active_coordinator: agent.active_coordinator.as_ref().map(|c| c.name.clone()),
                        composer_draft: reload_draft(&sink.editor_context(), &pending_commands),
                        scroll_offset: 0,
                        continue_prompt: req.continue_prompt,
                        reload_reason: req.reason,
                        reload_count_window: agent.reload_window.count,
                        reload_window_start_ms: agent.reload_window.window_start_ms,
                        last_error_diagnostic: None,
                        scheduled: Some(agent.crons.lock().unwrap().to_handoff()),
                        documents: agent.doc_panel.to_handoff(),
                        #[cfg(feature = "self-build")]
                        self_build_enabled: agent.self_build.is_enabled(),
                        #[cfg(not(feature = "self-build"))]
                        self_build_enabled: false,
                    };
                    // The new process reads the session file: write waiting entries first.
                    agent.flush_extension_entries(&sink)?;
                    let handoff_path = handoff.write_secure()?;
                    let reexec_args = crate::hot_reload::build_reexec_args(
                        &args.raw_args,
                        session_path.as_deref(),
                    );
                    #[cfg(any(unix, windows))]
                    drop(editor);
                    agent.close_claude();
                    crate::hot_reload::exec_replace(&target_bin, &reexec_args, &handoff_path)?;
                    return Ok(());
                }
                Err(err) => {
                    let msg = crate::canvas::error(&format!("Hot-reload aborted: {err}"));
                    #[cfg(any(unix, windows))]
                    if fullscreen {
                        editor.show_status(&msg);
                    } else {
                        eprintln!("{msg}");
                    }
                    #[cfg(not(any(unix, windows)))]
                    eprintln!("{msg}");
                }
            }
        }
    }
    agent.drain_cache_warms();
    agent.note_agents_stopped_by_close();
    if !agent.settings.exit_transcript || fullscreen {
        BETWEEN_TURNS.set(BetweenTurns::Clearing);
    }
    agent.session_event(
        json::object! {"type":"session_shutdown",reason:"quit"},
        &sink,
    )?;
    // The editor holds the manager too, so its Drop cannot be relied on to clean up.
    agent.subagents.shutdown();
    #[cfg(any(unix, windows))]
    drop(editor);
    let stopped: Vec<String> = crate::background_shells::manager()
        .list()
        .into_iter()
        .filter(|shell| shell.status.is_running())
        .map(|shell| strip_ansi_and_controls(&shell.command, false))
        .collect();
    crate::background_shells::manager().stop_all();
    // Upstream signal shutdown exits after terminal restore without the
    // resume hint or exit transcript printed by an interactive quit.
    let signalled = crate::terminal::process_signal() != 0;
    if !signalled && !agent.settings.exit_transcript && io::IsTerminal::is_terminal(&io::stdout()) {
        // Scroll what is on screen into the scrollback, then start clean: earlier shell
        // output stays reachable.
        let rows = terminal_dimensions().1;
        let _ = write!(io::stdout(), "\x1b[0m\x1b[{rows};1H{}\x1b[H\x1b[2J", "\n".repeat(rows));
    }
    if fullscreen {
        // The regular-screen copy is a fresh component tree in Pi, so it gets
        // fresh image IDs after the alternate screen's images are deleted.
        crate::terminal_image::reset_image_lifecycle();
        if agent.settings.exit_transcript && !signalled {
            show_history(&agent, fullscreen);
        }
    }
    // stdin can reach EOF (or the terminal can disappear) before these final lines; a dead
    // stdout must not turn an ordinary quit into a panic.
    if !signalled {
        for notice in PENDING_NOTICES.with(|q| std::mem::take(&mut *q.borrow_mut())) {
            let _ = writeln!(io::stdout(), "{}", strip_ansi_and_controls(&notice, true));
        }
        let _ = writeln!(io::stdout(), "Bye from Typo!");
        if !stopped.is_empty() {
            let _ = writeln!(io::stdout(), "Stopped {}: {}", background_commands(stopped.len()), stopped.join(", "));
        }
        if let Some(lost) = agent.doc_panel.leaving_loses() {
            let _ = writeln!(io::stdout(), "Not kept: {}.", printable(&lost));
        }
    }
    if !signalled
        && let Some(session) = &agent.session
        && session.path.is_file()
    {
        let id = session.header["id"]
            .as_str()
            .filter(|id| !id.is_empty() && args.session_dir.is_none())
            .and_then(|id| {
                let default_dir = crate::session::Session::directory(
                    args,
                    &agent.settings.shell.cwd.to_string_lossy(),
                )
                .ok()?;
                let in_default = session.path.parent().is_some_and(|p| p == default_dir);
                // In full: ids start with the time, so a short one also fits a session
                // started within the same minute.
                in_default.then(|| id.to_owned())
            });
        if let Some(id) = id {
            let _ = writeln!(
                io::stdout(),
                "To resume this session: typo --session {}",
                printable(&id)
            );
        } else {
            let path = session.path.to_string_lossy();
            let quoted = path.replace('\'', "'\\''");
            let _ = writeln!(
                io::stdout(),
                "To resume this session: typo --session '{}'",
                printable(&quoted)
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod codemode_tests {
    use super::*;
    #[test]
    fn preview_limits_wrapped_rows_and_preserves_grapheme_clusters() {
        let mut out = Vec::new();
        script_preview(&mut out, "界界a\u{301}b\nthird", 2, 3).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "界界a\u{301}\n... (3 more lines)\n"
        );
    }
    #[test]
    fn script_result_shows_output_without_the_wire_header() {
        let mut out = Vec::new();
        let event = json::object! {"type":"tool_execution_end",toolName:"codemode",result:{content:[{"type":"text",text:"Script completed\nWall time 0.2 seconds\nOutput:\n"},{"type":"text",text:"returned"}]}};
        render(&event, &mut out).unwrap();
        assert_eq!(out, b"returned\n");
    }
}

#[cfg(test)]
mod help_layout_tests {
    use super::*;

    /// After Esc, what was typed while an extension's command ran is a draft: no Enter in it
    /// sends anything. Without a stop it is handed on as it was typed.
    #[cfg(any(unix, windows))]
    #[test]
    fn keys_typed_before_a_stop_come_back_without_enter() {
        use crate::terminal::Key;
        let typed = || vec![
            (Key::Text('a'), b"a".to_vec()),
            (Key::Enter, b"\r".to_vec()),
            (Key::Paste, b"\x1b[200~x\r\x1b[201~".to_vec()),
            (Key::Edit(crate::terminal::EditKey::FollowUp), b"\x1b\r".to_vec()),
            (Key::Enter, b"\r".to_vec()),
        ];
        assert_eq!(typed_keys(typed(), true), b"a\x1b[200~\n\x1b[201~\x1b[200~x\r\x1b[201~");
        assert_eq!(typed_keys(typed(), false), b"a\r\x1b[200~x\r\x1b[201~\x1b\r\r");
    }

    #[test]
    fn a_hook_message_outside_a_turn_waits_until_the_screen_is_drawn() {
        let kept = |state, fullscreen| {
            BETWEEN_TURNS.set(state);
            keep_notice_between_turns(fullscreen, "hook failed");
            PENDING_NOTICES.with(|q| std::mem::take(&mut *q.borrow_mut()))
        };
        assert_eq!(kept(BetweenTurns::Yes, true), ["hook failed"]);
        assert_eq!(kept(BetweenTurns::Clearing, false), ["hook failed"]);
        // Whoever changes the session, also an extension; only the inline chat is cleared.
        for (sink, state) in [(Events::terminal(false, false, false), BetweenTurns::Clearing), (Events::terminal(true, false, false), BetweenTurns::Yes)] {
            BETWEEN_TURNS.set(BetweenTurns::Yes);
            session_changes(&sink);
            assert!(BETWEEN_TURNS.get() == state);
        }
        // Already in the chat: the inline one, or the thread of a turn.
        assert!(kept(BetweenTurns::Yes, false).is_empty() && kept(BetweenTurns::No, true).is_empty());
    }

    #[test]
    fn compact_and_workflow_runs_keep_the_message_box_live() {
        for line in ["/compact", "/compact keep the names", "/workflow run build goal=x", "/wf resume 12"] {
            assert!(long_command(line).is_some(), "{line}");
        }
        for line in ["/workflow", "/workflow list", "/workflow runs", "/compactor", "run"] {
            assert!(long_command(line).is_none(), "{line}");
        }
    }

    /// Command output gets a one-column margin and long paths wrap under their label
    /// instead of running past the terminal edge.
    #[test]
    fn notice_block_indents_and_wraps_long_paths() {
        let long = format!("\x1b[32m{}\x1b[39m", "word ".repeat(terminal_width() / 2));
        for row in notice_block(&long).lines() {
            assert!(row.starts_with(' ') && crate::width::visible_width(row) < terminal_width(), "{row:?}");
        }
        let width = terminal_width();
        let path = format!("/{}", "segment/".repeat(width / 4));
        let block = notice_block(&format!("Session Info\n\nFile: {path}\n  Cached: 1"));
        let lines: Vec<&str> = block.lines().collect();
        assert_eq!(lines[0], " Session Info");
        assert_eq!(lines[1], "");
        assert!(lines[2].starts_with(" File: /segment/"), "{lines:?}");
        assert!(lines[3].starts_with(" /segment"), "{lines:?}");
        assert_eq!(*lines.last().unwrap(), "  Cached: 1");
        assert!(lines.iter().all(|l| crate::width::visible_width(l) < width), "{lines:?}");
    }

    #[test]
    fn reload_draft_keeps_the_live_draft_and_queued_messages() {
        let context = json::object! {before:"half ",after:"typed"};
        assert_eq!(reload_draft(&context, &Default::default()), "half typed");
        let queued = ["first".to_owned(), "/second".to_owned()].into();
        assert_eq!(reload_draft(&context, &queued), "first\n\n/second\n\nhalf typed");
        let empty = json::object! {before:"",after:""};
        assert_eq!(reload_draft(&empty, &queued), "first\n\n/second");
        assert_eq!(reload_draft(&empty, &Default::default()), "");
    }

    #[test]
    fn notice_block_never_splits_a_url() {
        let url = format!("https://example.invalid/{}", "a".repeat(terminal_width()));
        let block = notice_block(&format!("Share URL: {url}"));
        assert!(block.lines().any(|line| line.ends_with(&url)), "{block}");
    }

    /// Every `/help` row starts its description in the same column.
    #[test]
    fn help_descriptions_share_one_column() {
        let text = strip_ansi_and_controls(&slash_help_text(), true);
        assert!(text.contains("Install the latest version (--check only looks)"), "{text}");
        assert!(text.contains("/skill:<name> [task]"), "guide command missing from /help");
        let starts: std::collections::BTreeSet<usize> = text
            .lines()
            .filter(|line| line.starts_with("  ") && line.trim_start().starts_with(['/', '@']))
            .filter_map(|line| {
                // The description starts after the first run of 2+ spaces that follows the command.
                let body = &line[2..];
                let gap = body.find("  ")?;
                Some(2 + gap + body[gap..].len() - body[gap..].trim_start().len())
            })
            .collect();
        assert_eq!(starts.len(), 1, "description columns differ: {starts:?}\n{text}");
    }
}

#[cfg(test)]
mod mode_notice_tests {
    #[test]
    fn the_whole_notice_fits_the_panel_at_80_columns() {
        use crate::permissions::PermissionMode as Mode;
        for mode in [Mode::Unrestricted, Mode::Auto, Mode::Ask, Mode::ReadOnly] {
            assert!(super::mode_notice(mode).chars().count() <= 78, "{}", super::mode_notice(mode));
        }
    }
}

#[cfg(test)]
mod command_words_tests {
    use super::{canonical_command, closest, exit_word, missing_attachment, shell_script};

    #[test]
    fn a_command_takes_one_file_name_and_refuses_more_words() {
        let one = |arg| super::path_argument("/export", arg).unwrap();
        assert_eq!(one(""), None);
        assert_eq!(one(" a.html "), Some("a.html"));
        assert_eq!(one("\"my file.html\""), Some("my file.html"));
        for words in ["my file.html", "calc.py x.html", "\"a b\" c", "\"open"] {
            let said = super::path_argument("/export", words).unwrap_err().to_string();
            assert!(said.contains("\"my file\"") || said.contains("Put quotes"), "{said}");
        }
    }

    #[test]
    fn session_info_leaves_cache_warming_out_until_a_reply() {
        let report = crate::usage::Report::from_entries(&[], |_, _| 0.0);
        let status = json::object! {state:"inactive"};
        let text = |replies: u64| {
            let stats = json::object! {assistantMessages:replies};
            super::session_info_block(&super::SessionInfo {
                stats: &stats, name: None, cache_mode: "streaming", cache_status: &status,
                report: &report, cost: 0.0, selected: None, cost_first: false,
            })
        };
        assert!(!text(0).contains("Cache Warming") && text(1).contains("Cache Warming"));
    }

    #[test]
    fn usage_says_an_unknown_price_is_not_known() {
        let turn = json::object! {"type":"message",message:{role:"assistant",provider:"openrouter",model:"nobody/unlisted-model",
            usage:{input:10,output:5,cacheRead:0,cacheWrite:0,totalTokens:15,cost:{total:0}}}};
        let report = crate::usage::Report::from_entries(&[turn], |_, _| 0.0);
        let status = json::object! {state:"inactive"};
        let stats = json::object! {assistantMessages:1};
        let text = super::session_info_text(&super::SessionInfo {
            stats: &stats, name: None, cache_mode: "streaming", cache_status: &status,
            report: &report, cost: 0.0, selected: None, cost_first: true,
        });
        assert!(text.contains("Total: price not known") && !text.contains("$0.000"), "{text}");
    }

    #[test]
    fn leaving_counts_agents_and_commands() {
        let said = |a, s| super::running_work(a, s);
        assert_eq!(said(0, 0), None);
        assert_eq!(said(0, 1).unwrap(), "1 background command");
        assert_eq!(said(2, 0).unwrap(), "2 agents");
        assert_eq!(said(1, 2).unwrap(), "1 agent and 2 background commands");
        let edit = || Some("your unsaved edit of plan.md".to_owned());
        assert_eq!(super::leave_question(None, None), None);
        assert_eq!(super::leave_question(said(1, 0), None).unwrap(), "Exit Typo? 1 agent will be stopped.");
        assert_eq!(
            super::leave_question(said(1, 0), edit()).unwrap(),
            "Exit Typo? 1 agent will be stopped. You will lose your unsaved edit of plan.md. Press Esc to go back and save it.",
        );
        assert_eq!(super::leave_warning(false, None), None);
        assert!(super::leave_warning(true, edit()).unwrap().starts_with(
            "Exiting now stops the agents and commands still running and loses your unsaved edit of plan.md."
        ));
    }

    #[test]
    fn the_words_people_try_reach_the_right_command() {
        assert_eq!(canonical_command("/skills"), "/panel skills");
        assert_eq!(canonical_command("/cost"), "/usage");
        assert_eq!(canonical_command("/keys "), "/hotkeys");
        assert_eq!(canonical_command("keys"), "keys");
        for word in ["exit", "quit", " :q ", "bye", "/quit"] {
            assert!(exit_word(word), "{word}");
        }
        assert!(!exit_word("exit the loop") && !exit_word("Bye the way"));
        assert_eq!(shell_script("!! ls"), Some(("ls", true)));
        assert_eq!(shell_script("!ls"), Some(("ls", false)));
        assert_eq!(shell_script("!"), None);
    }

    #[test]
    fn a_near_miss_is_suggested_and_a_far_one_is_not() {
        let names = ["theme", "thinking", "model", "tree"];
        assert_eq!(closest("thema", names.into_iter()), Some("theme"));
        assert_eq!(closest("modle", names.into_iter()), Some("model"));
        assert_eq!(closest("blorp", names.into_iter()), None);
    }

    #[test]
    fn only_a_path_that_names_no_file_is_held_back() {
        let dir = std::env::temp_dir().join(format!("typo-at-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("real.md"), "x").unwrap();
        for fine in ["mail me@example.com", "ask @sam", "install @types/node", "read @real.md, please", "@real.md:12"] {
            assert_eq!(missing_attachment(fine, &dir), None, "{fine}");
        }
        for (text, path) in [("read @nope.md.", "nope.md"), ("see @./gone", "./gone"), (r#"@"a b.txt""#, "a b.txt")] {
            assert_eq!(missing_attachment(text, &dir), Some(dir.join(path).to_string_lossy().into_owned()));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod freepi_picker_tests {
    #[test]
    fn a_freepi_model_has_its_cost_in_the_price_cell() {
        let price = |model| super::freepi_price(&model);
        assert_eq!(price(json::object! { freepiTier: "free_unlimited" }), "Free Unlimited");
        assert_eq!(price(json::object! { freepiTier: "premium", freepiUsageX: 3, freepiHealthy: false }), "Credit-only · ~3x");
    }

    #[test]
    fn the_free_picker_title_fits_the_border_at_60_columns() {
        let (title, notes) = super::FREE_PICKER_TITLE.split_once('\n').unwrap();
        assert!(title.len() <= 48 && notes.contains("training"), "{title}");
    }
}

#[cfg(test)]
mod continuation_tests {
    #[test]
    fn a_message_that_ends_like_a_command_is_kept_whole() {
        for line in ["explain src/provider", "what is in docs/model"] {
            assert_eq!(super::without_typed_command(line, None), line);
            assert_eq!(super::without_typed_command(line, Some("hello")), line);
        }
        assert_eq!(super::without_typed_command("hello/login", Some("hello")), "hello");
    }

    #[test]
    fn a_reload_continuation_is_never_a_command() {
        for text in ["!touch marker", "!!touch marker", "/permissions", "  !ls", "quit", "bye"] {
            let sent = super::continuation_as_prompt(text.to_owned());
            assert!(super::shell_script(&sent).is_none() && !sent.trim_start().starts_with('/') && !super::exit_word(&sent), "{sent}");
        }
        assert_eq!(super::continuation_as_prompt("Carry on".into()), "Carry on");
    }
}

#[cfg(test)]
mod start_theme_and_card_tests {
    use super::*;

    #[test]
    fn a_saved_permission_mode_the_session_is_not_on_is_said() {
        use crate::permissions::PermissionMode::Ask;
        assert_eq!(permission_mode_note(&"ask".into(), Ask), None);
        assert_eq!(permission_mode_note(&json::JsonValue::Null, Ask), None);
        assert!(permission_mode_note(&"read-only".into(), Ask).unwrap().contains("/permissions read-only"));
        assert!(permission_mode_note(&"read-onyl".into(), Ask).unwrap().contains("must be"));
    }

    #[test]
    fn a_trusted_project_theme_is_checked_and_its_file_named() {
        let dir = std::env::temp_dir().join(format!("typo-theme-warning-{}", std::process::id()));
        let project = dir.join(".pi");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(dir.join("settings.json"), r#"{"theme":"paper"}"#).unwrap();
        std::fs::write(project.join("settings.json"), r#"{"theme":"proj"}"#).unwrap();
        let themes = crate::export::ThemeFiles::default();
        let line = theme_warning(&dir, Some(&project), &themes).unwrap();
        assert!(line.starts_with(".pi/settings.json warning: unknown theme \"proj\""), "{line}");
        assert_eq!(theme_warning(&dir, None, &themes), None);
        // A file that reads fine is a matter of its JSON; one that cannot be read is not.
        assert!(settings_advice(&dir.join("settings.json")).contains("plain JSON"));
        assert!(settings_advice(&project).contains("allowed to read"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_light_dark_pair_of_known_themes_is_known() {
        let custom = |name: &str| name == "mine";
        assert!(theme_known("paper/obsidian", custom));
        assert!(theme_known("mine/dark", custom));
        assert!(!theme_known("paper/nope", custom));
        assert!(!theme_known("paper/", custom));
        assert!(!theme_known("paper/dark/light", custom));
    }

    #[test]
    fn a_theme_file_that_does_not_load_is_named() {
        let path = std::env::temp_dir().join(format!("typo-broken-theme-{}.json", std::process::id()));
        std::fs::write(&path, "{").unwrap();
        let files = crate::export::ThemeFiles::from([("z".to_owned(), path.clone())]);
        let problems = theme_problems(&files);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains(&path.display().to_string()), "{problems:?}");
        assert!(problems[0].ends_with("; fix or delete it"), "{problems:?}");
    }

    #[test]
    fn a_cut_tip_ends_in_a_quote_only_when_it_has_one() {
        let cut = |tip: &str| {
            crate::transcript_search::strip_terminal_sequences(&laid_out(&format!("{TIP_MARK}{tip}"), 20).unwrap())
        };
        assert!(cut("First time in Typo? Type /tutorial").ends_with('…'));
        assert!(cut("Try \"fix the failing test\"").ends_with("…\""));
    }

    #[test]
    fn a_narrower_screen_redraws_the_card_instead_of_wrapping_it() {
        let card = format!(
            "{CARD_MARK} ╭{}╮\n {}\n ╰{}╯",
            "─".repeat(96),
            card_row(94, "Welcome to Typo!"),
            "─".repeat(96),
        );
        let drawn = laid_out(&card, 39).unwrap();
        let rows: Vec<String> = drawn.lines().map(crate::transcript_search::strip_terminal_sequences).collect();
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows.iter().all(|row| crate::width::visible_width(row) == 39), "{rows:?}");
        assert!(rows[1].starts_with(" │ Welcome to Typo! "), "{rows:?}");
        assert!(rows[1].ends_with(" │"), "{rows:?}");
    }
}

#[cfg(test)]
mod what_changed_tests {
    #[test]
    fn a_change_of_model_or_folder_is_said_once_and_in_one_line() {
        let here = |model: &str, cwd: &str| (Some(model.to_owned()), std::path::PathBuf::from(cwd));
        assert_eq!(super::and_what_changed("Resumed session", here("a/b", "/w"), here("a/b", "/w")), "Resumed session");
        assert_eq!(super::and_agents_stopped("Resumed session", true), "Resumed session. Running agents were stopped.");
        assert_eq!(super::and_agents_stopped("Cloned to a new session.", true), "Cloned to a new session. Running agents were stopped.");
        assert_eq!(
            super::and_what_changed("Forked to a new session.", here("a/b", "/w"), here("c/d", "/x")),
            "Forked to a new session. Switched to c/d. Working folder is now /x."
        );
    }
}

#[cfg(test)]
mod retried_attempts_tests {
    #[test]
    fn only_failures_that_were_retried_are_left_out() {
        let entry = |id: &str, stop: &str| json::object! {type:"message",id:id,message:{role:"assistant",stopReason:stop}};
        let omit = |target: &str| json::object! {type:"context_edit",targetId:target,replacement:super::Value::Null};
        let entries = [entry("a", "error"), omit("a"), entry("b", "stop"), omit("b"), entry("c", "error"), omit("c")];
        let found = super::retried_attempts(&entries.iter().collect::<Vec<_>>());
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn a_partial_reply_stays_when_every_retry_came_back_empty() {
        let entry = |id: &str, stop: &str, text: &str| json::object! {type:"message",id:id,message:{role:"assistant",stopReason:stop,content:[{"type":"text",text:text}]}};
        let omit = |target: &str| json::object! {type:"context_edit",targetId:target,replacement:super::Value::Null};
        let user = json::object! {type:"message",id:"u",message:{role:"user",content:"go"}};
        let entries = [
            entry("a", "error", "seen on screen"), omit("a"), entry("b", "error", ""), omit("b"), entry("c", "error", ""),
            user, entry("d", "error", "replaced"), omit("d"), entry("e", "stop", "the reply"),
        ];
        let mut found: Vec<_> = super::retried_attempts(&entries.iter().collect::<Vec<_>>()).into_iter().collect();
        found.sort_unstable();
        assert_eq!(found, ["b", "d"]);
    }
}

#[cfg(test)]
mod plain_answer_tests {
    use super::*;

    #[test]
    fn an_unoffered_speed_is_said_in_plain_words() {
        assert_eq!(
            speed_not_offered("fast", "openrouter"),
            "Fast mode is saved, but OpenRouter does not offer it. It works with OpenAI, Codex and Anthropic models. /fast off turns it off."
        );
        assert!(speed_not_offered("flex", "anthropic").starts_with("Flex mode is saved, but Anthropic does not offer it. It works with OpenAI and Codex models."));
    }

    #[test]
    fn an_export_error_names_its_path_once() {
        let save = "Could not save /no/a.html. Check that the folder exists and you can write to it.";
        assert_eq!(export_failure("/no/a.html", save), save);
        assert_eq!(export_failure("a.html", "disk full"), "Could not export to a.html: disk full");
        assert!(export_failure("a.html", "Cannot export in-memory session to HTML").ends_with("use /export name.jsonl."));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn an_imported_history_is_listed_by_date_and_first_message() {
        let history = crate::freepi::import::SessionRef {
            source: crate::freepi::import::Source::Claude,
            path: "h.jsonl".into(),
            id: "0000-1111".into(),
            cwd: "/p".into(),
            modified: std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400),
            first: "fix the\nlogin bug".into(),
        };
        assert_eq!(history_label(2, &history), "2. 1970-01-02  fix the login bug");
    }
}
