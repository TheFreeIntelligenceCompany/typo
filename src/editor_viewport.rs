//! Scrollable transcript rows for the fullscreen editor.
use crate::display_rows::{DisplayRow, display_rows};
use std::io::{self, Write};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

/// Upstream `ScrollView` hides a transient auto scrollbar after one second.
const SCROLLBAR_HIDE_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Scrollbar {
    #[default]
    Auto,
    Always,
    Hidden,
}
impl Scrollbar {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "always" => Self::Always,
            "hidden" => Self::Hidden,
            _ => Self::Auto,
        }
    }
    fn content_width(self, width: usize) -> usize {
        if self == Self::Always && width > 1 {
            width - 1
        } else {
            width
        }
    }
}

#[derive(Clone, Default)]
pub struct ScrollbarStyles {
    pub track: String,
    pub thumb: String,
    pub indicator: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scroll {
    Top,
    Bottom,
    PageUp,
    PageDown,
    HalfUp,
    HalfDown,
    LineUp,
    LineDown,
    PreviousPrompt,
    NextPrompt,
}

struct Row {
    message: usize,
    content: DisplayRow,
}

pub struct Viewport {
    messages: Vec<(bool, String)>,
    rows: Vec<Row>,
    prompts: Vec<usize>,
    /// Terminal width, including the scrollbar column.
    width: usize,
    /// Width used to wrap transcript rows.
    layout_width: usize,
    height: usize,
    top: usize,
    follow: bool,
    scrollbar: Scrollbar,
    styles: ScrollbarStyles,
    transient_scrollbar: bool,
    scrollbar_hide_at: Option<Instant>,
    dirty: bool,
}

impl Viewport {
    pub fn new(
        messages: Vec<(bool, String)>,
        scrollbar: Scrollbar,
        styles: ScrollbarStyles,
    ) -> Self {
        Self {
            messages,
            rows: Vec::new(),
            prompts: Vec::new(),
            width: 0,
            layout_width: 0,
            height: 0,
            top: 0,
            follow: true,
            scrollbar,
            styles,
            transient_scrollbar: false,
            scrollbar_hide_at: None,
            dirty: true,
        }
    }

    fn reflow(&mut self, width: usize) {
        self.layout_width = width;
        self.rows.clear();
        self.prompts.clear();
        for (i, (prompt, text)) in self.messages.iter().enumerate() {
            if *prompt {
                self.prompts.push(self.rows.len());
            }
            self.rows
                .extend(display_rows(text, width).into_iter().map(|content| Row {
                    message: i,
                    content,
                }));
        }
    }

    pub fn replace_messages(&mut self, messages: Vec<(bool, String)>) {
        self.messages = messages;
        self.reflow(self.layout_width.max(1));
        let bottom = self.rows.len().saturating_sub(self.height);
        self.top = if self.follow {
            bottom
        } else {
            self.top.min(bottom)
        };
        self.follow = self.top == bottom;
        if self.rows.len() <= self.height {
            self.transient_scrollbar = false;
            self.scrollbar_hide_at = None;
        }
        self.dirty = true;
    }

    pub fn set_scrollbar(&mut self, scrollbar: Scrollbar) {
        if self.scrollbar == scrollbar {
            return;
        }
        self.scrollbar = scrollbar;
        if scrollbar == Scrollbar::Auto {
            if self.transient_scrollbar {
                self.scrollbar_hide_at = Some(Instant::now() + SCROLLBAR_HIDE_DELAY);
            }
        } else {
            self.transient_scrollbar = false;
            self.scrollbar_hide_at = None;
        }
        self.dirty = true;
    }

    pub fn set_styles(&mut self, styles: ScrollbarStyles) {
        self.styles = styles;
        self.dirty = true;
    }

    pub fn scrolled_rows(&self) -> Option<Vec<String>> {
        (!self.follow).then(|| {
            self.rows
                .iter()
                .skip(self.top)
                .take(self.height)
                .map(|row| row.content.text(&self.messages[row.message].1).to_owned())
                .collect()
        })
    }

    pub fn scrollbar_visible(&self) -> bool {
        match self.scrollbar {
            Scrollbar::Always => self.height > 0,
            Scrollbar::Auto => self.rows.len() > self.height && self.transient_scrollbar,
            Scrollbar::Hidden => false,
        }
    }

    pub fn pending_hide(&self) -> Option<Duration> {
        self.scrollbar_hide_at
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    pub fn hide_scrollbar_if_due(&mut self, now: Instant) -> bool {
        if self.scrollbar_hide_at.is_some_and(|at| now >= at) {
            self.scrollbar_hide_at = None;
            self.transient_scrollbar = false;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    fn mark_scrollbar_activity(&mut self) {
        if self.scrollbar != Scrollbar::Auto || self.rows.len() <= self.height {
            return;
        }
        self.transient_scrollbar = true;
        self.scrollbar_hide_at = Some(Instant::now() + SCROLLBAR_HIDE_DELAY);
    }

    pub fn show_initial(
        mut self,
        width: usize,
        height: usize,
        out: &mut impl Write,
    ) -> io::Result<Self> {
        let width = width.max(1);
        self.width = width;
        self.height = height;
        self.reflow(self.scrollbar.content_width(width));
        if self.scrollbar == Scrollbar::Always || self.rows.len() > height {
            self.draw(width, height, None, out)?;
        } else {
            self.dirty = false;
            for (_, text) in &self.messages {
                writeln!(out, "{text}")?;
            }
        }
        Ok(self)
    }

    pub fn draw(
        &mut self,
        width: usize,
        height: usize,
        movement: Option<Scroll>,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let width = width.max(1);
        let layout_width = self.scrollbar.content_width(width);
        if self.width == width
            && self.layout_width == layout_width
            && self.height == height
            && movement.is_none()
            && !self.dirty
        {
            return Ok(false);
        }
        if self.width != width || self.layout_width != layout_width {
            self.width = width;
            self.reflow(layout_width);
        }
        self.height = height;
        let bottom = self.rows.len().saturating_sub(height);
        self.top = if self.follow {
            bottom
        } else {
            self.top.min(bottom)
        };
        let page = height.saturating_sub(4).max(1);
        let half = (height / 2).max(1);
        if let Some(scroll) = movement {
            let previous = self.top;
            self.top = match scroll {
                Scroll::Top => 0,
                Scroll::Bottom => bottom,
                Scroll::PageUp => self.top.saturating_sub(page),
                Scroll::PageDown => self.top.saturating_add(page),
                Scroll::HalfUp => self.top.saturating_sub(half),
                Scroll::HalfDown => self.top.saturating_add(half),
                Scroll::LineUp => self.top.saturating_sub(1),
                Scroll::LineDown => self.top.saturating_add(1),
                Scroll::PreviousPrompt => self
                    .prompts
                    .iter()
                    .copied()
                    .rev()
                    .find(|i| *i < self.top)
                    .unwrap_or(self.top),
                Scroll::NextPrompt => self
                    .prompts
                    .iter()
                    .copied()
                    .find(|i| *i > self.top)
                    .unwrap_or(self.top),
            }
            .min(bottom);
            if self.top != previous {
                self.mark_scrollbar_activity();
            }
        }
        self.follow = self.top == bottom;

        write!(out, "\x1b[H\x1b[2J")?;
        for (index, row) in self.rows.iter().skip(self.top).take(height).enumerate() {
            write!(
                out,
                "\x1b[{};1H{}",
                index + 1,
                row.content.text(&self.messages[row.message].1)
            )?;
        }
        if !self.follow && self.rows.len() > height {
            self.paint_indicator(width, height, out)?;
        }
        if self.scrollbar_visible() {
            self.paint_scrollbar(width, height, out)?;
        }
        self.dirty = false;
        write!(out, "\x1b[{};1H", height + 1)?;
        Ok(true)
    }

    fn paint_indicator(&self, width: usize, height: usize, out: &mut impl Write) -> io::Result<()> {
        let label = " ↓ Jump to latest message · End ";
        let label_width = crate::width::visible_width(label);
        let column = width.saturating_sub(label_width) / 2;
        let right_edge = if self.scrollbar_visible() {
            width.saturating_sub(1)
        } else {
            width
        };
        let available = right_edge.saturating_sub(column);
        if available == 0 {
            return Ok(());
        }
        let mut cells = 0;
        let text: String = label
            .graphemes(true)
            .take_while(|grapheme| {
                let width = crate::width::grapheme_width(grapheme);
                if cells + width > available {
                    false
                } else {
                    cells += width;
                    true
                }
            })
            .collect();
        if text.is_empty() {
            return Ok(());
        }
        write!(
            out,
            "\x1b[{};{}H{}{}\x1b[39m\x1b[49m",
            height,
            column + 1,
            self.styles.indicator,
            text
        )
    }

    fn paint_scrollbar(&self, width: usize, height: usize, out: &mut impl Write) -> io::Result<()> {
        let content_height = self.rows.len();
        let track_height = height;
        let min_thumb_height = track_height.min(2);
        let thumb_height = if content_height == 0 {
            track_height
        } else {
            let proportional = (track_height * track_height + content_height / 2) / content_height;
            min_thumb_height.max(track_height.min(proportional))
        };
        let max_scroll_top = content_height.saturating_sub(track_height);
        let max_thumb_top = track_height.saturating_sub(thumb_height);
        let thumb_offset = if max_scroll_top == 0 {
            0
        } else {
            (self.top * max_thumb_top + max_scroll_top / 2) / max_scroll_top
        };
        for row in 0..track_height {
            let column = width.saturating_sub(1);
            let is_thumb = row >= thumb_offset && row < thumb_offset + thumb_height;
            let style = if is_thumb {
                &self.styles.thumb
            } else {
                &self.styles.track
            };
            // Auto/hidden scrollbars preserve the background of the transcript
            // cell they replace. Always scrollbars own the reserved column, so
            // upstream lets that cell fall back to the default background.
            let background = if self.scrollbar == Scrollbar::Always {
                "\x1b[49m".to_owned()
            } else if let Some(row) = self.rows.get(self.top + row) {
                background_at(row.content.text(&self.messages[row.message].1), column)
                    .unwrap_or_else(|| "\x1b[49m".to_owned())
            } else {
                "\x1b[49m".to_owned()
            };
            write!(
                out,
                "\x1b[{};{}H{background}{style}{}\x1b[39m\x1b[49m",
                row + 1,
                column + 1,
                if is_thumb { "┃" } else { "│" }
            )?;
        }
        Ok(())
    }
}

/// Background SGR active in the cell at `target` (zero-based terminal columns).
fn background_at(text: &str, target: usize) -> Option<String> {
    let mut background = None;
    let mut column = 0;
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            if let Some(sequence) = text[index..].strip_prefix("\x1b[")
                && let Some(end) = sequence.find('m')
            {
                if let Some(value) = background_sequence(&sequence[..end]) {
                    background = value;
                }
                index += 2 + end + 1;
                continue;
            }
            // Skip OSC/APC/DCS sequences; they carry no cell width.
            if let Some(next) = text[index + 1..].chars().next()
                && matches!(next, ']' | '_' | 'P')
            {
                let rest = &text[index + 2..];
                let end = rest
                    .find('\x07')
                    .map(|i| i + 1)
                    .or_else(|| rest.find("\x1b\\").map(|i| i + 2))
                    .unwrap_or(rest.len());
                index += 2 + end;
                continue;
            }
            index += 1;
            continue;
        }
        let grapheme = text[index..].graphemes(true).next().unwrap_or("");
        let width = crate::width::grapheme_width(grapheme);
        if column <= target && column + width > target {
            return background;
        }
        column += width;
        index += grapheme.len();
        if column > target {
            break;
        }
    }
    None
}

fn background_sequence(params: &str) -> Option<Option<String>> {
    let tokens: Vec<_> = params.split(';').collect();
    let mut index = 0;
    let mut result = None;
    while index < tokens.len() {
        let Ok(code) = tokens[index].parse::<u16>() else {
            index += 1;
            continue;
        };
        index += 1;
        match code {
            0 => result = Some(None),
            40..=47 | 100..=107 => result = Some(Some(format!("\x1b[{code}m"))),
            48 => match tokens.get(index).copied() {
                Some("2") => {
                    if index + 3 < tokens.len() {
                        result = Some(Some(format!(
                            "\x1b[48;2;{};{};{}m",
                            tokens[index + 1],
                            tokens[index + 2],
                            tokens[index + 3]
                        )));
                    }
                    index += 4;
                }
                Some("5") => {
                    if let Some(value) = tokens.get(index + 1) {
                        result = Some(Some(format!("\x1b[48;5;{value}m")));
                    }
                    index += 2;
                }
                _ => {}
            },
            49 => result = Some(None),
            38 | 58 => match tokens.get(index).copied() {
                Some("2") => index += 4,
                Some("5") => index += 2,
                _ => index += 1,
            },
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles() -> ScrollbarStyles {
        ScrollbarStyles {
            track: "\x1b[38;2;72;78;82m".into(),
            thumb: "\x1b[38;2;151;160;165m".into(),
            indicator: "\x1b[38;2;222;224;225m\x1b[48;2;33;59;73m".into(),
        }
    }

    fn messages(count: usize) -> Vec<(bool, String)> {
        (0..count)
            .map(|index| (index % 2 == 0, format!("line-{index:02}")))
            .collect()
    }

    fn viewport(messages: Vec<(bool, String)>, scrollbar: Scrollbar) -> Viewport {
        Viewport::new(messages, scrollbar, styles())
    }

    #[test]
    fn auto_scrollbar_appears_on_scroll_and_hides_after_one_second() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Auto)
            .show_initial(20, 10, &mut output)
            .unwrap();
        assert!(!viewport.scrollbar_visible());
        assert!(!output.windows(3).any(|bytes| bytes == "│".as_bytes()));

        output.clear();
        assert!(
            viewport
                .draw(20, 10, Some(Scroll::PageUp), &mut output)
                .unwrap()
        );
        assert!(viewport.scrollbar_visible());
        let text = String::from_utf8(output.clone()).unwrap();
        assert!(text.contains('│'));
        assert!(text.contains('┃'));
        assert!(text.contains("Jump to latest"));
        assert!(text.contains("\x1b[38;2;72;78;82m"));
        assert!(text.contains("\x1b[38;2;151;160;165m"));
        assert!(text.contains("\x1b[48;2;33;59;73m"));
        assert!(viewport.pending_hide().is_some());

        output.clear();
        let due = Instant::now() + SCROLLBAR_HIDE_DELAY + Duration::from_millis(1);
        assert!(viewport.hide_scrollbar_if_due(due));
        assert!(!viewport.scrollbar_visible());
        viewport.draw(20, 10, None, &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains('│'));
        assert!(!text.contains('┃'));
    }

    #[test]
    fn always_scrollbar_is_visible_for_short_transcripts() {
        let mut output = Vec::new();
        let viewport = viewport(messages(2), Scrollbar::Always)
            .show_initial(8, 5, &mut output)
            .unwrap();
        assert!(viewport.scrollbar_visible());
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains('┃'));
        assert!(!text.contains('│'));
    }

    #[test]
    fn hidden_scrollbar_never_paints() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Hidden)
            .show_initial(20, 10, &mut output)
            .unwrap();
        output.clear();
        viewport
            .draw(20, 10, Some(Scroll::PageUp), &mut output)
            .unwrap();
        assert!(!viewport.scrollbar_visible());
        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains('│'));
        assert!(!text.contains('┃'));
        assert!(text.contains("Jump to latest"));
    }

    #[test]
    fn scrollbar_preserves_transcript_background() {
        let message = "\x1b[48;2;10;20;30mabcdefghij\x1b[49m".to_owned();
        let mut output = Vec::new();
        let mut viewport = viewport(vec![(false, message); 12], Scrollbar::Auto)
            .show_initial(10, 5, &mut output)
            .unwrap();
        output.clear();
        viewport
            .draw(10, 5, Some(Scroll::PageUp), &mut output)
            .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("\x1b[48;2;10;20;30m\x1b[38;2;72;78;82m│"));
    }

    #[test]
    fn replacing_messages_preserves_scroll_position() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Auto)
            .show_initial(20, 10, &mut output)
            .unwrap();
        viewport
            .draw(20, 10, Some(Scroll::PageUp), &mut output)
            .unwrap();
        let top = viewport.top;
        assert!(top > 0);
        viewport.replace_messages(messages(32));
        assert_eq!(viewport.top, top);
        assert!(!viewport.follow);
        assert!(viewport.scrollbar_visible());
    }
}
