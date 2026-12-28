//! Bundled chat-completion model metadata, overlaid with agent-directory configuration.
mod account_models;
#[cfg(any(unix, windows))]
pub(crate) use account_models::{DiscoveredModel, DiscoveryError, discover_endpoint, fetch_endpoint};
mod auth_result;
mod availability;
mod prices;
mod remote_cache;
mod remote_http;
#[cfg(test)]
mod upstream_suite_tests;
use crate::{Error, resources};
pub(crate) use auth_result::provider_auth_result;
pub(crate) use availability::available_of_type;
use json::{JsonValue as Value, object};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    sync::OnceLock,
};

#[derive(Clone)]
pub struct ProviderRegistrations {
    pub(crate) llama: bool,
    pub(crate) runtime_key: Option<std::sync::Arc<(String, String)>>,
    entries: std::sync::Arc<std::sync::RwLock<Value>>,
    virtuals: std::sync::Arc<std::sync::RwLock<Value>>,
    config_error: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    pub(crate) revision: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub host: std::sync::Weak<crate::extensions::Host>,
}

impl Default for ProviderRegistrations {
    fn default() -> Self {
        Self {
            llama: true,
            runtime_key: None,
            entries: std::sync::Arc::new(std::sync::RwLock::new(Value::new_object())),
            virtuals: std::sync::Arc::new(std::sync::RwLock::new(Value::new_object())),
            config_error: Default::default(),
            revision: Default::default(),
            host: Default::default(),
        }
    }
}
impl ProviderRegistrations {
    pub(crate) fn has_config_error(&self) -> bool {
        self.config_error.lock().unwrap().is_some()
    }

    pub(crate) fn custom_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .entries
            .read()
            .unwrap()
            .entries()
            .map(|(k, _)| k.to_owned())
            .collect();
        if let Ok(dir) = crate::resources::agent_dir()
            && let Ok(cfg) = crate::resources::config(&dir, "models.json")
        {
            for (k, _) in cfg["providers"].entries() {
                if !names.iter().any(|n| n == k) {
                    names.push(k.to_owned());
                }
            }
        }
        names
    }

    /// Models in models.json that can never be listed because their `api` is not one Typo speaks.
    /// An extension may bring a provider with an api of its own; those are left out.
    pub(crate) fn unknown_apis(&self, config: &Value) -> Vec<String> {
        let mut notes = Vec::new();
        let registered = self.entries.read().unwrap();
        for (id, provider) in config["providers"].entries().filter(|(id, _)| !registered.has_key(id)) {
            let unknown = provider["models"]
                .members()
                .filter(|model| model["type"].as_str().unwrap_or("chat") == "chat")
                .filter_map(|model| model["api"].as_str().or_else(|| provider["api"].as_str()))
                .find(|api| !supported_api(api) && *api != "pi-virtual");
            if let Some(api) = unknown {
                notes.push(format!(
                    "models.json: Typo does not know the api \"{api}\" of provider \"{id}\", so the models that use it are hidden. Most servers use \"openai-completions\"; others are \"openai-responses\", \"anthropic-messages\" and \"google-generative-ai\"."
                ));
            }
        }
        notes
    }

    pub(crate) fn api_key(&self, provider: &str) -> Option<&str> {
        self.runtime_key
            .as_deref()
            .filter(|(id, _)| id == provider)
            .map(|(_, key)| key.as_str())
    }

    pub(crate) fn disk_config(&self, directory: &std::path::Path) -> Value {
        let result = resources::config(directory, "models.json");
        *self.config_error.lock().unwrap() = result.as_ref().err().map(ToString::to_string);
        result.unwrap_or_else(|_| Value::new_object())
    }

    pub(crate) fn describe_provider(
        &self,
        dir: &std::path::Path,
        provider: &str,
    ) -> Result<(Value, bool), Error> {
        // Metadata collection only needs configuration, so it must not call modifyModels hooks.
        let mut cfg = self.disk_config(dir)["providers"][provider].clone();
        let registrations = self.entries.read().unwrap();
        let registered = registrations.has_key(provider);
        if registered {
            overlay(&mut cfg, &registrations[provider]);
        }
        Ok((cfg, registered))
    }
    pub(crate) fn supports_subscription(&self, provider: &str) -> bool {
        let registrations = self.entries.read().unwrap();
        let oauth = &registrations[provider]["oauth"];
        if oauth.is_object() {
            oauth["isSubscription"] == true
        } else {
            matches!(
                provider,
                "openai" | "openai-codex" | "xai" | "github-copilot" | "meta" | "kimi-coding"
            )
        }
    }

    pub fn has_extension_oauth(&self, provider: &str) -> bool {
        self.entries.read().unwrap()[provider]["oauth"].is_object()
    }
    pub fn matches(&self, name: &str, config: &Value) -> bool {
        self.entries.read().unwrap()[name] == *config
    }
    pub(crate) fn replace_virtual_models(&self, models: Value) {
        *self.virtuals.write().unwrap() = models;
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }
    pub(crate) fn has_virtual_models(&self) -> bool {
        !self.virtuals.read().unwrap().is_empty()
    }
    pub(crate) fn virtual_model(&self, provider: &str, id: &str) -> Option<Value> {
        let virtuals = self.virtuals.read().unwrap();
        let model = &virtuals[provider][id];
        model.is_object().then(|| model.clone())
    }

    pub fn replace(&self, registrations: Value) {
        *self.entries.write().unwrap() = registrations;
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn register_provider(&self, id: &str, config: Value) {
        self.entries.write().unwrap()[id] = config;
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }
    pub fn config(&self, dir: &std::path::Path) -> Result<(Value, Value), Error> {
        let mut config = self.disk_config(dir);
        for (_, provider) in config["providers"].entries_mut() {
            for model in provider["models"].members_mut() {
                if model["type"] == "chat" {
                    model.remove("type");
                }
            }
        }
        let cache = cached_catalogs(dir);
        remote_cache::restore(&cache, &mut config);
        crate::radius_catalog::restore(dir, &cache, &mut config)?;
        crate::freepi::catalog::restore(dir, &cache, &mut config)?;
        crate::timp::restore(dir, &cache, &mut config)?;
        crate::claude_code::restore(dir, &mut config);
        let registrations = self.entries.read().unwrap().clone();
        if self.llama && !registrations.has_key(crate::llama::ID) {
            crate::llama::restore(dir, &cache, &mut config)?;
        }
        for (name, extension) in registrations.entries() {
            let resolved = extension["models"]
                .is_array()
                .then(|| {
                    resolve_provider_models(name, &extension["models"], extension, &config, self)
                })
                .and_then(Result::ok);
            let cfg = &mut config["providers"][name];
            overlay(cfg, extension);
            if let Some(resolved) = resolved {
                cfg["models"] = resolved;
            } else if !extension["models"].is_array()
                && let Some(base_url) = extension["baseUrl"].as_str()
            {
                for model in cfg["models"].members_mut() {
                    model["baseUrl"] = base_url.into();
                }
            }
            if extension["oauth"]["modifyModels"] == true {
                let auth = resources::auth_config(dir)?;
                if auth[name]["type"] != "oauth" {
                    continue;
                }
                let overrides = cfg.remove("modelOverrides");
                let mut chat = BTreeMap::new();
                if !extension["models"].is_array()
                    && let Some(native) = baseline(name, cfg)
                {
                    for id in native.keys() {
                        chat.insert(id.as_str(), resolve(name, id, cfg));
                    }
                }
                let mut others = Vec::new();
                for def in cfg["models"].members() {
                    if let Some(id) = def["id"].as_str()
                        && def["type"].as_str().unwrap_or("chat") == "chat"
                    {
                        chat.insert(id, resolve(name, id, cfg));
                    } else {
                        others.push(def.clone());
                    }
                }
                let mut models = self
                    .host
                    .upgrade()
                    .ok_or("OAuth extension host exited")?
                    .oauth_models(name, chat.into_values().collect(), &auth[name])?;
                models.extend(others);
                cfg["models"] = models.into();
                cfg["modelOverrides"] = overrides;
            }
        }
        Ok((config, registrations))
    }
}

fn cached_catalogs(dir: &std::path::Path) -> Value {
    // A damaged cache does not make bundled models unusable. Refresh and
    // publication still read and validate the store before writing it.
    resources::config(dir, "models-store.json").unwrap_or(Value::Null)
}
type ProviderModels = BTreeMap<String, Value>;
struct Group {
    kind: &'static str,
    provider: &'static str,
    source: &'static str,
    public: bool,
    decoded: OnceLock<ProviderModels>,
    // An unrestricted selector needs only these strings for an unconfigured provider.
    summaries: &'static [(&'static str, &'static str, &'static str)],
}
include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

impl Group {
    fn models(&'static self) -> &'static ProviderModels {
        self.decoded.get_or_init(|| {
            self.source
                .lines()
                .map(|line| {
                    let model = json::parse(line).expect("valid bundled model");
                    (model["id"].to_string(), model)
                })
                .collect()
        })
    }
}
fn chat_group(name: &str) -> Option<&'static Group> {
    CHAT.binary_search_by_key(&name, |group| group.provider)
        .ok()
        .map(|i| &CHAT[i])
}
pub fn provider(name: &str) -> Option<&'static ProviderModels> {
    chat_group(name).map(Group::models)
}
fn baseline_group(id: &str, cfg: &Value) -> Option<&'static Group> {
    if let Some(gateway) = crate::radius_catalog::gateway(id, cfg) {
        return matches!(gateway, "https://radius.pi.dev" | "radius.pi.dev")
            .then(|| chat_group("radius"))
            .flatten();
    }
    chat_group(id)
}
fn baseline(id: &str, cfg: &Value) -> Option<&'static ProviderModels> {
    baseline_group(id, cfg).map(Group::models)
}
pub(crate) fn login_help() -> String {
    crate::package_docs::login_help()
}

pub(crate) fn missing_api_key(provider: &str) -> String {
    if provider == "anthropic"
        && (["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "ANTHROPIC_AUTH_TOKEN"].iter().any(|name| {
            env::var(name).is_ok_and(|value| crate::connection::is_claude_subscription_token(&value))
        }) || resources::agent_dir()
            .and_then(|dir| resources::auth_config(&dir))
            .is_ok_and(|auth| crate::connection::is_retired_claude_login(&auth["anthropic"])))
    {
        return format!("No API key found for anthropic. {}", crate::connection::CLAUDE_SUBSCRIPTION_HELP);
    }
    let provider = if provider == "unknown" {
        "the selected model"
    } else {
        provider
    };
    format!("No API key found for {provider}.\n\n{}", login_help())
}

pub fn env_name(provider_id: &str) -> Option<String> {
    if chat_group(provider_id).is_none()
        && !matches!(
            provider_id,
            "github-copilot" | "radius" | "typesafe" | "free-pi" | "free-pi-defense" | "free-pi-private" | "timp"
        )
    {
        return None;
    }
    Some(match provider_id {
        "free-pi" | "free-pi-defense" | "free-pi-private" => "FREEPI_API_KEY".into(),
        "github-copilot" => "COPILOT_GITHUB_TOKEN".into(),
        "amazon-bedrock" => "AWS_BEARER_TOKEN_BEDROCK".into(),
        "azure-openai-responses" => "AZURE_OPENAI_API_KEY".into(),
        "opencode-go" => "OPENCODE_API_KEY".into(),
        "vercel-ai-gateway" => "AI_GATEWAY_API_KEY".into(),
        "kimi-coding" => "KIMI_API_KEY".into(),
        "qwen-token-plan-individual" => "QWEN_TOKEN_PLAN_API_KEY".into(),
        "cloudflare-workers-ai" | "cloudflare-ai-gateway" => "CLOUDFLARE_API_KEY".into(),
        "google" => "GEMINI_API_KEY".into(),
        "google-vertex" => "GOOGLE_CLOUD_API_KEY".into(),
        "huggingface" => "HF_TOKEN".into(),
        "moonshotai" | "moonshotai-cn" => "MOONSHOT_API_KEY".into(),
        p => format!("{}_API_KEY", p.replace('-', "_").to_ascii_uppercase()),
    })
}
fn overlay(target: &mut Value, source: &Value) {
    for (k, v) in source.entries() {
        if v.is_object() && target[k].is_object() {
            overlay(&mut target[k], v)
        } else {
            target[k] = v.clone()
        }
    }
}
fn apply_model_override(model: &mut Value, config: &Value) {
    for field in [
        "name",
        "reasoning",
        "thinkingLevelMap",
        "input",
        "inputLimits",
        "cost",
        "promptCache",
        "contextWindow",
        "maxTokens",
        "samplingParams",
        "compat",
    ] {
        let value = &config[field];
        if value.is_object() && model[field].is_object() {
            overlay(&mut model[field], value);
        } else if !value.is_null() {
            model[field] = value.clone();
        }
    }
}

// Priority order from Pi 1.0's defaultModelPerProvider.
pub(crate) const DEFAULT_MODELS: &[(&str, &str)] = &[
    ("free-pi", crate::freepi::DEFAULT_MODEL_ID),
    ("amazon-bedrock", "us.anthropic.claude-opus-4-6-v1"),
    ("ant-ling", "Ring-2.6-1T"),
    ("anthropic", "claude-opus-4-8"),
    ("openai", "gpt-5.5"),
    ("azure-openai-responses", "gpt-5.4"),
    ("openai-codex", "gpt-6.1-sol"),
    ("radius", "balanced"),
    ("nvidia", "nvidia/nemotron-3-super-120b-a12b"),
    ("deepseek", "deepseek-v4-pro"),
    ("google", "gemini-3.1-pro-preview"),
    ("google-vertex", "gemini-3.1-pro-preview"),
    ("github-copilot", "gpt-5.4"),
    ("openrouter", "moonshotai/kimi-k2.6"),
    ("vercel-ai-gateway", "zai/glm-5.1"),
    ("xai", "grok-4.7"),
    ("groq", "openai/gpt-oss-120b"),
    ("cerebras", "gpt-oss-120b"),
    ("zai", "glm-5.3"),
    ("zai-coding-cn", "glm-5.3"),
    ("mistral", "devstral-medium-latest"),
    ("minimax", "MiniMax-M2.7"),
    ("minimax-cn", "MiniMax-M2.7"),
    ("moonshotai", "kimi-k2.6"),
    ("moonshotai-cn", "kimi-k2.6"),
    ("huggingface", "moonshotai/Kimi-K2.6"),
    ("fireworks", "accounts/fireworks/models/kimi-k3"),
    ("together", "moonshotai/Kimi-K3"),
    ("baseten", "zai-org/GLM-5.2"),
    ("opencode", "kimi-k2.6"),
    ("opencode-go", "kimi-k3"),
    ("kimi-coding", "kimi-for-coding"),
    ("meta", "muse-spark-1.3"),
    ("cloudflare-workers-ai", "@cf/moonshotai/kimi-k2.6"),
    (
        "cloudflare-ai-gateway",
        "workers-ai/@cf/moonshotai/kimi-k2.6",
    ),
    ("qwen-token-plan", "qwen3.7-max"),
    ("qwen-token-plan-cn", "qwen3.7-max"),
    ("qwen-token-plan-individual", "qwen3.8-max"),
    ("xiaomi", "mimo-v2.5-pro"),
    ("xiaomi-token-plan-cn", "mimo-v2.5-pro"),
    ("xiaomi-token-plan-ams", "mimo-v2.5-pro"),
    ("xiaomi-token-plan-sgp", "mimo-v2.5-pro"),
    ("timp", crate::timp::DEFAULT_MODEL),
];

pub(crate) fn default_model(provider: &str) -> Option<&'static str> {
    DEFAULT_MODELS
        .iter()
        .find(|(p, _)| *p == provider)
        .map(|(_, id)| *id)
}

/// A saved personal account wins even with Free Mode enabled. A positive
/// choice without a saved account means FreePi only, never a paid fallback.
/// Before onboarding, preserve the usual configured-provider discovery.
pub(crate) fn startup_mode(provider: Option<&str>, preference: Option<bool>) -> Option<bool> {
    match (provider, preference) {
        (_, Some(false)) => Some(false),
        (Some(provider), _) => Some(crate::freepi::is_freepi_provider(provider)),
        (None, choice) => choice,
    }
}

pub(crate) fn automatic_model(
    mut models: Vec<Value>,
    provider: Option<&str>,
    id: Option<&str>,
    preference: Option<bool>,
) -> Option<(String, String)> {
    if let Some(free) = startup_mode(provider, preference) {
        models.retain(|m| m["provider"].as_str().is_some_and(crate::freepi::is_freepi_provider) == free);
    }
    startup_default(&models, provider, id)
}

pub(crate) fn restored_model(
    mut models: Vec<Value>,
    provider: &str,
    id: &str,
) -> Option<(String, String)> {
    let is_free = crate::freepi::is_freepi_provider(provider);
    models.retain(|m| {
        m["provider"]
            .as_str()
            .is_some_and(crate::freepi::is_freepi_provider)
            == is_free
    });
    startup_default(&models, Some(provider), Some(id))
}

pub fn startup_default(
    models: &[Value],
    provider: Option<&str>,
    id: Option<&str>,
) -> Option<(String, String)> {
    // A missing private model must never turn a saved conversation into
    // plaintext on a default provider, even with a cold or stale catalog.
    if provider == Some(crate::freepi::PRIVATE_PROVIDER_ID) {
        return models.iter().find(|m| m["provider"] == crate::freepi::PRIVATE_PROVIDER_ID
            && id.is_none_or(|id| m["id"] == id))
            .map(|m| (crate::freepi::PRIVATE_PROVIDER_ID.into(), m["id"].to_string()));
    }
    let find = |(provider, id): (&str, &str)| {
        models
            .iter()
            .find(|m| m["provider"] == provider && m["id"] == id)
    };
    // The user's Claude Code starts only when they chose it by name, never in place of another.
    let automatic = || models.iter().find(|m| m["provider"] != crate::claude_code::PROVIDER);
    let selected = provider.zip(id)
        .and_then(|(p, id)| find((p, id)).or_else(|| {
            if p != crate::freepi::PROVIDER_ID { return None; }
            find((p, crate::freepi::catalog::alias_target(id)?))
        }))
        .or_else(|| {
            DEFAULT_MODELS.iter().copied().find_map(|(provider, id)| {
                // A FreePi user whose cached catalog lacks the built-in
                // default still starts on FreePi, not on an env-key provider.
                find((provider, id)).or_else(|| {
                    (provider == crate::freepi::PROVIDER_ID)
                        .then(|| models.iter().find(|m| m["provider"] == provider))
                        .flatten()
                })
            })
        })
        .or_else(automatic)?;
    Some((selected["provider"].to_string(), selected["id"].to_string()))
}
/// Append a request path to a provider address. Addresses are often saved with the version
/// or the whole route already on them, which must not be repeated.
pub(crate) fn join_endpoint(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
    let route = path.split('?').next().unwrap_or(path);
    let base = base.strip_suffix(route).unwrap_or(base);
    let base = if route.starts_with("/v1/") { base.strip_suffix("/v1").unwrap_or(base) } else { base };
    format!("{base}{path}")
}

/// A single model list can serve more than one protocol. A discovery
/// endpoint ending in /v1 must not duplicate the version in /v1/messages.
fn set_provider_base(model: &mut Value, config: &Value) {
    if let Some(url) = config["baseUrl"].as_str() {
        // A native Messages URL omits /v1. Keep a bundled chat route's
        // version only when its origin and entire path otherwise agree.
        if config["typoSetup"] == true
            && config["api"] == "anthropic-messages"
            && model["api"] == "openai-completions"
            && model["baseUrl"].as_str().and_then(|s| s.strip_suffix("/v1"))
                == Some(url.trim_end_matches('/'))
        {
            return;
        }
        let base = if config["typoSetup"] == true && model["api"] == "anthropic-messages" {
            url.trim_end_matches('/').strip_suffix("/v1").unwrap_or(url)
        } else {
            url
        };
        model["baseUrl"] = base.into();
    }
}

pub fn resolve(provider_id: &str, id: &str, config: &Value) -> Value {
    let base = baseline(provider_id, config);
    let registered = |id: &str| base.is_some_and(|models| models.contains_key(id))
        || config["models"].members().any(|model| {
            model["id"] == id && model["type"].as_str().unwrap_or("chat") == "chat"
        });
    let id = if provider_id == crate::freepi::PROVIDER_ID && !registered(id) {
        crate::freepi::catalog::alias_target(id).filter(|target| registered(target)).unwrap_or(id)
    } else {
        id
    };
    if !registered(id) {
        let template = default_model(provider_id)
            .filter(|preferred| {
                base.is_some_and(|models| models.contains_key(*preferred))
                    || config["models"].members().any(|m| {
                        m["id"] == *preferred && m["type"].as_str().unwrap_or("chat") == "chat"
                    })
            })
            .or_else(|| base?.keys().next().map(String::as_str))
            .or_else(|| {
                config["models"]
                    .members()
                    .filter(|m| m["type"].as_str().unwrap_or("chat") == "chat")
                    .find_map(|m| m["id"].as_str())
            });
        if let Some(template) = template {
            let mut m = resolve(provider_id, template, config);
            m["name"] = id.into();
            m["id"] = id.into();
            apply_model_override(&mut m, &config["modelOverrides"][id]);
            // The figure came from another model and says nothing about this one, so it is not a
            // guess this model earned and must never be raised on its behalf. That holds whether
            // the template's own limit was invented or the override just stated one here.
            m.remove("maxTokensGuessed");
            return m;
        }
    }
    let builtin = base.and_then(|models| models.get(id));
    let definition = config["models"]
        .members()
        .rfind(|e| e["id"] == id && e["type"].as_str().unwrap_or("chat") == "chat");
    let mut m = if definition.is_none()
        && let Some(model) = builtin
    {
        model.clone()
    } else {
        let requested_api = definition
            .and_then(|model| model["api"].as_str())
            .or(config["api"].as_str());
        let defaults = builtin.or_else(|| {
            let models = base?;
            requested_api
                .and_then(|api| models.values().find(|m| m["api"] == api))
                .or_else(|| models.values().find(|m| m["api"] == "openai-completions"))
                .or_else(|| models.values().next())
        });
        let api = requested_api
            .or_else(|| defaults?["api"].as_str())
            .unwrap_or(
                if crate::radius_catalog::gateway(provider_id, config).is_some() {
                    "pi-messages"
                } else {
                    "openai-completions"
                },
            );
        let mut model = object! {name:id,api:api,reasoning:false,input:vec!["text"],cost:object!{input:0,output:0,cacheRead:0,cacheWrite:0},contextWindow:128000,maxTokens:16384,maxTokensGuessed:true};
        if let Some(url) = defaults.and_then(|m| m["baseUrl"].as_str()) {
            model["baseUrl"] = url.into();
        }
        model
    };
    set_provider_base(&mut m, config);
    if config["compat"].is_object() {
        overlay(&mut m["compat"], &config["compat"]);
    }
    // The invented figure stops being a guess the moment another source states the limit: the
    // model's own definition or a `modelOverrides` entry. Both are merged over the synthesised
    // base below, which would otherwise leave the mark on a limit the user chose.
    // A definition that marks its own figure as invented is passing on a guess, not stating a
    // limit: the inherited custom provider carries both the figure and the mark.
    let stated = (definition.is_some_and(|entry| entry.has_key("maxTokens"))
        && !definition.is_some_and(|entry| entry["maxTokensGuessed"] == true))
        || config["modelOverrides"][id].has_key("maxTokens");
    if let Some(entry) = definition {
        overlay(&mut m, entry);
        m.remove("headers");
    }
    apply_model_override(&mut m, &config["modelOverrides"][id]);
    if stated {
        m.remove("maxTokensGuessed");
    }
    if !m.has_key("api") {
        m["api"] = "openai-completions".into()
    }
    m["provider"] = provider_id.into();
    m["id"] = id.into();
    m
}
pub fn available(extensions: &ProviderRegistrations) -> Result<Vec<Value>, Error> {
    Ok(enumerate(true, extensions)?.0)
}
pub(crate) fn has_credentials(p: &str, cfg: &Value, auth: &Value, execute_commands: bool) -> bool {
    if crate::freepi::is_freepi_provider(p)
        && crate::resources::agent_dir()
            .ok()
            .and_then(|dir| {
                crate::freepi::credentials::load_credential(&dir, &crate::freepi::base_url())
            })
            .is_some()
    {
        return true;
    }
    if p == crate::timp::ID && crate::timp::is_configured() {
        return true;
    }
    // It is only configured while the program is installed; Claude Code signs itself in.
    if p == crate::claude_code::PROVIDER {
        return cfg["api"] == crate::claude_code::PROVIDER;
    }
    if p == crate::llama::ID && cfg["llamaRouter"] == true && !cfg["apiKey"].is_string() {
        return crate::llama::Client::configured(auth)
            .ok()
            .flatten()
            .is_some();
    }
    let ambient = || {
        (if cfg["oauth"] == "radius" {
            Some("RADIUS_API_KEY".into())
        } else {
            env_name(p)
        })
        .and_then(|name| env::var(name).ok().filter(|value| !value.is_empty()))
        .is_some()
    };
    let kind = crate::connection::stored_kind(auth);
    if kind == crate::connection::StoredKind::Unusable {
        return false;
    }
    let has_key = if kind == crate::connection::StoredKind::ApiKey {
        // A key of only spaces is what would be sent, whatever the environment holds.
        let blank = auth["key"].as_str().is_some_and(|s| !s.is_empty() && s.trim().is_empty());
        if blank || auth.has_key("key") && !auth["key"].is_string() {
            false
        } else {
            auth["key"]
                .as_str()
                .filter(|s| !s.is_empty())
                .is_some_and(|s| {
                    if execute_commands {
                        crate::connection::resolve_value(s, &auth["env"], true)
                            .is_ok_and(|value| !value.is_empty())
                    } else {
                        crate::connection::configured(s, &auth["env"])
                    }
                })
                || ambient()
        }
    } else if let Some(spec) = cfg["apiKey"].as_str() {
        crate::connection::configured(spec, &Value::Null)
    } else {
        ambient()
    };
    (has_key
        || kind == crate::connection::StoredKind::OAuth
            && crate::extensions::oauth::supported(p, cfg)
        || ((p == "amazon-bedrock" || cfg["api"] == "bedrock-converse-stream")
            && crate::bedrock::auth::configured(&auth["env"]))
        || (p == "anthropic" && crate::connection::anthropic_bearer(auth).is_some())
        || (p == "google-vertex"
            && crate::vertex_auth::Credentials::discover(&auth["env"]).is_some()))
        && crate::cloudflare::Route::load(p, &auth["env"]).is_ok()
}

fn copilot_models<'a>(
    provider: &str,
    auth: &'a Value,
    skip_filter: bool,
) -> Option<HashSet<&'a str>> {
    if provider != "github-copilot"
        || skip_filter
        || auth["type"] != "oauth"
        || !auth["availableModelIds"].is_array()
    {
        return None;
    }
    auth["availableModelIds"]
        .members()
        .map(Value::as_str)
        .collect()
}

#[derive(Clone, Copy)]
enum Visibility<'a> {
    All,
    Configured,
    Authenticated(&'a crate::provider::Cancellation),
}

pub fn script_models(
    kind: &str,
    provider_id: Option<&str>,
    id: Option<&str>,
    available_only: bool,
    extensions: &ProviderRegistrations,
) -> Result<Vec<Value>, Error> {
    let visibility = if available_only {
        Visibility::Configured
    } else {
        Visibility::All
    };
    script_catalog(kind, provider_id, id, visibility, extensions)
}

pub(crate) fn script_available_of_type(
    kind: &str,
    provider: Option<&str>,
    extensions: &ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
) -> Result<Vec<Value>, Error> {
    if cancel.aborted() {
        return Err("Request was aborted".into());
    }
    script_catalog(
        kind,
        provider,
        None,
        Visibility::Authenticated(cancel),
        extensions,
    )
}

fn script_catalog(
    kind: &str,
    provider_id: Option<&str>,
    id: Option<&str>,
    visibility: Visibility<'_>,
    extensions: &ProviderRegistrations,
) -> Result<Vec<Value>, Error> {
    let dir = resources::agent_dir()?;
    let (configs, registrations) = extensions.config(&dir)?;
    let auth = if !matches!(visibility, Visibility::All)
        || (kind == "chat" && provider_id.is_none_or(|p| p == "github-copilot"))
        || registrations
            .entries()
            .any(|(_, r)| r["oauth"]["modifyModels"] == true)
    {
        resources::usable_auth_config(&dir)?
    } else {
        Value::Null
    };
    let snapshot = RegistryModels {
        configs: &configs,
        registrations: &registrations,
        auth: &auth,
        extensions,
    };
    snapshot.models(kind, provider_id, id, visibility, false)
}

struct RegistryModels<'a> {
    configs: &'a Value,
    registrations: &'a Value,
    auth: &'a Value,
    extensions: &'a ProviderRegistrations,
}
impl RegistryModels<'_> {
    fn models(
        &self,
        kind: &str,
        provider_id: Option<&str>,
        id: Option<&str>,
        visibility: Visibility<'_>,
        use_bundled_blocks: bool,
    ) -> Result<Vec<Value>, Error> {
        let Self {
            configs,
            registrations,
            auth,
            extensions,
        } = *self;
        let extra = || ADDITIONAL.iter().filter(|group| group.kind == kind);
        let virtuals = extensions.virtuals.read().unwrap().clone();
        let providers = match provider_id {
            Some(provider) => vec![provider],
            None => {
                let builtin: std::collections::BTreeSet<_> = CHAT
                    .iter()
                    .chain(ADDITIONAL.iter())
                    .map(|group| group.provider)
                    .collect();
                let mut seen = HashSet::new();
                builtin
                    .into_iter()
                    .chain(configs["providers"].entries().map(|(p, _)| p))
                    .chain(virtuals.entries().map(|(p, _)| p))
                    .filter(|p| seen.insert(*p))
                    .collect()
            }
        };
        let mut models = Vec::new();
        for p in providers {
            let cfg = &configs["providers"][p];
            match visibility {
                Visibility::Configured
                    if !configured_provider(p, cfg, &auth[p], &virtuals[p], extensions) =>
                {
                    continue;
                }
                Visibility::Authenticated(cancel) => {
                    if cancel.aborted() {
                        return Err("Request was aborted".into());
                    }
                    if !availability::provider_auth(
                        p,
                        cfg,
                        &auth[p],
                        &virtuals[p],
                        extensions,
                        cancel,
                    )? {
                        continue;
                    }
                }
                _ => {}
            }
            let allowed = copilot_models(
                p,
                &auth[p],
                kind != "chat"
                    || matches!(visibility, Visibility::All)
                    || extensions.api_key(p).is_some(),
            );
            let registration = &registrations[p];
            let replaces = registration["models"].is_array()
                || registration["oauth"]["modifyModels"] == true
                    && auth[p]["type"] == "oauth"
                    && kind == "chat";
            let native = (!replaces && kind == "chat")
                .then(|| baseline_group(p, cfg))
                .flatten();
            let additional = (!replaces)
                .then(|| extra().find(|group| group.provider == p))
                .flatten();
            if use_bundled_blocks
                && cfg.is_null()
                && allowed.is_none()
                && virtuals[p].is_empty()
                && let Some(group) = native.xor(additional)
                && group.public
            {
                // Node can decode unchanged build-time descriptors directly.
                models.push(object! {bundled:group.source, provider:p, "type":kind});
                continue;
            }
            let definitions: Vec<_> = cfg["models"]
                .members()
                .filter(|m| m["type"].as_str().unwrap_or("chat") == kind && m["id"].is_string())
                .collect();
            // Builtins retain their original positions when configuration replaces an ID.
            // New definitions follow in their declaration order.
            let ids = native
                .into_iter()
                .chain(additional)
                .flat_map(|g| g.summaries.iter().map(|s| s.0))
                .chain(definitions.iter().filter_map(|m| m["id"].as_str()));
            let mut seen = HashSet::new();
            for key in ids {
                if id.is_some_and(|requested| requested != key)
                    || (kind == "chat" && virtuals[p].has_key(key))
                    || allowed
                        .as_ref()
                        .is_some_and(|permitted| !permitted.contains(key))
                    || !seen.insert(key)
                {
                    continue;
                }
                let definition = definitions.iter().rev().find(|m| m["id"] == key);
                let mut model = if kind == "chat"
                    && (definition.is_some()
                        || native.is_some_and(|group| group.models().contains_key(key)))
                {
                    resolve(p, key, cfg)
                } else if let Some(definition) = definition {
                    let mut model = (*definition).clone();
                    model["provider"] = p.into();
                    if !model["baseUrl"].is_string() {
                        model["baseUrl"] = cfg["baseUrl"].clone();
                    }
                    model
                } else {
                    let mut model = additional.unwrap().models()[key].clone();
                    set_provider_base(&mut model, cfg);
                    if kind == "chat" {
                        apply_model_override(&mut model, &cfg["modelOverrides"][key]);
                    }
                    model
                };
                model.remove("headers");
                model.remove("apiKey");
                models.push(model);
            }
            if kind == "chat" {
                models.extend(
                    virtuals[p]
                        .entries()
                        .filter(|(key, _)| id.is_none_or(|id| id == *key))
                        .map(|(_, model)| model.clone()),
                );
            }
        }
        Ok(models)
    }
}

fn snapshot_group(entry: &Value) -> Option<&'static Group> {
    if entry["id"].is_string() || !entry["bundled"].is_string() {
        return None;
    }
    CHAT.iter()
        .chain(ADDITIONAL.iter())
        .find(|group| entry["provider"] == group.provider && entry["type"] == group.kind)
}

pub(crate) fn snapshot_models_of_type(
    snapshot: &Value,
    kind: &str,
    include_provider: impl Fn(&str) -> bool,
) -> Vec<Value> {
    let mut result = Vec::new();
    for entry in snapshot["models"].members() {
        if entry["type"].as_str().unwrap_or("chat") != kind
            || !entry["provider"].as_str().is_some_and(&include_provider)
        {
            continue;
        }
        if let Some(group) = snapshot_group(entry) {
            let models = group.models();
            result.extend(group.summaries.iter().map(|&(id, _, _)| models[id].clone()));
        } else {
            result.push(entry.clone());
        }
    }
    result
}

pub(crate) fn snapshot_model<'a>(
    snapshot: &'a Value,
    kind: &str,
    provider: &str,
    id: &str,
) -> Option<&'a Value> {
    snapshot["models"].members().find_map(|entry| {
        if entry["provider"] != provider || entry["type"].as_str().unwrap_or("chat") != kind {
            return None;
        }
        if let Some(group) = snapshot_group(entry) {
            return group.models().get(id);
        }
        (entry["id"] == id).then_some(entry)
    })
}

pub(crate) fn extension_registry_snapshot(
    registry: &ProviderRegistrations,
) -> Result<Value, Error> {
    let dir = resources::agent_dir()?;
    let (configs, registrations) = registry.config(&dir)?;
    let auth = resources::usable_auth_config(&dir)?;
    let source = RegistryModels {
        configs: &configs,
        registrations: &registrations,
        auth: &auth,
        extensions: registry,
    };
    // Match the SDK registry: a bad provider is reported through getError()
    // instead of making the whole model list unusable.
    let mut composition_errors = Vec::new();
    for (name, cfg) in configs["providers"].entries() {
        let builtin = chat_group(name).is_some()
            || ADDITIONAL.iter().any(|group| group.provider == name);
        if builtin || !cfg["models"].is_array() {
            continue;
        }
        if let Err(error) =
            resolve_provider_models(name, &cfg["models"], cfg, &configs, registry)
        {
            composition_errors.push(format!("Provider \"{name}\": {error}"));
        }
    }
    if !composition_errors.is_empty() {
        let mut error = composition_errors.join("\n\n");
        if let Some(existing) = registry.config_error.lock().unwrap().as_deref() {
            error = format!("{existing}\n\n{error}");
        }
        *registry.config_error.lock().unwrap() = Some(error);
    }
    let mut models = source.models("chat", None, None, Visibility::All, true)?;
    for kind in ["image", "classifier"] {
        models.extend(source.models(kind, None, None, Visibility::All, true)?);
    }
    let virtuals = registry.virtuals.read().unwrap();
    let mut providers = Value::new_object();
    let names = models
        .iter()
        .filter_map(|m| m["provider"].as_str())
        .chain(
            CHAT.iter()
                .chain(ADDITIONAL.iter())
                .map(|group| group.provider),
        )
        .chain(configs["providers"].entries().map(|(id, _)| id))
        .chain(auth.entries().map(|(id, _)| id));
    for id in names {
        if providers.has_key(id) {
            continue;
        }
        let cfg = &configs["providers"][id];
        let stored = &auth[id];
        let configured = configured_provider(id, cfg, stored, &virtuals[id], registry);
        let oauth = stored["type"] == "oauth"
            && registry.api_key(id).is_none()
            && crate::extensions::oauth::supported(id, cfg);
        let mut status = object! {configured:false};
        if registry.api_key(id).is_some() {
            status = object! {configured:true,source:"runtime"};
        } else if stored["type"] == "api_key" || stored["type"] == "oauth" {
            status = object! {configured:true,source:"stored"};
        } else if let Some(key) = cfg["apiKey"].as_str() {
            if key.starts_with('!') {
                status = object! {configured:true,source:"models_json_command"};
            } else {
                let names = crate::connection::config_env_names(key);
                if names.is_empty() {
                    status = object! {configured:true,source:if registrations[id]["apiKey"].is_string() {"fallback"} else {"models_json_key"}};
                } else if crate::connection::configured(key, &Value::Null) {
                    status = object! {configured:true,source:"environment",label:names.join(", ")};
                }
            }
        } else if configured {
            status = object! {configured:true,source:"environment"};
            if !virtuals[id].is_empty() && cfg.is_null() && chat_group(id).is_none() {
                status["label"] = "virtual".into();
            } else if let Some(var) = env_name(id).filter(|name| env::var_os(name).is_some()) {
                status["label"] = var.into();
            }
        }
        let builtin = chat_group(id).is_some() || ADDITIONAL.iter().any(|group| group.provider == id);
        let name = cfg["name"].as_str().unwrap_or_else(|| {
            if builtin {
                crate::provider_names::display_name(id)
            } else {
                registrations[id]["oauth"]["name"].as_str().unwrap_or(id)
            }
        });
        providers[id] = object! {name:name, configured:configured, oauth:oauth, builtin:builtin, status:status};
        if let Some(spec) = cfg["apiKey"].as_str().filter(|spec| !spec.starts_with('!')) {
            let names = crate::connection::config_env_names(spec);
            if !names.is_empty() {
                providers[id]["configEnvNames"] = names.into();
            }
        }
        if copilot_models(id, stored, registry.api_key(id).is_some()).is_some() {
            providers[id]["availableModelIds"] = stored["availableModelIds"].clone();
        }
    }
    let mut snapshot = object! {models:models,providers:providers};
    if let Some(error) = registry.config_error.lock().unwrap().as_ref() {
        snapshot["error"] = error.as_str().into();
    }
    Ok(snapshot)
}

fn configured_provider(
    provider: &str,
    config: &Value,
    auth: &Value,
    virtuals: &Value,
    registrations: &ProviderRegistrations,
) -> bool {
    let virtual_only = !virtuals.is_empty()
        && config.is_null()
        && chat_group(provider).is_none()
        && !ADDITIONAL.iter().any(|group| group.provider == provider);
    virtual_only
        || registrations.api_key(provider).is_some()
        || has_credentials(provider, config, auth, false)
}

pub(crate) fn physical_model_ids(registry: &ProviderRegistrations) -> Result<Value, Error> {
    let (models, _) = enumerate(false, registry)?;
    let mut ids = Value::new_object();
    for model in models.iter().filter(|m| m["api"] != "pi-virtual") {
        let provider = model["provider"].as_str().unwrap();
        if !ids[provider].is_array() {
            ids[provider] = Value::new_array();
        }
        ids[provider].push(model["id"].clone())?;
    }
    Ok(ids)
}

pub(crate) fn physical_route(
    provider: &str,
    id: &str,
    registry: &ProviderRegistrations,
) -> Result<Value, Error> {
    if registry.virtual_model(provider, id).is_some() {
        return Err(format!("{provider}/{id}, which is not a physical model.").into());
    }
    if let Some(model) = script_models("chat", Some(provider), Some(id), true, registry)?.pop() {
        return Ok(model);
    } else if !script_models("chat", Some(provider), Some(id), false, registry)?.is_empty() {
        return Err(format!("{provider}/{id}, which has no credentials.").into());
    }
    Err(format!("{provider}/{id}, which is not a physical model.").into())
}

pub(crate) fn physical_model(
    provider: &str,
    id: &str,
    registry: &ProviderRegistrations,
) -> Result<Option<Value>, Error> {
    Ok(
        script_models("chat", Some(provider), Some(id), false, registry)?
            .pop()
            .filter(|model| model["api"] != "pi-virtual"),
    )
}

fn supported_api(api: &str) -> bool {
    matches!(
        api,
        "openai-responses"
            | "openai-codex-responses"
            | "azure-openai-responses"
            | "openai-completions"
            | "pi-messages"
            | "anthropic-messages"
            | "bedrock-converse-stream"
            | "mistral-conversations"
            | "google-generative-ai"
            | "google-vertex"
            | crate::claude_code::PROVIDER
    )
}

/// Environment variables a provider's key in models.json names that are not set. A command or
/// a key with a `$` inside is left out: part of it must not be shown.
pub(crate) fn unset_key_names(provider: &Value) -> Vec<String> {
    provider["apiKey"].as_str().filter(|key| key.starts_with('$')).map_or_else(Vec::new, |key| crate::connection::missing_env_names(key, &Value::Null))
}

pub fn enumerate(
    authenticated_only: bool,
    extensions: &ProviderRegistrations,
) -> Result<(Vec<Value>, HashSet<String>), Error> {
    enumerate_models(authenticated_only, extensions, None)
}

fn enumerate_models(
    authenticated_only: bool,
    extensions: &ProviderRegistrations,
    cancel: Option<&crate::provider::Cancellation>,
) -> Result<(Vec<Value>, HashSet<String>), Error> {
    let mut authenticated = HashSet::new();
    let dir = resources::agent_dir()?;
    let (config, registrations) = extensions.config(&dir)?;
    let cache = cached_catalogs(&dir);
    let auth = resources::usable_auth_config(&dir)?;
    if authenticated_only && auth.entries().any(|(_, record)| record.is_null()) {
        return Err("Invalid auth.json credential: expected an object".into());
    }
    let virtuals = extensions.virtuals.read().unwrap().clone();
    let mut seen_providers = HashSet::new();
    let providers = CHAT
        .iter()
        .map(|group| group.provider)
        .chain(config["providers"].entries().map(|(k, _)| k))
        .chain(virtuals.entries().map(|(p, _)| p))
        .filter(|p| seen_providers.insert(*p));
    let mut rows = Vec::new();
    for p in providers {
        let cfg = &config["providers"][p];
        let authenticated_provider = if let Some(cancel) = cancel {
            if cancel.aborted() {
                return Err("Request was aborted".into());
            }
            availability::provider_auth(p, cfg, &auth[p], &virtuals[p], extensions, cancel)?
        } else {
            configured_provider(p, cfg, &auth[p], &virtuals[p], extensions)
        };
        if authenticated_provider {
            authenticated.insert(p.to_owned());
        } else if authenticated_only {
            continue;
        }
        let mut allowed: Option<HashSet<String>> = copilot_models(
            p,
            &auth[p],
            !authenticated_only || extensions.api_key(p).is_some(),
        )
        .map(|set| set.into_iter().map(str::to_owned).collect());
        if (authenticated_only || authenticated_provider)
            && let Some(acct) = account_models::allowed_models(p, &cache, cfg)
        {
            allowed = Some(match allowed {
                Some(existing) => existing.intersection(&acct).cloned().collect(),
                None => acct,
            });
        }
        if !authenticated_only
            && cfg.is_null()
            && let Some(group) = chat_group(p)
        {
            for &(id, name, api) in group.summaries {
                if !virtuals[p].has_key(id)
                    && supported_api(api)
                    && allowed
                        .as_ref()
                        .is_none_or(|permitted| permitted.contains(id))
                {
                    rows.push(object! {provider:p,id:id,name:name});
                }
            }
            rows.extend(virtuals[p].entries().map(|(_, m)| m.clone()));
            continue;
        }
        let registration = &registrations[p];
        let replaces = registration["models"].is_array()
            || registration["oauth"]["modifyModels"] == true && auth[p]["type"] == "oauth";
        let native = if replaces {
            None
        } else {
            baseline_group(p, cfg)
        };
        let mut seen_ids = HashSet::new();
        let ids = native
            .into_iter()
            .flat_map(|group| group.summaries.iter().map(|s| s.0))
            .chain(
                cfg["models"]
                    .members()
                    .filter(|v| v["type"].as_str().unwrap_or("chat") == "chat")
                    .filter_map(|v| v["id"].as_str()),
            )
            .filter(|id| allowed.as_ref().is_none_or(|allowed| allowed.contains(*id)))
            .filter(|id| !virtuals[p].has_key(id) && seen_ids.insert(*id));
        for id in ids {
            let mut m = resolve(p, id, cfg);
            if (registration["streamSimple"] == true && registration["api"] == m["api"])
                || m["api"].as_str().is_some_and(supported_api)
            {
                m.remove("headers");
                m.remove("apiKey");
                rows.push(m)
            }
        }
        rows.extend(virtuals[p].entries().map(|(_, model)| model.clone()));
    }
    Ok((rows, authenticated))
}
fn quantity(n: u64) -> String {
    let (unit, suffix) = if n >= 1_000_000 {
        (1_000_000, "M")
    } else if n >= 1000 {
        (1000, "K")
    } else {
        return n.to_string();
    };
    // JavaScript toFixed rounds an exact binary tie toward the larger decimal.
    // Quarter and three-quarter fractions are the representable ties at one decimal place.
    let remainder = n % unit;
    if remainder * 4 == unit || remainder * 4 == 3 * unit {
        format!("{}.{}{suffix}", n / unit, remainder * 10 / unit + 1)
    } else if n.is_multiple_of(unit) {
        format!("{}{suffix}", n / unit)
    } else {
        format!("{:.1}{suffix}", n as f64 / unit as f64)
    }
}
pub(crate) fn resolve_refreshed_models(
    provider: &str,
    models: &Value,
    registry: &ProviderRegistrations,
) -> Result<Value, Error> {
    let registration = registry.entries.read().unwrap()[provider].clone();
    let dir = resources::agent_dir()?;
    let mut configs = registry.disk_config(&dir);
    let cache = cached_catalogs(&dir);
    remote_cache::restore(&cache, &mut configs);
    crate::radius_catalog::restore(&dir, &cache, &mut configs)?;
    crate::freepi::catalog::restore(&dir, &cache, &mut configs)?;
    resolve_provider_models(provider, models, &registration, &configs, registry)
}

/// Header values in a fetched catalog are data from a server, not user
/// configuration. Escape them so that loading one never runs `!command` or
/// expands `$VARIABLE`; they are sent exactly as received.
pub(crate) fn literal_remote_headers(model: &mut Value) {
    let headers: Vec<(String, String)> = model["headers"]
        .entries()
        .filter_map(|(name, value)| Some((name.to_owned(), value.as_str()?.to_owned())))
        .collect();
    for (name, value) in headers {
        model["headers"][name.as_str()] = literal_config_value(&value).into();
    }
}

/// Write `value` as a config value that resolves to exactly itself.
pub(crate) fn literal_config_value(value: &str) -> String {
    let spec = value.replace('$', "$$");
    match spec.strip_prefix('!') {
        Some(rest) => format!("$!{rest}"),
        None => spec,
    }
}

fn resolve_provider_models(
    provider: &str,
    models: &Value,
    registration: &Value,
    configs: &Value,
    registry: &ProviderRegistrations,
) -> Result<Value, Error> {
    if !models.is_array() {
        return Err("Expected a model array".into());
    }
    let baseline = RegistryModels {
        configs,
        registrations: &Value::Null,
        auth: &Value::Null,
        extensions: registry,
    };
    let mut defaults = BTreeMap::new();
    let mut resolved = Vec::with_capacity(models.len());
    for model in models.members() {
        let id = model["id"]
            .as_str()
            .ok_or("Provider models must have string IDs")?;
        let kind = model["type"].as_str().unwrap_or("chat");
        if !matches!(kind, "chat" | "image" | "classifier") {
            return Err(
                format!("Provider {provider}, model {id}: unknown model type {kind}").into(),
            );
        }
        let requested_api = model["api"].as_str();
        let api = requested_api.or_else(|| {
            (kind == "chat")
                .then(|| registration["api"].as_str())
                .flatten()
        });
        let base_url = model["baseUrl"]
            .as_str()
            .or_else(|| registration["baseUrl"].as_str());
        let default = if api.is_none() || base_url.is_none() {
            if let std::collections::btree_map::Entry::Vacant(entry) = defaults.entry(kind) {
                let mut candidates =
                    baseline.models(kind, Some(provider), None, Visibility::All, false)?;
                candidates.retain(|model| model["api"] != "pi-virtual");
                entry.insert(candidates);
            }
            let candidates = &defaults[kind];
            candidates
                .iter()
                .find(|m| m["id"] == id)
                .or_else(|| {
                    requested_api.and_then(|api| candidates.iter().find(|m| m["api"] == api))
                })
                .or_else(|| {
                    (kind == "chat")
                        .then(|| candidates.iter().find(|m| m["api"] == "openai-completions"))
                        .flatten()
                })
                .or_else(|| candidates.first())
        } else {
            None
        };
        let api = api
            .or_else(|| default.and_then(|m| m["api"].as_str()))
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("Provider {provider}, model {id}: no \"api\" specified"))?;
        let base_url = base_url
            .or_else(|| default.and_then(|m| m["baseUrl"].as_str()))
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!("Provider {provider}: \"baseUrl\" is required when defining custom models")
            })?;
        let mut model = model.clone();
        model["api"] = api.into();
        model["baseUrl"] = base_url.into();
        resolved.push(model);
    }
    Ok(resolved.into())
}

/// Snapshot the provider store and effective credential afresh for each callback phase.
pub(crate) fn extension_refresh_phase(
    provider: &str,
    network: bool,
    registry: &ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Request was aborted".into());
    }
    let dir = resources::agent_dir()?;
    let mut context = Value::new_object();
    let mut stored = resources::config(&dir, "models-store.json")?.remove(provider);
    if stored.is_object() {
        if !stored["models"].is_array() {
            return Err("Invalid stored model catalog".into());
        }
        stored["models"] = stored["models"]
            .members()
            .filter(|model| {
                model["type"].is_null()
                    || matches!(
                        model["type"].as_str(),
                        Some("chat" | "image" | "classifier")
                    )
            })
            .cloned()
            .collect::<Vec<_>>()
            .into();
        context["stored"] = stored;
    }

    let raw = if let Some(key) = registry.api_key(provider) {
        object! {type:"api_key",key:key}
    } else {
        match resources::auth_config(&dir) {
            Ok(mut credentials) => credentials.remove(provider),
            Err(error) if !network => {
                context["credentialError"] =
                    format!("Credential store read failed for {provider}: {error}").into();
                return Ok(context);
            }
            Err(error) => return Err(error),
        }
    };
    if !network {
        if !raw.is_null() {
            context["credential"] = raw;
        }
    } else if let Some(credential) =
        refresh_network_credential(provider, &dir, registry, &raw, cancel)?
    {
        context["credential"] = credential;
    }
    Ok(context)
}

fn refresh_network_credential(
    provider: &str,
    dir: &std::path::Path,
    registry: &ProviderRegistrations,
    raw: &Value,
    cancel: &crate::provider::Cancellation,
) -> Result<Option<Value>, Error> {
    if registry.api_key(provider).is_none()
        && crate::connection::stored_kind(raw) == crate::connection::StoredKind::OAuth {
        let (cfg, _) = registry.describe_provider(dir, provider)?;
        if !crate::extensions::oauth::supported(provider, &cfg) {
            return Ok(None);
        }
        return crate::extensions::oauth::credential_with_validity(
            provider,
            registry,
            dir,
            cancel,
            crate::extensions::oauth::Validity::new(0),
        )
        .map(Some);
    }
    // A key saved by `/connect` is taken literally, and the mark travels with it
    // so discovery sends it only to the provider.
    if registry.api_key(provider).is_none() && raw["freepiByo"] == true {
        return Ok(Some(raw.clone()));
    }
    let Some(result) = provider_auth_result(provider, registry, cancel, &Value::Null)? else {
        return Ok(None);
    };
    let mut credential = object! {type:"api_key"};
    if let Some(key) = result["auth"]["apiKey"].as_str() {
        credential["key"] = key.into();
    }
    if result["env"].is_object() {
        credential["env"] = result["env"].clone();
    }
    Ok(Some(credential))
}

pub(crate) fn persist_refresh(
    provider: &str,
    entry: &Value,
    cancel: &crate::provider::Cancellation,
) -> Result<bool, Error> {
    if cancel.aborted() {
        return Ok(false);
    }
    let dir = resources::agent_dir()?;
    if !entry.is_null() && !entry["models"].is_array() {
        return Err("Expected a model store entry with a models array".into());
    }
    resources::update_json_if(
        &dir,
        "models-store.json",
        || resources::config(&dir, "models-store.json"),
        |store| {
            if cancel.aborted() {
                return Ok(false);
            }
            if !store.is_object() {
                return Err("Expected models-store.json to contain an object".into());
            }
            if entry.is_null() {
                return Ok(!store.remove(provider).is_null());
            }
            store[provider] = entry.clone();
            Ok(true)
        },
    )?;
    Ok(!cancel.aborted())
}

pub(crate) fn refresh_providers(
    providers: Option<&[String]>,
    force: bool,
    registry: &ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
) -> Result<BTreeMap<String, String>, Error> {
    let (_, errors) = refresh_providers_with_counts(providers, force, registry, cancel, false)?;
    Ok(errors)
}

pub(crate) fn refresh_providers_with_counts(
    providers: Option<&[String]>,
    force: bool,
    registry: &ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
    active_freepi: bool,
) -> Result<(BTreeMap<String, usize>, BTreeMap<String, String>), Error> {
    let mut refreshed_counts = BTreeMap::new();
    let mut errors = BTreeMap::new();
    if cancel.aborted() || providers.is_some_and(<[String]>::is_empty) {
        return Ok((refreshed_counts, errors));
    }
    let dir = resources::agent_dir()?;
    let mut cfg = registry.disk_config(&dir);
    let mut extension_ids = HashSet::new();
    let registration_revision = registry.revision.load(std::sync::atomic::Ordering::Acquire);
    for (id, registration) in registry.entries.read().unwrap().entries() {
        extension_ids.insert(id.to_owned());
        overlay(&mut cfg["providers"][id], registration);
    }
    let auth = resources::auth_config(&dir)?;
    let selected = |id: &str| providers.is_none_or(|ids| ids.iter().any(|p| p == id));
    let cached = if force {
        Value::Null
    } else {
        resources::config(&dir, "models-store.json")?
    };
    let now = crate::session::millis();
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        let providers = CHAT
            .iter()
            .chain(ADDITIONAL.iter())
            .map(|g| g.provider)
            .collect::<std::collections::BTreeSet<_>>();
        for id in providers {
            let provider_config = &cfg["providers"][id];
            if selected(id)
                && crate::radius_catalog::gateway(id, provider_config).is_none()
                && !remote_http::is_fresh(&cached[id], now)
                && configured_provider(id, provider_config, &auth[id], &Value::Null, registry)
            {
                let dir = &dir;
                let raw = &auth[id];
                let extension_owned = extension_ids.contains(id);
                workers.push((
                    id,
                    scope.spawn(move || {
                        let refresh = || -> Result<Option<usize>, Error> {
                            if let Some(credential) =
                                refresh_network_credential(id, dir, registry, raw, cancel)?
                                && !cancel.aborted()
                            {
                                let public_err = remote_http::refresh(dir, id, force, cancel).err();
                                if account_models::supports(id) && !cancel.aborted() {
                                    match account_models::refresh_if_supported(
                                        dir,
                                        id,
                                        provider_config,
                                        &credential,
                                        extension_owned || registration_revision != registry.revision
                                            .load(std::sync::atomic::Ordering::Acquire),
                                        cancel,
                                    ) {
                                        Ok(Some(count)) => return Ok(Some(count)),
                                        Ok(None) => {}
                                        Err(acct_err) => {
                                            if public_err.is_some() || force {
                                                return Err(acct_err);
                                            }
                                        }
                                    }
                                }
                                if let Some(err) = public_err {
                                    return Err(err);
                                }
                                return Ok(Some(0));
                            }
                            Ok(None)
                        };
                        refresh().map_err(|e| e.to_string())
                    }),
                ));
            }
        }
        if selected(crate::llama::ID)
            && let Err(error) = crate::llama::refresh_scoped(registry, cancel)
            && !cancel.aborted()
        {
            errors.insert(crate::llama::ID.to_owned(), error.to_string());
        }
        for (id, worker) in workers {
            match worker.join() {
                Ok(Ok(Some(count))) => {
                    refreshed_counts.insert(id.to_owned(), count);
                }
                Ok(Ok(None)) => {}
                Ok(Err(message)) if !cancel.aborted() => {
                    errors.insert(id.to_owned(), message.to_string());
                }
                Ok(Err(_)) => {}
                Err(_) if !cancel.aborted() => {
                    errors.insert(id.to_owned(), "Model refresh worker failed".into());
                }
                Err(_) => {}
            }
        }
    });
    // Only a missing price: models work without it.
    if let Err(error) = prices::refresh(&dir, &cfg, now, cancel)
        && force
        && !cancel.aborted()
    {
        errors.insert("prices".to_owned(), error.to_string());
    }
    errors.extend(crate::radius_catalog::refresh_scoped(
        &dir, providers, registry, cancel,
    )?);
    // The active FreePi connection starts its own refresh. A generic
    // background scan must never contact FreePi on an own-account session.
    if active_freepi || providers.is_some() {
        errors.extend(crate::freepi::catalog::refresh_scoped(
            &dir, providers, registry, cancel,
        )?);
    }
    Ok((refreshed_counts, errors))
}

/// Drain curl's stdout while checking for cancellation so a full pipe cannot block it.
pub(crate) fn refresh_output(
    mut child: std::process::Child,
    cancel: Option<&crate::provider::Cancellation>,
) -> Result<std::process::Output, Error> {
    use std::{io::Read, sync::mpsc, time::Duration};
    let Some(cancel) = cancel else {
        return Ok(child.wait_with_output()?);
    };
    let mut stdout = child
        .stdout
        .take()
        .ok_or("Missing catalog transport output")?;
    let (output, reader) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.read_to_end(&mut bytes).map(|_| bytes);
        let _ = output.send(result);
    });
    let status = loop {
        if cancel.aborted() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Request was aborted".into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let stdout = loop {
        if cancel.aborted() {
            return Err("Request was aborted".into());
        }
        match reader.recv_timeout(Duration::from_millis(10)) {
            Ok(result) => break result?,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Catalog transport reader failed".into());
            }
        }
    };
    Ok(std::process::Output {
        status,
        stdout,
        stderr: Vec::new(),
    })
}

pub(crate) fn update_models(cwd: &std::path::Path) -> Result<(), Error> {
    let resources = crate::resources::Resources::load(cwd, None)?;
    let cancel = crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(15));
    let errors = refresh_providers(None, true, &resources.providers(), &cancel)?;
    if cancel.aborted() {
        return Err("Model catalog refresh timed out.".into());
    }
    if !errors.is_empty() {
        let details = errors
            .into_iter()
            .map(|(provider, error)| format!("{provider}: {error}"))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!("Could not refresh model catalogs: {details}").into());
    }
    println!("Model catalogs refreshed");
    Ok(())
}

pub(crate) fn refresh_background(registry: &ProviderRegistrations, offline: bool) {
    if resources::offline(offline) {
        return;
    }
    let registry = registry.clone();
    let _ = std::thread::Builder::new()
        .name("model-catalog-refresh".into())
        .spawn(move || {
            let cancel =
                crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(15));
            let _ = refresh_providers(None, false, &registry, &cancel);
        });
}

/// Write output in one shot so a reader that closes the pipe early (e.g.
/// `typo --list-models | head -1`) reports a clean broken pipe instead of
/// panicking in `println!`.
fn write_stdout(text: &str) -> Result<(), Error> {
    use std::io::Write as _;
    match std::io::stdout().lock().write_all(text.as_bytes()) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

pub fn list(query: Option<&str>, extensions: &ProviderRegistrations) -> Result<(), Error> {
    use std::fmt::Write as _;
    let cancel = crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(15));
    let mut all = enumerate_models(true, extensions, Some(&cancel))?.0;
    let collator = icu_collator::Collator::try_new(Default::default(), Default::default())?;
    all.sort_by(|a, b| {
        let compare = |field: &str| {
            collator.compare(
                a[field].as_str().unwrap_or_default(),
                b[field].as_str().unwrap_or_default(),
            )
        };
        compare("provider").then_with(|| compare("id"))
    });
    if let Some(error) = extensions.config_error.lock().unwrap().as_ref() {
        eprintln!("Warning: errors loading models.json:\n{error}");
    }
    let dir = resources::agent_dir()?;
    if let Ok(config) = resources::config(&dir, "models.json") {
        for note in extensions.unknown_apis(&config) {
            eprintln!("Warning: {note}");
        }
        let registered = extensions.entries.read().unwrap();
        let auth = resources::usable_auth_config(&dir).unwrap_or_else(|_| Value::new_object());
        for (id, provider) in config["providers"].entries().filter(|(id, _)| !auth[*id].is_object() && !registered.has_key(id)) {
            let names = unset_key_names(provider);
            if !names.is_empty() {
                eprintln!("Warning: {} is not set, so the models of provider \"{id}\" are hidden.", names.join(", "));
            }
        }
    }
    let mut out = String::new();
    if all.is_empty() {
        writeln!(out, "No models available. {}", login_help())?;
        return write_stdout(&out);
    }
    let mut rows = vec![
        [
            "provider", "model", "context", "max-out", "thinking", "images",
        ]
        .map(str::to_owned),
    ];
    let words = crate::fuzzy::tokens(query.unwrap_or_default());
    if !words.is_empty() {
        let name = |m: &Value| {
            let (p, id) = (m["provider"].to_string(), m["id"].to_string());
            let picker = crate::freepi::catalog::picker_id(&p, &id);
            let fast = if picker == id { "" } else { " 🔥🔥🔥 ultrafast" };
            format!("{p} {id} {picker}{fast}").to_lowercase()
        };
        let holds = |m: &Value| {
            let name = name(m);
            words.iter().all(|word| name.contains(word.as_str()))
        };
        // Scattered letters match half of a large catalog: they count only when nothing holds the words.
        if all.iter().any(|m| holds(m)) {
            all.retain(|m| holds(m));
            // Then a provider or model of exactly that name comes first.
            all.sort_by_key(|m| {
                !["provider", "id"].iter().any(|field| m[*field].as_str().is_some_and(|v| words.contains(&v.to_lowercase())))
            });
        } else {
            all.retain(|m| crate::fuzzy::score_tokens(&name(m), &words).is_some());
        }
    }
    for m in all {
        // An ID from a config or an extension must not drive the terminal or add a row.
        let [p, id] = ["provider", "id"].map(|key| crate::interactive::strip_ansi_and_controls(&m[key].to_string(), false));
        rows.push([
            p,
            id,
            m["contextWindow"].as_u64().filter(|n| *n > 0).map_or("-".to_owned(), quantity),
            m["maxTokens"].as_u64().filter(|n| *n > 0).map_or("-".to_owned(), quantity),
            if m["reasoning"] == true { "yes" } else { "no" }.into(),
            if m["input"].members().any(|v| v == "image") {
                "yes"
            } else {
                "no"
            }
            .into(),
        ]);
    }
    if rows.len() == 1 {
        writeln!(out, "No models matching \"{}\"", query.unwrap_or(""))?;
        return write_stdout(&out);
    }
    let widths: [usize; 6] = std::array::from_fn(|i| {
        rows.iter()
            .map(|r| r[i].encode_utf16().count())
            .max()
            .unwrap()
    });
    for row in rows {
        writeln!(
            out,
            "{}",
            row.iter()
                .zip(widths)
                .map(|(v, w)| format!("{v}{}", " ".repeat(w - v.encode_utf16().count())))
                .collect::<Vec<_>>()
                .join("  ")
        )?
    }
    write_stdout(&out)
}

pub fn exact_reference<'a>(
    models: impl IntoIterator<Item = &'a Value> + Clone,
    reference: &str,
) -> Option<&'a Value> {
    let reference = reference.trim();
    if reference.is_empty() {
        return None;
    }
    let scoped = reference.split_once('/').map(|(p, id)| (p.trim(), id.trim()));
    // An id can contain a slash, so a failed provider lookup still has to
    // try the entire id. Only try FreePi aliases after literal ids.
    for (scope, id) in scoped.map(|(p, id)| (Some(p), id)).into_iter()
        .chain(std::iter::once((None, reference)))
    {
        let mut matches = models.clone().into_iter().filter(|m| {
            scope.is_none_or(|p| m["provider"].as_str().is_some_and(|v| v.eq_ignore_ascii_case(p)))
                && m["id"].as_str().is_some_and(|v| v.eq_ignore_ascii_case(id))
        });
        if let Some(first) = matches.next() {
            return matches.next().is_none().then_some(first);
        }
    }
    let alias = match scoped {
        Some((p, id)) if p.eq_ignore_ascii_case(crate::freepi::PROVIDER_ID) => id,
        Some(_) => return None,
        None => reference,
    };
    let target = crate::freepi::catalog::alias_target(alias)?;
    let mut matches = models.into_iter().filter(|m|
        m["provider"] == crate::freepi::PROVIDER_ID && m["id"] == target
    );
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model nobody listed inherits a template's descriptor. The limit that arrives with it was
    /// invented for a different model, so it is no evidence about this one.
    #[test]
    fn a_limit_borrowed_from_another_model_is_not_this_models_guess() {
        let mut config = object! {baseUrl:"https://fixture.invalid/v1", api:"openai-completions"};
        config["models"] = Value::new_array();
        config["models"].push(object! {id:"template-model"}).unwrap();
        // The template itself has an invented limit.
        assert_eq!(resolve("local", "template-model", &config)["maxTokensGuessed"], true);
        let borrowed = resolve("local", "never-listed-anywhere", &config);
        assert_eq!(borrowed["maxTokens"], 16384);
        assert!(
            !borrowed.has_key("maxTokensGuessed"),
            "a figure borrowed from another model was marked as this model's guess"
        );
    }

    /// Escalation may raise a limit Typo invented and must never touch one that was stated, so
    /// the two have to stay distinguishable. By the time the turn loop reads the descriptor, an
    /// invented 16,384 and a chosen 16,384 are the same number.
    #[test]
    fn an_invented_output_limit_is_marked_and_a_stated_one_is_not() {
        let config = object! {baseUrl:"https://fixture.invalid/v1", api:"openai-completions"};
        let guessed = resolve("local", "nobody-has-heard-of-this", &config);
        assert_eq!(guessed["maxTokens"], 16384);
        assert_eq!(guessed["maxTokensGuessed"], true, "an invented limit lost its mark");

        // The model's own definition states the limit.
        let mut stated = config.clone();
        stated["models"] = Value::new_array();
        stated["models"]
            .push(object! {id:"nobody-has-heard-of-this", maxTokens:2})
            .unwrap();
        let chosen = resolve("local", "nobody-has-heard-of-this", &stated);
        assert_eq!(chosen["maxTokens"], 2);
        assert!(!chosen.has_key("maxTokensGuessed"), "a stated limit was marked as a guess");

        // So does a `modelOverrides` entry, which is merged after the definition.
        let mut overridden = config.clone();
        overridden["modelOverrides"]["nobody-has-heard-of-this"] = object! {maxTokens:65536};
        let forced = resolve("local", "nobody-has-heard-of-this", &overridden);
        assert_eq!(forced["maxTokens"], 65536);
        assert!(!forced.has_key("maxTokensGuessed"), "an overridden limit was marked as a guess");
    }

    #[test]
    fn explicit_free_choice_does_not_use_personal_credit() {
        let own = object! {provider:"openai", id:"gpt-4o-mini"};
        assert_eq!(automatic_model(vec![own.clone()], None, None, Some(true)), None);
        assert_eq!(automatic_model(vec![own.clone()], None, None, None).unwrap().0, "openai");
        assert_eq!(restored_model(vec![own.clone()], "free-pi", "missing"), None);
        let free = crate::freepi::catalog::fallback_model(crate::freepi::DEFAULT_BASE_URL, None);
        assert_eq!(restored_model(vec![own.clone(), free], "free-pi", "missing").unwrap().0, "free-pi");
        assert_eq!(automatic_model(vec![own], Some("free-pi"), Some("missing"), Some(true)), None);
    }

    #[test]
    fn automatic_model_respects_own_accounts_and_the_startup_preference() {
        let own = object! {provider:"anthropic", id:"claude-opus-4-8"};
        let free = object! {provider:"free-pi", id:crate::freepi::DEFAULT_MODEL_ID};
        let defense = object! {provider:"free-pi-defense", id:"defense"};
        let models = vec![free.clone(), defense.clone(), own];
        assert_eq!(automatic_model(models.clone(), None, None, Some(true)).unwrap().0, "free-pi");
        assert_eq!(automatic_model(models.clone(), Some("anthropic"), Some("claude-opus-4-8"), Some(true)).unwrap().0, "anthropic");
        assert_eq!(automatic_model(models, Some("free-pi"), Some(crate::freepi::DEFAULT_MODEL_ID), Some(false)).unwrap().0, "anthropic");
        assert_eq!(automatic_model(vec![free.clone(), defense], None, None, Some(false)), None);
        assert_eq!(automatic_model(vec![free], Some("anthropic"), Some("missing"), Some(true)), None);
    }

    #[test]
    fn private_freepi_sessions_do_not_fall_back_to_a_public_provider() {
        let default = object! {provider:"free-pi", id:crate::freepi::DEFAULT_MODEL_ID};
        let cloud = object! {provider:"openai", id:"gpt-4o"};
        assert_eq!(restored_model(vec![default.clone(), cloud.clone()], "free-pi-private", "missing"), None);
        assert_eq!(automatic_model(vec![default, cloud], Some("free-pi-private"), Some("missing"), Some(true)), None);
    }

    #[test]
    fn startup_prefers_freepi_over_env_providers_even_without_its_default_model() {
        let anthropic = object! {provider:"anthropic",id:"claude-opus-4-8"};
        let with_default = [
            anthropic.clone(),
            object! {provider:"free-pi",id:crate::freepi::DEFAULT_MODEL_ID},
        ];
        assert_eq!(
            startup_default(&with_default, None, None),
            Some(("free-pi".into(), crate::freepi::DEFAULT_MODEL_ID.into()))
        );
        let other = [anthropic, object! {provider:"free-pi",id:"other/model"}];
        assert_eq!(
            startup_default(&other, None, None),
            Some(("free-pi".into(), "other/model".into()))
        );
    }

    #[test]
    fn qualified_model_references_take_precedence_over_unqualified_model_ids() {
        let models = [
            object! {provider:"foo",id:"bar"},
            object! {provider:"router",id:"foo/bar"},
            object! {provider:"other",id:"bar"},
        ];
        assert_eq!(exact_reference(&models, " FOO / BAR "), Some(&models[0]));
        assert_eq!(exact_reference(&models, "router/foo/bar"), Some(&models[1]));
        assert_eq!(exact_reference(&models, "bar"), None);
        assert_eq!(exact_reference(&models[1..], "foo/bar"), Some(&models[1]));
    }

    #[test]
    fn ultrafast_aliases_resolve_only_to_an_advertised_main_freepi_model() {
        let physical = "deepseek-v4.1-flash-1017-ultrafast";
        let picker = "deepseek-v4.1-flash-600tps";
        let legacy = "🔥🔥🔥 ultrafast";
        let freepi = object! {provider:"free-pi",id:physical};
        let other = object! {provider:"personal",id:picker};

        assert_eq!(exact_reference(&[freepi.clone()], "free-pi/deepseek-v4.1-flash-600tps"), Some(&freepi));
        assert_eq!(exact_reference(&[freepi.clone()], legacy), Some(&freepi));
        // An exact original personal-provider ID wins over a FreePi alias.
        assert_eq!(exact_reference(&[freepi.clone(), other.clone()], picker), Some(&other));
        assert_eq!(exact_reference(&[other.clone()], legacy), None);
        assert_eq!(exact_reference(&[object! {provider:"free-pi-defense",id:physical}], picker), None);

        assert_eq!(
            startup_default(&[freepi], Some("free-pi"), Some(legacy)),
            Some(("free-pi".into(), physical.into()))
        );
        assert_eq!(
            startup_default(&[other.clone()], Some("personal"), Some(picker)),
            Some(("personal".into(), picker.into()))
        );
        // A legacy FreePi name is not an alias for a personal model.
        // An unknown saved personal id keeps the normal provider fallback.
        let fallback = object! {provider:"personal", id:"first"};
        assert_eq!(
            startup_default(&[fallback, other], Some("personal"), Some(legacy)),
            Some(("personal".into(), "first".into()))
        );
        let slash = object! {provider:"personal", id:"owner/model"};
        assert_eq!(exact_reference(&[slash.clone()], "owner/model"), Some(&slash));
    }

    #[test]
    fn ultrafast_resolution_keeps_the_physical_billed_id() {
        let physical = "deepseek-v4.1-flash-1017-ultrafast";
        let picker = "deepseek-v4.1-flash-600tps";
        let configured = object! {
            models: [object! {id:physical,api:"openai-completions",baseUrl:"https://api.freepi.ai/v1"}]
        };
        assert_eq!(resolve("free-pi", picker, &configured)["id"], physical);

        let absent = object! {models: []};
        assert_eq!(resolve("free-pi", picker, &absent)["id"], picker);
    }
}

#[cfg(test)]
mod bundled_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn refresh_output_honors_deadline_after_the_transport_exits() {
        use std::{
            process::{Command, Stdio},
            time::Duration,
        };
        let mut child = Command::new("/bin/sh")
            .args(["-c", "sleep 2 &"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        assert!(child.wait().unwrap().success());
        let cancel = crate::provider::Cancellation::with_timeout(Duration::from_millis(50));
        assert_eq!(
            refresh_output(child, Some(&cancel))
                .unwrap_err()
                .to_string(),
            "Request was aborted"
        );
    }

    #[test]
    fn virtual_catalog_updates_share_state_and_keep_physical_auth_on_existing_providers() {
        let registry = ProviderRegistrations::default();
        let reader = registry.clone();
        let virtual_model = object! {provider:"router",id:"auto",name:"Automatic",api:"pi-virtual",baseUrl:"",contextWindow:0,maxTokens:0};
        registry.replace_virtual_models(object! {router:object!{auto:virtual_model.clone()}});
        assert_eq!(
            reader.virtual_model("router", "auto"),
            Some(virtual_model.clone())
        );
        let entries = object! {auto:virtual_model.clone()};
        assert!(configured_provider(
            "router",
            &Value::Null,
            &Value::Null,
            &entries,
            &registry
        ));
        let config =
            object! {apiKey:"$PI_PORT_UNSET_VIRTUAL_TEST_KEY",baseUrl:"https://fixture.invalid"};
        assert!(!configured_provider(
            "router",
            &config,
            &Value::Null,
            &entries,
            &registry
        ));
        assert!(
            physical_route("router", "auto", &registry)
                .unwrap_err()
                .to_string()
                .contains("not a physical model")
        );
        registry.replace_virtual_models(Value::new_object());
        assert!(reader.virtual_model("router", "auto").is_none());
    }

    #[test]
    fn an_address_and_a_path_never_repeat_the_version_or_the_route() {
        for (base, path, url) in [
            ("https://a.test/inference/v1", "/v1/messages?beta=true", "https://a.test/inference/v1/messages?beta=true"),
            ("https://a.test/inference/v1/", "/v1/models?limit=100", "https://a.test/inference/v1/models?limit=100"),
            ("https://a.test", "/v1/messages", "https://a.test/v1/messages"),
            ("https://a.test/v1/messages", "/v1/messages?beta=true", "https://a.test/v1/messages?beta=true"),
            ("https://a.test/v1/chat/completions", "/chat/completions", "https://a.test/v1/chat/completions"),
            ("https://a.test/v1", "/chat/completions", "https://a.test/v1/chat/completions"),
            ("https://a.test/v1", "/v1/chat/completions", "https://a.test/v1/chat/completions"),
        ] {
            assert_eq!(join_endpoint(base, path), url);
        }
    }

    #[test]
    fn indexed_groups_and_selector_summaries_match_the_original_catalogs() {
        for (index, source, chat) in [
            (
                CHAT.as_slice(),
                include_str!("../data/chat-models.jsonl"),
                true,
            ),
            (
                ADDITIONAL.as_slice(),
                include_str!("../data/additional-models.jsonl"),
                false,
            ),
        ] {
            let mut expected = BTreeMap::new();
            let mut order = BTreeMap::new();
            for line in source.lines() {
                let model = json::parse(line).unwrap();
                let key = (model["type"].to_string(), model["provider"].to_string());
                let ids = order.entry(key.clone()).or_insert_with(Vec::new);
                let id = model["id"].to_string();
                if !ids.contains(&id) {
                    ids.push(id);
                }
                expected
                    .entry(key)
                    .or_insert_with(ProviderModels::new)
                    .insert(model["id"].to_string(), model);
            }
            assert_eq!(expected.len(), index.len());
            for (((kind, provider), models), group) in expected.into_iter().zip(index) {
                assert_eq!(
                    (kind.as_str(), provider.as_str()),
                    (group.kind, group.provider)
                );
                assert_eq!(group.models(), &models);
                assert_eq!(
                    group.summaries,
                    order[&(kind, provider.clone())]
                        .iter()
                        .map(|id| {
                            let m = &models[id];
                            (
                                id.as_str(),
                                m["name"].as_str().unwrap(),
                                m["api"].as_str().unwrap(),
                            )
                        })
                        .collect::<Vec<_>>()
                );
                if chat {
                    assert!(std::ptr::eq(chat_group(&provider).unwrap(), group));
                }
            }
        }
    }
}

#[cfg(test)]
mod connected_refresh_tests {
    #[test]
    fn a_provider_that_can_never_be_listed_is_named() {
        let config = json::object! {providers: {
            bad: {api: "openai", models: [{id: "m"}]},
            good: {api: "openai-completions", models: [{id: "m"}]},
            pictures: {api: "own-images", models: [{id: "m", "type": "image"}]},
        }};
        let notes = super::ProviderRegistrations::default().unknown_apis(&config);
        assert!(notes.len() == 1 && notes[0].contains("\"openai\" of provider \"bad\""), "{notes:?}");
    }

    #[test]
    fn a_connected_key_is_never_expanded_and_stays_marked() {
        let raw = json::object! {type:"api_key", key:"$HOME", freepiByo:true};
        let credential = super::refresh_network_credential(
            "openai",
            std::path::Path::new("."),
            &Default::default(),
            &raw,
            &Default::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(credential, raw);
    }
}
