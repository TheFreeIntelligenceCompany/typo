//! Word wrapping by terminal cells, preserving grapheme clusters, SGR styles and hyperlinks.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(crate) fn wrap_line<'a>(
    rows: &mut Vec<Range<usize>>,
    line: &'a str,
    offset: usize,
    width: usize,
    units: &mut dyn Iterator<Item = (usize, &'a str)>,
) {
    let mut start = offset;
    let mut cells = 0;
    let mut last_space = None;
    let mut previous_space = false;
    for (pos, segment) in units {
        let pos = offset + pos;
        let w = UnicodeWidthStr::width(segment);
        let space = segment.chars().all(char::is_whitespace);
        if previous_space && !space {
            last_space = Some((pos, cells));
        }
        if cells + w > width && pos > start {
            let (end, used) = last_space
                .filter(|&(end, used)| end > start && cells - used + w <= width)
                .unwrap_or((pos, cells));
            rows.push(start..end);
            start = end;
            cells -= used;
            last_space = None;
        }

        if w > width && segment.starts_with("[paste #") {
            // Start the oversized marker on a fresh row. Only its visual
            // representation splits; horizontal edits still treat it as one unit.
            wrap_line(
                rows,
                segment,
                pos,
                width,
                &mut segment.grapheme_indices(true),
            );
            start = rows.pop().expect("wrap_line always emits a row").start;
            cells = UnicodeWidthStr::width(&segment[start - pos..]);
            last_space = None;
        } else {
            cells += w;
        }
        previous_space = space;
    }
    rows.push(start..offset + line.len());
}

pub enum DisplayRow {
    Plain(Range<usize>),
    Styled(String),
}
impl DisplayRow {
    pub fn text<'a>(&'a self, source: &'a str) -> &'a str {
        match self {
            Self::Plain(range) => &source[range.clone()],
            Self::Styled(text) => text,
        }
    }
}

// Track current attributes rather than replaying every earlier SGR sequence
// at the start of a scrolled row. Resets can target a single attribute.
#[derive(Default)]
struct Styles(std::collections::BTreeMap<u16, String>);
impl Styles {
    fn apply(&mut self, sequence: &str) {
        if let Some(url) = sequence
            .strip_prefix("\x1b]8;;")
            .and_then(|s| s.strip_suffix("\x1b\\"))
        {
            if url.is_empty() {
                self.0.remove(&u16::MAX);
            } else {
                self.0.insert(u16::MAX, sequence.to_owned());
            }
            return;
        }
        let params = &sequence[2..sequence.len() - 1];
        let mut tokens = params.split(';').peekable();
        while let Some(param) = tokens.next() {
            let code = if param.is_empty() {
                0
            } else if let Ok(code) = param.split(':').next().unwrap_or("").parse::<u16>() {
                code
            } else {
                continue;
            };
            let mut value = param.to_owned();
            if matches!(code, 38 | 48 | 58)
                && !param.contains(':')
                && let Some(mode) = tokens.next()
            {
                value.push(';');
                value.push_str(mode);
                for component in tokens.by_ref().take(match mode {
                    "2" => 3,
                    "5" => 1,
                    _ => 0,
                }) {
                    value.push(';');
                    value.push_str(component);
                }
            }
            let (attr, active) = match code {
                0 => {
                    self.0.retain(|attr, _| *attr == u16::MAX);
                    continue;
                }
                22 => {
                    self.0.remove(&1);
                    self.0.remove(&2);
                    continue;
                }
                23 => (3, false),
                24 => (4, false),
                25 => (5, false),
                27 => (7, false),
                28 => (8, false),
                29 => (9, false),
                30..=38 | 90..=97 => (38, true),
                39 => (38, false),
                40..=48 | 100..=107 => (48, true),
                49 => (48, false),
                59 => (58, false),
                6 => (5, true),
                21 => (4, true),
                1..=5 | 7..=9 | 58 => (code, true),
                _ => continue,
            };
            if active {
                self.0.insert(attr, format!("\x1b[{value}m"));
            } else {
                self.0.remove(&attr);
            }
        }
    }
}
pub(crate) fn display_controls() -> &'static regex_lite::Regex {
    static CONTROLS: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r"\x1b\[[0-9;:]*m|\x1b\]8;;[^\x00-\x1f\x7f]*\x1b\\").unwrap()
    });
    &CONTROLS
}

fn plain_rows(text: &str, width: usize) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        wrap_line(
            &mut rows,
            line,
            start,
            width,
            &mut line.grapheme_indices(true),
        );
        start += line.len() + 1;
    }
    rows
}

pub fn display_rows(text: &str, width: usize) -> Vec<DisplayRow> {
    if !text.contains('\x1b') {
        return plain_rows(text, width)
            .into_iter()
            .map(DisplayRow::Plain)
            .collect();
    }
    let mut plain = String::with_capacity(text.len());
    let mut controls = Vec::new();
    let mut from = 0;
    for style in display_controls().find_iter(text) {
        plain.push_str(&text[from..style.start()]);
        controls.push((plain.len(), style.as_str()));
        from = style.end();
    }
    plain.push_str(&text[from..]);
    let mut controls = controls.into_iter().peekable();
    let mut style = Styles::default();
    let mut result = Vec::new();
    for range in plain_rows(&plain, width) {
        let mut row: String = style.0.values().map(String::as_str).collect();
        let mut pos = range.start;
        while let Some(&(at, seq)) = controls.peek()
            && at <= range.end
        {
            if at >= pos {
                row.push_str(&plain[pos..at]);
                pos = at;
            }
            row.push_str(seq);
            style.apply(seq);
            controls.next();
        }
        row.push_str(&plain[pos..range.end]);
        if style.0.contains_key(&u16::MAX) {
            row.push_str("\x1b]8;;\x1b\\");
        }
        if style.0.keys().any(|key| *key != u16::MAX) {
            row.push_str("\x1b[0m");
        }
        result.push(DisplayRow::Styled(row));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plugin_colors_wrap_at_visible_columns_and_resume_on_scrolled_rows() {
        let text = "\x1b[38;2;1;2;3mAB界C\x1b[39mD";
        let rows = display_rows(text, 4);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text(text), "\x1b[38;2;1;2;3mAB界\x1b[0m");
        assert_eq!(rows[1].text(text), "\x1b[38;2;1;2;3mC\x1b[39mD");
    }

    #[test]
    fn each_wrapped_link_row_has_a_complete_hyperlink() {
        let open = "\x1b]8;;https://example.org\x1b\\";
        let close = "\x1b]8;;\x1b\\";
        let text = format!("{open}AB界C{close}");
        let rows = display_rows(&text, 4);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text(&text), format!("{open}AB界{close}"));
        assert_eq!(rows[1].text(&text), format!("{open}C{close}"));
    }
}
