//! Recover tool argument previews when a provider stops in the middle of JSON.
use json::JsonValue as Value;
use std::{cell::OnceCell, fmt::Write};

#[derive(Clone, Default)]
pub(crate) struct StreamingArguments {
    source: String,
    parsed: OnceCell<Value>,
}

impl StreamingArguments {
    pub fn append(&mut self, delta: &str) {
        if !delta.is_empty() {
            crate::unicode::push_joined(&mut self.source, delta);
            self.parsed.take();
        }
    }

    pub fn parsed(&self) -> &Value {
        self.parsed.get_or_init(|| parse(&self.source))
    }

    pub fn into_parsed(self) -> Value {
        self.parsed
            .into_inner()
            .unwrap_or_else(|| parse(&self.source))
    }

    pub fn cut_off(&self) -> bool {
        cut_off(&self.source)
    }

    pub fn release_source(&mut self) {
        self.parsed();
        self.source = String::new();
    }
}

/// Whether arguments still streaming in are worth parsing again. Parsing every small
/// delta of a large call costs the square of its size, so past 4 KiB wait until they
/// have grown by 1/64. Finished arguments are always parsed whole.
pub(crate) fn preview_due(parsed_len: &mut usize, len: usize) -> bool {
    let due = len < 4096 || len >= *parsed_len + *parsed_len / 64;
    if due {
        *parsed_len = len;
    }
    due
}

#[cfg(test)]
thread_local! { pub(crate) static PARSE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

pub(crate) fn parse_repaired(input: &str) -> Result<Value, json::Error> {
    let error = match json::parse(input) {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    let mut repaired = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_string = !in_string;
                repaired.push(ch);
            }
            '\\' if in_string => {
                repaired.push(ch);
                if let Some(next) = chars.next_if(|next| {
                    matches!(*next, '"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't' | 'u')
                }) {
                    repaired.push(next);
                } else {
                    repaired.push(ch);
                }
            }
            '\0'..='\x1f' if in_string => {
                write!(repaired, "\\u{:04x}", u32::from(ch)).unwrap();
            }
            _ => repaired.push(ch),
        }
    }
    if repaired == input {
        Err(error)
    } else {
        json::parse(&repaired)
    }
}

pub fn parse(input: &str) -> Value {
    #[cfg(test)]
    PARSE_CALLS.set(PARSE_CALLS.get() + 1);
    let mut value = json::parse(input).unwrap_or_else(|_| {
        // Pi's fallback parser trims the entire incomplete document before parsing.
        let rest =
            input.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{0085}'));
        let mut parser = Parser {
            input: rest,
            rest,
            malformed_string: false,
            unclosed: false,
        };
        let value = parser.value(0);
        if parser.malformed_string
            && let Ok(repaired) = parse_repaired(input)
        {
            return repaired;
        }
        value
            .filter(|value| !value.is_null())
            .unwrap_or_else(Value::new_object)
    });
    normalize_numbers(&mut value);
    value
}

/// Whether the finished arguments of a tool call stop early or break off at a quote that
/// was not escaped. `parse` still makes a value of them, for the preview; to run it would
/// write half a file or run half a command.
pub(crate) fn cut_off(input: &str) -> bool {
    if input.trim().is_empty() || parse_repaired(input).is_ok() {
        return false;
    }
    let rest = input.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    let mut parser = Parser { input: rest, rest, malformed_string: false, unclosed: false };
    // A quote left over after the value closed means a brace inside a string closed it early.
    parser.value(0).is_none() || parser.unclosed || parser.rest.contains('"')
}

fn normalize_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalize_numbers),
        Value::Object(object) => {
            for (_, child) in object.iter_mut() {
                normalize_numbers(child);
            }
        }
        Value::Number(number) => {
            if number.is_nan() {
                *value = Value::Null;
                return;
            }
            const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
            let (positive, mantissa, exponent) = number.as_parts();
            if mantissa == 0 {
                *value = 0.into();
            } else if !(-308..=15).contains(&exponent)
                || mantissa > MAX_SAFE_INTEGER / 10_u64.pow(exponent.max(0) as u32)
            {
                // Parse the exact decimal to get JavaScript's IEEE 754 rounding.
                let sign = if positive { "" } else { "-" };
                let rounded = format!("{sign}{mantissa}e{exponent}")
                    .parse::<f64>()
                    .unwrap_or(f64::NAN);
                *value = if rounded.is_finite() {
                    rounded.into()
                } else {
                    Value::Null
                };
            }
        }
        _ => {}
    }
}

struct Parser<'a> {
    input: &'a str,
    rest: &'a str,
    malformed_string: bool,
    /// An object or list did not come to its closing bracket.
    unclosed: bool,
}
impl Parser<'_> {
    fn skip_space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\n', '\r', '\t']);
    }
    fn eat(&mut self, prefix: char) -> bool {
        if let Some(rest) = self.rest.strip_prefix(prefix) {
            self.rest = rest;
            true
        } else {
            false
        }
    }
    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > 128 {
            return None;
        }
        self.skip_space();
        match self.rest.as_bytes().first()? {
            b'{' | b'[' => {
                let object = self.eat('{');
                if !object {
                    self.eat('[');
                }
                let mut value = if object {
                    Value::new_object()
                } else {
                    Value::new_array()
                };
                let mut closed = false;
                loop {
                    self.skip_space();
                    if self.eat(if object { '}' } else { ']' }) {
                        closed = true;
                        break;
                    }
                    if object {
                        let Some(key) = self.string() else {
                            break;
                        };
                        self.skip_space();
                        if !self.eat(':') {
                            break;
                        }
                        let Some(item) = self.value(depth + 1) else {
                            break;
                        };
                        value[key] = item;
                    } else {
                        let Some(item) = self.value(depth + 1) else {
                            break;
                        };
                        value.push(item).ok()?;
                    }
                    self.skip_space();
                    self.eat(',');
                }
                self.unclosed |= !closed;
                Some(value)
            }
            b'"' => self.string().map(Value::from),
            _ => {
                for (literal, value, min_prefix) in [
                    ("null", Value::Null, 1),
                    ("true", Value::Boolean(true), 1),
                    ("false", Value::Boolean(false), 1),
                    // JavaScript serializes non-finite numbers as null.
                    ("Infinity", Value::Number(json::number::NAN), 1),
                    ("-Infinity", Value::Number(json::number::NAN), 2),
                    ("NaN", Value::Number(json::number::NAN), 1),
                ] {
                    if let Some(rest) = self.rest.strip_prefix(literal) {
                        self.rest = rest;
                        return Some(value);
                    }
                    if self.rest.len() >= min_prefix && literal.starts_with(self.rest) {
                        self.rest = "";
                        return Some(value);
                    }
                }
                let end = if depth == 0 {
                    self.rest.len()
                } else {
                    self.rest.find([',', ']', '}']).unwrap_or(self.rest.len())
                };
                let start = self.input.len() - self.rest.len();
                let (token, rest) = self.rest.split_at(end);
                self.rest = rest;
                if token.is_empty() {
                    return None;
                }
                json::parse(token).ok().or_else(|| {
                    // Pi recovers against the last exponent marker in the full buffer.
                    let exponent = self.input.rfind('e')?;
                    json::parse(self.input.get(start..exponent)?).ok()
                })
            }
        }
    }
    fn string(&mut self) -> Option<String> {
        if !self.eat('"') {
            return None;
        }
        let source = self.rest;
        let mut text = String::new();
        while let Some(ch) = self.rest.chars().next() {
            self.rest = &self.rest[ch.len_utf8()..];
            match ch {
                '"' => break,
                '\\' => {
                    let Some(escape) = self.rest.chars().next() else {
                        break;
                    };
                    if escape == 'u' {
                        let Some(hex) = self.rest.get(1..5) else {
                            if self.rest[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
                                break;
                            }
                            return self.recover_malformed_string(source);
                        };
                        let Ok(high) = u16::from_str_radix(hex, 16) else {
                            return self.recover_malformed_string(source);
                        };
                        self.rest = &self.rest[5..];
                        if (0xd800..=0xdbff).contains(&high) {
                            let low = self
                                .rest
                                .strip_prefix("\\u")
                                .and_then(|s| s.get(..4))
                                .and_then(|s| u16::from_str_radix(s, 16).ok());
                            if let Some(low @ 0xdc00..=0xdfff) = low {
                                self.rest = &self.rest[6..];
                                text.push(char::from_u32(
                                    0x10000 + ((u32::from(high) - 0xd800) << 10) + u32::from(low)
                                        - 0xdc00,
                                )?);
                                continue;
                            }
                        }
                        text.push(
                            char::from_u32(high.into()).unwrap_or(char::REPLACEMENT_CHARACTER),
                        );
                    } else {
                        let decoded = match escape {
                            '"' | '/' | '\\' => escape,
                            'b' => '\x08',
                            'f' => '\x0c',
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            _ => return self.recover_malformed_string(source),
                        };
                        self.rest = &self.rest[escape.len_utf8()..];
                        text.push(decoded);
                    }
                }
                '\0'..='\x1f' => return self.recover_malformed_string(source),
                _ => text.push(ch),
            }
        }
        Some(text)
    }

    fn recover_malformed_string(&mut self, source: &str) -> Option<String> {
        self.malformed_string = true;
        let mut escaped = false;
        for ch in source.chars() {
            if ch == '"' && !escaped {
                return None;
            }
            escaped = ch == '\\' && !escaped;
        }
        // Pi's partial parser retries an unterminated string up to its last escape.
        self.rest = "";
        let prefix = &source[..source.rfind('\\')?];
        json::parse(&format!("\"{prefix}\""))
            .ok()
            .and_then(|mut value| value.take_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;
    #[test]
    fn repairs_string_literals_without_accepting_incomplete_documents() {
        assert_eq!(
            parse_repaired("{\"text\":\"raw\tline\\H\",\"quoted\":\"\\\"a\\\"\"}").unwrap(),
            object! {text:"raw\tline\\H",quoted:"\"a\""}
        );
        assert!(parse_repaired("{\"text\":\"raw\tline\\H\"").is_err());
        assert!(parse_repaired("{\"text\":\"invalid\\u12GH\"}").is_err());
    }
    #[test]
    fn arguments_that_break_off_are_told_from_whole_ones() {
        for whole in ["", " ", "{}", r#"{"a":"x"}"#, r#"{"a":"x",}"#, r#"{"a":"x"}}"#, "{\"a\":\"x\ty\\H\"}"] {
            assert!(!cut_off(whole), "{whole}");
        }
        for cut in ["{", r#"{"path":"a","content":"1\n2"#, r#"{"path":"a""#, r#"{"a":["x"}"#, r#"{"command":"rm -rf build/"old cache" dist"}"#, r#"{"content":"import os\nprint("hello")"}"#, "ls", r#"{"path":"a.py","content":"print("}")\nimport os\n"}"#, r#"{"command":"awk '{print "}"}' f && rm x"}"#] {
            assert!(cut_off(cut), "{cut}");
        }
    }
    #[test]
    fn streamed_numbers_follow_javascript_recovery_and_rounding() {
        for (source, expected) in [
            (r#"{"x":1e2 junk,"y":7}"#, r#"{"x":1,"y":7}"#),
            (r#"{"x":1e2 junk,"later":7}"#, "{}"),
            (r#"{"x":1e--2,"y":7}"#, r#"{"x":1,"y":7}"#),
            (r#"{"x":[1,1E+]}"#, r#"{"x":[1]}"#),
            (r#"{"x":[1,1 2]}"#, r#"{"x":[1]}"#),
            (r#"{"x":[nullfalse]}"#, r#"{"x":[null,false]}"#),
            (r#"{"x":9e308}"#, r#"{"x":null}"#),
            (r#"{"x":9007199254740993}"#, r#"{"x":9007199254740992}"#),
            ("n", "{}"),
            ("NaN", "null"),
        ] {
            assert_eq!(parse(source), json::parse(expected).unwrap(), "{source}");
        }
    }
    #[test]
    fn keeps_complete_fields_and_the_available_prefix_of_nested_values() {
        assert_eq!(
            parse(r#"{"command":"printf hello","timeout":"#),
            object! {command:"printf hello"}
        );
        assert_eq!(
            parse(r#"{"nested":[{"x":"snow \u2603 and \ud83c\udf28"#),
            object! {nested:[{x:"snow ☃ and 🌨"}]}
        );
        assert_eq!(parse(r#"{"x":"part\u12"#), object! {x:"part"});
        assert_eq!(parse(r#"{"x":[1,2e"#), object! {x:[1,2]});
        assert_eq!(parse(r#"{"x":fal"#), object! {x:false});
        assert_eq!(
            parse("{\"x\":\"raw\nline\\z\"}"),
            object! {x:"raw\nline\\z"}
        );
        assert_eq!(parse(r#"{"ok":1,"unfinished"#), object! {ok:1});
        assert_eq!(parse("{\"x\":\"preview \t"), object! {x:"preview"});
        assert_eq!(parse(r#"{"x":"preview "#), object! {x:"preview"});
        assert_eq!(parse(r#"{"x":"preview "}"#), object! {x:"preview "});
        assert_eq!(parse("{\"x\":\"preview\u{feff}"), object! {x:"preview"});
        assert_eq!(parse(r#"{"x":"invalid\H"#), object! {x:"invalid"});
        assert_eq!(parse(r#"{"x":"invalid\u12GH"#), object! {x:"invalid"});
        assert_eq!(parse("{\"x\":\"raw\tcontrol"), object! {});
        assert_eq!(parse(r#"{"ok":1,"x":"invalid\H""#), object! {ok:1});
        assert_eq!(
            parse(r#"{"x":[NaN,Infinity,-Infinity],"y":-Inf"#),
            object! {x:[Value::Null,Value::Null,Value::Null],y:Value::Null}
        );
    }
}
