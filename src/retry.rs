//! Agent-turn retry policy and provider error patterns from Pi 1.0 (MIT).
use json::JsonValue as Value;
use regex_lite::Regex;
use std::sync::LazyLock;

static PERMANENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)GoUsageLimitError|FreeUsageLimitError|Monthly usage limit reached|available balance|insufficient_quota|out of budget|quota exceeded|billing|subscription_sharing_usage_limit_exceeded|context length|context window|too many input tokens|prompt is too long").unwrap()
});
static TRANSIENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)overloaded|currently experiencing high demand|rate.?limit|too many requests|429|500|502|503|504|520|524|service.?unavailable|server.?error|internal.?error|provider.?returned.?error|exceeded request buffer limit while retrying upstream|network.?error|connection.?error|connection.?refused|connection.?lost|other side closed|fetch failed|getaddrinfo|ENOTFOUND|EAI_AGAIN|upstream.?connect|reset before headers|socket hang up|socket connection was closed|timed? out|timeout|terminated|websocket.?closed|websocket.?error|ended without|stream ended before message_stop|stream ended before a terminal response event|http2 request did not get a response|retry delay|you can retry your request|try your request again|please retry your request|ResourceExhausted|subscription_sharing_usage_unavailable|subscription_sharing_user_unavailable").unwrap()
});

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

    pub fn delay(&self, completed: u32, error: &str) -> Option<u64> {
        if !self.enabled.get()
            || completed >= self.max
            || crate::freepi::errors::is_non_retryable_freepi_error(error)
            || PERMANENT.is_match(error)
            || !TRANSIENT.is_match(error)
        {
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
        for message in [
            "429 insufficient_quota",
            "503 billing suspended",
            "429 prompt is too long",
            "invalid API key",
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
