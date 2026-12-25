//! Prices for models that Pi's catalog does not list yet, such as a new Fireworks router
//! added by hand. They come from models.dev, are read once a day, and only when a
//! configured model of a provider that charges has no price.

use crate::{Error, provider::Cancellation, resources};
use json::{JsonValue as Value, object};
use std::path::Path;

/// Where they are kept in `models-store.json`. No provider can have this name.
const KEY: &str = "typo:prices";
const URL: &str = "https://models.dev/api.json";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn their_name(provider: &str) -> &str {
    match provider {
        "fireworks" => "fireworks-ai",
        "together" => "togetherai",
        "vercel-ai-gateway" => "vercel",
        other => other,
    }
}

/// Whether neither the user, the built-in catalog nor Pi's says what `model` costs.
fn missing(provider: &str, id: &str, model: &Value, store: &Value) -> bool {
    model["cost"].is_null()
        && crate::footer::price_unknown(&format!("{provider}/{id}"))
        && !store[provider]["models"].members().any(|m| m["id"] == id && !m["cost"].is_null())
}

/// `(provider, id)` of configured models whose price nothing says.
fn unpriced(config: &Value, store: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (provider, cfg) in config["providers"].entries() {
        for model in cfg["models"].members() {
            let Some(id) = model["id"].as_str() else { continue };
            if missing(provider, id, model, store) {
                found.push((provider.to_owned(), id.to_owned()));
            }
        }
    }
    found
}

/// Typo's form of a models.dev price, or None when it has none.
fn price(list: &Value, provider: &str, id: &str) -> Option<Value> {
    let cost = &list[their_name(provider)]["models"][id]["cost"];
    let read = |key: &str| cost[key].as_f64().filter(|n| n.is_finite() && *n >= 0.);
    Some(object! {
        input: read("input")?,
        output: read("output")?,
        cacheRead: read("cache_read").unwrap_or(0.),
        cacheWrite: read("cache_write").unwrap_or(0.),
    })
}

/// Fill in the prices kept earlier.
pub(super) fn restore(store: &Value, config: &mut Value) {
    let known = &store[KEY]["models"];
    if !known.is_object() {
        return;
    }
    for (provider, cfg) in config["providers"].entries_mut() {
        for model in cfg["models"].members_mut() {
            let Some(id) = model["id"].as_str().map(str::to_owned) else { continue };
            let name = format!("{provider}/{id}");
            // A catalog that lists it by now knows better than this copy.
            if known[name.as_str()].is_object() && missing(provider, &id, model, store) {
                model["cost"] = known[name.as_str()].clone();
            }
        }
    }
}

/// Look up the missing prices. A model that is still not listed is asked for again tomorrow.
pub(super) fn refresh(dir: &Path, config: &Value, now: u64, cancel: &Cancellation) -> Result<(), Error> {
    let store = resources::config(dir, "models-store.json")?;
    let missing = unpriced(config, &store);
    let kept = &store[KEY];
    let fresh = kept["checkedAt"].as_u64().is_some_and(|at| now.saturating_sub(at) < DAY_MS);
    let asked = |(provider, id): &(String, String)| kept["models"].has_key(&format!("{provider}/{id}"));
    if missing.is_empty() || cancel.aborted() || fresh && missing.iter().all(asked) {
        return Ok(());
    }
    let (status, _, body) = super::remote_http::transfer(URL, None, cancel)?;
    if status != 200 {
        return Err(format!("The price list could not be read: {status}").into());
    }
    let list = json::parse(std::str::from_utf8(&body)?)?;
    let mut models = object! {};
    for (provider, id) in &missing {
        models[format!("{provider}/{id}")] = price(&list, provider, id).unwrap_or(Value::Null);
    }
    resources::update_json_if(
        dir,
        "models-store.json",
        || resources::config(dir, "models-store.json"),
        |store| {
            store[KEY] = object! {checkedAt: now, models: models};
            Ok(true)
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_added_by_hand_gets_its_price() {
        const ID: &str = "accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast";
        let mut config = object! {providers: {fireworks: {models: [{id: ID}, {id: "mine", cost: {input: 1, output: 2}}]}, "my-server": {models: [{id: "x"}]}}};
        assert_eq!(unpriced(&config, &Value::Null), [("fireworks".to_owned(), ID.to_owned())]);
        // The entry models.dev had on 2026-12-25.
        let mut list = object! {"fireworks-ai": {models: {}}};
        list["fireworks-ai"]["models"][ID] = object! {cost: {input: 0.375, output: 1.5, cache_read: 0.0075}};
        assert!(price(&list, "fireworks", "other").is_none());
        let mut store = object! {};
        store[KEY] = object! {models: {}};
        store[KEY]["models"][format!("fireworks/{ID}")] = price(&list, "fireworks", ID).unwrap();
        restore(&store, &mut config);
        let models = &config["providers"]["fireworks"]["models"];
        assert_eq!((models[0]["cost"]["input"].as_f64(), models[0]["cost"]["cacheRead"].as_f64()), (Some(0.375), Some(0.0075)));
        assert_eq!(models[1]["cost"]["input"], 1);
        store["fireworks"] = object! {models: [{id: ID, cost: {input: 9, output: 9}}]};
        let mut later = object! {providers: {fireworks: {models: [{id: ID}]}}};
        restore(&store, &mut later);
        assert!(later["providers"]["fireworks"]["models"][0]["cost"].is_null());
        assert!(config["providers"]["my-server"]["models"][0]["cost"].is_null());
    }
}
