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

/// Rewrite a raw FreePi HTTP error into a concise, actionable user-facing message.
pub fn rewrite_provider_error(raw: &str) -> Option<String> {
    let parsed = parse_provider_error(raw)?;
    let msg = match parsed.code.as_str() {
        "unauthorized" => {
            "Your FreePi session expired. Run /login, or restart typo to sign in again.".to_owned()
        }
        "concurrent_session" => {
            "Another FreePi session is active on this account. Run /close-other-session to take over here.".to_owned()
        }
        "upgrade_required" => {
            "This CLI version is below the FreePi minimum version. Please update typo and restart.".to_owned()
        }
        "consent_required" => {
            "FreePi terms have been updated. Run /login or restart typo to review and accept.".to_owned()
        }
        "insufficient_credits" => {
            "This model or tool requires purchased credits. Run /buy-credits to add credits, or switch to a free model with /model.".to_owned()
        }
        "model_requires_credits" | "premium_allowance" | "model_at_capacity" => {
            let base = if parsed.message.is_empty() {
                "This model isn't available on your current plan right now."
            } else {
                &parsed.message
            };
            format!("{base} Switch to a free model with /model, or run /buy-credits.")
        }
        "guest_allowance" | "guest_unavailable" | "guest_login_required" => {
            let base = if parsed.message.is_empty() {
                "Guest access is limited."
            } else {
                &parsed.message
            };
            format!("{base} Run /login to sign in for a daily free allowance.")
        }
        "context_ceiling" | "context_too_long" | "context_too_long_for_fallback" => {
            "This conversation exceeds the context limit. Run /compact or /new to continue.".to_owned()
        }
        "first_prompt_too_long" => {
            "Your first prompt is too long for this account tier. Try shortening it.".to_owned()
        }
        "daily_cap" | "queue_wait" | "rolling_cap" | "global_cap" | "hourly_ceiling"
        | "concurrent" => {
            let fields = LimitNoticeFields {
                limit: parsed.limit.unwrap_or_else(|| parsed.code.clone()),
                retry_after_seconds: parsed.retry_after_seconds,
                remaining_credits_today: parsed.remaining_credits_today.unwrap_or(0),
                lane: parsed.lane,
                hourly_ceiling: parsed.hourly_ceiling,
            };
            format_limit_notice(&fields)
        }
        _ => {
            if !parsed.message.is_empty() {
                parsed.message
            } else {
                format!("FreePi error: {}", parsed.code)
            }
        }
    };
    Some(msg)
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
    fn rewrites_daily_cap_with_minutes() {
        let raw =
            r#"429: {"code":"daily_cap","retry_after_seconds":2700,"remaining_credits_today":0}"#;
        let friendly = rewrite_provider_error(raw).unwrap();
        assert!(friendly.contains("45 min"));
        assert!(friendly.contains("/buy-credits"));
    }
}
