//! Fullscreen transcript search primitives.
//!
//! This mirrors Pi 1.0.0 `packages/tui/src/alt-screen-search.ts`: it builds a
//! searchable transcript from the rendered rows (without terminal styling),
//! folds whitespace between words and rows into one separator, and maps each
//! matching text span back to terminal cells for highlighting.

use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchSegment {
    pub(crate) row: usize,
    pub(crate) start_col: usize,
    pub(crate) end_col: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchMatch {
    pub(crate) segments: Vec<SearchSegment>,
}

impl SearchMatch {
    pub(crate) fn key(&self) -> Option<(usize, usize, usize, usize)> {
        let first = self.segments.first()?;
        let last = self.segments.last()?;
        Some((first.row, first.start_col, last.row, last.end_col))
    }
}

#[derive(Clone, Debug)]
struct SourceSpan {
    text_start: usize,
    text_end: usize,
    row: usize,
    start_col: usize,
    end_col: usize,
}

#[derive(Clone, Debug, Default)]
struct SearchCorpus {
    text: String,
    spans: Vec<SourceSpan>,
}

/// Index cached by the fullscreen viewport.
///
/// `search` returns `changed` when either the rendered rows or the normalized
/// query differ from the previous call, matching `AltScreenSearchIndex`.
#[derive(Default)]
pub(crate) struct AltScreenSearchIndex {
    source: Vec<String>,
    corpus: SearchCorpus,
    query: String,
    matches: Vec<SearchMatch>,
}

pub(crate) struct SearchResult {
    pub(crate) matches: Vec<SearchMatch>,
    pub(crate) changed: bool,
}

pub(crate) fn strip_terminal_sequences(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut pos = 0;
    while pos < text.len() {
        if text.as_bytes()[pos] == 0x1b {
            let length = crate::wrap::ansi_code_length(text, pos);
            if length > 0 {
                pos += length;
                continue;
            }
        }
        let character = text[pos..].chars().next().unwrap();
        output.push(character);
        pos += character.len_utf8();
    }
    output
}

fn is_printable_ascii(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, 0x20..=0x7e))
}

fn is_whitespace(segment: &str) -> bool {
    !segment.is_empty() && segment.chars().all(char::is_whitespace)
}

fn push_separator(corpus: &mut SearchCorpus) {
    if !corpus.text.ends_with(' ') {
        corpus.text.push(' ');
    }
}

fn append_source_span(
    corpus: &mut SearchCorpus,
    row: usize,
    text_start: usize,
    text_end: usize,
    start_col: usize,
    end_col: usize,
) {
    if text_start < text_end {
        corpus.spans.push(SourceSpan { text_start, text_end, row, start_col, end_col });
    }
}

fn build_search_corpus(lines: &[String]) -> SearchCorpus {
    let mut corpus = SearchCorpus::default();
    let mut pending_separator = false;
    for (row, raw_line) in lines.iter().enumerate() {
        let line = strip_terminal_sequences(raw_line);
        if line.is_empty() {
            continue;
        }
        if is_printable_ascii(&line) {
            let bytes = line.as_bytes();
            let mut index = 0;
            let mut column = 0;
            while index < bytes.len() {
                if bytes[index] == b' ' {
                    if !corpus.text.is_empty() {
                        pending_separator = true;
                    }
                    column += 1;
                    index += 1;
                    continue;
                }
                let start = index;
                while index < bytes.len() && bytes[index] != b' ' {
                    index += 1;
                    column += 1;
                }
                if pending_separator && !corpus.text.is_empty() {
                    push_separator(&mut corpus);
                }
                pending_separator = false;
                let text_start = corpus.text.len();
                corpus.text.push_str(&line[start..index]);
                let text_end = corpus.text.len();
                append_source_span(
                    &mut corpus,
                    row,
                    text_start,
                    text_end,
                    column - (index - start),
                    column,
                );
            }
            if !corpus.text.is_empty() {
                pending_separator = true;
            }
            continue;
        }

        let mut column = 0;
        for grapheme in line.graphemes(true) {
            let width = crate::width::grapheme_width(grapheme);
            if is_whitespace(grapheme) {
                if !corpus.text.is_empty() {
                    pending_separator = true;
                }
                column += width;
                continue;
            }
            if pending_separator && !corpus.text.is_empty() {
                push_separator(&mut corpus);
            }
            pending_separator = false;
            let text_start = corpus.text.len();
            corpus.text.push_str(grapheme);
            let text_end = corpus.text.len();
            append_source_span(&mut corpus, row, text_start, text_end, column, column + width);
            column += width;
        }
        if !corpus.text.is_empty() {
            pending_separator = true;
        }
    }
    corpus
}

fn normalize_search_query(query: &str) -> String {
    let mut normalized = String::with_capacity(query.len());
    let mut pending_separator = false;
    for character in query.chars() {
        if character.is_whitespace() {
            pending_separator = true;
            continue;
        }
        if pending_separator && !normalized.is_empty() {
            normalized.push(' ');
        }
        pending_separator = false;
        normalized.push(character);
    }
    normalized
}

/// Unicode simple case folding, close to the `u`/`i` flags on upstream's
/// search regexp. Lower-casing alone misses the case-folded variants below;
/// multi-character lower-case expansions stay unfolded because simple folding
/// never expands one source character into several search characters.
fn simple_case_fold(character: char) -> char {
    match character {
        '\u{00B5}' => '\u{03BC}', // micro sign -> Greek small mu
        '\u{017F}' => 's',         // long s
        '\u{0345}' => '\u{03B9}', // combining Greek ypogegrammeni
        '\u{03C2}' => '\u{03C3}', // final sigma
        '\u{03D0}' => '\u{03B2}',
        '\u{03D1}' => '\u{03B8}',
        '\u{03D5}' => '\u{03C6}',
        '\u{03D6}' => '\u{03C0}',
        '\u{03F0}' => '\u{03BA}',
        '\u{03F1}' => '\u{03C1}',
        '\u{03F5}' => '\u{03B5}',
        '\u{1E9B}' => '\u{1E61}',
        '\u{1FBE}' => '\u{03B9}',
        _ => {
            let mut lower = character.to_lowercase();
            let first = lower.next().unwrap_or(character);
            if lower.next().is_some() {
                character
            } else {
                first
            }
        }
    }
}

/// Fold one character while recording the original byte span for every folded
/// byte. This keeps highlight columns anchored to the original rendered text.
fn fold_with_map(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len());
    for (start, character) in text.char_indices() {
        let end = start + character.len_utf8();
        let lower = simple_case_fold(character);
        for _ in 0..lower.len_utf8() {
            map.push((start, end));
        }
        folded.push(lower);
    }
    (folded, map)
}

fn find_matches_in_corpus(corpus: &SearchCorpus, normalized_query: &str) -> Vec<SearchMatch> {
    if normalized_query.is_empty() || corpus.text.is_empty() {
        return Vec::new();
    }
    let (folded_text, folded_map) = fold_with_map(&corpus.text);
    let (folded_query, _) = fold_with_map(normalized_query);
    if folded_query.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    let mut search_from = 0;
    while search_from <= folded_text.len() {
        let Some(relative) = folded_text[search_from..].find(&folded_query) else {
            break;
        };
        let start = search_from + relative;
        let end = start + folded_query.len();
        search_from = end;

        let Some((source_start, _)) = folded_map.get(start) else {
            continue;
        };
        let Some((_, source_end)) = folded_map.get(end.saturating_sub(1)) else {
            continue;
        };
        let source_start = *source_start;
        let source_end = *source_end;

        let mut segments: Vec<SearchSegment> = Vec::new();
        for span in &corpus.spans {
            if span.text_end <= source_start {
                continue;
            }
            if span.text_start >= source_end {
                break;
            }
            let segment_start = if span.text_start >= source_start {
                span.start_col
            } else {
                span.start_col
                    + crate::width::visible_width(&corpus.text[span.text_start..source_start])
            };
            let segment_end = if span.text_end <= source_end {
                span.end_col
            } else {
                span.start_col
                    + crate::width::visible_width(&corpus.text[span.text_start..source_end])
            };
            if segment_start >= segment_end {
                continue;
            }
            if let Some(last) = segments.last_mut()
                && last.row == span.row
                && segment_start <= last.end_col
            {
                last.end_col = last.end_col.max(segment_end);
                continue;
            }
            segments.push(SearchSegment {
                row: span.row,
                start_col: segment_start,
                end_col: segment_end,
            });
        }
        if !segments.is_empty() {
            matches.push(SearchMatch { segments });
        }
    }
    matches
}

/// Test helper mirroring upstream `findAltScreenSearchMatches(lines, query)`.
#[cfg(test)]
pub(crate) fn find_matches(lines: &[&str], query: &str) -> Vec<SearchMatch> {
    let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    find_matches_in_corpus(&build_search_corpus(&lines), &normalize_search_query(query))
}

impl AltScreenSearchIndex {
    pub(crate) fn search(&mut self, lines: &[String], query: &str) -> SearchResult {
        let normalized = normalize_search_query(query);
        let source_changed = self.source.len() != lines.len()
            || self.source.iter().zip(lines).any(|(old, new)| old != new);
        if source_changed {
            self.source = lines.to_vec();
            self.corpus = build_search_corpus(&self.source);
        }
        let changed = source_changed || self.query != normalized;
        if changed {
            self.query = normalized;
            self.matches = find_matches_in_corpus(&self.corpus, &self.query);
        }
        SearchResult { matches: self.matches.clone(), changed }
    }
}

/// Styled overlay control geometry. Columns are relative to the overlay's
/// bottom border row: `(start, end)` is a half-open span.
#[derive(Clone, Debug, Default)]
pub(crate) struct SearchOverlay {
    pub(crate) lines: Vec<String>,
    pub(crate) previous_button: Option<(usize, usize)>,
    pub(crate) next_button: Option<(usize, usize)>,
}

impl SearchOverlay {
    pub(crate) fn navigation_direction(&self, row: usize, col: usize) -> Option<bool> {
        if row != self.lines.len().saturating_sub(1) {
            return None;
        }
        if self.previous_button.is_some_and(|(start, end)| col >= start && col < end) {
            return Some(false);
        }
        if self.next_button.is_some_and(|(start, end)| col >= start && col < end) {
            return Some(true);
        }
        None
    }
}

fn truncate_plain(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut output = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let grapheme_width = crate::width::grapheme_width(grapheme);
        if used + grapheme_width > width {
            break;
        }
        output.push_str(grapheme);
        used += grapheme_width;
    }
    output
}

/// Slice plain text by terminal columns. Search input values contain no ANSI
/// sequences, so this only needs grapheme widths.
fn slice_plain_columns(text: &str, start_col: usize, length: usize) -> String {
    if length == 0 {
        return String::new();
    }
    let end_col = start_col + length;
    let mut output = String::new();
    let mut column = 0;
    for grapheme in text.graphemes(true) {
        let width = crate::width::grapheme_width(grapheme);
        if column >= start_col && column + width <= end_col {
            output.push_str(grapheme);
        }
        column += width;
        if column >= end_col {
            break;
        }
    }
    output
}

fn render_input_line(value: &str, cursor: usize, total_width: usize) -> String {
    // The search prompt is a single space.
    if total_width == 0 {
        return String::new();
    }
    let width = total_width.max(1);
    let available = width.saturating_sub(1);
    if available == 0 {
        return " ".to_owned();
    }
    if value.is_empty() {
        let placeholder = truncate_plain("Find in transcript", available);
        let mut graphemes = placeholder.graphemes(true);
        let at_cursor = graphemes.next().unwrap_or(" ");
        let after_cursor = graphemes.as_str();
        let painted = format!(
            " \x1b[7m\x1b[2m{at_cursor}\x1b[22m\x1b[27m\x1b[2m{after_cursor}\x1b[22m"
        );
        let used = 1 + crate::width::visible_width(&placeholder);
        return format!("{painted}{}", " ".repeat(width.saturating_sub(used)));
    }

    let cursor = cursor.min(value.len());
    let total = crate::width::visible_width(value);
    let (window, cursor_display) = if total < available {
        (value.to_owned(), cursor)
    } else {
        let scroll_width = if cursor == value.len() {
            available.saturating_sub(1)
        } else {
            available
        };
        let cursor_col = crate::width::visible_width(&value[..cursor]);
        let half = scroll_width / 2;
        let start_col = if cursor_col < half {
            0
        } else if cursor_col > total.saturating_sub(half) {
            total.saturating_sub(scroll_width)
        } else {
            cursor_col.saturating_sub(half)
        };
        let before = slice_plain_columns(value, start_col, cursor_col.saturating_sub(start_col));
        (
            slice_plain_columns(value, start_col, scroll_width),
            before.len(),
        )
    };

    let cursor_display = cursor_display.min(window.len());
    let before = &window[..cursor_display];
    let tail = &window[cursor_display..];
    let at_cursor = tail.graphemes(true).next().unwrap_or(" ");
    let after = &tail[at_cursor.len().min(tail.len())..];
    let text = format!(" {before}\x1b[7m{at_cursor}\x1b[27m{after}");
    let used = crate::width::visible_width(&text);
    format!("{text}{}", " ".repeat(width.saturating_sub(used)))
}

/// Render the search panel at `width`, matching `AltScreenSearchComponent`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_search_overlay(
    width: usize,
    query: &str,
    cursor: usize,
    selected: Option<usize>,
    result_count: usize,
    previous_label: &str,
    next_label: &str,
    hovered_next: Option<bool>,
    button_prefix: &str,
    button_suffix: &str,
    button_hover_prefix: &str,
    button_hover_suffix: &str,
) -> SearchOverlay {
    if width == 0 {
        return SearchOverlay::default();
    }
    if width == 1 {
        return SearchOverlay {
            lines: vec!["┌".to_owned(), "│".to_owned(), "└".to_owned()],
            ..SearchOverlay::default()
        };
    }
    let inner_width = width - 2;
    let result = if query.is_empty() {
        String::new()
    } else if result_count == 0 {
        "No matches".to_owned()
    } else {
        format!("{}/{}", selected.map_or(0, |index| index + 1), result_count)
    };
    let result_space = inner_width.saturating_sub(3);
    let visible_result = truncate_plain(&result, result_space);
    let result_text = if visible_result.is_empty() {
        String::new()
    } else {
        format!("\x1b[2m {visible_result} \x1b[22m")
    };
    let result_width = crate::width::visible_width(&result_text);
    let input_width = inner_width.saturating_sub(result_width);
    let input_line = render_input_line(query, cursor, input_width);
    let input_padding = " ".repeat(input_width.saturating_sub(crate::width::visible_width(&input_line)));
    let top_line = format!("│{input_line}{input_padding}{result_text}│");

    let mut previous_button = format!("↑ {previous_label}");
    let mut next_button = format!("↓ {next_label}");
    let mut separator = " · ";
    let outer_gap_width = 1;
    let available_controls_width = inner_width.saturating_sub(outer_gap_width * 2 + 1);
    let mut controls_width = crate::width::visible_width(&previous_button)
        + crate::width::visible_width(separator)
        + crate::width::visible_width(&next_button);
    if controls_width > available_controls_width {
        previous_button = "↑".to_owned();
        next_button = "↓".to_owned();
        separator = " ";
        controls_width = crate::width::visible_width(&previous_button)
            + crate::width::visible_width(separator)
            + crate::width::visible_width(&next_button);
    }
    let show_buttons = controls_width <= available_controls_width;
    let style_button = |text: &str, hovered: bool| {
        if hovered {
            format!("{button_hover_prefix}{text}{button_hover_suffix}")
        } else {
            format!("{button_prefix}{text}{button_suffix}")
        }
    };
    let rendered_buttons = if show_buttons {
        format!(
            "{}{}{}",
            style_button(&previous_button, hovered_next == Some(false)),
            separator,
            style_button(&next_button, hovered_next == Some(true))
        )
    } else {
        String::new()
    };
    let outer_gaps_width = if show_buttons { outer_gap_width * 2 } else { 0 };
    let right_rule_width = usize::from(
        !rendered_buttons.is_empty() && inner_width > controls_width + outer_gaps_width,
    );
    let left_rule_width = inner_width
        .saturating_sub(if show_buttons { controls_width } else { 0 })
        .saturating_sub(outer_gaps_width)
        .saturating_sub(right_rule_width);
    let previous_start = 1 + left_rule_width + outer_gap_width;
    let previous_width = crate::width::visible_width(&previous_button);
    let next_start = previous_start + previous_width + crate::width::visible_width(separator);
    let next_width = crate::width::visible_width(&next_button);
    let previous_button_span = show_buttons.then_some((previous_start, previous_start + previous_width));
    let next_button_span = show_buttons.then_some((next_start, next_start + next_width));
    let bottom_line = format!(
        "└{}{}{}{}{}┘",
        "─".repeat(left_rule_width),
        if rendered_buttons.is_empty() { "" } else { " " },
        rendered_buttons,
        if rendered_buttons.is_empty() { "" } else { " " },
        "─".repeat(right_rule_width)
    );

    SearchOverlay {
        lines: vec![
            format!("┌{}┐", "─".repeat(inner_width)),
            top_line,
            bottom_line,
        ],
        previous_button: previous_button_span,
        next_button: next_button_span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_matches_across_rows() {
        let matches = find_matches(&["alpha QUICK", "brown fox"], "quick brown");
        assert_eq!(
            matches,
            vec![SearchMatch {
                segments: vec![
                    SearchSegment { row: 0, start_col: 6, end_col: 11 },
                    SearchSegment { row: 1, start_col: 0, end_col: 5 },
                ],
            }]
        );
    }

    #[test]
    fn strips_ansi_and_maps_wide_graphemes() {
        let matches = find_matches(
            &["\x1b[31mfoo  bar\x1b[0m", "A界🙂e\u{301}Z"],
            "oo   bar\nA界🙂e\u{301}",
        );
        assert_eq!(
            matches,
            vec![SearchMatch {
                segments: vec![
                    SearchSegment { row: 0, start_col: 1, end_col: 3 },
                    SearchSegment { row: 0, start_col: 5, end_col: 8 },
                    SearchSegment { row: 1, start_col: 0, end_col: 6 },
                ],
            }]
        );
    }

    #[test]
    fn matches_unicode_simple_case_fold_variants() {
        let matches = find_matches(&["long ſ word", "ς sigma", "µ micro", "İ dotted"], "s sigma mu i");
        assert_eq!(matches, Vec::new());
        assert_eq!(
            find_matches(&["long ſ word"], "S"),
            vec![SearchMatch {
                segments: vec![SearchSegment {
                    row: 0,
                    start_col: 5,
                    end_col: 6
                }]
            }]
        );
        assert_eq!(find_matches(&["ς sigma"], "σ")[0].segments[0].start_col, 0);
        assert_eq!(find_matches(&["µ micro"], "μ")[0].segments[0].start_col, 0);
        // `İ` has a multi-character lower-case expansion and must not match `i`.
        assert!(find_matches(&["İ dotted"], "i").is_empty());
    }

    #[test]
    fn index_reports_changes_and_reuses_matches() {
        let lines = vec!["alpha QUICK".to_owned(), "brown fox".to_owned()];
        let mut index = AltScreenSearchIndex::default();
        let first = index.search(&lines, "quick brown");
        assert!(first.changed);
        assert_eq!(first.matches.len(), 1);
        let same = index.search(&lines, "quick  brown\n");
        assert!(!same.changed);
        assert_eq!(same.matches, first.matches);
        let changed = index.search(&lines, "brown");
        assert!(changed.changed);
        assert_eq!(changed.matches.len(), 1);
    }

    #[test]
    fn overlay_matches_component_layout() {
        let overlay = render_search_overlay(
            48, "", 0, None, 0, "Shift+Enter", "Enter", None, "", "", "", "",
        );
        assert_eq!(overlay.lines[0], format!("┌{}┐", "─".repeat(46)));
        assert_eq!(
            overlay.lines[1],
            format!(
                "│ \x1b[7m\x1b[2mF\x1b[22m\x1b[27m\x1b[2mind in transcript\x1b[22m{}│",
                " ".repeat(27)
            )
        );
        assert_eq!(
            overlay.lines[2],
            format!("└{} ↑ Shift+Enter · ↓ Enter ─┘", "─".repeat(20))
        );
        assert_eq!(overlay.previous_button, Some((22, 35)));
        assert_eq!(overlay.next_button, Some((38, 45)));
        assert_eq!(overlay.navigation_direction(2, 23), Some(false));
        assert_eq!(overlay.navigation_direction(2, 39), Some(true));
        assert_eq!(overlay.navigation_direction(1, 23), None);
    }

    #[test]
    fn overlay_abbreviates_at_narrow_width() {
        let overlay =
            render_search_overlay(20, "n", 1, Some(0), 2, "Shift+Enter", "Enter", None, "", "", "", "");
        assert!(overlay.lines[2].contains("↑ ↓"));
        assert_eq!(
            overlay.lines[1],
            format!("│ n\x1b[7m \x1b[27m{}\x1b[2m 1/2 \x1b[22m│", " ".repeat(10))
        );
    }
}
