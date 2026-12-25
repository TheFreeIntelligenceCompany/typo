//! Dynamic FreePi model catalog synchronized from `GET /client-version`.
//!
//! Follows the same `models-store.json` caching pattern as `radius_catalog`,
//! separating defense and attested private models from the main provider,
//! and setting `compat.supportsDeveloperRole = false` so server prompt-cache
//! breakpoints stay intact.

use crate::{
    Error,
    catalog::ProviderRegistrations,
    freepi::{self, api},
    resources,
};
use json::{JsonValue as Value, object};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const ULTRAFAST_CATALOG_ID: &str = "deepseek-v4.1-flash-1017-ultrafast";
const ULTRAFAST_PICKER_ID: &str = "deepseek-v4.1-flash-600tps";
const ULTRAFAST_LEGACY_PICKER_ID: &str = "🔥🔥🔥 ultrafast";
static USING_CACHED_LIST: AtomicBool = AtomicBool::new(false);

/// Return the display ID used by FreePi's model picker for a physical model.
/// The selected and billed ID remains the physical catalog ID.
pub(crate) fn picker_id<'a>(provider: &str, id: &'a str) -> &'a str {
    if provider == freepi::PROVIDER_ID && id == ULTRAFAST_CATALOG_ID {
        ULTRAFAST_PICKER_ID
    } else {
        id
    }
}

pub(crate) fn alias_target(id: &str) -> Option<&'static str> {
    (id.eq_ignore_ascii_case(ULTRAFAST_PICKER_ID) || id == ULTRAFAST_LEGACY_PICKER_ID)
        .then_some(ULTRAFAST_CATALOG_ID)
}

pub(crate) fn matches_id(model: &Value, requested: &str) -> bool {
    model["id"].as_str().is_some_and(|id| {
        id.eq_ignore_ascii_case(requested)
            || (model["provider"] == freepi::PROVIDER_ID && alias_target(requested) == Some(id))
    })
}

/// Whether the active model catalog is being served from the last good cache
/// after a refresh attempt failed.
pub(crate) fn using_cached_list() -> bool {
    USING_CACHED_LIST.load(Ordering::Acquire)
}

/// Window reported to Typo's compactor for models whose upstream window is 1M
/// or more and for the Fusion pickers (~85% of the server's 1M estimated-token
/// prompt cap). Mirrors `CONTEXT_WINDOW` in free-pi-cli `provider.ts`.
pub const CONTEXT_WINDOW: u64 = 850_000;
/// Window for a catalog model absent from `context_windows` — the smallest
/// upstream window seeded in the server catalog. Mirrors `UNKNOWN_MODEL_WINDOW`.
const UNKNOWN_MODEL_WINDOW: u64 = 262_144;

/// Exact known windows, mirroring `CONTEXT_WINDOWS` in free-pi-cli `provider.ts`.
fn context_windows(id: &str) -> Option<u64> {
    Some(match id {
        "particle"
        | "deepseek-v4-flash"
        | "deepseek-v4-pro"
        | "glm-5.3-flash"
        | "hy4-flash"
        | "ling-3.1-flash"
        | "fusion"
        | "🧨 fusion"
        | "gemini-4-hydrogen"
        | "gemini-4-argon"
        | "gemini-4-argon-flex"
        | "claude-opus-5.6"
        | "claude-sonnet-5.6" => CONTEXT_WINDOW,
        // Solar Mini 4 has a 524,288-token context window; 85% margin here.
        "solar-mini-4" => 445_000,
        "ling-3.0-tiny" | "ling-3.0-flash" | "qwen3.5-35b-darkbloom" => 262_144,
        "gpt-oss-20b" => 131_072,
        "qwen3.7-flash" => 185_000,
        "gpt-6.2-astra" | "gpt-6.3-astra" => 195_000,
        // Savant 1.4: 4M-token window; the server caps it at 4,000,000 estimated
        // tokens (prompt-size-cap-savant-1-4), 85% of that here.
        "savant-1.4" => 3_400_000,
        // Real windows unverified; pinned low until confirmed.
        "deepseek-v4.1-flash-1017-ultrafast"
        | "deepseek-v4.1-flash-600tps"
        | "abliterated-large-v2" => 200_000,
        "qwen4-35b-a3b-fp8-uncensored" => 131_072,
        _ => return None,
    })
}

/// Context window for a FreePi catalog model ID. Mirrors `contextWindowFor` in
/// free-pi-cli `provider.ts`: match on the segment after the last `/`
/// (request ids look like `deepseek/deepseek-v4-flash`), exact then lowercase
/// table lookup, then the deepseek-v4*-flash prefix exception, else the unknown
/// window.
pub fn context_window_for(model_id: &str) -> u64 {
    let id = &model_id[model_id.rfind('/').map_or(0, |i| i + 1)..];
    if let Some(window) = context_windows(id) {
        return window;
    }
    let lower = id.to_lowercase();
    if let Some(window) = context_windows(&lower) {
        return window;
    }
    if lower.starts_with("deepseek-v4.1-flash") || lower.starts_with("deepseek-v4-flash") {
        CONTEXT_WINDOW
    } else {
        UNKNOWN_MODEL_WINDOW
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
        // `vision: true` from /client-version advertises native image inputs;
        // everything else stays text-only (look_at_image), matching
        // `input: m.vision ? ["text","image"] : ["text"]` in provider.ts.
        input: if m.vision { vec!["text", "image"] } else { vec!["text"] },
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
    // These are FreePi credits per million tokens. The standard model cost
    // fields are dollar amounts and cannot safely be used for this estimate.
    if let Some(input) = m.input_credits_per_mtok.filter(|n| n.is_finite() && *n >= 0.0) {
        entry["freepiInputCreditsPerMtok"] = input.into();
    }
    if let Some(output) = m.output_credits_per_mtok.filter(|n| n.is_finite() && *n >= 0.0) {
        entry["freepiOutputCreditsPerMtok"] = output.into();
    }
    entry["freepiFree"] = m.free.into();
    if m.healthy == Some(false) {
        entry["freepiHealthy"] = false.into();
    }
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
        vision: false,
        healthy: None,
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
        if m.unavailable || freepi::fusion::is_model(freepi::PROVIDER_ID, &m.id) {
            continue;
        }
        // Only the TIMP-E2EE transport may handle private model IDs.
        if m.section.as_deref() == Some("private") {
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
    let available = |id: &str| main.iter().any(|model| model["id"] == id);
    if (info.fusion_planner.as_deref().is_some_and(available)
        && info.fusion_executor.as_deref().is_some_and(available))
        || available(freepi::fusion::EXECUTOR_ID)
    {
        let fallback = info
            .default_model
            .as_deref()
            .filter(|id| available(id))
            .or_else(|| main[0]["id"].as_str())
            .unwrap_or(freepi::DEFAULT_MODEL_ID);
        main.push(freepi::fusion::virtual_model(fallback));
    }
    if main.is_empty() {
        let fallback_id = info
            .default_model
            .as_deref()
            .or(info.model.as_deref())
            .filter(|id| {
                !info
                    .models
                    .iter()
                    .any(|m| m.id == *id && (m.section.is_some() || m.unavailable))
            })
            .or(Some(freepi::DEFAULT_MODEL_ID));
        if !info
            .models
            .iter()
            .any(|m| Some(m.id.as_str()) == fallback_id && m.section.as_deref() == Some("private"))
        {
            main.push(fallback_model(base_url, fallback_id));
        }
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

    for provider_id in [
        freepi::PROVIDER_ID,
        freepi::DEFENSE_PROVIDER_ID,
        freepi::PRIVATE_PROVIDER_ID,
    ] {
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
        if provider_id == freepi::PRIVATE_PROVIDER_ID {
            cached.retain(|m| {
                m["baseUrl"] == completions_base.as_str()
                    && freepi::private::valid_target(
                        &m["freepiTimp"],
                        m["id"].as_str().unwrap_or_default(),
                    )
            });
            // The FREEPI_TIMP_* pins replace a cached entry with the same ID.
            if let Some(model) = freepi::private::configured_model(&base) {
                cached.retain(|m| m["id"] != model["id"]);
                cached.push(model);
            }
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
    let info = match api::check_client_version(&base, jwt) {
        Ok(info) => info,
        Err(error) => {
            USING_CACHED_LIST.store(true, Ordering::Release);
            return Err(error);
        }
    };
    USING_CACHED_LIST.store(false, Ordering::Release);
    let (main, defense) = split_catalog_models(&base, &info);
    let private = freepi::private::catalog_models(&base, &info);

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
        for (id, models) in [
            (freepi::DEFENSE_PROVIDER_ID, &defense),
            (freepi::PRIVATE_PROVIDER_ID, &private),
        ] {
            if models.is_empty() {
                store.remove(id);
            } else {
                store[id] = object! { models:models.clone(), checkedAt:started };
            }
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
    let explicitly_requested =
        providers.is_some_and(|ids| ids.iter().any(|id| freepi::is_freepi_provider(id.as_str())));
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
    fn ultrafast_picker_id_is_scoped_to_the_physical_main_freepi_model() {
        let physical = "deepseek-v4.1-flash-1017-ultrafast";
        let picker = "deepseek-v4.1-flash-600tps";
        let legacy = "🔥🔥🔥 ultrafast";
        assert_eq!(picker_id(freepi::PROVIDER_ID, physical), picker);
        assert_eq!(picker_id(freepi::DEFENSE_PROVIDER_ID, physical), physical);
        assert_eq!(picker_id("personal", physical), physical);

        let model = object! {provider:freepi::PROVIDER_ID,id:physical};
        assert!(matches_id(&model, physical));
        assert!(matches_id(&model, picker));
        assert!(matches_id(&model, legacy));
        let defense = object! {provider:freepi::DEFENSE_PROVIDER_ID,id:physical};
        let personal = object! {provider:"personal",id:physical};
        assert!(!matches_id(&defense, picker));
        assert!(!matches_id(&personal, picker));
        assert!(!matches_id(&personal, legacy));
        let unrelated = object! {provider:freepi::PROVIDER_ID,id:"other-model"};
        assert!(!matches_id(&unrelated, picker));
    }

    #[test]
    fn offers_fusion_only_with_catalogued_physical_routes() {
        let mut info = api::ClientVersionResponse::default();
        let base = "https://api.freepi.ai";
        assert!(
            !split_catalog_models(base, &info)
                .0
                .iter()
                .any(|m| m["api"] == "pi-virtual")
        );
        info.models = api::parse_client_version(json::object! {
            models: [{id:"deepseek-v4-flash", name:"DeepSeek Flash", free:true}]
        })
        .models;
        let rows = split_catalog_models(base, &info).0;
        assert!(rows.iter().any(|m| m["api"] == "pi-virtual"
            && m["id"] == "fusion"
            && m["defaultModel"] == "deepseek-v4-flash"));
    }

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
                    vision: false,
                    healthy: None,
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
                    vision: false,
                    healthy: None,
                    prompt_cache: None,
                },
                api::CatalogModel {
                    id: "private/enclave".into(),
                    name: "Enclave".into(),
                    display_name: None,
                    section: Some("private".into()),
                    tier: Some("premium".into()),
                    access: None,
                    usage_x: None,
                    input_credits_per_mtok: None,
                    output_credits_per_mtok: None,
                    free: false,
                    note: None,
                    unavailable: false,
                    vision: false,
                    healthy: None,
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
                    vision: false,
                    healthy: None,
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
        // Neither plaintext route may claim a private model.
        assert!(main.iter().all(|m| m["id"] != "private/enclave"));
        assert!(defense.iter().all(|m| m["id"] != "private/enclave"));
        assert!(main[0]["promptCache"].is_null());
        assert!(main[0]["freepiCacheReports"].is_null());
    }

    #[test]
    fn context_window_for_mirrors_freepi_table_and_precedence() {
        // Slash-qualified request ids match on the segment after the last '/'.
        assert_eq!(context_window_for("deepseek/deepseek-v4-flash"), 850_000);
        assert_eq!(context_window_for("deepseek-v4-pro"), 850_000);
        assert_eq!(context_window_for("particle"), 850_000);
        assert_eq!(context_window_for("🧨 fusion"), 850_000);
        assert_eq!(context_window_for("savant-1.4"), 3_400_000);
        assert_eq!(context_window_for("solar-mini-4"), 445_000);
        assert_eq!(context_window_for("qwen3.7-flash"), 185_000);
        assert_eq!(context_window_for("gpt-6.3-astra"), 195_000);
        assert_eq!(context_window_for("gpt-oss-20b"), 131_072);
        assert_eq!(context_window_for("qwen4-35b-a3b-fp8-uncensored"), 131_072);
        // Exact table entries win over the deepseek-v4*-flash prefix rule.
        assert_eq!(
            context_window_for("deepseek-v4.1-flash-1017-ultrafast"),
            200_000
        );
        assert_eq!(context_window_for("deepseek-v4.1-flash-600tps"), 200_000);
        assert_eq!(context_window_for("abliterated-large-v2"), 200_000);
        // Unlisted deepseek-v4*-flash ids fall to the prefix exception at 850k.
        assert_eq!(context_window_for("deepseek-v4.1-flash-next"), 850_000);
        // Case-insensitive fallback after the exact lookup misses.
        assert_eq!(context_window_for("vendor/DeepSeek-V4-Flash"), 850_000);
        // Unknown models get the smallest seeded upstream window.
        assert_eq!(context_window_for("ling-3.0-tiny"), 262_144);
        assert_eq!(context_window_for("vendor/never-heard-of-it"), 262_144);
    }

    #[test]
    fn claude_5_6_models_get_the_large_window() {
        for id in ["anthropic/claude-opus-5.6", "anthropic/claude-sonnet-5.6"] {
            assert_eq!(context_window_for(id), CONTEXT_WINDOW, "{id}");
        }
    }

    #[test]
    fn catalog_model_json_advertises_image_input_only_when_vision() {
        let model = |vision: bool| api::CatalogModel {
            id: "glm-5.3-flash".into(),
            name: "GLM 5.3 Flash".into(),
            display_name: None,
            section: None,
            tier: None,
            access: None,
            usage_x: None,
            input_credits_per_mtok: None,
            output_credits_per_mtok: None,
            free: true,
            note: None,
            unavailable: false,
            vision,
            healthy: None,
            prompt_cache: None,
        };
        let entry =
            catalog_model_to_json(freepi::PROVIDER_ID, "https://api.freepi.ai", &model(true));
        let inputs: Vec<_> = entry["input"]
            .members()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(inputs, ["text", "image"]);
        let entry =
            catalog_model_to_json(freepi::PROVIDER_ID, "https://api.freepi.ai", &model(false));
        let inputs: Vec<_> = entry["input"]
            .members()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(inputs, ["text"]);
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
