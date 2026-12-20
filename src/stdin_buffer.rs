//! Chunked stdin reassembly matching Pi 1.0.0 `StdinBuffer`
//! (`packages/tui/src/stdin-buffer.ts`).
//!
//! Adapted from Pi 1.0.0 by Mario Zechner and contributors (MIT).
//! The upstream implementation credits OpenTUI, Copyright (c) 2025 opentui (MIT).
//! The terminal submits decoded UTF-8 and uses the resulting events for keys
//! and bracketed paste. Tests inject the clock to compare timeout behavior.

#[cfg(test)]
use std::cell::Cell;
use std::sync::LazyLock;

/// Escape byte.
pub(crate) const ESC: u8 = 0x1b;
/// Pi `DEFAULT_SEQUENCE_TIMEOUT_MS`.
pub(crate) const DEFAULT_SEQUENCE_TIMEOUT_MS: u64 = 50;
/// Pi `DEFAULT_ESCAPE_TIMEOUT_MS`.
pub(crate) const DEFAULT_ESCAPE_TIMEOUT_MS: u64 = 10;
const BRACKETED_PASTE_START: &str = "\x1b[200~";
const BRACKETED_PASTE_END: &str = "\x1b[201~";

/// Result of examining a prefix that starts with ESC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scan {
    /// A complete sequence occupies this many bytes of the prefix.
    Complete(usize),
    /// More bytes are needed.
    Incomplete,
    /// The prefix does not start with ESC.
    NotEscape,
}

/// Port of `isCompleteCsiSequence`.
fn scan_csi(data: &[u8]) -> Scan {
    if data.len() < 3 {
        return Scan::Incomplete;
    }
    let payload = &data[2..];
    let last = *payload.last().expect("non-empty CSI payload");
    // Rxvt/SCO prefix a literal second bracket; it is not the final byte.
    if last == b'[' && payload.iter().all(|byte| *byte == b'[') {
        return Scan::Incomplete;
    }
    // `\x1b[2$`, `\x1b[7$`: rxvt shift-modified keys end with an intermediate
    // byte before the final byte would otherwise be read.
    if last == b'$' {
        let head = &payload[..payload.len() - 1];
        return if !head.is_empty() && head.iter().all(u8::is_ascii_digit) {
            Scan::Complete(data.len())
        } else {
            Scan::Incomplete
        };
    }
    if !(0x40..=0x7e).contains(&last) {
        return Scan::Incomplete;
    }
    if payload[0] == b'<' {
        if sgr_mouse_complete(payload) {
            return Scan::Complete(data.len());
        }
        // Pi keeps an SGR mouse prefix buffered until the three numeric
        // fields and the M/m terminator are all present.
        return Scan::Incomplete;
    }
    Scan::Complete(data.len())
}

/// Port of Pi's `^<\d+;\d+;\d+[Mm]$` SGR mouse check.
fn sgr_mouse_complete(payload: &[u8]) -> bool {
    if payload.first() != Some(&b'<') || !matches!(payload.last(), Some(b'M' | b'm')) {
        return false;
    }
    let inner = &payload[1..payload.len() - 1];
    let mut parts = inner.split(|byte| *byte == b';');
    let valid = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.iter().all(u8::is_ascii_digit))
    });
    valid && parts.next().is_none()
}

#[cfg(test)]
// Counts `scan_escape` calls in tests so an accidental return to rescanning
// every prefix of an unbounded OSC/paste does not go unnoticed.
thread_local! { static SCAN_CALLS: Cell<usize> = const { Cell::new(0) }; }

/// Port of `isCompleteSequence`, returning the prefix length instead of a
/// string status.
pub(crate) fn scan_escape(data: &[u8]) -> Scan {
    #[cfg(test)]
    SCAN_CALLS.set(SCAN_CALLS.get() + 1);
    if data.first() != Some(&ESC) {
        return Scan::NotEscape;
    }
    if data.len() == 1 {
        return Scan::Incomplete;
    }
    let after = &data[1..];
    match after[0] {
        b'[' => {
            // Old-style mouse: ESC [ M + three bytes.
            if after.starts_with(b"[M") {
                return if data.len() >= 6 {
                    Scan::Complete(6)
                } else {
                    Scan::Incomplete
                };
            }
            scan_csi(data)
        }
        b']' => {
            if data.ends_with(b"\x1b\\") || data.ends_with(b"\x07") {
                Scan::Complete(data.len())
            } else {
                Scan::Incomplete
            }
        }
        b'P' | b'_' => {
            if data.ends_with(b"\x1b\\") {
                Scan::Complete(data.len())
            } else {
                Scan::Incomplete
            }
        }
        b'O' => {
            if after.len() >= 2 {
                Scan::Complete(data.len())
            } else {
                Scan::Incomplete
            }
        }
        // Meta key: ESC plus one byte. All other unknown escape prefixes are
        // complete at the same length; the decoder decides whether to ignore.
        _ => Scan::Complete(data.len()),
    }
}

/// Port of `parseUnmodifiedKittyPrintableCodepoint`.
fn kitty_printable_codepoint(sequence: &str) -> Option<u32> {
    static PATTERN: LazyLock<regex_lite::Regex> = LazyLock::new(|| {
        regex_lite::Regex::new(r"^\x1b\[(\d+)(?::\d*)?(?::\d+)?u$").expect("kitty regex")
    });
    let captures = PATTERN.captures(sequence)?;
    let codepoint = captures.get(1)?.as_str().parse::<u32>().ok()?;
    (codepoint >= 32).then_some(codepoint)
}

/// Port of `extractCompleteSequences`.
///
/// `scanned` lets a caller that keeps the same buffer across chunks resume at
/// the first prefix that was not already known to be incomplete. Without it,
/// every appended byte rescans every prefix, which is quadratic for a long
/// OSC/DCS/APC or paste that arrives in small chunks. The returned offset is
/// where the unconsumed remainder starts.
fn extract_complete_sequences(buffer: &str, scanned: &mut usize) -> (Vec<String>, usize) {
    let mut sequences = Vec::new();
    let mut position = 0;
    while position < buffer.len() {
        let at_start = position == 0;
        let remaining = &buffer[position..];
        if remaining.starts_with('\x1b') {
            let bytes = remaining.as_bytes();
            // `scanned` prefixes were previously found incomplete; resume with
            // the first prefix that includes a byte from the new chunk.
            let mut end = if at_start {
                // `scanned` counts bytes that were already incomplete. The
                // first untested prefix is the old length plus one byte, but a
                // new chunk may start in the middle of a UTF-8 code point, so
                // round up to a character boundary before slicing.
                let mut end = scanned.saturating_add(1).clamp(1, bytes.len());
                while end < bytes.len() && !remaining.is_char_boundary(end) {
                    end += 1;
                }
                end
            } else {
                1
            };
            loop {
                if end > bytes.len() {
                    *scanned = bytes.len();
                    return (sequences, position);
                }
                if !remaining.is_char_boundary(end) {
                    end += 1;
                    continue;
                }
                match scan_escape(&bytes[..end]) {
                    Scan::Complete(_) => {
                        let candidate = &remaining[..end];
                        if candidate == "\x1b\x1b" {
                            // WezTerm Escape press + Kitty release can arrive as
                            // ESC ESC [ ...; emit the first ESC and restart.
                            if matches!(
                                remaining[end..].chars().next(),
                                Some('[' | ']' | 'O' | 'P' | '_')
                            ) {
                                sequences.push("\x1b".to_owned());
                                if at_start {
                                    *scanned = 0;
                                }
                                position += 1;
                                break;
                            }
                        }
                        sequences.push(candidate.to_owned());
                        if at_start {
                            *scanned = 0;
                        }
                        position += end;
                        break;
                    }
                    Scan::Incomplete => end += 1,
                    Scan::NotEscape => {
                        sequences.push(remaining[..end].to_owned());
                        if at_start {
                            *scanned = 0;
                        }
                        position += end;
                        break;
                    }
                }
            }
            if end > bytes.len() {
                *scanned = bytes.len();
                return (sequences, position);
            }
        } else {
            if at_start {
                *scanned = 0;
            }
            let character = remaining.chars().next().expect("non-empty remaining");
            sequences.push(character.to_string());
            position += character.len_utf8();
        }
    }
    *scanned = 0;
    (sequences, position)
}

/// Timeouts for [`StdinBuffer`], mirroring `StdinBufferOptions`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Options {
    pub timeout: Option<u64>,
    pub escape_timeout: Option<u64>,
}

/// An emission from the buffer, mirroring `data` and `paste` events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Data(String),
    Paste(String),
}

/// Pi's chunk reassembler. `now_micros` is a monotonically increasing
/// caller clock; [`advance`](Self::advance) performs the timer flush.
pub(crate) struct StdinBuffer {
    buffer: String,
    /// Prefixes of `buffer` below this byte offset are known incomplete.
    scan_hint: usize,
    /// Bytes of `buffer` already searched for a paste opener.
    paste_start_scanned: usize,
    /// Bytes of `paste_buffer` already searched for a paste terminator.
    paste_scanned: usize,
    timeout_micros: u64,
    escape_timeout_micros: u64,
    deadline: Option<u64>,
    paste_mode: bool,
    paste_buffer: String,
    pending_kitty_printable: Option<u32>,
}

impl StdinBuffer {
    pub(crate) fn new(options: Options) -> Self {
        Self {
            buffer: String::new(),
            scan_hint: 0,
            paste_start_scanned: 0,
            paste_scanned: 0,
            timeout_micros: options.timeout.unwrap_or(DEFAULT_SEQUENCE_TIMEOUT_MS) * 1000,
            escape_timeout_micros: options.escape_timeout.unwrap_or(DEFAULT_ESCAPE_TIMEOUT_MS)
                * 1000,
            deadline: None,
            paste_mode: false,
            paste_buffer: String::new(),
            pending_kitty_printable: None,
        }
    }

    pub(crate) fn get_buffer(&self) -> &str {
        &self.buffer
    }

    /// Earliest pending timeout, if a partial sequence is buffered.
    pub(crate) fn deadline(&self) -> Option<u64> {
        self.deadline
    }

    /// Feed raw bytes, applying Pi's high-byte compatibility conversion.
    pub(crate) fn process_bytes(&mut self, data: &[u8], now_micros: u64) -> Vec<Event> {
        let text = if data.len() == 1 && data[0] > 127 {
            let byte = data[0] - 128;
            format!(
                "\x1b{}",
                char::from_u32(u32::from(byte)).unwrap_or('\u{fffd}')
            )
        } else {
            String::from_utf8_lossy(data).into_owned()
        };
        self.process_str(&text, now_micros)
    }

    /// Feed text, mirroring `process(data: string | Buffer)`.
    pub(crate) fn process_str(&mut self, data: &str, now_micros: u64) -> Vec<Event> {
        self.deadline = None;
        let mut events = Vec::new();
        if data.is_empty() && self.buffer.is_empty() {
            events.push(Event::Data(String::new()));
            return events;
        }

        self.buffer.push_str(data);

        if self.paste_mode {
            self.paste_buffer.push_str(&self.buffer);
            self.buffer.clear();
            self.scan_hint = 0;
            if let Some(end) = self.find_paste_end() {
                self.finish_paste(end, now_micros, &mut events);
            } else {
                // Some multiplexers drop the closing delimiter. Time out only after
                // an idle interval, never in the middle of an arriving chunk.
                self.deadline = Some(now_micros.saturating_add(1_500_000));
            }
            return events;
        }

        if let Some(start) = self.find_paste_start() {
            if start > 0 {
                let before = &self.buffer[..start];
                let mut scanned = 0;
                let (sequences, _) = extract_complete_sequences(before, &mut scanned);
                for sequence in sequences {
                    self.emit_data_sequence(&sequence, &mut events);
                }
            }
            self.pending_kitty_printable = None;
            self.buffer = self.buffer[start + BRACKETED_PASTE_START.len()..].to_owned();
            self.scan_hint = 0;
            self.paste_start_scanned = 0;
            self.paste_mode = true;
            self.paste_buffer = self.buffer.clone();
            self.buffer.clear();
            self.paste_scanned = 0;

            if let Some(end) = self.find_paste_end() {
                self.finish_paste(end, now_micros, &mut events);
            } else {
                // Some multiplexers drop the closing delimiter. Time out only after
                // an idle interval, never in the middle of an arriving chunk.
                self.deadline = Some(now_micros.saturating_add(1_500_000));
            }
            return events;
        }

        let (sequences, remainder) = extract_complete_sequences(&self.buffer, &mut self.scan_hint);
        if remainder > 0 {
            self.buffer = self.buffer[remainder..].to_owned();
            // The suffix was already searched for a paste opener as part of
            // the full buffer. Resume just before its end to catch an opener
            // split across this and the next chunk.
            self.paste_start_scanned = self
                .buffer
                .len()
                .saturating_sub(BRACKETED_PASTE_START.len() - 1);
        }
        for sequence in sequences {
            self.emit_data_sequence(&sequence, &mut events);
        }

        if !self.buffer.is_empty() {
            let timeout = if self.buffer == "\x1b" {
                self.escape_timeout_micros
            } else {
                self.timeout_micros
            };
            self.deadline = Some(now_micros.saturating_add(timeout));
        }
        events
    }

    /// Find a paste opener without rescanning the accumulated prefix.
    fn find_paste_start(&mut self) -> Option<usize> {
        let from = self.paste_start_scanned.min(self.buffer.len());
        match self.buffer.as_bytes()[from..]
            .windows(BRACKETED_PASTE_START.len())
            .position(|bytes| bytes == BRACKETED_PASTE_START.as_bytes())
        {
            Some(offset) => Some(from + offset),
            None => {
                self.paste_start_scanned = self
                    .buffer
                    .len()
                    .saturating_sub(BRACKETED_PASTE_START.len() - 1);
                None
            }
        }
    }

    /// Find the paste terminator without rescanning content already received.
    fn find_paste_end(&mut self) -> Option<usize> {
        let from = self.paste_scanned.min(self.paste_buffer.len());
        match self.paste_buffer.as_bytes()[from..]
            .windows(BRACKETED_PASTE_END.len())
            .position(|bytes| bytes == BRACKETED_PASTE_END.as_bytes())
        {
            Some(offset) => Some(from + offset),
            None => {
                self.paste_scanned = self
                    .paste_buffer
                    .len()
                    .saturating_sub(BRACKETED_PASTE_END.len() - 1);
                None
            }
        }
    }

    fn finish_paste(&mut self, end: usize, now_micros: u64, events: &mut Vec<Event>) {
        let content = self.paste_buffer[..end].to_owned();
        let remaining = self.paste_buffer[end + BRACKETED_PASTE_END.len()..].to_owned();
        self.paste_mode = false;
        self.paste_buffer.clear();
        self.paste_scanned = 0;
        self.pending_kitty_printable = None;
        events.push(Event::Paste(content));
        if !remaining.is_empty() {
            events.extend(self.process_str(&remaining, now_micros));
        }
    }

    fn emit_data_sequence(&mut self, sequence: &str, events: &mut Vec<Event>) {
        let mut characters = sequence.chars();
        let raw_codepoint = match (characters.next(), characters.next()) {
            (Some(character), None) if character.len_utf16() == 1 => Some(character as u32),
            _ => None,
        };
        if raw_codepoint.is_some() && raw_codepoint == self.pending_kitty_printable {
            self.pending_kitty_printable = None;
            return;
        }
        self.pending_kitty_printable = kitty_printable_codepoint(sequence);
        events.push(Event::Data(sequence.to_owned()));
    }

    /// Perform a due timer flush. Mirrors the `setTimeout` callback, which
    /// flushes and then emits every flushed sequence through the data path.
    pub(crate) fn advance(&mut self, now_micros: u64) -> Vec<Event> {
        self.advance_with_flush(now_micros).1
    }

    /// Timer callback with the flushed sequences kept visible, so the suite
    /// adapter can record the same `flush` step that the TypeScript timer does.
    pub(crate) fn advance_with_flush(
        &mut self,
        now_micros: u64,
    ) -> (Option<Vec<String>>, Vec<Event>) {
        if !self.deadline.is_some_and(|deadline| deadline <= now_micros) {
            return (None, Vec::new());
        }
        if self.paste_mode {
            return (Some(Vec::new()), self.flush_pending());
        }
        let sequences = self.flush();
        let mut events = Vec::new();
        for sequence in &sequences {
            self.emit_data_sequence(sequence, &mut events);
        }
        (Some(sequences), events)
    }

    /// Port of `flush()`: return buffered data without emitting events.
    pub(crate) fn flush(&mut self) -> Vec<String> {
        self.deadline = None;
        if self.buffer.is_empty() {
            return Vec::new();
        }
        let sequences = vec![std::mem::take(&mut self.buffer)];
        self.scan_hint = 0;
        self.paste_start_scanned = 0;
        self.pending_kitty_printable = None;
        sequences
    }

    /// Flush due buffered bytes and emit them like the timer callback.
    pub(crate) fn flush_pending(&mut self) -> Vec<Event> {
        if self.paste_mode {
            self.deadline = None;
            self.paste_mode = false;
            self.paste_scanned = 0;
            self.pending_kitty_printable = None;
            return vec![Event::Paste(std::mem::take(&mut self.paste_buffer))];
        }
        let sequences = self.flush();
        let mut events = Vec::new();
        for sequence in &sequences {
            self.emit_data_sequence(sequence, &mut events);
        }
        events
    }

    /// Port of `clear()`.
    pub(crate) fn clear(&mut self) {
        self.deadline = None;
        self.buffer.clear();
        self.scan_hint = 0;
        self.paste_start_scanned = 0;
        self.paste_scanned = 0;
        self.paste_mode = false;
        self.paste_buffer.clear();
        self.pending_kitty_printable = None;
    }

    /// Port of `destroy()`.
    pub(crate) fn destroy(&mut self) {
        self.clear();
    }
}

/// Port of `resolveEscapeTimeoutMs` (`packages/tui/src/terminal.ts`):
/// `PI_TUI_ESC_TIMEOUT` wins when it parses as a finite positive number, an
/// SSH session defaults to 100 ms, and everything else uses 10 ms.
pub(crate) fn resolve_escape_timeout_ms(lookup: impl Fn(&str) -> Option<String>) -> u64 {
    if let Some(value) = lookup("PI_TUI_ESC_TIMEOUT") {
        let configured = typo::js_number_text(&value);
        if configured.is_finite() && configured > 0.0 {
            // Node truncates fractional delays and schedules out-of-range
            // timeouts on its next one-millisecond tick.
            return if (1.0..=i32::MAX as f64).contains(&configured) {
                configured as u64
            } else {
                1
            };
        }
    }
    let configured = |name: &str| lookup(name).is_some_and(|value| !value.is_empty());
    if configured("SSH_CONNECTION") || configured("SSH_TTY") {
        100
    } else {
        DEFAULT_ESCAPE_TIMEOUT_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(events: &[Event]) -> Vec<(bool, String)> {
        events
            .iter()
            .map(|event| match event {
                Event::Data(data) => (false, data.clone()),
                Event::Paste(data) => (true, data.clone()),
            })
            .collect()
    }

    #[test]
    fn abandoned_bracketed_paste_recovers_without_submitting_its_contents() {
        let mut input = StdinBuffer::new(Options::default());
        assert!(input.process_str("\x1b[200~中文", 0).is_empty());
        assert!(input.process_str("\r\n", 900_000).is_empty());
        assert!(input.advance(1_500_000).is_empty());
        assert_eq!(text(&input.advance(2_400_000)), vec![(true, "中文\r\n".to_owned())]);
        assert_eq!(text(&input.process_str("x", 2_500_000)), vec![(false, "x".to_owned())]);
    }

    #[test]
    fn scans_complete_and_partial_sequences_like_pi() {
        for (input, expected) in [
            ("\x1b", Scan::Incomplete),
            ("\x1b[", Scan::Incomplete),
            ("\x1b[<35", Scan::Incomplete),
            ("\x1b[<35;20;5m", Scan::Complete(11)),
            ("\x1b[A", Scan::Complete(3)),
            ("\x1b[11~", Scan::Complete(5)),
            ("\x1bO", Scan::Incomplete),
            ("\x1bOA", Scan::Complete(3)),
            ("\x1b]0;title\x07", Scan::Complete(10)),
            ("\x1b]0;title\x1b\\", Scan::Complete(11)),
            ("\x1bP>|x\x1b\\", Scan::Complete(7)),
            ("\x1b_Gx\x1b\\", Scan::Complete(6)),
            ("\x1b[M abc", Scan::Complete(6)),
            ("\x1ba", Scan::Complete(2)),
        ] {
            assert_eq!(scan_escape(input.as_bytes()), expected, "{input:?}");
        }
    }

    #[test]
    fn reassembles_chunks_and_flushes_lone_escape() {
        let mut buffer = StdinBuffer::new(Options {
            timeout: Some(10),
            escape_timeout: None,
        });
        assert!(buffer.process_str("\x1b", 0).is_empty());
        assert_eq!(buffer.get_buffer(), "\x1b");
        assert_eq!(text(&buffer.advance(10_000)), [(false, "\x1b".into())]);
        assert_eq!(buffer.get_buffer(), "");
    }

    #[test]
    fn merges_escape_and_carriage_return_with_longer_timeout() {
        let mut buffer = StdinBuffer::new(Options {
            timeout: None,
            escape_timeout: Some(100),
        });
        assert!(buffer.process_str("\x1b", 0).is_empty());
        assert_eq!(
            text(&buffer.process_str("\r", 20_000)),
            [(false, "\x1b\r".into())]
        );
    }

    #[test]
    fn pastes_without_data_events() {
        let mut buffer = StdinBuffer::new(Options::default());
        assert_eq!(
            text(&buffer.process_str("\x1b[200~hi\x1b[201~", 0)),
            [(true, "hi".into())]
        );
    }

    /// Read operations must not rescan the entire accumulated OSC for every
    /// chunk: upstream's naive loop is quadratic, and a long title or DCS
    /// reply arriving in small reads makes the terminal unresponsive.
    #[test]
    fn incomplete_osc_resumes_instead_of_rescanning() {
        let mut buffer = StdinBuffer::new(Options::default());
        buffer.process_str("\x1b]0;", 0);
        SCAN_CALLS.set(0);
        let chunks = 2_000;
        for _ in 0..chunks {
            assert!(buffer.process_str("0123456789", 0).is_empty());
        }
        let calls = SCAN_CALLS.get();
        // One check per appended byte is linear; a per-chunk rescan of the
        // whole buffer would be quadratic (~20,000,000 checks here).
        assert!(
            calls <= chunks * 10 + chunks + 8,
            "{calls} rescans for {chunks} chunks"
        );
        assert_eq!(buffer.flush().len(), 1);
    }

    #[test]
    fn multi_chunk_paste_keeps_content_and_terminator_across_chunks() {
        let mut buffer = StdinBuffer::new(Options::default());
        assert!(buffer.process_str("\x1b[200~hello ", 0).is_empty());
        assert!(buffer.process_str("world", 0).is_empty());
        assert!(buffer.process_str("\x1b[20", 0).is_empty());
        assert_eq!(
            text(&buffer.process_str("1~tail", 0)),
            [
                (true, "hello world".into()),
                (false, "t".into()),
                (false, "a".into()),
                (false, "i".into()),
                (false, "l".into()),
            ]
        );
    }

    #[test]
    fn split_csi_mouse_resumes_and_completes_once() {
        let mut buffer = StdinBuffer::new(Options::default());
        assert!(buffer.process_str("\x1b[<35", 0).is_empty());
        assert_eq!(
            text(&buffer.process_str(";20;5m", 0)),
            [(false, "\x1b[<35;20;5m".into())]
        );
    }

    #[test]
    fn osc_with_multibyte_payload_across_chunks_is_not_split_mid_character() {
        let mut buffer = StdinBuffer::new(Options::default());
        assert!(buffer.process_str("\x1b]0;abc", 0).is_empty());
        // The resumed prefix offset must round to a UTF-8 boundary; slicing
        // it raw would panic inside the first byte of the new character.
        assert_eq!(
            text(&buffer.process_str("世\x07", 0)),
            [(false, "\x1b]0;abc世\x07".into())]
        );
    }

    #[test]
    fn multibyte_text_before_a_split_paste_opener_does_not_panic() {
        let mut buffer = StdinBuffer::new(Options::default());
        // Leave an incomplete OSC ending in multi-byte text, then append a
        // paste opener. The retained opener-search hint can land inside the
        // final code point.
        assert!(buffer.process_str("\x1b]0;😀世", 0).is_empty());
        assert!(buffer.process_str("\x1b[200~pasted", 0).is_empty());
        assert_eq!(
            text(&buffer.process_str("\x1b[201~", 0)),
            [(true, "pasted".into())]
        );
    }

    #[test]
    fn multibyte_paste_content_across_chunks_keeps_exact_text() {
        let mut buffer = StdinBuffer::new(Options::default());
        assert!(buffer.process_str("\x1b[200~😀世", 0).is_empty());
        assert!(buffer.process_str("界", 0).is_empty());
        assert!(buffer.process_str("\x1b[201", 0).is_empty());
        assert_eq!(text(&buffer.process_str("~", 0)), [(true, "😀世界".into())]);
    }

    #[test]
    fn escape_timeout_matches_pi_environment_resolution() {
        fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
            move |name| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            }
        }
        assert_eq!(
            resolve_escape_timeout_ms(lookup(&[("PI_TUI_ESC_TIMEOUT", "80")])),
            80
        );
        assert_eq!(
            resolve_escape_timeout_ms(lookup(&[
                ("PI_TUI_ESC_TIMEOUT", "80"),
                ("SSH_TTY", "/dev/pts/1"),
            ])),
            80
        );
        for (configured, delay) in [("0x20", 32), ("0.5", 1), ("1e30", 1), ("7.9", 7)] {
            assert_eq!(
                resolve_escape_timeout_ms(lookup(&[("PI_TUI_ESC_TIMEOUT", configured)])),
                delay
            );
        }
        for invalid in ["abc", "0", "-5", ""] {
            let pairs: [(&str, &str); 1] = [("PI_TUI_ESC_TIMEOUT", invalid)];
            assert_eq!(resolve_escape_timeout_ms(lookup(&pairs)), 10, "{invalid:?}");
        }
        assert_eq!(
            resolve_escape_timeout_ms(lookup(&[("SSH_CONNECTION", "10.0.0.1 22")])),
            100
        );
        assert_eq!(
            resolve_escape_timeout_ms(lookup(&[("SSH_TTY", "/dev/pts/1")])),
            100
        );
        assert_eq!(resolve_escape_timeout_ms(lookup(&[])), 10);
    }
}
