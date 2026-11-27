//! Import credentials from the configuration formats that predate auth.json.
use crate::{Error, resources};
use json::{JsonValue as Value, object};
use std::{fs, path::Path};

fn read(path: &Path) -> Result<Value, Error> {
    let text = fs::read_to_string(path)?;
    Ok(json::parse(text.strip_prefix('\u{feff}').unwrap_or(&text))?)
}

fn entries(value: &Value) -> Vec<(String, Value)> {
    if value.is_array() {
        value
            .members()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value.clone()))
            .collect()
    } else {
        value
            .entries()
            .map(|(key, value)| (key.to_owned(), value.clone()))
            .collect()
    }
}

pub(crate) fn migrate() -> Vec<String> {
    let Ok(agent) = resources::agent_dir() else {
        return Vec::new();
    };
    let auth_path = agent.join("auth.json");
    let oauth_path = agent.join("oauth.json");
    let settings_path = agent.join("settings.json");
    if auth_path.exists()
        || (!oauth_path.exists()
            && !read(&settings_path).is_ok_and(|settings| {
                settings["apiKeys"].is_object() || settings["apiKeys"].is_array()
            }))
    {
        return Vec::new();
    }

    let mut oauth = None;
    let mut api_keys = None;
    let mut providers = Vec::new();
    let result = resources::update_json_if(
        &agent,
        "auth.json",
        || Ok(Value::new_object()),
        |auth| {
            if auth_path.exists() {
                return Ok(false);
            }
            oauth = read(&oauth_path).ok().filter(|value| !value.is_null());
            if let Some(oauth) = &oauth {
                for (provider, record) in entries(oauth) {
                    let mut credential = object! {type: "oauth"};
                    for (key, value) in entries(&record) {
                        credential.insert(&key, value)?;
                    }
                    auth.insert(&provider, credential)?;
                    providers.push(provider);
                }
            }
            api_keys = read(&settings_path)
                .ok()
                .map(|mut settings| settings.remove("apiKeys"))
                .filter(|keys| keys.is_object() || keys.is_array());
            if let Some(keys) = &api_keys {
                for (provider, key) in entries(keys) {
                    if key.is_string() && !auth.has_key(&provider) {
                        auth.insert(&provider, object! {type: "api_key", key: key})?;
                        providers.push(provider);
                    }
                }
            }
            Ok(!providers.is_empty())
        },
    );
    // Publish auth.json before removing any credentials from the old locations.
    if result.is_err() {
        return Vec::new();
    }
    if let Some(oauth) = oauth
        && read(&oauth_path).is_ok_and(|current| current == oauth)
    {
        let _ = fs::rename(&oauth_path, agent.join("oauth.json.migrated"));
    }
    if let Some(keys) = api_keys {
        let _ = resources::update_json_if(
            &agent,
            "settings.json",
            || read(&settings_path),
            |settings| {
                if settings["apiKeys"] != keys {
                    return Ok(false);
                }
                settings.remove("apiKeys");
                Ok(true)
            },
        );
    }
    providers
}
