//! Restore and refresh Radius gateway catalogs alongside user model configuration.
use crate::{Error, catalog::ProviderRegistrations, resources};
use json::{JsonValue as Value, object};
use std::{collections::BTreeMap, io::Write, path::Path, process::Stdio};

pub(crate) fn gateway<'a>(provider: &str, cfg: &'a Value) -> Option<&'a str> {
    if cfg["oauth"] == "radius"
        && let Some(url) = cfg["baseUrl"].as_str()
    {
        let normalized = url.trim_end_matches('/');
        Some(normalized.strip_suffix("/v1").unwrap_or(normalized))
    } else {
        (provider == "radius").then_some("https://radius.pi.dev")
    }
}
fn gateways(config: &Value) -> BTreeMap<String, String> {
    let providers = &config["providers"];
    std::iter::once("radius")
        .chain(providers.entries().map(|(id, _)| id))
        .filter_map(|id| gateway(id, &providers[id]).map(|url| (id.into(), url.into())))
        .collect()
}
fn models(provider: &str, config: &Value) -> Result<Vec<Value>, Error> {
    let base = config["baseUrl"]
        .as_str()
        .ok_or("Invalid Radius config baseUrl")?;
    if !config["models"].is_array() {
        return Err("Invalid Radius config models".into());
    }
    Ok(config["models"]
        .members()
        .filter(|m| {
            m["id"].is_string()
                && m["name"].is_string()
                && m["reasoning"].is_boolean()
                && m["input"].is_array()
                && m["cost"].is_object()
                && m["contextWindow"].is_number()
                && m["maxTokens"].is_number()
        })
        .map(|m| {
            let mut model = m.clone();
            model["api"] = "pi-messages".into();
            model["provider"] = provider.into();
            model["baseUrl"] = base.into();
            model
        })
        .collect())
}

pub(crate) fn restore(dir: &Path, store: &Value, config: &mut Value) -> Result<(), Error> {
    let auth = resources::auth_config(dir)?;
    for (id, _) in gateways(config) {
        let saved = &store[&id];
        let legacy = &auth[&id]["gatewayConfig"];
        let mut cached = if saved.is_object() {
            saved["models"]
                .members()
                .filter(|m| m["provider"] == id.as_str() && m["id"].is_string())
                .cloned()
                .collect()
        } else if auth[&id]["type"] == "oauth" && legacy.is_object() {
            models(&id, legacy).unwrap_or_default()
        } else {
            Vec::new()
        };
        if cached.is_empty() {
            continue;
        }
        let cfg = &mut config["providers"][&id];
        let base = cfg["baseUrl"].clone();
        cached.retain(|m| !cfg["models"].members().any(|d| d["id"] == m["id"]));
        for m in &mut cached {
            if base.is_string() {
                m["baseUrl"] = base.clone();
            }
        }
        cached.extend(cfg["models"].members().cloned());
        cfg["models"] = cached.into();
    }
    Ok(())
}

fn refresh(
    dir: &Path,
    provider: &str,
    gateway: &str,
    key: &str,
    cancel: Option<&crate::provider::Cancellation>,
    started: u64,
    timeout: std::time::Duration,
) -> Result<(), Error> {
    if key.contains(['\r', '\n', '\0']) {
        return Err("Invalid Radius authorization header".into());
    }
    let url = if gateway.contains("://") {
        url::Url::parse(gateway)?
    } else {
        url::Url::parse(&format!("https://{gateway}"))?
    }
    .join("/v1/config")?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err("Invalid Radius gateway scheme".into());
    }
    let mut child = crate::process_env::command("curl")
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--max-time",
            &format!("{:.3}", timeout.as_secs_f64().max(0.001)),
            "--config",
            "-",
            url.as_str(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or("Missing Radius config transport input")?;
    let headers = format!(
        "header = \"accept: application/json\"\nheader = {}\n",
        crate::provider::config_value(&format!("Authorization: Bearer {key}"))
    );
    let written = input.write_all(headers.as_bytes());
    drop(input);
    let response = crate::catalog::refresh_output(child, cancel)?;
    written?;
    if !response.status.success() {
        return Err("Could not load Radius config".into());
    }
    let models = models(
        provider,
        &json::parse(std::str::from_utf8(&response.stdout)?)?,
    )?;
    resources::update_json(dir, "models-store.json", |store| {
        if !cancel.is_some_and(|c| c.aborted())
            && store[provider]["checkedAt"]
                .as_u64()
                .is_none_or(|time| time <= started)
        {
            store[provider] = object! {models:models,checkedAt:started};
        }
        Ok(())
    })?;
    Ok(())
}

pub(crate) fn refresh_scoped(
    dir: &Path,
    providers: Option<&[String]>,
    registry: &ProviderRegistrations,
    cancel: &crate::provider::Cancellation,
) -> Result<BTreeMap<String, String>, Error> {
    let mut errors = BTreeMap::new();
    let config = registry.disk_config(dir);
    let gateways = gateways(&config);
    let selected: Vec<_> = gateways
        .into_iter()
        .filter(|(id, _)| providers.is_none_or(|ids| ids.contains(id)))
        .collect();
    if selected.is_empty() || cancel.aborted() {
        return Ok(errors);
    }
    for (id, gateway) in selected {
        if cancel.aborted() {
            break;
        }
        let attempt = || -> Result<(), Error> {
            let started = crate::session::millis();
            let Some(key) = crate::connection::stored_token(
                &id,
                registry,
                Some(crate::extensions::oauth::Validity::new(0)),
                cancel,
            )?
            else {
                return Ok(());
            };
            if cancel.aborted() {
                return Ok(());
            }
            refresh(
                dir,
                &id,
                &gateway,
                &key,
                Some(cancel),
                started,
                std::time::Duration::from_secs(15),
            )
        };
        if let Err(error) = attempt()
            && !cancel.aborted()
        {
            errors.insert(id, error.to_string());
        }
    }
    Ok(errors)
}

pub(crate) fn refresh_background(
    registry: &ProviderRegistrations,
    only: Option<&str>,
    offline: bool,
) {
    if crate::resources::offline(offline) {
        return;
    }
    let registry = registry.clone();
    let selected = only.map(str::to_owned);
    let _ = std::thread::Builder::new()
        .name("radius-models".into())
        .spawn(move || {
            let Ok(dir) = resources::agent_dir() else {
                return;
            };
            let Ok(config) = resources::config(&dir, "models.json") else {
                return;
            };
            for (id, gateway) in gateways(&config) {
                if selected.as_ref().is_some_and(|s| s != &id)
                    || !registry.matches(&id, &Value::Null)
                {
                    continue;
                }
                let started = crate::session::millis();
                if let Ok(Some(key)) = crate::connection::provider_key(&id, &registry) {
                    let _ = refresh(
                        &dir,
                        &id,
                        &gateway,
                        &key,
                        None,
                        started,
                        std::time::Duration::from_secs(15),
                    );
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_filters_by_provider_and_preserves_user_definitions() {
        let dir = std::env::temp_dir().join(format!("pi-radius-restore-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let model = object! {id:"fast",name:"Fast",reasoning:false,input:["text"],cost:{},contextWindow:8192,maxTokens:1000};
        let mut disk = model.clone();
        disk["provider"] = "radius".into();
        disk["baseUrl"] = "https://store.test/v1".into();
        disk["api"] = "pi-messages".into();
        let mut foreign = disk.clone();
        foreign["provider"] = "different".into();
        foreign["id"] = "ignore".into();
        let cached = object! {radius:{models:[disk,foreign]}};
        std::fs::write(dir.join("models-store.json"), cached.dump()).unwrap();
        std::fs::write(dir.join("auth.json"),object!{team:{ "type":"oauth", gatewayConfig:{baseUrl:"https://team.test/v1",models:[model.clone(),object!{id:"invalid"}]}}}.dump()).unwrap();
        let mut config = object! {providers:{team:{oauth:"radius",baseUrl:"https://team.test/v1",models:[{id:"override",name:"user"}]}}};
        restore(&dir, &cached, &mut config).unwrap();
        assert_eq!(config["providers"]["radius"]["models"].len(), 1);
        assert_eq!(config["providers"]["team"]["models"].len(), 2);
        let fast = crate::catalog::resolve("team", "fast", &config["providers"]["team"]);
        assert_eq!(fast["api"], "pi-messages");
        assert_eq!(fast["baseUrl"], "https://team.test/v1");
        assert_eq!(fast["contextWindow"], 8192);
        assert_eq!(
            crate::catalog::resolve(
                "team",
                "balanced",
                &object! {oauth:"radius",baseUrl:"https://radius.pi.dev/v1"}
            )["name"],
            "Balanced"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("models-store.json")).unwrap(),
            cached.dump()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
