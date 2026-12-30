//! Agent-turn retry policy and provider error patterns from Pi 1.0 (MIT).
use json::JsonValue as Value;
use regex_lite::Regex;
use std::sync::LazyLock;

static PERMANENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)GoUsageLimitError|FreeUsageLimitError|Monthly usage limit reached|available balance|insufficient_quota|out of budget|quota exceeded|billing|subscription_sharing_usage_limit_exceeded|context length|context window|too many input tokens|prompt is too long").unwrap()
});
static TRANSIENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)overloaded|currently experiencing high demand|rate.?limit|throttling error|too many requests|(?:^|[^0-9])(?:429|500|502|503|504|520|524)(?:[^0-9]|$)|service.?unavailable|server.?error|internal.?error|provider.?returned.?error|exceeded request buffer limit while retrying upstream|network.?error|connection.?error|connection.?refused|connection.?lost|curl: \((?:5|6|7|16|18|28|35|52|55|56|92)\)|other side closed|fetch failed|getaddrinfo|ENOTFOUND|EAI_AGAIN|upstream.?connect|reset before headers|socket hang up|socket connection was closed|timed? out|timeout|terminated|websocket.?closed|websocket.?error|ended without|stream ended before message_stop|stream ended before a terminal response event|http2 request did not get a response|retry delay|you can retry your request|try your request again|please retry your request|ResourceExhausted|subscription_sharing_usage_unavailable|subscription_sharing_user_unavailable").unwrap()
});

/// Tries when told to slow down while agents share one account's limit.
const CROWD_RETRIES: u32 = 8;
static SLOW_DOWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)rate.?limit|too many requests|(?:^|[^0-9])429(?:[^0-9]|$)").unwrap());

/// The wait a server asked for, kept as a last line of the error so it can be said and obeyed.
const ASKED: &str = "The server asked to wait ";
const TOO_LONG: &str = ", longer than Typo waits.";

/// The seconds the server asked to wait, when the error says.
pub(crate) fn asked_wait(error: &str) -> Option<u64> {
    let (_, said) = error.rsplit_once(ASKED)?;
    said.split_once(" seconds")?.0.parse().ok()
}

/// Whether trying again can help with this error.
pub(crate) fn retryable(error: &str) -> bool {
    // A TIMP answer that broke off is repeated whatever the text says: its key prevents a second payment.
    error.starts_with(crate::timp::BROKE_OFF)
        || (!crate::freepi::errors::is_non_retryable_freepi_error(error)
            && !error.starts_with(crate::timp::FINAL)
            && !PERMANENT.is_match(error)
            && !error.contains(TOO_LONG)
            && TRANSIENT.is_match(error))
}

#[derive(Clone)]
pub struct Retry {
    pub enabled: crate::resources::EnabledSetting,
    pub max: u32,
    base: u64,
    cap: u64,
    crowd: u32,
    in_subagent: bool,
    /// Whether this session's own agents are running and using up the same limit.
    pub agents_running: bool,
    /// Requests wait in the shared line, which spaces them out, so trying again need not.
    pub in_line: bool,
}

impl Retry {
    pub fn load(effective: &Value, enabled: crate::resources::EnabledSetting) -> Self {
        Self {
            enabled,
            max: effective["maxRetries"].as_u32().unwrap_or(3),
            base: effective["baseDelayMs"].as_u64().unwrap_or(2000),
            cap: effective["maxAgentDelayMs"].as_u64().unwrap_or(60000),
            crowd: effective["maxRetries"].as_u32().unwrap_or(CROWD_RETRIES),
            in_subagent: std::env::var_os(crate::subagent::ENV_SUBAGENT_DEPTH).is_some(),
            agents_running: false,
            in_line: false,
        }
    }

    /// How many times a failed request is tried again.
    pub(crate) fn attempts(&self) -> u32 {
        if self.enabled.get() { self.max } else { 0 }
    }

    /// The line that records a server's `Retry-After`. A wait above `maxAgentDelayMs` is not retried.
    pub(crate) fn wait_line(&self, ms: f64) -> String {
        let end = if self.cap > 0 && ms > self.cap as f64 { TOO_LONG } else { "." };
        format!("{ASKED}{} seconds{end}", (ms / 1000.).ceil())
    }

    /// The error with the wait its server asked for (`Stream::retry_after_ms`), where trying again helps.
    pub(crate) fn with_wait(&self, error: String, asked_ms: Option<f64>) -> String {
        match asked_ms.filter(|ms| *ms >= 1000.) {
            Some(ms) if retryable(&error) => format!("{error}\n{}", self.wait_line(ms)),
            _ => error,
        }
    }

    fn crowded(&self, error: &str) -> bool {
        (self.in_subagent || self.agents_running) && self.attempts() > 0 && SLOW_DOWN.is_match(error)
    }

    /// How many times a request that failed with this error is tried again.
    pub(crate) fn tries(&self, error: &str) -> u32 {
        if self.crowded(error) { self.crowd } else { self.attempts() }
    }

    pub fn delay(&self, completed: u32, error: &str) -> Option<u64> {
        if completed >= self.tries(error) || !retryable(error) {
            return None;
        }
        let doublings = if self.in_line && self.crowded(error) { 0 } else { completed };
        let delay = self
            .base
            .saturating_mul(1u64.checked_shl(doublings).unwrap_or(u64::MAX))
            .min(self.cap);
        let asked = asked_wait(error).map_or(0, |seconds| seconds.saturating_mul(1000));
        if !self.crowded(error) {
            return Some(delay.max(asked));
        }
        // Spread over half to one and a half times the delay, so that they do not all return at once.
        let mut random = [0; 2];
        let _ = getrandom::getrandom(&mut random);
        let spread = delay / 2 + delay.saturating_mul(u16::from_le_bytes(random).into()) / u64::from(u16::MAX);
        Some(spread.max(asked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn a_number_that_merely_contains_a_status_is_not_a_status() {
        let policy = Retry::load(&object! {baseDelayMs:10,maxRetries:3}, crate::resources::EnabledSetting::new("retry", &Value::Null, &Value::Null));
        for message in ["400: max_tokens must be at most 50000", "400 invalid value 'call_15024'", "400: image 4290x3000 is too large"] {
            assert_eq!(policy.delay(0, message), None, "{message}");
        }
        for message in ["HTTP 503", "503: busy", "Error 429.", "(500)", "502"] {
            assert_eq!(policy.delay(0, message), Some(10), "{message}");
        }
    }

    #[test]
    fn a_servers_requested_wait_is_obeyed_or_ends_the_retries() {
        let policy = Retry::load(&object! {baseDelayMs:10,maxRetries:3}, crate::resources::EnabledSetting::new("retry", &Value::Null, &Value::Null));
        let short = format!("503: busy\n{}", policy.wait_line(5_000.));
        assert_eq!(policy.delay(0, &short), Some(5_000));
        let long = format!("429: slow down\n{}", policy.wait_line(3_600_000.));
        assert_eq!((policy.delay(0, &long), asked_wait(&long)), (None, Some(3600)));
    }

    /// The summary of a compaction, a bug report and Bedrock keep the wait as a reply does.
    #[test]
    fn an_error_keeps_the_wait_only_where_trying_again_helps() {
        let policy = Retry::load(&object! {baseDelayMs:10,maxRetries:3}, crate::resources::EnabledSetting::new("retry", &Value::Null, &Value::Null));
        let aws = "Throttling error: Too many tokens, please wait before trying again.";
        assert_eq!(policy.delay(0, &policy.with_wait(aws.into(), Some(9_000.))), Some(9_000));
        assert_eq!(policy.delay(0, &policy.with_wait(aws.into(), Some(3_600_000.))), None);
        assert_eq!(policy.with_wait("503".into(), Some(20.)), "503");
        assert_eq!(policy.with_wait("invalid API key".into(), Some(9_000.)), "invalid API key");
    }

    #[test]
    fn backoff_obeys_project_overrides_attempt_limits_and_permanent_errors() {
        let policy = Retry::load(
            &object! {baseDelayMs:10,maxRetries:3,maxAgentDelayMs:25},
            crate::resources::EnabledSetting::new("retry", &Value::Null, &Value::Null),
        );
        for (completed, delay) in [Some(10), Some(20), Some(25), None].into_iter().enumerate() {
            assert_eq!(policy.delay(completed as u32, "HTTP 503"), delay);
        }
        // curl's transport failures are network errors, retried like Pi's.
        for message in [
            "curl: (7) Failed to connect to 127.0.0.1 port 9 after 0 ms: Couldn't connect to server",
            "curl: (6) Could not resolve host: api.example.invalid",
            "curl: (18) transfer closed with outstanding read data remaining",
            "The connection closed in the middle of an event: the stream ended without the rest.",
            "curl: (56) Recv failure: Connection reset by peer",
        ] {
            assert_eq!(policy.delay(0, message), Some(10), "{message}");
        }
        // An accepted TIMP answer that breaks off is repeated whatever the reason says.
        for reason in ["the answer of job 0xabc is not complete: x", "billing", "invalid API key"] {
            let error = format!("{}{reason}", crate::timp::BROKE_OFF);
            assert_eq!(policy.delay(0, &error), Some(10), "{error}");
            assert_eq!(policy.delay(3, &error), None, "{error}");
        }
        for message in [
            "429 insufficient_quota",
            "503 billing suspended",
            "429 prompt is too long",
            "invalid API key",
            "Could not resolve AWS credentials: aws CLI not found",
            "TIMP: this request may already be paid, so Typo did not repeat it. (HTTP 502)",
        ] {
            assert_eq!(policy.delay(0, message), None);
        }
        // A subagent, or a session whose agents are running, waits longer for its turn, at a
        // different moment from the others.
        assert_eq!(policy.delay(3, "429: rate_limit_exceeded"), None);
        let agent = Retry { crowd: CROWD_RETRIES, agents_running: true, base: 2000, cap: 60000, ..policy.clone() };
        assert_eq!((agent.tries("429"), agent.tries("HTTP 503")), (8, 3));
        let waits: Vec<_> = (0..20).map(|_| agent.delay(3, "429: rate_limit_exceeded").unwrap()).collect();
        assert!(waits.iter().all(|wait| (8000..=24000).contains(wait)), "{waits:?}");
        assert!(waits.iter().any(|wait| *wait != waits[0]), "{waits:?}");
        assert_eq!(agent.delay(8, "429"), None);
        // The shared line spaces the requests out, so the wait before joining it again stays short.
        let in_line = Retry { in_line: true, ..agent.clone() };
        assert!((1000..=3000).contains(&in_line.delay(7, "429").unwrap()));
        assert_eq!(agent.delay(3, "HTTP 503"), None);
        assert_eq!(
            Retry::load(
                &Value::Null,
                crate::resources::EnabledSetting::new(
                    "retry",
                    &Value::Null,
                    &object! {retry:{enabled:false}}
                )
            )
            .delay(0, "overloaded"),
            None
        );
    }
}
