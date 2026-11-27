//! Session-scoped OAuth providers and coordinated refresh-token rotation.
use super::Host;
use crate::{Error, catalog::ProviderRegistrations, provider::Cancellation, resources};
use json::{JsonValue as Value, object};
use std::path::Path;

pub fn supported(provider: &str, registration: &Value) -> bool {
    matches!(
        provider,
        "openai"
            | "openai-codex"
            | "kimi-coding"
            | "meta"
            | "xai"
            | "github-copilot"
            | "openrouter"
            | "anthropic"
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
    let next = match provider {
        "radius" => crate::radius_oauth::refresh(
            gateway.unwrap_or("https://radius.pi.dev"),
            credential,
            cancel,
        )?,
        "anthropic" => crate::anthropic_oauth::refresh(credential, cancel)?,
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

fn js_number_text(text: &str) -> f64 {
    let text = text.trim_matches(pi_port::ecmascript_whitespace);
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |value| value as f64);
        }
    }
    // Rust accepts "inf" and "-inf" while JavaScript only recognizes the
    // exact spellings "Infinity" and "-Infinity".
    if text == "Infinity" || text == "+Infinity" {
        return f64::INFINITY;
    }
    if text == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    if text
        .chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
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
        js_number_text(&js_string(value))
    } else if value.is_null() || value == false {
        0.0
    } else if value == true {
        1.0
    } else if let Some(text) = value.as_str() {
        js_number_text(text)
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

fn refresh_lock(provider: &str, dir: &Path, cancel: &Cancellation) -> Result<std::fs::File, Error> {
    use sha2::{Digest, Sha256};
    let name = format!(
        "oauth-refresh-{:x}.lock",
        Sha256::digest(provider.as_bytes())
    );
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(name))?;
    loop {
        if cancel.aborted() {
            return Err("OAuth refresh cancelled".into());
        }
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

pub fn token(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
) -> Result<String, Error> {
    token_with_validity(
        provider,
        registrations,
        dir,
        cancel,
        Validity::new(DEFAULT_MINIMUM_VALIDITY_MS),
    )?
    .ok_or_else(|| "OAuth provider returned an empty API key".into())
}

pub(crate) fn credential_with_validity(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    validity: Validity,
) -> Result<Value, Error> {
    let models = registrations.disk_config(dir);
    let gateway = crate::radius_catalog::gateway(provider, &models["providers"][provider])
        .filter(|_| !registrations.has_extension_oauth(provider));
    let anthropic = provider == "anthropic" && !registrations.has_extension_oauth(provider);
    let openrouter = provider == "openrouter" && !registrations.has_extension_oauth(provider);
    let copilot = provider == "github-copilot" && !registrations.has_extension_oauth(provider);
    let xai = provider == "xai" && !registrations.has_extension_oauth(provider);
    let meta = provider == "meta" && !registrations.has_extension_oauth(provider);
    let kimi = provider == "kimi-coding" && !registrations.has_extension_oauth(provider);
    let chatgpt = provider == "openai" && !registrations.has_extension_oauth(provider);
    let codex = provider == "openai-codex" && !registrations.has_extension_oauth(provider);
    let host = registrations.host.upgrade();
    let operation = |op: &str, credential: &Value| {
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
    let credentials = resources::auth_config(dir)?;
    let mut credential = credentials[provider].clone();
    // The stored credential is not validated here: the JavaScript store only
    // requires an object record, and a token that is not due for refresh is
    // handed to the provider's toAuth unchanged. Only refreshed credentials
    // (which this process received from a provider) are validated.
    if expires_soon(&credential, validity.trigger()) {
        let _lock = refresh_lock(provider, dir, cancel)?;
        credential = resources::auth_config(dir)?.remove(provider);
        if expires_soon(&credential, validity.trigger()) {
            let next = if let Some(gateway) = gateway {
                crate::radius_oauth::refresh(gateway, &credential, cancel)?
            } else if anthropic {
                crate::anthropic_oauth::refresh(&credential, cancel)?
            } else if openrouter {
                credential.clone()
            } else if copilot {
                crate::copilot_oauth::refresh(&credential, cancel)?
            } else if xai {
                crate::xai_oauth::refresh(&credential, cancel)?
            } else if meta {
                crate::meta_oauth::refresh(&credential, cancel)?
            } else if kimi {
                crate::kimi_oauth::refresh(&credential, cancel)?
            } else if chatgpt {
                crate::chatgpt_oauth::refresh(&credential, cancel)?
            } else if codex {
                crate::codex_oauth::refresh(&credential, cancel)?
            } else {
                operation("oauth_refresh", &credential)?
            };
            let latest = resources::update_json_if(
                dir,
                "auth.json",
                || resources::auth_config(dir),
                |doc| {
                    // Preserve a new login or logout which completed during the provider callback.
                    if doc[provider] != credential {
                        return Ok(false);
                    }
                    doc[provider] = next;
                    Ok(true)
                },
            )?;
            credential = latest[provider].clone();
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

pub(crate) fn token_with_validity(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    validity: Validity,
) -> Result<Option<String>, Error> {
    let credential = credential_with_validity(provider, registrations, dir, cancel, validity)?;
    let (descriptor, _) = registrations.describe_provider(dir, provider)?;
    let native = !registrations.has_extension_oauth(provider);
    // `toAuth` maps a falsy stored access value to an absent API key; other
    // values are stringified with JavaScript's `String()` rules.
    if native && crate::radius_catalog::gateway(provider, &descriptor).is_some() {
        return Ok(js_access(&credential["access"]));
    }
    if native {
        match provider {
            "openai-codex" | "anthropic" | "openrouter" | "github-copilot" | "kimi-coding"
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
