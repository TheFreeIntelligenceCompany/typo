//! Word-wrapped input rows. Text positions are UTF-8 offsets, screen widths are cells.
use crate::display_rows::{display_rows, wrap_line};
use crate::editor::Pastes;
use std::{
    io::{self, Write},
    ops::Range,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default, Clone)]
pub struct Widgets {
    pub suggestions: Vec<String>,
    /// What the conversation is about, in the line above the message box.
    pub title: Option<String>,
    pub editor: Option<Vec<String>>,
    editor_cursor: Option<(usize, usize)>,
    above: Vec<String>,
    below: Vec<String>,
}
impl Widgets {
    /// A copy with extra rows placed above the existing ones. A live turn uses
    /// this for its streamed tail, working line and pending queue.
    pub fn prepend_above(&self, rows: Vec<String>) -> Self {
        Self {
            suggestions: self.suggestions.clone(),
            title: self.title.clone(),
            editor: self.editor.clone(),
            editor_cursor: self.editor_cursor,
            above: rows.into_iter().chain(self.above.iter().cloned()).collect(),
            below: self.below.clone(),
        }
    }
    /// Build the widget rows. `default_footer` is the built-in footer; a
    /// extension footer (even an empty one) suppresses both it and extension
    /// statuses, matching Pi's `FooterComponent` replacement semantics.
    pub fn new(layout: &json::JsonValue, width: usize, default_footer: &[String]) -> Self {
        let rows = |key: &str| {
            layout[key]
                .members()
                .filter_map(|v| v.as_str())
                .flat_map(|line| {
                    let text = crate::interactive::transcript::renderer_text(line);
                    display_rows(&text, width.max(1))
                        .into_iter()
                        .map(|row| row.text(&text).to_owned())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let mut above = rows("above");
        if !above.is_empty() {
            above.insert(0, String::new());
        }
        let mut below = rows("below");
        let custom_footer = layout["customFooter"] == true
            || layout["footer"].members().any(|line| line.is_string());
        below.extend(rows("footer"));
        if !custom_footer {
            if default_footer.is_empty() {
                if let Some(status) = layout["status"].as_str() {
                    let status = crate::interactive::transcript::renderer_text(status);
                    below.push(status_line(&status, width));
                }
            } else {
                below.extend(default_footer.iter().cloned());
            }
        }
        Self {
            suggestions: Vec::new(),
            title: None,
            editor: layout["editor"].is_array().then(|| rows("editor")),
            editor_cursor: layout["editorCursor"]["row"]
                .as_usize()
                .zip(layout["editorCursor"]["col"].as_usize()),
            above,
            below,
        }
    }
    /// The rows under the message box.
    pub(crate) fn below(&self) -> &[String] {
        &self.below
    }
    pub fn append_below_margin(&mut self, rows: usize) {
        for _ in 0..rows {
            self.below.push(String::new());
        }
    }
    pub fn is_empty(&self) -> bool {
        self.editor.is_none()
            && self.suggestions.is_empty()
            && self.above.is_empty()
            && self.below.is_empty()
    }
    fn visible(&self, height: usize) -> (&[String], &[String]) {
        // Two editor borders, at least one content row, and one spare row.
        let budget = height.saturating_sub(4);
        let above = self.above.len().min(budget);
        (
            &self.above[..above],
            &self.below[..self
                .below
                .len()
                .min((budget - above).saturating_sub(self.suggestions.len()))],
        )
    }
    pub fn height(&self, height: usize) -> usize {
        let (above, below) = self.visible(height);
        above.len()
            + below.len()
            + self
                .suggestions
                .len()
                .min(height.saturating_sub(4 + above.len()))
    }
}

/// Pi editor geometry: effective horizontal padding, content cells and the
/// wrapping width. With padding the cursor may occupy the first right-padding
/// cell; without padding one column is reserved for the cursor.
pub(crate) fn metrics(width: usize, padding_x: usize) -> (usize, usize, usize) {
    let max_padding = width.saturating_sub(1) / 2;
    let padding = padding_x.min(max_padding);
    let content = width.saturating_sub(padding * 2).max(1);
    let layout = content.saturating_sub(usize::from(padding == 0)).max(1);
    (padding, content, layout)
}

fn paint(color: Option<(&str, &str)>, text: &str) -> String {
    match color {
        Some((prefix, suffix)) if !prefix.is_empty() || !suffix.is_empty() => {
            format!("{prefix}{text}{suffix}")
        }
        _ => text.to_owned(),
    }
}

/// The line above the message box, with the title at its right end. A title that has no room
/// for a few words is left out.
fn titled_border(title: Option<&str>, width: usize, color: Option<(&str, &str)>) -> String {
    let room = width.saturating_sub(8).min(72);
    let Some(title) = title.filter(|_| room >= 12) else {
        return paint(color, &"─".repeat(width));
    };
    let title = crate::footer::truncate(title, room, "…");
    let left = width.saturating_sub(crate::width::visible_width(&title) + 3);
    format!("{}{}{}", paint(color, &"─".repeat(left)), crate::canvas::muted(&format!(" {title} ")), paint(color, "─"))
}

fn scroll_border(direction: char, hidden: usize, width: usize) -> String {
    let label = format!(" {direction} {hidden} more ");
    let label_width = crate::width::visible_width(&label);
    if label_width + 2 <= width {
        let left = (width - label_width) / 2;
        return format!(
            "{}{}{}",
            "─".repeat(left),
            label,
            "─".repeat(width - left - label_width)
        );
    }
    let indicator = format!("─── {direction} {hidden} more ");
    let indicator_width = crate::width::visible_width(&indicator);
    if indicator_width <= width {
        return format!("{indicator}{}", "─".repeat(width - indicator_width));
    }
    let ellipsis = &"..."[..width.min(3)];
    let prefix_width = width.saturating_sub(ellipsis.len());
    let mut prefix = String::new();
    let mut cells = 0;
    for grapheme in indicator.graphemes(true) {
        let next = cells + crate::width::grapheme_width(grapheme);
        if next > prefix_width {
            break;
        }
        prefix.push_str(grapheme);
        cells = next;
    }
    prefix.push_str(ellipsis);
    prefix
}

/// `text` as one screen row. A line break in it would take rows the redraw does not know
/// about, and every redraw would leave a copy behind.
pub(crate) fn status_line(text: &str, width: usize) -> String {
    let one_row;
    let text = if text.contains(['\n', '\r']) {
        one_row = text.trim_end().split(['\n', '\r']).enumerate()
            .map(|(i, line)| if i == 0 { line.trim_end() } else { line.trim() })
            .filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
        one_row.as_str()
    } else {
        text
    };
    let styles = crate::interactive::transcript::styles();
    if crate::width::visible_width(text) <= width {
        return text.to_owned();
    }
    let limit = width.saturating_sub(3);
    let mut cells = 0;
    let mut from = 0;
    let mut result = String::new();
    for style in styles
        .find_iter(text)
        .map(Some)
        .chain(std::iter::once(None))
    {
        let end = style.as_ref().map_or(text.len(), |span| span.start());
        for grapheme in text[from..end].graphemes(true) {
            cells += crate::width::grapheme_width(grapheme);
            if cells > limit {
                if result.contains('\x1b') {
                    result.push_str("\x1b[0m");
                }
                result.push_str(&".".repeat(width.min(3)));
                return result;
            }
            result.push_str(grapheme);
        }
        if let Some(style) = style {
            result.push_str(style.as_str());
            from = style.end();
        }
    }
    result
}

pub(crate) fn max_visible_lines(terminal_rows: usize) -> usize {
    (terminal_rows * 3 / 10).max(5)
}

pub struct Layout {
    rows: Vec<Range<usize>>,
    cursor_row: usize,
    cursor_unit_len: usize,
}

// Retain the unsnapped position as a byte boundary plus a UTF-16 offset
// within that grapheme. A resize can move this position to a different row.
#[derive(Default)]
pub struct VerticalPosition {
    preferred: Option<usize>,
    snapped_from: Option<(usize, usize)>,
}

impl Layout {
    pub fn new(text: &str, cursor: usize, width: usize, pastes: &Pastes) -> Self {
        let mut rows = Vec::new();
        let mut offset = 0;
        for line in text.split('\n') {
            wrap_line(&mut rows, line, offset, width, &mut pastes.units(line));
            offset += line.len() + 1;
        }
        let cursor_row = rows
            .partition_point(|row| row.start <= cursor)
            .saturating_sub(1);
        let cursor_unit_len = pastes.motion(&text[cursor..], false, false);
        Self { rows, cursor_row, cursor_unit_len }
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn row_ranges(&self) -> &[std::ops::Range<usize>] {
        &self.rows
    }

    pub fn at_top(&self) -> bool {
        self.cursor_row == 0
    }
    pub fn at_bottom(&self) -> bool {
        self.cursor_row + 1 == self.rows.len()
    }

    fn max_column(&self, text: &str, index: usize) -> usize {
        let row = &self.rows[index];
        let wrapped = self
            .rows
            .get(index + 1)
            .is_some_and(|next| next.start == row.end);
        text[row.clone()]
            .encode_utf16()
            .count()
            .saturating_sub(usize::from(wrapped))
    }

    pub fn vertical(
        &self,
        text: &str,
        cursor: usize,
        rows: isize,
        position: &mut Option<VerticalPosition>,
        pastes: &Pastes,
    ) -> usize {
        let state = position.get_or_insert_with(VerticalPosition::default);
        // The text may have been replaced since the snap was saved.
        let (byte, within) = state
            .snapped_from
            .filter(|&(byte, _)| text.is_char_boundary(byte))
            .unwrap_or((cursor, 0));
        let source = self
            .rows
            .partition_point(|row| row.start <= byte)
            .saturating_sub(1);
        let current = text[self.rows[source].start..byte].encode_utf16().count() + within;
        // Reflow can put a previously clamped cursor in the middle of a wider row.
        let col = if current < self.max_column(text, self.cursor_row) {
            current
        } else {
            state.preferred.unwrap_or(current)
        };
        let mut index = self
            .cursor_row
            .saturating_add_signed(rows)
            .min(self.rows.len() - 1);
        if index == self.cursor_row {
            return cursor;
        }
        loop {
            let target = &self.rows[index];
            let target_col = col.min(self.max_column(text, index));
            let mut pos = target.start;
            let mut remaining = target_col;
            for g in text[target.clone()].graphemes(true) {
                let units = g.encode_utf16().count();
                if remaining < units {
                    break;
                }
                remaining -= units;
                pos += g.len();
            }
            let snapped = pastes.snap(text, pos);
            if rows > 0 && snapped < target.start {
                let end = snapped + pastes.motion(&text[snapped..], false, false);
                let next = self.rows.partition_point(|row| row.start < end);
                if next < self.rows.len() {
                    index = next;
                    continue;
                }
            }
            state.preferred = (col > target_col).then_some(col);
            state.snapped_from = (snapped != pos || remaining > 0).then_some((pos, remaining));
            return snapped;
        }
    }

    /// `frame` is the last one drawn; its caller has told it that the window is `narrowed`.
    /// `fill` is for the full screen, see `contents`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        text: &str,
        cursor: usize,
        width: usize,
        height: usize,
        widgets: &Widgets,
        padding_x: usize,
        frame: &mut Frame,
        scroll: &mut usize,
        border_color: Option<(&str, &str)>,
        fill: bool,
        out: &mut impl Write,
    ) -> io::Result<()> {
        frame.clear(out)?;
        let mut contents = Vec::new();
        let (mut next, col) = self.contents(
            text,
            cursor,
            width,
            height,
            widgets,
            padding_x,
            scroll,
            border_color,
            fill,
            &mut contents,
        )?;
        next.hold_bottom(frame.floor.min(height));
        out.write_all("\r\n".repeat(next.gap).as_bytes())?;
        out.write_all(&contents)?;
        *frame = next;
        let up = frame.rows.saturating_sub(frame.cursor_row + 1);
        if up > 0 {
            write!(out, "\x1b[{up}A")?;
        }
        if let Some(col) = col {
            write!(out, "\r")?;
            if col > 0 {
                write!(out, "\x1b[{col}C")?;
            }
        }
        Ok(())
    }

    pub fn draw_contents(
        &self,
        text: &str,
        cursor: usize,
        width: usize,
        height: usize,
        widgets: &Widgets,
        padding_x: usize,
        scroll: &mut usize,
        border_color: Option<(&str, &str)>,
        out: &mut impl Write,
    ) -> io::Result<(Frame, Option<usize>)> {
        self.contents(text, cursor, width, height, widgets, padding_x, scroll, border_color, true, out)
    }

    /// `fill` pads the rows of the draft with spaces. In the regular screen that shows nothing,
    /// and a padded row takes more rows when the window narrows.
    #[allow(clippy::too_many_arguments)]
    fn contents(
        &self,
        text: &str,
        cursor: usize,
        width: usize,
        height: usize,
        widgets: &Widgets,
        padding_x: usize,
        scroll: &mut usize,
        border_color: Option<(&str, &str)>,
        fill: bool,
        out: &mut impl Write,
    ) -> io::Result<(Frame, Option<usize>)> {
        let pad = |cells: usize| " ".repeat(if fill { cells } else { 0 });
        let (above, below) = widgets.visible(height);
        let suggestions = &widgets.suggestions[..widgets
            .suggestions
            .len()
            .min(height.saturating_sub(3 + above.len()))];
        if let Some(custom) = &widgets.editor {
            let budget = height
                .saturating_sub(1 + above.len() + below.len() + suggestions.len())
                .max(1);
            let custom = &custom[..custom.len().min(budget)];
            for line in above {
                write!(out, "{}\r\n", crate::width::normalize_terminal_text(line))?;
            }
            for (i, line) in custom.iter().enumerate() {
                if i > 0 {
                    write!(out, "\r\n")?;
                }
                write!(out, "{}", crate::width::normalize_terminal_text(line))?;
            }
            for line in suggestions.iter().chain(below) {
                write!(out, "\r\n{}", crate::width::normalize_terminal_text(line))?;
            }
            let last_row = custom.len().saturating_sub(1);
            let cursor = widgets.editor_cursor.filter(|(row, _)| *row <= last_row);
            let cursor_row = cursor.map_or(last_row, |(row, _)| row);
            let cells = |line: &String| crate::width::visible_width(line);
            return Ok((
                Frame {
                    rows: above.len() + custom.len().max(1) + below.len() + suggestions.len(),
                    cursor_row: above.len() + cursor_row,
                    width,
                    cells: above
                        .iter()
                        .map(cells)
                        .chain(custom.iter().map(cells))
                        .chain(std::iter::repeat_n(0, usize::from(custom.is_empty())))
                        .chain(suggestions.iter().chain(below).map(cells))
                        .collect(),
                    col: cursor.map_or(0, |(_, col)| col),
                    ..Frame::default()
                },
                cursor.map(|(_, col)| col),
            ));
        }
        // Reserve the two border rows plus one spare row for the terminal.
        let count = height
            .saturating_sub(3 + above.len() + below.len() + suggestions.len())
            .max(1)
            .min(max_visible_lines(height))
            .min(self.rows.len());
        // Keep the existing scroll offset while the cursor stays in view, then
        // move it just enough to bring the cursor back to the nearest edge.
        *scroll = (*scroll).min(self.rows.len() - count);
        if self.cursor_row < *scroll {
            *scroll = self.cursor_row;
        } else if self.cursor_row >= *scroll + count {
            *scroll = self.cursor_row + 1 - count;
        }
        let first = *scroll;
        let local = self.cursor_row - first;
        let (padding, content_width, _) = metrics(width, padding_x);
        for line in above {
            write!(
                out,
                "{}\r\n",
                crate::canvas::paint_line(&crate::width::normalize_terminal_text(line))
            )?;
        }
        let top = if first > 0 {
            paint(border_color, &scroll_border('↑', first, width))
        } else {
            titled_border(widgets.title.as_deref(), width, border_color)
        };
        let top = crate::canvas::paint_line(&top);
        write!(out, "{top}\r\n")?;
        let mut cells: Vec<usize> = above.iter().map(|line| crate::width::visible_width(line)).collect();
        cells.push(width);
        for (i, row) in self.rows[first..first + count].iter().enumerate() {
            if i > 0 {
                write!(out, "\r\n")?;
            }
            let row_text = &*drawable(&text[row.clone()]);
            let (display, line_width, cursor_in_padding) = if first + i == self.cursor_row {
                let before = &*drawable(&text[row.start..cursor]);
                let after = &text[cursor..row.end];
                let unit = self.cursor_unit_len.min(after.len());
                let (grapheme, after) = (drawable(&after[..unit]), drawable(&after[unit..]));
                if grapheme.is_empty() && after.is_empty() {
                    let width = crate::width::visible_width(row_text) + 1;
                    (
                        format!("{before}\x1b[7m \x1b[0m"),
                        width,
                        width > content_width && padding > 0,
                    )
                } else {
                    (
                        format!("{before}\x1b[7m{grapheme}\x1b[0m{after}"),
                        crate::width::visible_width(row_text),
                        false,
                    )
                }
            } else {
                (
                    row_text.to_owned(),
                    crate::width::visible_width(row_text),
                    false,
                )
            };
            // Bash mode: a prompt starting with `!` is drawn in the bash color, with a bold `!`.
            let display = match (text.starts_with('!'), crate::canvas::bash_border_pair()) {
                (true, Some((color, _))) => {
                    let mut tinted = display.replace("\x1b[0m", &format!("\x1b[0m{color}"));
                    if first + i == 0 && tinted.starts_with('!') {
                        tinted.replace_range(..1, "\x1b[1m!\x1b[22m");
                    }
                    format!("{color}{tinted}")
                }
                _ => display,
            };
            let right = pad(content_width.saturating_sub(line_width) + padding.saturating_sub(usize::from(cursor_in_padding)));
            cells.push(padding + line_width + right.len());
            let line = format!(
                "{}{}{right}",
                " ".repeat(padding),
                crate::width::normalize_terminal_text(&display)
            );
            write!(out, "{}", crate::canvas::paint_line(&line))?;
        }
        let col = padding
            + crate::width::visible_width(&drawable(&text[self.rows[self.cursor_row].start..cursor]));
        let below_rows = self.rows.len() - (first + count);
        let bottom = if below_rows > 0 {
            scroll_border('↓', below_rows, width)
        } else {
            "─".repeat(width)
        };
        let bottom = crate::canvas::paint_line(&paint(border_color, &bottom));
        write!(out, "\r\n{bottom}")?;
        cells.push(width);
        for line in suggestions {
            let clipped = crate::footer::truncate(line, content_width, "");
            let taken = crate::width::visible_width(&clipped);
            let right = pad(content_width.saturating_sub(taken) + padding);
            cells.push(padding + taken + right.len());
            let rendered = format!(
                "{}{}{right}",
                " ".repeat(padding),
                crate::width::normalize_terminal_text(&clipped),
            );
            write!(out, "\r\n{}", crate::canvas::paint_line(&rendered))?;
        }
        for line in below {
            cells.push(crate::width::visible_width(line));
            write!(
                out,
                "\r\n{}",
                crate::canvas::paint_line(&crate::width::normalize_terminal_text(line))
            )?;
        }
        Ok((
            Frame {
                cursor_row: 1 + local + above.len(),
                rows: 2 + count + above.len() + below.len() + suggestions.len(),
                width,
                cells,
                col,
                ..Frame::default()
            },
            Some(col),
        ))
    }
}

/// Draft text as it may reach the terminal. A control character that got into a draft, from a
/// file name, history or an editor, is left out of the drawing so the terminal never runs it.
/// The draft keeps it, and wrapping already counts it as no cells.
pub(crate) fn drawable(text: &str) -> std::borrow::Cow<'_, str> {
    let hidden = |c: char| c.is_control() && c != '\t' && c != '\n';
    if text.contains(hidden) {
        text.chars().filter(|&c| !hidden(c)).collect::<String>().into()
    } else {
        text.into()
    }
}

/// Erase from the start of the row the cursor is on to the end of the screen, and stay there.
/// tmux saves the whole screen to its scrollback on `ESC[J` in the top left corner, so a frame
/// that fills a small window left a copy on every redraw. This erases the row, then the rest
/// from its second column.
pub(crate) const ERASE_BELOW: &[u8] = b"\x1b[K\x1b[C\x1b[J\r";

/// Add a turn's output to `paint`. A long reply drawn again returns to the top of the screen
/// and erases with `\r ... ESC[J`, so that erase becomes `ERASE_BELOW` as well.
pub(crate) fn push_output(paint: &mut Vec<u8>, bytes: &[u8]) {
    let mut rest = bytes;
    while let Some(at) = rest.windows(3).position(|sequence| sequence == b"\x1b[J") {
        paint.extend_from_slice(&rest[..at]);
        paint.extend_from_slice(ERASE_BELOW);
        rest = &rest[at + 3..];
    }
    paint.extend_from_slice(rest);
}

#[derive(Default)]
pub struct Frame {
    cursor_row: usize,
    rows: usize,
    /// The terminal width this was drawn at, the cells of each row and the cursor's
    /// column, to find the top and the bottom again after the window narrows.
    width: usize,
    cells: Vec<usize>,
    col: usize,
    /// Empty rows drawn first, so that the last row stays where it was.
    gap: usize,
    /// How many rows the frame takes at least, see `hold_bottom`.
    floor: usize,
}
impl Frame {
    /// Terminals wrap what is on screen again when the window narrows, so each row
    /// drawn wider than it now is takes several, and the frame's top is higher up.
    // ponytail: a terminal that cuts rows instead of wrapping them loses a few lines above
    // the box until the next full redraw.
    pub fn narrowed(&mut self, width: usize) {
        if width == 0 || width >= self.width {
            return;
        }
        let extra = |cells: &[usize]| cells.iter().map(|&cells| cells.saturating_sub(1) / width).sum::<usize>();
        let inner = (self.cursor_row - self.gap).min(self.cells.len());
        self.rows += extra(&self.cells);
        self.cursor_row += extra(&self.cells[..inner]) + self.col / width;
        self.rows = self.rows.max(self.cursor_row + 1);
        self.floor = self.rows;
        self.width = width;
        self.cells.clear();
        self.col = 0;
        self.gap = 0;
    }

    /// Take `floor` rows, with empty ones first. The box is lower when it is drawn again in a
    /// narrowed window. tmux keeps the empty rows below it, so with each step the box climbed,
    /// until its own rows went into the scrollback.
    fn hold_bottom(&mut self, floor: usize) {
        self.floor = floor;
        self.gap = floor.saturating_sub(self.rows);
        self.rows += self.gap;
        self.cursor_row += self.gap;
    }

    /// The frame to draw after `output` was written where this one began: what the output
    /// takes, the empty rows no longer do.
    pub(crate) fn after_output(&self, output: &[u8]) -> Self {
        let mut taken = output.iter().filter(|&&byte| byte == b'\n').count() as i64;
        for sequence in output.split(|&byte| byte == 0x1b).skip(1) {
            let digits = sequence.iter().skip(1).take_while(|byte| byte.is_ascii_digit()).count();
            if sequence.first() == Some(&b'[') && sequence.get(1 + digits) == Some(&b'A') {
                let up = std::str::from_utf8(&sequence[1..1 + digits]).ok().and_then(|up| up.parse().ok());
                taken -= up.unwrap_or(1i64).min(1000);
            }
        }
        Self { floor: usize::try_from(self.floor as i64 - taken).unwrap_or(0), ..Self::default() }
    }

    pub(crate) fn width(&self) -> usize {
        self.width
    }

    pub(crate) fn rows(&self) -> usize {
        self.rows
    }

    pub fn clear(&self, out: &mut impl Write) -> io::Result<()> {
        self.move_to_top(out)?;
        out.write_all(ERASE_BELOW)
    }
    /// Return the cursor to the frame's first row without erasing anything.
    pub fn move_to_top(&self, out: &mut impl Write) -> io::Result<()> {
        write!(out, "\r")?;
        if self.cursor_row > 0 {
            write!(out, "\x1b[{}A", self.cursor_row)?;
        }
        Ok(())
    }
    pub fn finish(&self, out: &mut impl Write) -> io::Result<()> {
        let down = self.rows.saturating_sub(self.cursor_row + 1);
        if down > 0 {
            write!(out, "\x1b[{down}B")?;
        }
        writeln!(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_above_the_box_names_the_conversation_and_keeps_its_width() {
        let line = |title: &str, width| crate::interactive::strip_ansi_and_controls(&titled_border(Some(title), width, None), false);
        assert!(line("Fix the login", 40).ends_with("── Fix the login ─"));
        for title in ["Fix the login", "a much longer title than any narrow window can show at once", "修复登录页面上的错误修复登录页面上的错误", "لالالالالالالالالالالالا", "👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦"] {
            for width in [1, 8, 19, 20, 21, 40, 120] {
                assert_eq!(crate::width::visible_width(&line(title, width)), width, "{title} at {width}");
            }
        }
        assert_eq!(line("Fix the login", 19), "─".repeat(19));
        assert!(line("a much longer title than any narrow window can show", 30).contains("… ─"));
    }

    #[test]
    fn a_status_row_with_line_breaks_stays_one_row() {
        // A pasted `/goal` was drawn again under itself on every redraw.
        let goal = " ◆ Goal (step 1/9): Build it.\r\n\n  ## 1. Rules\nBe careful\n";
        assert_eq!(status_line(goal, 80), " ◆ Goal (step 1/9): Build it. ## 1. Rules Be careful");
        assert_eq!(status_line(goal, 24), " ◆ Goal (step 1/9): B...");
    }

    #[test]
    fn extension_footer_truncates_one_line_at_grapheme_boundaries() {
        assert_eq!(status_line("a bcdefghij", 8), "a bcd...");
        assert_eq!(status_line("界界界", 4), "...");
        assert_eq!(
            status_line("\x1b[31m界ABCD\x1b[0m", 5),
            "\x1b[31m界\x1b[0m..."
        );
        assert_eq!(status_line("A", 1), "A");
    }

    #[test]
    fn a_draft_never_sends_its_control_characters_to_the_terminal() {
        let text = "a\x1b]0;PWNED\x07b\x1b[2Jc\u{9b}1;1Hd\re";
        for cursor in [0, 1, 2, text.len()] {
            let mut out = Vec::new();
            Layout::new(text, cursor, 40, &Pastes::default())
                .draw_contents(text, cursor, 42, 20, &Widgets::default(), 0, &mut 0, None, &mut out)
                .unwrap();
            let out = String::from_utf8(out).unwrap();
            for sequence in ["\x1b]0", "\x07", "\x1b[2J", "\u{9b}", "\re"] {
                assert!(!out.contains(sequence), "{sequence:?} at {cursor}: {out:?}");
            }
            assert!(out.contains("PWNED"), "{out:?}");
        }
    }

    #[test]
    fn a_narrowed_window_finds_the_top_of_the_box_it_drew_wider() {
        let mut out = Vec::new();
        let mut frame = Layout::new("hello", 5, 100, &Pastes::default())
            .draw_contents("hello", 5, 100, 20, &Widgets::default(), 0, &mut 0, None, &mut out)
            .unwrap()
            .0;
        assert_eq!(frame.cursor_row, 1);
        // The 100-cell border now wraps onto three rows of 45.
        frame.narrowed(45);
        assert_eq!(frame.cursor_row, 3);
    }

    #[test]
    fn a_narrowed_box_keeps_its_last_row_where_it_was() {
        let draw = |width: usize, frame: &mut Frame| {
            let mut out = Vec::new();
            Layout::new("hello", 5, width, &Pastes::default())
                .draw("hello", 5, width, 20, &Widgets::default(), 0, frame, &mut 0, None, false, &mut out)
                .unwrap();
            String::from_utf8(out).unwrap()
        };
        let mut frame = Frame::default();
        // No spaces after the draft: they would wrap onto rows of their own.
        assert!(draw(100, &mut frame).contains("\x1b[7m \x1b[0m\r\n"));
        // Both borders wrap onto three rows of 45, the draft stays on one.
        frame.narrowed(45);
        assert_eq!((frame.rows, frame.cursor_row), (7, 3));
        assert!(draw(45, &mut frame).contains("\x1b[J\r\r\n\r\n\r\n\r\n─"));
        assert_eq!((frame.rows, frame.cursor_row), (7, 5));
        // The rows of a reply take the place of the empty ones.
        let mut frame = frame.after_output(b"\r\x1b[1A\x1b[Jone\ntwo\nthree\nfour\n");
        draw(45, &mut frame);
        assert_eq!(frame.rows, 4);
        let mut frame = frame.after_output(b"one\ntwo\n");
        draw(45, &mut frame);
        assert_eq!(frame.rows, 3);
    }

    #[test]
    fn a_redraw_never_erases_from_the_top_left_corner() {
        // tmux keeps a copy of the whole screen in its scrollback each time that happens.
        let mut frame = Frame::default();
        for up in ["\r", "\r\x1b[2A"] {
            let mut out = Vec::new();
            frame.clear(&mut out).unwrap();
            let out = String::from_utf8(out).unwrap();
            assert_eq!(out, format!("{up}\x1b[K\x1b[C\x1b[J\r"));
            frame.cursor_row = 2;
        }
        let mut paint = Vec::new();
        push_output(&mut paint, "é\r\x1b[9A\x1b[Jnew\r\x1b[Jend".as_bytes());
        assert_eq!(String::from_utf8(paint).unwrap(), "é\r\x1b[9A\x1b[K\x1b[C\x1b[J\rnew\r\x1b[K\x1b[C\x1b[J\rend");
    }

    #[test]
    fn wraps_at_word_boundaries_and_counts_display_cells() {
        let text = "a 界界\ne\u{301}🐈x";
        let layout = Layout::new(text, 0, 4, &Pastes::default());
        assert_eq!(
            layout
                .rows
                .iter()
                .map(|r| &text[r.clone()])
                .collect::<Vec<_>>(),
            ["a ", "界界", "e\u{301}🐈x"]
        );
    }

    #[test]
    fn vertical_column_tracks_clamping_across_resizes() {
        // Derived from the same-line, different-line, and rewrapped-line cases in Pi 1.0.
        let pastes = Pastes::default();
        let check = |text: &str, mut cursor: usize, steps: &[(usize, bool, usize)]| {
            let mut preferred = None;
            for &(width, up, expected) in steps {
                cursor = Layout::new(text, cursor, width, &pastes).vertical(
                    text,
                    cursor,
                    if up { -1 } else { 1 },
                    &mut preferred,
                    &pastes,
                );
                assert_eq!(cursor, expected, "width {width}, up {up}");
            }
        };
        check(
            "12345678901234567890\n\n12345678901234567890",
            37,
            &[
                (79, true, 21),
                (79, true, 15),
                (11, false, 21),
                (11, false, 26),
            ],
        );
        check(
            "short\n12345678901234567890",
            21,
            &[(79, true, 5), (9, false, 14), (9, true, 5), (79, false, 21)],
        );
        check(
            "abcdefghijklmnopqr\n123456789012345678",
            18,
            &[(9, false, 27), (79, true, 8), (79, false, 27)],
        );
    }

    #[test]
    fn vertical_ignores_a_snap_saved_for_replaced_text() {
        let pastes = Pastes::default();
        // Up from column 1 lands inside the emoji and saves that emoji's start byte, 6.
        let long = "hello \u{1f408}\nabcdefg";
        let cursor = long.len();
        // Byte 6 is past the end of the first and inside a character of the second.
        for replaced in ["a\nb", "abcde\u{754c}\nx"] {
            let mut position = None;
            Layout::new(long, cursor, 40, &pastes).vertical(long, cursor, -1, &mut position, &pastes);
            assert!(position.as_ref().unwrap().snapped_from.is_some());
            Layout::new(replaced, 0, 40, &pastes).vertical(replaced, 0, 1, &mut position, &pastes);
        }
    }

    // Pi 1.0's editor.test.ts exercises repeated Up across a wrapped second line.
    #[test]
    fn moves_through_every_wrapped_row_and_clamps_across_empty_rows() {
        let pastes = Pastes::default();
        for (text, width, positions) in [
            ("short\n123456789012345678901234567890", 14, vec![22, 8, 2]),
            ("abcdefghij\n\nabcdefghij", 14, vec![11, 10]),
        ] {
            let mut cursor = text.len();
            let mut preferred = None;
            for expected in positions {
                cursor = Layout::new(text, cursor, width, &pastes).vertical(
                    text,
                    cursor,
                    -1,
                    &mut preferred,
                    &pastes,
                );
                assert_eq!(cursor, expected);
            }
        }
    }

    #[test]
    fn append_below_margin_reserves_breathing_rows_and_cursor_return() {
        let layout = Layout::new("", 0, 78, &Pastes::default());
        let mut widgets = Widgets::new(
            &json::JsonValue::Null,
            80,
            &[" ~/repo".to_owned(), " $0.000".to_owned()],
        );
        widgets.append_below_margin(1);
        assert_eq!(widgets.height(24), 3);

        let mut out = Vec::new();
        let mut frame = Frame::default();
        let mut scroll = 0;
        layout
            .draw("", 0, 80, 24, &widgets, 1, &mut frame, &mut scroll, None, true, &mut out)
            .unwrap();
        let rendered = String::from_utf8(out).unwrap();
        // 1 bottom border + 2 footer lines + 1 breathing row = 4 rows up, 1 column right
        assert!(rendered.contains("\x1b[4A\r\x1b[1C"), "{rendered:?}");
    }
}
