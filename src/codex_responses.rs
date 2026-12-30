//! HTTP and WebSocket transports for the OpenAI Codex Responses API.
mod socket;
pub(crate) mod stats;
#[cfg(test)]
mod upstream_stream_tests;
pub(crate) mod websocket;
use crate::Error;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use json::JsonValue as Value;

pub(crate) fn endpoint(base: Option<&str>) -> String {
    let base = base
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://chatgpt.com/backend-api")
        .trim_end_matches('/');
    if base.ends_with("/codex/responses") {
        base.to_owned()
    } else if base.ends_with("/codex") {
        format!("{base}/responses")
    } else {
        format!("{base}/codex/responses")
    }
}

/// The email and ChatGPT plan a Codex sign-in's token names, when it does; only for showing.
pub(crate) fn who(token: &str) -> crate::accounts::Status {
    let claims = claims(token).unwrap_or(json::JsonValue::Null);
    let text = |value: &json::JsonValue| value.as_str().map(crate::accounts::clean_name).filter(|text| !text.is_empty());
    crate::accounts::Status {
        signed_in: true,
        email: text(&claims["https://api.openai.com/profile"]["email"]).or_else(|| text(&claims["email"])),
        plan: text(&claims["https://api.openai.com/auth"]["chatgpt_plan_type"]),
        org: None,
    }
}

fn claims(token: &str) -> Option<json::JsonValue> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload = parts.next()?;
    let _signature = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let decoded = [&URL_SAFE_NO_PAD, &URL_SAFE, &STANDARD_NO_PAD, &STANDARD]
        .iter()
        .find_map(|codec| codec.decode(payload).ok())?;
    json::parse(std::str::from_utf8(&decoded).ok()?).ok()
}

/// The ChatGPT workspace and user a token is for, as OpenAI's Codex tells sign-ins apart
/// (`codex-rs/login/src/token_data.rs`); `None` unless both are said. Not secret.
pub(crate) fn identity(token: &str) -> Option<(String, String)> {
    let claims = claims(token)?;
    let auth = &claims["https://api.openai.com/auth"];
    let text = |value: &json::JsonValue| value.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    // The user: ChatGPT's user id, else the token's subject, else its email. Without one the
    // sign-in is not known; the workspace alone never tells two people apart.
    let user = text(&auth["chatgpt_user_id"]).or_else(|| text(&auth["user_id"])).or_else(|| text(&claims["sub"]))
        .or_else(|| text(&claims["https://api.openai.com/profile"]["email"])).or_else(|| text(&claims["email"]))?;
    Some((text(&auth["chatgpt_account_id"]).unwrap_or_default(), user))
}

pub(crate) fn account_id(token: &str) -> Option<String> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload = parts.next()?;
    let _signature = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let decoded = [&URL_SAFE_NO_PAD, &URL_SAFE, &STANDARD_NO_PAD, &STANDARD]
        .iter()
        .find_map(|codec| codec.decode(payload).ok())?;
    let claims = json::parse(std::str::from_utf8(&decoded).ok()?).ok()?;
    claims["https://api.openai.com/auth"]["chatgpt_account_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn apply_headers(
    headers: &mut Vec<String>,
    token: &str,
    session: Option<&str>,
) -> Result<(), Error> {
    let account = account_id(token).ok_or("Failed to extract accountId from token")?;
    let mut set = |name: &str, value: &str| {
        headers.retain(|h| {
            !h.split_once([':', ';'])
                .is_some_and(|(k, _)| k.eq_ignore_ascii_case(name))
        });
        headers.push(format!("{name}: {value}"));
    };
    set("Authorization", &format!("Bearer {token}"));
    set("chatgpt-account-id", &account);
    set("originator", "pi");
    set("User-Agent", crate::connection::user_agent());
    set("OpenAI-Beta", "responses=experimental");
    set("accept", "text/event-stream");
    set("content-type", "application/json");
    if let Some(session) = session.filter(|s| !s.is_empty()) {
        let id: String = session.chars().take(64).collect();
        set("session-id", &id);
        set("x-client-request-id", &id);
    }
    Ok(())
}

/// ChatGPT's usage limit, recognised by the provider's error code (or HTTP 429) before any
/// text is made of it, on every transport: an HTTP body, an SSE event or a WebSocket message.
/// The words are the same everywhere, so that the offer of another account finds them.
pub(crate) fn limit_message(err: &Value, status: Option<u16>) -> Option<String> {
    let code = err["code"].as_str().or(err["type"].as_str()).unwrap_or("").to_ascii_lowercase();
    let limit = ["usage_limit_reached", "usage_not_included", "rate_limit_exceeded"].iter().any(|s| code.contains(s));
    if !err.is_object() || !(limit || status == Some(429)) {
        return None;
    }
    let plan = err["plan_type"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" ({} plan)", s.to_lowercase()))
        .unwrap_or_default();
    let mut message = format!("You have hit your ChatGPT usage limit{plan}.");
    if let Some(reset) = err["resets_at"].as_f64().filter(|n| *n != 0.0) {
        let minutes = ((reset * 1000.0 - crate::session::millis() as f64) / 60000.0)
            .round()
            .max(0.0);
        message.push_str(&format!(" Try again in ~{minutes} min."));
    }
    Some(message)
}

/// A streamed `response.failed`: its error, a usage limit by its code.
pub(crate) fn failed_error(response: &Value) -> Error {
    limit_message(&response["error"], None)
        .unwrap_or_else(|| response["error"]["message"].as_str().unwrap_or("Codex response failed").to_owned())
        .into()
}

pub(super) fn event_error(event: &Value) -> Error {
    let nested = &event["error"];
    if let Some(limit) = limit_message(nested, None).or_else(|| limit_message(event, None)) {
        return limit.into();
    }
    let message = event["message"]
        .as_str()
        .or(nested["message"].as_str())
        .or(event["code"].as_str())
        .or(nested["code"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| event.dump());
    // The status says whether trying again helps, which a message such as "busy" does not.
    match event["status"].as_u16().filter(|status| *status >= 400) {
        Some(status) => format!("Codex error ({status}): {message}").into(),
        None => format!("Codex error: {message}").into(),
    }
}

pub(super) fn http_error(status: u16, reason: &str, raw: &str) -> Error {
    let parsed = json::parse(raw).unwrap_or(Value::Null);
    let err = &parsed["error"];
    if let Some(limit) = limit_message(err, Some(status)) {
        return limit.into();
    }
    err["message"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or((!raw.is_empty()).then_some(raw))
        .or((!reason.is_empty()).then_some(reason))
        .map(|text| crate::provider::cut_error_page(text).into_owned())
        .unwrap_or_else(|| "Request failed".into())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sse_endpoint_accepts_service_roots_and_full_paths() {
        assert_eq!(
            endpoint(None),
            "https://chatgpt.com/backend-api/codex/responses"
        );
        for base in [
            "https://example.org/api",
            "https://example.org/api/codex/",
            "https://example.org/api/codex/responses/",
        ] {
            assert_eq!(
                endpoint(Some(base)),
                "https://example.org/api/codex/responses"
            );
        }
    }
    #[test]
    fn usage_limits_and_invalid_tokens_report_upstream_messages() {
        let error = http_error(
            429,
            "Too Many Requests",
            r#"{"error":{"code":"usage_limit_reached","message":"raw","plan_type":"PLUS","resets_at":1}}"#,
        );
        assert_eq!(
            error.to_string(),
            "You have hit your ChatGPT usage limit (plus plan). Try again in ~0 min."
        );
        assert_eq!(
            http_error(
                403,
                "Forbidden",
                r#"{"error":{"message":"Account disabled"}}"#
            )
            .to_string(),
            "Account disabled"
        );
        let mut headers = Vec::new();
        assert_eq!(
            apply_headers(&mut headers, "bad.token", None)
                .unwrap_err()
                .to_string(),
            "Failed to extract accountId from token"
        );
        assert!(headers.is_empty());
    }
}
