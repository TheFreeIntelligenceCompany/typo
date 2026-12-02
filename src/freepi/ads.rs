//! FreePi ads integration: `/ads/next`, `/ads/impression`, OSC 8 rendering,
//! and client-side secret-redacted `x-ad-context` generation.

use crate::{
    Error,
    freepi::{
        self,
        http::{HttpRequest, send},
    },
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use json::object;
use regex::Regex;
use std::sync::OnceLock;

/// Opt-out header value telling the FreePi API to retain no conversation copy for ads.
pub const AD_CONTEXT_OPT_OUT: &str = "none";
/// Maximum character length of each field inside `x-ad-context` after redaction.
const MAX_AD_CONTEXT_CHARS: usize = 1000;

/// Ad creative returned by `GET /ads/next?slot=banner|inline`.
#[derive(Debug, Clone)]
pub struct AdCreative {
    pub ad_id: String,
    pub click_token: Option<String>,
    pub ad_token: Option<String>,
    pub title: String,
    pub body: String,
    pub url: Option<String>,
    pub cta: Option<String>,
    pub sponsor: Option<String>,
}

/// Redact likely API keys, bearer tokens, JWTs, private keys, and secrets BEFORE
/// truncating conversation text for `x-ad-context`.
pub fn redact_secrets(input: &str) -> String {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            // Bearer / JWT tokens
            r"(?i)bearer\s+[A-Za-z0-9._~+/=-]{16,}",
            r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
            // Common vendor API key prefixes
            r"\b(?:sk|pk|rk|ak|ghp|gho|ghu|ghs|ghr|github_pat|xoxb|xoxp|xapp|AIza|AKIA|ASIA)[A-Za-z0-9_-]{12,}\b",
            // Generic key=value / token: value assignments
            r"(?i)(?:api[_-]?key|secret|token|password|passwd|auth)\s*[:=]\s*['\x22]?[A-Za-z0-9._~+/=-]{12,}['\x22]?",
            // PEM private key blocks
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
        ]
        .iter()
        .filter_map(|p| Regex::new(p).ok())
        .collect()
    });

    let mut out = input.to_owned();
    for re in patterns {
        out = re.replace_all(&out, "[redacted]").into_owned();
    }
    out
}

/// Build the `x-ad-context` header value (base64url JSON `{"user"?, "assistant"?}`),
/// or `"none"` when opted out or without current consent.
pub fn build_ad_context_header(
    user_text: Option<&str>,
    assistant_text: Option<&str>,
    consent_current: bool,
) -> String {
    if !consent_current || freepi::ad_context_opted_out() {
        return AD_CONTEXT_OPT_OUT.to_owned();
    }
    let mut obj = object! {};
    if let Some(u) = user_text.filter(|s| !s.trim().is_empty()) {
        let redacted = redact_secrets(u);
        let clipped: String = redacted.chars().take(MAX_AD_CONTEXT_CHARS).collect();
        obj["user"] = clipped.into();
    }
    if let Some(a) = assistant_text.filter(|s| !s.trim().is_empty()) {
        let redacted = redact_secrets(a);
        let clipped: String = redacted.chars().take(MAX_AD_CONTEXT_CHARS).collect();
        obj["assistant"] = clipped.into();
    }
    if obj.is_empty() {
        return AD_CONTEXT_OPT_OUT.to_owned();
    }
    URL_SAFE_NO_PAD.encode(obj.dump().as_bytes())
}

/// Fetch the next ad creative for `slot` (`"banner"` or `"inline"`).
/// Returns `Ok(None)` on `204 No Content`.
pub fn fetch_ad_next(
    base_url: &str,
    jwt: &str,
    slot: &str,
    trigger: &str,
) -> Result<Option<AdCreative>, Error> {
    let url = format!("{}/ads/next?slot={slot}", base_url.trim_end_matches('/'));
    let (session_id, turn_id, ad_ctx) = {
        let st = freepi::state().lock().map_err(|_| "FreePi state poisoned")?;
        let ctx = build_ad_context_header(
            st.last_user_text.as_deref(),
            st.last_assistant_text.as_deref(),
            st.consent_current,
        );
        (st.session_id.clone(), st.turn_id.clone(), ctx)
    };
    let ver = freepi::client_version();
    let headers = [
        ("x-session-id", session_id.as_str()),
        ("x-turn-id", turn_id.as_str()),
        ("x-client-version", ver),
        ("x-client-os", std::env::consts::OS),
        ("x-client-arch", std::env::consts::ARCH),
        ("x-ad-layout", "2"),
        ("x-ad-context", ad_ctx.as_str()),
        ("x-ad-trigger", trigger),
    ];
    let resp = send(&HttpRequest {
        method: "GET",
        url: &url,
        bearer: Some(jwt),
        headers: &headers,
        body: None,
        timeout_secs: 5,
        follow_redirects: false,
    })?;
    if resp.status == 204 {
        return Ok(None);
    }
    if !(200..300).contains(&resp.status) {
        return Ok(None);
    }
    let val = resp.json();
    let Some(ad_id) = val["ad_id"]
        .as_str()
        .or_else(|| val["id"].as_str())
        .map(str::to_owned)
    else {
        return Ok(None);
    };
    let creative_obj = if val["creative"].is_object() {
        &val["creative"]
    } else {
        &val
    };
    let click_token = val["click_token"].as_str().map(str::to_owned);
    let creative = AdCreative {
        ad_id,
        ad_token: val["ad_token"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| click_token.clone()),
        click_token,
        title: creative_obj["headline"]
            .as_str()
            .or_else(|| creative_obj["title"].as_str())
            .unwrap_or("")
            .to_owned(),
        body: creative_obj["body"]
            .as_str()
            .or_else(|| creative_obj["copy"].as_str())
            .unwrap_or("")
            .to_owned(),
        url: val["click_url"]
            .as_str()
            .or_else(|| val["url"].as_str())
            .map(str::to_owned),
        cta: creative_obj["cta"].as_str().map(str::to_owned),
        sponsor: creative_obj["brand_name"]
            .as_str()
            .or_else(|| creative_obj["sponsor"].as_str())
            .map(str::to_owned),
    };
    if let Ok(mut st) = freepi::state().lock() {
        if let Some(ref tok) = creative.ad_token {
            st.active_ad_token = Some(tok.clone());
        }
        if slot == "banner" {
            st.latest_banner_ad = Some(creative.clone());
        } else {
            st.latest_inline_ad = Some(creative.clone());
        }
    }
    Ok(Some(creative))
}

/// Record an ad render impression (`POST /ads/impression`). Best-effort.
pub fn post_impression(base_url: &str, jwt: &str, ad: &AdCreative) {
    let url = format!("{}/ads/impression", base_url.trim_end_matches('/'));
    let mut body = object! {
        ad_id: ad.ad_id.as_str(),
        imp_fired: true,
    };
    if let Some(ref tok) = ad.click_token {
        body["click_token"] = tok.as_str().into();
    }
    let body_str = body.dump();
    let _ = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: Some(jwt),
        headers: &[("x-client-version", freepi::client_version())],
        body: Some(&body_str),
        timeout_secs: 4,
        follow_redirects: false,
    });
}

/// Format a single-line ad banner with optional OSC 8 hyperlink.
pub fn format_banner_line(ad: &AdCreative) -> String {
    let mut label = String::from("Ad");
    if let Some(ref sponsor) = ad.sponsor
        && !sponsor.is_empty()
    {
        label.push_str(" · ");
        label.push_str(sponsor);
    }
    let copy = if !ad.title.is_empty() && !ad.body.is_empty() {
        format!("{} — {}", ad.title, ad.body)
    } else if !ad.title.is_empty() {
        ad.title.clone()
    } else {
        ad.body.clone()
    };
    if let Some(ref url) = ad.url
        && (url.starts_with("https://") || url.starts_with("http://"))
    {
        let cta = ad.cta.as_deref().unwrap_or("Learn more");
        format!("[{label}] {copy} · \x1b]8;;{url}\x1b\\{cta}\x1b]8;;\x1b\\")
    } else {
        format!("[{label}] {copy}")
    }
}

/// Spawn a non-blocking background fetch for a banner ad and report its impression.
pub fn refresh_banner_background(jwt: String) {
    let base = freepi::base_url();
    let _ = std::thread::Builder::new()
        .name("freepi-ads".into())
        .spawn(move || {
            if let Ok(Some(ad)) = fetch_ad_next(&base, &jwt, "banner", "turn") {
                post_impression(&base, &jwt, &ad);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_secrets_scrubs_keys_and_jwts() {
        let text = "my token is eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTYifQ.abcdefghijklmnop and sk-1234567890abcdef";
        let out = redact_secrets(text);
        assert!(!out.contains("eyJhbGci"));
        assert!(!out.contains("sk-1234567890abcdef"));
        assert!(out.contains("[redacted]"));
    }

    #[test]
    fn ad_context_returns_none_without_consent() {
        assert_eq!(
            build_ad_context_header(Some("hello"), None, false),
            AD_CONTEXT_OPT_OUT
        );
    }

    #[test]
    fn ad_context_encodes_redacted_base64url_json() {
        let encoded = build_ad_context_header(Some("fix bug with sk-abcdef1234567890"), None, true);
        assert_ne!(encoded, AD_CONTEXT_OPT_OUT);
        let bytes = URL_SAFE_NO_PAD.decode(encoded).unwrap();
        let val = json::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(val["user"], "fix bug with [redacted]");
    }
}
