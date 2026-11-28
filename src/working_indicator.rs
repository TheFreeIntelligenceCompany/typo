//! Serialize the transient working line with writes to the live conversation.
use json::JsonValue;
use std::{
    io::{self, Write},
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const INTERVAL: Duration = Duration::from_millis(80);
struct State {
    active: bool,
    visible: bool,
    dialogs: usize,
    partial_line: bool,
    drawn: bool,
    message: String,
    style: (String, String),
    verbatim: bool,
    embedded: bool,
    frames: Vec<String>,
    interval: Duration,
    next: Instant,
    index: usize,
    worker: bool,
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
            style: ("\x1b[90m".into(), "\x1b[39m".into()),
            verbatim: false,
            embedded: false,
            frames: FRAMES.map(str::to_owned).into(),
            interval: INTERVAL,
            next: Instant::now(),
            index: 0,
            worker: false,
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
    s.active && s.visible && s.dialogs == 0 && !s.partial_line
}
fn turn_line(s: &State) -> Option<String> {
    if !eligible(s) {
        return None;
    }
    let frame = if s.frames.len() > 1 {
        let elapsed = s.since.elapsed().as_nanos();
        let interval = s.interval.as_nanos().max(1);
        s.frames.get((elapsed / interval) as usize % s.frames.len())
    } else {
        s.frames.first()
    }
    .map(String::as_str)
    .unwrap_or("");
    let (mut start, mut end) = (s.style.0.as_str(), s.style.1.as_str());
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        start = "";
        end = "";
    }
    let message = format!("{start}{}{end}", s.message);
    let text = if frame.is_empty() {
        message
    } else if s.verbatim {
        format!("{frame} {message}")
    } else {
        format!("{start}{frame}{end} {message}")
    };
    let width = crate::interactive::terminal_width().saturating_sub(1);
    let line = crate::editor_layout::status_line(&text, width);
    (!line.is_empty()).then_some(line)
}
fn paint(s: &mut State, out: &mut impl Write) -> io::Result<()> {
    let frame = s.frames.get(s.index).map(String::as_str).unwrap_or("");
    if s.embedded {
        crate::terminal::publish_working_frame(
            s.active && s.visible,
            frame,
            &s.message,
            s.verbatim,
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
fn animate(s: &mut State) {
    if s.active && s.visible && s.frames.len() > 1 && !s.worker {
        s.worker = true;
        std::thread::spawn(animation);
    }
}
fn animation() {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    while s.active && s.visible && s.frames.len() > 1 {
        if !eligible(&s) {
            s = wake.wait(s).unwrap();
            continue;
        }
        let delay = s.next.saturating_duration_since(Instant::now());
        if !delay.is_zero() {
            s = wake.wait_timeout(s, delay).unwrap().0;
            continue;
        }
        s.index = (s.index + 1) % s.frames.len();
        s.next = Instant::now() + s.interval;
        if paint(&mut s, &mut io::stdout().lock()).is_err() {
            break;
        }
    }
    s.worker = false;
}
pub(crate) fn active(active: bool) -> io::Result<()> {
    let (lock, wake) = &*INDICATOR;
    let mut s = lock.lock().unwrap();
    if s.active == active {
        return Ok(());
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
    lock.lock().unwrap().interval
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
