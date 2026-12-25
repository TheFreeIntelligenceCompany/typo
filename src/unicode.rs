//! Reversible handling for JavaScript strings with unpaired UTF-16 surrogates.
//!
//! JSON accepts `\ud800` and JavaScript keeps the resulting lone UTF-16 code unit
//! in its strings. Rust `String` cannot store unpaired surrogates directly, so the
//! vendored JSON parser encodes lone surrogate escapes using the Unicode
//! noncharacter `U+FDD0` (`\u{FDD0}hXXXX` / `\u{FDD0}lXXXX`, with literal
//! `\u{FDD0}` escaped as `\u{FDD0}0`), and the JSON serializer emits the original
//! `\uXXXX` escape back. Using a Unicode noncharacter avoids colliding with ASCII
//! control characters such as `Ctrl+A` (`\u{0001}`).

use json::JsonValue as Value;
use std::borrow::Cow;

pub(crate) const MARKER: char = '\u{FDD0}';

#[derive(Clone, Copy)]
struct Marker {
    high: bool,
    unit: u16,
    literal: bool,
    len: usize,
}

impl Marker {
    fn combine(self, low: Marker) -> Option<char> {
        (!self.literal && self.high && !low.literal && !low.high)
            .then(|| 0x10000 + ((self.unit as u32 - 0xd800) << 10) + (low.unit as u32 - 0xdc00))
            .and_then(char::from_u32)
    }
}

fn marker_at(text: &str, at: usize) -> Option<Marker> {
    if !text[at..].starts_with(MARKER) {
        return None;
    }
    let mut chars = text[at + MARKER.len_utf8()..].chars();
    let tag = chars.next()?;
    if tag == '0' {
        return Some(Marker {
            high: false,
            unit: 0,
            literal: true,
            len: MARKER.len_utf8() + 1,
        });
    }
    if tag != 'h' && tag != 'l' {
        return None;
    }
    let mut unit = 0u16;
    for _ in 0..4 {
        unit = (unit << 4) | chars.next()?.to_digit(16)? as u16;
    }
    Some(Marker {
        high: tag == 'h',
        unit,
        literal: false,
        len: MARKER.len_utf8() + 5,
    })
}

/// Join any adjacent high+low surrogate markers after concatenating streamed deltas.
pub(crate) fn combine_markers(text: &mut String) -> bool {
    if !text.contains(MARKER) {
        return false;
    }
    let mut output = String::with_capacity(text.len());
    let mut at = 0;
    let mut changed = false;
    while at < text.len() {
        if text[at..].starts_with(MARKER)
            && let Some(high) = marker_at(text, at)
            && !high.literal
            && high.high
        {
            let next = at + high.len;
            if let Some(low) = marker_at(text, next)
                && let Some(combined) = high.combine(low)
            {
                output.push(combined);
                at = next + low.len;
                changed = true;
                continue;
            }
        }
        let ch = text[at..].chars().next().expect("valid UTF-8 boundary");
        output.push(ch);
        at += ch.len_utf8();
    }
    if changed {
        *text = output;
    }
    changed
}

/// Append a streamed delta to text that has already been joined. A new pair can only lie
/// across the seam or inside the delta, so only the end is read again: a whole-text scan
/// per delta takes quadratic time once one marker is in it.
pub(crate) fn push_joined(text: &mut String, delta: &str) {
    // A marker is at most 8 bytes, so a high one ending the old text starts after this.
    let mut from = text.len().saturating_sub(16);
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    text.push_str(delta);
    if text[from..].contains(MARKER) {
        let mut tail = text.split_off(from);
        combine_markers(&mut tail);
        text.push_str(&tail);
    }
}

/// Pi's `sanitizeSurrogates`: keep combined valid pairs, drop unpaired surrogates.
pub(crate) fn sanitize(text: &str) -> Cow<'_, str> {
    if !text.contains(MARKER) {
        return Cow::Borrowed(text);
    }
    let mut output = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with(MARKER)
            && let Some(marker) = marker_at(text, at)
        {
            if marker.literal {
                output.push(MARKER);
                at += marker.len;
                continue;
            }
            let next = at + marker.len;
            if marker.high
                && let Some(low) = marker_at(text, next)
                && let Some(combined) = marker.combine(low)
            {
                output.push(combined);
                at = next + low.len;
                continue;
            }
            at = next;
            continue;
        }
        let ch = text[at..].chars().next().expect("valid UTF-8 boundary");
        output.push(ch);
        at += ch.len_utf8();
    }
    Cow::Owned(output)
}

/// Streamed text as the screen shows it: markers never appear, and while more is coming
/// the first half of a surrogate pair is held back until the second arrives.
pub(crate) fn displayable(text: &str, streaming: bool) -> Cow<'_, str> {
    let held = text.rfind(MARKER).filter(|&at| {
        streaming
            && marker_at(text, at).is_some_and(|marker| marker.high && !marker.literal && at + marker.len == text.len())
    });
    replace_lone(&text[..held.unwrap_or(text.len())])
}

/// Convert internal markers to valid UTF-8 for stdout/files (Node replaces lone
/// UTF-16 surrogates with U+FFFD when encoding to UTF-8).
pub(crate) fn replace_lone(text: &str) -> Cow<'_, str> {
    if !text.contains(MARKER) {
        return Cow::Borrowed(text);
    }
    let mut output = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with(MARKER)
            && let Some(marker) = marker_at(text, at)
        {
            if marker.literal {
                output.push(MARKER);
                at += marker.len;
                continue;
            }
            let next = at + marker.len;
            if marker.high
                && let Some(low) = marker_at(text, next)
                && let Some(combined) = marker.combine(low)
            {
                output.push(combined);
                at = next + low.len;
                continue;
            }
            output.push('\u{fffd}');
            at = next;
            continue;
        }
        let ch = text[at..].chars().next().expect("valid UTF-8 boundary");
        output.push(ch);
        at += ch.len_utf8();
    }
    Cow::Owned(output)
}

pub(crate) fn sanitize_value(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Cow::Owned(clean) = sanitize(text) {
                *text = clean;
            }
        }
        Value::Short(text) => {
            if let Cow::Owned(clean) = sanitize(text) {
                *value = Value::String(clean);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(sanitize_value),
        Value::Object(object) => object.iter_mut().for_each(|(_, v)| sanitize_value(v)),
        _ => {}
    }
}

pub(crate) fn sanitized_dump(value: &Value) -> String {
    let mut value = value.clone();
    sanitize_value(&mut value);
    value.dump()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_lone_surrogates_and_preserves_ctrl_a() {
        let parsed = json::parse(r#"{"x":"a\ud800b","ctrl":"\u0001","lit":"a\\ud800b"}"#).unwrap();
        assert_eq!(parsed["ctrl"].as_str(), Some("\u{0001}"));
        assert_eq!(
            parsed.dump(),
            r#"{"x":"a\ud800b","ctrl":"\u0001","lit":"a\\ud800b"}"#
        );
    }

    #[test]
    fn valid_surrogate_pairs_remain_real_unicode() {
        let parsed = json::parse(r#""a\ud83d\ude00b""#).unwrap();
        assert_eq!(parsed.as_str(), Some("a😀b"));
        assert_eq!(parsed.dump(), r#""a😀b""#);
    }

    #[test]
    fn split_surrogates_combine_across_stream_chunks() {
        let mut text = json::parse(r#""a\ud83d""#)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned();
        let low = json::parse(r#""\ude00b""#).unwrap();
        text.push_str(low.as_str().unwrap());
        assert!(combine_markers(&mut text));
        assert_eq!(text, "a😀b");
    }

    #[test]
    fn lone_surrogates_sanitize_for_providers_and_replace_for_utf8_output() {
        let lone = json::parse(r#""a\ud800b""#).unwrap();
        assert_eq!(sanitize(lone.as_str().unwrap()).as_ref(), "ab");
        assert_eq!(replace_lone(lone.as_str().unwrap()).as_ref(), "a\u{fffd}b");
        assert!(json::parse(r#""\ud83d\u12""#).is_err());
        assert!(json::parse(r#""\ud83d\ud83d""#).is_ok());
    }
}

#[cfg(test)]
mod join_tests {
    use super::*;

    #[test]
    fn joining_delta_by_delta_equals_joining_the_whole_text() {
        let parts = ["a", "é", "\u{fdd0}hd83d", "\u{fdd0}lde00", "\u{fdd0}0", "\u{fdd0}ldc00", "hd83d", "0123456789abcdef"];
        let mut seed = 0x5eed_u64;
        for _ in 0..3_000 {
            let (mut whole, mut joined, mut delta) = (String::new(), String::new(), String::new());
            for _ in 0..12 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let part = parts[seed as usize % parts.len()];
                whole.push_str(part);
                delta.push_str(part);
                if seed >> 32 & 1 == 0 {
                    push_joined(&mut joined, &delta);
                    delta.clear();
                }
            }
            push_joined(&mut joined, &delta);
            combine_markers(&mut whole);
            assert_eq!(joined, whole, "seed {seed}");
        }
    }

    #[test]
    fn a_pair_split_across_deltas_reaches_the_screen_whole() {
        let mut live = crate::interactive::transcript::Live::default();
        let mut out = Vec::new();
        for delta in ["smile \u{fdd0}hd83d", "\u{fdd0}lde00 end \u{fdd0}ldc00"] {
            let event = json::object! {"type":"message_update",assistantMessageEvent:{"type":"text_delta",contentIndex:0,delta:delta}};
            live.render(&event, false, false, &Default::default(), &mut out).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(40));
            live.flush_held(&mut out).unwrap();
        }
        let shown = String::from_utf8(out).unwrap();
        assert!(shown.contains('\u{1f600}') && shown.contains('\u{fffd}') && !shown.contains(MARKER), "{shown:?}");
    }

    #[test]
    fn a_lone_surrogate_does_not_make_later_deltas_slow() {
        let started = std::time::Instant::now();
        let mut text = "\u{fdd0}hd800".to_owned();
        for _ in 0..20_000 {
            push_joined(&mut text, "twenty bytes of text");
        }
        assert!(started.elapsed().as_secs() < 1, "{:?}", started.elapsed());
    }
}
