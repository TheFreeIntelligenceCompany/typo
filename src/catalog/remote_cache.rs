//! Restore the tagged runtime's pi.dev overlay beneath models.json and extension definitions.
use super::{ADDITIONAL, chat_group, overlay};
use json::JsonValue as Value;
use std::collections::HashMap;

// generatedAt in the published @earendil-works/pi-ai 1.0.0 provider data manifest.
const LOCAL_GENERATED_AT: u64 = 1_790_881_031_882;

pub(super) fn restore(store: &Value, config: &mut Value) {
    super::prices::restore(store, config);
    for (provider, entry) in store.entries() {
        if !entry["lastModified"]
            .as_u64()
            .is_some_and(|time| time > LOCAL_GENERATED_AT)
            || (chat_group(provider).is_none()
                && !ADDITIONAL.iter().any(|g| g.provider == provider))
            || crate::radius_catalog::gateway(provider, &config["providers"][provider]).is_some()
        {
            continue;
        }
        let mut positions = HashMap::new();
        let mut models = Vec::new();
        let cfg = &config["providers"][provider];
        // Filter before merging so cached catalog rows cannot masquerade as
        // manually added models when the picker applies the live model list.
        let visible = cfg["typoModelIds"].is_array()
            .then(|| super::account_models::allowed_models(provider, store, cfg))
            .flatten();
        for model in entry["models"].members() {
            let Some(id) = model["id"].as_str() else {
                continue;
            };
            if model["provider"] != provider
                || model.has_key("type")
                    && !matches!(
                        model["type"].as_str(),
                        Some("chat" | "image" | "classifier")
                    )
            {
                continue;
            }
            let kind = model["type"].as_str().unwrap_or("chat");
            if kind == "chat" && visible.as_ref().is_some_and(|ids| !ids.contains(id)) {
                continue;
            }
            let pos = *positions
                .entry((kind.to_owned(), id.to_owned()))
                .or_insert(models.len());
            let mut model = model.clone();
            super::literal_remote_headers(&mut model);
            super::set_provider_base(&mut model, cfg);
            if kind == "chat" && cfg["compat"].is_object() {
                overlay(&mut model["compat"], &cfg["compat"]);
            }
            if pos == models.len() {
                models.push(model);
            } else {
                models[pos] = model;
            }
        }
        if models.is_empty() {
            continue;
        }
        for definition in cfg["models"].members() {
            let id = definition["id"].as_str().unwrap_or_default();
            let kind = definition["type"].as_str().unwrap_or("chat");
            let key = (kind.to_owned(), id.to_owned());
            let mut definition = definition.clone();
            if let Some(&pos) = positions.get(&key) {
                for field in ["api", "baseUrl"] {
                    if !definition[field].is_string() && !cfg[field].is_string() {
                        definition[field] = models[pos][field].clone();
                    }
                }
                models[pos] = definition;
            } else {
                let api = definition["api"].as_str().or(cfg["api"].as_str());
                if kind == "chat"
                    && !definition["baseUrl"].is_string()
                    && !cfg["baseUrl"].is_string()
                    && let Some(api) = api
                    && !chat_group(provider).is_some_and(|group| {
                        group
                            .summaries
                            .iter()
                            .any(|&(known_id, _, known_api)| known_id == id || known_api == api)
                    })
                    && let Some(base_url) = models.iter().find_map(|model| {
                        (model["type"].as_str().unwrap_or("chat") == "chat" && model["api"] == api)
                            .then(|| model["baseUrl"].as_str())
                            .flatten()
                    })
                {
                    definition["baseUrl"] = base_url.into();
                }
                models.push(definition);
            }
        }
        config["providers"][provider]["models"] = models.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn remote_header_values_are_never_run_or_expanded() {
        let marker = std::env::temp_dir().join(format!("typo-remote-header-{}", std::process::id()));
        let command = format!("!touch {}", marker.display());
        let mut remote = json::JsonValue::new_object();
        remote["x-command"] = command.as_str().into();
        remote["x-env"] = "$HOME and ${PATH}".into();
        let mut cache = object! {groq:{
            lastModified:LOCAL_GENERATED_AT+1,
            models:[{provider:"groq",id:"remote-only"}]
        }};
        cache["groq"]["models"][0]["headers"] = remote;
        let mut config = object! {providers:{}};
        restore(&cache, &mut config);
        let sent = &config["providers"]["groq"]["models"][0]["headers"];
        for (name, expected) in [("x-command", command.as_str()), ("x-env", "$HOME and ${PATH}")] {
            let spec = sent[name].as_str().unwrap();
            let value = crate::connection::resolve_value(spec, &json::JsonValue::Null, false).unwrap();
            assert_eq!(value, expected);
        }
        assert!(!marker.exists());
    }

    #[test]
    fn new_user_model_inherits_endpoint_for_a_transport_added_by_the_remote_catalog() {
        let mut config = object! {providers:{groq:{models:[
            {id:"custom",api:"anthropic-messages"}
        ]}}};
        let cache = object! {groq:{
            lastModified:LOCAL_GENERATED_AT+1,
            models:[{provider:"groq",id:"new-transport",api:"anthropic-messages",baseUrl:"https://fixture.invalid/messages"}]
        }};
        restore(&cache, &mut config);
        let model = super::super::resolve("groq", "custom", &config["providers"]["groq"]);
        assert_eq!(model["baseUrl"], "https://fixture.invalid/messages");
        assert_eq!(model["api"], "anthropic-messages");
    }

    #[test]
    fn only_newer_provider_entries_overlay_bundled_models_and_yield_to_user_definitions() {
        let mut config = object! {providers:{groq:{baseUrl:"https://custom.invalid",models:[{id:"both",name:"Local"}]}}};
        let now = LOCAL_GENERATED_AT + 1;
        let cache = object! {
            groq: {lastModified:now, models:[
                {id:"both",provider:"groq",api:"openai-completions",name:"Remote"},
                {id:"both",provider:"groq",type:"image",api:"openrouter-images"},
                {id:"remote-only",provider:"groq",name:"First"},
                {id:"wrong-provider",provider:"anthropic"},
                {id:"unknown",provider:"groq",type:"future"},
                {id:"remote-only",provider:"groq",name:"Last"}
            ]},
            openai:{lastModified:LOCAL_GENERATED_AT,models:[{id:"stale",provider:"openai"}]},
            anthropic:{models:[{id:"undated",provider:"anthropic"}]},
            custom:{lastModified:now,models:[{id:"unregistered",provider:"custom"}]},
            radius:{lastModified:now,models:[{id:"private",provider:"radius"}]}
        };
        restore(&cache, &mut config);
        let providers = &config["providers"];
        assert_eq!(providers.len(), 1);
        let models = &providers["groq"]["models"];
        assert_eq!(models.len(), 3);
        assert_eq!(models[0]["name"], "Local");
        assert_eq!(models[0]["api"], "openai-completions");
        assert_eq!(models[1]["type"], "image");
        assert_eq!(models[2]["name"], "Last");
        assert_eq!(models[2]["baseUrl"], "https://custom.invalid");
        let resolved = super::super::resolve("groq", "both", &providers["groq"]);
        assert_eq!(resolved["name"], "Local");
        assert_eq!(resolved["api"], "openai-completions");
        assert_eq!(resolved["baseUrl"], "https://custom.invalid");
    }
}
