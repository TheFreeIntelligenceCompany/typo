//! Session-local Secret Shield placeholders. No values are persisted.
use json::JsonValue;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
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

#[cfg(not(test))]
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Unit tests run side by side in one process and must not switch this for each other.
#[cfg(test)]
thread_local!(static TEST_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
static SESSIONS: OnceLock<Mutex<HashMap<String, Arc<Mutex<SecretShield>>>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, Arc<Mutex<SecretShield>>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn enabled() -> bool {
    #[cfg(test)]
    return TEST_ENABLED.get();
    #[cfg(not(test))]
    ENABLED.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) fn set_enabled(next: bool) {
    #[cfg(test)]
    TEST_ENABLED.set(next);
    #[cfg(not(test))]
    ENABLED.store(next, std::sync::atomic::Ordering::Release);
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

/// `text` with its secrets masked for a third party, whether or not Secret Shield is on: its
/// detections plus the stricter lookup ones. The text never comes back, so the session does not
/// remember the values. An error means the text must not be sent.
pub(crate) fn mask(text: &str) -> Result<String, crate::Error> {
    let mut out = SecretShield::new(true)?.scrub_checked(text)?;
    for pattern in lookup_patterns() {
        out = pattern.replace_all(&out, " [redacted] ").into_owned();
    }
    Ok(out)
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

fn lookup_patterns() -> &'static Vec<regex::Regex> {
    static P: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    P.get_or_init(|| {
        [
            r"(?i)\b[a-z][a-z0-9+.-]{0,30}://[^\s/:@]{0,100}:[^\s/@]{3,200}@",
            r#"(?i)(?:^|[^A-Za-z0-9_.-])["']?[A-Za-z0-9_.-]{0,64}(?:api[_-]?key|secret|token|passwd|password|private[_-]?key|authorization)[A-Za-z0-9_.-]{0,64}["']?\s*[:=]\s*(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|[^\s"']{8,})"#,
            r"https://(?:ptb\.|canary\.)?discord(?:app)?\.com/api/webhooks/\d+/[A-Za-z0-9_-]+",
            r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{16,512}",
        ]
        .into_iter()
        .map(|pattern| {
            regex::Regex::new(pattern).unwrap_or_else(|error| {
                panic!("invalid built-in Secret Shield lookup pattern {pattern:?}: {error}")
            })
        })
        .collect()
    })
}

/// Check lookup text against Secret Shield's detections and this session's
/// remembered values without changing the session or returning secret data.
pub(crate) fn lookup_contains_secret(
    session: Option<&str>,
    text: &str,
) -> Result<bool, crate::Error> {
    if text.len() > MAX_SCAN_BYTES {
        return Err("Secret Shield cannot check text larger than 2 MiB. Shorten or split the text, then retry.".into());
    }
    if text.contains(PLACEHOLDER_PREFIX)
        || !spans(text)?.is_empty()
        || lookup_patterns().iter().any(|pattern| pattern.is_match(text))
    {
        return Ok(true);
    }
    if let Some(session) = session {
        let shield = {
            let map = sessions().lock().unwrap_or_else(|error| error.into_inner());
            map.get(session).cloned()
        };
        if let Some(shield) = shield {
            let shield = shield.lock().unwrap_or_else(|error| error.into_inner());
            if shield.secrets.iter().any(|(token, secret)| text.contains(token) || text.contains(secret)) {
                return Ok(true);
            }
        }
    }
    // Lookup screening applies regardless of the ordinary masking toggle.
    Ok(false)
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
fn push_span(found: &mut Vec<Span>, span: Span) -> Result<(), crate::Error> {
    if found.len() >= SPAN_LIMIT {
        return Err("Secret Shield could not check content with too many sensitive values.".into());
    }
    found.push(span);
    Ok(())
}
fn pem_spans(text: &str) -> Result<Vec<Span>, crate::Error> {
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
            if !(ch.is_whitespace()
                || ch.is_ascii_alphanumeric()
                || matches!(ch, '+' | '/' | '=' | '\\'))
            {
                break;
            }
            if chars == MAX_PEM_BODY_CHARS {
                return Err("Secret Shield could not check an oversized private key.".into());
            }
            body_end = body_start + offset + ch.len_utf8();
            chars += 1;
        }
        if let Some(end_len) = pem_marker_end(&text[body_end..], "-----END ") {
            push_span(
                &mut found,
                Span {
                    start,
                    end: body_end + end_len,
                    kind: "PRIVATE_KEY",
                },
            )?;
            search = body_end + end_len;
        } else if chars >= 20 {
            push_span(
                &mut found,
                Span {
                    start,
                    end: body_end,
                    kind: "PRIVATE_KEY",
                },
            )?;
            search = body_end;
        } else {
            search = body_start;
        }
    }
    Ok(found)
}
fn spans(text: &str) -> Result<Vec<Span>, crate::Error> {
    let mut found = pem_spans(text)?;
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
                return Err("Secret Shield could not check an oversized sensitive value.".into());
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
            push_span(
                &mut found,
                Span {
                    start,
                    end: m.end(),
                    kind: *kind,
                },
            )?;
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
                push_span(
                    &mut found,
                    Span {
                        start: m.start(),
                        end: m.end(),
                        kind: "RECOVERY_PHRASE",
                    },
                )?;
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
    Ok(out)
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
    #[cfg(test)]
    pub(crate) fn scrub(&mut self, text: &str) -> String {
        self.scrub_checked(text)
            .expect("test Secret Shield input should be within scan limits")
    }
    fn scrub_checked(&mut self, text: &str) -> Result<String, crate::Error> {
        if !self.enabled || text.is_empty() {
            return Ok(text.to_owned());
        }
        if text.len() > MAX_SCAN_BYTES {
            return Err(
                "Secret Shield cannot check text larger than 2 MiB. Shorten or split the text, then retry."
                    .into(),
            );
        }
        let list = spans(text)?;
        if list.is_empty() {
            return Ok(text.to_owned());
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
        Ok(out)
    }
    pub(crate) fn restore(&self, text: &str) -> String {
        self.restore_fragment(text, false)
    }
    pub(crate) fn restore_fragment(&self, text: &str, json_escape: bool) -> String {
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
                if json_escape {
                    let quoted = JsonValue::from(secret.as_str()).dump();
                    out.push_str(&quoted[1..quoted.len() - 1]);
                } else {
                    out.push_str(secret);
                }
            } else {
                out.push_str(candidate);
            }
            cursor = end;
        }
        out.push_str(&text[cursor..]);
        out
    }
    /// Recursively scrub content passed by the caller; callers should pass message content only.
    pub(crate) fn scrub_value(&mut self, value: &mut JsonValue) -> Result<(), crate::Error> {
        if !self.enabled {
            return Ok(());
        }
        match value {
            JsonValue::Short(s) => *value = self.scrub_checked(s)?.into(),
            JsonValue::String(s) => *s = self.scrub_checked(s)?,
            JsonValue::Array(a) => {
                for v in a {
                    self.scrub_value(v)?
                }
            }
            JsonValue::Object(o) => {
                if o["type"] == "image" || o["type"] == "image_url" {
                    return Ok(());
                }
                let image = o["mimeType"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("image/"));
                for (k, v) in o.iter_mut() {
                    if image && k == "data" {
                        continue;
                    }
                    if matches!(k, "arguments" | "input") {
                        self.scrub_data(v)?;
                    } else if content_key(k) {
                        self.scrub_value(v)?;
                    }
                }
            }
            _ => (),
        }
        Ok(())
    }
    fn scrub_data(&mut self, value: &mut JsonValue) -> Result<(), crate::Error> {
        match value {
            JsonValue::Short(text) => *value = self.scrub_checked(text)?.into(),
            JsonValue::String(text) => *text = self.scrub_checked(text)?,
            JsonValue::Array(items) => {
                for item in items {
                    self.scrub_data(item)?;
                }
            }
            JsonValue::Object(fields) => {
                // Tool arguments are data, even when the model supplies a
                // field named "type". Only message blocks can contain images.
                for (_, item) in fields.iter_mut() {
                    self.scrub_data(item)?;
                }
            }
            _ => {}
        }
        Ok(())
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
                            || shield.scrub_checked(key)? != key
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
        self.scrub_data(args)?;
        check(self, args)
    }
    /// Scrub user-visible request content only; provider metadata and tool schemas stay untouched.
    pub(crate) fn scrub_request(&mut self, request: &mut JsonValue) -> Result<(), crate::Error> {
        if !self.enabled {
            return Ok(());
        }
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
                self.scrub_value(&mut request[key])?;
            }
        }
        if request["messages"].is_array() {
            for msg in request["messages"].members_mut() {
                if msg.has_key("content") {
                    self.scrub_value(&mut msg["content"])?;
                }
                if msg.has_key("parts") {
                    self.scrub_value(&mut msg["parts"])?;
                }
                for call in msg["tool_calls"].members_mut() {
                    if call.has_key("function") && call["function"].has_key("arguments") {
                        self.scrub_data(&mut call["function"]["arguments"])?;
                    }
                }
                if msg.has_key("function_call") && msg["function_call"].has_key("arguments") {
                    self.scrub_data(&mut msg["function_call"]["arguments"])?;
                }
            }
        }
        Ok(())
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
        self.secrets
            .keys()
            .any(|token| token.len() > text.len() && token.starts_with(text))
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
    pub(crate) fn push_fragment(&mut self, chunk: &str, json_escape: bool) -> String {
        let mut joined = std::mem::take(&mut self.pending);
        joined.push_str(chunk);
        let shield = self
            .shield
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // A provider can split even the opening marker between packets. Retain
        // only the longest suffix that could still match a token we issued.
        if !shield.secrets.is_empty() {
            let mut hold_at = joined.len();
            for (i, ch) in joined.char_indices().rev() {
                if joined.len() - i > PLACEHOLDER_MAX {
                    break;
                }
                if ch == '[' && shield.has_token_prefix(&joined[i..]) {
                    hold_at = i;
                }
            }
            if hold_at < joined.len() {
                self.pending = joined.split_off(hold_at);
            }
        }
        shield.restore_fragment(&joined, json_escape)
    }

    pub(crate) fn flush(&mut self) -> String {
        // A complete placeholder is never retained, so this is literal text.
        std::mem::take(&mut self.pending)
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
    fn lookup_secret_check_rejects_patterns_and_literal_placeholders() {
        assert!(!lookup_contains_secret(None, "ordinary search text").unwrap());
        assert!(lookup_contains_secret(None, "[[TYPOSHIELD:literal-user-text]]").unwrap());
        assert!(lookup_contains_secret(None, &format!("sk-ant-{}", "A".repeat(32))).unwrap());
    }

    #[test]
    fn lookup_secret_check_rejects_url_json_and_case_insensitive_bearer_credentials() {
        for text in [
            "https://guide-user:notARealUrlPassword123@example.invalid/settings",
            "HTTPS://Guide-User:notARealUpperUrlPassword123@example.invalid/settings",
            r#"{"password":"notARealJsonPassword123"}"#,
            r#"{"PASSWORD":"notARealUpperJsonPassword123"}"#,
            r#"{"PaSsWoRd":"notARealMixedJsonPassword123"}"#,
            r#"{"password":"EXAMPLE"}"#,
            r#"{"password":"x"}"#,
            r#"{"db_passwd":"x"}"#,
            r#"{"passwordAlias":"x"}"#,
            r#"{"requestAuthorization":"x"}"#,
            "bearer notARealBearerCredential123456",
            "BEARER notARealUpperBearerCredential123456",
            "bEaReR notARealMixedBearerCredential123456",
            "https://discordapp.com/api/webhooks/123456789/notARealWebhookToken_123",
        ] {
            assert!(lookup_contains_secret(None, text).unwrap());
        }
        for text in [
            "Find examples of password fields and bearer authorization.",
            "https://example.invalid/guide?topic=security",
            r#"{"topic":"EXAMPLE"}"#,
            "https://discord.com/developers/docs/webhooks",
        ] {
            assert!(!lookup_contains_secret(None, text).unwrap());
        }
    }

    #[test]
    fn lookup_secret_check_matches_session_values_without_mutating_them() {
        let session = format!("lookup-test-{}", std::process::id());
        // This value is recognized only in context. The lookup must also
        // detect it later when it appears on its own in a different query.
        let secret = "c".repeat(64);
        let mut shield = SecretShield::new(true).unwrap();
        let original = format!("private key {secret}");
        let masked = shield.scrub(&original);
        assert_ne!(masked, original);
        assert!(!lookup_contains_secret(None, &secret).unwrap());
        let shield = Arc::new(Mutex::new(shield));
        sessions().lock().unwrap().insert(session.clone(), Arc::clone(&shield));
        let found = lookup_contains_secret(Some(&session), &secret);
        let restored = shield.lock().unwrap().restore(&masked);
        clear_session(&session);
        assert!(found.unwrap());
        assert_eq!(restored, original);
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
    fn enabled_shield_does_not_pass_oversized_secret_text_unchecked() {
        let mut shield = SecretShield::new(true).unwrap();
        let key = format!("ghp_{}", "A".repeat(40));
        let raw = format!("{} {key}", "x".repeat(MAX_SCAN_BYTES));
        let mut value = JsonValue::String(raw);

        let error = shield.scrub_value(&mut value).unwrap_err().to_string();
        assert!(error.contains("2 MiB"));
        assert!(error.contains("Shorten or split"));
        assert!(!error.contains(&key));
    }
    #[test]
    fn shield_checks_text_at_the_scan_boundary() {
        let mut shield = SecretShield::new(true).unwrap();
        let key = format!("ghp_{}", "A".repeat(40));
        let padding = MAX_SCAN_BYTES - key.len() - 1;
        let mut value = JsonValue::String(format!("{} {key}", "x".repeat(padding)));
        assert_eq!(value.as_str().unwrap().len(), MAX_SCAN_BYTES);
        shield.scrub_value(&mut value).unwrap();
        let suffix = &value.as_str().unwrap()[padding + 1..];
        assert!(!suffix.contains("ghp_"));
        assert_eq!(shield.restore(suffix), key);
    }
    #[test]
    fn oversized_text_is_rejected_in_message_parts_and_function_arguments() {
        let key = format!("ghp_{}", "B".repeat(40));
        let oversized = format!("{} {key}", "y".repeat(MAX_SCAN_BYTES));
        let cases = [
            json::object! {messages:[{role:"user",content:oversized.as_str()}]},
            json::object! {messages:[{role:"user",content:[{type:"text",text:oversized.as_str()}]}]},
            json::object! {messages:[{role:"assistant",tool_calls:[{function:{arguments:oversized.as_str()}}]}]},
        ];
        for (label, mut request) in ["content", "parts", "function arguments"]
            .into_iter()
            .zip(cases)
        {
            let mut shield = SecretShield::new(true).unwrap();
            let error = shield.scrub_request(&mut request).unwrap_err().to_string();
            assert!(error.contains("2 MiB"), "{label}: {error}");
            assert!(!error.contains(&key), "{label}: error exposed the text");
        }
    }
    #[test]
    fn shield_checks_oversized_content_added_after_request_hooks() {
        let mut shield = SecretShield::new(true).unwrap();
        let key = format!("ghp_{}", "C".repeat(40));
        let mut request = json::object! {messages:[{role:"user",content:"initial"}]};
        shield.scrub_request(&mut request).unwrap();
        request["messages"][0]["content"] = format!("{} {key}", "z".repeat(MAX_SCAN_BYTES)).into();
        let error = shield.scrub_request(&mut request).unwrap_err().to_string();
        assert!(error.contains("2 MiB"));
        assert!(!error.contains(&key));
        let mut disabled = SecretShield::new(false).unwrap();
        disabled.scrub_request(&mut request).unwrap();
        assert!(
            request["messages"][0]["content"]
                .as_str()
                .unwrap()
                .ends_with(&key)
        );
    }
    #[test]
    fn oversized_image_data_is_not_scanned_as_text() {
        let mut shield = SecretShield::new(true).unwrap();
        let image = format!("{} ghp_{}", "i".repeat(MAX_SCAN_BYTES), "D".repeat(40));
        let mut request = json::object! {messages:[{role:"user",content:[
            {type:"image", data:image.as_str()}
        ]}]};

        shield.scrub_request(&mut request).unwrap();
        assert_eq!(request["messages"][0]["content"][0]["data"], image);
    }
    #[test]
    fn recognized_secret_match_over_the_secret_limit_is_rejected() {
        let mut shield = SecretShield::new(true).unwrap();
        let secret = format!("Basic {}", "Q".repeat(MAX_SECRET_BYTES + 1));
        let mut value = JsonValue::String(secret.clone());

        let error = shield.scrub_value(&mut value).unwrap_err().to_string();
        assert!(error.contains("oversized sensitive value"));
        assert!(!error.contains(&secret));
    }
    #[test]
    fn recognized_secrets_past_the_span_limit_are_not_passed_unchecked() {
        let mut shield = SecretShield::new(true).unwrap();
        let keys = (0..=SPAN_LIMIT)
            .map(|index| format!("ghp_{index:040x}"))
            .collect::<Vec<_>>();
        let last_key = keys.last().unwrap().clone();
        let mut value = JsonValue::String(keys.join(" "));

        let error = shield.scrub_value(&mut value).unwrap_err().to_string();
        assert!(error.contains("too many sensitive values"));
        assert!(!error.contains(&last_key));
    }
    #[test]
    fn private_key_longer_than_pem_scan_cap_is_rejected() {
        let mut shield = SecretShield::new(true).unwrap();
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----{}-----END PRIVATE KEY-----",
            "A".repeat(MAX_PEM_BODY_CHARS + 64)
        );
        let mut value = JsonValue::String(pem);

        assert!(
            shield.scrub_value(&mut value).is_err(),
            "oversized PEM key body was only partially masked"
        );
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
        s.scrub_value(&mut v).unwrap();
        assert_eq!(v.as_str(), Some(raw.as_str()));
    }
    #[test]
    fn stream_restores_tokens_split_across_chunks() {
        let s = Arc::new(Mutex::new(SecretShield::new(true).unwrap()));
        let raw = format!("Bearer {}", "T".repeat(24));
        let token = s.lock().unwrap().scrub(&raw);
        let mut r = StreamRestorer::new(Arc::clone(&s));
        let cut = token.len() / 2;
        assert_eq!(r.push_fragment(&token[..cut], false), "");
        assert_eq!(r.push_fragment(&token[cut..], false), raw);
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
        shield.scrub_request(&mut request).unwrap();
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
        shield.scrub_request(&mut request).unwrap();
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
