//! Word wrapping by terminal cells, preserving grapheme clusters, SGR styles and hyperlinks.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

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
        let w = crate::width::grapheme_width(segment);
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
            cells = crate::width::visible_width(&segment[start - pos..]);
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
        if let Some(rest) = sequence.strip_prefix("\x1b]8;;") {
            let url = rest
                .strip_suffix("\x1b\\")
                .or_else(|| rest.strip_suffix('\x07'))
                .unwrap_or(rest);
            if url.is_empty() {
                self.0.remove(&u16::MAX);
            } else {
                self.0.insert(u16::MAX, sequence.to_owned());
            }
            return;
        }
        // Other OSC/APC sequences (titles, OSC 133 markers, graphics
        // responses) are zero-width and carry no SGR state.
        if sequence.starts_with("\x1b]") || sequence.starts_with("\x1b_") {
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
        regex_lite::Regex::new(
            r"\x1b\]8;;[^\x00-\x1f\x7f]*\x1b\\|\x1b\]8;;[^\x00-\x1f\x7f]*\x07|\x1b\][^\x00-\x1f\x7f]*\x1b\\|\x1b\][^\x00-\x1f\x7f]*\x07|\x1b_[^\x00-\x1f\x7f]*\x1b\\|\x1b_[^\x00-\x1f\x7f]*\x07|\x1b\[[0-9;:]*m",
        )
        .unwrap()
    });
    &CONTROLS
}

/// Pi treats runs of ASCII spaces and runs of word characters as separate tokens.
fn standalone_token(segment: &str) -> bool {
    use icu_properties::{props::Script, script::ScriptWithExtensions};
    if segment.is_ascii() {
        return false;
    }
    let scripts = ScriptWithExtensions::new();
    segment.chars().any(|c| {
        [
            Script::Han,
            Script::Hiragana,
            Script::Katakana,
            Script::Hangul,
            Script::Bopomofo,
        ]
        .into_iter()
        .any(|script| scripts.has_script(c, script))
    })
}

fn wrap_plain_display(rows: &mut Vec<Range<usize>>, line: &str, offset: usize, width: usize) {
    if crate::width::visible_width(line) <= width {
        rows.push(offset..offset + line.len());
        return;
    }
    let mut push = |start: usize, end: usize| {
        let text = line[start..end].trim_end_matches(pi_port::ecmascript_whitespace);
        rows.push(offset + start..offset + start + text.len());
    };
    let mut segments = line.grapheme_indices(true).peekable();
    let (mut start, mut end, mut cells) = (0, 0, 0);
    while let Some((at, first)) = segments.next() {
        let mut token_cells = crate::width::grapheme_width(first);
        if !standalone_token(first) {
            while let Some(&(_, next)) = segments.peek() {
                if (first == " ") != (next == " ") || standalone_token(next) {
                    break;
                }
                token_cells += crate::width::grapheme_width(next);
                segments.next();
            }
        }
        let token_end = segments.peek().map_or(line.len(), |&(i, _)| i);
        let token = &line[at..token_end];
        let whitespace = token.chars().all(pi_port::ecmascript_whitespace);
        if token_cells > width && !whitespace {
            if start < end {
                push(start, end);
            }
            start = at;
            cells = 0;
            for (i, grapheme) in token.grapheme_indices(true) {
                let size = crate::width::grapheme_width(grapheme);
                if cells + size > width {
                    push(start, at + i);
                    start = at + i;
                    cells = 0;
                }
                cells += size;
            }
        } else if cells > 0 && cells + token_cells > width {
            push(start, end);
            start = if whitespace { token_end } else { at };
            cells = if whitespace { 0 } else { token_cells };
        } else {
            cells += token_cells;
        }
        end = token_end;
    }
    if start < end {
        push(start, end);
    }
}

fn plain_rows(text: &str, width: usize, trim_wrapped: bool) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    loop {
        let rest = &text[start..];
        let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
        let line = &rest[..end];
        if trim_wrapped {
            wrap_plain_display(&mut rows, line, start, width);
        } else {
            wrap_line(
                &mut rows,
                line,
                start,
                width,
                &mut line.grapheme_indices(true),
            );
        }
        if end == rest.len() {
            break;
        }
        let separator = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1
        };
        start += end + separator;
    }
    rows
}

pub fn display_rows(text: &str, width: usize) -> Vec<DisplayRow> {
    if !text.contains('\x1b') {
        return plain_rows(text, width, true)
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
    for range in plain_rows(&plain, width, false) {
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
        if let Some(open) = style.0.get(&u16::MAX) {
            // Close with the same terminator the link opened with (Pi
            // preserves BEL vs ST when re-emitting wrapped links).
            if open.ends_with('\x07') {
                row.push_str("\x1b]8;;\x07");
            } else {
                row.push_str("\x1b]8;;\x1b\\");
            }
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

    // Pi regression-regional-indicator-width.test.ts: an isolated flag
    // half is 2 cells, so this 10-cell line wraps at width 9.
    #[test]
    fn isolated_regional_indicator_wraps_as_two_cells() {
        let text = "      - 🇨";
        let rows = display_rows(text, 9);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text(text), "      -");
        assert_eq!(rows[1].text(text), "🇨");
        assert_eq!(crate::width::visible_width("🇨🇳"), 2);
    }

    // Pi tab-width.test.ts / visible-width cases: a raw tab is 3 cells.
    #[test]
    fn raw_tab_counts_three_cells_when_wrapping() {
        let text = "out 192M\t.pi";
        let rows = display_rows(text, 10);
        assert!(rows.len() > 1);
        for row in &rows {
            assert!(crate::width::visible_width(row.text(text)) <= 10);
        }
        assert_eq!(crate::width::visible_width("\ta"), 4);
    }

    // Pi wrap-ansi.test.ts OSC 8 cases with BEL terminators (OAuth style):
    // each wrapped row reopens and closes with BEL, never ST.
    #[test]
    fn bel_hyperlink_reopens_and_closes_with_bel_on_each_row() {
        let url = "https://example.com";
        let open = format!("\x1b]8;;{url}\x07");
        let text = format!("{open}0123456789\x1b]8;;\x07");
        let rows = display_rows(&text, 6);
        assert!(rows.len() > 1);
        for row in &rows {
            let rendered = row.text(&text);
            assert!(rendered.contains(&open), "{rendered:?}");
            assert!(!rendered.contains("\x1b]8;;\x1b\\"), "{rendered:?}");
        }
        for row in &rows[..rows.len() - 1] {
            assert!(row.text(&text).ends_with("\x1b]8;;\x07"));
        }
    }

    // Pi visible-width cases: OSC 133 / APC sequences are zero-width.
    #[test]
    fn osc_and_apc_sequences_do_not_count_toward_row_width() {
        let text = "\x1b]133;A\x07hello\x1b]133;B\x07";
        let rows = display_rows(text, 80);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text(text), text);
        let wrapped = display_rows("\x1b_pi:c\x07cursor0123", 6);
        assert_eq!(wrapped.len(), 2);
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
