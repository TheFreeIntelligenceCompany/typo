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

/// Only credentials owned by Typo's native providers may be sent to the
/// corresponding native model-discovery endpoint. Extension credentials can
/// reuse a builtin provider ID, so the origin flag is authoritative.
fn discovery_allowed(provider: &str, extension_owned: bool) -> bool {
    supports(provider) && !extension_owned
}

/// Prefer the most recent successful listing. An endpoint setup in models.json
/// and an authenticated refresh in models-store.json can happen in either order.
pub(crate) fn allowed_models(
    provider: &str,
    cache: &Value,
    cfg: &Value,
) -> Option<HashSet<String>> {
    let account = &cache[provider];
    let endpoint = cfg["typoModelIds"].is_array()
        && (!account["accountModels"].is_array()
            || account["accountModels"].is_empty()
            || cfg["typoModelsAt"].as_u64().unwrap_or(0)
                >= account["checkedAt"].as_u64().unwrap_or(0));
    let list = if endpoint {
        &cfg["typoModelIds"]
    } else {
        &account["accountModels"]
    };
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
        if m["typoDiscovered"] != true
            && let Some(id) = m["id"].as_str()
        {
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
    /// Dollars per million tokens, where the list says.
    pub(crate) cost: Option<Value>,
}

/// OpenRouter's `pricing` (dollars per token, as text) as a catalog `cost`.
fn openrouter_cost(pricing: &Value) -> Option<Value> {
    let per_million = |key: &str| {
        let value = pricing[key].as_str()?.parse::<f64>().ok().filter(|v| *v >= 0.0)?;
        // Rounded so 0.0000006 reads as 0.6 and not 0.5999999999999999.
        Some((value * 1e12).round() / 1e6)
    };
    Some(object! {
        input: per_million("prompt")?,
        output: per_million("completion")?,
        cacheRead: per_million("input_cache_read").unwrap_or(0.0),
        cacheWrite: per_million("input_cache_write").unwrap_or(0.0)
    })
}


/// An endpoint that describes its models per modality states its limits inside those entries,
/// not beside them: Particle AI's schema 2.4 puts the context window under the text input and the
/// reply ceiling under the text output. Typo read neither, so a model advertising a 1,048,576
/// token window and the same again of output was taken for an unknown one and given a guess.
fn modality_limit(modalities: &Value, kind: &str, read: impl Fn(&Value) -> Option<u64>) -> Option<u64> {
    // `find_map`, not `find`: a listing may carry more than one entry of a kind, and the first
    // need not be the one that states the limit.
    modalities
        .members()
        .filter(|m| m["type"] == kind)
        .find_map(|m| read(m))
        .filter(|&n| n > 0)
}

/// A limit counted in anything but tokens is not a token limit. An endpoint that measures a
/// reply in characters would otherwise have that number stored as a token count, which claims
/// capacity the model does not have. A missing unit is taken as tokens, which is what every
/// listing Typo reads means by a bare number.
fn tokens(measure: &Value) -> Option<u64> {
    (measure["unit"].is_null() || measure["unit"] == "token" || measure["unit"] == "tokens")
        .then(|| crate::model_config::whole(&measure["value"]))
        .flatten()
}

fn sanitize_model_id(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 || raw.chars().any(char::is_control) {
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
                        context_window: crate::model_config::whole(&item["context_window"]),
                        max_tokens: crate::model_config::whole(&item["max_output_tokens"]),
                        cost: None,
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
                        context_window: crate::model_config::whole(&item["context_window"]),
                        max_tokens: crate::model_config::whole(&item["max_tokens"]),
                        cost: None,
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
                        context_window: crate::model_config::whole(&item["context_length"]),
                        max_tokens: crate::model_config::whole(&item["top_provider"]["max_completion_tokens"]),
                        cost: openrouter_cost(&item["pricing"]),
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
                        context_window: crate::model_config::whole(&item["inputTokenLimit"]),
                        max_tokens: crate::model_config::whole(&item["outputTokenLimit"]),
                        cost: None,
                    });
                }
            }
        }
        _ => {
            // Compatible servers use more than OpenAI's own model ID prefixes.
            let rows = [&parsed["data"], &parsed["models"], &parsed]
                .into_iter()
                .find(|v| v.is_array())
                .ok_or("Missing model list")?;
            for item in rows.members() {
                let Some(id) = item["id"]
                    .as_str()
                    .or_else(|| item["model"].as_str())
                    .or_else(|| item["name"].as_str())
                    .or_else(|| item.as_str())
                    .and_then(sanitize_model_id)
                else {
                    continue;
                };
                // Marketplaces list image, video and music models too; those cannot chat.
                let output = &item["architecture"]["output_modalities"];
                if output.is_array() && !output.is_empty() && !output.contains("text") {
                    continue;
                }
                if !seen.insert(id.to_owned()) {
                    continue;
                }
                out.push(DiscoveredModel {
                    id: id.to_owned(),
                    name: item["display_name"]
                        .as_str()
                        .or_else(|| item["displayName"].as_str())
                        .or_else(|| item["name"].as_str())
                        .and_then(sanitize_model_id)
                        .map(str::to_owned),
                    // A zero is not a limit, and must not stop a later spelling from being read.
                    context_window: crate::model_config::whole(&item["context_window"])
                        .filter(|&n| n > 0)
                        .or_else(|| crate::model_config::whole(&item["context_length"]).filter(|&n| n > 0))
                        .or_else(|| crate::model_config::whole(&item["max_model_len"]).filter(|&n| n > 0))
                        .or_else(|| {
                            modality_limit(&item["input_modalities"], "text", |m| {
                                tokens(&m["supported_inputs"]["max_context_length"])
                            })
                        }),
                    max_tokens: crate::model_config::whole(&item["max_output_tokens"])
                        .filter(|&n| n > 0)
                        .or_else(|| crate::model_config::whole(&item["max_tokens"]).filter(|&n| n > 0))
                        .or_else(|| crate::model_config::whole(&item["top_provider"]["max_completion_tokens"]).filter(|&n| n > 0))
                        .or_else(|| {
                            // Only what the model can write. The largest value the `max_tokens`
                            // field accepts is a different number, and asking for that much
                            // gets the request refused when the model writes less.
                            modality_limit(&item["output_modalities"], "text", |m| tokens(&m["max_length"]))
                        }),
                    cost: None,
                });
            }
        }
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
                || lower.contains("claude-5")
                || lower.contains("claude-sonnet-4")
                || lower.contains("claude-opus-4")
                || lower.contains("claude-haiku-4")
                || lower.contains("claude-sonnet-5")
                || lower.contains("claude-opus-5")
                || lower.contains("claude-haiku-5")
                || lower.contains("claude-fable")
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
            if let Some(cost) = item.cost.clone()
                && existing["cost"]["input"].as_f64().unwrap_or(0.0) == 0.0
                && existing["cost"]["output"].as_f64().unwrap_or(0.0) == 0.0
            {
                existing["cost"] = cost;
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
                contextWindow: item.context_window.filter(|n| *n > 0).unwrap_or(128_000),
                maxTokens: item.max_tokens.filter(|n| *n > 0).unwrap_or(16_384),
                cost: item.cost.clone().unwrap_or_else(|| object! {input: 0, output: 0, cacheRead: 0, cacheWrite: 0})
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

pub(crate) fn fetch_endpoint(
    url: &str,
    headers: &[String],
    cancel: &Cancellation,
) -> Result<(u16, String), Error> {
    request_endpoint(url, headers, None, cancel)
}

/// GET `url`, or POST `body` to it.
fn request_endpoint(
    url: &str,
    headers: &[String],
    body: Option<&str>,
    cancel: &Cancellation,
) -> Result<(u16, String), Error> {
    if cancel.aborted() {
        return Err("Request was aborted".into());
    }
    if headers.iter().any(|h| crate::connection::is_claude_subscription_token(h)) {
        return Err(crate::connection::CLAUDE_SUBSCRIPTION_HELP.into());
    }
    let mut child = std::process::Command::new("curl")
        .args([
            "-q",
            "-sS",
            "--globoff",
            "--proto",
            "=http,https",
            "--max-filesize",
            "8388608",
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
        if let Some(body) = body {
            config.push_str(&format!("data = {}\n", json::stringify(body)));
        }
        if let Err(error) = stdin.write_all(config.as_bytes()) {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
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

/// A proxy might echo Authorization. Never expose raw network errors or bodies in the UI.
#[cfg(any(unix, windows))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DiscoveryError {
    Http(u16),
    Unreachable,
    Invalid,
    /// A site answered with a page for people, so this is probably not an API address.
    WebPage,
    Empty,
}

/// Whether the chat address turns this key away. The request is empty, so a good key gets
/// "bad request" and nothing is generated or charged. Many model lists are public or
/// missing, and then only this tells a wrong key from a right one.
#[cfg(any(unix, windows))]
fn chat_rejects_key(base: &str, api: &str, key: &str, cancel: &Cancellation) -> bool {
    let (path, header) = match api {
        "anthropic-messages" => ("/v1/messages", "x-api-key: "),
        "openai-completions" => ("/chat/completions", "Authorization: Bearer "),
        "openai-responses" => ("/responses", "Authorization: Bearer "),
        _ => return false,
    };
    let headers = [
        "Content-Type: application/json".to_owned(),
        "anthropic-version: 2023-06-01".to_owned(),
        format!("{header}{key}"),
    ];
    request_endpoint(&super::join_endpoint(base, path), &headers, Some("{}"), cancel)
        .is_ok_and(|(status, _)| status == 401)
}

/// Query exactly the endpoint the user confirmed, before replacing any credential.
#[cfg(any(unix, windows))]
pub(crate) fn discover_endpoint(
    provider: &str,
    base: &str,
    api: &str,
    key: &str,
    cancel: &Cancellation,
) -> Result<Vec<DiscoveredModel>, DiscoveryError> {
    use DiscoveryError::*;
    let listing = list_endpoint(provider, base, api, key, cancel);
    let settled = matches!(listing, Err(Http(401 | 403) | Unreachable));
    if !key.is_empty()
        && !settled
        && !key.chars().any(char::is_control)
        && chat_rejects_key(base.trim_end_matches('/'), api, key, cancel)
    {
        return Err(Http(401));
    }
    listing
}

/// Whether server text repeats the API key, which must not be saved or shown.
/// A short word such as `llama` is a placeholder key that real model names contain.
fn echoes_key(text: &str, key: &str) -> bool {
    !key.is_empty() && (text == key || key.len() >= 12 && text.contains(key))
}

#[cfg(any(unix, windows))]
fn list_endpoint(
    provider: &str,
    base: &str,
    api: &str,
    key: &str,
    cancel: &Cancellation,
) -> Result<Vec<DiscoveredModel>, DiscoveryError> {
    use DiscoveryError::*;
    let base = base.trim_end_matches('/');
    let mut headers = vec![String::from("Accept: application/json")];
    let (path, header, parser) = match api {
        "anthropic-messages" => {
            headers.push("anthropic-version: 2023-06-01".into());
            ("/v1/models?limit=100", "x-api-key: ", "anthropic")
        }
        "google-generative-ai" => ("/models?pageSize=200", "x-goog-api-key: ", "google"),
        "openai-completions" | "openai-responses" => {
            let parser = match (provider, base) {
                ("openai", "https://api.openai.com/v1") => "openai",
                ("openrouter", "https://openrouter.ai/api/v1") => "openrouter",
                _ => "compatible",
            };
            ("/models", "Authorization: Bearer ", parser)
        }
        _ => return Err(Invalid),
    };
    if !key.is_empty() {
        if key.chars().any(char::is_control) {
            return Err(Invalid);
        }
        headers.push(format!("{header}{key}"));
    }
    let first = url::Url::parse(&super::join_endpoint(base, path)).map_err(|_| Invalid)?;
    if !matches!(first.scheme(), "http" | "https")
        || first.host().is_none()
        || first.password().is_some()
        || !first.username().is_empty()
        || base.contains(['?', '#', '\\'])
    {
        return Err(Invalid);
    }
    let known = chat_group(parser)
        .map(|g| g.summaries.iter().map(|s| s.0).collect())
        .unwrap_or_default();
    let mut url = first.clone();
    let mut models = BTreeMap::new();
    let mut cursors = HashSet::new();
    loop {
        let (status, body) =
            fetch_endpoint(url.as_str(), &headers, cancel).map_err(|_| Unreachable)?;
        let start = body.trim_start().get(..14).unwrap_or_default().to_ascii_lowercase();
        if matches!(status, 200..=399 | 404 | 405) && (start.starts_with("<!doctype html") || start.starts_with("<html")) {
            return Err(WebPage);
        }
        if !(200..300).contains(&status) {
            return Err(Http(status));
        }
        let page = parse_provider_models(parser, &body, &known).map_err(|_| Invalid)?;
        for mut model in page {
            if echoes_key(&model.id, key) {
                continue;
            }
            model.name = model.name.filter(|name| {
                sanitize_model_id(name).is_some() && !echoes_key(name, key)
            });
            models.entry(model.id.clone()).or_insert(model);
        }
        if models.len() > 10_000 {
            return Err(Invalid);
        }
        if !matches!(parser, "anthropic" | "google") {
            break;
        }
        let data = json::parse(&body).map_err(|_| Invalid)?;
        let (param, value) = match parser {
            "anthropic" if data["has_more"] == true => ("after_id", data["last_id"].as_str()),
            "google" => ("pageToken", data["nextPageToken"].as_str()),
            _ => break,
        };
        let Some(value) = value.filter(|s| !s.is_empty()) else {
            break;
        };
        // Never follow a server-provided URL with the user's key.
        if value.len() > 2048 || cursors.len() >= 50 || !cursors.insert(value.to_owned()) {
            return Err(Invalid);
        }
        url = first.clone();
        url.query_pairs_mut().append_pair(param, value);
    }
    if models.is_empty() {
        return Err(Empty);
    }
    Ok(models.into_values().collect())
}

fn discovery_override(cfg: &Value, is_oauth: bool) -> Option<&str> {
    // An OAuth grant is for the issuer's service. A user's proxy URL can
    // only be used with the API key configured for that provider.
    if is_oauth {
        return None;
    }
    cfg["baseUrl"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim_end_matches('/'))
}

/// Where one credential's model list may be requested from.
fn discovery_base<'a>(cfg: &'a Value, credential: &Value, is_oauth: bool) -> Option<&'a str> {
    // A key saved by `/connect` is for the provider's own service, whatever
    // `models.json` points at.
    if credential["freepiByo"] == true {
        return None;
    }
    discovery_override(cfg, is_oauth)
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
    extension_owned: bool,
    cancel: &Cancellation,
) -> Result<Option<usize>, Error> {
    if cancel.aborted() {
        return Ok(None);
    }
    let Some((token, is_oauth)) = token_from_credential(credential) else {
        return Ok(None);
    };
    if !discovery_allowed(provider, extension_owned) {
        return Ok(None);
    }
    let custom_base = discovery_base(provider_cfg, credential, is_oauth);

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
                super::join_endpoint(base, "/v1/models?limit=100"),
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
    /// Field names and values taken from a live Particle AI listing (`schema_version` 2.4),
    /// which states both limits inside the modality entries. Before this was read, a model
    /// advertising 1,048,576 tokens of context and the same again of output was treated as
    /// unknown and handed a guess of 16,384.
    #[test]
    fn limits_stated_inside_the_modality_entries_are_read() {
        let listed = super::parse_provider_models(
            "particle",
            r#"{"object":"list","data":[{"schema_version":"2.4","id":"z-ai/glm-5.3-flash",
               "input_modalities":[{"type":"text","supported_inputs":{"max_context_length":{"value":1048576,"unit":"token"}}},
                                   {"type":"image","supported_inputs":{"sources":{"type":"enum","values":["url"]}}}],
               "output_modalities":[{"type":"text","max_length":{"value":1048576,"unit":"token"},
                 "supported_parameters":{"max_tokens":{"type":"integer","min":1,"max":1048576,"unit":"token"}}}]}]}"#,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(
            (listed[0].context_window, listed[0].max_tokens),
            (Some(1_048_576), Some(1_048_576))
        );
    }

    /// The largest value the `max_tokens` field accepts says what the endpoint will take, not
    /// what the model will write. Asking for the former gets the request refused when the model
    /// writes less, so it is not read as a ceiling.
    #[test]
    fn the_largest_accepted_request_is_not_taken_for_the_models_own_ceiling() {
        let listed = super::parse_provider_models(
            "particle",
            r#"{"data":[{"id":"a/b","output_modalities":[{"type":"text",
               "supported_parameters":{"max_tokens":{"type":"integer","min":1,"max":32768}}}]}]}"#,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(listed[0].max_tokens, None);
    }

    /// A length counted in characters is not a token count.
    #[test]
    fn a_limit_measured_in_anything_but_tokens_is_left_alone() {
        let listed = super::parse_provider_models(
            "particle",
            r#"{"data":[{"id":"a/b","output_modalities":[{"type":"text","max_length":{"value":1048576,"unit":"character"}}],
               "input_modalities":[{"type":"text","supported_inputs":{"max_context_length":{"value":9000,"unit":"byte"}}}]}]}"#,
            &Default::default(),
        )
        .unwrap();
        assert_eq!((listed[0].context_window, listed[0].max_tokens), (None, None));
    }

    /// A zero in one spelling must not hide a real limit in another.
    #[test]
    fn a_zero_does_not_block_a_later_spelling() {
        let listed = super::parse_provider_models(
            "particle",
            r#"{"data":[{"id":"a/b","context_window":0,"max_output_tokens":0,
               "input_modalities":[{"type":"text","supported_inputs":{"max_context_length":{"value":262144,"unit":"token"}}}],
               "output_modalities":[{"type":"image"},{"type":"text","max_length":{"value":65536,"unit":"token"}}]}]}"#,
            &Default::default(),
        )
        .unwrap();
        assert_eq!((listed[0].context_window, listed[0].max_tokens), (Some(262_144), Some(65_536)));
    }

    /// An image-only output entry says nothing about how much text a model may write.
    #[test]
    fn a_non_text_modality_does_not_supply_a_text_limit() {
        let listed = super::parse_provider_models(
            "particle",
            r#"{"data":[{"id":"a/b","output_modalities":[{"type":"image","max_length":{"value":4096}}]}]}"#,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(listed[0].max_tokens, None);
    }

    #[test]
    fn a_model_list_may_write_its_limits_as_floats() {
        let listed = super::parse_provider_models(
            "openrouter",
            r#"{"data":[{"id":"x/y","context_length":1048576.0,"top_provider":{"max_completion_tokens":6.5e4}}]}"#,
            &Default::default(),
        )
        .unwrap();
        assert_eq!((listed[0].context_window, listed[0].max_tokens), (Some(1_048_576), Some(65_000)));
    }

    #[test]
    fn a_short_placeholder_key_does_not_hide_models_that_contain_it() {
        assert!(!super::echoes_key("llama-3-8b", "llama"));
        assert!(super::echoes_key("echo-sk-0123456789abcdef", "sk-0123456789abcdef"));
        assert!(super::echoes_key("sk1", "sk1"));
    }

    #[test]
    fn a_new_model_does_not_borrow_an_unrelated_models_limits() {
        let discovered = [super::DiscoveredModel {
            id: "gpt-unlisted-model".into(),
            name: None,
            context_window: None,
            max_tokens: None,
            cost: None,
        }];
        let merged = super::merge_discovered_models(
            "openai",
            &discovered,
            &json::JsonValue::Null,
            &json::JsonValue::Null,
        );
        assert_eq!(merged[0]["contextWindow"], 128_000);
        assert_eq!(merged[0]["maxTokens"], 16_384);
    }

    use super::*;

    #[test]
    fn account_discovery_requires_native_safe_credential_origin() {
        assert!(discovery_allowed("openai", false));
        assert!(!discovery_allowed("openai", true));
        assert!(!discovery_allowed("not-a-native-provider", false));
    }

    #[test]
    fn a_connected_key_is_only_sent_to_the_providers_own_origin() {
        let cfg = object! {baseUrl:"http://127.0.0.1:40471/v1"};
        let connected = object! {type:"api_key", key:"sk-test", freepiByo:true};
        assert_eq!(discovery_base(&cfg, &connected, false), None);
        let ordinary = object! {type:"api_key", key:"sk-test"};
        assert!(discovery_base(&cfg, &ordinary, false).is_some());
    }

    #[test]
    fn account_tokens_never_follow_a_custom_discovery_override() {
        let cfg = object! {baseUrl:"http://127.0.0.1:40471/v1/"};
        assert_eq!(
            discovery_override(&cfg, false),
            Some("http://127.0.0.1:40471/v1")
        );
        assert_eq!(discovery_override(&cfg, true), None);
    }

    #[test]
    fn endpoint_selection_limits_bundled_models_until_a_newer_account_refresh() {
        let bundled = crate::catalog::provider("fireworks").unwrap();
        let mut ids = bundled.keys();
        let first = ids.next().unwrap().as_str();
        let second = ids.next().unwrap().as_str();
        let cfg = object! {
            typoModelIds: [first],
            typoModelsAt: 20,
            models: [{id:"manual"}]
        };
        let mut cache = object! {fireworks: {accountModels:[second], checkedAt: 10}};
        let allowed = allowed_models("fireworks", &cache, &cfg).unwrap();
        assert!(allowed.contains(first));
        assert!(!allowed.contains(second));
        assert!(allowed.contains("manual"));
        cache["fireworks"]["checkedAt"] = 30.into();
        let newer = allowed_models("fireworks", &cache, &cfg).unwrap();
        assert!(newer.contains(second));
        assert!(!newer.contains(first));
        assert!(newer.contains("manual"));
    }

    #[test]
    fn compatible_catalog_keeps_fireworks_paths_without_repeating_ids() {
        let models = crate::catalog::provider("fireworks").unwrap();
        let id = models
            .keys()
            .find(|id| id.starts_with("accounts/fireworks/"))
            .unwrap();
        let listing = object! {data: [{id: id.as_str()}, {id: id.as_str()}]};
        let result = parse_provider_models("fireworks", &listing.dump(), &HashSet::new()).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, *id);
    }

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
    fn a_compatible_list_leaves_out_models_that_do_not_write_text() {
        let body = r#"{"data":[
            {"id":"chat","architecture":{"output_modalities":["text"]},"top_provider":{"max_completion_tokens":16384}},
            {"id":"both","architecture":{"output_modalities":["image","text"]}},
            {"id":"film","architecture":{"output_modalities":["video"]}},
            {"id":"plain"}
        ]}"#;
        let models = parse_provider_models("surplusintelligence", body, &HashSet::new()).unwrap();
        assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["both", "chat", "plain"]);
        assert_eq!(models[1].max_tokens, Some(16384));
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

    #[test]
    fn openrouter_prices_are_per_million_tokens() {
        let body = r#"{"data":[{"id":"perplexity/sonar","pricing":{"prompt":"0.000001","completion":"0.000001"}},{"id":"auto","pricing":{"prompt":"-1","completion":"-1"}}]}"#;
        let found = super::parse_provider_models("openrouter", body, &Default::default()).unwrap();
        assert_eq!(found[0].cost, None);
        assert_eq!(found[1].cost.as_ref().unwrap()["input"], 1.0);
    }
}
