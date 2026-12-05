//! Authenticated live model discovery for account-backed providers (`chatgpt`,
//! `openai`, `anthropic`, `openrouter`, `google`).
//!
//! Public catalogs (bundled or `pi.dev`) list every model a vendor has ever
//! shipped, which can omit newly launched account models and include tiers the
//! current account cannot access. When the user runs `/model refresh` or
//! `typo update --models`, this module queries the provider's official models
//! endpoint using the user's own credential (via `curl --config -` stdin so
//! secrets never appear in `argv`), merges discovered IDs with rich catalog
//! metadata, and records `accountModels` in `models-store.json` so unentitled
//! models are filtered out.

use super::{baseline, chat_group, refresh_output};
use crate::{Error, provider::Cancellation, resources};
use json::{JsonValue as Value, array, object};
use std::{
    collections::{BTreeMap, HashSet},
    io::Write,
    path::Path,
    process::Stdio,
};

pub(crate) fn supports(provider: &str) -> bool {
    matches!(
        provider,
        "openai" | "openai-codex" | "chatgpt" | "anthropic" | "openrouter" | "google"
    )
}

/// Extract the authenticated account-model allowlist from `models-store.json`
/// for `provider`, if a live account refresh has populated it.
pub(crate) fn allowed_models(
    provider: &str,
    cache: &Value,
    cfg: &Value,
) -> Option<HashSet<String>> {
    let list = &cache[provider]["accountModels"];
    if !list.is_array() || list.is_empty() {
        return None;
    }
    let mut allowed: HashSet<String> = list
        .members()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    if allowed.is_empty() {
        return None;
    }
    // Always preserve models explicitly configured by the user in models.json.
    for m in cfg["models"].members() {
        if let Some(id) = m["id"].as_str() {
            allowed.insert(id.to_owned());
        }
    }
    Some(allowed)
}

/// Returns `true` if an OpenAI / ChatGPT model ID from `/v1/models` is a chat
/// or reasoning model rather than an embedding, audio, TTS, moderation, or
/// image-only endpoint.
pub(crate) fn is_openai_chat_model(id: &str, known_chat: &HashSet<&str>) -> bool {
    if known_chat.contains(id) {
        return true;
    }
    let lower = id.to_ascii_lowercase();
    for excluded_prefix in [
        "text-embedding",
        "embedding-",
        "whisper",
        "tts-",
        "dall-e",
        "omni-moderation",
        "text-moderation",
        "babbage",
        "davinci",
        "curie",
        "ada",
        "sora",
        "gpt-image",
        "gpt-audio",
        "chatgpt-image",
    ] {
        if lower.starts_with(excluded_prefix) {
            return false;
        }
    }
    for excluded_substr in [
        "-realtime",
        "-transcribe",
        "-tts",
        "-audio",
        "-embedding",
        "-moderation",
        "-search-preview",
        "image-generation",
    ] {
        if lower.contains(excluded_substr) {
            return false;
        }
    }
    lower.starts_with("gpt-")
        || lower.starts_with("chatgpt-")
        || lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("codex")
}

#[derive(Debug, Clone)]
pub(crate) struct DiscoveredModel {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) context_window: Option<u64>,
    pub(crate) max_tokens: Option<u64>,
}

fn sanitize_model_id(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed)
}

pub(crate) fn parse_provider_models(
    provider: &str,
    body: &str,
    known_chat: &HashSet<&str>,
) -> Result<Vec<DiscoveredModel>, Error> {
    let parsed =
        json::parse(body).map_err(|e| format!("Invalid models JSON from {provider}: {e}"))?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    match provider {
        "chatgpt" | "openai" | "openai-codex" => {
            if !parsed["data"].is_array() {
                return Err(format!("Unexpected /models payload from {provider}").into());
            }
            for item in parsed["data"].members() {
                let Some(id) = item["id"].as_str().and_then(sanitize_model_id) else {
                    continue;
                };
                if is_openai_chat_model(id, known_chat) && seen.insert(id.to_owned()) {
                    out.push(DiscoveredModel {
                        id: id.to_owned(),
                        name: None,
                        context_window: item["context_window"].as_u64(),
                        max_tokens: item["max_output_tokens"].as_u64(),
                    });
                }
            }
        }
        "anthropic" => {
            if !parsed["data"].is_array() {
                return Err("Unexpected /v1/models payload from anthropic".into());
            }
            for item in parsed["data"].members() {
                let Some(id) = item["id"].as_str().and_then(sanitize_model_id) else {
                    continue;
                };
                if seen.insert(id.to_owned()) {
                    out.push(DiscoveredModel {
                        id: id.to_owned(),
                        name: item["display_name"].as_str().map(str::to_owned),
                        context_window: item["context_window"].as_u64(),
                        max_tokens: item["max_tokens"].as_u64(),
                    });
                }
            }
        }
        "openrouter" => {
            if !parsed["data"].is_array() {
                return Err("Unexpected /models payload from openrouter".into());
            }
            for item in parsed["data"].members() {
                let Some(id) = item["id"].as_str().and_then(sanitize_model_id) else {
                    continue;
                };
                if seen.insert(id.to_owned()) {
                    out.push(DiscoveredModel {
                        id: id.to_owned(),
                        name: item["name"].as_str().map(str::to_owned),
                        context_window: item["context_length"].as_u64(),
                        max_tokens: item["top_provider"]["max_completion_tokens"].as_u64(),
                    });
                }
            }
        }
        "google" => {
            if !parsed["models"].is_array() {
                return Err("Unexpected /models payload from google".into());
            }
            for item in parsed["models"].members() {
                let Some(raw_name) = item["name"].as_str() else {
                    continue;
                };
                let Some(id) =
                    sanitize_model_id(raw_name.strip_prefix("models/").unwrap_or(raw_name))
                else {
                    continue;
                };
                let methods = &item["supportedGenerationMethods"];
                let supports_generate = methods.is_null()
                    || methods
                        .members()
                        .any(|m| m.as_str() == Some("generateContent"));
                if supports_generate && seen.insert(id.to_owned()) {
                    out.push(DiscoveredModel {
                        id: id.to_owned(),
                        name: item["displayName"].as_str().map(str::to_owned),
                        context_window: item["inputTokenLimit"].as_u64(),
                        max_tokens: item["outputTokenLimit"].as_u64(),
                    });
                }
            }
        }
        _ => {}
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn infer_reasoning(provider: &str, id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    match provider {
        "chatgpt" | "openai" | "openai-codex" => {
            lower.starts_with("o1")
                || lower.starts_with("o3")
                || lower.starts_with("o4")
                || lower.starts_with("gpt-5")
                || lower.starts_with("gpt-6")
                || lower.contains("codex")
        }
        "anthropic" => {
            lower.contains("claude-3-7")
                || lower.contains("claude-4")
                || lower.contains("claude-sonnet-4")
                || lower.contains("claude-opus-4")
        }
        "google" => lower.contains("2.5") || lower.contains("3-") || lower.contains("thinking"),
        _ => false,
    }
}

/// Merge discovered account models with existing cached/bundled metadata so
/// known models retain full capabilities and newly launched models get a valid
/// runnable descriptor.
pub(crate) fn merge_discovered_models(
    provider: &str,
    discovered: &[DiscoveredModel],
    existing_store: &Value,
    provider_cfg: &Value,
) -> Vec<Value> {
    let mut known: BTreeMap<String, Value> = BTreeMap::new();
    if let Some(base) = baseline(provider, provider_cfg) {
        for (id, model) in base {
            known.insert(id.clone(), model.clone());
        }
    }
    for model in existing_store["models"].members() {
        if let Some(id) = model["id"].as_str()
            && model["type"].as_str().unwrap_or("chat") == "chat"
        {
            known.insert(id.to_owned(), model.clone());
        }
    }

    let template = known.values().next().cloned().unwrap_or_else(|| {
        let (api, base_url) = match provider {
            "chatgpt" => ("openai-responses", "https://api.openai.com/v1"),
            "openai" => ("openai-responses", "https://api.openai.com/v1"),
            "openai-codex" => ("openai-codex-responses", "https://chatgpt.com/backend-api"),
            "anthropic" => ("anthropic-messages", "https://api.anthropic.com"),
            "openrouter" => ("openai-completions", "https://openrouter.ai/api/v1"),
            "google" => (
                "google-generative-ai",
                "https://generativelanguage.googleapis.com/v1beta",
            ),
            _ => ("openai-completions", ""),
        };
        object! {
            provider: provider,
            api: api,
            baseUrl: base_url,
            contextWindow: 128_000,
            maxTokens: 16_384,
            input: ["text", "image"],
            cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0}
        }
    });

    let mut merged = Vec::with_capacity(discovered.len());
    for item in discovered {
        if let Some(mut existing) = known.get(&item.id).cloned() {
            if let Some(ctx) = item.context_window.filter(|n| *n > 0)
                && existing["contextWindow"].as_u64().unwrap_or(0) == 0
            {
                existing["contextWindow"] = ctx.into();
            }
            if let Some(max_tok) = item.max_tokens.filter(|n| *n > 0)
                && existing["maxTokens"].as_u64().unwrap_or(0) == 0
            {
                existing["maxTokens"] = max_tok.into();
            }
            merged.push(existing);
        } else {
            let mut m = object! {
                provider: provider,
                id: item.id.as_str(),
                name: item.name.as_deref().unwrap_or(item.id.as_str()),
                api: provider_cfg["api"].as_str().or_else(|| template["api"].as_str()).unwrap_or("openai-responses"),
                baseUrl: provider_cfg["baseUrl"].as_str().or_else(|| template["baseUrl"].as_str()).unwrap_or(""),
                reasoning: infer_reasoning(provider, &item.id),
                input: ["text", "image"],
                contextWindow: item.context_window.unwrap_or_else(|| template["contextWindow"].as_u64().unwrap_or(128_000)),
                maxTokens: item.max_tokens.unwrap_or_else(|| template["maxTokens"].as_u64().unwrap_or(16_384)),
                cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0}
            };
            if provider == "chatgpt" {
                m["api"] = "openai-responses".into();
                if m["baseUrl"].as_str().unwrap_or("").is_empty() {
                    m["baseUrl"] = "https://api.openai.com/v1".into();
                }
            }
            merged.push(m);
        }
    }
    // Preserve non-chat models (image/classifier) already cached for this provider.
    for model in existing_store["models"].members() {
        if matches!(model["type"].as_str(), Some("image" | "classifier")) {
            merged.push(model.clone());
        }
    }
    merged
}

fn token_from_credential(credential: &Value) -> Option<(&str, bool)> {
    if credential["type"] == "oauth" {
        credential["access"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|tok| (tok, true))
    } else {
        credential["key"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|tok| (tok, false))
    }
}

fn fetch_endpoint(
    url: &str,
    headers: &[String],
    cancel: &Cancellation,
) -> Result<(u16, String), Error> {
    if cancel.aborted() {
        return Err("Request was aborted".into());
    }
    let mut child = std::process::Command::new("curl")
        .args([
            "-sS",
            "--connect-timeout",
            "8",
            "--max-time",
            "15",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let mut config = format!(
            "url = {}\nwrite-out = \"\\n%{{http_code}}\"\n",
            json::stringify(url)
        );
        for header in headers {
            config.push_str(&format!("header = {}\n", json::stringify(header.as_str())));
        }
        stdin.write_all(config.as_bytes())?;
    }
    let out = refresh_output(child, Some(cancel))?;
    if !out.status.success() {
        return Err(format!("curl failed with status {}", out.status).into());
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    let (body, code_str) = trimmed
        .rsplit_once('\n')
        .ok_or("Malformed response from model catalog endpoint")?;
    let status: u16 = code_str.trim().parse().unwrap_or(0);
    Ok((status, body.to_owned()))
}

/// Query the provider's official authenticated models endpoint and persist the
/// entitled model list into `models-store.json`.
///
/// Returns `Ok(Some(count))` when an authenticated live refresh succeeded, or
/// `Ok(None)` when the provider does not support live account discovery or has
/// no usable token.
pub(crate) fn refresh_if_supported(
    dir: &Path,
    provider: &str,
    provider_cfg: &Value,
    credential: &Value,
    cancel: &Cancellation,
) -> Result<Option<usize>, Error> {
    if !supports(provider) || cancel.aborted() {
        return Ok(None);
    }
    let Some((token, is_oauth)) = token_from_credential(credential) else {
        return Ok(None);
    };
    let custom_base = provider_cfg["baseUrl"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim_end_matches('/'));

    let (url, headers): (String, Vec<String>) = match provider {
        "chatgpt" | "openai" | "openai-codex" => {
            let base = custom_base.unwrap_or("https://api.openai.com/v1");
            (
                format!("{base}/models"),
                vec![
                    format!("Authorization: Bearer {token}"),
                    "Accept: application/json".into(),
                ],
            )
        }
        "anthropic" => {
            let base = custom_base.unwrap_or("https://api.anthropic.com");
            let auth_header = if is_oauth {
                format!("Authorization: Bearer {token}")
            } else {
                format!("x-api-key: {token}")
            };
            (
                format!("{base}/v1/models?limit=100"),
                vec![
                    auth_header,
                    "anthropic-version: 2023-06-01".into(),
                    "Accept: application/json".into(),
                ],
            )
        }
        "openrouter" => {
            let base = custom_base.unwrap_or("https://openrouter.ai/api/v1");
            (
                format!("{base}/models"),
                vec![
                    format!("Authorization: Bearer {token}"),
                    "Accept: application/json".into(),
                ],
            )
        }
        "google" => {
            let base = custom_base.unwrap_or("https://generativelanguage.googleapis.com/v1beta");
            (
                format!("{base}/models?pageSize=200"),
                vec![
                    format!("x-goog-api-key: {token}"),
                    "Accept: application/json".into(),
                ],
            )
        }
        _ => return Ok(None),
    };

    let (status, body) = fetch_endpoint(&url, &headers, cancel)?;
    if !(200..300).contains(&status) {
        return Err(format!("Account models request for {provider} returned HTTP {status}").into());
    }

    let known_chat: HashSet<&str> = chat_group(provider)
        .map(|g| g.summaries.iter().map(|s| s.0).collect())
        .unwrap_or_default();
    let discovered = parse_provider_models(provider, &body, &known_chat)?;
    if discovered.is_empty() {
        return Ok(None);
    }

    let now = crate::session::millis();
    let stored = resources::config(dir, "models-store.json")
        .unwrap_or(Value::Null)
        .remove(provider);
    let merged = merge_discovered_models(provider, &discovered, &stored, provider_cfg);
    let mut account_ids = array![];
    for item in &discovered {
        let _ = account_ids.push(item.id.as_str());
    }
    let count = discovered.len();
    let entry = object! {
        lastModified: now,
        checkedAt: now,
        source: "account",
        accountModels: account_ids,
        models: merged,
    };

    resources::update_json_if(
        dir,
        "models-store.json",
        || resources::config(dir, "models-store.json"),
        |store| {
            if cancel.aborted() {
                return Ok(false);
            }
            if !store.is_object() {
                return Err("Expected models-store.json to contain an object".into());
            }
            store[provider] = entry;
            Ok(true)
        },
    )?;
    Ok(Some(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_chatgpt_parser_filters_non_chat_and_synthesizes_new_models() {
        let body = r#"{
            "object": "list",
            "data": [
                {"id": "gpt-6.1-sol"},
                {"id": "gpt-5.4"},
                {"id": "gpt-5-codex"},
                {"id": "o3-pro"},
                {"id": "text-embedding-3-large"},
                {"id": "whisper-1"},
                {"id": "tts-1-hd"},
                {"id": "dall-e-3"},
                {"id": "gpt-4o-realtime-preview"},
                {"id": "omni-moderation-latest"}
            ]
        }"#;
        let known: HashSet<&str> = HashSet::new();
        let discovered = parse_provider_models("chatgpt", body, &known).unwrap();
        let ids: Vec<&str> = discovered.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["gpt-5-codex", "gpt-5.4", "gpt-6.1-sol", "o3-pro"]);

        let merged = merge_discovered_models("chatgpt", &discovered, &Value::Null, &Value::Null);
        let sol = merged.iter().find(|m| m["id"] == "gpt-6.1-sol").unwrap();
        assert_eq!(sol["provider"], "chatgpt");
        assert_eq!(sol["api"], "openai-responses");
        assert_eq!(sol["reasoning"], true);
        assert_eq!(sol["baseUrl"], "https://api.openai.com/v1");
    }

    #[test]
    fn account_allowlist_filters_unentitled_and_preserves_user_models() {
        let cache = object! {
            chatgpt: {
                accountModels: ["gpt-5.4", "gpt-6.1-sol"]
            }
        };
        let cfg = object! {
            models: [{id: "user-custom-model"}]
        };
        let allowed = allowed_models("chatgpt", &cache, &cfg).unwrap();
        assert!(allowed.contains("gpt-5.4"));
        assert!(allowed.contains("gpt-6.1-sol"));
        assert!(allowed.contains("user-custom-model"));
        assert!(!allowed.contains("gpt-4o-not-entitled"));
    }

    #[test]
    fn anthropic_and_google_parsers_handle_native_shapes() {
        let anthropic_body =
            r#"{"data":[{"id":"claude-sonnet-4-6","display_name":"Claude Sonnet 4.6"}]}"#;
        let a = parse_provider_models("anthropic", anthropic_body, &HashSet::new()).unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].id, "claude-sonnet-4-6");
        assert_eq!(a[0].name.as_deref(), Some("Claude Sonnet 4.6"));

        let google_body = r#"{"models":[
            {"name":"models/gemini-2.5-pro","displayName":"Gemini 2.5 Pro","inputTokenLimit":1048576,"outputTokenLimit":65536,"supportedGenerationMethods":["generateContent"]},
            {"name":"models/text-embedding-004","supportedGenerationMethods":["embedContent"]}
        ]}"#;
        let g = parse_provider_models("google", google_body, &HashSet::new()).unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "gemini-2.5-pro");
        assert_eq!(g[0].context_window, Some(1_048_576));
    }

    #[test]
    fn fuzz_account_model_parsers_reject_control_chars_and_corrupt_payloads() {
        let known = HashSet::new();
        for provider in [
            "openai",
            "openai-codex",
            "chatgpt",
            "anthropic",
            "openrouter",
            "google",
        ] {
            for bad in [
                "",
                "{",
                "[]",
                "null",
                r#"{"data":"oops"}"#,
                r#"{"models":123}"#,
            ] {
                assert!(parse_provider_models(provider, bad, &known).is_err());
            }
        }
        // Control characters & whitespace-only IDs must be filtered out safely.
        let hostile = r#"{"data":[
            {"id":"gpt-5.4\n\u001b[31mFAKE"},
            {"id":"   "},
            {"id":"gpt-5.4"},
            {"id":"gpt-5.4"},
            {"id":12345}
        ]}"#;
        let parsed = parse_provider_models("openai-codex", hostile, &known).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "gpt-5.4");

        let merged = merge_discovered_models("openai-codex", &parsed, &Value::Null, &Value::Null);
        assert_eq!(merged[0]["provider"], "openai-codex");
        assert!(
            merged[0]["api"].as_str().unwrap_or("").contains("codex")
                || merged[0]["api"]
                    .as_str()
                    .unwrap_or("")
                    .contains("responses")
        );
    }
}
