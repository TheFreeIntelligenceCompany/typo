//! Pi 1.0.0 `wrapTextWithAnsi` (`packages/tui/src/utils.ts`).
//!
//! Word wrapping by terminal cells that keeps SGR attributes and OSC 8
//! hyperlinks alive across the inserted line breaks. This is the wrap layer of
//! the transcript renderer: [`crate::display_rows::display_rows`] wraps with it
//! and then appends the per-row terminal reset that Pi's TUI adds when it draws
//! a line (see `packages/tui/README.md`).
//!
//! Pi measures with `visibleWidth`, splits text into space/word/CJK tokens,
//! carries the active `AnsiCodeTracker` state to the next row and only closes
//! the attributes that would otherwise bleed into padding (underline) or the
//! next row (OSC 8). Each row is trimmed of trailing whitespace, but codes
//! already in the input are never dropped.
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;

/// Pi `cjkBreakRegex`: Han, Hiragana, Katakana, Hangul and Bopomofo broken per grapheme.
pub(crate) fn is_cjk_break(segment: &str) -> bool {
    if segment.is_ascii() {
        return false;
    }
    use icu_properties::props::Script;
    use icu_properties::script::{ScriptWithExtensions, ScriptWithExtensionsBorrowed};
    static SCRIPTS: LazyLock<ScriptWithExtensionsBorrowed<'static>> =
        LazyLock::new(ScriptWithExtensions::new);
    segment.chars().any(|c| {
        SCRIPTS.has_script(c, Script::Han)
            || SCRIPTS.has_script(c, Script::Hiragana)
            || SCRIPTS.has_script(c, Script::Katakana)
            || SCRIPTS.has_script(c, Script::Hangul)
            || SCRIPTS.has_script(c, Script::Bopomofo)
    })
}

/// Pi `isPrintableAscii`: every UTF-16 unit in `0x20..=0x7e`.
fn is_printable_ascii(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, 0x20..=0x7e))
}

/// Pi `ansiCodeLength`: length of the CSI/OSC/APC sequence at `pos`, or 0.
pub(crate) fn ansi_code_length(text: &str, pos: usize) -> usize {
    let bytes = text.as_bytes();
    if bytes.get(pos) != Some(&0x1b) {
        return 0;
    }
    match bytes.get(pos + 1) {
        // CSI styling/cursor codes end in m/G/K/H/J.
        Some(b'[') => {
            for (offset, byte) in bytes[pos + 2..].iter().enumerate() {
                if matches!(byte, b'm' | b'G' | b'K' | b'H' | b'J') {
                    return offset + 3;
                }
            }
            0
        }
        // OSC and APC end in BEL or ST (ESC \).
        Some(b']' | b'_') => {
            for (offset, byte) in bytes[pos + 2..].iter().enumerate() {
                if *byte == 0x07 {
                    return offset + 3;
                }
                if *byte == 0x1b && bytes.get(pos + 3 + offset) == Some(&b'\\') {
                    return offset + 4;
                }
            }
            0
        }
        _ => 0,
    }
}

#[derive(Debug, PartialEq)]
struct Hyperlink {
    params: String,
    url: String,
    bel: bool,
}
impl Hyperlink {
    fn open(&self) -> String {
        format!(
            "\x1b]8;{};{}{}",
            self.params,
            self.url,
            if self.bel { "\x07" } else { "\x1b\\" }
        )
    }
    fn close(&self) -> &'static str {
        if self.bel {
            "\x1b]8;;\x07"
        } else {
            "\x1b]8;;\x1b\\"
        }
    }
}

/// Pi `parseOsc8Hyperlink`: `None` when `code` is not an OSC 8 sequence,
/// `Some(None)` for the close sequence, `Some(Some(link))` for an open.
fn parse_hyperlink(code: &str) -> Option<Option<Hyperlink>> {
    let rest = code.strip_prefix("\x1b]8;")?;
    let bel = rest.ends_with('\x07');
    let body = if bel {
        rest.strip_suffix('\x07')?
    } else {
        rest.strip_suffix("\x1b\\")
            .unwrap_or(&rest[..rest.len().saturating_sub(2)])
    };
    let (params, url) = body.split_once(';')?;
    if url.is_empty() {
        return Some(None);
    }
    Some(Some(Hyperlink {
        params: params.to_owned(),
        url: url.to_owned(),
        bel,
    }))
}

/// Pi `AnsiCodeTracker`: per-attribute SGR state plus the open OSC 8 hyperlink.
#[derive(Default)]
pub(crate) struct Tracker {
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    blink: bool,
    inverse: bool,
    hidden: bool,
    strikethrough: bool,
    fg: Option<String>,
    bg: Option<String>,
    link: Option<Hyperlink>,
}

impl Tracker {
    fn reset(&mut self) {
        self.bold = false;
        self.dim = false;
        self.italic = false;
        self.underline = false;
        self.blink = false;
        self.inverse = false;
        self.hidden = false;
        self.strikethrough = false;
        self.fg = None;
        self.bg = None;
    }

    /// Pi `AnsiCodeTracker.process`.
    fn process(&mut self, code: &str) {
        if let Some(link) = parse_hyperlink(code) {
            self.link = link;
            return;
        }
        if !code.ends_with('m') {
            return;
        }
        let Some(params) = code
            .strip_prefix("\x1b[")
            .and_then(|rest| rest.strip_suffix('m'))
        else {
            return;
        };
        // Pi matches `\x1b\[([\d;]*)m`; anything else leaves the state alone.
        if !params
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b';')
        {
            return;
        }
        if params.is_empty() || params == "0" {
            self.reset();
            return;
        }
        let parts: Vec<&str> = params.split(';').collect();
        let mut i = 0;
        while i < parts.len() {
            let code = parts[i].parse::<u16>().ok();
            // 256-color and RGB codes consume their remaining parameters.
            if matches!(code, Some(38) | Some(48)) {
                if parts.get(i + 1) == Some(&"5") && parts.get(i + 2).is_some() {
                    let color = format!("{};{};{}", parts[i], parts[i + 1], parts[i + 2]);
                    if code == Some(38) {
                        self.fg = Some(color);
                    } else {
                        self.bg = Some(color);
                    }
                    i += 3;
                    continue;
                } else if parts.get(i + 1) == Some(&"2") && parts.get(i + 4).is_some() {
                    let color = format!(
                        "{};{};{};{};{}",
                        parts[i],
                        parts[i + 1],
                        parts[i + 2],
                        parts[i + 3],
                        parts[i + 4]
                    );
                    if code == Some(38) {
                        self.fg = Some(color);
                    } else {
                        self.bg = Some(color);
                    }
                    i += 5;
                    continue;
                }
            }
            match code {
                Some(0) => self.reset(),
                Some(1) => self.bold = true,
                Some(2) => self.dim = true,
                Some(3) => self.italic = true,
                Some(4) => self.underline = true,
                Some(5) => self.blink = true,
                Some(7) => self.inverse = true,
                Some(8) => self.hidden = true,
                Some(9) => self.strikethrough = true,
                Some(21) => self.bold = false,
                Some(22) => {
                    self.bold = false;
                    self.dim = false;
                }
                Some(23) => self.italic = false,
                Some(24) => self.underline = false,
                Some(25) => self.blink = false,
                Some(27) => self.inverse = false,
                Some(28) => self.hidden = false,
                Some(29) => self.strikethrough = false,
                Some(39) => self.fg = None,
                Some(49) => self.bg = None,
                Some(c) if (30..=37).contains(&c) || (90..=97).contains(&c) => {
                    self.fg = Some(c.to_string());
                }
                Some(c) if (40..=47).contains(&c) || (100..=107).contains(&c) => {
                    self.bg = Some(c.to_string());
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// Pi `getActiveCodes`: one combined SGR sequence, then the OSC 8 open.
    fn active_codes(&self) -> String {
        let mut codes: Vec<&str> = Vec::new();
        for (active, code) in [
            (self.bold, "1"),
            (self.dim, "2"),
            (self.italic, "3"),
            (self.underline, "4"),
            (self.blink, "5"),
            (self.inverse, "7"),
            (self.hidden, "8"),
            (self.strikethrough, "9"),
        ] {
            if active {
                codes.push(code);
            }
        }
        if let Some(fg) = &self.fg {
            codes.push(fg);
        }
        if let Some(bg) = &self.bg {
            codes.push(bg);
        }
        let mut active = if codes.is_empty() {
            String::new()
        } else {
            format!("\x1b[{}m", codes.join(";"))
        };
        if let Some(link) = &self.link {
            active.push_str(&link.open());
        }
        active
    }

    /// Pi `getLineEndReset`: close underline and OSC 8, keep the background.
    fn line_end_reset(&self) -> String {
        let mut reset = String::new();
        if self.underline {
            reset.push_str("\x1b[24m");
        }
        if let Some(link) = &self.link {
            reset.push_str(link.close());
        }
        reset
    }

    /// True when an SGR attribute is still active (links have their own close).
    fn has_sgr(&self) -> bool {
        self.bold
            || self.dim
            || self.italic
            || self.underline
            || self.blink
            || self.inverse
            || self.hidden
            || self.strikethrough
            || self.fg.is_some()
            || self.bg.is_some()
    }
}

/// Pi `updateTrackerFromText`.
fn update_tracker_from_text(text: &str, tracker: &mut Tracker) {
    let mut i = 0;
    while let Some(found) = text[i..].find('\x1b') {
        i += found;
        let length = ansi_code_length(text, i);
        if length > 0 {
            tracker.process(&text[i..i + length]);
            i += length;
        } else {
            i += 1;
        }
    }
}

/// Wrap a wrapped row for drawing: close an open link and reset SGR state.
///
/// Pi's TUI appends a full SGR reset and an OSC 8 reset to every rendered line
/// (`packages/tui/README.md`); [`wrap_text_with_ansi`] deliberately keeps styles
/// open so callers can pad with a background.
pub(crate) fn terminal_row(row: &mut String) {
    let mut tracker = Tracker::default();
    update_tracker_from_text(row, &mut tracker);
    if let Some(link) = &tracker.link {
        row.push_str(link.close());
    }
    if tracker.has_sgr() {
        row.push_str("\x1b[0m");
    }
}

/// Pi `splitIntoTokensWithAnsi`: space runs, word runs and single CJK graphemes,
/// with escape sequences attached to the next visible character.
fn split_tokens(text: &str) -> Vec<String> {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Space,
        Word,
    }
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut pending = String::new();
    let mut kind: Option<Kind> = None;
    let mut i = 0;
    while i < text.len() {
        let length = ansi_code_length(text, i);
        if length > 0 {
            pending.push_str(&text[i..i + length]);
            i += length;
            continue;
        }
        // Visible run up to the next valid escape sequence.
        let mut end = text.len();
        let mut probe = text[i..].find('\x1b').map(|found| i + found);
        while let Some(at) = probe {
            if ansi_code_length(text, at) > 0 {
                end = at;
                break;
            }
            probe = text[at + 1..].find('\x1b').map(|found| at + 1 + found);
        }
        let chunk = &text[i..end];
        let ascii = is_printable_ascii(chunk);
        let graphemes: Vec<&str> = if ascii {
            chunk
                .char_indices()
                .map(|(start, _)| &chunk[start..start + 1])
                .collect()
        } else {
            chunk.graphemes(true).collect()
        };
        for segment in graphemes {
            let space = segment == " ";
            if !ascii && !space && is_cjk_break(segment) {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
                let mut token = std::mem::take(&mut pending);
                token.push_str(segment);
                tokens.push(token);
                continue;
            }
            let segment_kind = if space { Kind::Space } else { Kind::Word };
            if !current.is_empty() && kind != Some(segment_kind) {
                tokens.push(std::mem::take(&mut current));
            }
            if !pending.is_empty() {
                current.push_str(&pending);
                pending.clear();
            }
            kind = Some(segment_kind);
            current.push_str(segment);
        }
        i = end;
    }
    if !pending.is_empty() {
        if !current.is_empty() {
            current.push_str(&pending);
        } else if let Some(last) = tokens.last_mut() {
            last.push_str(&pending);
        } else {
            current = pending;
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Pi `breakLongWord`: split an over-wide token by graphemes, keeping codes.
fn break_long_word(word: &str, width: usize, tracker: &mut Tracker) -> Vec<String> {
    enum Segment<'a> {
        Ansi(&'a str),
        Grapheme(&'a str),
    }
    let mut segments = Vec::new();
    let mut i = 0;
    while i < word.len() {
        let length = ansi_code_length(word, i);
        if length > 0 {
            segments.push(Segment::Ansi(&word[i..i + length]));
            i += length;
            continue;
        }
        let mut end = i;
        while end < word.len() && ansi_code_length(word, end) == 0 {
            end += 1;
        }
        for grapheme in word[i..end].graphemes(true) {
            segments.push(Segment::Grapheme(grapheme));
        }
        i = end;
    }

    let mut lines = Vec::new();
    let mut current_line = tracker.active_codes();
    let mut current_width = 0;
    for segment in segments {
        match segment {
            Segment::Ansi(code) => {
                current_line.push_str(code);
                tracker.process(code);
            }
            Segment::Grapheme(grapheme) => {
                if grapheme.is_empty() {
                    continue;
                }
                let cells = crate::width::visible_width(grapheme);
                if current_width + cells > width {
                    let reset = tracker.line_end_reset();
                    current_line.push_str(&reset);
                    lines.push(current_line);
                    current_line = tracker.active_codes();
                    current_width = 0;
                }
                current_line.push_str(grapheme);
                current_width += cells;
            }
        }
    }
    if !current_line.is_empty() {
        lines.push(current_line);
    }
    if lines.is_empty() {
        vec![String::new()]
    } else {
        lines
    }
}

/// Pi `wrapSingleLine`.
fn wrap_single_line(line: &str, width: usize) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    if crate::width::visible_width(line) <= width {
        return vec![line.to_owned()];
    }
    let mut wrapped: Vec<String> = Vec::new();
    let mut tracker = Tracker::default();
    let tokens = split_tokens(line);
    let mut current_line = String::new();
    let mut current_visible_length = 0;

    for token in tokens {
        let token_width = crate::width::visible_width(&token);
        let is_whitespace = token
            .trim_matches(pi_port::ecmascript_whitespace)
            .is_empty();

        // Token itself is too long - break it character by character.
        if token_width > width && !is_whitespace {
            if !current_line.is_empty() {
                current_line.push_str(&tracker.line_end_reset());
                wrapped.push(std::mem::take(&mut current_line));
            }
            let mut broken = break_long_word(&token, width, &mut tracker);
            let last = broken.pop().expect("break_long_word always returns a row");
            wrapped.append(&mut broken);
            current_visible_length = crate::width::visible_width(&last);
            current_line = last;
            continue;
        }

        if current_visible_length + token_width > width && current_visible_length > 0 {
            let mut line_to_wrap = current_line
                .trim_end_matches(pi_port::ecmascript_whitespace)
                .to_owned();
            line_to_wrap.push_str(&tracker.line_end_reset());
            wrapped.push(line_to_wrap);
            if is_whitespace {
                // Don't start a new line with whitespace.
                current_line = tracker.active_codes();
                current_visible_length = 0;
            } else {
                let mut next = tracker.active_codes();
                next.push_str(&token);
                current_line = next;
                current_visible_length = token_width;
            }
        } else {
            current_line.push_str(&token);
            current_visible_length += token_width;
        }
        update_tracker_from_text(&token, &mut tracker);
    }

    if !current_line.is_empty() {
        wrapped.push(current_line);
    }
    if wrapped.is_empty() {
        return vec![String::new()];
    }
    // Trailing whitespace can make a row wider than the requested width.
    wrapped
        .into_iter()
        .map(|line| {
            line.trim_end_matches(pi_port::ecmascript_whitespace)
                .to_owned()
        })
        .collect()
}

/// Pi `wrapTextWithAnsi`: wrap text to `width` cells, keeping active styles.
pub fn wrap_text_with_ansi(text: &str, width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut result: Vec<String> = Vec::new();
    let mut tracker = Tracker::default();
    for input_line in input_lines(text) {
        let prefix = if result.is_empty() {
            String::new()
        } else {
            tracker.active_codes()
        };
        let mut line = prefix;
        line.push_str(input_line);
        result.extend(wrap_single_line(&line, width));
        // Styles carry over literal newlines.
        update_tracker_from_text(input_line, &mut tracker);
    }
    if result.is_empty() {
        vec![String::new()]
    } else {
        result
    }
}

/// Pi `text.split(/\r\n|\r|\n/)`: CRLF is one separator.
fn input_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        let rest = &text[start..];
        let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
        lines.push(&rest[..end]);
        if end == rest.len() {
            return lines;
        }
        start += end
            + if rest[end..].starts_with("\r\n") {
                2
            } else {
                1
            };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNDERLINE_ON: &str = "\x1b[4m";
    const UNDERLINE_OFF: &str = "\x1b[24m";
    const RED: &str = "\x1b[31m";
    const RESET: &str = "\x1b[0m";

    // packages/tui/test/wrap-ansi.test.ts:7
    #[test]
    fn upstream_wrap_ansi_underline_is_not_applied_before_the_styled_text() {
        let url = "https://example.com/very/long/path/that/will/wrap";
        let text = format!("read this thread {UNDERLINE_ON}{url}{UNDERLINE_OFF}");
        let wrapped = wrap_text_with_ansi(&text, 40);
        assert_eq!(wrapped[0], "read this thread");
        assert!(wrapped[1].starts_with(UNDERLINE_ON));
        assert!(wrapped[1].contains("https://"));
    }

    // packages/tui/test/wrap-ansi.test.ts:23
    #[test]
    fn upstream_wrap_ansi_no_whitespace_before_underline_reset() {
        let text = format!("{UNDERLINE_ON}underlined text here {UNDERLINE_OFF}more");
        let wrapped = wrap_text_with_ansi(&text, 18);
        assert!(!wrapped[0].contains(&format!(" {UNDERLINE_OFF}")));
    }

    // packages/tui/test/wrap-ansi.test.ts:33
    #[test]
    fn upstream_wrap_ansi_underline_reset_does_not_reach_padding() {
        let url = "https://example.com/very/long/path/that/will/definitely/wrap";
        let text = format!("prefix {UNDERLINE_ON}{url}{UNDERLINE_OFF} suffix");
        let wrapped = wrap_text_with_ansi(&text, 30);
        for line in &wrapped[1..wrapped.len() - 1] {
            if line.contains(UNDERLINE_ON) {
                assert!(line.ends_with(UNDERLINE_OFF), "{line:?}");
                assert!(!line.ends_with(RESET), "{line:?}");
            }
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:55
    #[test]
    fn upstream_wrap_ansi_background_survives_wraps_without_full_reset() {
        let bg = "\x1b[44m";
        let text = format!("{bg}hello world this is blue background text{RESET}");
        let wrapped = wrap_text_with_ansi(&text, 15);
        for line in &wrapped {
            assert!(line.contains(bg), "{line:?}");
        }
        for line in &wrapped[..wrapped.len() - 1] {
            assert!(!line.ends_with(RESET), "{line:?}");
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:73
    #[test]
    fn upstream_wrap_ansi_underline_reset_keeps_background() {
        let text = format!(
            "\x1b[41mprefix {UNDERLINE_ON}UNDERLINED_CONTENT_THAT_WRAPS{UNDERLINE_OFF} suffix{RESET}"
        );
        let wrapped = wrap_text_with_ansi(&text, 20);
        for line in &wrapped {
            assert!(
                line.contains("[41m") || line.contains(";41m") || line.contains("[41;"),
                "{line:?}"
            );
        }
        for line in &wrapped[..wrapped.len() - 1] {
            let underlined = line.contains("[4m") || line.contains("[4;") || line.contains(";4m");
            if underlined && !line.contains(UNDERLINE_OFF) {
                assert!(line.ends_with(UNDERLINE_OFF), "{line:?}");
                assert!(!line.ends_with(RESET), "{line:?}");
            }
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:104
    #[test]
    fn upstream_wrap_ansi_splits_lf_crlf_and_cr() {
        assert_eq!(
            wrap_text_with_ansi("first\nsecond\r\nthird\rfourth", 80),
            ["first", "second", "third", "fourth"]
        );
    }

    // packages/tui/test/wrap-ansi.test.ts:113
    #[test]
    fn upstream_wrap_ansi_state_survives_crlf_and_cr() {
        let text = format!("{RED}first\r\nsecond\rthird{RESET}");
        assert_eq!(
            wrap_text_with_ansi(&text, 80),
            [
                format!("{RED}first"),
                format!("{RED}second"),
                format!("{RED}third{RESET}")
            ]
        );
    }

    // packages/tui/test/wrap-ansi.test.ts:124
    #[test]
    fn upstream_wrap_ansi_wraps_plain_text() {
        let wrapped = wrap_text_with_ansi("hello world this is a test", 10);
        assert!(wrapped.len() > 1);
        for line in &wrapped {
            assert!(crate::width::visible_width(line) <= 10, "{line:?}");
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:134
    #[test]
    fn upstream_wrap_ansi_breaks_cjk_after_latin() {
        let text = "This is an example 中文汉字测试段落内容中文汉字测试段落内容.";
        let wrapped = wrap_text_with_ansi(text, 40);
        assert_eq!(
            wrapped,
            [
                "This is an example 中文汉字测试段落内容",
                "中文汉字测试段落内容."
            ]
        );
        for line in &wrapped {
            assert!(crate::width::visible_width(line) <= 40, "{line:?}");
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:144
    #[test]
    fn upstream_wrap_ansi_keeps_color_across_cjk_runs() {
        let text =
            format!("{RED}This is an example 中文汉字测试段落内容中文汉字测试段落内容.{RESET}");
        let wrapped = wrap_text_with_ansi(&text, 40);
        assert_eq!(wrapped.len(), 2);
        assert_eq!(
            wrapped[0],
            format!("{RED}This is an example 中文汉字测试段落内容")
        );
        assert_eq!(wrapped[1], format!("{RED}中文汉字测试段落内容.{RESET}"));
        for line in &wrapped {
            assert!(crate::width::visible_width(line) <= 40, "{line:?}");
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:158
    #[test]
    fn upstream_wrap_ansi_osc133_markers_have_no_width() {
        assert_eq!(
            crate::width::visible_width("\x1b]133;A\x07hello\x1b]133;B\x07"),
            5
        );
    }

    // packages/tui/test/wrap-ansi.test.ts:163
    #[test]
    fn upstream_wrap_ansi_osc_st_markers_have_no_width() {
        assert_eq!(
            crate::width::visible_width("\x1b]133;A\x1b\\hello\x1b]133;B\x1b\\"),
            5
        );
    }

    // packages/tui/test/wrap-ansi.test.ts:168
    #[test]
    fn upstream_wrap_ansi_isolated_regional_indicator_is_two_cells() {
        assert_eq!(crate::width::visible_width("🇨"), 2);
        assert_eq!(crate::width::visible_width("🇨🇳"), 2);
    }

    // packages/tui/test/wrap-ansi.test.ts:173
    #[test]
    fn upstream_wrap_ansi_truncates_trailing_whitespace() {
        let wrapped = wrap_text_with_ansi("  ", 1);
        assert!(crate::width::visible_width(&wrapped[0]) <= 1);
    }

    // packages/tui/test/wrap-ansi.test.ts:178
    #[test]
    fn upstream_wrap_ansi_keeps_color_across_wraps() {
        let text = format!("{RED}hello world this is red{RESET}");
        let wrapped = wrap_text_with_ansi(&text, 10);
        for line in &wrapped[1..] {
            assert!(line.starts_with(RED), "{line:?}");
        }
        for line in &wrapped[..wrapped.len() - 1] {
            assert!(!line.ends_with(RESET), "{line:?}");
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:199
    #[test]
    fn upstream_wrap_ansi_reopens_hyperlink_on_continuation() {
        let url = "https://example.com";
        let input = format!("\x1b]8;;{url}\x1b\\0123456789\x1b]8;;\x1b\\");
        let lines = wrap_text_with_ansi(&input, 6);
        for line in &lines {
            let stripped = crate::display_rows::display_controls()
                .replace_all(line, "")
                .to_string();
            if !stripped.trim().is_empty() {
                assert!(line.contains(&format!("\x1b]8;;{url}\x1b\\")), "{line:?}");
            }
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:221
    #[test]
    fn upstream_wrap_ansi_closes_hyperlink_before_breaks() {
        let url = "https://example.com";
        let input = format!("\x1b]8;;{url}\x1b\\0123456789\x1b]8;;\x1b\\");
        let lines = wrap_text_with_ansi(&input, 6);
        for line in &lines[..lines.len() - 1] {
            if line.contains(&format!("\x1b]8;;{url}\x1b\\")) {
                assert!(line.ends_with("\x1b]8;;\x1b\\"), "{line:?}");
            }
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:238
    #[test]
    fn upstream_wrap_ansi_preserves_bel_terminator() {
        let url = format!("https://example.com/oauth/{}", "a".repeat(32));
        let input = format!("\x1b]8;;{url}\x07{url}\x1b]8;;\x07");
        let lines = wrap_text_with_ansi(&input, 20);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(line.contains(&format!("\x1b]8;;{url}\x07")), "{line:?}");
            assert!(!line.contains(&format!("\x1b]8;;{url}\x1b\\")), "{line:?}");
        }
        for line in &lines[..lines.len() - 1] {
            assert!(line.ends_with("\x1b]8;;\x07"), "{line:?}");
        }
    }

    // packages/tui/test/wrap-ansi.test.ts:253
    #[test]
    fn upstream_wrap_ansi_no_hyperlink_codes_outside_link() {
        let url = "https://example.com";
        let input = format!("before \x1b]8;;{url}\x1b\\link\x1b]8;;\x1b\\ after");
        let lines = wrap_text_with_ansi(&input, 80);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].matches(&format!("\x1b]8;;{url}\x1b\\")).count(), 1);
        assert_eq!(lines[0].matches("\x1b]8;;\x1b\\").count(), 1);
    }

    #[test]
    fn plain_rows_match_the_string_wrapper() {
        let samples = [
            "",
            "hello world this is a test",
            "  leading and trailing  ",
            "a\nb\r\nc\rd",
            "中文汉字测试段落内容中文汉字测试段落内容.",
            "This is an example 中文汉字测试段落内容中文汉字测试段落内容.",
            "      - 🇨",
            "out\t192M\t.pi",
            "| a long row | 界 |",
        ];
        for text in samples {
            for width in [1, 2, 4, 7, 9, 10, 18, 40, 80] {
                let rows = crate::display_rows::plain_rows(text, width);
                let strings: Vec<&str> = rows.iter().map(|range| &text[range.clone()]).collect();
                assert_eq!(
                    strings,
                    wrap_text_with_ansi(text, width),
                    "{text:?} at {width}"
                );
            }
        }
    }
}
