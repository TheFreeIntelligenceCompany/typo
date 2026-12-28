//! Typed FreePi HTTP API client covering auth, account/credits, catalog,
//! referrals, bug reports, ads, and server-backed tools.

use crate::{
    Error,
    freepi::{
        self,
        http::{HttpRequest, HttpResponse, send, send_cancellable},
    },
};
use json::{JsonValue as Value, object};

/// Catalog entry returned by `GET /client-version`.
#[derive(Debug, Clone)]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub display_name: Option<String>,
    pub section: Option<String>,
    pub tier: Option<String>,
    pub access: Option<String>,
    pub usage_x: Option<String>,
    pub input_credits_per_mtok: Option<f64>,
    pub output_credits_per_mtok: Option<f64>,
    pub free: bool,
    pub note: Option<String>,
    pub unavailable: bool,
    /// `vision: true` in `/client-version`: the server marks this model as
    /// accepting direct image inputs (`supportsDirectVision`); absent otherwise.
    pub vision: bool,
    /// `healthy: false` means no route can serve the model right now.
    pub healthy: Option<bool>,
    pub prompt_cache: Option<PromptCache>,
}

/// Longest cache lifetime accepted from the API. A larger value is treated as malformed.
const MAX_CACHE_SECONDS: u64 = 7 * 24 * 3600;

/// `prompt_cache` of a `/client-version` model. Absent means the cache behavior is unknown;
/// `supported` without `short` means caching works but its lifetime is not published.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PromptCache {
    pub supported: bool,
    /// Lifetime in seconds.
    pub short: Option<u64>,
    /// Extended lifetime in seconds.
    pub long: Option<u64>,
    pub supports_long_retention: bool,
}

fn cache_seconds(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .filter(|s| (1..=MAX_CACHE_SECONDS).contains(s))
}

fn parse_prompt_cache(value: &Value) -> Option<PromptCache> {
    let supported = value["supported"].as_bool()?;
    if !supported {
        return Some(PromptCache::default());
    }
    Some(PromptCache {
        supported,
        short: cache_seconds(&value["short"]),
        long: cache_seconds(&value["long"]),
        supports_long_retention: value["supports_long_retention"] == true,
    })
}

/// A complete `YYYY-MM-DDTHH:MM:SS[.fff]Z` on a real calendar date.
fn is_utc_timestamp(text: &str) -> bool {
    let fraction = text.get(19..).and_then(|rest| rest.strip_suffix('Z'));
    fraction.is_some_and(|f| f.is_empty() || (f.starts_with('.') && f.len() > 1))
        && crate::session::parse_timestamp(text)
            .is_some_and(|ms| text.get(..19) == crate::session::timestamp(ms).get(..19))
}

/// Lifetime in seconds reported by a completion's `freepi_cache` object, or 0 when the server
/// cannot say when this request's cache expires (or the object is malformed). The request's own
/// report replaces the catalog default, so 0 must not fall back to it.
pub fn effective_cache_seconds(report: &Value) -> u64 {
    let dated = report["expires_at"].as_str().is_some_and(is_utc_timestamp);
    cache_seconds(&report["ttl_seconds"])
        .filter(|_| dated)
        .unwrap_or(0)
}

/// Response from `GET /client-version`.
#[derive(Debug, Clone)]
pub struct ClientVersionResponse {
    pub min: Option<String>,
    pub latest: Option<String>,
    pub typo_min: Option<String>,
    pub typo_latest: Option<String>,
    pub typo_notice: Option<String>,
    pub model: Option<String>,
    pub default_model: Option<String>,
    pub notice: Option<String>,
    pub models: Vec<CatalogModel>,
    pub fusion_planner: Option<String>,
    pub fusion_executor: Option<String>,
    pub cost_experiment_arm: Option<String>,
    pub raw: Value,
}

impl Default for ClientVersionResponse {
    fn default() -> Self {
        Self {
            min: None,
            latest: None,
            typo_min: None,
            typo_latest: None,
            typo_notice: None,
            model: None,
            default_model: None,
            notice: None,
            models: Vec::new(),
            fusion_planner: None,
            fusion_executor: None,
            cost_experiment_arm: None,
            raw: Value::Null,
        }
    }
}

/// Response from `GET /me`.
#[derive(Debug, Clone)]
pub struct MeResponse {
    pub user_id: Option<String>,
    pub github_login: Option<String>,
    pub guest: bool,
    pub consent_version: Option<String>,
    pub remaining_credits_today: Option<i64>,
    pub allowance_credits: Option<i64>,
    pub premium_credits: Option<i64>,
    pub bonus_credits: Option<i64>,
    pub credit_usd: Option<f64>,
    pub lane: Option<String>,
    pub buy_url: Option<String>,
    pub notice: Option<String>,
    pub credit_tiers: bool,
    pub owner_unlimited: bool,
    pub earn_reward_model: Option<String>,
    pub earn_reward_remaining: Option<i64>,
    pub raw: Value,
}

impl Default for MeResponse {
    fn default() -> Self {
        Self {
            user_id: None,
            github_login: None,
            guest: false,
            consent_version: None,
            remaining_credits_today: None,
            allowance_credits: None,
            premium_credits: None,
            bonus_credits: None,
            credit_usd: None,
            lane: None,
            buy_url: None,
            notice: None,
            credit_tiers: false,
            owner_unlimited: false,
            earn_reward_model: None,
            earn_reward_remaining: None,
            raw: Value::Null,
        }
    }
}

/// Response from `POST /auth/guest`.
#[derive(Clone)]
pub struct GuestStartResponse {
    pub token: String,
    pub allowance_usd: Option<f64>,
    pub remaining_usd: Option<f64>,
    pub claim_code: Option<String>,
    pub github_bonus_credits: Option<u64>,
    pub first_task_treatment: bool,
}

/// Response from `POST /auth/connect/start`.
#[derive(Debug, Clone)]
pub struct ConnectStartResponse {
    pub session_id: String,
    pub poll_secret: String,
    pub confirm_code: String,
    pub connect_url: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// Response from `POST /auth/github/device`.
#[derive(Debug, Clone)]
pub struct DeviceFlowResponse {
    pub session_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub poll_secret: Option<String>,
    pub interval: u64,
    pub expires_in: u64,
}

/// Poll result from `POST /auth/connect/poll` or `POST /auth/token`.
#[derive(Debug, Clone)]
pub enum PollResult {
    Pending { retry_after: Option<u64> },
    Token(String),
    ConsentRequired,
    Denied(String),
    Expired(String),
    AlreadyUsed(String),
}

fn api_url(base_url: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

fn extract_error(resp: &HttpResponse) -> String {
    let val = resp.json();
    let code = val["code"].as_str().unwrap_or("");
    let msg = val["message"]
        .as_str()
        .or_else(|| val["error"].as_str())
        .unwrap_or(resp.body.trim());
    if !code.is_empty() && !msg.is_empty() {
        format!("HTTP {} ({code}): {msg}", resp.status)
    } else if !msg.is_empty() {
        format!("HTTP {}: {msg}", resp.status)
    } else {
        format!("HTTP {}", resp.status)
    }
}

/// `GET /client-version` — startup version gate, model catalog, Fusion ids, and experiments.
pub fn check_client_version(
    base_url: &str,
    jwt: Option<&str>,
) -> Result<ClientVersionResponse, Error> {
    let url = api_url(base_url, "/client-version");
    let ver = freepi::client_version();
    let headers = [
        ("x-client-name", freepi::CLIENT_NAME),
        ("x-typo-version", freepi::typo_version()),
        ("x-client-version", ver),
        ("x-freepi-cost-exp", "1"),
    ];
    let resp = send(&HttpRequest {
        method: "GET",
        url: &url,
        bearer: jwt,
        headers: &headers,
        body: None,
        timeout_secs: 5,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    let val = resp.json();
    Ok(parse_client_version(val))
}

/// Parse a `GET /client-version` JSON payload.
pub fn parse_client_version(val: Value) -> ClientVersionResponse {
    let mut models = Vec::new();
    for m in val["models"].members() {
        let Some(id) = m["id"].as_str() else {
            continue;
        };
        let name = m["name"]
            .as_str()
            .or_else(|| m["display_name"].as_str())
            .unwrap_or(id)
            .to_owned();
        models.push(CatalogModel {
            id: id.to_owned(),
            name,
            display_name: m["display_name"].as_str().map(str::to_owned),
            section: m["section"].as_str().map(str::to_owned),
            tier: m["tier"].as_str().map(str::to_owned),
            access: m["access"].as_str().map(str::to_owned),
            usage_x: m["usage_x"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| m["usage_x"].as_f64().map(|v| format!("{v}"))),
            input_credits_per_mtok: m["input_credits_per_mtok"].as_f64(),
            output_credits_per_mtok: m["output_credits_per_mtok"].as_f64(),
            free: m["free"].as_bool().unwrap_or_else(|| {
                matches!(
                    m["tier"].as_str().or(m["access"].as_str()),
                    Some("free" | "free_unlimited")
                )
            }),
            note: m["note"].as_str().map(str::to_owned),
            unavailable: m["unavailable"].as_bool().unwrap_or(false),
            vision: m["vision"].as_bool().unwrap_or(false),
            healthy: m["healthy"].as_bool(),
            prompt_cache: parse_prompt_cache(&m["prompt_cache"]),
        });
    }
    // These are printed to the terminal, so server escapes are removed here.
    let shown = |value: &Value, keep_newlines| {
        value
            .as_str()
            .map(|text| crate::interactive::strip_ansi_and_controls(text, keep_newlines))
    };
    ClientVersionResponse {
        min: shown(&val["min"], false),
        latest: shown(&val["latest"], false),
        typo_min: shown(&val["typo"]["min"], false),
        typo_latest: shown(&val["typo"]["latest"], false),
        typo_notice: shown(&val["typo"]["notice"], true),
        model: val["model"].as_str().map(str::to_owned),
        default_model: val["default_model"].as_str().map(str::to_owned),
        notice: shown(&val["notice"], true),
        models,
        fusion_planner: val["fusion"]["planner"].as_str().map(str::to_owned),
        fusion_executor: val["fusion"]["executor"].as_str().map(str::to_owned),
        cost_experiment_arm: val["cost_experiment"]["arm"]
            .as_str()
            .or_else(|| val["cost_experiment"].as_str())
            .map(str::to_owned),
        raw: val,
    }
}

/// `POST /auth/guest` — start a guest trial session.
/// This endpoint is not idempotent: issue one request and do not retry an
/// ambiguous timeout, which could mint an unobserved second trial.
pub fn start_guest(
    base_url: &str,
    referral_code: Option<&str>,
    signup_src: Option<&str>,
) -> Result<Result<GuestStartResponse, (u16, String, String)>, Error> {
    let url = api_url(base_url, "/auth/guest");
    let mut body = object! {
        consent_version: freepi::CONSENT_VERSION,
    };
    if let Some(r) = referral_code {
        body["referral_code"] = r.into();
    }
    if let Some(s) = signup_src {
        body["signup_src"] = s.into();
    }
    let body_str = body.dump();
    let resp = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: None,
        headers: &[("x-client-version", freepi::client_version())],
        body: Some(&body_str),
        timeout_secs: 15,
        follow_redirects: false,
    })?;
    let val = resp.json();
    if !(200..300).contains(&resp.status) {
        let code = val["code"]
            .as_str()
            .unwrap_or("guest_unavailable")
            .to_owned();
        let msg = val["message"]
            .as_str()
            .unwrap_or("Guest access unavailable")
            .to_owned();
        return Ok(Err((resp.status, code, msg)));
    }
    if val["guest"] != true {
        return Err("Unexpected /auth/guest response".into());
    }
    let token = val["token"]
        .as_str()
        .ok_or("Missing token in /auth/guest response")?
        .to_owned();
    let (claim_code, github_bonus_credits, first_task_treatment) = parse_guest_metadata(&val);
    Ok(Ok(GuestStartResponse {
        token,
        allowance_usd: val["allowance_usd"].as_f64(),
        remaining_usd: val["remaining_usd"].as_f64(),
        claim_code,
        github_bonus_credits,
        first_task_treatment,
    }))
}

fn parse_guest_metadata(val: &Value) -> (Option<String>, Option<u64>, bool) {
    (
        val["claim_code"].as_str().map(str::to_owned),
        val["github_bonus_credits"]
            .as_u64()
            .filter(|credits| *credits > 0),
        val["experiments"]["first_task"].as_str() == Some("treatment"),
    )
}

/// `POST /auth/connect/start` — begin browser "Connect this terminal" login.
pub fn start_connect(
    base_url: &str,
    referral_code: Option<&str>,
    signup_src: Option<&str>,
) -> Result<ConnectStartResponse, Error> {
    let url = api_url(base_url, "/auth/connect/start");
    let mut body = object! {
        consent_version: freepi::CONSENT_VERSION,
        client: {
            os: std::env::consts::OS,
            cli_version: freepi::client_version(),
        },
    };
    if let Some(r) = referral_code {
        body["referral_code"] = r.into();
    }
    if let Some(s) = signup_src {
        body["signup_src"] = s.into();
    }
    let body_str = body.dump();
    let resp = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: None,
        headers: &[
            ("x-freepi-signin-exp", "1"),
            ("x-client-version", freepi::client_version()),
        ],
        body: Some(&body_str),
        timeout_secs: 15,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    let val = resp.json();
    let connect_url = val["connect_url"]
        .as_str()
        .ok_or("Missing connect_url in /auth/connect/start")?
        .to_owned();
    if !connect_url.starts_with("https://") && !connect_url.starts_with("http://") {
        return Err("Invalid connect_url scheme".into());
    }
    Ok(ConnectStartResponse {
        session_id: val["session_id"]
            .as_str()
            .ok_or("Missing session_id")?
            .to_owned(),
        poll_secret: val["poll_secret"]
            .as_str()
            .ok_or("Missing poll_secret")?
            .to_owned(),
        confirm_code: val["confirm_code"].as_str().unwrap_or("").to_owned(),
        connect_url,
        expires_in: val["expires_in"].as_u64().unwrap_or(600),
        interval: val["interval"].as_u64().unwrap_or(3).max(1),
    })
}

/// `POST /auth/connect/poll` — poll a pending browser connect session.
pub fn poll_connect(
    base_url: &str,
    session_id: &str,
    poll_secret: &str,
    guest_jwt: Option<&str>,
    cancel: impl FnMut() -> bool,
) -> Result<PollResult, Error> {
    let url = api_url(base_url, "/auth/connect/poll");
    let body = object! {
        session_id: session_id,
        poll_secret: poll_secret,
    }
    .dump();
    let resp = send_cancellable(
        &HttpRequest {
            method: "POST",
            url: &url,
            bearer: guest_jwt,
            headers: &[("x-client-version", freepi::client_version())],
            body: Some(&body),
            timeout_secs: 30,
            follow_redirects: false,
        },
        cancel,
    )?;
    parse_poll_response(&resp)
}

/// `POST /auth/github/device` — begin GitHub device-code login.
pub fn start_device_flow(base_url: &str) -> Result<DeviceFlowResponse, Error> {
    let url = api_url(base_url, "/auth/github/device");
    let body = object! { poll_secret: true }.dump();
    let resp = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: None,
        headers: &[("x-client-version", freepi::client_version())],
        body: Some(&body),
        timeout_secs: 15,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    let val = resp.json();
    Ok(DeviceFlowResponse {
        session_id: val["session_id"]
            .as_str()
            .ok_or("Missing session_id")?
            .to_owned(),
        user_code: val["user_code"]
            .as_str()
            .ok_or("Missing user_code")?
            .to_owned(),
        verification_uri: val["verification_uri"]
            .as_str()
            .ok_or("Missing verification_uri")?
            .to_owned(),
        verification_uri_complete: val["verification_uri_complete"].as_str().map(str::to_owned),
        poll_secret: val["poll_secret"].as_str().map(str::to_owned),
        interval: val["interval"].as_u64().unwrap_or(5).max(1),
        expires_in: val["expires_in"].as_u64().unwrap_or(900),
    })
}

/// `POST /auth/consent` — record device-flow consent before polling `/auth/token`.
pub fn submit_device_consent(
    base_url: &str,
    session_id: &str,
    referral_code: Option<&str>,
    signup_src: Option<&str>,
) -> Result<(), Error> {
    let url = api_url(base_url, "/auth/consent");
    let mut body = object! {
        session_id: session_id,
        consent_version: freepi::CONSENT_VERSION,
    };
    if let Some(r) = referral_code {
        body["referral_code"] = r.into();
    }
    if let Some(s) = signup_src {
        body["signup_src"] = s.into();
    }
    let body_str = body.dump();
    let resp = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: None,
        headers: &[("x-client-version", freepi::client_version())],
        body: Some(&body_str),
        timeout_secs: 15,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    Ok(())
}

/// `POST /auth/token` — poll GitHub device-code session for JWT.
pub fn poll_device_token(
    base_url: &str,
    session_id: &str,
    poll_secret: Option<&str>,
    cancel: impl FnMut() -> bool,
) -> Result<PollResult, Error> {
    let url = api_url(base_url, "/auth/token");
    let mut body = object! { session_id: session_id };
    if let Some(secret) = poll_secret {
        body["poll_secret"] = secret.into();
    }
    let body_str = body.dump();
    let resp = send_cancellable(
        &HttpRequest {
            method: "POST",
            url: &url,
            bearer: None,
            headers: &[("x-client-version", freepi::client_version())],
            body: Some(&body_str),
            timeout_secs: 30,
            follow_redirects: false,
        },
        cancel,
    )?;
    parse_poll_response(&resp)
}

fn parse_poll_response(resp: &HttpResponse) -> Result<PollResult, Error> {
    let val = resp.json();
    match resp.status {
        200..=299 => {
            if let Some(token) = val["token"].as_str() {
                return Ok(PollResult::Token(token.to_owned()));
            }
            match val["status"].as_str() {
                Some("consent_required") => Ok(PollResult::ConsentRequired),
                _ => Ok(PollResult::Pending {
                    retry_after: val["retry_after"].as_u64(),
                }),
            }
        }
        403 => Ok(PollResult::Denied(
            val["message"]
                .as_str()
                .unwrap_or("Sign-in was cancelled")
                .to_owned(),
        )),
        409 => Ok(PollResult::AlreadyUsed(
            val["message"]
                .as_str()
                .unwrap_or("Sign-in link was already used")
                .to_owned(),
        )),
        410 => Ok(PollResult::Expired(
            val["message"]
                .as_str()
                .unwrap_or("Sign-in session expired")
                .to_owned(),
        )),
        _ => Err(extract_error(resp).into()),
    }
}

/// `POST /auth/logout-all` — revoke all tokens for the signed-in user (expects 204).
pub fn logout_all(base_url: &str, jwt: &str) -> Result<(), Error> {
    let url = api_url(base_url, "/auth/logout-all");
    let resp = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: Some(jwt),
        headers: &[("x-client-version", freepi::client_version())],
        body: None,
        timeout_secs: 5,
        follow_redirects: false,
    })?;
    if resp.status == 204 || (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(extract_error(&resp).into())
    }
}

/// `GET /me` — fetch account status, credits, allowance, buy_url, and notices.
pub fn fetch_me(base_url: &str, jwt: &str) -> Result<MeResponse, Error> {
    let url = api_url(base_url, "/me");
    let resp = send(&HttpRequest {
        method: "GET",
        url: &url,
        bearer: Some(jwt),
        headers: &[
            ("x-client-version", freepi::client_version()),
            ("x-freepi-features", "choice-prompts"),
        ],
        body: None,
        timeout_secs: 10,
        follow_redirects: false,
    })?;
    if resp.status == 401 {
        return Err("unauthorized: FreePi session expired. Run /login to sign in again.".into());
    }
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    Ok(parse_me(resp.json()))
}

pub fn parse_me(val: Value) -> MeResponse {
    let remaining_credits_today = val["remaining_credits_today"]
        .as_i64()
        .or_else(|| val["allowance"]["remaining_credits"].as_i64());
    let allowance_credits = val["allowance_credits"]
        .as_i64()
        .or_else(|| val["allowance"]["daily_credits"].as_i64());
    let premium_credits = val["premium_credits"]
        .as_i64()
        .or_else(|| val["credits"]["premium"].as_i64())
        .or_else(|| {
            val["credit_usd"]
                .as_f64()
                .map(freepi::credits::usd_to_credits)
        });
    let bonus_credits = val["bonus_credits"]
        .as_i64()
        .or_else(|| val["credits"]["bonus"].as_i64());

    MeResponse {
        user_id: val["id"]
            .as_str()
            .or_else(|| val["user_id"].as_str())
            .map(str::to_owned),
        github_login: val["github_login"]
            .as_str()
            .or_else(|| val["login"].as_str())
            .map(str::to_owned),
        guest: val["guest"].as_bool().unwrap_or(false),
        consent_version: val["consent_version"].as_str().map(str::to_owned),
        remaining_credits_today,
        allowance_credits,
        premium_credits,
        bonus_credits,
        credit_usd: val["credit_usd"].as_f64(),
        lane: val["lane"].as_str().map(str::to_owned),
        buy_url: val["buy_url"].as_str().map(str::to_owned),
        notice: val["notice"].as_str().map(str::to_owned),
        credit_tiers: val["credit_tiers"].as_bool().unwrap_or(false),
        owner_unlimited: val["owner_unlimited"].as_bool().unwrap_or(false),
        earn_reward_model: val["earn_reward"]["model"].as_str().map(str::to_owned),
        earn_reward_remaining: val["earn_reward"]["remaining_credits"].as_i64(),
        raw: val,
    }
}

/// `GET /me/stats` — detailed usage and lifetime token statistics.
pub fn fetch_stats(base_url: &str, jwt: &str) -> Result<Value, Error> {
    authed_json(base_url, "GET", "/me/stats", jwt, None, 10)
}

/// `POST /me/consent` — update signed-in user's accepted consent version.
pub fn submit_user_consent(base_url: &str, jwt: &str, version: &str) -> Result<Value, Error> {
    let body = object! { consent_version: version }.dump();
    authed_json(base_url, "POST", "/me/consent", jwt, Some(&body), 10)
}

/// `POST /me/signup-src` — record "how did you find free-pi?" answer.
pub fn submit_signup_src(base_url: &str, jwt: &str, signup_src: &str) -> Result<Value, Error> {
    let body = object! { signup_src: signup_src }.dump();
    authed_json(base_url, "POST", "/me/signup-src", jwt, Some(&body), 10)
}

/// `POST /me/redeem` — redeem a credit or promo code.
pub fn redeem_code(base_url: &str, jwt: &str, code: &str) -> Result<Value, Error> {
    let body = object! { code: code.trim() }.dump();
    authed_json(base_url, "POST", "/me/redeem", jwt, Some(&body), 15)
}

/// `GET /me/referral` — fetch user's invite code and share URL.
pub fn fetch_referral(base_url: &str, jwt: &str) -> Result<Value, Error> {
    authed_json(base_url, "GET", "/me/referral", jwt, None, 10)
}

/// `GET /me/referral/status` — fetch referral counts and active bonuses.
pub fn fetch_referral_status(base_url: &str, jwt: &str) -> Result<Value, Error> {
    authed_json(base_url, "GET", "/me/referral/status", jwt, None, 10)
}

/// `POST /me/gift-codes` — mint an owner gift code.
pub fn mint_gift_code(base_url: &str, jwt: &str, credits: u64) -> Result<Value, Error> {
    let body = object! { credits: credits }.dump();
    authed_json(base_url, "POST", "/me/gift-codes", jwt, Some(&body), 15)
}

/// `GET /me/gift-codes` — list owner gift codes.
pub fn list_gift_codes(base_url: &str, jwt: &str) -> Result<Value, Error> {
    authed_json(base_url, "GET", "/me/gift-codes", jwt, None, 10)
}

/// `POST /session/reset` — release a stuck concurrent session lease.
pub fn reset_session(base_url: &str, jwt: &str) -> Result<Value, Error> {
    authed_json(base_url, "POST", "/session/reset", jwt, None, 10)
}

/// `POST /bug-reports` — submit a bug report or `[feedback] ` note.
pub fn send_bug_report(
    base_url: &str,
    jwt: &str,
    description: &str,
    session_id: Option<&str>,
    model: Option<&str>,
) -> Result<Value, Error> {
    let body = bug_report_body(description, session_id, model).dump();
    authed_json(base_url, "POST", "/bug-reports", jwt, Some(&body), 15)
}

/// `BugReportRequestSchema`: text only, at most 4000 characters.
pub(crate) fn bug_report_body(
    description: &str,
    session_id: Option<&str>,
    model: Option<&str>,
) -> Value {
    let description: String = description.chars().take(4000).collect();
    let mut body = object! {
        description: description,
        cli_version: freepi::client_version(),
        client: "cli",
    };
    if let Some(model) = model {
        body["model"] = model.into();
    }
    if let Some(sid) = session_id {
        body["session_id"] = sid.into();
    }
    body
}

/// `POST /tools/web-search`
pub fn tool_web_search(
    base_url: &str,
    jwt: &str,
    query: &str,
    num_results: Option<u64>,
    no_ads: bool,
) -> Result<Value, Error> {
    let mut body = object! { query: query };
    if let Some(n) = num_results {
        body["num_results"] = n.into();
    }
    let body_str = body.dump();
    let url = api_url(base_url, "/tools/web-search");
    let mut headers = vec![("x-client-version", freepi::client_version())];
    if no_ads || freepi::ad_context_opted_out() {
        headers.push(("x-ad-context", "none"));
    } else {
        headers.push(("x-sponsored-ok", "1"));
        headers.push(("x-sponsored-link", "1"));
    }
    let resp = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: Some(jwt),
        headers: &headers,
        body: Some(&body_str),
        timeout_secs: 30,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    Ok(resp.json())
}

/// `POST /tools/docs`
pub fn tool_docs_lookup(
    base_url: &str,
    jwt: &str,
    library: &str,
    query: &str,
    library_id: Option<&str>,
) -> Result<Value, Error> {
    let mut body = object! {
        library: library,
        query: query,
    };
    if let Some(id) = library_id {
        body["library_id"] = id.into();
    }
    let body_str = body.dump();
    authed_json(base_url, "POST", "/tools/docs", jwt, Some(&body_str), 30)
}

/// `POST /tools/image`
pub fn tool_generate_image(
    base_url: &str,
    jwt: &str,
    prompt: &str,
    aspect_ratio: Option<&str>,
) -> Result<Value, Error> {
    let mut body = object! { prompt: prompt };
    if let Some(ar) = aspect_ratio {
        body["aspect_ratio"] = ar.into();
    }
    let body_str = body.dump();
    authed_json(base_url, "POST", "/tools/image", jwt, Some(&body_str), 120)
}

/// `POST /tools/vision`
pub fn tool_vision(
    base_url: &str,
    jwt: &str,
    image_b64: &str,
    media_type: &str,
    question: &str,
) -> Result<Value, Error> {
    let body = object! {
        image_b64: image_b64,
        media_type: media_type,
        question: question,
    }
    .dump();
    authed_json(base_url, "POST", "/tools/vision", jwt, Some(&body), 90)
}

/// `POST /tools/stack`
pub fn tool_stack(
    base_url: &str,
    jwt: &str,
    tool: &str,
    arguments: Value,
    call_id: &str,
) -> Result<Value, Error> {
    let body = object! {
        tool: tool,
        arguments: arguments,
        call_id: call_id,
    }
    .dump();
    authed_json(base_url, "POST", "/tools/stack", jwt, Some(&body), 60)
}

/// `POST /sites/publish` — publish a static website via FreePi Sites.
pub fn sites_publish(base_url: &str, jwt: &str, payload: Value) -> Result<Value, Error> {
    let body = payload.dump();
    authed_json(base_url, "POST", "/sites/publish", jwt, Some(&body), 60)
}

/// `GET /sites` or `/sites/:id` — manage FreePi Sites.
pub fn sites_request(
    base_url: &str,
    method: &str,
    path: &str,
    jwt: &str,
    payload: Option<Value>,
) -> Result<Value, Error> {
    let body_str = payload.map(|v| v.dump());
    authed_json(base_url, method, path, jwt, body_str.as_deref(), 30)
}

fn authed_json(
    base_url: &str,
    method: &str,
    path: &str,
    jwt: &str,
    body: Option<&str>,
    timeout_secs: u64,
) -> Result<Value, Error> {
    let url = api_url(base_url, path);
    let resp = send(&HttpRequest {
        method,
        url: &url,
        bearer: Some(jwt),
        headers: &[
            ("x-client-name", freepi::CLIENT_NAME),
            ("x-typo-version", freepi::typo_version()),
            ("x-client-version", freepi::client_version()),
        ],
        body,
        timeout_secs,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&resp.status) {
        return Err(extract_error(&resp).into());
    }
    Ok(resp.json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bug_report_is_text_within_the_server_schema() {
        let body = bug_report_body(&"a".repeat(5000), Some("s1"), Some("m"));
        assert_eq!(body["description"].as_str().unwrap().len(), 4000);
        assert_eq!(body["client"], "cli");
        assert_eq!(body["session_id"], "s1");
        assert_eq!(body["model"], "m");
    }

    #[test]
    fn parse_client_version_extracts_models_and_fusion() {
        let raw = json::parse(
            r#"{
                "min": "0.1.0",
                "latest": "0.6.28",
                "default_model": "deepseek/deepseek-v4-flash",
                "fusion": { "planner": "claude-opus-4-6", "executor": "deepseek-v4-flash" },
                "models": [
                    { "id": "deepseek/deepseek-v4-flash", "name": "DeepSeek V4 Flash", "tier": "free_unlimited", "free": true },
                    { "id": "glm-5.3-flash", "name": "GLM 5.3 Flash", "vision": true },
                    { "id": "defense/model-1", "name": "Defense 1", "section": "defense", "tier": "premium" }
                ]
            }"#,
        )
        .unwrap();
        let parsed = parse_client_version(raw);
        assert_eq!(parsed.min.as_deref(), Some("0.1.0"));
        assert_eq!(parsed.latest.as_deref(), Some("0.6.28"));
        assert_eq!(parsed.models.len(), 3);
        assert!(parsed.models[0].free);
        assert!(!parsed.models[0].vision);
        assert!(parsed.models[1].vision);
        assert_eq!(parsed.models[2].section.as_deref(), Some("defense"));
        assert_eq!(parsed.fusion_planner.as_deref(), Some("claude-opus-4-6"));
        // An older server sends no cache metadata at all.
        assert_eq!(parsed.models[0].prompt_cache, None);
    }

    #[test]
    fn cache_metadata_separates_unsupported_unknown_and_malformed() {
        let parse = |text: &str| parse_prompt_cache(&json::parse(text).unwrap());
        let long = parse(r#"{"supported":true,"short":300,"long":3600,"supports_long_retention":true,"refreshes_on_hit":true}"#).unwrap();
        assert_eq!(
            (long.short, long.long, long.supports_long_retention),
            (Some(300), Some(3600), true)
        );
        // Caching works, lifetime not published.
        assert_eq!(parse(r#"{"supported":true}"#).unwrap().short, None);
        assert_eq!(
            parse(r#"{"supported":false,"short":300}"#),
            Some(PromptCache::default())
        );
        for unknown in [
            "null",
            "{}",
            "[]",
            "5",
            r#"{"short":300}"#,
            r#"{"supported":"yes","short":300}"#,
        ] {
            assert_eq!(parse(unknown), None, "{unknown}");
        }
        for bad in ["0", "-5", "1.5", "\"300\"", "604801", "null"] {
            let text = format!(r#"{{"supported":true,"short":{bad}}}"#);
            assert_eq!(parse(&text).unwrap().short, None, "{bad}");
        }
    }

    #[test]
    fn effective_cache_lifetime_needs_a_duration_and_an_expiry() {
        let seconds = |text: &str| effective_cache_seconds(&json::parse(text).unwrap());
        assert_eq!(
            seconds(
                r#"{"ttl_seconds":300,"expires_at":"2026-12-13T15:05:00.000Z","expiry_estimated":true}"#
            ),
            300
        );
        // A hit on a cache that hits do not refresh: the lifetime is known, the expiry is not.
        for unknown in [
            r#"{"ttl_seconds":300,"expires_at":null,"refreshes_on_hit":false}"#,
            r#"{"ttl_seconds":null,"expires_at":null}"#,
            r#"{"ttl_seconds":300,"expires_at":"soon"}"#,
            r#"{"ttl_seconds":300,"expires_at":"2026-12-13"}"#,
            r#"{"ttl_seconds":300,"expires_at":"2026-12-13T15:05:00.Z"}"#,
            r#"{"ttl_seconds":300,"expires_at":"2026-12-13T15:05:00+00:00Z"}"#,
            r#"{"ttl_seconds":300,"expires_at":"2026-12-13T15:05Z"}"#,
            r#"{"ttl_seconds":300,"expires_at":"2026-02-31T12:00:00Z"}"#,
            r#"{"ttl_seconds":"300","expires_at":"2026-12-13T15:05:00.000Z"}"#,
            "{}",
            "7",
        ] {
            assert_eq!(seconds(unknown), 0, "{unknown}");
        }
    }

    #[test]
    fn parse_client_version_removes_terminal_escapes_from_shown_text() {
        let esc = "a\u{1b}]52;c;QQ==\u{7}b\nc";
        let parsed = parse_client_version(object! {
            latest: esc,
            notice: esc,
            typo: { latest: esc, notice: esc },
        });
        assert_eq!(parsed.notice.as_deref(), Some("ab\nc"));
        assert_eq!(parsed.typo_notice.as_deref(), Some("ab\nc"));
        assert_eq!(parsed.latest.as_deref(), Some("ab c"));
        assert_eq!(parsed.typo_latest.as_deref(), Some("ab c"));
    }

    #[test]
    fn parse_client_version_vision_requires_literal_true() {
        let raw = json::parse(
            r#"{"models": [
                { "id": "a", "vision": true },
                { "id": "b", "vision": false },
                { "id": "c", "vision": "yes" },
                { "id": "d" }
            ]}"#,
        )
        .unwrap();
        let parsed = parse_client_version(raw);
        let flags: Vec<bool> = parsed.models.iter().map(|m| m.vision).collect();
        assert_eq!(flags, [true, false, false, false]);
    }

    #[test]
    fn guest_response_metadata_uses_only_explicit_supported_fields() {
        let raw = json::parse(
            r#"{
                "experiments": { "guest_handoff": "treatment", "first_task": "treatment" },
                "claim_code": "FPI-1234-ABCD",
                "github_bonus_credits": 5000
            }"#,
        )
        .unwrap();
        let (claim, credits, first_task) = parse_guest_metadata(&raw);
        assert_eq!(claim.as_deref(), Some("FPI-1234-ABCD"));
        assert_eq!(credits, Some(5000));
        assert!(first_task);

        let raw = json::parse(
            r#"{
                "experiments": { "guest_handoff": "control", "first_task": "unknown" },
                "claim_code": "unsafe\u001b[2J",
                "github_bonus_credits": -1
            }"#,
        )
        .unwrap();
        let (claim, credits, first_task) = parse_guest_metadata(&raw);
        assert_eq!(claim.as_deref(), Some("unsafe\u{1b}[2J"));
        assert_eq!(credits, None);
        assert!(!first_task);
    }
}
