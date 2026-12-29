//! Import credentials from the configuration formats that predate auth.json.
use crate::{Error, resources};
use json::{JsonValue as Value, object};
use std::{fs, path::Path};

fn read(path: &Path) -> Result<Value, Error> {
    let text = String::from_utf8(resources::read_regular(path)?)?;
    Ok(json::parse(text.strip_prefix('\u{feff}').unwrap_or(&text))?)
}

fn entries(value: &Value) -> Vec<(String, Value)> {
    // JavaScript's `Object.entries` treats a string as indexable code units.
    if let Some(text) = value.as_str() {
        return text
            .encode_utf16()
            .enumerate()
            .map(|(index, unit)| {
                (
                    index.to_string(),
                    Value::String(String::from_utf16_lossy(&[unit])),
                )
            })
            .collect();
    }
    if let Value::Array(items) = value {
        return items
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value.clone()))
            .collect();
    }
    value
        .entries()
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect()
}

/// JavaScript enumerates canonical array-index keys first, in ascending order.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    if !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

fn js_object(mut entries: Vec<(String, Value)>) -> Value {
    let mut ordered = Vec::with_capacity(entries.len());
    let mut indices = Vec::new();
    let mut rest = Vec::new();
    for (index, entry) in entries.drain(..).enumerate() {
        match array_index(&entry.0) {
            Some(key) => indices.push((key, index, entry)),
            None => rest.push(entry),
        }
    }
    indices.sort_by_key(|(key, index, _)| (*key, *index));
    ordered.extend(indices.into_iter().map(|(_, _, entry)| entry));
    ordered.extend(rest);
    let mut object = Value::new_object();
    for (key, value) in ordered {
        let _ = object.insert(&key, value);
    }
    object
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
                    // `{type: "oauth", ...record}`; JSON enumerates index keys first.
                    let mut fields = vec![("type".to_owned(), "oauth".into())];
                    fields.extend(entries(&record));
                    auth.insert(&provider, js_object(fields))?;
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
            if !providers.is_empty() {
                *auth = js_object(
                    auth.entries()
                        .map(|(key, value)| (key.to_owned(), value.clone()))
                        .collect(),
                );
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
