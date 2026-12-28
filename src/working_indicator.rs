//! Serialize the transient working line with writes to the live conversation.
use json::JsonValue;
use std::{
    io::{self, Write},
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const INTERVAL: Duration = Duration::from_millis(80);
static DEFAULT_FRAMES: LazyLock<Vec<String>> = LazyLock::new(|| FRAMES.map(str::to_owned).into());
/// Mirrors upstream `CountdownTimer`: the first tick reports the full delay.
struct Retry {
    attempt: u64,
    max_attempts: u64,
    deadline: Instant,
    interrupt_key: String,
}
impl Retry {
    fn remaining_seconds(&self) -> u64 {
        let millis = self
            .deadline
            .saturating_duration_since(Instant::now())
            .as_millis();
        u64::try_from(millis.div_ceil(1000)).unwrap_or(u64::MAX)
    }
    fn message(&self) -> String {
        format!(
            "Retrying ({}/{}) in {}s... ({} to cancel)",
            self.attempt,
            self.max_attempts,
            self.remaining_seconds(),
            self.interrupt_key
        )
    }
}
/// Live turn phase for the working indicator, with automatic stall hints.
#[derive(Clone, Debug)]
pub(crate) enum TurnPhase {
    Working {
        started_at: Instant,
    },
    WaitingModel {
        started_at: Instant,
    },
    Streaming {
        started_at: Instant,
    },
    Tool {
        label: String,
        started_at: Instant,
        last_output_at: Instant,
    },
}

fn fmt_seconds(sec: u64) -> String {
    if sec < 60 {
        format!("{sec}s")
    } else {
        format!("{}m {}s", sec / 60, sec % 60)
    }
}

/// Phase-aware working line with automatic stall hints for slow model responses
/// or silent commands (matching FreePi CLI's `formatWorkingPhase`).
pub(crate) fn format_working_phase(phase: &TurnPhase, now: Instant) -> String {
    match phase {
        TurnPhase::Working { started_at } => {
            let elapsed = now.saturating_duration_since(*started_at).as_secs();
            let base = format!("Working · {}", fmt_seconds(elapsed));
            if elapsed >= 30 {
                format!("{base} (slow response — Esc to cancel)")
            } else {
                base
            }
        }
        TurnPhase::WaitingModel { started_at } => {
            let elapsed = now.saturating_duration_since(*started_at).as_secs();
            let base = format!("Waiting for model · {}", fmt_seconds(elapsed));
            if elapsed >= 30 {
                format!("{base} (slow response — Esc to cancel)")
            } else {
                base
            }
        }
        TurnPhase::Streaming { started_at } => {
            let elapsed = now.saturating_duration_since(*started_at).as_secs();
            format!("Writing response · {}", fmt_seconds(elapsed))
        }
        TurnPhase::Tool {
            label,
            started_at,
            last_output_at,
        } => {
            let elapsed = now.saturating_duration_since(*started_at).as_secs();
            let silent = now.saturating_duration_since(*last_output_at).as_secs();
            let base = format!("Running {label} · {}", fmt_seconds(elapsed));
            if silent >= 45 {
                format!("{base} (no output for {} — Esc to stop)", fmt_seconds(silent))
            } else {
                base
            }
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
    custom_message: bool,
    phase: Option<TurnPhase>,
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
            custom_message: false,
            phase: None,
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
    s.active && (s.visible || s.retry.is_some()) && s.dialogs == 0 && !s.partial_line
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
    let frame = if frames(s).len() > 1 {
        let elapsed = s.since.elapsed().as_nanos();
        let interval = interval(s).as_nanos().max(1);
        frames(s).get((elapsed / interval) as usize % frames(s).len())
    } else {
        frames(s).first()
    }
    .map(String::as_str)
    .unwrap_or("");
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    let default_style = !retry && s.style.0 == "\x1b[90m" && s.style.1 == "\x1b[39m";
    let message_text = s
        .retry
        .as_ref()
        .map(Retry::message)
        .or_else(|| {
            (!s.custom_message)
                .then_some(s.phase.as_ref())
                .flatten()
                .map(|p| format_working_phase(p, Instant::now()))
        })
        .unwrap_or_else(|| s.message.clone());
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
        let styled_msg = crate::canvas::muted(&message_text);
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
    if let Some(ref phase) = s.phase {
        return Some(format_working_phase(phase, Instant::now()));
    }
    let elapsed = Instant::now().saturating_duration_since(s.since).as_secs();
    Some(format!("{} · {}", s.message, fmt_seconds(elapsed)))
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
    if !active {
        s.phase = None;
    } else if s.phase.is_none() {
        s.phase = Some(TurnPhase::Working {
            started_at: Instant::now(),
        });
    }
    s.active = active;
    s.partial_line = false;
    s.index = 0;
    s.since = Instant::now();
    s.next = Instant::now() + s.interval;
    animate(&mut s);
    wake.notify_all();
    paint(&mut s, &mut io::stdout().lock())
}
pub(crate) fn set_phase(phase: TurnPhase) {
    let (lock, wake) = &*INDICATOR;
    if let Ok(mut s) = lock.lock() {
        if !s.active {
            return;
        }
        s.phase = Some(phase);
        wake.notify_all();
    }
}

pub(crate) fn set_streaming_phase() {
    let (lock, wake) = &*INDICATOR;
    if let Ok(mut s) = lock.lock() {
        if !s.active {
            return;
        }
        if matches!(s.phase, Some(TurnPhase::Streaming { .. } | TurnPhase::Tool { .. })) {
            return;
        }
        s.phase = Some(TurnPhase::Streaming {
            started_at: Instant::now(),
        });
        wake.notify_all();
    }
}

pub(crate) fn touch_tool_output() {
    let (lock, _) = &*INDICATOR;
    if let Ok(mut s) = lock.lock() {
        if let Some(TurnPhase::Tool { last_output_at, .. }) = &mut s.phase {
            *last_output_at = Instant::now();
        }
    }
}

/// Show upstream Pi's retry countdown in place of the working spinner.
pub(crate) fn retry_start(
    attempt: u64,
    max_attempts: u64,
    delay_ms: u64,
    interrupt_key: &str,
) -> io::Result<()> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    s.retry = Some(Retry {
        attempt,
        max_attempts,
        deadline: Instant::now() + Duration::from_millis(delay_ms),
        interrupt_key: interrupt_key.to_owned(),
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
        s.custom_message = change["message"].is_string();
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
    wake.notify_all();
    std::mem::take(&mut s.queued)
}
/// The working line for a frame owner, or `None` when the indicator is hidden.
pub(crate) fn turn_line_frame() -> Option<String> {
    let (lock, _) = &*INDICATOR;
    let s = lock.lock().unwrap();
    s.framed.then(|| turn_line(&s)).flatten()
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
pub(crate) fn open_dialogs() -> usize {
    let (lock, _) = &*INDICATOR;
    lock.lock().unwrap().dialogs
}
pub(crate) fn clear_partial_if_framed() {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    if s.framed && s.partial_line {
        s.partial_line = false;
        wake.notify_all();
    }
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
