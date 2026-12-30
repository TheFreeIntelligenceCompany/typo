//! The one box every dialog is drawn in: choices, text fields, confirmations and
//! progress. All dialogs share a width, a top edge and a hint row, so moving from
//! one step to the next never shifts what the user is looking at. The screen around
//! the box is blank, unless the box asks about the conversation: then
//! the latest messages stay below it (`over_chat`).
//!
//! `/tasks` is the exception: it stays open while agents work and uses the whole screen.

use crate::canvas;
use crate::session_picker::{clipped_ellipsis, tail_ellipsis};
use crate::terminal::Terminal;
use crate::width::visible_width;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAX_WIDTH: usize = 92;
const MAX_HEIGHT: usize = 24;

thread_local!(static ESC: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) });

/// While the returned guard lives, a footer ending in `Esc cancel` says `Esc <word>` instead:
/// `back` on a screen reached from another one, `close` when changes are already saved.
/// Covers `select_provider`, menus and fields; `confirm` always says `cancel`.
#[must_use = "the word lasts as long as the guard"]
pub(crate) fn esc_says(word: &'static str) -> EscWord {
    EscWord(ESC.replace(Some(word)))
}

pub(crate) struct EscWord(Option<&'static str>);

impl Drop for EscWord {
    fn drop(&mut self) {
        ESC.set(self.0);
    }
}

/// True until the first message box: only then does Ctrl+C on a question that Esc skips
/// mean "leave Typo".
static FIRST_START: AtomicBool = AtomicBool::new(true);
static QUIT: AtomicBool = AtomicBool::new(false);

/// Ctrl+C was pressed. Lists read it as Esc, so it is noted where keys are read.
pub(crate) fn ctrl_c_pressed() {
    if FIRST_START.load(Ordering::Relaxed) && ESC.get() == Some("skip") {
        QUIT.store(true, Ordering::Relaxed);
    }
}

/// The user asked to leave during the first-start questions: save nothing and exit.
pub(crate) fn quit_requested() -> bool {
    QUIT.load(Ordering::Relaxed)
}

pub(crate) fn first_start_over() {
    FIRST_START.store(false, Ordering::Relaxed);
}

fn footer(hint: &str) -> std::borrow::Cow<'_, str> {
    match (ESC.get(), hint.strip_suffix(" cancel")) {
        (Some(word), Some(head)) => format!("{head} {word}").into(),
        _ => hint.into(),
    }
}

/// Interface rule 1: `↑↓ move   Enter <verb>   <other keys>   Esc <word>`.
fn footer_follows_the_rule(hint: &str) -> bool {
    let items: Vec<&str> = if hint.is_empty() { Vec::new() } else { hint.split("   ").collect() };
    let plain = |item: &&str| {
        !item.starts_with(' ') && !item.ends_with(' ') && !item.contains("  ") && !item.contains('·')
            && !item.split(' ').any(|word| word == "to")
    };
    let esc_last = items.iter().enumerate().all(|(i, item)| match item.strip_prefix("Esc ") {
        Some(word) => i + 1 == items.len() && ["back", "cancel", "close", "deny", "skip"].contains(&word),
        None => true,
    });
    items.iter().all(plain) && esc_last
}

/// Screen rows (1-based) of the box on screen, and the terminal size it was drawn for,
/// so the next one can clear what it leaves uncovered.
static ON_SCREEN: Mutex<Option<(std::ops::Range<usize>, (usize, usize))>> = Mutex::new(None);
/// The rows around the box on screen are already blank.
/// How many times a dialog has been drawn, so the editor can tell that one covered it.
pub(crate) static DRAWS: AtomicUsize = AtomicUsize::new(0);
static CLEARED: AtomicBool = AtomicBool::new(false);
/// A dialog closed over the full-screen editor and the screen still shows it.
static STALE: AtomicBool = AtomicBool::new(false);
/// What a box over the conversation keeps in view below itself, wrapped for one terminal
/// size.
#[derive(Default)]
pub(crate) struct Under {
    /// The latest messages, oldest first.
    pub chat: Vec<String>,
    /// The message box.
    pub message_box: Vec<String>,
    pub footer: Vec<String>,
}

/// Painted below a box over the conversation after a resize: the resize moves the old rows
/// about, so they are all blanked.
static BACKDROP: Mutex<Option<((usize, usize), Under)>> = Mutex::new(None);
type Source = Box<dyn Fn((usize, usize)) -> Under + Send>;
/// Draws the backdrop for any size while the editor is not reading keys (a command is
/// running), so nothing else can give the open dialog one.
static SOURCE: Mutex<Option<Source>> = Mutex::new(None);
static BACKDROP_VERSION: AtomicUsize = AtomicUsize::new(0);

/// `under` is wrapped for a terminal of `size`.
pub(crate) fn set_backdrop(size: (usize, usize), under: Under) {
    *BACKDROP.lock().unwrap_or_else(|e| e.into_inner()) = Some((size, under));
    BACKDROP_VERSION.fetch_add(1, Ordering::AcqRel);
}

/// The dialog closed: the editor paints the conversation itself again.
pub(crate) fn drop_backdrop() {
    *BACKDROP.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// How to draw the backdrop until the editor reads keys again (`None`).
pub(crate) fn set_backdrop_source(source: Option<Source>) {
    *SOURCE.lock().unwrap_or_else(|e| e.into_inner()) = source;
}

/// Changes with every new backdrop, so an open dialog knows to draw again.
pub(crate) fn backdrop_version() -> usize {
    BACKDROP_VERSION.load(Ordering::Acquire)
}

/// Screen row (1-based) and text of each backdrop line: the footer at the bottom, the
/// message box above it when all of it fits, then the newest messages that still fit,
/// with a blank row below the dialog.
fn backdrop_rows<'a>(under: &'a Under, area: &std::ops::Range<usize>, height: usize) -> Vec<(usize, &'a String)> {
    let mut room = (height + 1).saturating_sub(area.end + 1);
    let footer = &under.footer[under.footer.len().saturating_sub(room)..];
    room -= footer.len();
    // Half a box reads as a broken screen.
    let message_box: &[String] = if under.message_box.len() <= room { &under.message_box } else { &[] };
    room -= message_box.len();
    let chat = &under.chat[under.chat.len().saturating_sub(room)..];
    let first = height + 1 - chat.len() - message_box.len() - footer.len();
    (first..).zip(chat.iter().chain(message_box).chain(footer)).collect()
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tone {
    #[default]
    Normal,
    /// Something is about to run, be deleted or be trusted.
    Caution,
}

#[derive(Default)]
pub(crate) struct Modal {
    pub title: String,
    /// `(3/40)`, kept when a long title is shortened.
    pub counter: String,
    /// Styled rows. Longer ones are cut with `…`; wrap text that must be read in full.
    pub rows: Vec<String>,
    /// Rows to reserve, so a list keeps its height while a search narrows it.
    pub min_rows: usize,
    pub hint: String,
    pub tone: Tone,
    /// Keep what is below: the user needs the conversation to answer.
    pub over_chat: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    /// Columns inside the border and its padding.
    pub width: usize,
    /// Most body rows that fit.
    pub rows: usize,
    /// Blank rows between a list and what is above or below it: 1 when there is room.
    pub gap: usize,
    outer: usize,
    left: usize,
    top: usize,
    /// Room for a divider above the hint.
    divider: bool,
}

impl Layout {
    pub(crate) fn of(term: &Terminal) -> Self {
        Self::new(term.width, term.height)
    }

    /// Zero-based screen row of the first body row, to tell what was clicked.
    pub(crate) fn body_top(&self) -> usize {
        self.top
    }

    /// Columns for text in a dialog on a terminal this wide.
    pub(crate) fn text_width(width: usize) -> usize {
        Self::new(width, 24).width
    }

    fn new(width: usize, height: usize) -> Self {
        let outer = if width < 48 { width } else { (width - 4).min(MAX_WIDTH) }.max(12);
        let tall = if height < 14 { height } else { (height - 2).min(MAX_HEIGHT) }.max(4);
        let divider = tall >= 8;
        Self {
            width: outer - 4,
            rows: tall - 3 - usize::from(divider),
            gap: usize::from(tall >= 16),
            outer,
            left: width.saturating_sub(outer) / 2 + 1,
            top: height.saturating_sub(tall) / 2 + 1,
            divider,
        }
    }
}

impl Modal {
    pub(crate) fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    fn lines(&self, layout: Layout) -> Vec<String> {
        let edge = |s: &str| match self.tone {
            Tone::Normal => canvas::border_accent(s),
            Tone::Caution => canvas::warning(s),
        };
        let row = |text: &str| {
            let text = if visible_width(text) > layout.width {
                crate::footer::truncate(text, layout.width, "…")
            } else {
                text.to_owned()
            };
            let pad = " ".repeat(layout.width.saturating_sub(visible_width(&text)));
            format!("{} {text}{pad} {}", edge("│"), edge("│"))
        };
        let counter = if self.counter.is_empty() { String::new() } else { format!("{} ", self.counter) };
        let title = clipped_ellipsis(
            &self.title,
            (layout.outer - 4).saturating_sub(visible_width(&counter)),
        );
        let used = 4 + visible_width(&title) + visible_width(&counter);
        let mut lines = vec![format!(
            "{}{}{}{}",
            edge("╭"),
            // The title takes the border's colour.
            match self.tone {
                Tone::Normal => canvas::bold_accent(&format!(" {title} ")),
                Tone::Caution => format!("\x1b[1m{}\x1b[22m", canvas::warning(&format!(" {title} "))),
            },
            canvas::muted(&counter),
            edge(&format!("{}╮", "─".repeat(layout.outer.saturating_sub(used))))
        )];
        lines.extend(self.rows.iter().take(layout.rows).map(|r| row(r)));
        while lines.len() <= self.min_rows.min(layout.rows) {
            lines.push(row(""));
        }
        let rule = "─".repeat(layout.outer - 2);
        if layout.divider {
            lines.push(edge(&format!("├{rule}┤")));
        }
        lines.push(row(&canvas::muted(&footer(&self.hint))));
        lines.push(edge(&format!("╰{rule}╯")));
        lines
    }

    /// Draw the box in one synchronized frame.
    pub(crate) fn draw(&self, term: &mut Terminal) -> std::io::Result<()> {
        DRAWS.fetch_add(1, Ordering::Relaxed);
        let layout = Layout::of(term);
        // Very narrow boxes squeeze the gaps to keep both keys (`Terminal::selection_hint`).
        debug_assert!(layout.width < 30 || footer_follows_the_rule(&self.hint), "footer breaks rule 1: {:?}", self.hint);
        let lines = self.lines(layout);
        let area = layout.top..layout.top + lines.len();
        let blank = format!("{}\x1b[2K", canvas::reset_seq());
        let mut frame = String::from("\x1b[?2026h\x1b[?25l");
        let size = (term.width, term.height);
        let old = ON_SCREEN.lock().unwrap_or_else(|e| e.into_inner()).replace((area.clone(), size));
        let resized = old.as_ref().is_some_and(|(_, was)| *was != size)
            || BACKDROP.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        // Cutting through what is underneath leaves half-boxes above and below this one.
        let old = rows_to_blank(old, CLEARED.load(Ordering::Acquire), self.over_chat, &area, size);
        CLEARED.store(!self.over_chat, Ordering::Release);
        for y in old.filter(|y| !area.contains(y) && *y <= term.height) {
            frame.push_str(&format!("\x1b[{y};1H{blank}"));
        }
        for (y, line) in area.clone().zip(&lines) {
            // The whole row is blanked, so nothing underneath shows beside the box.
            frame.push_str(&format!("\x1b[{y};1H{blank}\x1b[{y};{}H{line}", layout.left));
        }
        if self.over_chat {
            let mut backdrop = BACKDROP.lock().unwrap_or_else(|e| e.into_inner());
            if backdrop.as_ref().is_none_or(|(wrapped_for, _)| *wrapped_for != size)
                // Only after a resize: until then the screen itself is still below the box.
                && resized
                && let Some(source) = SOURCE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            {
                *backdrop = Some((size, source(size)));
            }
            if let Some((wrapped_for, under)) = backdrop.as_ref()
                && *wrapped_for == size
            {
                for (y, line) in backdrop_rows(under, &area, term.height) {
                    frame.push_str(&format!("\x1b[{y};1H{blank}{line}{}", canvas::reset_seq()));
                }
            }
        }
        frame.push_str(&canvas::reset_seq());
        frame.push_str("\x1b[?2026l");
        term.output.write_all(frame.as_bytes())?;
        term.output.flush()
    }
}

/// The rows a frame blanks outside its own box.
fn rows_to_blank(
    old: Option<(std::ops::Range<usize>, (usize, usize))>,
    cleared: bool,
    over_chat: bool,
    area: &std::ops::Range<usize>,
    size: (usize, usize),
) -> std::ops::Range<usize> {
    let all = 1..size.1 + 1;
    // After a resize the terminal has moved rows about: nothing known about them holds.
    if old.as_ref().is_some_and(|(_, was)| *was != size) {
        return all;
    }
    if over_chat {
        // Only what is below stays: the latest messages, with a blank row between.
        1..old.map_or(area.end, |(old, _)| old.end).max(area.end) + 1
    } else {
        old.filter(|_| cleared).map_or(all, |(old, _)| old)
    }
}

/// A dialog over the full-screen editor closed. The screen keeps showing it until the
/// next dialog or the editor paints, so consecutive steps do not flash a blank screen.
pub(crate) fn closed() {
    STALE.store(true, Ordering::Release);
}

/// Work that takes a while follows an answered question: take its box off the full-screen
/// editor, so it does not look open. The working line then takes its first row.
pub(crate) fn blank_closed() {
    if !STALE.load(Ordering::Acquire) {
        return;
    }
    if let Some((area, _)) = ON_SCREEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let blank = format!("{}\x1b[2K", canvas::reset_seq());
        let rows: String = area.clone().map(|y| format!("\x1b[{y};1H{blank}")).collect();
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "{rows}\x1b[{};1H", area.start).and_then(|()| out.flush());
    }
}

/// Whether the editor must clear the screen before its next frame.
pub(crate) fn take_stale() -> bool {
    let stale = STALE.swap(false, Ordering::AcqRel);
    if stale {
        forget();
    }
    stale
}

/// Where the hint of the box on screen starts, as zero-based row and column.
pub(crate) fn hint_row(layout: Layout) -> Option<(usize, usize)> {
    let (area, _) = ON_SCREEN.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    // The hint is the row above the bottom edge, after the border and one space.
    Some((area.end.checked_sub(3)?, layout.left + 1))
}

/// The screen was cleared or switched: no box is on it any more.
pub(crate) fn forget() {
    *ON_SCREEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// One choice. The selected row is highlighted across the full width.
pub(crate) fn choice(label: &str, selected: bool, width: usize) -> String {
    let text = clipped_ellipsis(&format!("{} {label}", if selected { "→" } else { " " }), width);
    if selected {
        canvas::selected_row(&format!("{text}{}", " ".repeat(width.saturating_sub(visible_width(&text)))))
    } else {
        text
    }
}

/// The search row of a filterable list.
pub(crate) fn search(query: &str, width: usize) -> String {
    search_with(query, "type to filter", width)
}

pub(crate) fn search_with(query: &str, hint: &str, width: usize) -> String {
    let room = width.saturating_sub("> Search:  ".len()).max(1);
    let shown = tail_ellipsis(&crate::session_list::clean(query), room);
    let ghost = if query.is_empty() { canvas::dim(hint) } else { String::new() };
    // Every text field starts with `›` (rule 14).
    format!("{} {}{shown}\x1b[7m \x1b[27m{ghost}", canvas::accent("›"), canvas::muted("Search: "))
}

/// Plain text wrapped to the box and styled row by row. Control characters in it
/// (a session name, a transcript line) never reach the terminal.
pub(crate) fn text(body: &str, width: usize, style: fn(&str) -> String) -> Vec<String> {
    body.lines()
        .map(crate::session_list::clean)
        .flat_map(|line| match line.trim() {
            "" => vec![String::new()],
            _ => crate::session_picker::wrap_with_hang(&line, "", "", width),
        })
        .map(|line| style(&line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_fits_and_steps_share_an_origin() {
        for (w, h) in [(200, 60), (100, 30), (80, 24), (60, 18), (47, 14), (40, 12), (30, 10), (20, 6)] {
            let layout = Layout::new(w, h);
            let long = Modal {
                title: "A title that is much too long for a narrow terminal".into(),
                counter: "(1/40)".into(),
                rows: vec!["x".repeat(300); 80],
                hint: "Enter choose   Esc cancel".into(),
                ..Modal::default()
            };
            let short = Modal { rows: vec!["one".into()], ..Modal::new("Short") };
            for modal in [&long, &short] {
                let lines = modal.lines(layout);
                assert!(layout.top + lines.len() - 1 <= h, "{w}x{h}: {} rows", lines.len());
                for line in &lines {
                    assert_eq!(visible_width(line), layout.outer, "{w}x{h}: {line:?}");
                }
                assert!(layout.left + layout.outer - 1 <= w, "{w}x{h}");
            }
        }
    }

    #[test]
    fn esc_says_what_it_does_while_the_guard_lives() {
        let hint = "Enter choose   Esc cancel";
        {
            let _back = esc_says("back");
            {
                let _close = esc_says("close");
                assert_eq!(footer(hint), "Enter choose   Esc close");
            }
            assert_eq!(footer(hint), "Enter choose   Esc back");
            assert_eq!(footer("Enter choose   Esc deny"), "Enter choose   Esc deny");
        }
        assert_eq!(footer(hint), hint);
    }

    #[test]
    fn footers_are_checked_against_the_rule() {
        for ok in ["", "Esc cancel", "Enter choose   Esc deny", "↑↓ move   ←→ provider   Enter choose   Ctrl+S set default   Esc close"] {
            assert!(footer_follows_the_rule(ok), "{ok}");
        }
        for bad in [
            "↑↓ select · Enter inspect · Esc close",
            "Enter save  Esc cancel",
            "Enter save    Esc cancel",
            "← to go back   Esc close",
            "Enter stop   Esc go back",
            "Enter stop   Esc keep working",
            "Enter save   Esc leave",
            "Esc cancel   Enter save",
        ] {
            assert!(!footer_follows_the_rule(bad), "{bad}");
        }
    }

    #[test]
    fn body_text_cannot_drive_the_terminal() {
        // A tree label target or a session name can hold anything a model or a file said.
        let body = "→ assistant: hi \x1b]52;c;eA==\x07\u{9b}2J\rthere\nsecond \x1b[2J line";
        for row in text(body, 80, str::to_owned) {
            assert!(!row.chars().any(char::is_control), "{row:?}");
        }
    }

    #[test]
    fn a_resize_blanks_the_whole_screen() {
        let old = Some((5..20, (100, 30)));
        assert_eq!(rows_to_blank(old.clone(), true, false, &(4..15), (100, 30)), 5..20);
        assert_eq!(rows_to_blank(old.clone(), true, false, &(4..15), (80, 24)), 1..25);
        assert_eq!(rows_to_blank(old, true, true, &(4..15), (80, 24)), 1..25);
    }

    #[test]
    fn the_footer_box_and_newest_messages_fill_the_space_below_the_dialog() {
        let under = |chat: usize| Under {
            chat: (1..=chat).map(|n| n.to_string()).collect(),
            message_box: vec!["top".into(), "draft".into(), "bottom".into()],
            footer: vec!["cwd".into(), "model".into()],
        };
        let shown = |under: &Under, area: std::ops::Range<usize>, height| {
            backdrop_rows(under, &area, height).into_iter().map(|(y, line)| (y, line.clone())).collect::<Vec<_>>()
        };
        let row = |y: usize, text: &str| (y, text.to_owned());
        assert_eq!(
            shown(&under(9), 2..7, 14),
            [row(8, "8"), row(9, "9"), row(10, "top"), row(11, "draft"), row(12, "bottom"), row(13, "cwd"), row(14, "model")]
        );
        // Too short for the whole box: no half of one.
        assert_eq!(shown(&under(1), 2..7, 11), [row(9, "1"), row(10, "cwd"), row(11, "model")]);
        assert_eq!(shown(&under(9), 1..11, 10), []);
    }

    #[test]
    fn a_narrowed_list_keeps_its_height() {
        let layout = Layout::new(100, 30);
        let height = |n: usize| Modal { rows: vec![String::new(); n], min_rows: 10, ..Modal::new("t") }.lines(layout).len();
        assert_eq!(height(0), height(10));
    }
}
