//! Extra API keys for one provider, saved as `moreKeys` beside `key` in auth.json.
use super::{Agent, Args, Error, Value, resources};
use crate::connection::{extra_keys, key_count};
use std::path::Path;

const ABOUT: &str = "Extra keys share the work between them. They help when each key has its own request limit; keys of one account often share one.";

/// A provider with one saved key can have more, unless it must use exactly one.
pub(super) fn allowed(id: &str, keys: usize) -> bool {
    keys > 0
        && id != crate::timp::ID
        && id != crate::llama::ID
        && !crate::freepi::is_freepi_provider(id)
}

/// A saved key as a screen may show it: a variable's name, or the last four characters.
fn masked(spec: &str) -> String {
    if spec.starts_with('!') {
        return "from a command".into();
    }
    if let [name] = crate::connection::config_env_names(spec).as_slice()
        && (spec == format!("${name}") || spec == format!("${{{name}}}"))
    {
        return spec.to_owned();
    }
    let length = spec.chars().count();
    // Four characters would be too much of a short key.
    let tail: String = spec.chars().skip(if length < 12 { length } else { length - 4 }).collect();
    format!("••••{}", super::super::printable(&tail))
}

/// Append `key` under the credential lock. `false` when it is saved already.
fn append(dir: &Path, id: &str, key: &str) -> Result<bool, Error> {
    let mut added = false;
    resources::update_auth_json(dir, |doc| {
        let record = &mut doc[id];
        if key_count(record) == 0 || record["freepiByo"] == true || record.has_key("freepiIssuer") {
            return Err("The saved key changed. Reopen the provider to retry.".into());
        }
        let resolve = |spec: &str| crate::connection::resolve_value(spec, &record["env"], true).ok();
        let new = resolve(key);
        let saved = std::iter::once(&record["key"])
            .chain(record["moreKeys"].members())
            .filter_map(Value::as_str)
            .any(|spec| spec == key || new.is_some() && resolve(spec) == new);
        if saved {
            return Ok(false);
        }
        if !record["moreKeys"].is_array() {
            record["moreKeys"] = Value::new_array();
        }
        record["moreKeys"].push(key)?;
        added = true;
        Ok(true)
    })?;
    Ok(added)
}

/// Forget one extra key, found by what is saved rather than by its place in the list.
fn delete(dir: &Path, id: &str, spec: &str) -> Result<(), Error> {
    resources::update_auth_json(dir, |doc| {
        let record = &mut doc[id];
        let before = record["moreKeys"].len();
        let kept: Vec<Value> = record["moreKeys"].members().filter(|key| *key != spec).cloned().collect();
        if kept.len() == before {
            return Ok(false);
        }
        if kept.is_empty() {
            record.remove("moreKeys");
        } else {
            record["moreKeys"] = kept.into();
        }
        Ok(true)
    })?;
    Ok(())
}

/// Ask for one more key. Returns what happened, for the screen it goes back to.
pub(super) fn add(agent: &mut Agent, args: &Args, id: &str, name: &str) -> Result<String, Error> {
    let dir = resources::agent_dir()?;
    // Refused before a key is asked for: `/connect` and account sign-ins hold one credential.
    super::save::Saved::read(&dir, id)?.can_edit()?;
    let title = format!("Add another key · {name}");
    let providers = &agent.prompt_resources.providers;
    let Some((key, checked)) = super::read_checked_key(providers, &title, id, args.offline, ABOUT)? else {
        return Ok(String::new());
    };
    if !append(&dir, id, &key)? {
        return Ok(format!("That key is already saved for {name}. Nothing was changed."));
    }
    super::refresh_current_provider(agent, id)?;
    let count = key_count(&resources::auth_config(&dir)?[id]);
    let mut note = format!("Added a key for {name}. It now has {count} keys.");
    if !checked {
        note.push_str(&super::not_checked_for(&agent.prompt_resources.providers, id, args.offline)?);
    }
    Ok(note)
}

/// The extra keys, masked; choosing one removes it after asking.
pub(super) fn manage(agent: &mut Agent, id: &str, name: &str) -> Result<String, Error> {
    let dir = resources::agent_dir()?;
    let mut note = String::new();
    loop {
        let record = resources::auth_config(&dir)?[id].clone();
        let specs: Vec<String> = record["moreKeys"].members().filter_map(Value::as_str).map(str::to_owned).collect();
        if specs.is_empty() {
            return Ok(note);
        }
        let usable = extra_keys(&record);
        let labels: Vec<_> = specs
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                // Say so when a key is saved but not used: its variable is unset, or it repeats.
                let used = crate::connection::resolve_value(spec, &record["env"], true).is_ok_and(|key| usable.contains(&key));
                let unused = if used { "" } else { "   not used" };
                format!("Key {}   {}{unused}", index + 2, masked(spec))
            })
            .collect();
        let main = record["key"].as_str().map(masked).unwrap_or_default();
        let title = format!("Extra keys · {name}\nThe main key is {main}. Choose an extra key to remove it.");
        let title = match std::mem::take(&mut note) {
            done if done.is_empty() => title,
            done => format!("{title}\n{done}"),
        };
        let Some(index) = crate::session_picker::select_provider(&title, &labels, "")? else {
            return Ok(String::new());
        };
        let shown = masked(&specs[index]);
        if crate::session_picker::confirm(&format!(
            "Remove the {name} key {shown}? Typo forgets it. You can paste it again at any time."
        ))? {
            delete(&dir, id, &specs[index])?;
            super::refresh_current_provider(agent, id)?;
            note = format!("Removed the key {shown}.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_never_shown_whole() {
        assert_eq!(masked("made-up-key-0000wxyz"), "••••wxyz");
        assert_eq!(masked("short-key"), "••••");
        assert_eq!(masked("!cat secret-file"), "from a command");
        assert_eq!(masked("$MY_KEY"), "$MY_KEY");
        assert_eq!(masked("${MY_KEY}"), "${MY_KEY}");
        assert_eq!(masked("literal-$MY_KEY-tail"), "••••tail");
    }

    #[test]
    fn keys_are_added_once_and_removed_under_the_lock() {
        let dir = std::env::temp_dir().join(format!("typo-more-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let start = json::object! {groq: {type: "api_key", key: "made-up-main", unchecked: true}};
        std::fs::write(dir.join("auth.json"), start.dump()).unwrap();
        assert!(append(&dir, "groq", "made-up-two").unwrap());
        assert!(!append(&dir, "groq", "made-up-two").unwrap());
        assert!(!append(&dir, "groq", "made-up-main").unwrap());
        assert!(append(&dir, "groq", "made-up-three").unwrap());
        assert_eq!(extra_keys(&resources::auth_config(&dir).unwrap()["groq"]), ["made-up-two", "made-up-three"]);
        delete(&dir, "groq", "made-up-two").unwrap();
        delete(&dir, "groq", "made-up-three").unwrap();
        assert_eq!(resources::auth_config(&dir).unwrap(), start);
        assert!(append(&dir, "absent", "made-up").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
