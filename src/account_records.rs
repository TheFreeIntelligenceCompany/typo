//! Several sign-ins of one provider in auth.json, for example two ChatGPT accounts for Codex.
//!
//! The sign-in in use stays exactly where it always was, `auth[provider]`, so older versions of
//! Typo and Pi keep working with it. The others are parked beside it in
//! `auth["moreAccounts"][provider][<id>]`, by the id the account has in accounts.json. Older
//! versions list only records with a `type`, so they leave `moreAccounts` alone, also when they
//! refresh or replace the record in use. Which account the record in use belongs to is what
//! accounts.json says is active.
//!
//! These rules work on the parsed file; callers read it again and write it under the auth lock.
use crate::Error;
use json::JsonValue as Value;

pub(crate) const PARKED: &str = "moreAccounts";

fn parked<'a>(doc: &'a mut Value, provider: &str) -> &'a mut Value {
    if !doc[PARKED].is_object() {
        doc[PARKED] = Value::new_object();
    }
    if !doc[PARKED][provider].is_object() {
        doc[PARKED][provider] = Value::new_object();
    }
    &mut doc[PARKED][provider]
}

fn tidy(doc: &mut Value, provider: &str) {
    if doc[PARKED][provider].is_object() && doc[PARKED][provider].is_empty() {
        doc[PARKED].remove(provider);
    }
    if doc[PARKED].is_object() && doc[PARKED].is_empty() {
        doc.remove(PARKED);
    }
}

/// The sign-in of account `id`, wherever it is.
pub(crate) fn record<'a>(doc: &'a Value, provider: &str, id: &str, active: &str) -> &'a Value {
    if id == active { &doc[provider] } else { &doc[PARKED][provider][id] }
}

/// The ids of parked sign-ins.
pub(crate) fn parked_ids(doc: &Value, provider: &str) -> Vec<String> {
    doc[PARKED][provider].entries().filter(|(_, record)| record.is_object()).map(|(id, _)| id.to_owned()).collect()
}

/// The account in use becomes `to`: the record in use is parked under `from`, and `to`'s record
/// takes its place. Nothing changes when `to` has no sign-in.
pub(crate) fn switch(doc: &mut Value, provider: &str, from: &str, to: &str) -> Result<(), Error> {
    if from == to {
        return Ok(());
    }
    if !doc[PARKED][provider][to].is_object() {
        return Err("That account has no sign-in saved.".into());
    }
    let next = parked(doc, provider).remove(to);
    let previous = doc.remove(provider);
    if previous.is_object() {
        parked(doc, provider)[from] = previous;
    }
    doc[provider] = next;
    tidy(doc, provider);
    Ok(())
}

/// Saves a new sign-in for account `id` beside the others, or as the one in use when the
/// provider has none.
pub(crate) fn add(doc: &mut Value, provider: &str, id: &str, active: &str, sign_in: Value) {
    if id == active || !doc[provider].is_object() {
        doc[provider] = sign_in;
    } else {
        parked(doc, provider)[id] = sign_in;
    }
}

/// The account whose sign-in is for the same vendor account as `sign_in` (same `accountId`).
pub(crate) fn same_account(doc: &Value, provider: &str, active: &str, sign_in: &Value) -> Option<String> {
    let wanted = sign_in["accountId"].as_str().filter(|id| !id.is_empty())?;
    if doc[provider]["accountId"].as_str() == Some(wanted) {
        return Some(active.to_owned());
    }
    doc[PARKED][provider].entries().find(|(_, record)| record["accountId"].as_str() == Some(wanted)).map(|(id, _)| id.to_owned())
}

/// Writes a refreshed sign-in back to the record it came from, found by its id: in use or parked
/// now, whichever it is after a switch. Fields Typo does not know are kept. Returns false, and
/// writes nothing, when that record changed since it was read (another process refreshed it, or
/// it was signed in again or removed).
pub(crate) fn write_back(doc: &mut Value, provider: &str, id: &str, active: &str, before: &Value, next: &Value) -> bool {
    let target = if id == active { &mut doc[provider] } else { &mut doc[PARKED][provider][id] };
    if !target.is_object() || target != before {
        return false;
    }
    if provider == crate::plan_usage::CODEX {
        for (field, value) in next.entries() {
            target[field] = value.clone();
        }
    } else {
        // Other providers keep what their refresh gives, as always.
        *target = next.clone();
    }
    true
}

/// Removes account `id`'s sign-in only. When it is the one in use, a parked one takes its place
/// and its id is returned; with none left the provider is signed out, as before.
pub(crate) fn remove(doc: &mut Value, provider: &str, id: &str, active: &str) -> Option<String> {
    if id != active {
        if doc[PARKED][provider].is_object() {
            doc[PARKED][provider].remove(id);
        }
        tidy(doc, provider);
        return None;
    }
    doc.remove(provider);
    let next = parked_ids(doc, provider).into_iter().next()?;
    doc[provider] = parked(doc, provider).remove(&next);
    tidy(doc, provider);
    Some(next)
}

/// The account a request of this process uses: the one in use, except that a subagent keeps
/// the account that was in use at its first request for as long as it runs.
pub(crate) fn account_for_request(dir: &std::path::Path, provider: &str) -> String {
    use std::{collections::BTreeMap, sync::Mutex};
    static PINNED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    let in_use = crate::accounts::in_use_id(dir, provider);
    let subagent = std::env::var_os(crate::subagent::ENV_SUBAGENT_ID).is_some_and(|id| !id.is_empty());
    if !subagent || !crate::accounts::several(provider) {
        return in_use;
    }
    // The account its parent started it with, also when it is continued; else the one in use at
    // its first request.
    let mut pinned = PINNED.lock().unwrap_or_else(|e| e.into_inner());
    let from_parent = crate::accounts::pinned_here(dir, provider);
    pinned.entry(provider.to_owned()).or_insert_with(|| from_parent.unwrap_or(in_use)).clone()
}

/// A sign-in from `/login` for `provider`. The same vendor account as the one in use updates it
/// in place, as always; one of the parked accounts is updated and becomes the one in use; a new
/// one is added as another account and used, with the previous one parked. A record in use that
/// does not say which account it is is replaced, as before.
pub(crate) fn login(doc: &mut Value, provider: &str, accounts: &mut crate::accounts::Accounts, mut sign_in: Value) {
    let active = accounts.active.clone();
    crate::connection::keep_extra_keys(&doc[provider], &mut sign_in);
    let says_who = doc[provider]["accountId"].as_str().is_some_and(|id| !id.is_empty()) && sign_in["accountId"].is_string();
    if !doc[provider].is_object() || !says_who {
        doc[provider] = sign_in;
        return;
    }
    match same_account(doc, provider, &active, &sign_in) {
        Some(id) if id == active => doc[provider] = sign_in,
        Some(id) => {
            doc[PARKED][provider][id.as_str()] = sign_in;
            if switch(doc, provider, &active, &id).is_ok() {
                accounts.choose(&id);
            }
        }
        None => {
            let id = accounts.add("", None);
            let previous = doc.remove(provider);
            parked(doc, provider)[active.as_str()] = previous;
            doc[provider] = sign_in;
            accounts.choose(&id);
        }
    }
}

/// Whether account `id` of `provider` has a sign-in saved.
pub(crate) fn signed_in(dir: &std::path::Path, provider: &str, id: &str) -> bool {
    let active = crate::accounts::in_use_id(dir, provider);
    crate::resources::usable_auth_config(dir).is_ok_and(|auth| record(&auth, provider, id, &active)["access"].is_string())
}

/// The Codex account to offer when the one in use is at its limit.
pub(crate) fn codex_at_limit() -> Option<(String, Option<String>)> {
    let dir = crate::resources::agent_dir().ok()?;
    crate::accounts::other_account_at_limit(crate::plan_usage::CODEX, "Codex", |id| !signed_in(&dir, crate::plan_usage::CODEX, id))
}

/// Whether a failed Codex reply says the account in use reached its limit.
pub(crate) fn codex_limit(message: &str) -> bool {
    message.contains("You have hit your ChatGPT usage limit")
}

/// Makes account `to` of `provider` the one in use: its sign-in takes the place older versions
/// read, and accounts.json says so, both under the auth lock.
pub(crate) fn use_account(dir: &std::path::Path, provider: &str, to: &str) -> Result<(), Error> {
    crate::resources::update_auth_json(dir, |doc| {
        let mut accounts = crate::accounts::load(dir, provider, crate::accounts::FIRST_NAME);
        if accounts.active == to {
            return Ok(false);
        }
        switch(doc, provider, &accounts.active, to)?;
        accounts.choose(to);
        crate::accounts::save(dir, provider, &accounts)?;
        Ok(true)
    })?;
    crate::plan_usage::forget(provider);
    Ok(())
}

/// Saves a sign-in that succeeded beside the others. The same vendor account as one already
/// saved updates that one instead of adding a double. Returns its id and whether it is new.
pub(crate) fn add_sign_in(dir: &std::path::Path, provider: &str, sign_in: Value) -> Result<(String, bool), Error> {
    let mut added = (String::new(), false);
    crate::resources::update_auth_json(dir, |doc| {
        let mut accounts = crate::accounts::load(dir, provider, crate::accounts::FIRST_NAME);
        if !doc[provider].is_object() {
            // Signed out: this one is the sign-in in use, as with /login.
            doc[provider] = sign_in.clone();
            added = (accounts.active.clone(), false);
            return Ok(true);
        }
        match same_account(doc, provider, &accounts.active, &sign_in) {
            Some(id) => {
                let target = if id == accounts.active { &mut doc[provider] } else { &mut doc[PARKED][provider][id.as_str()] };
                for (field, value) in sign_in.entries() {
                    target[field] = value.clone();
                }
                added = (id, false);
            }
            None => {
                let id = accounts.add("", None);
                add(doc, provider, &id, &accounts.active, sign_in.clone());
                crate::accounts::save(dir, provider, &accounts)?;
                added = (id, true);
            }
        }
        Ok(true)
    })?;
    Ok(added)
}

/// Removes account `id`'s sign-in only; see [`remove`]. When the first account goes, the one
/// left in use takes its place as the first, so the record in use always has an entry.
pub(crate) fn remove_account(dir: &std::path::Path, provider: &str, id: &str) -> Result<(), Error> {
    crate::resources::update_auth_json(dir, |doc| {
        let mut accounts = crate::accounts::load(dir, provider, crate::accounts::FIRST_NAME);
        let active = accounts.active.clone();
        let next = remove(doc, provider, id, &active);
        if id != crate::accounts::FIRST {
            accounts.remove(id);
            if let Some(next) = &next {
                accounts.choose(next);
            }
        } else if let Some(heir) = if active == crate::accounts::FIRST { next } else { Some(active) } {
            let name = accounts.list.iter().find(|a| a.id == heir).map(|a| a.name.clone()).unwrap_or_default();
            accounts.remove(&heir);
            accounts.list[0].name = name;
            accounts.active = crate::accounts::FIRST.into();
        }
        crate::accounts::save(dir, provider, &accounts)?;
        Ok(true)
    })?;
    crate::plan_usage::forget(provider);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    // Made-up strings only.
    fn sign_in(name: &str) -> Value {
        object! {"type":"oauth",access:format!("access-{name}"),refresh:format!("refresh-{name}"),expires:1,accountId:format!("acct-{name}")}
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-records-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file(dir: &std::path::Path) -> Value {
        crate::resources::auth_config(dir).unwrap()
    }

    #[test]
    fn signing_in_switching_and_removing_keep_the_files_together() {
        let dir = temp("together");
        std::fs::write(dir.join("auth.json"), object! {"openai-codex":sign_in("one"),openai:{"type":"api_key",key:"k"}}.dump()).unwrap();
        let (two, new) = add_sign_in(&dir, "openai-codex", sign_in("two")).unwrap();
        assert!(new);
        // The same ChatGPT account again updates it, never a double.
        let mut again = sign_in("two");
        again["access"] = "access-two-again".into();
        assert_eq!(add_sign_in(&dir, "openai-codex", again).unwrap(), (two.clone(), false));
        assert_eq!(file(&dir)[PARKED]["openai-codex"][two.as_str()]["access"], "access-two-again");
        use_account(&dir, "openai-codex", &two).unwrap();
        assert_eq!(file(&dir)["openai-codex"]["access"], "access-two-again");
        assert_eq!(crate::accounts::in_use_id(&dir, "openai-codex"), two);
        // Removing the first, parked: the one in use becomes the first.
        remove_account(&dir, "openai-codex", crate::accounts::FIRST).unwrap();
        let accounts = crate::accounts::load(&dir, "openai-codex", "main");
        assert_eq!((accounts.list.len(), accounts.active.as_str()), (1, crate::accounts::FIRST));
        assert_eq!(file(&dir)["openai-codex"]["access"], "access-two-again");
        assert!(!file(&dir).has_key(PARKED));
        // The last one: signed out, other providers kept.
        remove_account(&dir, "openai-codex", crate::accounts::FIRST).unwrap();
        assert!(!file(&dir).has_key("openai-codex") && file(&dir)["openai"]["key"] == "k");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn login_never_replaces_another_account_silently() {
        let mut doc = object! {"openai-codex":sign_in("one")};
        let mut accounts = crate::accounts::Accounts::first_for_tests();
        // The same person: nothing visible changes.
        let mut again = sign_in("one");
        again["access"] = "access-one-new".into();
        login(&mut doc, "openai-codex", &mut accounts, again);
        assert_eq!((doc["openai-codex"]["access"].as_str(), accounts.list.len()), (Some("access-one-new"), 1));
        assert!(!doc.has_key(PARKED));
        // Someone new: added and used, the previous one parked.
        login(&mut doc, "openai-codex", &mut accounts, sign_in("two"));
        assert_eq!((accounts.list.len(), accounts.active.as_str()), (2, "a2"));
        assert_eq!(doc["openai-codex"]["accountId"], "acct-two");
        assert_eq!(doc[PARKED]["openai-codex"]["first"]["access"], "access-one-new");
        // A parked one: updated and used.
        let mut first = sign_in("one");
        first["access"] = "access-one-newer".into();
        login(&mut doc, "openai-codex", &mut accounts, first);
        assert_eq!((accounts.list.len(), accounts.active.as_str()), (2, "first"));
        assert_eq!(doc["openai-codex"]["access"], "access-one-newer");
        assert_eq!(doc[PARKED]["openai-codex"]["a2"]["accountId"], "acct-two");
        // A record that does not say who it is, as very old ones: replaced as before.
        let mut old = object! {"openai-codex":{"type":"oauth",access:"x",refresh:"y",expires:1}};
        let mut one = crate::accounts::Accounts::first_for_tests();
        login(&mut old, "openai-codex", &mut one, sign_in("three"));
        assert_eq!((old["openai-codex"]["accountId"].as_str(), one.list.len()), (Some("acct-three"), 1));
    }

    #[test]
    fn a_file_of_an_older_version_is_the_first_account_in_place() {
        let doc = object! {"openai-codex":sign_in("one"),openai:{"type":"api_key",key:"k"}};
        assert_eq!(record(&doc, "openai-codex", "first", "first")["access"], "access-one");
        assert!(parked_ids(&doc, "openai-codex").is_empty());
    }

    #[test]
    fn switching_keeps_the_one_in_use_where_older_versions_look() {
        let mut doc = object! {"openai-codex":sign_in("one")};
        add(&mut doc, "openai-codex", "a2", "first", sign_in("two"));
        assert_eq!(doc["openai-codex"]["access"], "access-one", "added beside, not in place");
        switch(&mut doc, "openai-codex", "first", "a2").unwrap();
        assert_eq!(doc["openai-codex"]["access"], "access-two");
        assert_eq!(doc[PARKED]["openai-codex"]["first"]["access"], "access-one");
        assert!(!doc[PARKED]["openai-codex"].has_key("a2"));
        assert!(switch(&mut doc, "openai-codex", "a2", "a9").is_err());
        switch(&mut doc, "openai-codex", "a2", "first").unwrap();
        assert_eq!(doc["openai-codex"]["access"], "access-one");
        assert_eq!(parked_ids(&doc, "openai-codex"), ["a2"]);
    }

    #[test]
    fn a_parked_account_is_refreshed_in_its_own_record() {
        let mut doc = object! {"openai-codex":sign_in("one")};
        add(&mut doc, "openai-codex", "a2", "first", sign_in("two"));
        doc[PARKED]["openai-codex"]["a2"]["note"] = "kept".into();
        let before = doc[PARKED]["openai-codex"]["a2"].clone();
        let next = object! {access:"access-two-new",expires:2};
        assert!(write_back(&mut doc, "openai-codex", "a2", "first", &before, &next));
        assert_eq!(doc[PARKED]["openai-codex"]["a2"]["access"], "access-two-new");
        assert_eq!(doc[PARKED]["openai-codex"]["a2"]["note"], "kept", "unknown fields are kept");
        assert_eq!(doc["openai-codex"], sign_in("one"), "the one in use is untouched");
    }

    #[test]
    fn a_switch_during_a_refresh_writes_to_where_the_record_went() {
        let mut doc = object! {"openai-codex":sign_in("one")};
        add(&mut doc, "openai-codex", "a2", "first", sign_in("two"));
        let before = doc["openai-codex"].clone();
        switch(&mut doc, "openai-codex", "first", "a2").unwrap();
        assert!(write_back(&mut doc, "openai-codex", "first", "a2", &before, &object! {access:"access-one-new"}));
        assert_eq!(doc[PARKED]["openai-codex"]["first"]["access"], "access-one-new");
        assert_eq!(doc["openai-codex"]["access"], "access-two");
    }

    #[test]
    fn two_writers_never_overwrite_each_other() {
        let mut doc = object! {"openai-codex":sign_in("one")};
        add(&mut doc, "openai-codex", "a2", "first", sign_in("two"));
        let (one, two) = (doc["openai-codex"].clone(), doc[PARKED]["openai-codex"]["a2"].clone());
        // Each process read the file again under the lock before writing its own record.
        assert!(write_back(&mut doc, "openai-codex", "first", "first", &one, &object! {access:"one-new"}));
        assert!(write_back(&mut doc, "openai-codex", "a2", "first", &two, &object! {access:"two-new"}));
        assert_eq!((doc["openai-codex"]["access"].as_str(), doc[PARKED]["openai-codex"]["a2"]["access"].as_str()), (Some("one-new"), Some("two-new")));
        // A refresh of what another process already rotated is not written.
        assert!(!write_back(&mut doc, "openai-codex", "a2", "first", &two, &object! {access:"stale"}));
        assert_eq!(doc[PARKED]["openai-codex"]["a2"]["access"], "two-new");
    }

    #[test]
    fn the_same_vendor_account_is_found_not_doubled() {
        let mut doc = object! {"openai-codex":sign_in("one")};
        add(&mut doc, "openai-codex", "a2", "first", sign_in("two"));
        assert_eq!(same_account(&doc, "openai-codex", "first", &sign_in("two")).as_deref(), Some("a2"));
        assert_eq!(same_account(&doc, "openai-codex", "first", &sign_in("one")).as_deref(), Some("first"));
        assert_eq!(same_account(&doc, "openai-codex", "first", &sign_in("three")), None);
    }

    #[test]
    fn removing_takes_only_that_sign_in() {
        let mut doc = object! {"openai-codex":sign_in("one"),openai:{"type":"api_key",key:"k"}};
        add(&mut doc, "openai-codex", "a2", "first", sign_in("two"));
        add(&mut doc, "openai-codex", "a3", "first", sign_in("three"));
        assert_eq!(remove(&mut doc, "openai-codex", "a3", "first"), None);
        assert_eq!(parked_ids(&doc, "openai-codex"), ["a2"]);
        // The one in use: another takes its place.
        assert_eq!(remove(&mut doc, "openai-codex", "first", "first").as_deref(), Some("a2"));
        assert_eq!(doc["openai-codex"]["access"], "access-two");
        assert!(!doc.has_key(PARKED));
        // The last one: signed out as before.
        assert_eq!(remove(&mut doc, "openai-codex", "a2", "a2"), None);
        assert!(!doc.has_key("openai-codex") && doc["openai"]["key"] == "k");
    }
}
