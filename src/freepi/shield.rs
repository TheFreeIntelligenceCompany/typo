//! Session-local Secret Shield placeholders. No values are persisted.
use json::JsonValue;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

const PLACEHOLDER_PREFIX: &str = "[[TYPOSHIELD:";
const PLACEHOLDER_MAX: usize = 96;
const SPAN_LIMIT: usize = 2048;
const MAX_SCAN_BYTES: usize = 2 * 1024 * 1024;
const MAX_SECRET_BYTES: usize = 32 * 1024;
const MAX_SESSIONS: usize = 64;
const MAX_SESSION_SECRETS: usize = 4096;
const MAX_SESSION_SECRET_BYTES: usize = 4 * 1024 * 1024;
const MAX_PEM_HEADER_BYTES: usize = 256;
const MAX_PEM_BODY_CHARS: usize = 20_000;

static ENABLED: AtomicBool = AtomicBool::new(false);
static SESSIONS: OnceLock<Mutex<HashMap<String, Arc<Mutex<SecretShield>>>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, Arc<Mutex<SecretShield>>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub(crate) fn set_enabled(next: bool) {
    ENABLED.store(next, Ordering::Release);
}

pub(crate) fn status() -> (bool, usize) {
    let map = sessions().lock().unwrap_or_else(|error| error.into_inner());
    (
        enabled(),
        map.values()
            .map(|shield| {
                shield
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .count()
            })
            .sum(),
    )
}

pub(crate) fn clear_session(session: &str) {
    let mut map = sessions().lock().unwrap_or_else(|error| error.into_inner());
    if let Some(shield) = map.remove(session) {
        shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
}

pub(crate) fn clear_all() {
    let mut map = sessions().lock().unwrap_or_else(|error| error.into_inner());
    for shield in map.values() {
        shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
    map.clear();
}

pub(crate) fn for_request(
    session: Option<&str>,
) -> Result<Option<Arc<Mutex<SecretShield>>>, crate::Error> {
    if !enabled() {
        return Ok(None);
    }
    let Some(session) = session else {
        return Ok(Some(Arc::new(Mutex::new(SecretShield::new(true)?))));
    };
    let mut map = sessions().lock().unwrap_or_else(|error| error.into_inner());
    if let Some(shield) = map.get(session) {
        return Ok(Some(Arc::clone(shield)));
    }
    if map.len() >= MAX_SESSIONS
        && let Some(oldest) = map.keys().next().cloned()
        && let Some(shield) = map.remove(&oldest)
    {
        shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
    let shield = Arc::new(Mutex::new(SecretShield::new(true)?));
    map.insert(session.to_owned(), Arc::clone(&shield));
    Ok(Some(shield))
}

pub(crate) fn for_provider(
    provider: &str,
    session: Option<&str>,
) -> Result<Option<Arc<Mutex<SecretShield>>>, crate::Error> {
    if crate::freepi::is_freepi_provider(provider) {
        for_request(session)
    } else {
        Ok(None)
    }
}

#[derive(Clone, Debug)]
struct Span {
    start: usize,
    end: usize,
    kind: &'static str,
}
fn patterns() -> &'static Vec<(regex::Regex, &'static str)> {
    static P: OnceLock<Vec<(regex::Regex, &'static str)>> = OnceLock::new();
    P.get_or_init(|| {
        [
        (r"\bsk-ant-[A-Za-z0-9_-]{20,255}","API_KEY"),(r"\bsk-or-v1-[A-Za-z0-9]{32,255}","API_KEY"),(r"\bsk-[A-Za-z0-9_-]{20,255}","API_KEY"),
        (r"\bAIza[0-9A-Za-z_-]{35}","API_KEY"),(r"\b[sr]k_(?:live|test)_[0-9A-Za-z]{20,255}","API_KEY"),
        (r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,255}","API_KEY"),(r"\bgithub_pat_[A-Za-z0-9_]{22,255}","API_KEY"),
        (r"\bglpat-[A-Za-z0-9_-]{20,255}","API_KEY"),(r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b","API_KEY"),
        (r"\bxox[baprs]-[A-Za-z0-9-]{10,255}","API_KEY"),(r"\bhf_[A-Za-z0-9]{30,255}","API_KEY"),
        (r"\bBearer\s+[A-Za-z0-9._~+/=-]{16,512}","TOKEN"),(r"\bBasic\s+[A-Za-z0-9+/=]{8,}","TOKEN"),
        (r#"(?i)(?:api[_-]?key|secret|token|password|private[_-]?key)\s*[:=]\s*(?:"[^"\r\n]{8,}"|'[^'\r\n]{8,}'|[^\s,;]{8,})"#,"CREDENTIAL"),
        (r"(?i)(?:^|[^A-Za-z0-9_-])eyJ[A-Za-z0-9_-]{8,512}\.[A-Za-z0-9_-]{8,8192}\.[A-Za-z0-9_-]{8,1024}","TOKEN"),
        (r"\b(?:nsec1[02-9ac-hj-np-z]{58}|AGE-SECRET-KEY-1[QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L]{58}|suiprivkey1[02-9ac-hj-np-z]{58,64})\b","PRIVATE_KEY"),
        (r"\b[xyzt]prv[1-9A-HJ-NP-Za-km-z]{100,115}\b","PRIVATE_KEY"),
        (r"\b[5KL9c][1-9A-HJ-NP-Za-km-z]{50,51}\b","PRIVATE_KEY"),
        (r"\b(?:0x)?[0-9a-fA-F]{64}\b","PRIVATE_KEY"),
        ]
        .into_iter()
        .map(|(pattern, kind)| {
            let regex = regex::Regex::new(pattern).unwrap_or_else(|error| {
                panic!("invalid built-in Secret Shield pattern {pattern:?}: {error}")
            });
            (regex, kind)
        })
        .collect()
    })
}
fn crypto_context(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    [
        "private key",
        "priv key",
        "secret key",
        "wallet key",
        "signer",
        "deployer",
        "keystore",
        "eth key",
        "evm key",
        "foundry",
        "hardhat",
        "mnemonic",
        "seed phrase",
        "recovery phrase",
        "secret phrase",
        "wallet phrase",
        "bip39",
        "passphrase",
    ]
    .iter()
    .any(|x| low.contains(x))
}
fn pem_marker_end(text: &str, marker: &str) -> Option<usize> {
    let after_marker = text.strip_prefix(marker)?;
    let delimiter = after_marker.find("-----")?;
    if delimiter > MAX_PEM_HEADER_BYTES {
        return None;
    }
    let header = &after_marker[..delimiter];
    if !header.ends_with("PRIVATE KEY")
        || !header
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte == b' ')
    {
        return None;
    }
    Some(marker.len() + delimiter + 5)
}
fn pem_spans(text: &str) -> Vec<Span> {
    let mut found = Vec::new();
    let mut search = 0;
    while let Some(relative) = text[search..].find("-----BEGIN ") {
        let start = search + relative;
        let Some(header_end) = pem_marker_end(&text[start..], "-----BEGIN ") else {
            search = start + "-----BEGIN ".len();
            continue;
        };
        let body_start = start + header_end;
        let mut body_end = body_start;
        let mut chars = 0;
        for (offset, ch) in text[body_start..].char_indices() {
            if chars == MAX_PEM_BODY_CHARS
                || !(ch.is_whitespace()
                    || ch.is_ascii_alphanumeric()
                    || matches!(ch, '+' | '/' | '=' | '\\'))
            {
                break;
            }
            body_end = body_start + offset + ch.len_utf8();
            chars += 1;
        }
        if let Some(end_len) = pem_marker_end(&text[body_end..], "-----END ") {
            found.push(Span {
                start,
                end: body_end + end_len,
                kind: "PRIVATE_KEY",
            });
            search = body_end + end_len;
        } else if chars >= 20 {
            found.push(Span {
                start,
                end: body_end,
                kind: "PRIVATE_KEY",
            });
            search = body_end;
        } else {
            search = body_start;
        }
    }
    found
}
fn spans(text: &str) -> Vec<Span> {
    let mut found = pem_spans(text);
    for (re, kind) in patterns() {
        if *kind == "PRIVATE_KEY"
            && (re.as_str().contains("[0-9a-fA-F]{64}")
                || re.as_str().contains("[xyzt]prv")
                || re.as_str().contains("[5KL9c]"))
            && !crypto_context(text)
        {
            continue;
        }
        for m in re.find_iter(text) {
            if m.len() > MAX_SECRET_BYTES {
                continue;
            }
            let mut start = m.start();
            if re.as_str().contains("AIza")
                && text[m.end()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                continue;
            }
            if re.as_str().contains("eyJ") {
                if text[m.end()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    continue;
                }
                let lower = m.as_str().to_ascii_lowercase();
                start += lower.find("eyj").unwrap_or(0);
            }
            found.push(Span {
                start,
                end: m.end(),
                kind: *kind,
            });
            if found.len() >= SPAN_LIMIT {
                break;
            }
        }
        if found.len() >= SPAN_LIMIT {
            break;
        }
    }
    // Context-gated recovery phrases: only common lengths in nearby key/seed context.
    {
        static WORDS: OnceLock<regex::Regex> = OnceLock::new();
        let re = WORDS.get_or_init(|| {
            regex::Regex::new(r"\b[a-z]{3,8}(?:[ \t]+[a-z]{3,8}){11,23}\b").unwrap()
        });
        for m in re.find_iter(text) {
            let count = m.as_str().split_ascii_whitespace().count();
            let before = &text[..m.start()];
            let after = &text[m.end()..];
            let lo = before.char_indices().rev().nth(120).map_or(0, |(i, _)| i);
            let hi = after
                .char_indices()
                .nth(120)
                .map_or(text.len(), |(i, _)| m.end() + i);
            if m.len() <= MAX_SECRET_BYTES
                && matches!(count, 12 | 15 | 18 | 21 | 24)
                && crypto_context(&text[lo..hi])
            {
                found.push(Span {
                    start: m.start(),
                    end: m.end(),
                    kind: "RECOVERY_PHRASE",
                });
                if found.len() >= SPAN_LIMIT {
                    break;
                }
            }
        }
    }
    found.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| b.end.cmp(&a.end)));
    let mut out: Vec<Span> = Vec::new();
    for s in found {
        if let Some(last) = out.last_mut() {
            if s.start < last.end {
                if s.end > last.end {
                    last.end = s.end;
                    last.kind = s.kind;
                }
                continue;
            }
        }
        out.push(s);
    }
    out
}

pub(crate) struct SecretShield {
    enabled: bool,
    nonce: String,
    next: u64,
    secrets: HashMap<String, String>,
    secret_bytes: usize,
}
impl SecretShield {
    pub(crate) fn new(enabled: bool) -> Result<Self, crate::Error> {
        let mut bytes = [0u8; 16];
        getrandom::getrandom(&mut bytes)
            .map_err(|_| std::io::Error::other("Secret Shield initialization failed"))?;
        Ok(Self {
            enabled,
            nonce: bytes.iter().map(|b| format!("{b:02x}")).collect(),
            next: 1,
            secrets: HashMap::new(),
            secret_bytes: 0,
        })
    }
    pub(crate) fn clear(&mut self) {
        self.secrets.clear();
        self.secret_bytes = 0;
    }
    pub(crate) fn count(&self) -> usize {
        self.secrets.len()
    }
    pub(crate) fn scrub(&mut self, text: &str) -> String {
        if !self.enabled || text.is_empty() || text.len() > MAX_SCAN_BYTES {
            return text.to_owned();
        }
        let list = spans(text);
        if list.is_empty() {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0;
        for s in list {
            if s.start < cursor
                || s.end > text.len()
                || !text.is_char_boundary(s.start)
                || !text.is_char_boundary(s.end)
            {
                continue;
            }
            out.push_str(&text[cursor..s.start]);
            let raw = &text[s.start..s.end];
            let token =
                if let Some((token, _)) = self.secrets.iter().find(|(_, v)| v.as_str() == raw) {
                    token.clone()
                } else if self.secrets.len() >= MAX_SESSION_SECRETS
                    || self.secret_bytes.saturating_add(raw.len()) > MAX_SESSION_SECRET_BYTES
                {
                    format!("{PLACEHOLDER_PREFIX}{}:REDACTED]]", self.nonce)
                } else {
                    let token = loop {
                        let candidate = format!(
                            "{PLACEHOLDER_PREFIX}{}:{}:{}]]",
                            self.nonce, self.next, s.kind
                        );
                        self.next += 1;
                        if !text.contains(&candidate) && !self.secrets.contains_key(&candidate) {
                            break candidate;
                        }
                    };
                    self.secret_bytes += raw.len();
                    self.secrets.insert(token.clone(), raw.to_owned());
                    token
                };
            out.push_str(&token);
            cursor = s.end;
        }
        out.push_str(&text[cursor..]);
        out
    }
    pub(crate) fn restore(&self, text: &str) -> String {
        if text.is_empty() || text.len() > 1024 * 1024 || self.secrets.is_empty() {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0;
        while let Some(rel) = text[cursor..].find(PLACEHOLDER_PREFIX) {
            let start = cursor + rel;
            out.push_str(&text[cursor..start]);
            let Some(close_rel) = text[start..].find("]]") else {
                out.push_str(&text[start..]);
                return out;
            };
            let end = start + close_rel + 2;
            let candidate = &text[start..end];
            if let Some(secret) = self.secrets.get(candidate) {
                out.push_str(secret);
            } else {
                out.push_str(candidate);
            }
            cursor = end;
        }
        out.push_str(&text[cursor..]);
        out
    }
    /// Recursively scrub content passed by the caller; callers should pass message content only.
    pub(crate) fn scrub_value(&mut self, value: &mut JsonValue) {
        if !self.enabled {
            return;
        }
        match value {
            JsonValue::Short(s) => *value = self.scrub(s).into(),
            JsonValue::String(s) => *s = self.scrub(s),
            JsonValue::Array(a) => {
                for v in a {
                    self.scrub_value(v)
                }
            }
            JsonValue::Object(o) => {
                if o["type"] == "image" || o["type"] == "image_url" {
                    return;
                }
                let image = o["mimeType"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("image/"));
                for (k, v) in o.iter_mut() {
                    if image && k == "data" {
                        continue;
                    }
                    if matches!(k, "arguments" | "input") {
                        self.scrub_data(v);
                    } else if content_key(k) {
                        self.scrub_value(v);
                    }
                }
            }
            _ => (),
        }
    }
    fn scrub_data(&mut self, value: &mut JsonValue) {
        match value {
            JsonValue::Short(text) => *value = self.scrub(text).into(),
            JsonValue::String(text) => *text = self.scrub(text),
            JsonValue::Array(items) => {
                for item in items {
                    self.scrub_data(item);
                }
            }
            JsonValue::Object(fields) => {
                // Tool arguments are data, even when the model supplies a
                // field named "type". Only message blocks can contain images.
                for (_, item) in fields.iter_mut() {
                    self.scrub_data(item);
                }
            }
            _ => {}
        }
    }
    /// A tool can receive restored text without the original context that
    /// identified it as sensitive. Reuse the session's placeholders and refuse
    /// unchecked input or secret field names before handing it to a service.
    pub(crate) fn scrub_hosted_args(&mut self, args: &mut JsonValue) -> Result<(), crate::Error> {
        if !self.enabled {
            return Ok(());
        }
        fn check(shield: &mut SecretShield, value: &mut JsonValue) -> Result<(), crate::Error> {
            match value {
                JsonValue::Array(items) => {
                    for item in items {
                        check(shield, item)?;
                    }
                }
                JsonValue::Object(fields) => {
                    for (key, item) in fields.iter_mut() {
                        if key.len() > MAX_SCAN_BYTES
                            || shield.scrub(key) != key
                            || shield.secrets.values().any(|raw| key.contains(raw))
                        {
                            return Err(
                                "Secret Shield blocked a sensitive tool argument name.".into()
                            );
                        }
                        check(shield, item)?;
                    }
                }
                JsonValue::String(text) => {
                    if text.len() > MAX_SCAN_BYTES {
                        return Err(
                            "Secret Shield could not check an oversized tool argument.".into()
                        );
                    }
                    for (token, raw) in &shield.secrets {
                        if text.contains(raw) {
                            *text = text.replace(raw, token);
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        }
        self.scrub_data(args);
        check(self, args)
    }
    /// Scrub user-visible request content only; provider metadata and tool schemas stay untouched.
    pub(crate) fn scrub_request(&mut self, request: &mut JsonValue) {
        for key in [
            "input",
            "contents",
            "system",
            "systemPrompt",
            "system_prompt",
            "instructions",
            "prompt",
        ] {
            if request.has_key(key) {
                self.scrub_value(&mut request[key]);
            }
        }
        if request["messages"].is_array() {
            for msg in request["messages"].members_mut() {
                if msg.has_key("content") {
                    self.scrub_value(&mut msg["content"]);
                }
                if msg.has_key("parts") {
                    self.scrub_value(&mut msg["parts"]);
                }
                for call in msg["tool_calls"].members_mut() {
                    if call.has_key("function") && call["function"].has_key("arguments") {
                        self.scrub_data(&mut call["function"]["arguments"]);
                    }
                }
                if msg.has_key("function_call") && msg["function_call"].has_key("arguments") {
                    self.scrub_data(&mut msg["function_call"]["arguments"]);
                }
            }
        }
    }
    pub(crate) fn restore_value(&self, value: &mut JsonValue) {
        match value {
            JsonValue::String(text) => *text = self.restore(text),
            JsonValue::Array(items) => {
                for item in items {
                    self.restore_value(item);
                }
            }
            JsonValue::Object(fields) => {
                if fields["type"] == "image" || fields["type"] == "image_url" {
                    return;
                }
                for (key, value) in fields.iter_mut() {
                    if matches!(key, "arguments" | "input") {
                        self.restore_data(value);
                    } else if content_key(key) {
                        self.restore_value(value);
                    }
                }
            }
            _ => {}
        }
    }
    fn restore_data(&self, value: &mut JsonValue) {
        match value {
            JsonValue::String(text) => *text = self.restore(text),
            JsonValue::Array(items) => {
                for item in items {
                    self.restore_data(item);
                }
            }
            JsonValue::Object(fields) => {
                if fields["type"] == "image" || fields["type"] == "image_url" {
                    return;
                }
                let image = fields["mimeType"]
                    .as_str()
                    .is_some_and(|mime| mime.starts_with("image/"));
                for (key, item) in fields.iter_mut() {
                    if !(image && key == "data") {
                        self.restore_data(item);
                    }
                }
            }
            _ => {}
        }
    }
    fn has_token_prefix(&self, text: &str) -> bool {
        self.secrets.keys().any(|token| token.starts_with(text))
    }
}

pub(crate) fn content_key(key: &str) -> bool {
    matches!(
        key,
        "content"
            | "parts"
            | "text"
            | "thinking"
            | "reasoning"
            | "reasoning_content"
            | "reasoning_text"
            | "summary"
            | "arguments"
            | "input"
            | "input_text"
            | "output_text"
            | "instructions"
            | "prompt"
            | "refusal"
            | "function_call"
            | "messages"
            | "choices"
            | "delta"
            | "message"
            | "tool_calls"
            | "function"
            | "output"
            | "response"
            | "item"
            | "content_block"
    )
}

#[derive(Clone)]
pub(crate) struct StreamRestorer {
    shield: Arc<Mutex<SecretShield>>,
    pending: String,
}
impl StreamRestorer {
    pub(crate) fn new(shield: Arc<Mutex<SecretShield>>) -> Self {
        Self {
            shield,
            pending: String::new(),
        }
    }
    pub(crate) fn push(&mut self, chunk: &str) -> String {
        let mut joined = std::mem::take(&mut self.pending);
        joined.push_str(chunk);
        let start = joined.rfind(PLACEHOLDER_PREFIX);
        if let Some(i) = start {
            let tail = &joined[i..];
            let known_prefix = self
                .shield
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .has_token_prefix(tail);
            if !tail.contains("]]") && known_prefix && tail.len() <= PLACEHOLDER_MAX {
                self.pending = joined[i..].to_owned();
                joined.truncate(i);
            }
        }
        self.shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .restore(&joined)
    }
    #[allow(dead_code)]
    pub(crate) fn flush(&mut self) -> String {
        self.shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .restore(&std::mem::take(&mut self.pending))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_builtin_secret_patterns_compile() {
        assert_eq!(patterns().len(), 19);
    }
    #[test]
    fn masks_and_restores_multiline_pem_shaped_text() {
        let mut shield = SecretShield::new(true).unwrap();
        let raw = "-----BEGIN RSA PRIVATE KEY-----\nExamplePlaceholderData\n-----END RSA PRIVATE KEY-----";
        let masked = shield.scrub(raw);
        assert!(!masked.contains("ExamplePlaceholderData"));
        assert_eq!(shield.restore(&masked), raw);
    }
    #[test]
    fn masks_google_key_with_unicode_and_adjacent_separators() {
        let mut shield = SecretShield::new(true).unwrap();
        let key = format!("AIza{}", "g".repeat(35));
        let raw = format!("前({key}),後");
        let masked = shield.scrub(&raw);
        assert!(!masked.contains(&key));
        assert!(masked.starts_with("前(") && masked.ends_with("),後"));
        assert_eq!(shield.restore(&masked), raw);
    }
    #[test]
    fn masks_jwt_with_unicode_and_adjacent_separators() {
        let mut shield = SecretShield::new(true).unwrap();
        let jwt = "eyJHeaderAB.eyJPayloadAB.eyJSignatureAB";
        let raw = format!("前({jwt}),後");
        let masked = shield.scrub(&raw);
        assert!(!masked.contains(jwt));
        assert!(masked.starts_with("前(") && masked.ends_with("),後"));
        assert_eq!(shield.restore(&masked), raw);
    }
    #[test]
    fn does_not_mask_jwt_with_oversized_signature() {
        let mut shield = SecretShield::new(true).unwrap();
        let raw = format!("eyJHeaderAB.eyJPayloadAB.{}", "S".repeat(1025));
        assert_eq!(shield.scrub(&raw), raw);
    }
    #[test]
    fn masks_and_restores_unicode_context() {
        let mut s = SecretShield::new(true).unwrap();
        let original = format!("你好 sk-ant-{} 世界", "A".repeat(32));
        let masked = s.scrub(&original);
        assert!(masked.contains("你好 ") && masked.contains(" 世界"));
        assert!(!masked.contains("sk-ant-"));
        assert_eq!(s.restore(&masked), original);
    }
    #[test]
    fn masks_context_gated_recovery_phrase_without_changing_other_prose() {
        let mut s = SecretShield::new(true).unwrap();
        let phrase = "cabin ability absent absorb access accident account achieve acid acoustic acquire adapt";
        let raw = format!("Seed phrase: {phrase}. ordinary words remain.");
        let masked = s.scrub(&raw);
        assert!(!masked.contains(phrase));
        assert!(masked.contains("ordinary words remain."));
        assert_eq!(s.restore(&masked), raw);
        let ordinary = format!("{phrase} appears in documentation.");
        assert_eq!(s.scrub(&ordinary), ordinary);
    }
    #[test]
    fn placeholder_like_user_text_is_not_resolved() {
        let mut s = SecretShield::new(true).unwrap();
        let fake = "[[TYPOSHIELD:deadbeef:1:SECRET]]";
        let value = format!("{fake} ghp_{}", "a".repeat(40));
        let masked = s.scrub(&value);
        assert!(masked.contains(fake));
        assert_eq!(s.restore(&masked), value);
    }
    #[test]
    fn placeholders_are_session_scoped_and_clearable() {
        let mut a = SecretShield::new(true).unwrap();
        let mut b = SecretShield::new(true).unwrap();
        let raw = format!("sk-{}", "x".repeat(24));
        let token = a.scrub(&raw);
        assert_ne!(token, b.scrub(&raw));
        assert_eq!(b.restore(&token), token);
        a.clear();
        assert_eq!(a.restore(&token), token);
    }
    #[test]
    fn disabled_is_exact_passthrough() {
        let mut s = SecretShield::new(false).unwrap();
        let raw = format!("ghp_{}", "a".repeat(40));
        assert_eq!(s.scrub(&raw), raw);
        let mut v = JsonValue::String(raw.clone());
        s.scrub_value(&mut v);
        assert_eq!(v.as_str(), Some(raw.as_str()));
    }
    #[test]
    fn stream_restores_tokens_split_across_chunks() {
        let s = Arc::new(Mutex::new(SecretShield::new(true).unwrap()));
        let raw = format!("Bearer {}", "T".repeat(24));
        let token = s.lock().unwrap().scrub(&raw);
        let mut r = StreamRestorer::new(Arc::clone(&s));
        let cut = token.len() / 2;
        assert_eq!(r.push(&token[..cut]), "");
        assert_eq!(r.push(&token[cut..]), raw);
        assert_eq!(r.flush(), "");
    }

    #[test]
    fn masks_short_strings_and_restored_values_inside_nested_tool_arguments() {
        let mut shield = SecretShield::new(true).unwrap();
        let secret = format!("Basic {}", "T".repeat(12));
        let placeholder = shield.scrub(&secret);
        let mut request = json::object! {messages: [
            {role:"user", content:secret.as_str()},
            {role:"assistant", tool_calls:[{function:{arguments:{
                type:"image", query:shield.restore(&placeholder), options:[secret.as_str()]
            }}}]}
        ]};
        shield.scrub_request(&mut request);
        assert_eq!(request["messages"][0]["content"], placeholder);
        let args = &request["messages"][1]["tool_calls"][0]["function"]["arguments"];
        assert_eq!(args["query"], placeholder);
        assert_eq!(args["options"][0], placeholder);
        assert_eq!(args["type"], "image");
    }

    #[test]
    fn scrubs_request_content_without_touching_ids_metadata_or_tool_schemas() {
        let mut shield = SecretShield::new(true).unwrap();
        let secret = format!("sk-ant-{}", "A".repeat(32));
        let request = format!(
            r#"{{"messages":[{{"id":"{secret}","role":"user","content":"body {secret}"}},{{"tool_calls":[{{"function":{{"arguments":"{secret}"}}}}]}}],"tools":[{{"description":"{secret}"}}],"metadata":{{"tag":"{secret}"}}}}"#
        );
        let mut request = json::parse(&request).unwrap();
        shield.scrub_request(&mut request);
        assert_eq!(request["messages"][0]["id"], secret);
        assert_eq!(request["tools"][0]["description"], secret);
        assert_eq!(request["metadata"]["tag"], secret);
        let masked = request["messages"][0]["content"].as_str().unwrap();
        assert!(!masked.contains("sk-ant-"));
        assert!(
            !request["messages"][1]["tool_calls"][0]["function"]["arguments"]
                .as_str()
                .unwrap()
                .contains("sk-ant-")
        );
        let mut response = json::parse(&format!(r#"{{"id":"{masked}","metadata":"{masked}","choices":[{{"delta":{{"content":"{masked}"}}}}]}}"#)).unwrap();
        shield.restore_value(&mut response);
        assert_eq!(response["id"], masked);
        assert_eq!(response["metadata"], masked);
        assert!(
            response["choices"][0]["delta"]["content"]
                .as_str()
                .unwrap()
                .contains("sk-ant-")
        );
    }

    #[test]
    fn request_registry_is_session_scoped_clearable_and_opt_in() {
        clear_all();
        set_enabled(false);
        assert!(for_request(Some("shield-test-session")).unwrap().is_none());
        set_enabled(true);
        assert!(
            for_provider("openai", Some("shield-test-session"))
                .unwrap()
                .is_none()
        );
        let freepi = for_provider(crate::freepi::PROVIDER_ID, Some("shield-test-session"))
            .unwrap()
            .unwrap();
        let a = for_request(Some("shield-test-session")).unwrap().unwrap();
        assert!(Arc::ptr_eq(&freepi, &a));
        let b = for_request(Some("shield-other-session")).unwrap().unwrap();
        let raw = format!("ghp_{}", "x".repeat(40));
        let token = a.lock().unwrap().scrub(&raw);
        assert_eq!(b.lock().unwrap().restore(&token), token);
        clear_session("shield-test-session");
        assert_eq!(a.lock().unwrap().restore(&token), token);
        clear_all();
        set_enabled(false);
    }
}
