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

/// Pi ignores complete CSI styling/cursor sequences and OSC/APC controls when measuring a line.
pub(crate) fn visible_width(text: &str) -> usize {
    if text.bytes().all(|byte| matches!(byte, 0x20..=0x7e)) {
        return text.len();
    }
    if text.as_bytes().contains(&0x1b) {
        static CONTROLS: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
            regex_lite::Regex::new(r"(?s:\x1b\[[^mGKHJ]*[mGKHJ]|\x1b[\]_].*?(?:\x07|\x1b\\))")
                .unwrap()
        });
        return CONTROLS
            .replace_all(text, "")
            .graphemes(true)
            .map(grapheme_width)
            .sum();
    }
    text.graphemes(true).map(grapheme_width).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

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
