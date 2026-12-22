//! FreePi error code taxonomy, user-friendly error rewriting, and retry rules.
//!
//! Mirrors `@freepi/shared/src/errors.ts` and `packages/cli/src/error-notice.ts`.

use crate::freepi::credits::{LimitNoticeFields, format_limit_notice};
use json::JsonValue as Value;

/// Complete list of FreePi API error codes.
pub const ERROR_CODES: &[&str] = &[
    "daily_cap",
    "queue_wait",
    "rolling_cap",
    "concurrent",
    "concurrent_session",
    "context_ceiling",
    "upstream_error",
    "global_cap",
    "consent_required",
    "upgrade_required",
    "hourly_ceiling",
    "account_review",
    "ads_required",
    "guest_allowance",
    "guest_unavailable",
    "guest_login_required",
    "region_unavailable",
    "model_requires_credits",
    "premium_allowance",
    "model_at_capacity",
    "context_too_long_for_fallback",
    "context_too_long",
    "reward_required",
    "subagents_unavailable",
    "first_prompt_too_long",
    "bad_request",
    "payload_too_large",
    "rate_limited",
    "unauthorized",
    "denied",
    "expired",
    "account_ceiling",
    "access_denied",
    "expired_token",
    "failed",
    "install_in_use",
    "misconfigured",
    "bug_report_limit",
    "ip_blocked",
    "request_aborted",
    "insufficient_credits",
    "upstream_rate_limited",
    "video_unavailable_for_account",
    "not_found",
    "already_used",
];

/// Error codes that should NOT be auto-retried by Typo's retry loop even if
/// the HTTP status is 429 or 409.
pub const NON_RETRYABLE_CODES: &[&str] = &[
    "hourly_ceiling",
    "concurrent_session",
    "daily_cap",
    "rolling_cap",
    "guest_allowance",
    "premium_allowance",
    "model_at_capacity",
    "insufficient_credits",
    "upgrade_required",
    "consent_required",
    "account_review",
    "ads_required",
    "guest_unavailable",
    "guest_login_required",
    "region_unavailable",
    "model_requires_credits",
    "reward_required",
    "subagents_unavailable",
    "video_unavailable_for_account",
    "context_ceiling",
    "context_too_long",
    "context_too_long_for_fallback",
    "first_prompt_too_long",
];

/// Error codes where offering a switch to a free catalog model helps the user continue.
pub const FREE_OFFER_CODES: &[&str] = &[
    "daily_cap",
    "queue_wait",
    "rolling_cap",
    "premium_allowance",
    "model_at_capacity",
    "model_requires_credits",
];

/// Parsed FreePi JSON error body from a provider HTTP error string.
#[derive(Debug, Clone)]
pub struct ParsedFreePiError {
    pub status: Option<u16>,
    pub code: String,
    pub message: String,
    pub limit: Option<String>,
    pub retry_after_seconds: Option<u64>,
    pub remaining_credits_today: Option<i64>,
    pub lane: Option<String>,
    pub hourly_ceiling: Option<u64>,
    /// The server asked for its own message to be shown.
    pub server_wording: bool,
    /// `route_unavailable` when no route can serve the model.
    pub reason: Option<String>,
    pub suggested_model: Option<String>,
}

/// Extract a FreePi JSON error object from a raw provider error message
/// (e.g. `429: {"code":"daily_cap","message":"..."}` or `HTTP 409 ... {...}`).
pub fn parse_provider_error(raw: &str) -> Option<ParsedFreePiError> {
    let json_start = raw.find('{')?;
    let status = raw[..json_start]
        .split(|c: char| !c.is_ascii_digit())
        .find_map(|tok| {
            if tok.len() == 3 {
                tok.parse::<u16>().ok()
            } else {
                None
            }
        });
    let val: Value = json::parse(&raw[json_start..]).ok()?;
    let code = val["code"]
        .as_str()
        .or_else(|| val["error"]["code"].as_str())?
        .to_owned();
    let message = val["message"]
        .as_str()
        .or_else(|| val["error"]["message"].as_str())
        .unwrap_or("")
        .to_owned();
    Some(ParsedFreePiError {
        status,
        code,
        message,
        limit: val["limit"].as_str().map(str::to_owned),
        retry_after_seconds: val["retry_after_seconds"].as_u64(),
        remaining_credits_today: val["remaining_credits_today"].as_i64(),
        lane: val["lane"].as_str().map(str::to_owned),
        hourly_ceiling: val["hourly_ceiling"].as_u64(),
        server_wording: val["prompt"] == "github_signin" || val["copy_variant"] == "treatment",
        reason: val["reason"].as_str().or_else(|| val["error"]["reason"].as_str()).map(str::to_owned),
        suggested_model: val["suggested_model"]
            .as_str()
            .or_else(|| val["error"]["suggested_model"].as_str())
            .map(str::to_owned),
    })
}

/// Returns `true` if the error string carries a non-retryable FreePi error code.
pub fn is_non_retryable_freepi_error(raw: &str) -> bool {
    let Some(parsed) = parse_provider_error(raw) else {
        return false;
    };
    NON_RETRYABLE_CODES.contains(&parsed.code.as_str())
}

/// Returns `true` if the error code warrants offering a switch to a free model.
pub fn is_free_offer_code(code: &str) -> bool {
    FREE_OFFER_CODES.contains(&code)
}

const PROVIDER_FAILING: &str =
    "This model's provider is failing right now. Try again in a moment, or switch models with /model.";
const SIGNIN_EXPIRED: &str = "Your FreePi sign-in has expired. Run /login, or restart typo.";
const PREMIUM_MODEL: &str = "This model needs premium credits. Get some with /buy-credits, or switch to another model with /model. Check your balance at freepi.ai/dashboard.";

/// Codes whose wording the server owns (`SERVER_MESSAGE_CODES` upstream).
const SERVER_MESSAGE_CODES: &[&str] = &[
    "concurrent", "reward_required", "premium_allowance", "model_at_capacity",
    "context_too_long_for_fallback", "context_too_long", "insufficient_credits",
    "credits_required", "premium_only", "premium_required", "insufficient_premium_credits",
];

/// Turn a raw FreePi error envelope into the line the user sees: free-pi-cli's
/// `friendlyText` (error-notice.ts) plus a next step when the text has none.
pub fn rewrite_provider_error(raw: &str) -> Option<String> {
    let parsed = parse_provider_error(raw)?;
    let code = parsed.code.as_str();
    let message = parsed.message.trim();
    let server = |fallback: &str, step: &str, has_step: &str| {
        let text = if message.is_empty() { fallback } else { message };
        if text.contains(has_step) { text.to_owned() } else { format!("{text} {step}") }
    };
    Some(match code {
        "upstream_error" if message.to_ascii_lowercase().contains("overloaded") => message.to_owned(),
        "upstream_error" => PROVIDER_FAILING.to_owned(),
        "unauthorized" => SIGNIN_EXPIRED.to_owned(),
        "model_requires_credits" if !message.to_ascii_lowercase().contains("premium credit") => {
            PREMIUM_MODEL.to_owned()
        }
        "concurrent_session" => server(
            "Another FreePi session is active on this account.",
            "Run /close-other-session to take over here.",
            "/close-other-session",
        ),
        "upgrade_required" => server(
            "This version is below the FreePi minimum.",
            "Run typo update, then restart.",
            "typo update",
        ),
        "consent_required" => server("FreePi terms have changed.", "Run /login to accept them.", "/login"),
        "guest_allowance" | "guest_unavailable" | "guest_login_required" => {
            server("Guest access is limited.", "Run /login free-pi to sign in.", "/login")
        }
        // Worded so Typo's overflow recovery recognises it.
        "context_ceiling" | "context_too_long" | "context_too_long_for_fallback" => {
            "This conversation exceeds the context window. Run /compact or /new to continue.".to_owned()
        }
        "first_prompt_too_long" => {
            "That first message is larger than this account allows. Shorten it and send again.".to_owned()
        }
        "insufficient_credits" => server(
            "This needs purchased credits.",
            "Run /buy-credits, or switch models with /model.",
            "/buy-credits",
        ),
        "daily_cap" | "queue_wait" | "rolling_cap" | "global_cap" | "hourly_ceiling"
            if !parsed.server_wording && parsed.remaining_credits_today.is_some() =>
        {
            format_limit_notice(&LimitNoticeFields {
                limit: parsed.limit.clone().unwrap_or_else(|| code.to_owned()),
                retry_after_seconds: parsed.retry_after_seconds,
                remaining_credits_today: parsed.remaining_credits_today.unwrap_or(0),
                lane: parsed.lane.clone(),
                hourly_ceiling: parsed.hourly_ceiling,
            })
        }
        _ => {
            let text = if message.is_empty() { format!("FreePi refused the request ({code}).") } else { message.to_owned() };
            if SERVER_MESSAGE_CODES.contains(&code) && message.contains('/') || text.contains(" /") {
                text
            } else {
                format!("{text} Try again later, or switch models with /model.")
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_concurrent_session_and_marks_non_retryable() {
        let raw = r#"409: {"code":"concurrent_session","message":"active elsewhere"}"#;
        assert!(is_non_retryable_freepi_error(raw));
        let friendly = rewrite_provider_error(raw).unwrap();
        assert!(friendly.contains("/close-other-session"));
    }

    #[test]
    fn rewrites_hourly_ceiling_as_non_retryable() {
        let raw = r#"429: {"code":"hourly_ceiling","lane":"slow","hourly_ceiling":10,"remaining_credits_today":0}"#;
        assert!(is_non_retryable_freepi_error(raw));
        let friendly = rewrite_provider_error(raw).unwrap();
        assert!(friendly.contains("spare capacity"));
    }

    #[test]
    fn every_rewrite_is_prose_with_a_next_step() {
        for code in ERROR_CODES {
            let raw = format!(r#"403: {{"code":"{code}","message":"Refused."}}"#);
            let text = rewrite_provider_error(&raw).unwrap();
            assert!(!text.contains('{') && text.len() > "Refused.".len(), "{code}: {text}");
            assert_eq!(
                crate::compaction::overflow_error(&text, "free-pi"),
                matches!(*code, "context_ceiling" | "context_too_long" | "context_too_long_for_fallback"),
                "{code}: {text}"
            );
        }
        let upstream = rewrite_provider_error(r#"502: {"code":"upstream_error","message":"502"}"#);
        assert_eq!(upstream.as_deref(), Some(PROVIDER_FAILING));
    }

    #[test]
    fn rewrites_daily_cap_with_minutes() {
        let raw = r#"429: {"code":"daily_cap","retry_after_seconds":2700,"remaining_credits_today":0}"#;
        let friendly = rewrite_provider_error(raw).unwrap();
        assert!(friendly.contains("45 min"));
        assert!(friendly.contains("/buy-credits"));
    }
}
