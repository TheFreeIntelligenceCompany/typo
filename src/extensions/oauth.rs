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
        validate(&value)?;
        Ok(Some(value))
    }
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
    token_with_validity(provider, registrations, dir, cancel, 300_000)
}

pub(crate) fn credential_with_validity(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    min_validity_ms: u64,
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
    let credentials = resources::config(dir, "auth.json")?;
    let mut credential = credentials[provider].clone();
    validate(&credential)?;
    let expires_soon = |c: &Value| {
        c["expires"]
            .as_f64()
            .is_none_or(|n| n <= crate::session::millis().saturating_add(min_validity_ms) as f64)
    };
    if expires_soon(&credential) {
        let _lock = refresh_lock(provider, dir, cancel)?;
        credential = resources::config(dir, "auth.json")?.remove(provider);
        validate(&credential)?;
        if expires_soon(&credential) {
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
            validate(&next)?;
            let latest = resources::update_json_if(
                dir,
                "auth.json",
                || resources::config(dir, "auth.json"),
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
            validate(&credential)?;
        }
    }
    Ok(credential)
}

pub fn token_with_validity(
    provider: &str,
    registrations: &ProviderRegistrations,
    dir: &Path,
    cancel: &Cancellation,
    min_validity_ms: u64,
) -> Result<String, Error> {
    let credential =
        credential_with_validity(provider, registrations, dir, cancel, min_validity_ms)?;
    let (descriptor, _) = registrations.describe_provider(dir, provider)?;
    let native = !registrations.has_extension_oauth(provider);
    if native && crate::radius_catalog::gateway(provider, &descriptor).is_some() {
        return crate::radius_oauth::api_key(&credential);
    }
    if native {
        match provider {
            "openai-codex" => return crate::codex_oauth::api_key(&credential),
            "anthropic" | "openrouter" | "github-copilot" | "kimi-coding" | "xai" | "meta"
            | "openai" => {
                return credential["access"]
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| format!("Missing {provider} OAuth access token").into());
            }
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
    .map(str::to_owned)
    .ok_or_else(|| "OAuth provider returned an empty API key".into())
}
