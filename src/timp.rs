//! Built-in TIMP (TEE Inference Marketplace Protocol) OpenAI-compatible provider.
//!
//! Routes OpenAI Chat Completions (`stream: true`, full tool calling) through the
//! local `timp up` buyer proxy, which handles TEE attestation and on-chain USDC
//! payment channels transparently.

use crate::Error;
use json::{JsonValue as Value, object};
use std::path::Path;

pub(crate) const ID: &str = "timp";
pub(crate) const ALIAS: &str = "tee";
pub(crate) const DISPLAY_NAME: &str = "TIMP (TEE Inference)";
pub(crate) const DEFAULT_PROXY_URL: &str = "http://127.0.0.1:8787/v1";
pub(crate) const DEFAULT_MODEL: &str = "Qwen/Qwen4-35B-A3B-FP8";
pub(crate) const DEFAULT_API_KEY: &str = "timp-local";
pub(crate) const DEFAULT_RPC_URL: &str = "https://sepolia.base.org";
pub(crate) const BASE_SEPOLIA_CHAIN_ID: u64 = 84_532;
pub(crate) const BASE_SEPOLIA_USDC: &str = "0x036CbD53842c5426634e7929541eC2318f3dCF7e";
pub(crate) const BASE_SEPOLIA_DELIVERY_CHANNEL: &str =
    "0xA54538446Add7a6cCbb62087eA9a433eA712806e";

pub(crate) fn is_timp_provider(provider: &str) -> bool {
    provider.eq_ignore_ascii_case(ID) || provider.eq_ignore_ascii_case(ALIAS)
}

pub(crate) fn normalize_provider_name(provider: &str) -> &str {
    if is_timp_provider(provider) {
        ID
    } else {
        provider
    }
}

/// TIMP is hidden until asked for: `--timp`, `TYPO_TIMP=1`, or a wallet, token or proxy
/// address already set up on this computer. `--provider timp` and `typo timp` always work.
pub(crate) fn enabled() -> bool {
    static ASKED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::args_os().any(|arg| arg == "--timp")
            || std::env::var("TYPO_TIMP").is_ok_and(|v| v.trim() == "1")
    });
    *ASKED || is_configured()
}

/// Return true only when TIMP has been explicitly configured in the environment
/// (`TIMP_API_KEY` / `TIMP_PROXY_URL`) or initialized locally via `typo timp setup`
/// (`~/.typo/timp/wallet.key` or `~/.typo/timp/proxy.token`).
pub(crate) fn is_configured() -> bool {
    for var in ["TIMP_API_KEY", "TIMP_PROXY_URL"] {
        if std::env::var(var)
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
        {
            return true;
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let dir = std::path::PathBuf::from(home).join(".typo").join("timp");
        if dir.join("wallet.key").is_file() || dir.join("proxy.token").is_file() {
            return true;
        }
    }
    false
}

/// Normalize a user-supplied proxy URL so it always ends with `/v1`.
pub(crate) fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return DEFAULT_PROXY_URL.to_owned();
    }
    if trimmed.ends_with("/v1") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/v1")
    }
}

/// OpenAI-compatible `/v1` base URL for the local TIMP proxy.
pub(crate) fn base_url() -> String {
    match std::env::var("TIMP_PROXY_URL") {
        Ok(raw) if !raw.trim().is_empty() => normalize_base_url(&raw),
        _ => DEFAULT_PROXY_URL.to_owned(),
    }
}

/// Root URL of the local TIMP proxy (without trailing `/v1`), used for `/healthz`.
pub(crate) fn proxy_root_url() -> String {
    let url = base_url();
    url.strip_suffix("/v1").unwrap_or(&url).to_owned()
}

/// Bearer token sent to the local TIMP proxy:
/// `TIMP_API_KEY` env var if set, else `~/.typo/timp/proxy.token` if present, else `"timp-local"`.
pub(crate) fn api_key() -> String {
    if let Ok(raw) = std::env::var("TIMP_API_KEY") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let token_path = std::path::PathBuf::from(home)
            .join(".typo")
            .join("timp")
            .join("proxy.token");
        if let Ok(raw) = std::fs::read_to_string(&token_path) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    DEFAULT_API_KEY.to_owned()
}

/// A token saved by `/login`, or the proxy's current one when the prompt was left blank.
pub(crate) fn token_or_local(saved: Option<String>) -> String {
    saved
        .filter(|key| !key.is_empty() && key != DEFAULT_API_KEY)
        .unwrap_or_else(api_key)
}

/// Base Sepolia JSON-RPC URL (`TIMP_RPC_URL` if set, else `https://sepolia.base.org`).
pub(crate) fn rpc_url() -> String {
    std::env::var("TIMP_RPC_URL")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_RPC_URL.to_owned())
}

/// Redact embedded API keys, credentials, query strings, and paths from an RPC URL,
/// returning only `scheme://host` (preserving port if present).
pub(crate) fn redact_rpc_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = authority
            .rsplit_once('@')
            .map(|(_, h)| h)
            .unwrap_or(authority);
        if !scheme.is_empty() && !host.is_empty() {
            return format!("{scheme}://{host}");
        }
    }
    "<redacted-rpc-url>".to_owned()
}

/// Build a catalog model entry for the TIMP OpenAI-compatible proxy.
pub(crate) fn model_entry(base_url: &str, id: &str) -> Value {
    object! {
        id: id,
        name: id,
        api: "openai-completions",
        provider: ID,
        baseUrl: base_url,
        reasoning: true,
        input: ["text"],
        cost: {
            input: 0.30,
            output: 1.20,
            cacheRead: 0.06,
            cacheWrite: 0.0,
        },
        contextWindow: 131_072,
        maxTokens: 2_048,
        compat: {
            supportsStore: false,
            supportsDeveloperRole: false,
            supportsUsageInStreaming: true,
            supportsStrictMode: false,
            maxTokensField: "max_tokens",
        },
    }
}

/// Register the built-in `timp` provider and default/cached models into the catalog config.
pub(crate) fn restore(_dir: &Path, store: &Value, config: &mut Value) -> Result<(), Error> {
    let url = base_url();
    let cfg = &mut config["providers"][ID];
    if !cfg["baseUrl"].is_string() {
        cfg["baseUrl"] = url.as_str().into();
    }
    if !cfg["api"].is_string() {
        cfg["api"] = "openai-completions".into();
    }
    if !cfg["name"].is_string() {
        cfg["name"] = DISPLAY_NAME.into();
    }
    let active_base = cfg["baseUrl"].as_str().unwrap_or(&url).to_owned();

    let mut models: Vec<Value> = store[ID]["models"]
        .members()
        .filter(|m| m["id"].is_string())
        .cloned()
        .collect();
    if !models.iter().any(|m| m["id"] == DEFAULT_MODEL)
        && !cfg["models"].members().any(|m| m["id"] == DEFAULT_MODEL)
    {
        models.insert(0, model_entry(&active_base, DEFAULT_MODEL));
    }
    models.retain(|m| !cfg["models"].members().any(|d| d["id"] == m["id"]));
    for m in &mut models {
        crate::catalog::literal_remote_headers(m);
        m["provider"] = ID.into();
        m["baseUrl"] = active_base.as_str().into();
        if !m["api"].is_string() {
            m["api"] = "openai-completions".into();
        }
    }
    models.extend(cfg["models"].members().cloned());
    cfg["models"] = models.into();
    Ok(())
}
