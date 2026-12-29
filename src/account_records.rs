//! Several sign-ins of one provider in auth.json, for example two ChatGPT accounts for Codex.
//!
//! auth.json alone is the truth, so every change is one atomic write under the auth lock. The
//! sign-in in use stays exactly where it always was, `auth[provider]`, so older versions of Typo
//! and Pi keep working with it. Beside it, `auth["moreAccounts"][provider]` holds
//! `inUse` (the id, name and identity of the account whose sign-in that is) and `parked` (the
//! other accounts by id, each with its name, identity and sign-in). Older versions list only
//! records with a `type`, so they leave `moreAccounts` alone.
//!
//! An identity is the ChatGPT workspace and user a sign-in's token names; it is not secret. It
//! decides which saved account a sign-in belongs to. When it cannot be told, nothing is merged
//! or overwritten: both are kept. Ids are random, never reused and never change.
use crate::Error;
use json::{JsonValue as Value, object};
use std::path::Path;

pub(crate) const PARKED: &str = "moreAccounts";
const IN_USE: &str = "inUse";
const OTHERS: &str = "parked";

/// The workspace and user a ChatGPT sign-in is for, from its token; `Null` when either is not said.
pub(crate) fn identity(sign_in: &Value) -> Value {
    match sign_in["access"].as_str().and_then(crate::codex_responses::identity) {
        Some((workspace, user)) => object! {workspace: workspace, user: user},
        None => Value::Null,
    }
}

/// Two identities are the same account only when both are known in full and equal.
fn same(a: &Value, b: &Value) -> bool {
    a["workspace"].as_str().is_some_and(|w| !w.is_empty()) && a["user"].as_str().is_some_and(|u| !u.is_empty())
        && a["workspace"] == b["workspace"] && a["user"] == b["user"]
}

/// A new id: random, so it is never one an account had before.
fn new_id(doc: &Value, provider: &str) -> String {
    loop {
        let mut bytes = [0u8; 6];
        let _ = getrandom::getrandom(&mut bytes);
        let id = format!("c{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let taken = id == crate::accounts::FIRST || doc[PARKED][provider][IN_USE]["id"] == id.as_str() || doc[PARKED][provider][OTHERS].has_key(&id);
        if !taken {
            return id;
        }
    }
}

fn store<'a>(doc: &'a mut Value, provider: &str) -> &'a mut Value {
    if !doc[PARKED].is_object() {
        doc[PARKED] = Value::new_object();
    }
    if !doc[PARKED][provider].is_object() {
        doc[PARKED][provider] = Value::new_object();
    }
    if !doc[PARKED][provider][OTHERS].is_object() {
        doc[PARKED][provider][OTHERS] = Value::new_object();
    }
    &mut doc[PARKED][provider]
}

/// Brings the store in line with the sign-in in use, which an older Typo or `/logout` may have
/// changed. A sign-in of a parked account makes it the one in use; an unknown one is a new
/// account; a missing one leaves every parked account as it is, with none in use. Nothing saved
/// is dropped: the account that was in use stays, parked without a sign-in, so it can be signed
/// in again. Returns whether anything changed.
pub(crate) fn reconcile(doc: &mut Value, provider: &str) -> bool {
    // Only Codex keeps several accounts: another provider's record is never given an id here,
    // or each read would name it anew and its refresh would be written to none of them.
    if provider != crate::plan_usage::CODEX {
        return false;
    }
    let top = &doc[provider];
    let known = &doc[PARKED][provider][IN_USE];
    if !top.is_object() || top["type"] != "oauth" {
        if known.is_null() {
            return false;
        }
        park_without_sign_in(doc, provider);
        return true;
    }
    let now = identity(top);
    if known.is_object() && (same(&known["identity"], &now) || now.is_null() && known["identity"].is_null()) {
        return false;
    }
    // Another sign-in than the one recorded: a parked account's, or a new account's.
    let parked = doc[PARKED][provider][OTHERS].entries().find(|(_, entry)| same(&entry["identity"], &now)).map(|(id, _)| id.to_owned());
    let entry = match parked {
        Some(id) => {
            let mut entry = store(doc, provider)[OTHERS].remove(&id);
            entry.remove("record");
            entry["id"] = id.into();
            entry["identity"] = now;
            entry
        }
        None => {
            // Named as a new account is, after those already saved, which stay.
            let n = accounts(doc, provider).list.len() + 1;
            object! {id: new_id(doc, provider), name: default_name(top, n), identity: now}
        }
    };
    park_without_sign_in(doc, provider);
    store(doc, provider)[IN_USE] = entry;
    true
}

/// The account recorded as in use lost its sign-in to another program: it stays, parked, with
/// its id, name and identity and no sign-in.
fn park_without_sign_in(doc: &mut Value, provider: &str) {
    let mut entry = store(doc, provider).remove(IN_USE);
    if let Some(id) = entry.remove("id").as_str().map(str::to_owned) {
        store(doc, provider)[OTHERS][id.as_str()] = entry;
    }
}

/// The name of an account the user did not name: the email its sign-in's token names, else its
/// plan, else `account <n>`, so that two are told apart.
pub(crate) fn default_name(sign_in: &Value, n: usize) -> String {
    let who = sign_in["access"].as_str().map(crate::codex_responses::who);
    who.as_ref().and_then(|who| who.email_shown().or_else(|| who.plan.clone()))
        .map(|name| crate::accounts::clean_name(&name)).filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("account {n}"))
}

/// The accounts as the page and the footer show them, the one in use first.
pub(crate) fn accounts(doc: &Value, provider: &str) -> crate::accounts::Accounts {
    let mut list = Vec::new();
    let mut active = String::new();
    let entry = |id: &str, entry: &Value, sign_in: &Value, n: usize| crate::accounts::Account { id: id.to_owned(), name: entry["name"].as_str().map(crate::accounts::clean_name).filter(|n| !n.is_empty()).unwrap_or_else(|| default_name(sign_in, n)), dir: None };
    let in_use = &doc[PARKED][provider][IN_USE];
    if let Some(id) = in_use["id"].as_str() {
        active = id.to_owned();
        list.push(entry(id, in_use, &doc[provider], 1));
    }
    for (id, parked) in doc[PARKED][provider][OTHERS].entries() {
        let n = list.len() + 1;
        list.push(entry(id, parked, &parked["record"], n));
    }
    crate::accounts::Accounts::of(list, active)
}

/// The sign-in of account `id`, wherever it is; `Null` when there is none.
pub(crate) fn record<'a>(doc: &'a Value, provider: &str, id: &str) -> &'a Value {
    if doc[PARKED][provider][IN_USE]["id"] == id {
        &doc[provider]
    } else {
        &doc[PARKED][provider][OTHERS][id]["record"]
    }
}

/// The id of the account in use, if one is.
pub(crate) fn in_use(doc: &Value, provider: &str) -> Option<String> {
    doc[PARKED][provider][IN_USE]["id"].as_str().map(str::to_owned)
}

/// Makes account `id` the one in use: its sign-in takes the place older versions read.
pub(crate) fn use_account(doc: &mut Value, provider: &str, id: &str) -> Result<(), Error> {
    if in_use(doc, provider).as_deref() == Some(id) {
        return Ok(());
    }
    if !doc[PARKED][provider][OTHERS][id]["record"].is_object() {
        return Err("That account has no sign-in saved.".into());
    }
    let mut next = store(doc, provider)[OTHERS].remove(id);
    let record = next.remove("record");
    if let Some(previous) = in_use(doc, provider) {
        let mut parked = store(doc, provider).remove(IN_USE);
        parked.remove("id");
        parked["record"] = doc.remove(provider);
        store(doc, provider)[OTHERS][previous.as_str()] = parked;
    }
    next["id"] = id.into();
    doc[provider] = record;
    store(doc, provider)[IN_USE] = next;
    Ok(())
}

/// What a new sign-in did.
#[derive(Debug, PartialEq)]
pub(crate) enum Added {
    New(String),
    Updated(String),
}

fn merge(target: &mut Value, sign_in: &Value) {
    for (field, value) in sign_in.entries() {
        target[field] = value.clone();
    }
}

/// A sign-in that succeeded. One for a saved account (same identity) updates that account's
/// sign-in, keeping fields Typo does not know; any other is a new account. With `use_it`, as
/// for `/login`, it becomes the one in use and the previous one is parked; otherwise it is
/// parked, unless nothing is in use.
pub(crate) fn add(doc: &mut Value, provider: &str, sign_in: &Value, use_it: bool) -> Result<Added, Error> {
    reconcile(doc, provider);
    let who = identity(sign_in);
    let saved = in_use(doc, provider).filter(|_| same(&doc[PARKED][provider][IN_USE]["identity"], &who))
        .or_else(|| doc[PARKED][provider][OTHERS].entries().find(|(_, entry)| same(&entry["identity"], &who)).map(|(id, _)| id.to_owned()));
    if let Some(id) = saved {
        if in_use(doc, provider).as_deref() == Some(id.as_str()) {
            merge(&mut doc[provider], sign_in);
        } else {
            merge(&mut store(doc, provider)[OTHERS][id.as_str()]["record"], sign_in);
            if use_it {
                use_account(doc, provider, &id)?;
            }
        }
        return Ok(Added::Updated(id));
    }
    let id = new_id(doc, provider);
    let count = accounts(doc, provider).list.len();
    let entry = object! {name: default_name(sign_in, count + 1), identity: who};
    if in_use(doc, provider).is_none() && !doc[provider].is_object() {
        doc[provider] = sign_in.clone();
        let mut entry = entry;
        entry["id"] = id.as_str().into();
        store(doc, provider)[IN_USE] = entry;
    } else {
        let mut entry = entry;
        entry["record"] = sign_in.clone();
        store(doc, provider)[OTHERS][id.as_str()] = entry;
        if use_it {
            use_account(doc, provider, &id)?;
        }
    }
    Ok(Added::New(id))
}

/// Renames account `id`; nothing else changes.
pub(crate) fn rename(doc: &mut Value, provider: &str, id: &str, name: &str) -> Result<(), Error> {
    let name = crate::accounts::clean_name(name);
    let target = if in_use(doc, provider).as_deref() == Some(id) { &mut store(doc, provider)[IN_USE] } else { &mut store(doc, provider)[OTHERS][id] };
    if !target.is_object() || name.is_empty() {
        return Err("That account is no longer saved.".into());
    }
    target["name"] = name.into();
    Ok(())
}

/// Removes account `id` and its sign-in only. When it is the one in use, a parked account takes
/// its place, keeping its own id; with none left the provider is signed out, as before.
pub(crate) fn remove(doc: &mut Value, provider: &str, id: &str) -> Result<Option<String>, Error> {
    if in_use(doc, provider).as_deref() != Some(id) {
        if !doc[PARKED][provider][OTHERS].has_key(id) {
            return Err("That account is no longer saved.".into());
        }
        store(doc, provider)[OTHERS].remove(id);
        tidy(doc, provider);
        return Ok(None);
    }
    doc.remove(provider);
    store(doc, provider).remove(IN_USE);
    let next = doc[PARKED][provider][OTHERS].entries().next().map(|(id, _)| id.to_owned());
    if let Some(next) = &next {
        use_account(doc, provider, next)?;
    }
    tidy(doc, provider);
    Ok(next)
}

/// `/logout` of the account `id` that was confirmed: only when it is still the one in use. The
/// others stay, reachable on `/provider`.
pub(crate) fn logout(doc: &mut Value, provider: &str, id: Option<&str>) -> Result<(), Error> {
    reconcile(doc, provider);
    if in_use(doc, provider).as_deref() != id {
        return Err("The account in use changed since you confirmed. Nothing was signed out.".into());
    }
    doc.remove(provider);
    if doc[PARKED][provider].is_object() {
        store(doc, provider).remove(IN_USE);
    }
    tidy(doc, provider);
    Ok(())
}

fn tidy(doc: &mut Value, provider: &str) {
    if doc[PARKED][provider][OTHERS].is_object() && doc[PARKED][provider][OTHERS].is_empty() {
        doc[PARKED][provider].remove(OTHERS);
    }
    if doc[PARKED][provider].is_object() && doc[PARKED][provider].is_empty() {
        doc[PARKED].remove(provider);
    }
    if doc[PARKED].is_object() && doc[PARKED].is_empty() {
        doc.remove(PARKED);
    }
}

/// Writes a refreshed sign-in back to account `id`'s record, wherever it is now. Fields Typo
/// does not know are kept for Codex. Returns false, and writes nothing, when that record changed
/// since it was read.
pub(crate) fn write_back(doc: &mut Value, provider: &str, id: Option<&str>, before: &Value, next: &Value) -> bool {
    let target = match id {
        Some(id) if in_use(doc, provider).as_deref() != Some(id) => &mut doc[PARKED][provider][OTHERS][id]["record"],
        _ => &mut doc[provider],
    };
    if !target.is_object() || target != before {
        return false;
    }
    if provider == crate::plan_usage::CODEX {
        merge(target, next);
    } else {
        // Other providers keep what their refresh gives, as always.
        *target = next.clone();
    }
    true
}

/// Reads auth.json with the store brought in line, without writing. A damaged file is an error.
pub(crate) fn read(dir: &Path, provider: &str) -> Result<Value, Error> {
    let mut doc = crate::resources::auth_config(dir)?;
    reconcile(&mut doc, provider);
    Ok(doc)
}

/// One change of the accounts of `provider`: read again under the auth lock, brought in line,
/// changed, and written at once.
pub(crate) fn change<T>(dir: &Path, provider: &str, apply: impl FnOnce(&mut Value) -> Result<T, Error>) -> Result<T, Error> {
    let mut out = None;
    crate::resources::update_auth_json(dir, |doc| {
        reconcile(doc, provider);
        out = Some(apply(doc)?);
        Ok(true)
    })?;
    out.ok_or_else(|| "auth.json was not changed".into())
}

/// The Codex account to offer when `current`, the request's account, is at its limit.
pub(crate) fn codex_at_limit(current: Option<&str>) -> Option<(String, Option<String>)> {
    let dir = crate::resources::agent_dir().ok()?;
    let doc = read(&dir, crate::plan_usage::CODEX).ok()?;
    let mut accounts = accounts(&doc, crate::plan_usage::CODEX);
    if let Some(id) = current {
        accounts.active = id.to_owned();
    }
    crate::accounts::other_account_at_limit(crate::plan_usage::CODEX, "Codex", &accounts, |id| !record(&doc, crate::plan_usage::CODEX, id)["access"].is_string())
}

/// Whether a failed Codex reply says the account in use reached its limit: the words
/// [`crate::codex_responses::limit_message`] makes from the provider's code on every transport.
pub(crate) fn codex_limit(message: &str) -> bool {
    message.contains("You have hit your ChatGPT usage limit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    const P: &str = "openai-codex";

    /// A made-up sign-in whose made-up token names `workspace` and `user`.
    fn sign_in(workspace: &str, user: &str, tag: &str) -> Value {
        let claims = object! {"https://api.openai.com/auth":{chatgpt_account_id:workspace,chatgpt_user_id:user}};
        let token = format!("made-up.{}.made-up", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.dump()));
        object! {"type":"oauth",access:token,refresh:format!("refresh-{tag}"),expires:1,accountId:workspace}
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-records-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_of_an_older_version_becomes_one_account_in_place() {
        let mut doc = object! {"openai-codex":sign_in("w", "u1", "one"),openai:{"type":"api_key",key:"k"}};
        assert!(reconcile(&mut doc, P));
        let id = in_use(&doc, P).unwrap();
        assert_ne!(id, crate::accounts::FIRST);
        assert_eq!(record(&doc, P, &id)["refresh"], "refresh-one");
        assert!(!reconcile(&mut doc, P), "stable once recorded");
    }

    #[test]
    fn two_users_of_one_workspace_are_two_accounts() {
        let mut doc = object! {"openai-codex":sign_in("w", "u1", "one")};
        let second = add(&mut doc, P, &sign_in("w", "u2", "two"), false).unwrap();
        assert!(matches!(second, Added::New(_)));
        assert_eq!(accounts(&doc, P).list.len(), 2);
        assert_eq!(doc[P]["refresh"], "refresh-one", "the first is untouched");
        // Same workspace and user again: that account is updated, unknown fields kept.
        doc[P]["note"] = "kept".into();
        let first = in_use(&doc, P).unwrap();
        assert_eq!(add(&mut doc, P, &sign_in("w", "u1", "one-new"), false).unwrap(), Added::Updated(first));
        assert_eq!((doc[P]["refresh"].as_str(), doc[P]["note"].as_str()), (Some("refresh-one-new"), Some("kept")));
        // Without an identity nothing is merged: kept as another account.
        let mut unknown = sign_in("w", "u1", "x");
        unknown["access"] = "made-up-opaque".into();
        assert!(matches!(add(&mut doc, P, &unknown, false).unwrap(), Added::New(_)));
        assert_eq!(accounts(&doc, P).list.len(), 3);
    }

    #[test]
    fn switching_moves_records_and_keeps_ids() {
        let mut doc = object! {"openai-codex":sign_in("w", "u1", "one")};
        reconcile(&mut doc, P);
        let one = in_use(&doc, P).unwrap();
        let Added::New(two) = add(&mut doc, P, &sign_in("w2", "u2", "two"), false).unwrap() else { panic!() };
        use_account(&mut doc, P, &two).unwrap();
        assert_eq!((doc[P]["refresh"].as_str(), in_use(&doc, P)), (Some("refresh-two"), Some(two.clone())));
        assert_eq!(record(&doc, P, &one)["refresh"], "refresh-one");
        assert!(use_account(&mut doc, P, "nobody").is_err());
        // Removing the one in use: the parked one takes its place under its own id.
        assert_eq!(remove(&mut doc, P, &two).unwrap(), Some(one.clone()));
        assert_eq!((in_use(&doc, P), doc[P]["refresh"].as_str()), (Some(one.clone()), Some("refresh-one")));
        assert_eq!(remove(&mut doc, P, &one).unwrap(), None);
        assert!(!doc.has_key(P) && !doc.has_key(PARKED));
    }

    #[test]
    fn an_older_version_changing_the_sign_in_never_mixes_accounts() {
        let mut doc = object! {"openai-codex":sign_in("w", "a", "a")};
        reconcile(&mut doc, P);
        let a = in_use(&doc, P).unwrap();
        rename(&mut doc, P, &a, "personal").unwrap();
        let Added::New(b) = add(&mut doc, P, &sign_in("w", "b", "b"), false).unwrap() else { panic!() };
        // An older Typo signs in to C in place: C is a new account, not "personal".
        doc[P] = sign_in("w", "c", "c");
        assert!(reconcile(&mut doc, P));
        let c = in_use(&doc, P).unwrap();
        assert!(c != a && c != b);
        assert_eq!(accounts(&doc, P).list.iter().find(|x| x.id == c).unwrap().name, "account 3", "told apart from the two");
        assert_eq!(record(&doc, P, &b)["refresh"], "refresh-b", "B is kept");
        // It signs in to B in place: B becomes the one in use, under B's id and name.
        doc[P] = sign_in("w", "b", "b-new");
        reconcile(&mut doc, P);
        assert_eq!(in_use(&doc, P), Some(b.clone()));
        // C lost its sign-in to the older version: it stays, not signed in.
        assert!(record(&doc, P, &c).is_null() && accounts(&doc, P).list.iter().any(|x| x.id == c));
        // `/logout` by an older version: nothing in use, every account still listed.
        doc.remove(P);
        assert!(reconcile(&mut doc, P));
        assert_eq!(in_use(&doc, P), None);
        assert_eq!(accounts(&doc, P).list.len(), 3);
        // Signing in to C again finds C.
        assert_eq!(add(&mut doc, P, &sign_in("w", "c", "c2"), true).unwrap(), Added::Updated(c.clone()));
        assert_eq!((in_use(&doc, P), doc[P]["refresh"].as_str()), (Some(c), Some("refresh-c2")));
    }

    #[test]
    fn logout_signs_out_only_the_confirmed_account() {
        let mut doc = object! {"openai-codex":sign_in("w", "a", "a")};
        reconcile(&mut doc, P);
        let a = in_use(&doc, P).unwrap();
        let Added::New(b) = add(&mut doc, P, &sign_in("w", "b", "b"), false).unwrap() else { panic!() };
        use_account(&mut doc, P, &b).unwrap();
        // Confirmed for A, but B is in use now: nothing happens.
        assert!(logout(&mut doc, P, Some(&a)).is_err());
        assert_eq!(doc[P]["refresh"], "refresh-b");
        logout(&mut doc, P, Some(&b)).unwrap();
        assert!(!doc.has_key(P));
        assert_eq!(accounts(&doc, P).list.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), [a.clone()], "A stays reachable");
        // Signing in as A again finds A, also with nothing in use.
        assert_eq!(add(&mut doc, P, &sign_in("w", "a", "a-new"), true).unwrap(), Added::Updated(a.clone()));
        assert_eq!((in_use(&doc, P), doc[P]["refresh"].as_str()), (Some(a), Some("refresh-a-new")));
    }

    #[test]
    fn a_refresh_goes_back_to_its_own_record_after_a_switch() {
        let mut doc = object! {"openai-codex":sign_in("w", "a", "a")};
        reconcile(&mut doc, P);
        let a = in_use(&doc, P).unwrap();
        let Added::New(b) = add(&mut doc, P, &sign_in("w", "b", "b"), false).unwrap() else { panic!() };
        let before = doc[P].clone();
        use_account(&mut doc, P, &b).unwrap();
        assert!(write_back(&mut doc, P, Some(&a), &before, &object! {refresh:"refresh-a-new"}));
        assert_eq!(record(&doc, P, &a)["refresh"], "refresh-a-new");
        assert_eq!(doc[P]["refresh"], "refresh-b");
        assert!(!write_back(&mut doc, P, Some(&a), &before, &object! {refresh:"stale"}), "changed since it was read");
    }

    #[test]
    fn two_writers_on_the_real_file_each_keep_their_change() {
        let dir = temp("writers");
        std::fs::write(dir.join("auth.json"), object! {"openai-codex":sign_in("w", "a", "a")}.dump()).unwrap();
        // Two independent writers, each reading the file again under the lock.
        let writers: Vec<_> = (0..8).map(|n| {
            let dir = dir.clone();
            std::thread::spawn(move || change(&dir, P, |doc| add(doc, P, &sign_in("w", &format!("u{n}"), &format!("{n}")), false)).unwrap())
        }).collect();
        let ids: Vec<Added> = writers.into_iter().map(|w| w.join().unwrap()).collect();
        let doc = read(&dir, P).unwrap();
        assert_eq!(accounts(&doc, P).list.len(), 9, "{ids:?}");
        assert_eq!(doc[P]["refresh"], "refresh-a");
        // A rename in one writer and a switch in another: both survive.
        let b = accounts(&doc, P).list[1].id.clone();
        let a = in_use(&doc, P).unwrap();
        change(&dir, P, |doc| use_account(doc, P, &b)).unwrap();
        change(&dir, P, |doc| rename(doc, P, &a, "personal")).unwrap();
        let doc = read(&dir, P).unwrap();
        assert_eq!(in_use(&doc, P), Some(b));
        assert_eq!(accounts(&doc, P).list.iter().find(|x| x.id == a).unwrap().name, "personal");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_request_keeps_the_account_its_turn_fixed() {
        let dir = temp("turn");
        let mut one = sign_in("w", "u1", "one");
        let mut two = sign_in("w2", "u2", "two");
        for record in [&mut one, &mut two] {
            record["expires"] = (crate::session::millis() + 3_600_000).into();
        }
        std::fs::write(dir.join("auth.json"), object! {"openai-codex":one}.dump()).unwrap();
        let two = change(&dir, P, |doc| add(doc, P, &two, false)).unwrap();
        let Added::New(two) = two else { panic!() };
        let first = in_use(&read(&dir, P).unwrap(), P).unwrap();
        let credential = |pin: Option<(&str, &str)>| crate::extensions::oauth::credential_with_validity(
            P, &Default::default(), &dir, &Default::default(), crate::extensions::oauth::Validity::new(0), pin);
        // The turn began on the first; another writer switches to the second meanwhile.
        change(&dir, P, |doc| use_account(doc, P, &two)).unwrap();
        assert_eq!(credential(Some((&first, "personal"))).unwrap()["refresh"], "refresh-one");
        assert_eq!(credential(None).unwrap()["refresh"], "refresh-two", "without a turn: the one in use now");
        // Removed while the turn runs: the request stops and names it, the other is not taken.
        change(&dir, P, |doc| remove(doc, P, &first)).unwrap();
        let error = credential(Some((&first, "personal"))).unwrap_err().to_string();
        assert!(error.contains("\"personal\"") && error.contains("/provider"), "{error}");
    }

    #[test]
    fn an_account_nobody_named_is_called_by_its_email_or_plan() {
        let with = |claims: Value| {
            let token = format!("made-up.{}.made-up", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.dump()));
            object! {"type":"oauth",access:token,refresh:"r",expires:1}
        };
        let email = with(object! {"https://api.openai.com/profile":{email:"me@example.com"},"https://api.openai.com/auth":{chatgpt_plan_type:"plus"}});
        assert_eq!(default_name(&email, 2), "me@example.com");
        assert_eq!(default_name(&with(object! {"https://api.openai.com/auth":{chatgpt_plan_type:"pro"}}), 2), "pro");
        assert_eq!(default_name(&object! {access:"made-up-opaque"}, 2), "account 2");
        // Saved with the account when it is added.
        let mut doc = object! {"openai-codex":sign_in("w", "u1", "one")};
        let Added::New(id) = add(&mut doc, P, &sign_in("w2", "u2", "two"), false).unwrap() else { panic!() };
        assert_eq!(doc[PARKED][P][OTHERS][id.as_str()]["name"], "account 2");
    }

    #[test]
    fn a_damaged_file_stops_changes() {
        let dir = temp("damaged");
        std::fs::write(dir.join("auth.json"), "{not json").unwrap();
        assert!(read(&dir, P).is_err());
        assert!(change(&dir, P, |doc| add(doc, P, &sign_in("w", "a", "a"), false)).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("auth.json")).unwrap(), "{not json");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
