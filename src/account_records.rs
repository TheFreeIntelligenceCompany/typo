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

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    // Made-up strings only.
    fn sign_in(name: &str) -> Value {
        object! {"type":"oauth",access:format!("access-{name}"),refresh:format!("refresh-{name}"),expires:1,accountId:format!("acct-{name}")}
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
