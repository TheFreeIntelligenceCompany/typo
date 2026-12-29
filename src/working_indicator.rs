//! Serialize the transient working line with writes to the live conversation.
use json::JsonValue;
use std::{
    io::{self, Write},
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(crate) const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const INTERVAL: Duration = Duration::from_millis(80);
/// Most commands finish sooner; after this the working line names the command.
const SLOW_COMMAND: Duration = Duration::from_secs(10);
static DEFAULT_FRAMES: LazyLock<Vec<String>> = LazyLock::new(|| FRAMES.map(str::to_owned).into());
/// Mirrors upstream `CountdownTimer`: the first tick reports the full delay.
struct Retry {
    attempt: u64,
    max_attempts: u64,
    interrupt_key: String,
    /// What failed, in a few words.
    reason: String,
}
impl Retry {
    fn message(&self) -> String {
        let key = match self.interrupt_key.as_str() {
            "" => String::new(),
            "escape" => " · Esc to stop".to_owned(),
            key => format!(" · {key} to stop"),
        };
        let long = format!("{}. Trying again ({} of {}){key}", self.reason, self.attempt, self.max_attempts);
        // The key that stops it must not fall off a narrow terminal.
        if crate::width::visible_width(&long) + 4 <= crate::interactive::terminal_width() {
            long
        } else {
            format!("{}. Retry {}/{}{key}", self.reason, self.attempt, self.max_attempts)
        }
    }
}
struct State {
    active: bool,
    visible: bool,
    dialogs: usize,
    partial_line: bool,
    drawn: bool,
    message: String,
    /// The model is reasoning; shown in place of the default message.
    thinking: bool,
    style: (String, String),
    verbatim: bool,
    embedded: bool,
    frames: Vec<String>,
    interval: Duration,
    next: Instant,
    index: usize,
    worker: bool,
    retry: Option<Retry>,
    /// The prompt editor owns the console and paints this line itself.
    framed: bool,
    /// Streamed bytes waiting for the frame owner to place them above itself.
    queued: Vec<u8>,
    since: Instant,
    /// The key that stops the turn, for the frame owner's working line.
    stop_key: String,
    /// Agents are running, so one press only offers to stop them.
    agents: bool,
    /// The shell commands the turn is waiting for, oldest first, and since when.
    commands: Vec<(String, Instant)>,
    /// Active tool calls (id, human-friendly verb such as "Reading foo.rs...").
    active_tools: Vec<(String, String)>,
    /// Live streaming telemetry for the current model response.
    stream_chars: usize,
    stream_started: Option<Instant>,
    last_delta_at: Option<Instant>,
    thought_tail: String,
    tool_preparing: bool,
    /// Reasoning is hidden (`hideThinkingBlock`, or the toggle), so none of it is previewed.
    hide_thinking: bool,
}
impl State {
    fn reset_stream(&mut self) {
        self.stream_chars = 0;
        self.stream_started = None;
        self.last_delta_at = None;
        self.thought_tail.clear();
        self.tool_preparing = false;
    }
}
impl Default for State {
    fn default() -> Self {
        Self {
            active: false,
            visible: true,
            dialogs: 0,
            partial_line: false,
            drawn: false,
            message: "Working".into(),
            thinking: false,
            style: ("\x1b[90m".into(), "\x1b[39m".into()),
            verbatim: false,
            embedded: false,
            frames: DEFAULT_FRAMES.clone(),
            interval: INTERVAL,
            next: Instant::now(),
            index: 0,
            worker: false,
            retry: None,
            framed: false,
            queued: Vec::new(),
            since: Instant::now(),
            stop_key: String::new(),
            agents: false,
            commands: Vec::new(),
            active_tools: Vec::new(),
            stream_chars: 0,
            stream_started: None,
            last_delta_at: None,
            thought_tail: String::new(),
            tool_preparing: false,
            hide_thinking: false,
        }
    }
}
static INDICATOR: LazyLock<(Mutex<State>, Condvar)> =
    LazyLock::new(|| (Mutex::default(), Condvar::new()));
fn clear(state: &mut State, out: &mut impl Write) -> io::Result<()> {
    if state.drawn {
        out.write_all(b"\r\x1b[K")?;
        state.drawn = false;
    }
    Ok(())
}
fn eligible(s: &State) -> bool {
    // A frame owner only writes whole lines above itself, so a half-streamed
    // reply or thought never shares the working line's row.
    s.active && (s.visible || s.retry.is_some()) && s.dialogs == 0 && (s.framed || !s.partial_line)
}
/// Upstream `RetryStatusIndicator` constructs its own `Loader` without the
/// working-indicator options, so retry always uses the default frames and
/// interval; custom settings only affect the normal working line.
fn frames(s: &State) -> &[String] {
    if s.retry.is_some() {
        &DEFAULT_FRAMES
    } else {
        &s.frames
    }
}
fn interval(s: &State) -> Duration {
    if s.retry.is_some() {
        INTERVAL
    } else {
        s.interval
    }
}
fn turn_line(s: &State) -> Option<String> {
    if !eligible(s) {
        return None;
    }
    let retry = s.retry.is_some();
    let elapsed_ns = s.since.elapsed().as_nanos();
    let step_ns = interval(s).as_nanos().max(1);
    let tick = (elapsed_ns / step_ns) as usize;
    let frame = if frames(s).len() > 1 {
        frames(s).get(tick % frames(s).len())
    } else {
        frames(s).first()
    }
    .map(String::as_str)
    .unwrap_or("");
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    let default_style = !retry && s.style.0 == "\x1b[90m" && s.style.1 == "\x1b[39m";
    let mut message_text = s
        .retry
        .as_ref()
        .map_or_else(
            || {
                if s.tool_preparing && s.message == "Working" {
                    "Preparing tool".into()
                } else if s.thinking && s.message == "Working" {
                    "Thinking".into()
                } else if s.message == "Working"
                    && let Some((_, active_label)) = s.active_tools.last()
                {
                    active_label.clone()
                } else {
                    s.message.clone()
                }
            },
            Retry::message,
        );
    if s.framed && !retry && !s.stop_key.is_empty() {
        let stop = if s.agents { " twice to stop all" } else { " to stop" };
        // A tool's label carries a file or tool name: clip it, not the time or the stop key.
        let tool_label = s.message == "Working"
            && s.active_tools.last().is_some_and(|(_, label)| *label == message_text);
        let line_width = crate::interactive::terminal_width().saturating_sub(1);
        let fit = |label: &str, suffix: &str| {
            let used = 2 + crate::width::visible_width(frame) + crate::width::visible_width(suffix);
            crate::session_picker::clipped_ellipsis(label, line_width.saturating_sub(used).max(8))
        };
        // A command that hangs looks the same as a thinking model unless this says so.
        message_text = match s.commands.first().map(|(_, since)| since.elapsed()) {
            Some(running) if running >= SLOW_COMMAND && s.message == "Working" => {
                let active_desc = s
                    .active_tools
                    .last()
                    .map(|(_, l)| l.as_str())
                    .filter(|l| *l != "Running command...");
                if let Some(desc) = active_desc {
                    let suffix = format!(" ({}) · {}{stop}", duration(running), s.stop_key);
                    format!("{}{suffix}", fit(desc, &suffix))
                } else {
                    format!("Running a command for {} · {}{stop}", duration(running), s.stop_key)
                }
            }
            // A `!command` the user started.
            _ if s.message == "Running" => format!("Running · {} · {} stop", duration(s.since.elapsed()), s.stop_key),
            _ => {
                let elapsed = s.since.elapsed();
                let live = format_stream_telemetry(s, elapsed);
                let label = if s.stream_chars == 0
                    && s.commands.is_empty()
                    && s.active_tools.is_empty()
                    && s.message == "Working"
                    && !s.thinking
                    && !s.tool_preparing
                    && elapsed >= Duration::from_secs(10)
                {
                    "Waiting for model"
                } else {
                    message_text.as_str()
                };
                let suffix = if live.is_empty() {
                    format!(" · {} · {}{stop}", duration(elapsed), s.stop_key)
                } else {
                    format!(" · {} · {live} · {}{stop}", duration(elapsed), s.stop_key)
                };
                if tool_label {
                    format!("{}{suffix}", fit(label, &suffix))
                } else {
                    format!("{label}{suffix}")
                }
            }
        };
    }
    if ASKING.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        message_text = "Waiting for your answer above".into();
    }
    let text = if no_color {
        if frame.is_empty() {
            format!(" {message_text}")
        } else {
            format!(" {frame} {message_text}")
        }
    } else if retry {
        let styled_msg = crate::canvas::muted(&message_text);
        if frame.is_empty() {
            format!(" {styled_msg}")
        } else {
            format!(" {} {styled_msg}", crate::canvas::warning(frame))
        }
    } else if default_style {
        let styled_msg = if s.verbatim {
            crate::canvas::muted(&message_text)
        } else {
            shimmer_text(&message_text, tick)
        };
        if frame.is_empty() {
            format!(" {styled_msg}")
        } else if s.verbatim {
            format!(" {frame} {styled_msg}")
        } else {
            format!(" {} {styled_msg}", crate::canvas::accent(frame))
        }
    } else {
        let (start, end) = (s.style.0.as_str(), s.style.1.as_str());
        let message = format!("{start}{message_text}{end}");
        if frame.is_empty() {
            format!(" {message}")
        } else if s.verbatim {
            format!(" {frame} {message}")
        } else {
            format!(" {start}{frame}{end} {message}")
        }
    };
    let width = crate::interactive::terminal_width().saturating_sub(1);
    let line = crate::editor_layout::status_line(&text, width);
    (!line.is_empty()).then_some(line)
}

/// Sweep a 4-character accent highlight across muted status text so long
/// thinking/tool waits visibly stay alive even between streaming deltas.
fn shimmer_text(text: &str, tick: usize) -> String {
    let char_count = text.chars().count();
    if char_count == 0 {
        return String::new();
    }
    const WINDOW: usize = 4;
    const PAUSE: usize = 10;
    let cycle = char_count + WINDOW + PAUSE;
    let pos = tick % cycle;
    let hi_start = pos.saturating_sub(WINDOW);
    let hi_end = pos.min(char_count);
    if hi_start >= hi_end || hi_start >= char_count {
        return crate::canvas::muted(text);
    }
    let byte_at = |target: usize| -> usize {
        text.char_indices()
            .nth(target)
            .map(|(idx, _)| idx)
            .unwrap_or(text.len())
    };
    let b0 = byte_at(hi_start);
    let b1 = byte_at(hi_end);
    let mut out = String::with_capacity(text.len() + 48);
    if b0 > 0 {
        out.push_str(&crate::canvas::muted(&text[..b0]));
    }
    if b1 > b0 {
        out.push_str(&crate::canvas::accent(&text[b0..b1]));
    }
    if b1 < text.len() {
        out.push_str(&crate::canvas::muted(&text[b1..]));
    }
    out
}
fn paint(s: &mut State, out: &mut impl Write) -> io::Result<()> {
    if s.embedded {
        let retry = s.retry.is_some();
        let frame = frames(s)
            .get(s.index)
            .map(String::as_str)
            .unwrap_or("")
            .to_owned();
        let message = s
            .retry
            .as_ref()
            .map_or_else(|| s.message.clone(), Retry::message);
        crate::terminal::publish_working_frame(
            s.active && s.visible,
            &frame,
            &message,
            s.verbatim && !retry,
        );
    }
    if s.framed {
        return Ok(());
    }
    clear(s, out)?;
    if let Some(line) = turn_line(s) {
        write!(out, "{line}\r")?;
        s.drawn = true;
    }
    out.flush()
}
pub(crate) fn current_phase_summary() -> Option<String> {
    let s = INDICATOR.0.lock().unwrap();
    if !s.active {
        return None;
    }
    if let Some(ref retry) = s.retry {
        return Some(retry.message());
    }
    let elapsed = Instant::now().saturating_duration_since(s.since).as_secs();
    let label = if s.thinking { "Thinking" } else { s.message.as_str() };
    let dur = if elapsed < 60 {
        format!("{elapsed}s")
    } else {
        format!("{}m {}s", elapsed / 60, elapsed % 60)
    };
    Some(format!("{label} · {dur}"))
}

fn animating(s: &State) -> bool {
    s.active && (s.retry.is_some() || (s.visible && frames(s).len() > 1))
}
fn animate(s: &mut State) {
    if animating(s) && !s.worker {
        s.worker = true;
        std::thread::spawn(animation);
    }
}
fn animation() {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    while animating(&s) {
        if !eligible(&s) {
            s = wake.wait(s).unwrap();
            continue;
        }
        let delay = s.next.saturating_duration_since(Instant::now());
        if !delay.is_zero() {
            s = wake.wait_timeout(s, delay).unwrap().0;
            continue;
        }
        let frame_count = frames(&s).len();
        if frame_count == 0 {
            s = wake.wait(s).unwrap();
            continue;
        }
        s.index = (s.index + 1) % frame_count;
        s.next = Instant::now() + interval(&s);
        if paint(&mut s, &mut io::stdout().lock()).is_err() {
            break;
        }
    }
    s.worker = false;
}
pub(crate) fn active(active: bool) -> io::Result<()> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    let changing_retry = active && s.retry.is_some();
    if s.active == active && !changing_retry {
        return Ok(());
    }
    if !active || changing_retry {
        // A failed turn, or a retried turn that is running normally again,
        // must not leave the countdown behind.
        s.retry = None;
    }
    s.active = active;
    s.thinking = false;
    s.partial_line = false;
    if !active {
        s.active_tools.clear();
        s.reset_stream();
    }
    s.index = 0;
    s.since = Instant::now();
    s.next = Instant::now() + s.interval;
    animate(&mut s);
    wake.notify_all();
    paint(&mut s, &mut io::stdout().lock())
}
/// Show upstream Pi's retry countdown in place of the working spinner.
pub(crate) fn retry_start(
    attempt: u64,
    max_attempts: u64,
    interrupt_key: &str,
    reason: &str,
) -> io::Result<()> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    s.retry = Some(Retry {
        attempt,
        max_attempts,
        interrupt_key: interrupt_key.to_owned(),
        reason: clean(reason),
    });
    s.active = true;
    s.partial_line = false;
    s.index = 0;
    s.since = Instant::now();
    s.next = Instant::now() + INTERVAL;
    animate(&mut s);
    wake.notify_all();
    paint(&mut s, &mut std::io::stdout().lock())
}
/// Clear the retry status. A failed or cancelled retry also stops the line;
/// a recovered retry leaves the normal working indicator running.
pub(crate) fn retry_end(success: bool) -> io::Result<()> {
    if !success {
        return active(false);
    }
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    if s.retry.take().is_some() {
        s.index = 0;
        s.since = Instant::now();
        s.next = Instant::now() + s.interval;
        wake.notify_all();
        paint(&mut s, &mut std::io::stdout().lock())?;
    }
    Ok(())
}
fn clean(v: &str) -> String {
    crate::interactive::transcript::renderer_text(v).replace(['\t', '\r', '\n'], " ")
}
pub(crate) fn configure(change: &JsonValue) -> io::Result<()> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    if change["style"].len() == 2 {
        let sgr = crate::interactive::transcript::styles();
        let escapes = |v: &JsonValue| {
            sgr.find_iter(v.as_str().unwrap_or(""))
                .map(|m| m.as_str())
                .collect()
        };
        s.style = (escapes(&change["style"][0]), escapes(&change["style"][1]));
    } else if change.has_key("style") {
        s.style = ("\x1b[90m".into(), "\x1b[39m".into());
    }
    if let Some(embedded) = change["embedded"].as_bool() {
        s.embedded = embedded;
    }
    if change.has_key("visible") {
        let visible = change["visible"].as_bool().unwrap_or(true);
        if visible && !s.visible {
            s.index = 0;
            s.next = Instant::now() + s.interval;
        }
        s.visible = visible;
    }
    if change.has_key("message") {
        s.message = clean(change["message"].as_str().unwrap_or("Working"));
    }
    if change.has_key("indicator") {
        let opts = &change["indicator"];
        s.verbatim = opts.is_object();
        s.frames = if opts["frames"].is_array() {
            opts["frames"]
                .members()
                .filter_map(|v| v.as_str().map(clean))
                .collect()
        } else {
            FRAMES.map(str::to_owned).into()
        };
        let millis = opts["intervalMs"]
            .as_f64()
            .filter(|n| *n > 0.0 && n.is_finite())
            .unwrap_or(80.0);
        s.interval = Duration::from_millis((millis as u64).clamp(1, i32::MAX as u64));
        s.index = 0;
        s.next = Instant::now() + s.interval;
    }
    animate(&mut s);
    wake.notify_all();
    if s.active {
        paint(&mut s, &mut io::stdout().lock())?;
    }
    Ok(())
}
/// Replace the indicator's label (e.g. while `/compact` runs) and return the old one.
pub(crate) fn swap_message(message: &str) -> String {
    let (lock, _) = &*INDICATOR;
    std::mem::replace(&mut lock.lock().unwrap().message, message.to_owned())
}
/// Says that a request waits for its turn, until dropped.
pub(crate) struct WaitingInLine(String);
impl WaitingInLine {
    pub(crate) fn start() -> Self {
        Self(swap_message("Waiting for a free request slot"))
    }
    pub(crate) fn ahead(&self, ahead: usize) {
        let more = if ahead == 0 { String::new() } else { format!(" ({ahead} ahead)") };
        swap_message(&format!("Waiting for a free request slot{more}"));
    }
}
impl Drop for WaitingInLine {
    fn drop(&mut self) {
        swap_message(&self.0);
    }
}
/// The working line of `/compact` and of an automatic compaction.
pub(crate) const COMPACTING: &str = "Compacting context · Esc to stop";

/// The label and whether the line showed, from before an automatic compaction.
static BEFORE_COMPACTING: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// Show "Compacting context" while an automatic compaction runs, then put the line back as it was:
/// gone after a reply, still working in the middle of one.
pub(crate) fn compacting(on: bool) -> io::Result<()> {
    let mut before = BEFORE_COMPACTING.lock().unwrap_or_else(|e| e.into_inner());
    if on {
        let shown = INDICATOR.0.lock().unwrap().active;
        *before = Some((swap_message(COMPACTING), shown));
        // A fresh start, so the time on the line is the compaction's own.
        active(false)?;
        active(true)
    } else if let Some((label, shown)) = before.take() {
        active(false)?;
        swap_message(&label);
        active(shown)
    } else {
        Ok(())
    }
}
/// Human-friendly verb for an active tool call shown on the working line and subagent panel.
pub(crate) fn format_tool_activity(tool_name: &str, args: &JsonValue) -> String {
    // The model chooses these names, so no escape or control character may reach the terminal.
    let safe = |s: &str| crate::interactive::strip_ansi_and_controls(s, false);
    let tool_name = safe(tool_name);
    let path_base = args["path"]
        .as_str()
        .or_else(|| args["file_path"].as_str())
        .and_then(|p| std::path::Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .map(safe)
        .filter(|s| !s.is_empty());
    match tool_name.as_str() {
        "read" => match path_base {
            Some(name) => format!("Reading {name}..."),
            None => "Reading file...".into(),
        },
        "edit" => match path_base {
            Some(name) => format!("Editing {name}..."),
            None => "Editing file...".into(),
        },
        "write" => match path_base {
            Some(name) => format!("Writing {name}..."),
            None => "Writing file...".into(),
        },
        "bash" | "powershell" => {
            if let Some(desc) = args["description"]
                .as_str()
                .map(safe)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
            {
                let clipped = crate::session_picker::clipped_ellipsis(&desc, 48);
                if clipped.ends_with("...") || clipped.ends_with('…') {
                    clipped
                } else {
                    format!("{clipped}...")
                }
            } else {
                "Running command...".into()
            }
        }
        "grep" => "Searching files...".into(),
        "find" => "Finding files...".into(),
        "ls" => "Listing directory...".into(),
        other if !other.is_empty() => format!("Running {other}..."),
        _ => "Working".into(),
    }
}

/// A tool call started or ended; tracks both long-running shell commands and
/// human-readable active tool verbs for the live working indicator.
pub(crate) fn tool(event: &JsonValue) {
    let mut s = INDICATOR.0.lock().unwrap_or_else(|e| e.into_inner());
    let id = event["toolCallId"].as_str().unwrap_or_default();
    match event["type"].as_str() {
        Some("tool_execution_start") => {
            let tool_name = event["toolName"].as_str().unwrap_or("");
            if tool_name == "bash" {
                s.commands.push((id.to_owned(), Instant::now()));
            }
            let label = format_tool_activity(tool_name, &event["args"]);
            s.active_tools.retain(|(running, _)| running != id);
            s.active_tools.push((id.to_owned(), label));
        }
        Some("tool_execution_end") => {
            s.commands.retain(|(running, _)| running != id);
            s.active_tools.retain(|(running, _)| running != id);
        }
        Some("agent_start" | "agent_end") => {
            s.commands.clear();
            s.active_tools.clear();
        }
        _ => {}
    }
}
/// The key that stops the turn, once a command has run so long that a person wonders
/// whether it is stuck.
pub(crate) fn slow_command() -> Option<String> {
    let s = INDICATOR.0.lock().unwrap_or_else(|e| e.into_inner());
    s.commands.first().is_some_and(|(_, since)| since.elapsed() >= SLOW_COMMAND).then(|| s.stop_key.clone())
}
/// `45s`, `3m 05s`.
fn duration(time: Duration) -> String {
    match time.as_secs() {
        s @ 0..60 => format!("{s}s"),
        s => format!("{}m {:02}s", s / 60, s % 60),
    }
}
/// Whether the model is reasoning right now.
pub(crate) fn thinking(thinking: bool) {
    INDICATOR.0.lock().unwrap_or_else(|e| e.into_inner()).thinking = thinking;
}

/// Whether reasoning is hidden, so the live preview and snippet stay off.
pub(crate) fn hide_thinking(hide: bool) {
    INDICATOR.0.lock().unwrap_or_else(|e| e.into_inner()).hide_thinking = hide;
}

/// Observe live streaming deltas (`thinking_delta`, `text_delta`,
/// `toolcall_delta`) so the working line shows live token counts, tok/s,
/// a rolling thought snippet, and quiet/stall warnings.
pub(crate) fn observe_stream_event(event: &JsonValue) {
    let mut s = INDICATOR.0.lock().unwrap_or_else(|e| e.into_inner());
    match event["type"].as_str().unwrap_or("") {
        "message_update" => {
            let ame = &event["assistantMessageEvent"];
            let kind = ame["type"].as_str().unwrap_or("");
            let delta = ame["delta"].as_str().unwrap_or("");
            match kind {
                "thinking_start" => {
                    s.thinking = true;
                    s.tool_preparing = false;
                    s.last_delta_at = Some(Instant::now());
                    if s.stream_started.is_none() {
                        s.stream_started = s.last_delta_at;
                    }
                }
                "thinking_delta" => {
                    s.thinking = true;
                    s.tool_preparing = false;
                    let now = Instant::now();
                    if s.stream_started.is_none() {
                        s.stream_started = Some(now);
                    }
                    s.last_delta_at = Some(now);
                    s.stream_chars = s.stream_chars.saturating_add(delta.chars().count());
                    if !delta.is_empty() {
                        update_thought_tail(&mut s.thought_tail, delta);
                    }
                }
                "thinking_end" => {
                    s.thinking = false;
                }
                "text_delta" => {
                    s.thinking = false;
                    s.tool_preparing = false;
                    let now = Instant::now();
                    if s.stream_started.is_none() {
                        s.stream_started = Some(now);
                    }
                    s.last_delta_at = Some(now);
                    s.stream_chars = s.stream_chars.saturating_add(delta.chars().count());
                }
                "toolcall_start" | "toolcall_delta" => {
                    s.thinking = false;
                    s.tool_preparing = true;
                    let now = Instant::now();
                    if s.stream_started.is_none() {
                        s.stream_started = Some(now);
                    }
                    s.last_delta_at = Some(now);
                    s.stream_chars = s.stream_chars.saturating_add(delta.chars().count());
                }
                "toolcall_end" => {
                    s.tool_preparing = false;
                }
                _ => {}
            }
        }
        "agent_start" | "message_start" | "message_end" | "tool_execution_start" => {
            s.thinking = false;
            s.reset_stream();
        }
        _ => {}
    }
}

fn update_thought_tail(buf: &mut String, delta: &str) {
    let clean = crate::interactive::strip_ansi_and_controls(delta, true);
    buf.push_str(&clean);
    // Keep only the last ~640 bytes so memory stays tiny during long reasoning
    // turns while retaining enough text for a 3-line rolling preview.
    if buf.len() > 640 {
        let mut cut = buf.len() - 640;
        while !buf.is_char_boundary(cut) {
            cut += 1;
        }
        buf.drain(..cut);
    }
}

const UNIVERSAL_WAIT_TIPS: &[&str] = &[
    "Tip: Type ? <question> or /aside to ask a side question without interrupting",
    "Tip: /coordinator lets you assign specialist models (planner, implementor, reviewer)",
    "Tip: /panel shows live subagents, usage, skills, and changed files",
    "Tip: /feedback triages a session and turns lessons into reusable skills",
];

const WIDE_WAIT_TIP: &str =
    "Tip: Click any Write or Edit block to inspect its git diff side-by-side";

/// Quiet one-line contextual tip shown under the working line while genuinely
/// waiting (>= 6s) and when live thinking lines are not already shown.
pub(crate) fn wait_tip_row(width: usize) -> Option<String> {
    if width < 44 || ASKING.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return None;
    }
    let (lock, _) = &*INDICATOR;
    let s = lock.lock().unwrap_or_else(|e| e.into_inner());
    let waiting_for_work =
        s.thinking || !s.commands.is_empty() || !s.active_tools.is_empty() || s.stream_chars == 0;
    if !s.framed
        || !eligible(&s)
        || s.retry.is_some()
        || s.message != "Working"
        || !waiting_for_work
        || (s.thinking && !s.hide_thinking && !s.thought_tail.is_empty())
    {
        return None;
    }
    let wait_since = if !s.commands.is_empty() || !s.active_tools.is_empty() {
        s.commands
            .first()
            .map(|(_, t)| *t)
            .unwrap_or(s.since)
    } else {
        s.last_delta_at.unwrap_or(s.since)
    };
    let elapsed_secs = wait_since.elapsed().as_secs();
    if elapsed_secs < 6 {
        return None;
    }
    Some(format_wait_tip(elapsed_secs, width))
}

fn format_wait_tip(elapsed_secs: u64, width: usize) -> String {
    let tip_count = if width >= 80 {
        UNIVERSAL_WAIT_TIPS.len() + 1
    } else {
        UNIVERSAL_WAIT_TIPS.len()
    };
    let idx = ((elapsed_secs / 20) as usize) % tip_count;
    let raw = if idx < UNIVERSAL_WAIT_TIPS.len() {
        UNIVERSAL_WAIT_TIPS[idx]
    } else {
        WIDE_WAIT_TIP
    };
    let tip = crate::session_picker::clipped_ellipsis(raw, width.saturating_sub(5));
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    if no_color {
        format!("   > {tip}")
    } else {
        format!("   {}", crate::canvas::dim(&format!("↳ {tip}")))
    }
}

/// Up to 3 compact rolling lines of the model's live reasoning stream, shown
/// directly above the working line while the model is thinking and cleared as
/// soon as thinking ends.
pub(crate) fn live_thinking_rows(width: usize) -> Vec<String> {
    if width < 24 || ASKING.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return Vec::new();
    }
    let (lock, _) = &*INDICATOR;
    thought_rows(&lock.lock().unwrap_or_else(|e| e.into_inner()), width)
}

fn thought_rows(s: &State, width: usize) -> Vec<String> {
    if !s.framed || !eligible(s) || !s.thinking || s.hide_thinking || s.thought_tail.is_empty() {
        return Vec::new();
    }
    format_live_thinking_rows(&s.thought_tail, width)
}

fn format_live_thinking_rows(buf: &str, width: usize) -> Vec<String> {
    const MAX_LINES: usize = 3;
    let inner_width = width.saturating_sub(4).max(16);
    let mut wrapped: Vec<String> = Vec::new();
    for raw_line in buf.lines() {
        let collapsed: String = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            continue;
        }
        for part in crate::wrap::wrap_text_with_ansi(&collapsed, inner_width) {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                wrapped.push(trimmed.to_owned());
            }
        }
    }
    if wrapped.is_empty() {
        return Vec::new();
    }
    let start = wrapped.len().saturating_sub(MAX_LINES);
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    wrapped[start..]
        .iter()
        .map(|line| {
            if no_color {
                format!(" | {line}")
            } else {
                format!(" {} {}", crate::canvas::dim("│"), crate::canvas::dim(line))
            }
        })
        .collect()
}

fn latest_thought_snippet(buf: &str) -> Option<String> {
    let last_line = buf
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| l.chars().count() >= 4)?;
    let collapsed: String = last_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    Some(crate::session_picker::clipped_ellipsis(&collapsed, 44))
}

fn fmt_est_tokens(tokens: usize) -> String {
    if tokens >= 1000 {
        format!("~{:.1}k tok", tokens as f64 / 1000.0)
    } else {
        format!("~{tokens} tok")
    }
}

fn format_stream_telemetry(s: &State, elapsed: Duration) -> String {
    let tokens = if s.stream_chars == 0 {
        0
    } else {
        (s.stream_chars / 4).max(1)
    };
    if tokens == 0 {
        if s.commands.is_empty() && elapsed >= Duration::from_secs(10) {
            return "0 tok yet".to_owned();
        }
        return String::new();
    }
    let mut parts = Vec::new();
    let mut tok_part = fmt_est_tokens(tokens);
    if let Some(started) = s.stream_started {
        let secs = started.elapsed().as_secs_f64();
        if secs >= 2.0 && tokens >= 16 {
            let rate = (tokens as f64 / secs).round() as usize;
            if rate > 0 {
                tok_part.push_str(&format!(" ({rate} tok/s)"));
            }
        }
    }
    parts.push(tok_part);
    let quiet_secs = s
        .last_delta_at
        .map(|t| t.elapsed().as_secs())
        .unwrap_or(0);
    if quiet_secs >= 15 {
        parts.push(format!("quiet {}", duration(Duration::from_secs(quiet_secs))));
    } else if s.thinking
        && !s.framed
        && let Some(snippet) = latest_thought_snippet(&s.thought_tail)
    {
        parts.push(format!("“{snippet}”"));
    }
    parts.join(" · ")
}
pub(crate) fn dialog(open: bool) -> io::Result<()> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    s.dialogs = if open {
        s.dialogs + 1
    } else {
        s.dialogs.saturating_sub(1)
    };
    wake.notify_all();
    if s.active {
        paint(&mut s, &mut io::stdout().lock())?;
    }
    Ok(())
}
/// Hand the console to the prompt editor for the duration of a turn. Streamed
/// output is queued instead of written so the frame owner can place it above
/// its own rows. Returns the bytes queued while the frame had no owner.
pub(crate) fn framed(framed: bool) -> Vec<u8> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    s.framed = framed;
    s.drawn = false;
    s.partial_line = false;
    s.since = Instant::now();
    if !framed {
        s.active_tools.clear();
        s.reset_stream();
    }
    wake.notify_all();
    std::mem::take(&mut s.queued)
}
/// The working line for a frame owner, or `None` when the indicator is hidden.
pub(crate) fn turn_line_frame() -> Option<String> {
    let (lock, _) = &*INDICATOR;
    let s = lock.lock().unwrap();
    s.framed.then(|| turn_line(&s)).flatten()
}
pub(crate) fn agents_running(agents: bool) {
    INDICATOR.0.lock().unwrap_or_else(|e| e.into_inner()).agents = agents;
}
pub(crate) fn stop_key(key: &str) {
    INDICATOR.0.lock().unwrap().stop_key = if key == "escape" { "Esc".to_owned() } else { key.to_owned() };
}
pub(crate) fn turn_interval() -> Duration {
    let (lock, _) = &*INDICATOR;
    interval(&lock.lock().unwrap())
}
pub(crate) fn take_output() -> Vec<u8> {
    let (lock, _) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    std::mem::take(&mut s.queued)
}
pub(crate) fn pending_output() -> bool {
    let (lock, _) = &*INDICATOR;
    !lock.lock().unwrap().queued.is_empty()
}
static ASKING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// While one lives, the working line says the turn waits for the user.
pub(crate) struct Asking;
impl Asking {
    /// Call before the question opens: the editor gets one frame to say so under it.
    pub(crate) fn start() -> Self {
        ASKING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let wait = turn_interval().min(Duration::from_millis(120));
        std::thread::sleep(wait * 2);
        Self
    }
}
impl Drop for Asking {
    fn drop(&mut self) {
        ASKING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}
pub(crate) fn open_dialogs() -> usize {
    let (lock, _) = &*INDICATOR;
    lock.lock().unwrap().dialogs
}
pub(crate) fn output(bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    if s.framed {
        s.queued.extend_from_slice(bytes);
        if s.active {
            s.partial_line = !bytes.ends_with(b"\n");
        }
        wake.notify_all();
        return Ok(());
    }
    let mut out = io::stdout().lock();
    clear(&mut s, &mut out)?;
    out.write_all(bytes)?;
    if s.active {
        // The editor and streamed text share the cursor. A partially written
        // line belongs to the renderer until it is terminated.
        s.partial_line = !bytes.ends_with(b"\n");
        wake.notify_all();
        paint(&mut s, &mut out)?;
    }
    out.flush()
}

#[cfg(test)]
mod stream_telemetry_tests {
    use super::*;

    #[test]
    fn formats_live_tokens_thought_snippet_and_quiet_stall() {
        let mut s = State::default();
        s.thinking = true;
        s.stream_chars = 400;
        s.stream_started = Some(Instant::now() - Duration::from_secs(5));
        s.last_delta_at = Some(Instant::now());
        update_thought_tail(&mut s.thought_tail, "Checking why the mutex deadlocked\n");

        let live = format_stream_telemetry(&s, Duration::from_secs(6));
        assert!(live.contains("~100 tok"), "{live}");
        assert!(live.contains("tok/s"), "{live}");
        assert!(live.contains("Checking why the mutex deadlocked"), "{live}");

        // Quiet for 20s switches from snippet to explicit quiet warning.
        s.last_delta_at = Some(Instant::now() - Duration::from_secs(20));
        let stalled = format_stream_telemetry(&s, Duration::from_secs(26));
        assert!(stalled.contains("quiet 20s"), "{stalled}");

        // Zero tokens after 12s shows explicit "0 tok yet".
        let empty = State::default();
        assert_eq!(
            format_stream_telemetry(&empty, Duration::from_secs(12)),
            "0 tok yet"
        );
    }

    #[test]
    fn shimmer_text_preserves_utf8_content_across_ticks() {
        let sample = "Thinking · 1m 05s · ~1.2k tok · Esc to stop";
        for tick in 0..80 {
            let rendered = shimmer_text(sample, tick);
            let stripped = crate::interactive::strip_ansi_and_controls(&rendered, false);
            assert_eq!(stripped, sample, "tick {tick}");
        }
    }

    #[test]
    fn live_thinking_rows_caps_at_three_rolling_lines() {
        let mut buf = String::new();
        update_thought_tail(
            &mut buf,
            "First reasoning paragraph.\nSecond reasoning paragraph.\nThird reasoning paragraph.\nFourth reasoning paragraph.\n",
        );
        let rows = format_live_thinking_rows(&buf, 80);
        assert_eq!(rows.len(), 3, "{rows:?}");
        let plain: Vec<String> = rows
            .iter()
            .map(|r| crate::interactive::strip_ansi_and_controls(r, false))
            .collect();
        assert!(plain[0].contains("Second reasoning paragraph."));
        assert!(plain[2].contains("Fourth reasoning paragraph."));
    }

    #[test]
    fn format_tool_activity_names_files_and_verbs() {
        let read_args = json::object! { path: "/tmp/src/working_indicator.rs" };
        assert_eq!(format_tool_activity("read", &read_args), "Reading working_indicator.rs...");
        let edit_args = json::object! { path: "src/turn_input.rs" };
        assert_eq!(format_tool_activity("edit", &edit_args), "Editing turn_input.rs...");
        assert_eq!(format_tool_activity("bash", &JsonValue::new_object()), "Running command...");
        let bash_desc = json::object! { command: "pytest -q", description: "Run unit tests" };
        assert_eq!(format_tool_activity("bash", &bash_desc), "Run unit tests...");
        assert_eq!(format_tool_activity("grep", &JsonValue::new_object()), "Searching files...");
    }

    #[test]
    fn a_tool_name_or_file_name_cannot_write_to_the_terminal() {
        let path = "src/a\x1b]52;c;cHduZWQ=\x07b\n.rs";
        for name in ["read", "edit", "write"] {
            let label = format_tool_activity(name, &json::object! { path: path });
            assert!(!label.chars().any(char::is_control), "{label:?}");
        }
        let label = format_tool_activity("mcp\x1b[2Jtool", &json::object! {});
        assert_eq!(label, "Running mcptool...");
    }

    #[test]
    fn a_long_file_name_leaves_the_time_and_the_stop_key_on_the_line() {
        let label = format!("Editing {}.rs...", "a_really_long_component_name_".repeat(20));
        let s = State {
            active: true,
            framed: true,
            stop_key: "Esc".into(),
            active_tools: vec![("1".into(), label)],
            ..State::default()
        };
        let line = crate::interactive::strip_ansi_and_controls(&turn_line(&s).unwrap(), false);
        assert!(line.ends_with("… · 0s · Esc to stop"), "{line:?}");
    }

    #[test]
    fn hidden_thinking_is_not_previewed() {
        let mut s = State { active: true, framed: true, thinking: true, ..State::default() };
        update_thought_tail(&mut s.thought_tail, "a private line of reasoning\n");
        assert!(!thought_rows(&s, 80).is_empty());
        s.hide_thinking = true;
        assert!(thought_rows(&s, 80).is_empty());
    }

    #[test]
    fn format_wait_tip_rotates_and_clips_cleanly() {
        let t0 = crate::interactive::strip_ansi_and_controls(&format_wait_tip(6, 100), false);
        let t1 = crate::interactive::strip_ansi_and_controls(&format_wait_tip(26, 100), false);
        assert!(t0.contains("Tip:"), "{t0}");
        assert_ne!(t0, t1);
    }
}
