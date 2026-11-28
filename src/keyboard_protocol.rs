//! Kitty keyboard protocol negotiation.
//!
//! Port of the negotiation state machine in pinned
//! `packages/tui/src/terminal.ts`: request the desired progressive-enhancement
//! flags, consume the Kitty reply (or fall back to xterm `modifyOtherKeys` when
//! device attributes arrive first), tolerate replies split across reads, and
//! disable the protocol again when the outermost terminal leaves.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub(crate) const QUERY: &str = "\x1b[>7u\x1b[?u\x1b[c";
const FRAGMENT_TIMEOUT: Duration = Duration::from_millis(150);
const MODIFY_OTHER_KEYS_ENABLE: &str = "\x1b[>4;2m";
const MODIFY_OTHER_KEYS_DISABLE: &str = "\x1b[>4;0m";
const KITTY_DISABLE: &str = "\x1b[<u";

/// Process-wide `setKittyProtocolActive` flag from `packages/tui/src/keys.ts`.
/// The key binding and raw-key helpers consult this after a handshake.
static KITTY_PROTOCOL_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_kitty_protocol_active() -> bool {
    KITTY_PROTOCOL_ACTIVE.load(Ordering::Relaxed)
}

pub(crate) fn set_kitty_protocol_active(active: bool) {
    KITTY_PROTOCOL_ACTIVE.store(active, Ordering::Relaxed);
}

static PROTOCOL: LazyLock<Mutex<KeyboardProtocol>> =
    LazyLock::new(|| Mutex::new(KeyboardProtocol::new()));

pub(crate) fn global() -> &'static Mutex<KeyboardProtocol> {
    &PROTOCOL
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Negotiation {
    KittyFlags(u32),
    DeviceAttributes,
}

/// Parse one complete Kitty/DEC reply. Mirrors
/// `parseKeyboardProtocolNegotiationSequence`.
pub(crate) fn parse_negotiation(sequence: &str) -> Option<Negotiation> {
    if let Some(rest) = sequence.strip_prefix("\x1b[?") {
        if let Some(flags) = rest.strip_suffix('u') {
            if !flags.is_empty() && flags.bytes().all(|byte| byte.is_ascii_digit()) {
                return Some(Negotiation::KittyFlags(flags.parse().ok()?));
            }
            return None;
        }
        if let Some(parameters) = rest.strip_suffix('c')
            && parameters
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b';')
        {
            return Some(Negotiation::DeviceAttributes);
        }
    }
    None
}

/// Prefix of a possible reply that should wait briefly for its final byte.
pub(crate) fn is_negotiation_prefix(sequence: &str) -> bool {
    sequence == "\x1b["
        || sequence.strip_prefix("\x1b[?").is_some_and(|rest| {
            rest.bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b';')
        })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Feed {
    /// Reassembled input sequences that must be delivered as ordinary keys.
    pub forward: Vec<String>,
    /// Terminal responses (enable/disable modifiers) to write back.
    pub writes: Vec<String>,
}

/// The subset of `ProcessTerminal`'s negotiation state that is independent of
/// the stdin/stdout handles. A single process-global instance is used by every
/// nested terminal so a reply is recognised by whichever window reads it.
pub(crate) struct KeyboardProtocol {
    kitty_active: bool,
    modify_other_keys_active: bool,
    pushed: bool,
    pending_device_attributes: u32,
    buffer: String,
    flush_at: Option<Instant>,
}

impl KeyboardProtocol {
    pub(crate) fn new() -> Self {
        Self {
            kitty_active: false,
            modify_other_keys_active: false,
            pushed: false,
            pending_device_attributes: 0,
            buffer: String::new(),
            flush_at: None,
        }
    }

    pub(crate) fn kitty_active(&self) -> bool {
        self.kitty_active
    }

    #[cfg(test)]
    pub(crate) fn modify_other_keys_active(&self) -> bool {
        self.modify_other_keys_active
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.flush_at
    }

    /// `queryAndEnableKittyProtocol`: request flags and arm the DA sentinel.
    pub(crate) fn start(&mut self) -> Vec<String> {
        self.pushed = true;
        self.pending_device_attributes += 1;
        self.clear_buffer();
        vec![QUERY.to_owned()]
    }

    /// Feed one already-reassembled input sequence. Returns ordinary input to
    /// forward plus any protocol replies that must be written to the terminal.
    pub(crate) fn feed(&mut self, sequence: &str, now: Instant) -> Feed {
        let mut feed = Feed::default();
        if !self.pushed && !self.kitty_active && !self.modify_other_keys_active {
            feed.forward.push(sequence.to_owned());
            return feed;
        }

        if !self.buffer.is_empty() {
            let combined = format!("{}{sequence}", self.buffer);
            if let Some(parsed) = parse_negotiation(&combined) {
                self.handle(parsed, combined, &mut feed);
                return feed;
            }
            if is_negotiation_prefix(&combined) {
                self.set_buffer(combined, now);
                return feed;
            }
            self.flush_buffer(&mut feed);
        }

        if let Some(parsed) = parse_negotiation(sequence) {
            self.handle(parsed, sequence.to_owned(), &mut feed);
        } else if is_negotiation_prefix(sequence) {
            self.set_buffer(sequence.to_owned(), now);
        } else {
            feed.forward.push(sequence.to_owned());
        }
        feed
    }

    /// Flush a buffered prefix once its fragment timeout has elapsed.
    pub(crate) fn flush_due(&mut self, now: Instant) -> Option<String> {
        if self.flush_at.is_some_and(|deadline| deadline <= now) {
            let buffered = std::mem::take(&mut self.buffer);
            self.flush_at = None;
            (!buffered.is_empty()).then_some(buffered)
        } else {
            None
        }
    }

    /// `stop`/`drainInput` cleanup. Safe to call repeatedly.
    pub(crate) fn stop(&mut self) -> Vec<String> {
        self.clear_buffer();
        let mut writes = Vec::new();
        if self.pushed || self.kitty_active {
            writes.push(KITTY_DISABLE.to_owned());
            self.pushed = false;
            self.kitty_active = false;
        }
        self.disable_modify_other_keys(&mut writes);
        writes
    }

    fn handle(&mut self, parsed: Negotiation, sequence: String, feed: &mut Feed) {
        self.clear_buffer();
        match parsed {
            Negotiation::KittyFlags(flags) => {
                if flags != 0 {
                    self.disable_modify_other_keys(&mut feed.writes);
                    self.kitty_active = true;
                } else {
                    self.enable_modify_other_keys(&mut feed.writes);
                }
            }
            Negotiation::DeviceAttributes => {
                if self.pending_device_attributes == 0 {
                    // A later DA reply belongs to the terminal colour query.
                    feed.forward.push(sequence);
                    return;
                }
                self.pending_device_attributes -= 1;
                if !self.kitty_active {
                    self.enable_modify_other_keys(&mut feed.writes);
                }
            }
        }
    }

    fn enable_modify_other_keys(&mut self, writes: &mut Vec<String>) {
        if self.kitty_active || self.modify_other_keys_active {
            return;
        }
        writes.push(MODIFY_OTHER_KEYS_ENABLE.to_owned());
        self.modify_other_keys_active = true;
    }

    fn disable_modify_other_keys(&mut self, writes: &mut Vec<String>) {
        if !self.modify_other_keys_active {
            return;
        }
        writes.push(MODIFY_OTHER_KEYS_DISABLE.to_owned());
        self.modify_other_keys_active = false;
    }

    fn set_buffer(&mut self, sequence: String, now: Instant) {
        self.buffer = sequence;
        self.flush_at = Some(now + FRAGMENT_TIMEOUT);
    }

    fn clear_buffer(&mut self) {
        self.buffer.clear();
        self.flush_at = None;
    }

    fn flush_buffer(&mut self, feed: &mut Feed) {
        let buffered = std::mem::take(&mut self.buffer);
        self.flush_at = None;
        if !buffered.is_empty() {
            feed.forward.push(buffered);
        }
    }
}

/// Port of pinned `decodePrintableKey` (`decodeKittyPrintable ??
/// decodeModifyOtherKeysPrintable`) for exact native assertions.  Upstream keeps
/// this internal, so it is compiled for tests rather than exported as product
/// API; the real-PTY fixture covers the production path.
#[cfg(test)]
pub(crate) fn decode_printable_key(sequence: &[u8]) -> Option<String> {
    // Upstream receives the sequence without the leading CSI introducer; the
    // native helper accepts both the full bytes and that stripped form.
    let sequence = sequence.strip_prefix(b"\x1b[").unwrap_or(sequence);
    if let Some(key) = crate::terminal::KittyKey::parse(sequence) {
        // KittyKey already removed Caps/Num Lock bits.
        if key.modifiers & !1 != 0 {
            return None;
        }
        let mut codepoint = key.code;
        if key.modifiers & 1 != 0
            && let Some(shifted) = key.shifted
        {
            codepoint = shifted;
        }
        codepoint = normalize_kitty_functional_codepoint(codepoint);
        return (codepoint >= 32)
            .then(|| char::from_u32(codepoint))
            .flatten()
            .map(String::from);
    }
    let key = crate::terminal::KittyKey::parse_modify_other_keys(sequence)?;
    if key.modifiers & !1 != 0 || key.code < 32 {
        return None;
    }
    char::from_u32(key.code).map(String::from)
}

#[cfg(test)]
fn normalize_kitty_functional_codepoint(codepoint: u32) -> u32 {
    match codepoint {
        57399..=57408 => codepoint - 57399 + u32::from(b'0'),
        57409 => u32::from(b'.'),
        57410 => u32::from(b'/'),
        57411 => u32::from(b'*'),
        57412 => u32::from(b'-'),
        57413 => u32::from(b'+'),
        57415 => u32::from(b'='),
        57416 => u32::from(b','),
        // Arrow/functional keypad codepoints are not printable; keep them out
        // of the printable range so callers return None like upstream.
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> Instant {
        Instant::now() + Duration::from_millis(millis)
    }

    #[test]
    fn queries_kitty_before_modify_other_keys_fallback() {
        let mut protocol = KeyboardProtocol::new();
        let writes = protocol.start();
        assert_eq!(writes, [QUERY]);
        assert!(QUERY.starts_with("\x1b[>7u\x1b[?u\x1b[c"));
        assert!(!protocol.kitty_active());
        assert!(!protocol.modify_other_keys_active());
    }

    #[test]
    fn activates_kitty_for_nonzero_flags_and_disables_once() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        let feed = protocol.feed("\x1b[?7u", at(0));
        assert!(feed.forward.is_empty());
        assert!(feed.writes.is_empty());
        assert!(protocol.kitty_active());
        assert!(!protocol.modify_other_keys_active());
        assert_eq!(protocol.stop(), [KITTY_DISABLE]);
        assert_eq!(protocol.stop(), Vec::<String>::new());
    }

    #[test]
    fn falls_back_to_modify_other_keys_for_zero_flags() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        let feed = protocol.feed("\x1b[?0u", at(0));
        assert!(feed.forward.is_empty());
        assert_eq!(feed.writes, [MODIFY_OTHER_KEYS_ENABLE]);
        assert!(!protocol.kitty_active());
        assert!(protocol.modify_other_keys_active());
        assert_eq!(protocol.stop(), [KITTY_DISABLE, MODIFY_OTHER_KEYS_DISABLE]);
    }

    #[test]
    fn falls_back_for_device_attributes_without_kitty_flags() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        let feed = protocol.feed("\x1b[?62;4;52c", at(0));
        assert!(feed.forward.is_empty());
        assert_eq!(feed.writes, [MODIFY_OTHER_KEYS_ENABLE]);
        assert!(!protocol.kitty_active());
        assert!(protocol.modify_other_keys_active());
    }

    #[test]
    fn forwards_device_attributes_that_answer_other_queries() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        assert!(protocol.feed("\x1b[?7u", at(0)).forward.is_empty());
        assert!(protocol.feed("\x1b[?62;4;52c", at(0)).forward.is_empty());
        let feed = protocol.feed("\x1b[?62;4;52c", at(0));
        assert_eq!(feed.forward, ["\x1b[?62;4;52c"]);
    }

    #[test]
    fn forwards_normal_input_while_waiting() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        let feed = protocol.feed("a", at(0));
        assert_eq!(feed.forward, ["a"]);
        assert!(!protocol.kitty_active());
    }

    #[test]
    fn tracks_split_kitty_confirmation() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        let first = protocol.feed("\x1b[?7", at(0));
        assert!(first.forward.is_empty());
        assert_eq!(protocol.flush_due(at(10)), None);
        let second = protocol.feed("u", at(10));
        assert!(second.forward.is_empty());
        assert!(protocol.kitty_active());
        assert!(!protocol.modify_other_keys_active());
    }

    #[test]
    fn replays_buffered_csi_prefix_when_it_is_not_a_kitty_response() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        let first = protocol.feed("\x1b[", at(50));
        assert!(first.forward.is_empty());
        assert_eq!(protocol.flush_due(at(199)), None);
        assert_eq!(protocol.flush_due(at(200)), Some("\x1b[".to_owned()));
        assert_eq!(protocol.flush_due(at(201)), None);
    }

    #[test]
    fn flushes_old_buffer_before_processing_new_sequence() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        assert!(protocol.feed("\x1b[?", at(0)).forward.is_empty());
        let feed = protocol.feed("A", at(1));
        assert_eq!(feed.forward, ["\x1b[?", "A"]);
        assert!(!protocol.kitty_active());
    }

    #[test]
    fn restart_after_stop_does_not_reuse_stale_kitty_state() {
        let mut protocol = KeyboardProtocol::new();
        protocol.start();
        protocol.feed("\x1b[?7u", at(0));
        assert!(protocol.kitty_active());
        protocol.stop();
        protocol.start();
        assert!(!protocol.kitty_active());
        let feed = protocol.feed("\x1b[?62;4;52c", at(0));
        assert_eq!(feed.writes, [MODIFY_OTHER_KEYS_ENABLE]);
        assert!(!protocol.kitty_active());
    }

    #[test]
    fn parses_replies_and_prefixes_like_upstream() {
        assert_eq!(parse_negotiation("\x1b[?7u"), Some(Negotiation::KittyFlags(7)));
        assert_eq!(parse_negotiation("\x1b[?0u"), Some(Negotiation::KittyFlags(0)));
        assert_eq!(parse_negotiation("\x1b[?u"), None);
        assert_eq!(
            parse_negotiation("\x1b[?62;4;52c"),
            Some(Negotiation::DeviceAttributes)
        );
        assert_eq!(parse_negotiation("\x1b[c"), None);
        assert!(is_negotiation_prefix("\x1b["));
        assert!(is_negotiation_prefix("\x1b[?62;4"));
        assert!(!is_negotiation_prefix("\x1b[A"));
    }
}
