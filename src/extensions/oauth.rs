//! Session-scoped OAuth providers and coordinated refresh-token rotation.
use super::Host;
use crate::{Error, catalog::ProviderRegistrations, provider::Cancellation, resources};
use json::{JsonValue as Value, object};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

pub fn supported(provider: &str, registration: &Value) -> bool {
    matches!(
        provider,
        "free-pi"
            | "openai"
            | "openai-codex"
            | "kimi-coding"
            | "meta"
            | "xai"
            | "github-copilot"
            | "openrouter"
    ) || crate::radius_catalog::gateway(provider, registration).is_some()
        || registration["oauth"].is_object()
}

const DEFAULT_MINIMUM_VALIDITY_MS: u64 = 5 * 60_000;

/// How much OAuth validity a caller needs.
///
/// Every resolution refreshes a token that expires inside the normal five
/// minute window. `required` also turns the requested minimum into a provider
/// contract: a token that still expires too soon after the refresh is an error
/// instead of being returned. Only explicit callers (bearer-token export, bug
/// report and session share uploads) require that contract.
#[derive(Clone, Copy)]
pub(crate) struct Validity {
    pub(crate) ms: u64,
    pub(crate) required: bool,
}

impl Validity {
    pub(crate) const fn new(ms: u64) -> Self {
        Self {
            ms,
            required: false,
        }
    }
    pub(crate) const fn require(ms: u64) -> Self {
        Self { ms, required: true }
    }
    fn trigger(self) -> u64 {
        self.ms.max(DEFAULT_MINIMUM_VALIDITY_MS)
    }
}

impl Host {
    pub fn oauth_models(
        &self,
        provider: &str,
        models: Vec<Value>,
        credential: &Value,
    ) -> Result<Vec<Value>, Error> {
        let result=self.request(object!{op:"oauth_models",provider:provider,models:models,credential:credential.clone()},&Cancellation::default(),|_|Ok(()))?;
        if !result.is_array() || result.members().any(|m| !m["id"].is_string()) {
            return Err("OAuth modifyModels must return model definitions".into());
        }
        Ok(result.members().cloned().collect())
    }
    #[cfg(any(unix, windows))]
    pub fn oauth_login(
        &self,
        provider: &str,
        notice: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<Option<Value>, Error> {
        let value = self.request(
            object! {op:"oauth_login",provider:provider},
            &Cancellation::default(),
            notice,
        )?;
        if value.is_null() {
            return Ok(None);
        }
        Ok(Some(value))
    }
}

fn validate(record: &Value) -> Result<(), Error> {
    if record["type"] != "oauth"
        || !record["access"].is_string()
        || !record["refresh"].is_string()
        || record["expires"].as_f64().is_none_or(|n| !n.is_finite())
    {
        return Err("Invalid OAuth credential returned by provider".into());
    }
    Ok(())
}

/// Refresh one OAuth credential with the native transport for the SDK catalog.
///
/// The package SDK exposes the same built-in provider auth objects that Pi's
/// own model registry uses. Keeping refresh on the native transports (rather
/// than porting every provider's token endpoint into the extension bundle)
/// keeps client ids, form fields and retry policy in one place. Radius gateways
/// are provider instances with their own URL, so the caller supplies it.
pub(crate) fn refresh_credential(
    provider: &str,
    credential: &Value,
    gateway: Option<&str>,
    cancel: &Cancellation,
) -> Result<Value, Error> {
    validate(credential)?;
    let _renewal = crate::resources::agent_dir().ok().map(|dir| crate::oauth_http::Renewal::begin(&dir));
    let next = match provider {
        "radius" => crate::radius_oauth::refresh(
            gateway.unwrap_or("https://radius.pi.dev"),
            credential,
            cancel,
        )?,
        "github-copilot" => crate::copilot_oauth::refresh(credential, cancel)?,
        "xai" => crate::xai_oauth::refresh(credential, cancel)?,
        "meta" => crate::meta_oauth::refresh(credential, cancel)?,
        "kimi-coding" => crate::kimi_oauth::refresh(credential, cancel)?,
        "openai" => crate::chatgpt_oauth::refresh(credential, cancel)?,
        "openai-codex" => crate::codex_oauth::refresh(credential, cancel)?,
        other => return Err(format!("Unsupported OAuth refresh provider: {other}").into()),
    };
    validate(&next)?;
    Ok(next)
}

// JavaScript's comparison converts malformed stored expiry values to numbers.
// Non-numeric values become NaN, which does not trigger a refresh.
pub(crate) fn js_string(value: &Value) -> String {
    if value.is_array() {
        value
            .members()
            .map(|element| {
                if element.is_null() {
                    String::new()
                } else {
                    js_string(element)
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    } else if value.is_object() {
        "[object Object]".to_owned()
    } else if let Some(text) = value.as_str() {
        text.to_owned()
    } else if let Some(number) = value.as_f64() {
        js_number_string(number)
    } else {
        value.to_string()
    }
}


pub(crate) fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Boolean(value) => *value,
        Value::Number(number) => !number.is_zero(),
        _ => value.as_str().map_or(true, |text| !text.is_empty()),
    }
}

/// JavaScript `String(number)` in base 10. Rust's `Display` keeps all digits
/// in plain notation, while ECMAScript switches to exponent form below 1e-6
/// and from 1e21, and always writes an explicit exponent sign.
fn js_number_string(number: f64) -> String {
    if number == 0.0 {
        return "0".to_owned();
    }
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number.is_infinite() {
        return if number.is_sign_negative() {
            "-Infinity".to_owned()
        } else {
            "Infinity".to_owned()
        };
    }
    let negative = number.is_sign_negative();
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("f64 exponent format");
    let exponent: i32 = exponent.parse().expect("f64 exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let point = exponent + 1;
    let count = digits.len() as i32;
    let magnitude = if exponent >= -6 && exponent < 21 {
        if point <= 0 {
            format!("0.{}{digits}", "0".repeat((-point) as usize))
        } else if point >= count {
            format!("{digits}{}", "0".repeat((point - count) as usize))
        } else {
            let (whole, fraction) = digits.split_at(point as usize);
            format!("{whole}.{fraction}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let mantissa = if rest.is_empty() {
            first.to_owned()
        } else {
            format!("{first}.{rest}")
        };
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{}", exponent.abs())
    };
    if negative {
        format!("-{magnitude}")
    } else {
        magnitude
    }
}

/// JSON number spelling used by `JSON.stringify`.
pub(crate) fn js_json_number(number: f64) -> String {
    if number.is_finite() {
        js_number_string(number)
    } else {
        "null".to_owned()
    }
}

/// `String(credential.access)` for a truthy stored access value.
pub(crate) fn js_access(value: &Value) -> Option<String> {
    js_truthy(value).then(|| js_string(value))
}

/// `Date.now() + trigger >= Number(credential.expires)` for stored JSON.
pub(crate) fn js_number(value: &Value) -> f64 {
    if value.is_object() {
        f64::NAN
    } else if value.is_array() {
        typo::js_number_text(&js_string(value))
    } else if value.is_null() || value == false {
        0.0
    } else if value == true {
        1.0
    } else if let Some(text) = value.as_str() {
        typo::js_number_text(text)
    } else {
        value.as_f64().unwrap_or(f64::NAN)
    }
}

pub(crate) fn expires_soon(credential: &Value, trigger_ms: u64) -> bool {
    if !credential.has_key("expires") {
        return false;
    }
    let number = js_number(&credential["expires"]);
    !number.is_nan() && number <= crate::session::millis().saturating_add(trigger_ms) as f64
}

pub fn token(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
) -> Result<String, Error> {
    token_for(provider, registrations, dir, cancel, None)
}

/// The token of the account `pin` names (id, name), or of the one in use without a pin.
pub(crate) fn token_for(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    pin: Option<(&str, &str)>,
) -> Result<String, Error> {
    token_with_validity(
        provider,
        registrations,
        dir,
        cancel,
        Validity::new(DEFAULT_MINIMUM_VALIDITY_MS),
        pin,
    )?
    .ok_or_else(|| "OAuth provider returned an empty API key".into())
}

const CANCELLED: &str = "Request cancelled";


pub(crate) fn credential_with_validity(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    validity: Validity,
    pin: Option<(&str, &str)>,
) -> Result<Value, Error> {
    let models = registrations.disk_config(dir);
    let gateway = crate::radius_catalog::gateway(provider, &models["providers"][provider])
        .filter(|_| !registrations.has_extension_oauth(provider));
    let openrouter = provider == "openrouter" && !registrations.has_extension_oauth(provider);
    let copilot = provider == "github-copilot" && !registrations.has_extension_oauth(provider);
    let xai = provider == "xai" && !registrations.has_extension_oauth(provider);
    let meta = provider == "meta" && !registrations.has_extension_oauth(provider);
    let kimi = provider == "kimi-coding" && !registrations.has_extension_oauth(provider);
    let chatgpt = provider == "openai" && !registrations.has_extension_oauth(provider);
    let codex = provider == "openai-codex" && !registrations.has_extension_oauth(provider);
    let host = registrations.host.upgrade();
    let operation = |op: &str, credential: &Value, cancel: &Cancellation| {
        host.as_ref()
            .ok_or("OAuth extension host exited".into())
            .and_then(|host| {
                host.request(
                    object! {op:op,provider:provider,credential:credential.clone()},
                    cancel,
                    |_| Ok(()),
                )
            })
    };
    // Pi acquires the auth lock before reading and keeps it across the
    // provider request and the write, so both implementations share one
    // rotation and a concurrent in-place Pi write cannot be read halfway.
    let (path, lock) = resources::lock_auth_json(dir, || cancel.aborted())?;
    let mut doc = resources::auth_config(dir)?;
    // Several accounts are Codex's alone; every other provider keeps its one record as before.
    let accounts = provider == crate::plan_usage::CODEX;
    if accounts {
        crate::account_records::reconcile(&mut doc, provider);
    }
    // The account whose sign-in this is: the one the request's turn fixed, else the one in use.
    // One that was removed since stops the request; another is never taken in its place.
    let account = match pin {
        _ if !accounts => None,
        Some((id, name)) => {
            if !crate::account_records::accounts(&doc, provider).list.iter().any(|a| a.id == id) {
                return Err(crate::accounts::gone("Codex", id, name).into());
            }
            Some(id.to_owned())
        }
        None => crate::account_records::in_use(&doc, provider),
    };
    let mut credential = stored(&doc, provider, account.as_deref()).clone();
    // The stored credential is not validated here: the JavaScript store only
    // requires an object record, and a token that is not due for refresh is
    // handed to the provider's toAuth unchanged. Only refreshed credentials
    // (which this process received from a provider) are validated.
    if expires_soon(&credential, validity.trigger()) {
        // Once an exchange is sent, the old refresh token may be spent: each of Typo's own runs to
        // its time limit (curl `--max-time`) whatever the request does meanwhile, and its new token
        // is saved before a cancellation counts (`oauth_http::until_sent`). Before every further
        // attempt, retry, delay or discovery request the request's cancellation counts. An
        // extension's refresh gets `PATIENCE` to end once the request is stopped. `Renewal` keeps
        // Typo itself from ending, or being ended by another Typo, before the save.
        if cancel.aborted() {
            return Err(CANCELLED.into());
        }
        let renewal = crate::oauth_http::Renewal::begin(dir);
        let refreshed = if let Some(gateway) = gateway {
            crate::radius_oauth::refresh(gateway, &credential, cancel)
        } else if openrouter {
            Ok(credential.clone())
        } else if copilot {
            crate::copilot_oauth::refresh(&credential, cancel)
        } else if xai {
            crate::xai_oauth::refresh(&credential, cancel)
        } else if meta {
            crate::meta_oauth::refresh(&credential, cancel)
        } else if kimi {
            crate::kimi_oauth::refresh(&credential, cancel)
        } else if chatgpt {
            crate::chatgpt_oauth::refresh(&credential, cancel)
        } else if codex {
            crate::codex_oauth::refresh(&credential, cancel)
        } else {
            with_patience(cancel, PATIENCE, |cancel| operation("oauth_refresh", &credential, cancel))
        };
        credential = match refreshed {
            Err(_) if cancel.aborted() => return Err(CANCELLED.into()),
            Err(error) if refused(&error.to_string()) => {
                // Another process may have renewed it: with the lock if this one lost it, such as
                // while the computer slept.
                let _lock = lock.ensure_owned().err().and_then(|_| resources::lock_auth_json(dir, || cancel.aborted()).ok());
                match newer_sign_in(dir, provider, account.as_deref(), &credential, validity) {
                    Some(newer) => newer,
                    None => return Err(sign_in_again(error, provider)),
                }
            }
            Err(error) => return Err(error),
            Ok(next) => {
                let latest = save_surely(dir, path, lock, provider, account.as_deref(), &credential, next)?;
                stored(&latest, provider, account.as_deref()).clone()
            }
        };
        drop(renewal);
        if cancel.aborted() {
            return Err(CANCELLED.into());
        }
        if validity.required && expires_soon(&credential, validity.trigger()) {
            return Err(format!(
                "OAuth refresh returned a token that expires too soon for {provider}"
            )
            .into());
        }
    }
    Ok(credential)
}

/// How long an extension's refresh goes on once its request was stopped. It may have used up the
/// old token already.
const PATIENCE: Duration = Duration::from_secs(15);

fn with_patience<T>(cancel: &Cancellation, patience: Duration, run: impl FnOnce(&Cancellation) -> T) -> T {
    let own = &Cancellation::default();
    let (running, ended) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let mut stopped = None;
            while ended.recv_timeout(Duration::from_millis(50)) == Err(mpsc::RecvTimeoutError::Timeout) {
                if cancel.aborted() && stopped.get_or_insert_with(Instant::now).elapsed() >= patience {
                    return own.abort();
                }
            }
        });
        let result = run(own);
        drop(running);
        result
    })
}

fn stored<'a>(doc: &'a Value, provider: &str, account: Option<&str>) -> &'a Value {
    match account {
        Some(id) => crate::account_records::record(doc, provider, id),
        None => &doc[provider],
    }
}

/// A sign-in saved since `credential` was read that need not be renewed.
fn newer_sign_in(dir: &Path, provider: &str, account: Option<&str>, credential: &Value, validity: Validity) -> Option<Value> {
    let mut doc = resources::auth_config(dir).ok()?;
    if provider == crate::plan_usage::CODEX {
        crate::account_records::reconcile(&mut doc, provider);
    }
    let now = stored(&doc, provider, account);
    (now != credential && now["type"] == "oauth" && !expires_soon(now, validity.trigger())).then(|| now.clone())
}

/// `save_refreshed`, once more under a new lock if that fails: the old token may be used up, and
/// the lock can be lost while the computer sleeps.
fn save_surely(
    dir: &Path,
    path: PathBuf,
    lock: resources::JsonLock,
    provider: &str,
    account: Option<&str>,
    credential: &Value,
    next: Value,
) -> Result<Value, Error> {
    let first = match save_refreshed(dir, &path, &lock, provider, account, credential, next.clone()) {
        Err(error) => error,
        saved => return saved,
    };
    drop(lock);
    let (path, lock) = resources::lock_auth_json(dir, || false).map_err(|_| first)?;
    save_refreshed(dir, &path, &lock, provider, account, credential, next)
}

/// Saves the answer of a refresh that was sent, under the auth lock the refresh holds: only the
/// record it came from is written (Codex: the pinned account's, parked or in use), and a login
/// or logout that happened meanwhile is kept. Returns the file as it is then.
pub(crate) fn save_refreshed(
    dir: &Path,
    path: &Path,
    lock: &resources::JsonLock,
    provider: &str,
    account: Option<&str>,
    credential: &Value,
    next: Value,
) -> Result<Value, Error> {
    let accounts = provider == crate::plan_usage::CODEX;
    resources::update_json_if_locked(
        lock,
        path,
        "auth.json",
        || resources::auth_config(dir),
        |doc| {
            // Preserve a new login or logout which completed during the provider callback,
            // and every other account's sign-in: only the record it came from is written.
            if !accounts {
                if doc[provider] != *credential {
                    return Ok(false);
                }
                doc[provider] = next.clone();
                return Ok(true);
            }
            crate::account_records::reconcile(doc, provider);
            Ok(crate::account_records::write_back(doc, provider, account, credential, &next))
        },
    )
}

pub(crate) fn token_with_validity(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    validity: Validity,
    pin: Option<(&str, &str)>,
) -> Result<Option<String>, Error> {
    let credential = credential_with_validity(provider, registrations, dir, cancel, validity, pin)?;
    let (descriptor, _) = registrations.describe_provider(dir, provider)?;
    let native = !registrations.has_extension_oauth(provider);
    // `toAuth` maps a falsy stored access value to an absent API key; other
    // values are stringified with JavaScript's `String()` rules.
    if native && crate::radius_catalog::gateway(provider, &descriptor).is_some() {
        return Ok(js_access(&credential["access"]));
    }
    if native {
        match provider {
            "openai-codex" | "openrouter" | "github-copilot" | "kimi-coding"
            | "xai" | "meta" | "openai" => return Ok(js_access(&credential["access"])),
            _ => {}
        }
    }
    let host = registrations
        .host
        .upgrade()
        .ok_or("OAuth extension host exited")?;
    host.request(
        object! {op:"oauth_key",provider:provider,credential:credential},
        cancel,
        |_| Ok(()),
    )?
    .as_str()
    .filter(|s| !s.is_empty())
    .map(|s| Some(s.to_owned()))
    .ok_or_else(|| "OAuth provider returned an empty API key".into())
}

/// Whether the server turned a refresh down.
fn refused(text: &str) -> bool {
    text.starts_with("401 ") || text.starts_with("403 ")
        || ["(400)", "(401)", "(403)", "status 400", "status 401", "status 403", "invalid_grant"].iter().any(|sign| text.contains(sign))
}

/// A refresh the server turned down will not succeed until the next sign-in.
fn sign_in_again(error: crate::Error, provider: &str) -> crate::Error {
    let text = error.to_string();
    if refused(&text) && !text.contains("/login") {
        format!("{}. Run /login {provider} to sign in again.", text.trim_end_matches('.')).into()
    } else {
        error
    }
}

#[cfg(test)]
mod refresh_hint_tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-oauth-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_new_token_is_saved_also_when_the_lock_was_lost_meanwhile() {
        let dir = folder("lost-lock");
        let old = object! {"type":"oauth",access:"old",refresh:"used-up",expires:1};
        let new = object! {"type":"oauth",access:"new",refresh:"rotated",expires:9_999_999_999_999u64};
        let write = |record: &Value| std::fs::write(dir.join("auth.json"), object! {xai: record.clone()}.dump()).unwrap();
        write(&old);
        assert!(newer_sign_in(&dir, "xai", None, &old, Validity::new(0)).is_none());
        let (path, lock) = resources::lock_auth_json(&dir, || false).unwrap();
        // As when the computer slept, and another Typo took the lock for one left behind.
        std::fs::remove_dir(dir.join("auth.json.lock")).unwrap();
        assert!(save_refreshed(&dir, &path, &lock, "xai", None, &old, new.clone()).is_err());
        save_surely(&dir, path, lock, "xai", None, &old, new.clone()).unwrap();
        assert_eq!(resources::auth_config(&dir).unwrap()["xai"], new);
        // The other Typo, whose refresh of the old one is turned down, finds it.
        assert_eq!(newer_sign_in(&dir, "xai", None, &old, Validity::new(0)), Some(new.clone()));
        // A new sign-in is not overwritten.
        let (path, lock) = resources::lock_auth_json(&dir, || false).unwrap();
        save_surely(&dir, path, lock, "xai", None, &old, old.clone()).unwrap();
        assert_eq!(resources::auth_config(&dir).unwrap()["xai"], new);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stopped_request_gives_an_extensions_refresh_time_to_end() {
        let stopped = Cancellation::default();
        stopped.abort();
        let wait = |cancel: &Cancellation, most: u64| {
            let started = Instant::now();
            while !cancel.aborted() && started.elapsed() < Duration::from_millis(most) {
                std::thread::sleep(Duration::from_millis(5));
            }
            cancel.aborted()
        };
        assert!(!with_patience(&stopped, Duration::from_secs(60), |cancel| wait(cancel, 200)), "it can end");
        assert!(with_patience(&stopped, Duration::from_millis(100), |cancel| wait(cancel, 30_000)), "but not go on for ever");
    }

    #[test]
    fn another_providers_sign_in_is_read_and_written_back_as_one_record() {
        // OpenRouter's refresh keeps its record as it is, so the whole path runs without a server.
        let dir = std::env::temp_dir().join(format!("typo-oauth-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let record = json::object! {"type":"oauth",access:"made-up-access",refresh:"made-up-refresh",expires:1};
        std::fs::write(dir.join("auth.json"), json::object! {openrouter: record.clone()}.dump()).unwrap();
        for _ in 0..2 {
            let got = super::credential_with_validity("openrouter", &Default::default(), &dir, &Cancellation::default(), super::Validity::new(0), None).unwrap();
            assert_eq!(got, record, "found again after it was due and written back");
        }
        // No account bookkeeping is added for it: only Codex has several accounts.
        let saved = json::parse(&std::fs::read_to_string(dir.join("auth.json")).unwrap()).unwrap();
        assert!(!saved.has_key(crate::account_records::PARKED), "{saved}");
        let mut doc = saved.clone();
        assert!(!crate::account_records::reconcile(&mut doc, "openrouter") && doc == saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_request_sends_no_refresh_of_any_built_in_provider() {
        // Stopped before: nothing is sent, so nothing can be spent, and it says so at once.
        let stopped = Cancellation::default();
        stopped.abort();
        let record = json::object! {"type":"oauth",access:"made-up-access",refresh:"made-up-refresh",expires:1,clientId:"made-up-client"};
        let started = std::time::Instant::now();
        for refresh in [crate::kimi_oauth::refresh, crate::copilot_oauth::refresh, crate::xai_oauth::refresh,
            crate::meta_oauth::refresh, crate::chatgpt_oauth::refresh, crate::codex_oauth::refresh] {
            assert!(refresh(&record, &stopped).is_err());
        }
        assert!(crate::radius_oauth::refresh("127.0.0.1:9", &record, &stopped).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "no request was started");
    }

    #[test]
    fn a_refused_refresh_names_the_command_to_run() {
        let said = |error: &str| super::sign_in_again(error.into(), "openai-codex").to_string();
        assert_eq!(said("OpenAI Codex token request failed (401)"), "OpenAI Codex token request failed (401). Run /login openai-codex to sign in again.");
        assert!(said("Kimi Code token refresh unauthorized (status 401)").contains("/login"));
        for kept in ["OpenAI OAuth token request failed (503)", "Login cancelled", "Run `/login meta`"] {
            assert_eq!(said(kept), kept);
        }
    }
}
