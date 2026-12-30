//! Terminal cell widths matching Pi 1.0.0 `graphemeWidth`/`visibleWidth`
//! (`packages/tui/src/utils.ts`), built on the vendored `unicode-width`.
//!
//! Pi differences from a plain `unicode_width` sum, reproduced here:
//! - a tab occupies 3 cells (editor text expands tabs to spaces before this
//!   point; raw tabs survive in transcript and widget text);
//! - an isolated regional indicator (half a flag, seen mid-stream) is 2
//!   cells, not 1, so wrapping does not drift when the pair completes;
//! - trailing terminal spacing marks that `unicode-width` scores as 0
//!   (notably Myanmar vowel signs) still allocate a cell in terminals.
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn is_regional_indicator(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// Pi `terminalSpacingMarkRegex`: Unicode spacing marks except
/// U+1734/U+302E/U+302F, plus the listed legacy-wcwidth exceptions.
fn is_terminal_spacing(c: char) -> bool {
    if matches!(c, '\u{1734}' | '\u{302e}' | '\u{302f}') {
        return false;
    }
    if matches!(
        c,
        '\u{065f}'
            | '\u{0f7f}'
            | '\u{102b}'
            | '\u{102c}'
            | '\u{1031}'
            | '\u{1033}'..='\u{1035}'
            | '\u{1038}'
            | '\u{103a}'..='\u{103e}'
    ) {
        return true;
    }
    use icu_properties::{CodePointMapData, props::GeneralCategory};
    CodePointMapData::<GeneralCategory>::new().get(c) == GeneralCategory::SpacingMark
}

/// Width of one grapheme cluster in terminal cells, as Pi measures it.
pub(crate) fn grapheme_width(segment: &str) -> usize {
    if matches!(segment.as_bytes(), [0x20..=0x7e]) {
        return 1;
    }
    if segment == "\t" {
        return 3;
    }
    if segment.chars().all(char::is_control) {
        return 0;
    }
    // A cluster made only of spacing marks: Pi counts its code points.
    if segment.chars().all(is_terminal_spacing) {
        return segment.chars().count();
    }
    let mut width = UnicodeWidthStr::width(segment);
    // Isolated regional indicator: unicode-width scores 1, terminals 2.
    // A complete flag pair already scores 2, so this only lifts singles.
    if segment.chars().next().is_some_and(is_regional_indicator) {
        width = width.max(2);
    }
    // Terminal spacing marks scored 0 by unicode-width still take a cell
    // when they trail a base character (Pi's trailing-mark rule).
    for c in segment.chars().skip(1) {
        if is_terminal_spacing(c) && UnicodeWidthChar::width(c) == Some(0) {
            width += 1;
        }
    }
    width
}

/// Normalize text at the drawing boundary, matching Pi `normalizeTerminalOutput`
/// (`packages/tui/src/utils.ts`).
///
/// Thai and Lao AM are represented in some terminals as one precomposed vowel
/// cell. Emit the canonical decomposed cluster instead so the row keeps the
/// width `visible_width` measured. A visible tab occupies the three cells
/// `visible_width` assigns it, but a terminal advances to its next 8-column
/// stop, so expand each tab outside a complete CSI/OSC/APC sequence to three
/// spaces. Tabs inside control payloads stay byte-identical.
pub(crate) fn normalize_terminal_text(text: &str) -> Cow<'_, str> {
    if !(text.contains('\u{0e33}') || text.contains('\u{0eb3}') || text.contains('\t')) {
        return Cow::Borrowed(text);
    }
    let mut normalized = Cow::Borrowed(text);
    if normalized.contains('\u{0e33}') || normalized.contains('\u{0eb3}') {
        let mut decomposed = String::with_capacity(normalized.len());
        for character in normalized.chars() {
            match character {
                '\u{0e33}' => decomposed.push_str("\u{0e4d}\u{0e32}"),
                '\u{0eb3}' => decomposed.push_str("\u{0ecd}\u{0eb2}"),
                other => decomposed.push(other),
            }
        }
        normalized = Cow::Owned(decomposed);
    }
    if !normalized.contains('\t') {
        return normalized;
    }
    let mut out = String::with_capacity(normalized.len());
    let mut pos = 0;
    while pos < normalized.len() {
        if normalized.as_bytes()[pos] == 0x1b {
            let length = crate::wrap::ansi_code_length(&normalized, pos);
            if length > 0 {
                out.push_str(&normalized[pos..pos + length]);
                pos += length;
                continue;
            }
        }
        let character = normalized[pos..].chars().next().unwrap();
        if character == '\t' {
            out.push_str("   ");
        } else {
            out.push(character);
        }
        pos += character.len_utf8();
    }
    Cow::Owned(out)
}

/// Pi ignores complete CSI styling/cursor sequences and OSC/APC controls when measuring a line.
pub(crate) fn visible_width(text: &str) -> usize {
    if text.bytes().all(|byte| matches!(byte, 0x20..=0x7e)) {
        return text.len();
    }
    if text.as_bytes().contains(&0x1b) {
        let plain = without_controls(text);
        if plain.bytes().all(|byte| matches!(byte, 0x20..=0x7e)) {
            return plain.len();
        }
        return plain.graphemes(true).map(grapheme_width).sum();
    }
    text.graphemes(true).map(grapheme_width).sum()
}

/// Where the complete CSI or OSC/APC sequence that starts at `start` ends, if one does.
pub(crate) fn control_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&0x1b) {
        return None;
    }
    match bytes.get(start + 1) {
        Some(b'[') => bytes[start + 2..]
            .iter()
            .position(|b| matches!(b, b'm' | b'G' | b'K' | b'H' | b'J'))
            .map(|i| start + 2 + i + 1),
        Some(b']' | b'_') => (start + 2..bytes.len()).find_map(|i| match bytes[i] {
            0x07 => Some(i + 1),
            0x1b if bytes.get(i + 1) == Some(&b'\\') => Some(i + 2),
            _ => None,
        }),
        _ => None,
    }
}

/// `text` without its complete CSI and OSC/APC sequences: what the pattern
/// `\x1b\[[^mGKHJ]*[mGKHJ]|\x1b[\]_].*?(?:\x07|\x1b\\)` removes. Scanned by hand because
/// every styled row is measured, and the regex engine took seconds on a long message.
fn without_controls(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut plain = String::with_capacity(text.len());
    // `from` is the first byte not yet copied, `at` where the next ESC is looked for.
    let (mut from, mut at) = (0, 0);
    while let Some(found) = bytes[at..].iter().position(|&b| b == 0x1b) {
        let start = at + found;
        if let Some(end) = control_end(bytes, start) {
            plain.push_str(&text[from..start]);
            from = end;
            at = end;
        } else {
            at = start + 1;
        }
    }
    plain.push_str(&text[from..]);
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_are_skipped_exactly_as_the_pattern_did() {
        let pattern = regex_lite::Regex::new(r"(?s:\x1b\[[^mGKHJ]*[mGKHJ]|\x1b[\]_].*?(?:\x07|\x1b\\))").unwrap();
        let pieces = ["\x1b", "[", "]", "_", "m", "K", "\x07", "\\", "a", "31;", "\n", "界", "\u{301}"];
        // Every sequence of five pieces, which covers cut, nested and back-to-back controls.
        for n in 0..pieces.len().pow(5) {
            let text: String = (0..5).map(|i| pieces[n / pieces.len().pow(i) % pieces.len()]).collect();
            assert_eq!(without_controls(&text), pattern.replace_all(&text, ""), "{text:?}");
        }
    }

    #[test]
    #[ignore = "driven by tests/reference/run-node-suite.mjs on the pinned Pi checkout"]
    fn upstream_suite_adapter() {
        let inputs =
            std::fs::read_to_string(std::env::var_os("PI_UPSTREAM_INPUTS").unwrap()).unwrap();
        let inputs = json::parse(&inputs).unwrap();
        let mut results = json::JsonValue::new_array();
        for call in inputs.members() {
            let text = call["args"][0].as_str().unwrap();
            let value: json::JsonValue = match call["op"].as_str().unwrap() {
                "visibleWidth" => visible_width(text).into(),
                "wrapTextWithAnsi" => {
                    let width = call["args"][1].as_usize().unwrap();
                    if text.contains('\x1b') {
                        crate::wrap::wrap_text_with_ansi(text, width).into()
                    } else {
                        crate::display_rows::plain_rows(text, width)
                            .into_iter()
                            .map(|range| &text[range])
                            .collect::<Vec<_>>()
                            .into()
                    }
                }
                op => panic!("unsupported upstream operation {op}"),
            };
            results.push(value).unwrap();
        }
        std::fs::write(
            std::env::var_os("PI_UPSTREAM_OUTPUTS").unwrap(),
            results.dump(),
        )
        .unwrap();
    }

    #[test]
    fn regional_indicators_and_streaming_emoji_match_pi() {
        for cp in 0x1f1e6..=0x1f1ff {
            let c = char::from_u32(cp).unwrap();
            assert_eq!(visible_width(&c.to_string()), 2, "{c}");
        }
        for s in [
            "🇯🇵",
            "🇺🇸",
            "🇬🇧",
            "🇨🇳",
            "🇩🇪",
            "🇫🇷",
            "👍",
            "👍🏻",
            "✅",
            "⚡",
            "⚡️",
            "👨",
            "👨‍💻",
            "🏳️‍🌈",
        ] {
            assert_eq!(visible_width(s), 2, "{s}");
        }
    }

    #[test]
    fn thai_lao_am_decomposes_for_terminal_output_only() {
        assert_eq!(normalize_terminal_text("ำ"), "\u{0e4d}\u{0e32}");
        assert_eq!(normalize_terminal_text("ຳ"), "\u{0ecd}\u{0eb2}");
        assert_eq!(normalize_terminal_text("กำ"), "\u{0e01}\u{0e4d}\u{0e32}");
        assert_eq!(
            normalize_terminal_text("\x1b]8;;a\tb\x07กำ\ttext"),
            "\x1b]8;;a\tb\x07\u{0e01}\u{0e4d}\u{0e32}   text"
        );
        assert_eq!(
            visible_width("ำabc"),
            visible_width(&normalize_terminal_text("ำabc"))
        );
        assert_eq!(
            visible_width("ຳabc"),
            visible_width(&normalize_terminal_text("ຳabc"))
        );
    }

    #[test]
    fn tabs_expand_to_three_cells_but_control_payloads_stay_verbatim() {
        assert_eq!(normalize_terminal_text("a\tb"), "a   b");
        assert_eq!(normalize_terminal_text("\t\t"), "      ");
        let osc = "\x1b]8;;https://example.test/a\tb\x07link\ttext\x1b]8;;\x07";
        assert_eq!(
            normalize_terminal_text(osc),
            "\x1b]8;;https://example.test/a\tb\x07link   text\x1b]8;;\x07"
        );
        let apc = "\x1b_pi:c\tmarker\x07row\tcell";
        assert_eq!(
            normalize_terminal_text(apc),
            "\x1b_pi:c\tmarker\x07row   cell"
        );
        // OSC and APC also end at the two-byte string terminator.
        let osc_st = "\x1b]0;window\ttitle\x1b\\label\ttext";
        assert_eq!(
            normalize_terminal_text(osc_st),
            "\x1b]0;window\ttitle\x1b\\label   text"
        );
        let apc_st = "\x1b_payload\tdata\x1b\\row\tcell";
        assert_eq!(
            normalize_terminal_text(apc_st),
            "\x1b_payload\tdata\x1b\\row   cell"
        );
        assert_eq!(
            normalize_terminal_text("\x1b[38;2;1;2;3m\t\x1b[0m"),
            "\x1b[38;2;1;2;3m   \x1b[0m"
        );
        // An incomplete sequence is not treated as a control; its tab is visible.
        assert_eq!(normalize_terminal_text("\x1b]8;;a\tb"), "\x1b]8;;a   b");
    }

    // Expected values are Pi 1.0.0 `visibleWidth` results, re-verified with
    // the pinned tree's `packages/tui/src/utils.ts` (see width oracle in
    // docs/upstream-tui-extension-parity.md).
    #[test]
    fn pi_visible_width_cases() {
        let cases: &[(&str, usize)] = &[
            ("🇨", 2),
            ("🇨🇳", 2),
            ("      - 🇨", 10),
            ("ab🇨cd", 6),
            ("\t", 3),
            ("a\tb", 5),
            ("र्क", 2),
            ("नेटवर्क", 5),
            ("e\u{301}", 1),
            ("ကာ", 2),
            ("ကို", 1),
            ("ကဳ", 2),
            ("က်", 2),
            ("กำ", 2),
            ("ำ", 1),
            ("✈", 1),
            ("✈️", 2),
            ("ネットワーク", 12),
            ("가〮", 2),
            ("─→", 2),
            ("ＡＢＣ", 6),
            ("ｱｲｳ", 3),
            ("👩🏽\u{200d}🔬", 2),
        ];
        for &(text, expected) in cases {
            assert_eq!(visible_width(text), expected, "{text:?}");
        }
    }
}
