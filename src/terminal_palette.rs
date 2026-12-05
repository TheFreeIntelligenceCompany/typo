//! Terminal color querying and the last colors reported by the terminal.
//!
//! The query and reply grammar mirror Pi's TUI: OSC 10/11 for the default
//! foreground and background, OSC 4 for indices 0-15, and a trailing DA1
//! sentinel. Replies can arrive after the timeout and still update the theme.
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) const QUERY_TIMEOUT: Duration = Duration::from_millis(100);

const QUERY: &str = concat!(
    "\x1b]10;?\x07\x1b]11;?\x07",
    "\x1b]4;0;?\x07\x1b]4;1;?\x07\x1b]4;2;?\x07\x1b]4;3;?\x07",
    "\x1b]4;4;?\x07\x1b]4;5;?\x07\x1b]4;6;?\x07\x1b]4;7;?\x07",
    "\x1b]4;8;?\x07\x1b]4;9;?\x07\x1b]4;10;?\x07\x1b]4;11;?\x07",
    "\x1b]4;12;?\x07\x1b]4;13;?\x07\x1b]4;14;?\x07\x1b]4;15;?\x07",
    "\x1b[c",
);

pub(crate) const PALETTE_SIZE: usize = 16;
const REPLY_COUNT: usize = 2 + PALETTE_SIZE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Rgb {
    pub(crate) r: u8,
    pub(crate) g: u8,
    pub(crate) b: u8,
}

impl From<[u8; 3]> for Rgb {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Self { r, g, b }
    }
}

impl Rgb {
    pub(crate) fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub(crate) fn array(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }

    pub(crate) fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Appearance {
    Dark,
    Light,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TerminalColors {
    pub(crate) foreground: Option<Rgb>,
    pub(crate) background: Option<Rgb>,
    pub(crate) palette: Option<Vec<Rgb>>,
}

#[derive(Debug)]
struct Pending {
    foreground: Option<Rgb>,
    background: Option<Rgb>,
    palette: [Option<Rgb>; PALETTE_SIZE],
    replied: HashSet<ColorTarget>,
    /// Still accept new replies. Cleared once the query completes so replies
    /// that arrive afterwards are consumed but no longer change the theme.
    deliver: bool,
    /// The startup wait still owns the query. Cleared on timeout or completion.
    waiting: bool,
    deadline: Instant,
}

#[derive(Default)]
struct State {
    colors: TerminalColors,
    pending: bool,
    scheme: Option<Appearance>,
    query: Option<Pending>,
    revision: u64,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::default()))
}

pub(crate) fn colors() -> TerminalColors {
    state().lock().unwrap().colors.clone()
}

pub(crate) fn has_background() -> bool {
    state().lock().unwrap().colors.background.is_some()
}

pub(crate) fn is_pending() -> bool {
    state().lock().unwrap().pending
}

#[cfg(test)]
pub(crate) fn revision() -> u64 {
    state().lock().unwrap().revision
}

/// Start the startup color query. The caller writes `query_bytes()`.
pub(crate) fn start_query() {
    let mut state = state().lock().unwrap();
    state.pending = true;
    state.query = Some(Pending {
        foreground: None,
        background: None,
        palette: [None; PALETTE_SIZE],
        replied: HashSet::new(),
        deliver: true,
        waiting: true,
        deadline: Instant::now() + QUERY_TIMEOUT,
    });
}

pub(crate) fn query_bytes() -> &'static str {
    QUERY
}

pub(crate) fn query_deadline() -> Option<Instant> {
    let state = state().lock().unwrap();
    state
        .query
        .as_ref()
        .and_then(|query| query.waiting.then_some(query.deadline))
}

/// Deliver the partial result when the startup query timed out.
pub(crate) fn timeout_query(now: Instant) -> bool {
    let mut state = state().lock().unwrap();
    let Some(query) = state.query.as_mut() else {
        return false;
    };
    if !query.waiting || now < query.deadline {
        return false;
    }
    query.waiting = false;
    let result = result_of(query);
    state.pending = false;
    apply(&mut state, result)
}

fn result_of(query: &Pending) -> TerminalColors {
    TerminalColors {
        foreground: query.foreground,
        background: query.background,
        palette: query
            .palette
            .iter()
            .all(Option::is_some)
            .then(|| query.palette.iter().filter_map(|color| *color).collect()),
    }
}

/// Merge newly reported colors with the previous report. A query that times
/// out keeps the last known values instead of erasing them.
fn apply(state: &mut State, reported: TerminalColors) -> bool {
    let next = TerminalColors {
        foreground: reported.foreground.or(state.colors.foreground),
        background: reported.background.or(state.colors.background),
        palette: reported.palette.or_else(|| state.colors.palette.clone()),
    };
    if next == state.colors {
        return false;
    }
    state.colors = next;
    state.revision = state.revision.wrapping_add(1);
    true
}

fn complete(state: &mut State) {
    let Some(query) = state.query.as_ref() else {
        return;
    };
    let result = result_of(query);
    if let Some(query) = state.query.as_mut() {
        query.deliver = false;
        query.waiting = false;
    }
    state.pending = false;
    apply(state, result);
}

fn device_attributes(data: &str) -> bool {
    let Some(body) = data
        .strip_prefix("\x1b[?")
        .and_then(|s| s.strip_suffix('c'))
    else {
        return false;
    };
    body.bytes().all(|b| b.is_ascii_digit() || b == b';')
}

fn parse_channel(value: &str) -> Option<u8> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let max = 16_u64
        .checked_pow(u32::try_from(value.len()).ok()?)?
        .checked_sub(1)?;
    if max == 0 {
        return None;
    }
    let value = u64::from_str_radix(value, 16).ok()?;
    Some(((value as f64 / max as f64) * 255.0).round() as u8)
}

fn parse_color_value(raw: &str) -> Option<Rgb> {
    let value = raw.trim();
    if let Some(hex) = value.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let rgb = u32::from_str_radix(hex, 16).ok()?;
            return Some(Rgb::new(
                (rgb >> 16) as u8,
                ((rgb >> 8) & 255) as u8,
                (rgb & 255) as u8,
            ));
        }
        if hex.len() == 12 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(Rgb::new(
                parse_channel(&hex[0..4])?,
                parse_channel(&hex[4..8])?,
                parse_channel(&hex[8..12])?,
            ));
        }
        return None;
    }
    let value = value
        .strip_prefix("rgb:")
        .or_else(|| value.strip_prefix("rgba:"))
        .or_else(|| {
            let prefix = value.get(..4)?;
            prefix.eq_ignore_ascii_case("rgb:").then(|| &value[4..])
        })
        .or_else(|| {
            let prefix = value.get(..5)?;
            prefix.eq_ignore_ascii_case("rgba:").then(|| &value[5..])
        })
        .unwrap_or(value);
    let mut parts = value.split('/');
    let (r, g, b) = (parts.next()?, parts.next()?, parts.next()?);
    Some(Rgb::new(
        parse_channel(r)?,
        parse_channel(g)?,
        parse_channel(b)?,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ColorTarget {
    Foreground,
    Background,
    Palette(usize),
}

/// OSC 10, 11, and 4 replies. An unparseable color value is still a reply.
fn parse_color_response(data: &str) -> Option<(ColorTarget, Option<Rgb>)> {
    let body = data
        .strip_prefix("\x1b]")
        .and_then(|s| s.strip_suffix('\x07').or_else(|| s.strip_suffix("\x1b\\")))?;
    let (target, value) = if let Some(value) = body.strip_prefix("10;") {
        (ColorTarget::Foreground, value)
    } else if let Some(value) = body.strip_prefix("11;") {
        (ColorTarget::Background, value)
    } else if let Some(value) = body.strip_prefix("4;") {
        let (index, value) = value.split_once(';')?;
        if index.is_empty() || index.len() > 3 || !index.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (ColorTarget::Palette(index.parse().ok()?), value)
    } else {
        return None;
    };
    if value.contains(['\x07', '\x1b']) {
        return None;
    }
    Some((target, parse_color_value(value)))
}

fn parse_scheme(data: &str) -> Option<Appearance> {
    let mut rest = data;
    let mut scheme = None;
    while let Some(body) = rest.strip_prefix("\x1b[?997;") {
        let (digits, tail) = body.split_at(body.find('n')?);
        scheme = match digits {
            "1" => Some(Appearance::Dark),
            "2" => Some(Appearance::Light),
            _ => return None,
        };
        rest = &tail[1..];
    }
    (rest.is_empty()).then_some(scheme)?
}

/// Consume a terminal reply from the input stream. Returns whether the sequence
/// was ours, so it is not delivered to the editor or an extension.
pub(crate) fn consume(data: &str) -> bool {
    let mut state = state().lock().unwrap();
    if device_attributes(data) {
        if state.query.is_none() {
            return false;
        }
        complete(&mut state);
        state.query = None;
        return true;
    }
    if let Some((target, rgb)) = parse_color_response(data) {
        let Some(query) = state.query.as_mut() else {
            return false;
        };
        if !query.deliver || !query.replied.insert(target) {
            return true;
        }
        match target {
            ColorTarget::Foreground => query.foreground = rgb,
            ColorTarget::Background => query.background = rgb,
            ColorTarget::Palette(index) if index < PALETTE_SIZE => query.palette[index] = rgb,
            ColorTarget::Palette(_) => {}
        }
        if query.replied.len() == REPLY_COUNT {
            complete(&mut state);
        }
        return true;
    }
    if let Some(scheme) = parse_scheme(data) {
        state.scheme = Some(scheme);
        return true;
    }
    false
}

fn color_fgbg_appearance(colorfgbg: Option<&str>) -> Option<Appearance> {
    let bg = colorfgbg?.split(';').next_back()?.trim();
    if bg.is_empty() || bg.len() > 2 || !bg.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let index = bg.parse::<u8>().ok()?;
    if index > 15 {
        return None;
    }
    Some(if index <= 6 || index == 8 {
        Appearance::Dark
    } else {
        Appearance::Light
    })
}

/// The terminal appearance: its reported background decides, then an OSC 997
/// report, then COLORFGBG, then dark.
pub(crate) fn terminal_theme(colorfgbg: Option<&str>) -> Appearance {
    let state = state().lock().unwrap();
    if let Some(background) = state.colors.background {
        return crate::system_theme::terminal_appearance(background, state.colors.foreground);
    }
    state
        .scheme
        .or_else(|| color_fgbg_appearance(colorfgbg))
        .unwrap_or(Appearance::Dark)
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn reset() -> std::sync::MutexGuard<'static, ()> {
        let guard = TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *state().lock().unwrap() = State::default();
        guard
    }

    fn reply(index: usize) -> String {
        format!("\x1b]4;{index};rgb:ffff/ffff/ffff\x07")
    }

    fn all_palette() {
        for index in 0..PALETTE_SIZE {
            assert!(consume(&reply(index)));
        }
    }

    #[test]
    fn timeout_applies_the_colors_received_so_far() {
        let _guard = reset();
        start_query();
        let before = revision();
        let deadline = query_deadline().expect("started query");
        assert!(consume("\x1b]10;rgb:ffff/ffff/ffff\x07"));
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        assert!(crate::terminal_palette::colors().background.is_none());
        assert!(!timeout_query(deadline - Duration::from_millis(1)));
        assert!(timeout_query(deadline));
        let colors = crate::terminal_palette::colors();
        assert_eq!(colors.foreground, Some(Rgb::new(255, 255, 255)));
        assert_eq!(colors.background, Some(Rgb::new(0, 0, 0)));
        assert_eq!(colors.palette, None);
        assert!(!is_pending());
        assert!(revision() > before);
    }

    #[test]
    fn late_palette_replies_complete_after_timeout() {
        let _guard = reset();
        start_query();
        let deadline = query_deadline().expect("started query");
        assert!(consume("\x1b]10;rgb:ffff/ffff/ffff\x07"));
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        assert!(timeout_query(deadline));
        assert_eq!(crate::terminal_palette::colors().palette, None);
        all_palette();
        let colors = crate::terminal_palette::colors();
        assert_eq!(colors.palette.as_ref().map(Vec::len), Some(PALETTE_SIZE));
        assert!(!is_pending());
    }

    #[test]
    fn duplicate_replies_do_not_replace_the_first_value() {
        let _guard = reset();
        start_query();
        let deadline = query_deadline().expect("started query");
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        assert!(consume("\x1b]11;rgb:ffff/ffff/ffff\x07"));
        assert!(timeout_query(deadline));
        assert_eq!(
            crate::terminal_palette::colors().background,
            Some(Rgb::new(0, 0, 0))
        );
    }

    #[test]
    fn da1_completes_the_query_and_is_consumed() {
        let _guard = reset();
        start_query();
        assert!(consume("\x1b]10;rgb:ffff/ffff/ffff\x07"));
        assert!(consume("\x1b[?1;2c"));
        assert_eq!(
            crate::terminal_palette::colors().foreground,
            Some(Rgb::new(255, 255, 255))
        );
        assert!(!is_pending());
        // Once the query is removed, later replies are foreign input again.
        assert!(!consume(&reply(3)));
        assert!(!consume("\x1b[?1;2c"));
    }

    #[test]
    fn replies_after_all_eighteen_are_consumed_but_ignored() {
        let _guard = reset();
        start_query();
        assert!(consume("\x1b]10;rgb:ffff/ffff/ffff\x07"));
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        for index in 0..PALETTE_SIZE {
            assert!(consume(&reply(index)));
        }
        assert!(!is_pending());
        let before = crate::terminal_palette::colors();
        assert!(consume("\x1b]10;rgb:0000/0000/0000\x07"));
        assert_eq!(crate::terminal_palette::colors(), before);
        // DA1 still ends the query and is consumed once.
        assert!(consume("\x1b[?1;2c"));
        assert!(!consume("\x1b[?1;2c"));
    }

    #[test]
    fn an_incomplete_palette_is_not_reported() {
        let _guard = reset();
        start_query();
        let deadline = query_deadline().expect("started query");
        assert!(consume("\x1b]10;rgb:ffff/ffff/ffff\x07"));
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        for index in 0..PALETTE_SIZE - 1 {
            assert!(consume(&reply(index)));
        }
        assert!(timeout_query(deadline));
        let colors = crate::terminal_palette::colors();
        assert_eq!(colors.palette, None);
        assert!(colors.background.is_some());
        assert!(!is_pending());
    }

    #[test]
    fn out_of_range_palette_replies_still_count_toward_completion() {
        let _guard = reset();
        start_query();
        assert!(consume("\x1b]10;rgb:ffff/ffff/ffff\x07"));
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        for index in 0..PALETTE_SIZE - 1 {
            assert!(consume(&reply(index)));
        }
        assert!(consume("\x1b]4;16;rgb:ffff/ffff/ffff\x07"));
        assert!(!is_pending());
        assert_eq!(crate::terminal_palette::colors().palette, None);
    }

    #[test]
    fn unparseable_color_replies_still_count() {
        let _guard = reset();
        start_query();
        let deadline = query_deadline().expect("started query");
        assert!(consume("\x1b]10;not-a-color\x07"));
        assert!(consume("\x1b]11;rgb:0000/0000/0000\x07"));
        assert!(timeout_query(deadline));
        let colors = crate::terminal_palette::colors();
        assert_eq!(colors.foreground, None);
        assert_eq!(colors.background, Some(Rgb::new(0, 0, 0)));
    }

    #[test]
    fn parses_hex_and_rgb_replies() {
        assert_eq!(
            parse_color_value("#102030"),
            Some(Rgb::new(0x10, 0x20, 0x30))
        );
        assert_eq!(
            parse_color_value("rgb:ffff/0000/8000"),
            Some(Rgb::new(255, 0, 128))
        );
        let (target, rgb) = parse_color_response("\x1b]4;13;rgb:1/2/3\x07").unwrap();
        assert!(matches!(target, ColorTarget::Palette(13)));
        assert_eq!(rgb, Some(Rgb::new(17, 34, 51)));
        assert!(parse_color_response("\x1b]10;not-a-color\x07").is_some());
    }

    #[test]
    fn parses_color_scheme_reports() {
        assert_eq!(parse_scheme("\x1b[?997;1n"), Some(Appearance::Dark));
        assert_eq!(parse_scheme("\x1b[?997;2n"), Some(Appearance::Light));
        assert_eq!(
            parse_scheme("\x1b[?997;1n\x1b[?997;2n"),
            Some(Appearance::Light)
        );
        assert_eq!(parse_scheme("x"), None);
    }

    #[test]
    fn colorfgbg_uses_the_terminal_palette_index() {
        assert_eq!(color_fgbg_appearance(Some("15;0")), Some(Appearance::Dark));
        assert_eq!(color_fgbg_appearance(Some("0;8")), Some(Appearance::Dark));
        assert_eq!(color_fgbg_appearance(Some("0;7")), Some(Appearance::Light));
        assert_eq!(color_fgbg_appearance(Some("0;default")), None);
    }
}
