//! Dynamic FreePi model catalog synchronized from `GET /client-version`.
//!
//! Follows the same `models-store.json` caching pattern as `radius_catalog`,
//! splitting `section == "defense"` into `free-pi-defense` and setting
//! `compat.supportsDeveloperRole = false` so server prompt-cache breakpoints stay intact.

use crate::{
    Error,
    catalog::ProviderRegistrations,
    freepi::{self, api},
    resources,
};
use json::{JsonValue as Value, object};
use std::{collections::BTreeMap, path::Path};

/// Context window margin per FreePi model ID (keeps ~16% headroom below server caps).
pub fn context_window_for(model_id: &str) -> u64 {
    let id = model_id.to_ascii_lowercase();
    if id.contains("savant") {
        3_400_000
    } else if id.contains("claude") || id.contains("gemini") || id.contains("gpt-5") {
        420_000
    } else if id.contains("kimi") || id.contains("qwen") {
        262_144
    } else if id.contains("deepseek") {
        200_000
    } else if id.contains("glm") || id.contains("minimax") {
        195_000
    } else if id.contains("llama") || id.contains("mistral") {
        131_072
    } else {
        262_144
    }
}

/// Convert a `CatalogModel` from `/client-version` into a Typo catalog model JSON entry.
pub fn catalog_model_to_json(provider: &str, base_url: &str, m: &api::CatalogModel) -> Value {
    let display = m.display_name.as_deref().unwrap_or(&m.name);
    let mut entry = object! {
        id: m.id.as_str(),
        name: display,
        api: "openai-completions",
        provider: provider,
        baseUrl: freepi::completions_base_url(base_url),
        reasoning: true,
        input: ["text"],
        cost: {
            input: 0.0,
            output: 0.0,
            cacheRead: 0.0,
            cacheWrite: 0.0,
        },
        contextWindow: context_window_for(&m.id),
        maxTokens: freepi::MAX_OUTPUT_TOKENS,
        compat: {
            supportsDeveloperRole: false,
        },
    };
    if let Some(ref cache) = m.prompt_cache {
        for (tier, seconds) in [("short", cache.short), ("long", cache.long)] {
            if let Some(seconds) = seconds {
                entry["promptCache"][tier] = seconds.into();
            }
        }
        entry["compat"]["supportsLongCacheRetention"] = cache.supports_long_retention.into();
    }
    if let Some(ref tier) = m.tier {
        entry["freepiTier"] = tier.as_str().into();
    }
    if let Some(ref access) = m.access {
        entry["freepiAccess"] = access.as_str().into();
    }
    entry["freepiFree"] = m.free.into();
    if let Some(ref usage_x) = m.usage_x {
        entry["freepiUsageX"] = usage_x.as_str().into();
    }
    if let Some(ref note) = m.note {
        entry["freepiNote"] = note.as_str().into();
    }
    entry
}

/// Fallback single-model entry when `/client-version` is unreachable or empty.
pub fn fallback_model(base_url: &str, model_id: Option<&str>) -> Value {
    let id = model_id.unwrap_or(freepi::DEFAULT_MODEL_ID);
    let m = api::CatalogModel {
        id: id.to_owned(),
        name: id.to_owned(),
        display_name: None,
        section: None,
        tier: Some("free".into()),
        access: Some("free".into()),
        usage_x: None,
        input_credits_per_mtok: None,
        output_credits_per_mtok: None,
        free: true,
        note: None,
        unavailable: false,
        prompt_cache: None,
    };
    catalog_model_to_json(freepi::PROVIDER_ID, base_url, &m)
}

/// Split `/client-version` models into `(main_models, defense_models)`.
pub fn split_catalog_models(
    base_url: &str,
    info: &api::ClientVersionResponse,
) -> (Vec<Value>, Vec<Value>) {
    let mut main = Vec::new();
    let mut defense = Vec::new();
    for m in &info.models {
        if m.unavailable {
            continue;
        }
        if m.section.as_deref() == Some("defense") {
            defense.push(catalog_model_to_json(
                freepi::DEFENSE_PROVIDER_ID,
                base_url,
                m,
            ));
        } else {
            main.push(catalog_model_to_json(freepi::PROVIDER_ID, base_url, m));
        }
    }
    if main.is_empty() {
        let fallback_id = info
            .default_model
            .as_deref()
            .or(info.model.as_deref())
            .or(Some(freepi::DEFAULT_MODEL_ID));
        main.push(fallback_model(base_url, fallback_id));
    }
    // A server that publishes cache metadata for any model also reports each reply's cache, and
    // leaves the report out when it does not know. No model may then fall back to a default.
    if info.models.iter().any(|m| m.prompt_cache.is_some()) {
        for entry in main.iter_mut().chain(&mut defense) {
            entry["freepiCacheReports"] = true.into();
        }
    }
    (main, defense)
}

/// Restore cached FreePi models from `models-store.json` into the active provider config.
pub fn restore(_dir: &Path, store: &Value, config: &mut Value) -> Result<(), Error> {
    let base = freepi::base_url();
    let completions_base = freepi::completions_base_url(&base);
    // What the server can report holds for every FreePi model, also one only models.json lists. The
    // main section tells: each refresh writes it, while the defense section can be missing or old.
    let reports = store[freepi::PROVIDER_ID]["models"]
        .members()
        .any(|m| m["freepiCacheReports"] == true);

    for provider_id in [freepi::PROVIDER_ID, freepi::DEFENSE_PROVIDER_ID] {
        let saved = &store[provider_id];
        let mut cached: Vec<Value> = if saved.is_object() {
            saved["models"]
                .members()
                .filter(|m| m["id"].is_string())
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if cached.is_empty() && provider_id == freepi::PROVIDER_ID {
            cached.push(fallback_model(&base, None));
        }
        if cached.is_empty() {
            // Indexing a missing section to change it would create it.
            let local = &config["providers"][provider_id]["models"];
            if reports && local.is_array() {
                for m in config["providers"][provider_id]["models"].members_mut() {
                    m["freepiCacheReports"] = true.into();
                }
            }
            continue;
        }
        let cfg = &mut config["providers"][provider_id];
        if !cfg["baseUrl"].is_string() {
            cfg["baseUrl"] = completions_base.as_str().into();
        }
        if !cfg["api"].is_string() {
            cfg["api"] = "openai-completions".into();
        }
        cached.retain(|m| !cfg["models"].members().any(|d| d["id"] == m["id"]));
        for m in &mut cached {
            m["provider"] = provider_id.into();
            m["baseUrl"] = cfg["baseUrl"].clone();
        }
        cached.extend(cfg["models"].members().cloned());
        if reports {
            for m in &mut cached {
                m["freepiCacheReports"] = true.into();
            }
        }
        cfg["models"] = cached.into();
    }
    Ok(())
}

/// Synchronously refresh the FreePi catalog from `GET /client-version` and store it
/// in `models-store.json`.
pub fn refresh(dir: &Path, jwt: Option<&str>) -> Result<api::ClientVersionResponse, Error> {
    let base = freepi::base_url();
    let started = crate::session::millis();
    let info = api::check_client_version(&base, jwt)?;
    let (main, defense) = split_catalog_models(&base, &info);

    if let Ok(mut st) = freepi::state().lock() {
        st.cost_experiment_arm = info.cost_experiment_arm.clone();
        st.latest_client_version = Some(info.clone());
        freepi::bump_ui_revision();
    }

    let _ = resources::update_json(dir, "models-store.json", |store| {
        store[freepi::PROVIDER_ID] = object! {
            models: main,
            checkedAt: started,
        };
        if !defense.is_empty() {
            store[freepi::DEFENSE_PROVIDER_ID] = object! {
                models: defense,
                checkedAt: started,
            };
        }
        Ok(())
    });

    Ok(info)
}

/// Scoped refresh hook called by `catalog::refresh_scoped`.
pub fn refresh_scoped(
    dir: &Path,
    providers: Option<&[String]>,
    _registry: &ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
) -> Result<BTreeMap<String, String>, Error> {
    let mut errors = BTreeMap::new();
    let explicitly_requested = providers.is_some_and(|ids| {
        ids.iter()
            .any(|id| freepi::is_freepi_provider(id.as_str()))
    });
    let jwt = freepi::credentials::load_credential(dir, &freepi::base_url()).map(|c| c.token);
    let has_env_key = std::env::var("FREEPI_API_KEY")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());
    let wanted = explicitly_requested || (providers.is_none() && (jwt.is_some() || has_env_key));
    if !wanted || cancel.aborted() {
        return Ok(errors);
    }
    if let Err(err) = refresh(dir, jwt.as_deref())
        && !cancel.aborted()
    {
        errors.insert(freepi::PROVIDER_ID.into(), err.to_string());
    }
    Ok(errors)
}

/// Background refresh hook called on startup when online.
pub fn refresh_background(offline: bool) {
    if crate::resources::offline(offline) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("freepi-models".into())
        .spawn(|| {
            let Ok(dir) = resources::agent_dir() else {
                return;
            };
            let jwt =
                freepi::credentials::load_credential(&dir, &freepi::base_url()).map(|c| c.token);
            let has_env_key = std::env::var("FREEPI_API_KEY")
                .ok()
                .is_some_and(|v| !v.trim().is_empty());
            if jwt.is_none() && !has_env_key {
                return;
            }
            let _ = refresh(&dir, jwt.as_deref());
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_catalog_separates_defense_and_filters_unavailable() {
        let info = api::ClientVersionResponse {
            models: vec![
                api::CatalogModel {
                    id: "deepseek/deepseek-v4-flash".into(),
                    name: "DeepSeek V4 Flash".into(),
                    display_name: Some("DeepSeek V4 Flash".into()),
                    section: None,
                    tier: Some("free_unlimited".into()),
                    access: Some("free_unlimited".into()),
                    usage_x: Some("1".into()),
                    input_credits_per_mtok: None,
                    output_credits_per_mtok: None,
                    free: true,
                    note: None,
                    unavailable: false,
                    prompt_cache: None,
                },
                api::CatalogModel {
                    id: "defense/secure".into(),
                    name: "Defense".into(),
                    display_name: None,
                    section: Some("defense".into()),
                    tier: Some("premium".into()),
                    access: None,
                    usage_x: None,
                    input_credits_per_mtok: None,
                    output_credits_per_mtok: None,
                    free: false,
                    note: None,
                    unavailable: false,
                    prompt_cache: None,
                },
                api::CatalogModel {
                    id: "offline/model".into(),
                    name: "Offline".into(),
                    display_name: None,
                    section: None,
                    tier: None,
                    access: None,
                    usage_x: None,
                    input_credits_per_mtok: None,
                    output_credits_per_mtok: None,
                    free: false,
                    note: None,
                    unavailable: true,
                    prompt_cache: None,
                },
            ],
            ..Default::default()
        };
        let (main, defense) = split_catalog_models("https://api.freepi.ai", &info);
        assert_eq!(main.len(), 1);
        assert_eq!(defense.len(), 1);
        assert_eq!(main[0]["compat"]["supportsDeveloperRole"], false);
        assert_eq!(main[0]["baseUrl"], "https://api.freepi.ai/v1");
        assert_eq!(defense[0]["provider"], freepi::DEFENSE_PROVIDER_ID);
        assert!(main[0]["promptCache"].is_null());
        assert!(main[0]["freepiCacheReports"].is_null());
    }

    #[test]
    fn cache_metadata_reaches_the_model_descriptor_of_both_providers() {
        let info = api::parse_client_version(
            json::parse(
                r#"{"models":[
                    {"id":"short","name":"Short","prompt_cache":{"supported":true,"short":300,"supports_long_retention":false}},
                    {"id":"long","name":"Long","section":"defense","prompt_cache":{"supported":true,"short":300,"long":3600,"supports_long_retention":true}},
                    {"id":"none","name":"None","prompt_cache":{"supported":false}},
                    {"id":"unpublished","name":"Unpublished","prompt_cache":{"supported":true}},
                    {"id":"unknown","name":"Unknown"}
                ]}"#,
            )
            .unwrap(),
        );
        let (main, defense) = split_catalog_models("https://api.freepi.ai", &info);
        assert_eq!(main[0]["promptCache"]["short"], 300);
        assert_eq!(main[0]["compat"]["supportsLongCacheRetention"], false);
        assert_eq!(defense[0]["provider"], freepi::DEFENSE_PROVIDER_ID);
        assert_eq!(defense[0]["promptCache"]["long"], 3600);
        assert_eq!(defense[0]["compat"]["supportsLongCacheRetention"], true);
        for model in &main[1..] {
            assert_eq!(crate::cache_warmer::lifetime(model), 0, "{}", model["id"]);
        }
        assert_eq!(main[2]["freepiCacheReports"], true);
        assert_eq!(main[3]["freepiCacheReports"], true);
        assert_eq!(defense[0]["freepiCacheReports"], true);
        assert!(main[3]["compat"]["supportsLongCacheRetention"].is_null());

        // A models.json entry with the same id keeps its own lifetime and the server's capability.
        let local = || json::object! {providers:{"free-pi":{models:[{id:"unknown",promptCache:{short:300}}]}}};
        let find = |config: &Value| {
            config["providers"]["free-pi"]["models"]
                .members()
                .find(|m| m["id"] == "unknown")
                .unwrap()
                .clone()
        };
        let mut config = local();
        let store = json::object! {"free-pi":{models:main}};
        restore(Path::new("."), &store, &mut config).unwrap();
        assert_eq!(find(&config)["promptCache"]["short"], 300);
        assert_eq!(find(&config)["freepiCacheReports"], true);
        assert!(config["providers"]["free-pi-defense"].is_null());
        // So does a local defense model, whether or not the server lists any defense model.
        for saved in [Value::Null, json::object! {models:defense}] {
            let mut config = json::object! {providers:{"free-pi-defense":{models:[{id:"mine",promptCache:{short:300}}]}}};
            let mut store = store.clone();
            store["free-pi-defense"] = saved;
            restore(Path::new("."), &store, &mut config).unwrap();
            let mine = config["providers"]["free-pi-defense"]["models"]
                .members()
                .find(|m| m["id"] == "mine")
                .unwrap();
            assert_eq!(mine["freepiCacheReports"], true);
        }
        let mut config = local();
        restore(Path::new("."), &json::object! {}, &mut config).unwrap();
        assert!(config["providers"]["free-pi-defense"].is_null());
        assert!(find(&config)["freepiCacheReports"].is_null());
    }
}
