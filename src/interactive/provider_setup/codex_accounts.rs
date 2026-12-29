//! Codex's ChatGPT accounts on `/provider`: the same menu as Claude's accounts, with Typo's own
//! Codex sign-in. Every change goes through `account_records` under the auth lock.
use crate::account_records;
use crate::accounts::{self, Entry};
use crate::plan_usage::CODEX;
use crate::Error;

pub(super) use super::claude_accounts::Then;

fn label(all: &accounts::Accounts, id: &str) -> String {
    accounts::label("Codex", all, id)
}

/// The menu of Codex account `id`.
pub(super) fn menu(fullscreen: bool, id: Option<&str>, has_models: bool) -> Result<Then, Error> {
    let dir = crate::resources::agent_dir()?;
    let mut all = accounts::load(&dir, CODEX, accounts::FIRST_NAME);
    let id = id.filter(|id| all.list.iter().any(|a| &a.id == id)).unwrap_or(&all.active).to_owned();
    let status = super::overview::sign_in_of(CODEX, &id);
    let mut entries = accounts::menu(&all, &id, status.as_ref().map(|s| s.signed_in), has_models);
    // Codex's first account can be removed too: only its sign-in goes.
    if id == accounts::FIRST && all.list.len() > 1 {
        entries.push(Entry::Remove);
    }
    let labels: Vec<String> = entries.iter().map(|e| e.label().to_owned()).collect();
    let name = label(&all, &id);
    let title = match status.as_ref().map(accounts::Status::words).filter(|w| !w.is_empty()) {
        Some(words) => format!("{name}\n{words}"),
        None => name.clone(),
    };
    let _esc = crate::modal::esc_says("back");
    let Some(picked) = crate::session_picker::select_provider(&title, &labels, "")? else { return Ok(Then::Nothing) };
    let note = match entries.get(picked).copied() {
        None => None,
        Some(Entry::Model) => return Ok(Then::Model),
        Some(Entry::Use) => {
            account_records::use_account(&dir, CODEX, &id)?;
            Some(format!("{name} is used from your next message."))
        }
        Some(Entry::SignIn | Entry::Add) => add(&dir)?,
        Some(Entry::Rename) => match super::claude_accounts::ask_name(&format!("Rename {name}"), &all.list.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_default())? {
            Some(new) if all.rename(&id, &new) => {
                accounts::save(&dir, CODEX, &all)?;
                Some(format!("Renamed to {}.", label(&all, &id)))
            }
            _ => None,
        },
        Some(Entry::Remove) => {
            let question = format!("Remove the sign-in of {name} from Typo?\nYour other Codex accounts stay signed in.");
            let labels = ["Keep it".to_owned(), "Remove the sign-in".to_owned()];
            if crate::session_picker::select_provider(&question, &labels, "")? == Some(1) {
                account_records::remove_account(&dir, CODEX, &id)?;
                Some(format!("Removed the sign-in of {name}."))
            } else {
                None
            }
        }
    };
    if let Some(note) = &note {
        super::super::emit_notice(fullscreen, crate::canvas::success(note));
    }
    Ok(Then::Nothing)
}

/// "Add another account": Typo's present Codex sign-in. Saved beside the others only when it
/// succeeded; the same ChatGPT account again updates that one.
pub(super) fn add(dir: &std::path::Path) -> Result<Option<String>, Error> {
    #[cfg(any(unix, windows))]
    let signed = crate::codex_oauth::login()?;
    #[cfg(not(any(unix, windows)))]
    let signed: Option<json::JsonValue> = None;
    let Some(sign_in) = signed else { return Ok(Some("The sign-in did not finish; no account was added.".to_owned())) };
    let (id, new) = account_records::add_sign_in(dir, CODEX, sign_in)?;
    let mut all = accounts::load(dir, CODEX, accounts::FIRST_NAME);
    if new {
        let suggested = all.list.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_default();
        if let Some(name) = super::claude_accounts::ask_name("Name this account", &suggested)? {
            all.rename(&id, &name);
            accounts::save(dir, CODEX, &all)?;
        }
        return Ok(Some(format!("Added {}.", label(&all, &id))));
    }
    Ok(Some(format!("{} is signed in again.", label(&all, &id))))
}
