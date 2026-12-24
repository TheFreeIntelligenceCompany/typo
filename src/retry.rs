//! Agent-turn retry policy and provider error patterns from Pi 1.0 (MIT).
use json::JsonValue as Value;
use regex_lite::Regex;
use std::sync::LazyLock;

static PERMANENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)GoUsageLimitError|FreeUsageLimitError|Monthly usage limit reached|available balance|insufficient_quota|out of budget|quota exceeded|billing|subscription_sharing_usage_limit_exceeded|context length|context window|too many input tokens|prompt is too long").unwrap()
});
static TRANSIENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)overloaded|currently experiencing high demand|rate.?limit|too many requests|429|500|502|503|504|520|524|service.?unavailable|server.?error|internal.?error|provider.?returned.?error|exceeded request buffer limit while retrying upstream|network.?error|connection.?error|connection.?refused|connection.?lost|curl: \((?:5|6|7|16|28|35|52|55|56|92)\)|other side closed|fetch failed|getaddrinfo|ENOTFOUND|EAI_AGAIN|upstream.?connect|reset before headers|socket hang up|socket connection was closed|timed? out|timeout|terminated|websocket.?closed|websocket.?error|ended without|stream ended before message_stop|stream ended before a terminal response event|http2 request did not get a response|retry delay|you can retry your request|try your request again|please retry your request|ResourceExhausted|subscription_sharing_usage_unavailable|subscription_sharing_user_unavailable").unwrap()
});

/// Whether trying again can help with this error.
pub(crate) fn retryable(error: &str) -> bool {
    // A TIMP answer that broke off is repeated whatever the text says: its key prevents a second payment.
    error.starts_with(crate::timp::BROKE_OFF)
        || (!crate::freepi::errors::is_non_retryable_freepi_error(error)
            && !error.starts_with(crate::timp::FINAL)
            && !PERMANENT.is_match(error)
            && TRANSIENT.is_match(error))
}

#[derive(Clone)]
pub struct Retry {
    pub enabled: crate::resources::EnabledSetting,
    pub max: u32,
    base: u64,
    cap: u64,
}

impl Retry {
    pub fn load(effective: &Value, enabled: crate::resources::EnabledSetting) -> Self {
        Self {
            enabled,
            max: effective["maxRetries"].as_u32().unwrap_or(3),
            base: effective["baseDelayMs"].as_u64().unwrap_or(2000),
            cap: effective["maxAgentDelayMs"].as_u64().unwrap_or(60000),
        }
    }

    /// How many times a failed request is tried again.
    pub(crate) fn attempts(&self) -> u32 {
        if self.enabled.get() { self.max } else { 0 }
    }

    pub fn delay(&self, completed: u32, error: &str) -> Option<u64> {
        if completed >= self.attempts() || !retryable(error) {
            return None;
        }
        Some(
            self.base
                .saturating_mul(1u64.checked_shl(completed).unwrap_or(u64::MAX))
                .min(self.cap),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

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
