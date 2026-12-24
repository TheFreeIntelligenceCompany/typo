//! Publish the endpoint, models and API key only after the final selection.
use super::{Error, Value, catalog, endpoint::Endpoint, object, resources};
use std::{collections::HashSet, path::Path};

pub(super) struct Saved {
    pub provider: Value,
    pub auth: Value,
}

impl Saved {
    pub fn read(dir: &Path, id: &str) -> Result<Self, Error> {
        let auth = resources::auth_config(dir)?[id].clone();
        if crate::freepi::is_freepi_provider(id)
            || crate::freepi::credentials::is_account_mirror(dir, &auth)
        {
            return Err("Use /login free-pi to manage this FreePi account.".into());
        }
        Ok(Self {
            provider: resources::config(dir, "models.json")?["providers"][id].clone(),
            auth,
        })
    }

    pub fn can_edit(&self) -> Result<(), Error> {
        if self.auth.has_key("freepiIssuer") {
            return Err("Use /login free-pi to manage this FreePi account.".into());
        }
        if self.auth["freepiByo"] == true {
            return Err("This key is managed by /connect. Use /connect to replace it.".into());
        }
        if !self.auth.is_null() && self.auth["type"] != "api_key" && !crate::connection::is_retired_claude_login(&self.auth) {
            return Err("This provider has an account sign-in. Use /login to reconnect or /logout before adding a key.".into());
        }
        Ok(())
    }

    /// Only reuse a saved key at its configured endpoint. A fresh key is
    /// required when adding a separate server under another provider ID.
    pub fn key(&self, endpoint: &Endpoint) -> Option<String> {
        self.can_edit().ok()?;
        if crate::freepi::is_freepi_provider(&endpoint.id) {
            return None;
        }
        let matches = match self.provider["baseUrl"].as_str() {
            Some(base) => base.trim_end_matches('/') == endpoint.base,
            None => super::endpoint::builtin(&endpoint.id).is_some_and(|known| {
                known.id == endpoint.id
                    && (known.base == endpoint.base
                        || super::endpoint::with_api(&known, endpoint.api).base == endpoint.base)
            }),
        };
        if !matches {
            return None;
        }
        // Follow the same ownership order as connection::stored_token. A
        // discovery request must never start a credential command or copy
        // the resolved value back into either configuration file.
        let spec = if self.auth.is_null() {
            if self.provider["typoSetup"] == true && self.provider["apiKey"] == "local" {
                return None;
            }
            self.provider["apiKey"].as_str()
        } else {
            self.auth["key"].as_str()
        };
        let key = match spec {
            Some(value) if value.starts_with('!') => return None,
            Some(value) => crate::connection::resolve_value(value, &self.auth["env"], true).ok()?,
            None => std::env::var(catalog::env_name(&endpoint.id)?).ok()?,
        };
        (!key.is_empty() && !key.contains(['\r', '\n', '\0'])).then_some(key)
    }

    pub fn entry(
        &self,
        endpoint: &Endpoint,
        new_key: Option<&str>,
        models: &[catalog::DiscoveredModel],
        manual: Option<&str>,
    ) -> Value {
        let mut entry = if self.provider.is_object() {
            self.provider.clone()
        } else {
            Value::new_object()
        };
        entry["typoSetup"] = true.into();
        entry["baseUrl"] = endpoint.base.as_str().into();
        // Writing a protocol into a plain override of a built-in provider would
        // apply it to every model added later.
        if !self.provider["baseUrl"].is_string()
            || self.provider["api"].is_string()
            || super::setup::shown_native_api(&endpoint.id) != Some(endpoint.api)
        {
            entry["api"] = endpoint.api.into();
        }
        // Every OpenAI-compatible server takes text as a string; some fail on a list of parts.
        if (!self.provider.is_object() || self.provider["typoSetup"] == true)
            && !entry["compat"].has_key("requiresStringContent")
            && endpoint.api == "openai-completions"
            && catalog::provider(&endpoint.id).is_none()
        {
            entry["compat"]["requiresStringContent"] = true.into();
        }
        if new_key.is_some() {
            if entry["apiKey"] == "local" {
                entry.remove("apiKey");
            }
        } else if self.auth.is_null()
            && self.provider.is_null()
            && catalog::env_name(&endpoint.id).is_none()
        {
            // Only a new keyless endpoint needs a placeholder. An existing or
            // built-in provider may depend on environment-based credentials.
            entry["apiKey"] = "local".into();
        }
        // Keep every manual definition, including capabilities and overrides,
        // across refreshes. An unsuccessful list request never drops a model.
        let mut defs: Vec<_> = entry["models"]
            .members()
            .filter(|model| models.is_empty() || model["typoDiscovered"] != true)
            .cloned()
            .collect();
        let mut known: HashSet<_> = defs
            .iter()
            .filter(|m| m["type"].as_str().unwrap_or("chat") == "chat")
            .filter_map(|m| m["id"].as_str().map(str::to_owned))
            .collect();
        let builtin = catalog::provider(&endpoint.id);
        if let Some(id) = manual
            && known.insert(id.to_owned())
        {
            // A bundled model's transport, headers or vendor URL must never
            // supersede the endpoint the user just confirmed.
            let mut manual = object! { id: id, name: id };
            if let Some(model) = builtin.and_then(|group| group.get(id)) {
                for field in [
                    "name",
                    "cost",
                    "contextWindow",
                    "maxTokens",
                    "input",
                    "reasoning",
                ] {
                    if model.has_key(field) {
                        manual[field] = model[field].clone();
                    }
                }
            }
            defs.push(manual);
        }
        // Keep the live list separate from bundled definitions so filtering
        // does not erase native capabilities, pricing or hand-edited models.
        if let Some(builtin) = builtin {
            if !models.is_empty() {
                entry["typoModelsAt"] = crate::session::millis().into();
                entry["typoModelIds"] = models
                    .iter()
                    .map(|model| model.id.as_str())
                    .collect::<Vec<_>>()
                    .into();
            }
            known.extend(builtin.keys().cloned());
        }
        for model in models {
            if !known.insert(model.id.clone()) {
                continue;
            }
            let mut def = object! {
                id: model.id.as_str(),
                name: model.name.as_deref().unwrap_or(&model.id),
                typoDiscovered: true
            };
            if let Some(n) = model
                .context_window
                .filter(|n| (1..=u32::MAX as u64).contains(n))
            {
                def["contextWindow"] = n.into();
            }
            if let Some(n) = model
                .max_tokens
                .filter(|n| (1..=u32::MAX as u64).contains(n))
            {
                def["maxTokens"] = n.into();
            }
            defs.push(def);
        }
        entry["models"] = defs.into();
        entry
    }

    /// Hold the credential lock through both writes. Compare the selected
    /// record again after the network wait, including when just re-listing.
    pub fn publish(
        &self,
        dir: &Path,
        id: &str,
        key: Option<&str>,
        entry: Option<Value>,
    ) -> Result<(), Error> {
        self.can_edit()?;
        if let Some(next) = &entry
            && let Some(previous) = self.provider["baseUrl"].as_str()
            && next["baseUrl"] != previous.trim_end_matches('/')
        {
            return Err("Use a different provider name for a new endpoint.".into());
        }
        let (path, lock) = resources::lock_auth_json(dir, || false)?;
        let auth = resources::auth_config(dir)?;
        if !auth.is_object() || auth[id] != self.auth {
            return Err("Credentials changed during setup. Reopen the provider to retry.".into());
        }
        let write_auth = |doc: &Value| {
            resources::update_json_if_locked(
                &lock,
                &path,
                "auth.json",
                || Ok(doc.clone()),
                |_| Ok(true),
            )
        };
        let mut wrote_key = false;
        let result = resources::update_json_if(
            dir,
            "models.json",
            || resources::config(dir, "models.json"),
            |models| {
                if models["providers"][id] != self.provider {
                    return Err("Provider changed during setup. Reopen it to retry.".into());
                }
                let changed = entry.as_ref().is_some_and(|value| *value != self.provider);
                if changed && let Some(value) = entry {
                    if models["providers"].is_null() {
                        models["providers"] = Value::new_object();
                    }
                    models["providers"][id] = value;
                    crate::model_config::parse(&models.dump(), &dir.join("models.json"))?;
                }
                if let Some(key) = key {
                    let mut next = auth.clone();
                    // A retired Claude sign-in would otherwise keep its type and hide the key.
                    if !next[id].is_object() || crate::connection::is_retired_claude_login(&next[id]) {
                        next[id] = object! {type:"api_key"};
                    }
                    next[id]["key"] = key.into();
                    write_auth(&next)?;
                    wrote_key = true;
                }
                Ok(changed)
            },
        );
        if result.is_err() && wrote_key {
            write_auth(&auth).map_err(
                |_| "Failed to save models and restore the previous key. Check /provider key.",
            )?;
        }
        result.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_key_replaces_a_retired_claude_sign_in() {
        let dir = std::env::temp_dir().join(format!("typo-retired-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let login = object! {"type":"oauth",access:"sk-ant-oat01-x",refresh:"r"};
        std::fs::write(dir.join("auth.json"), object! {anthropic:login.clone()}.dump()).unwrap();
        let saved = Saved { provider: Value::Null, auth: login };
        saved.publish(&dir, "anthropic", Some("sk-ant-api03-x"), None).unwrap();
        let auth = resources::auth_config(&dir).unwrap();
        assert_eq!(auth["anthropic"], object! {"type":"api_key",key:"sk-ant-api03-x"});
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refreshing_preserves_manual_models_and_drops_only_prior_discovery() {
        let endpoint = super::super::endpoint::parse("localhost:11434").unwrap();
        let initial = Saved {
            provider: object! {
                apiKey: "local",
                models: [{id: "a", name: "Manual", contextWindow: 4096}, {id: "b", typoDiscovered: true}],
                modelOverrides: {a:{reasoning:true}}
            },
            auth: Value::Null,
        };
        let manual = initial.entry(&endpoint, None, &[], Some("c"));
        assert_eq!(manual["models"].len(), 3);
        let models = ["a", "c"].map(|id| catalog::DiscoveredModel {
            id: id.into(),
            name: None,
            context_window: Some(8192),
            max_tokens: None, cost: None });
        let updated = initial.entry(&endpoint, None, &models, None);
        assert_eq!(updated["models"].len(), 2);
        assert_eq!(updated["models"][0]["name"], "Manual");
        assert_eq!(updated["models"][0]["contextWindow"], 4096);
        assert_eq!(updated["models"][1]["id"], "c");
        assert_eq!(updated["modelOverrides"]["a"]["reasoning"], true);
        crate::model_config::parse(
            &object! {providers:{ollama:updated}}.dump(),
            Path::new("models.json"),
        )
        .unwrap();
    }

    #[test]
    fn native_discovery_keeps_the_catalog_metadata_and_the_exact_live_list() {
        let ep = super::super::endpoint::builtin("fireworks").unwrap();
        let bundled = catalog::provider(&ep.id).unwrap();
        let (id, original) = bundled.first_key_value().unwrap();
        let found = catalog::DiscoveredModel {
            id: id.clone(),
            name: None,
            context_window: None,
            max_tokens: None, cost: None };
        let saved = Saved {
            provider: Value::Null,
            auth: Value::Null,
        };
        let entry = saved.entry(&ep, None, &[found], None);
        assert_eq!(entry["typoModelIds"].len(), 1);
        assert_eq!(entry["typoModelIds"][0], id.as_str());
        assert!(entry["models"].is_empty());
        let resolved = catalog::resolve(&ep.id, id, &entry);
        for key in ["cost", "contextWindow", "name", "input"] {
            assert_eq!(resolved[key], original[key]);
        }
        crate::model_config::parse(
            &object! {providers:{fireworks:entry}}.dump(),
            Path::new("models.json"),
        )
        .unwrap();
    }

    #[test]
    fn refresh_uses_endpoint_configuration_without_storing_another_key() {
        let endpoint = super::super::endpoint::parse("127.0.0.1:40471/v1").unwrap();
        let mut saved = Saved {
            provider: object! {baseUrl:endpoint.base.as_str(), apiKey:"configured"},
            auth: Value::Null,
        };
        assert_eq!(saved.key(&endpoint).as_deref(), Some("configured"));
        saved.auth = object! {type:"api_key", key:"$LOCAL_INPUT", env:{LOCAL_INPUT:"stored"}};
        assert_eq!(saved.key(&endpoint).as_deref(), Some("stored"));
        let other = super::super::endpoint::parse("127.0.0.1:40472/v1").unwrap();
        assert!(saved.key(&other).is_none());
    }

    #[test]
    fn messages_url_keeps_the_version_for_fireworks_chat_models() {
        let endpoint =
            super::super::endpoint::parse("https://api.fireworks.ai/inference/v1/messages")
                .unwrap();
        assert_eq!(endpoint.id, "fireworks");
        let saved = Saved {
            provider: Value::Null,
            auth: Value::Null,
        };
        let entry = saved.entry(&endpoint, None, &[], None);
        let mut protocols = HashSet::new();
        for (id, original) in catalog::provider("fireworks").unwrap() {
            let resolved = catalog::resolve("fireworks", id, &entry);
            assert_eq!(resolved["baseUrl"], original["baseUrl"], "{id}");
            protocols.insert(original["api"].as_str().unwrap());
        }
        assert!(protocols.contains("anthropic-messages"));
        assert!(protocols.contains("openai-completions"));
    }

    #[test]
    fn refresh_skips_unresolved_keys_commands_and_other_endpoints() {
        let ep = super::super::endpoint::builtin("fireworks").unwrap();
        let mut saved = Saved {
            provider: object! {baseUrl:ep.base.as_str()},
            auth: object! {type:"api_key", key:"$NOT_A_LITERAL"},
        };
        assert!(saved.key(&ep).is_none());
        saved.auth["key"] = "!do-not-execute".into();
        assert!(saved.key(&ep).is_none());
        saved.auth["key"] = "invalid\nvalue".into();
        assert!(saved.key(&ep).is_none());
        saved.auth["key"] = "literal".into();
        assert!(saved.key(&ep).is_some());
        let other = Endpoint {
            base: "http://127.0.0.1:40471/v1".into(),
            ..ep
        };
        assert!(saved.key(&other).is_none());
    }

    #[test]
    fn changing_credentials_in_another_window_prevents_publishing_either_file() {
        let dir = std::env::temp_dir().join(format!("typo-provider-store-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let result = std::panic::catch_unwind(|| {
            let before = Saved::read(&dir, "local").unwrap();
            let endpoint = super::super::endpoint::parse("127.0.0.1:40471/v1").unwrap();
            let entry = before.entry(&endpoint, None, &[], Some("stories260K"));
            let changed = object! {type:"api_key", key:"$CURRENT"};
            resources::update_json(&dir, "auth.json", |doc| {
                doc["local"] = changed.clone();
                Ok(())
            })
            .unwrap();
            assert!(before.publish(&dir, "local", None, Some(entry)).is_err());
            assert_eq!(resources::auth_config(&dir).unwrap()["local"], changed);
            assert!(!dir.join("models.json").exists());
        });
        std::fs::remove_dir_all(&dir).unwrap();
        result.unwrap();
    }

    #[test]
    fn manual_native_ids_keep_the_confirmed_proxy_and_environment_auth() {
        let ep = Endpoint {
            base: "http://127.0.0.1:40471/v1".into(),
            ..super::super::endpoint::builtin("openai").unwrap()
        };
        let saved = Saved {
            provider: object! {baseUrl: ep.base.as_str()},
            auth: Value::Null,
        };
        let entry = saved.entry(&ep, None, &[], Some("gpt-4"));
        let resolved = catalog::resolve("openai", "gpt-4", &entry);
        assert_eq!(resolved["baseUrl"], ep.base.as_str());
        assert_eq!(resolved["api"], ep.api);
        assert!(!entry.has_key("apiKey"));
    }

    #[test]
    fn native_key_repairs_keep_model_specific_endpoint_formats() {
        for provider in ["fireworks", "openrouter"] {
            let ep = super::super::endpoint::builtin(provider).unwrap();
            let saved = Saved {
                provider: Value::Null,
                auth: Value::Null,
            };
            let entry = saved.entry(&ep, Some(""), &[], None);
            let models = catalog::provider(provider).unwrap();
            for (id, original) in models {
                let model = catalog::resolve(provider, id, &entry);
                assert_eq!(model["api"], original["api"], "{provider}/{id}");
                assert_eq!(model["baseUrl"], original["baseUrl"], "{provider}/{id}");
            }
        }
    }

    #[test]
    fn ordinary_key_setup_preserves_connected_and_account_credentials() {
        for auth in [
            object! {type:"oauth"},
            object! {type:"api_key", freepiByo:true},
            object! {type:"api_key", freepiIssuer:crate::freepi::DEFAULT_BASE_URL},
        ] {
            assert!(
                Saved {
                    provider: Value::Null,
                    auth
                }
                .can_edit()
                .is_err()
            );
        }
    }
}
