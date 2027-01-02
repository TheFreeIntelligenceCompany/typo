//! Guided interactive setup for adding providers, API keys, and custom models.
mod claude_accounts;
mod codex_accounts;
mod endpoint;
pub(crate) use endpoint::{crosses_internet_in_clear, is_local_host};
mod keys;
mod overview;
mod save;
mod setup;

use super::{Agent, Args, Error, Events};
use crate::{
    catalog,
    connection::Connection,
    provider_names::PROVIDERS,
    resources,
    session_picker::select_provider,
    terminal::{Key, Mode, Terminal},
};
use json::{JsonValue as Value, object};

const POPULAR_PROVIDERS: &[&str] = &[
    "free-pi",
    "openrouter",
    "anthropic",
    "openai",
    "google",
    "xai",
    "mistral",
    "groq",
    "deepseek",
    "fireworks",
    "boundless",
    "together",
    "openai-codex",
    "github-copilot",
];

pub(super) fn prompt_field(
    title: &str,
    subtitle: &str,
    placeholder: &str,
    secret: bool,
    allow_blank: bool,
) -> Result<Option<String>, Error> {
    prompt_field_validated(
        "save",
        title,
        subtitle,
        placeholder,
        secret,
        allow_blank,
        |_| Ok(()),
    )
}

/// `action` is what Enter does: "next" while the form has more steps, "save" on the last.
pub(super) fn prompt_field_validated(
    action: &str,
    title: &str,
    subtitle: &str,
    placeholder: &str,
    secret: bool,
    allow_blank: bool,
    validate: impl Fn(&str) -> Result<(), String>,
) -> Result<Option<String>, Error> {
    let mut value = String::new();
    let entered = prompt_step(action, title, subtitle, placeholder, secret, allow_blank, &mut value, validate)?;
    Ok(entered.then_some(value))
}

pub(super) fn prompt_field_with_initial(
    title: &str,
    subtitle: &str,
    placeholder: &str,
    initial: &str,
    secret: bool,
    allow_blank: bool,
    validate: impl Fn(&str) -> Result<(), String>,
) -> Result<Option<String>, Error> {
    let mut value = initial.to_owned();
    let entered = prompt_step("save", title, subtitle, placeholder, secret, allow_blank, &mut value, validate)?;
    Ok(entered.then_some(value))
}

/// One field of a form with several: `value` keeps what was typed, so that going back a
/// step and forward again loses nothing. `false` on Esc.
#[allow(clippy::too_many_arguments)]
fn prompt_step(
    action: &str,
    title: &str,
    subtitle: &str,
    placeholder: &str,
    secret: bool,
    allow_blank: bool,
    value: &mut String,
    validate: impl Fn(&str) -> Result<(), String>,
) -> Result<bool, Error> {
    let prompt = Field {
        title,
        subtitle,
        placeholder,
        secret,
        allow_blank,
        action,
        options: false,
    };
    Ok(matches!(prompt.read(value, validate)?, Answer::Submit))
}

/// Checks a key field before anything is sent.
pub(super) fn valid_key(text: &str) -> Result<(), String> {
    setup::valid_key(text)
}

/// The key in the text of a key field.
pub(super) fn clean_key(raw: &str) -> Result<String, Error> {
    Ok(endpoint::api_key(raw)?)
}

/// A field that is shown again after a failure: `value` keeps what was typed and `note`
/// says what went wrong. `false` on Esc.
#[allow(clippy::too_many_arguments)]
pub(super) fn retry_field(
    action: &str,
    title: &str,
    subtitle: &str,
    secret: bool,
    value: &mut String,
    note: &str,
    validate: impl Fn(&str) -> Result<(), String>,
) -> Result<bool, Error> {
    let field = Field { title, subtitle, placeholder: "", secret, allow_blank: true, action, options: false };
    Ok(matches!(field.read_with_note(value, validate, note)?, Answer::Submit))
}

/// A model ID as typed or pasted, without the quotes and spaces around it.
fn bare_id(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || "\"'`\u{201c}\u{201d}\u{2018}\u{2019}".contains(c))
}

pub(super) fn read_key(title: &str, allow_blank: bool) -> Result<Option<String>, Error> {
    let subtitle = if allow_blank {
        "Paste your key, or leave this blank if the server needs none."
    } else {
        "Paste your key."
    };
    prompt_field_validated("save", title, subtitle, "API key", true, allow_blank, setup::valid_key)?
    .map(|s| endpoint::api_key(&s).map_err(Into::into))
    .transpose()
}

pub(super) fn read_token(title: &str, issue: &str) -> Result<Option<String>, Error> {
    let mut raw = String::new();
    let field = Field {
        title,
        subtitle: "Paste your token. Typo checks it before saving.",
        placeholder: "Token",
        secret: true,
        allow_blank: false,
        action: "save",
        options: false,
    };
    let answer = field.read_with_note(&mut raw, setup::valid_key, issue)?;
    Ok(matches!(answer, Answer::Submit).then(|| endpoint::api_key(&raw)).transpose()?)
}

/// What to do about a key the provider turned away.
pub(super) fn rejected(name: &str, id: &str) -> String {
    match crate::provider_names::key_page(id) {
        Some(page) => format!("{name} rejected this key. Paste another one, or make one at {page}."),
        None if crate::provider_names::named(id).is_some() => {
            format!("{name} rejected this key. Paste another one, or make one on its website.")
        }
        None => format!("{name} rejected this key. Paste it again, or ask whoever runs the server for a new one."),
    }
}

/// `read_key`, asking again when the provider rejects the key. The key is only sent to
/// the address it will be used with; being offline or an unknown address skips the check.
/// Returns the key and whether the provider answered.
pub(super) fn read_checked_key(
    providers: &catalog::ProviderRegistrations,
    title: &str,
    provider: &str,
    offline: bool,
    // A line above the usual instructions, or nothing.
    about: &str,
) -> Result<Option<(String, bool)>, Error> {
    let endpoint = setup::known_endpoint(providers, provider)?.filter(|_| !offline);
    let mut subtitle = if endpoint.is_some() {
        "Typo checks the key before saving it.\nIf nothing answers, it is saved unchecked."
    } else {
        "Paste your key."
    }
    .to_owned();
    if !about.is_empty() {
        subtitle = format!("{about}\n{subtitle}");
    }
    if let Some(page) = crate::provider_names::key_page(provider) {
        subtitle.push_str(&format!("\nNo key yet? Make one at {page}."));
    }
    let mut raw = String::new();
    let mut issue = String::new();
    loop {
        let field = Field {
            title,
            subtitle: &subtitle,
            placeholder: "API key",
            secret: true,
            allow_blank: false,
            action: "save",
            options: false,
        };
        let answer = field.read_with_note(&mut raw, |key| setup::valid_key_for(provider, key), &issue)?;
        if !matches!(answer, Answer::Submit) {
            return Ok(None);
        }
        let key = endpoint::api_key(&raw)?;
        let Some(endpoint) = &endpoint else {
            return Ok(Some((key, false)));
        };
        match setup::fetch(endpoint, &key)? {
            None => return Ok(None),
            Some(result) if setup::rejects_key(endpoint, &result) => {
                raw.clear();
                issue = rejected(crate::provider_names::display_name(provider), provider);
            }
            Some(result) => return Ok(Some((key, !matches!(result, Err(catalog::DiscoveryError::Unreachable))))),
        }
    }
}

enum Answer {
    Submit,
    Options,
    Cancel,
}

struct Field<'a> {
    title: &'a str,
    subtitle: &'a str,
    placeholder: &'a str,
    secret: bool,
    allow_blank: bool,
    action: &'a str,
    options: bool,
}

impl Field<'_> {
    fn read(
        &self,
        value: &mut String,
        validate: impl Fn(&str) -> Result<(), String>,
    ) -> Result<Answer, Error> {
        self.read_with_note(value, validate, "")
    }

    fn read_with_note(
        &self,
        value: &mut String,
        validate: impl Fn(&str) -> Result<(), String>,
        note: &str,
    ) -> Result<Answer, Error> {
        use crate::canvas::{accent, error, muted};
        use crate::modal::{self, Layout, Modal};
        use crate::session_picker::{clipped_ellipsis, clipped_middle};
        let mut term = Terminal::open(Mode::DialogInput)?;
        let mut problem = (!note.is_empty()).then(|| note.to_owned());
        // Characters after the cursor, so it stays at the end until an arrow moves it.
        let mut after = 0;
        loop {
            let layout = Layout::of(&term);
            let width = layout.width;
            let mut modal = Modal::new(self.title);
            let space = width.saturating_sub(3).max(1);
            let cursor = "\x1b[7m \x1b[27m";
            let count = value.chars().count();
            after = after.min(count);
            let shown = if value.is_empty() {
                format!("{cursor}{}", muted(&clipped_ellipsis(self.placeholder, space)))
            } else if after > 0 {
                edited(value, count - after, space, self.secret)
            } else if self.secret {
                format!("{}{cursor}", "•".repeat(value.chars().count().min(space)))
            } else {
                format!("{}{cursor}", clipped_middle(value, space))
            };
            // The message row is always there, so an error does not move the hint.
            let message = problem.as_ref().map_or_else(|| vec![String::new()], |note| modal::text(note, width, error));
            let input = format!("{} {shown}", accent("›"));
            modal.rows = field_rows(modal::text(self.subtitle, width, muted), input, message, layout.rows);
            let options = if self.options { "   Tab options" } else { "" };
            let clear = if !value.is_empty() && width >= 48 + usize::from(self.options) * 14 {
                "   Ctrl+U clear"
            } else {
                ""
            };
            modal.hint = format!("Enter {}{clear}{options}   Esc cancel", self.action);
            modal.draw(&mut term)?;
            match term.key()? {
                Key::Cancel | Key::Interrupt | Key::Eof => return Ok(Answer::Cancel),
                Key::Scope if self.options => return Ok(Answer::Options),
                Key::Enter => {
                    let text = value.trim();
                    if text.is_empty() && !self.allow_blank {
                        problem = Some(if self.secret {
                            "Paste an API key.".into()
                        } else {
                            "Enter a value.".into()
                        });
                    } else if let Err(msg) = validate(text) {
                        problem = Some(msg);
                        // A refused key must not stay readable on the screen.
                        if !self.secret && (endpoint::looks_like_key(text) || crate::provider_names::has_key_prefix(text)) {
                            value.clear();
                            after = 0;
                        }
                    } else {
                        *value = text.to_owned();
                        return Ok(Answer::Submit);
                    }
                    continue;
                }
                Key::Text(ch) if !ch.is_control() => value.insert(byte_at(value, after), ch),
                Key::Left => after = (after + 1).min(value.chars().count()),
                Key::Right => after = after.saturating_sub(1),
                Key::Home => after = value.chars().count(),
                Key::End => after = 0,
                Key::Paste => {
                    let pasted = term.paste()?;
                    if pasted.trim().chars().any(char::is_control) {
                        problem = Some("Paste one line at a time.".into());
                        continue;
                    }
                    if problem.is_some() && !pasted.trim().is_empty() {
                        value.clear();
                    }
                    value.insert_str(byte_at(value, after), pasted.trim());
                }
                Key::Erase => {
                    let at = byte_at(value, after);
                    if let Some((start, _)) = value[..at].char_indices().next_back() {
                        value.remove(start);
                    }
                }
                Key::Delete | Key::Edit(crate::terminal::EditKey::DeleteForward) if after > 0 => {
                    value.remove(byte_at(value, after));
                    after -= 1;
                }
                Key::Clear => {
                    value.clear();
                    after = 0;
                }
                Key::WordErase => {
                    let at = byte_at(value, after);
                    let start = value[..at].trim_end().rfind(char::is_whitespace).unwrap_or(0);
                    value.replace_range(start..at, "");
                }
                _ => continue,
            }
            problem = None;
        }
    }
}

/// The box cuts what does not fit at its end, so the explanation gives way to the field
/// and the message about it.
fn field_rows(mut above: Vec<String>, input: String, message: Vec<String>, room: usize) -> Vec<String> {
    if !above.is_empty() {
        above.push(String::new());
    }
    let left = room.saturating_sub(1 + message.len());
    above.truncate(left);
    above.push(input);
    above.extend(message);
    above
}

/// Where the cursor is, `after` characters from the end.
fn byte_at(value: &str, after: usize) -> usize {
    match after {
        0 => value.len(),
        _ => value.char_indices().rev().nth(after - 1).map_or(0, |(at, _)| at),
    }
}

/// The part of a field around a cursor that is not at the end.
fn edited(value: &str, at: usize, space: usize, secret: bool) -> String {
    let chars: Vec<char> = value.chars().map(|ch| if secret { '•' } else { ch }).collect();
    let start = at.saturating_sub(space.saturating_sub(1));
    let end = chars.len().min(start + space);
    let before: String = chars[start..at].iter().collect();
    let under: String = chars.get(at).into_iter().collect();
    let rest: String = chars[(at + 1).min(end)..end].iter().collect();
    format!("{before}\x1b[7m{under}\x1b[27m{rest}")
}

pub(super) fn provider_sort_key(id: &str, name: &str) -> (usize, String) {
    let rank = POPULAR_PROVIDERS
        .iter()
        .position(|&popular| popular == id)
        .unwrap_or(POPULAR_PROVIDERS.len());
    (rank, name.to_lowercase())
}

/// Worth carrying from the provider search to the address screen, which hides a key.
pub(super) fn is_address_or_key(text: &str) -> bool {
    text.contains(['.', ':', '/']) || endpoint::looks_like_key(text)
}

/// Text that must not stay on a screen that shows what was typed.
pub(crate) fn is_key(text: &str) -> bool {
    endpoint::looks_like_key(text)
}

pub(super) fn is_popular(id: &str) -> bool {
    POPULAR_PROVIDERS.contains(&id)
}

fn resolve_provider_reference(entries: &[(String, String)], reference: &str) -> Option<usize> {
    if let Some(index) = entries
        .iter()
        .position(|(id, _)| id.eq_ignore_ascii_case(reference))
    {
        return Some(index);
    }
    if let Some(index) = crate::provider_names::named(reference)
        .and_then(|known| entries.iter().position(|(id, _)| id == known))
    {
        return Some(index);
    }
    let mut matches = entries
        .iter()
        .enumerate()
        .filter(|(_, (_, name))| name.eq_ignore_ascii_case(reference));
    let first = matches.next().map(|(index, _)| index)?;
    matches.next().is_none().then_some(first)
}

/// Remember whether the provider has answered this key, so no screen calls it connected before that.
pub(super) fn mark_key(id: &str, checked: bool) -> Result<(), Error> {
    let dir = resources::agent_dir()?;
    if resources::auth_config(&dir)?[id]["unchecked"] == !checked {
        return Ok(());
    }
    resources::update_json_if(&dir, "auth.json", || resources::auth_config(&dir), |doc| {
        let record = &mut doc[id];
        if record["type"] != "api_key" || record["unchecked"] == !checked || checked && !record.has_key("unchecked") {
            return Ok(false);
        }
        if checked { record.remove("unchecked"); } else { record["unchecked"] = true.into(); }
        Ok(true)
    })?;
    Ok(())
}

/// The model the user's settings start Typo with.
fn default_model() -> Result<Option<(String, String)>, Error> {
    let settings = resources::config(&resources::agent_dir()?, "settings.json")?;
    Ok(settings["defaultProvider"]
        .as_str()
        .zip(settings["defaultModel"].as_str())
        .map(|(provider, model)| (provider.to_owned(), model.to_owned())))
}

/// Connecting a provider never changes what the next start uses. Call before anything is
/// saved: a model that was only picked automatically is written down, or the new provider
/// could outrank it. `false` for the first provider, whose model becomes the default.
pub(super) fn keep_default(agent: &mut Agent, args: &Args) -> Result<bool, Error> {
    if default_model()?.is_some() {
        return Ok(true);
    }
    let Some(conn) = &agent.connection else {
        return Ok(false);
    };
    // A model named on the command line is for this run only.
    if args.model.is_none() && args.provider.is_none() && args.models.is_empty() {
        let model = object! {provider: conn.provider.as_str(), id: conn.model.as_str()};
        // A key or sign-in the user just gave must not be lost over this.
        if let Err(error) = super::persist_model_default(agent, &model, false) {
            super::emit_notice(agent.settings.fullscreen, format!("The model Typo starts with was not saved: {error}"));
        }
    }
    Ok(true)
}

/// What the next start uses, when that is not the model in use now.
pub(super) fn default_note(agent: &Agent) -> Result<String, Error> {
    let Some((provider, model)) = default_model()? else {
        return Ok(String::new());
    };
    let current = agent.connection.as_ref();
    if current.is_some_and(|c| c.provider == provider && c.model == model) {
        return Ok(String::new());
    }
    let usable = catalog::available(&agent.prompt_resources.providers)?
        .iter()
        .any(|m| m["provider"] == provider.as_str() && m["id"] == model.as_str());
    let start = format!(
        "{} on {}",
        super::printable(&model),
        super::printable(&crate::provider_names::shown_name(&provider))
    );
    let lead = if usable {
        format!("Next start still uses {start}")
    } else {
        // Its key is gone or its server is: a restart picks another model on its own.
        format!("Your default, {start}, cannot be used now")
    };
    let change = if current.is_some() { "makes this one the default" } else { "changes it" };
    Ok(format!(" {lead}; Ctrl+S in /model {change}."))
}

fn activate_model(
    agent: &mut Agent,
    provider: &str,
    model_id: &str,
    // Connecting or editing a provider is not choosing what Typo starts with.
    keep_default: bool,
    sink: &Events,
) -> Result<bool, Error> {
    let available = catalog::available(&agent.prompt_resources.providers)?;
    let chosen = available
        .iter()
        .find(|m| m["provider"] == provider && m["id"] == model_id)
        .or_else(|| {
            if model_id.is_empty() {
                catalog::default_model(provider)
                    .and_then(|def| {
                        available
                            .iter()
                            .find(|m| m["provider"] == provider && m["id"] == def)
                    })
                    .or_else(|| available.iter().find(|m| m["provider"] == provider))
            } else {
                None
            }
        });
    let Some(model) = chosen else {
        return Ok(false);
    };
    for event in agent.switch_model(model, None, "set")? {
        agent.session_event(event, sink)?;
    }
    let extend_scope = !agent.scope.is_empty()
        && !agent.scope.iter().any(|item| {
            crate::model_scope::key(&item.model) == crate::model_scope::key(model)
        });
    if !keep_default {
        super::persist_model_default(agent, model, extend_scope)?;
    }
    agent.update_footer_providers()?;
    Ok(true)
}

fn refresh_current_provider(agent: &mut Agent, provider: &str) -> Result<(), Error> {
    if let Some(old) = agent.connection.take_if(|c| c.provider == provider) {
        // The credential on disk has already changed. Never fall back to
        // the old authenticated connection when reloading fails.
        agent.publish_coordinator();
        let mut next = Connection::load(
            provider,
            &old.model,
            old.fallback_template.as_deref(),
            &agent.prompt_resources.providers,
        )?;
        next.thinking = old.thinking;
        agent.connection = Some(next);
        agent.publish_coordinator();
    }
    Ok(())
}

fn is_byo_provider(provider: &str) -> bool {
    matches!(
        provider,
        "openai" | "anthropic" | "opencode-go" | "opencode" | "openrouter"
    )
}

/// Store a key chosen through Freepi's opt-in `/connect` flow using Typo's
/// locked auth store. The marker lets `/disconnect` remove only this record.
pub(super) fn save_byo_api_key(
    agent: &mut Agent,
    provider: &str,
    key: &str,
    expected_record: &Value,
) -> Result<(), Error> {
    if !is_byo_provider(provider) {
        return Err("Unsupported Freepi BYO provider.".into());
    }
    let dir = resources::agent_dir()?;
    resources::update_auth_json(&dir, |doc| {
        if doc[provider].dump() != expected_record.dump() {
            return Err("Stored credentials changed during setup. Nothing was changed.".into());
        }
        if doc[provider]["type"] == "oauth" && !crate::connection::is_retired_claude_login(&doc[provider]) {
            return Err("This provider already has OAuth credentials. Nothing was changed.".into());
        }
        doc[provider] = object! {"type":"api_key", "key":key, "freepiByo":true};
        Ok(true)
    })?;
    refresh_current_provider(agent, provider)?;
    agent.update_footer_providers()?;
    Ok(())
}

/// Remove only a marked BYO API-key record. Other credential types and
/// ordinary `/login` API-key records are never modified by `/disconnect`.
pub(super) fn remove_byo_api_key(agent: &mut Agent, provider: &str) -> Result<bool, Error> {
    if !is_byo_provider(provider) {
        return Ok(false);
    }
    let dir = resources::agent_dir()?;
    let mut removed = false;
    resources::update_auth_json(
        &dir,
        |doc| {
            let record = &doc[provider];
            if record["type"] != "api_key" || record["freepiByo"] != true {
                return Ok(false);
            }
            doc.remove(provider);
            removed = true;
            Ok(true)
        },
    )?;
    if removed {
        refresh_current_provider(agent, provider)?;
        agent.update_footer_providers()?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// One picker serves key repair and refreshing saved model lists. Saved
/// providers and the active provider come first.
fn manage(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    reference: &str,
    action: setup::Action,
) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let auth = resources::usable_auth_config(&dir)?;
    let disk = resources::config(&dir, "models.json")?;
    let (config, _) = agent.prompt_resources.providers.config(&dir)?;
    let active = agent.connection.as_ref().map(|c| c.provider.as_str());
    let mut entries: Vec<_> = PROVIDERS
        .iter()
        .map(|&(id, name, _)| (id.to_owned(), name.to_owned()))
        .collect();
    for (id, provider) in config["providers"].entries() {
        if !entries.iter().any(|(existing, _)| existing == id) {
            let name = provider["name"].as_str().unwrap_or(id);
            entries.push((id.to_owned(), super::printable(name)));
        }
    }
    if action == setup::Action::Models {
        entries.retain(|(id, _)| {
            disk["providers"][id.as_str()]["baseUrl"].is_string()
                || (auth[id.as_str()]["type"] == "api_key" && endpoint::builtin(id).is_some())
        });
    } else if resolve_provider_reference(&entries, reference).is_none()
        && entries.iter().any(|(id, _)| auth[id.as_str()]["type"] == "api_key")
    {
        // Replacing a key is about providers that have one.
        entries.retain(|(id, _)| auth[id.as_str()]["type"] == "api_key");
    }
    if entries.is_empty() {
        return add_custom_provider(agent, args, sink, None, "");
    }
    entries.sort_by_key(|(id, name)| {
        (
            Some(id.as_str()) != active,
            !auth[id.as_str()].is_object() && !disk["providers"][id.as_str()].is_object(),
            provider_sort_key(id, name),
        )
    });
    let labels: Vec<_> = entries
        .iter()
        .map(|(id, name)| {
            let record = &auth[id.as_str()];
            let status = if record["type"] == "oauth" {
                " · account"
            } else if record["type"] == "api_key" {
                " · saved key"
            } else if disk["providers"][id.as_str()].is_object() {
                " · saved"
            } else {
                ""
            };
            if name == id {
                format!("{id}{status}")
            } else {
                format!("{name} ({id}){status}")
            }
        })
        .collect();
    let title = if action == setup::Action::Models {
        "Reload which model list?"
    } else {
        "API key for which provider?"
    };
    let resolved = resolve_provider_reference(&entries, reference);
    let index = if let Some(index) = resolved {
        index
    } else if let Some(index) = select_provider(title, &labels, reference)? {
        index
    } else {
        return Ok(false);
    };
    setup::run(agent, args, sink, Some(&entries[index].0), action, "")
}

pub(super) fn saved_key_note(name: &str, replaced: bool) -> String {
    format!("{} API key for {name}.", if replaced { "Replaced the" } else { "Saved" })
}

/// Why a saved key is untested, ending the message that reports it.
pub(super) fn not_checked(reason: Unchecked) -> String {
    let why = match reason {
        Unchecked::Offline => "You are offline, so the key is not checked yet".to_owned(),
        Unchecked::Unreachable(address) => {
            let host = url::Url::parse(address)
                .ok()
                .and_then(|url| Some(match url.port() {
                    Some(port) => format!("{}:{port}", url.host_str()?),
                    None => url.host_str()?.to_owned(),
                }));
            format!("Typo could not reach {}, so the key is not checked yet", host.as_deref().unwrap_or(address))
        }
        Unchecked::NoCheck => "The key is not checked yet".to_owned(),
    };
    format!(" {why}: your first message will show whether it works.")
}

#[derive(Clone, Copy)]
pub(super) enum Unchecked<'a> {
    Offline,
    Unreachable(&'a str),
    /// Typo has no way to try this provider's key.
    NoCheck,
}

/// `not_checked` for a provider whose own screen did the asking.
pub(super) fn not_checked_for(
    providers: &catalog::ProviderRegistrations,
    id: &str,
    offline: bool,
) -> Result<String, Error> {
    Ok(match setup::known_endpoint(providers, id)? {
        _ if resources::offline(offline) => not_checked(Unchecked::Offline),
        Some(endpoint) => not_checked(Unchecked::Unreachable(&endpoint.base)),
        None => not_checked(Unchecked::NoCheck),
    })
}

/// Providers with bespoke transports keep their setup and refresh paths.
fn save_key(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    id: &str,
    saved: &save::Saved,
) -> Result<bool, Error> {
    saved.can_edit()?;
    let name = crate::provider_names::shown_name(id);
    let verb = if saved.auth["key"].is_string() {
        "Replace API key"
    } else {
        "API key"
    };
    let replacing = saved.auth["key"].is_string();
    let Some((key, checked)) = read_checked_key(&agent.prompt_resources.providers, &format!("{verb} · {name}"), id, args.offline, "")? else {
        return Ok(false);
    };
    let keep = keep_default(agent, args)?;
    saved.publish(&resources::agent_dir()?, id, Some(&key), None)?;
    mark_key(id, checked)?;
    crate::radius_catalog::refresh_background(
        &agent.prompt_resources.providers,
        Some(id),
        args.offline,
    );
    refresh_current_provider(agent, id)?;
    let mut note = saved_key_note(&name, replacing);
    if saved.auth.is_null()
        && activate_model(agent, id, "", keep, sink)?
        && let Some(conn) = &agent.connection
    {
        note.push_str(&format!(" Selected {}.", conn.model));
    } else {
        agent.update_footer_providers()?;
        if let Some(conn) = &agent.connection {
            note.push_str(&format!(" You are still on {}.", conn.model));
        }
        note.push_str(" Use /model to switch.");
    }
    note.push_str(&default_note(agent)?);
    if !checked {
        note.push_str(&not_checked_for(&agent.prompt_resources.providers, id, args.offline)?);
    }
    super::emit_notice(agent.settings.fullscreen, crate::canvas::success(&note));
    Ok(true)
}

pub(super) fn add_custom_provider(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    id: Option<&str>,
    typed: &str,
) -> Result<bool, Error> {
    setup::run(agent, args, sink, id, setup::Action::Add, typed)
}

pub(super) fn login_key(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    id: &str,
) -> Result<bool, Error> {
    setup::run(agent, args, sink, Some(id), setup::Action::Key, "")
}

/// Add a new model ID to an existing built-in or custom provider in models.json.
pub(super) fn add_model(agent: &mut Agent, args: &Args, sink: &Events) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let (config, _) = agent.prompt_resources.providers.config(&dir)?;
    let active_provider = agent.connection.as_ref().map(|c| c.provider.as_str());
    let mut entries: Vec<(String, String)> = PROVIDERS
        .iter()
        .map(|&(id, name, _)| (id.to_owned(), name.to_owned()))
        .collect();
    for (id, provider) in config["providers"].entries() {
        if !entries.iter().any(|(existing, _)| existing == id) {
            entries.push((
                id.to_owned(),
                provider["name"].as_str().unwrap_or_else(|| crate::provider_names::display_name(id)).to_owned(),
            ));
        }
    }
    let saved = saved_providers(agent)?;
    let saved = |id: &str| saved.iter().find(|p| p.id == id);
    entries.sort_by_key(|(id, name)| {
        (active_provider != Some(id.as_str()), saved(id).is_none(), provider_sort_key(id, name))
    });
    let labels: Vec<String> = entries
        .iter()
        .map(|(id, name)| {
            // The same words as "Your providers", so nothing is called connected before it answered.
            let tag = match saved(id) {
                _ if active_provider == Some(id.as_str()) => "  in use".to_owned(),
                Some(provider) => format!("  {}", provider.status),
                None => String::new(),
            };
            format!("{name}{tag}\t{id}")
        })
        .collect();
    // Esc goes back one step, with what was chosen and typed still there.
    let (mut step, mut picked, mut query) = (0, None, String::new());
    let (mut model_id, mut ctx_str) = (String::new(), String::new());
    while step < 3 {
        let done = match step {
            0 => {
                let chosen = crate::session_picker::select_provider_or_new("Add a model to which provider?", &labels, &mut query, picked, false)?;
                if chosen.is_none() {
                    return Ok(false);
                }
                picked = chosen;
                true
            }
            1 => prompt_step(
                "next",
                &format!("Add a model · {}", entries[picked.unwrap_or(0)].1),
                "Type the model ID from the provider's documentation.",
                "such as qwen3:32b",
                false,
                false,
                &mut model_id,
                |id| if bare_id(id).is_empty() { Err("Enter a model ID.".into()) } else { Ok(()) },
            )?,
            _ => prompt_step(
                "save",
                &format!("Context window · {}", bare_id(&model_id)),
                "How many tokens the model can read at once. Press Enter for 128000.",
                "128000",
                false,
                true,
                &mut ctx_str,
                |input| {
                    if input.is_empty() {
                        return Ok(());
                    }
                    match input.replace([',', '_'], "").parse::<u64>() {
                        Ok(n) if n > 0 => Ok(()),
                        _ => Err("Enter a number of tokens, such as 128000.".into()),
                    }
                },
            )?,
        };
        step = if done { step + 1 } else { step - 1 };
    }
    let (provider_id, provider_name) = &entries[picked.unwrap_or(0)];
    let model_id = bare_id(&model_id).to_owned();
    let context_window: u64 = if ctx_str.is_empty() {
        128_000
    } else {
        ctx_str
            .replace([',', '_'], "")
            .parse::<u64>()
            .unwrap_or(128_000)
    };

    let keep = keep_default(agent, args)?;
    add_model_definition(&dir, &provider_id, &model_id, context_window)?;
    let _ = crate::model_config::load(&dir.join("models.json"))?;
    let mut switched = activate_model(agent, provider_id, &model_id, keep, sink)?;
    if !switched {
        // The model needs a connection: ask for the key now rather than leave it hidden.
        super::auth::login(agent, args, provider_id, sink)?;
        switched = activate_model(agent, provider_id, &model_id, keep, sink)?;
    }
    let kept = crate::model_config::kept_note();
    if switched {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::success(&format!(
                "Added {model_id} to {provider_name} and selected it.{}{kept}",
                default_note(agent)?
            )),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::warning(&format!(
                "Added {model_id} to {provider_name}. Connect {provider_name} with /login to use it.{kept}"
            )),
        );
    }
    Ok(true)
}

const HARNESS_NOTE: &str = "Coding agents that Typo can hand work to.";

fn harness_catalog_provider(spec_id: &str) -> Option<&'static str> {
    match spec_id {
        "claude" => Some(crate::claude_code::PROVIDER_NAME),
        "codex" => Some("openai-codex"),
        _ => None,
    }
}

/// Manage official external harnesses (Claude Code, OpenAI Codex, OpenCode,
/// Gemini CLI via API key, and custom ACP/CLI harnesses).
pub(super) fn manage_harnesses(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    note: &str,
) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    loop {
        crate::modal::Modal {
            rows: vec![crate::canvas::muted("Looking for coding agents on this computer…")],
            ..crate::modal::Modal::new("External coding agents")
        }
        .draw(&mut Terminal::open(Mode::DialogInput)?)?;
        let registry = crate::harness::HarnessRegistry::load(
            &agent.settings.shell.cwd,
            &dir,
            agent.prompt_resources.project_files_trusted,
        );
        let probes = registry.probe_all();
        let mut options: Vec<String> = probes
            .iter()
            .map(|p| {
                let badge = match p.auth {
                    crate::harness::HarnessAuthState::Ready => "✓ ready",
                    crate::harness::HarnessAuthState::LoginRequired => "not signed in",
                    crate::harness::HarnessAuthState::NotInstalled => "not installed",
                    crate::harness::HarnessAuthState::Unknown => "installed",
                };
                let ver = p
                    .version
                    .as_deref()
                    .map(|v| format!(" · {v}"))
                    .unwrap_or_default();
                let state = if p.enabled { "" } else { " · turned off" };
                format!("{}  {badge}{ver}{state}\t{}", p.display_name, p.id)
            })
            .collect();
        options.push("+ Add your own (ACP or command line)".to_owned());

        let Some(choice) = select_provider(&format!("External coding agents\n{note}"), &options, "")? else {
            return Ok(true);
        };
        if choice == probes.len() {
            add_custom_harness(&dir, agent.settings.fullscreen)?;
            continue;
        }
        let Some(probe) = probes.get(choice) else {
            continue;
        };
        let Some(spec) = registry.get(&probe.id).cloned() else {
            continue;
        };
        let toggle_label = if spec.enabled {
            "Turn off"
        } else {
            "Turn on"
        };
        let login_label = if probe.auth == crate::harness::HarnessAuthState::Ready {
            format!("Sign in again with `{}`", spec.login_hint())
        } else if probe.installed {
            format!("Sign in with `{}`", spec.login_hint())
        } else {
            "Check again".to_owned()
        };
        let model_label = format!("Model · {}", spec.default_model.as_deref().unwrap_or("its own default"));
        let perm_label = format!(
            "Edits · {}",
            match spec.permission_mode.as_str() {
                mode if crate::harness::only_reads(mode) => "plan only",
                crate::harness::INHERIT => "same rights as this session",
                other => other,
            }
        );
        let catalog_provider = harness_catalog_provider(&spec.id);
        let harness_models: Vec<(String, String)> = catalog_provider
            .and_then(|pid| {
                catalog::available(&agent.prompt_resources.providers)
                    .ok()
                    .map(|all| {
                        all.into_iter()
                            .filter(|m| m["provider"] == pid)
                            .filter_map(|m| {
                                let id = m["id"].as_str()?.to_owned();
                                let name = m["name"].as_str().unwrap_or(&id).to_owned();
                                Some((id, name))
                            })
                            .collect()
                    })
            })
            .unwrap_or_default();
        enum HarnessAction {
            ChooseModel,
            Login,
            Toggle,
            DefaultModel,
            Perm,
        }
        let mut items: Vec<(String, HarnessAction)> = Vec::new();
        if probe.installed && spec.enabled && !harness_models.is_empty() {
            items.push(("Choose a model".to_owned(), HarnessAction::ChooseModel));
        }
        items.push((login_label, HarnessAction::Login));
        items.push((toggle_label.to_owned(), HarnessAction::Toggle));
        items.push((model_label, HarnessAction::DefaultModel));
        items.push((perm_label, HarnessAction::Perm));
        let actions: Vec<String> = items.iter().map(|(l, _)| l.clone()).collect();
        let title = format!("{}\n{}", probe.display_name, probe.auth_detail);
        let Some(action_idx) = select_provider(&title, &actions, "")? else {
            continue;
        };
        match items[action_idx].1 {
            HarnessAction::ChooseModel => {
                if let Some(pid) = catalog_provider {
                    let current = |a: &Agent| {
                        a.connection
                            .as_ref()
                            .map(|c| (c.provider.clone(), c.model.clone()))
                    };
                    let before = current(agent);
                    super::select_model(
                        agent,
                        args,
                        agent.settings.fullscreen,
                        &format!("{pid}/"),
                        sink,
                    )?;
                    if before != current(agent) {
                        return Ok(true);
                    }
                }
            }
            HarnessAction::Login => {
                if !probe.installed {
                    continue;
                }
                let (bin, login_args) = if let Some((first, rest)) = spec.login_command.split_first() {
                    (first.clone(), rest.to_vec())
                } else {
                    (spec.command.clone(), vec!["login".to_owned()])
                };
                let status = std::process::Command::new(&bin)
                    .args(&login_args)
                    .stdin(std::process::Stdio::inherit())
                    .stdout(std::process::Stdio::inherit())
                    .stderr(std::process::Stdio::inherit())
                    .status();
                match status {
                    Ok(s) if s.success() => super::emit_notice(
                        agent.settings.fullscreen,
                        crate::canvas::success(&format!(
                            "✓ Official CLI login finished for {} (`{}`).",
                            spec.display_name, spec.id
                        )),
                    ),
                    Ok(s) => super::emit_notice(
                        agent.settings.fullscreen,
                        crate::canvas::warning(&format!(
                            "`{}` exited with {:?}.",
                            spec.login_hint(),
                            s.code()
                        )),
                    ),
                    Err(e) => super::emit_notice(
                        agent.settings.fullscreen,
                        crate::canvas::error(&format!("Could not run `{}`: {e}", spec.login_hint())),
                    ),
                }
            }
            HarnessAction::Toggle => {
                let next_enabled = !spec.enabled;
                let id = spec.id.clone();
                resources::update_global_settings(|settings| {
                    if !settings["harnesses"].is_object() {
                        settings["harnesses"] = Value::new_object();
                    }
                    if !settings["harnesses"][id.as_str()].is_object() {
                        settings["harnesses"][id.as_str()] = Value::new_object();
                    }
                    settings["harnesses"][id.as_str()]["enabled"] = next_enabled.into();
                    Ok(())
                })?;
            }
            HarnessAction::DefaultModel => {
                let chosen: Option<String> = if !harness_models.is_empty() {
                    let current = spec.default_model.as_deref().unwrap_or("");
                    let mut opts = Vec::with_capacity(harness_models.len() + 2);
                    let def_mark = if current.is_empty() { "✓ " } else { "  " };
                    opts.push(format!("{def_mark}Use its own default\tdefault"));
                    for (mid, mname) in &harness_models {
                        let mark = if current == mid { "✓ " } else { "  " };
                        if mname != mid {
                            opts.push(format!("{mark}{mid} · {mname}\t{mid} {mname}"));
                        } else {
                            opts.push(format!("{mark}{mid}\t{mid}"));
                        }
                    }
                    opts.push("  Enter custom model id…\tcustom".to_owned());
                    let title = format!("Model · {}\nChoose a default model for {}.", spec.display_name, spec.display_name);
                    match select_provider(&title, &opts, "")? {
                        None => None,
                        Some(0) => Some(String::new()),
                        Some(idx) if idx <= harness_models.len() => Some(harness_models[idx - 1].0.clone()),
                        Some(_) => prompt_field(
                            &format!("Model · {}", spec.display_name),
                            "Leave blank to use its own default.",
                            current,
                            false,
                            true,
                        )?,
                    }
                } else {
                    prompt_field(
                        &format!("Model · {}", spec.display_name),
                        "Leave blank to use its own default.",
                        spec.default_model.as_deref().unwrap_or(""),
                        false,
                        true,
                    )?
                };
                if let Some(m) = chosen {
                    let id = spec.id.clone();
                    resources::update_global_settings(|settings| {
                        if !settings["harnesses"].is_object() {
                            settings["harnesses"] = Value::new_object();
                        }
                        if !settings["harnesses"][id.as_str()].is_object() {
                            settings["harnesses"][id.as_str()] = Value::new_object();
                        }
                        settings["harnesses"][id.as_str()]["defaultModel"] = m.as_str().into();
                        Ok(())
                    })?;
                }
            }
            HarnessAction::Perm => {
                let next_mode = if crate::harness::only_reads(&spec.permission_mode) {
                    crate::harness::INHERIT
                } else {
                    "plan"
                };
                let id = spec.id.clone();
                resources::update_global_settings(|settings| {
                    if !settings["harnesses"].is_object() {
                        settings["harnesses"] = Value::new_object();
                    }
                    if !settings["harnesses"][id.as_str()].is_object() {
                        settings["harnesses"][id.as_str()] = Value::new_object();
                    }
                    settings["harnesses"][id.as_str()]["permissionMode"] = next_mode.into();
                    Ok(())
                })?;
            }
        }
    }
}

fn add_custom_harness(dir: &std::path::Path, fullscreen: bool) -> Result<(), Error> {
    let proto_choices = [
        "acp",
        "claude-stream-json",
        "codex-exec-json",
        "opencode-jsonl",
    ];
    // Esc goes back one step, with what was typed still there.
    let (mut step, mut protocol) = (0, String::new());
    let (mut id, mut command, mut args_raw) = (String::new(), String::new(), String::new());
    while step < 4 {
        let done = match step {
            0 => prompt_step(
                "next",
                "Add a coding agent",
                "A short name, with letters, digits and dashes.",
                "my-acp-agent",
                false,
                false,
                &mut id,
                |s| {
                    crate::hot_reload::validate_slug(s)
                        .map(|_| ())
                        .map_err(|_| "Use up to 64 letters, digits, - and _, starting with a letter or digit.".into())
                },
            )?,
            1 => prompt_step("next", &format!("Command · {id}"), "The program to run, or its full path.", "my-agent", false, false, &mut command, |_| Ok(()))?,
            2 => prompt_step("next", &format!("Arguments · {id}"), "Separate them with spaces, or leave this blank.", "acp --stdio", false, true, &mut args_raw, |_| Ok(()))?,
            _ => match crate::session_picker::select_dialog(&format!("Protocol · {id}"), &proto_choices)? {
                Some(chosen) => {
                    protocol = chosen;
                    true
                }
                None => false,
            },
        };
        if !done && step == 0 {
            return Ok(());
        }
        step = if done { step + 1 } else { step - 1 };
    }
    let mut args_arr = Value::new_array();
    for part in args_raw.split_whitespace() {
        let _ = args_arr.push(part);
    }
    resources::update_json(dir, "harnesses.json", |doc| {
        if !doc["harnesses"].is_object() {
            doc["harnesses"] = Value::new_object();
        }
        doc["harnesses"][id.as_str()] = object! {
            displayName: id.as_str(),
            protocol: protocol.as_str(),
            command: command.as_str(),
            args: args_arr.clone(),
            enabled: true,
        };
        Ok(())
    })?;
    super::emit_notice(
        fullscreen,
        crate::canvas::success(&format!(
            "Added {id}. Typo's agents can now use it."
        )),
    );
    Ok(())
}

/// Every provider Typo knows by name, as search words for the row that connects one.
fn known_provider_words() -> String {
    PROVIDERS
        .iter()
        .map(|&(id, name, _)| (id, name))
        .chain(crate::provider_names::STOCK.iter().map(|&(id, name, ..)| (id, name)))
        .map(|(id, name)| format!("{id} {name} {}", crate::provider_names::also(id)))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Interactive `/provider` and `/setup` hub.
/// The provider list, reporting whether something was connected or added.
pub(super) fn connect(agent: &mut Agent, args: &Args, sink: &Events) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let state = || -> Result<_, Error> {
        Ok((resources::auth_config(&dir)?, resources::config(&dir, "models.json")?))
    };
    let before = state()?;
    // Reconnecting something already saved changes no file, and is still done.
    let done = super::auth::login(agent, args, "", sink)?;
    agent.update_footer_providers()?;
    Ok(done || before != state()?)
}

pub(super) fn run(agent: &mut Agent, args: &Args, arg: &str, sink: &Events) -> Result<bool, Error> {
    // Only the command ignores case: an address after it can depend on it.
    let sub = arg.trim();
    let (command, rest) = sub.split_once(char::is_whitespace).unwrap_or((sub, ""));
    match command.to_ascii_lowercase().as_str() {
        "key" | "api" | "apikey" | "api-key" => {
            return manage(agent, args, sink, rest.trim(), setup::Action::Key);
        }
        "models" | "refresh" => {
            return manage(agent, args, sink, rest.trim(), setup::Action::Models);
        }
        "custom" | "add" | "new" => return add_custom_provider(agent, args, sink, None, rest.trim()),
        "remove" | "delete" | "rm" => {
            let mut saved = saved_providers(agent)?;
            saved.retain(|p| p.stored);
            let entries: Vec<_> = saved.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
            if saved.is_empty() {
                super::emit_notice(agent.settings.fullscreen, "You have no saved providers to remove.");
                return Ok(true);
            }
            let labels: Vec<_> = saved.iter().map(|p| format!("{}\t{}", p.name, p.id)).collect();
            let index = match resolve_provider_reference(&entries, rest.trim()) {
                Some(index) => Some(index),
                None => select_provider("Remove which provider?", &labels, rest.trim())?,
            };
            return index.map_or(Ok(false), |index| remove_provider(agent, &saved[index]));
        }
        "model" | "add-model" => return add_model(agent, args, sink),
        "harnesses" | "harness" | "subscriptions" | "subscription" => {
            return manage_harnesses(agent, args, sink, HARNESS_NOTE);
        }
        "oauth" | "login" | "account" => {
            super::auth::login_account(agent, args, rest.trim(), sink)?;
            agent.update_footer_providers()?;
            return Ok(true);
        }
        "" => {}
        _ => {
            // Allow `/provider anthropic` as a direct shortcut to `/login anthropic`.
            super::auth::login(agent, args, arg.trim(), sink)?;
            agent.update_footer_providers()?;
            return Ok(true);
        }
    }
    // Esc from a provider comes back to its row.
    let mut at = None;
    // What just happened, shown on the list: the message in the chat is behind it.
    let mut note = String::new();
    let mut typed = String::new();
    loop {
        let mut saved = saved_providers(agent)?;
        // Only here: first-run and the other lists keep counting what Typo saved.
        if let Some(claude) = claude_row(agent).filter(|_| !saved.iter().any(|p| p.id == crate::claude_code::PROVIDER)) {
            saved.push(claude);
        }
        let mut options: Vec<String> = Vec::new();
        options.push(format!("+ Connect a provider\tadd new login sign in key url address local {}", known_provider_words()));
        options.push("+ Add a model by its ID\tmanual custom".into());
        options.push("External coding agents\tclaude code codex opencode gemini cli harness".into());
        // As in `/login`: text that matches nothing goes to the last row, which can be an address.
        options.push("+ Add a provider by address\tanother url custom local server endpoint".into());
        let mut said = std::mem::take(&mut note);
        if said.is_empty() && !crate::freepi::tools::has_web_account() {
            said = "Signing in to FreePi with /login adds web search to any model.".to_owned();
        }
        let claude = saved.iter().any(|p| p.id == crate::claude_code::PROVIDER).then(|| agent.settings.shell.cwd.clone());
        let picked = match overview::show(&saved, &mut typed, &mut at, &said, &agent.prompt_resources.providers, args.offline, claude)? {
            None => return Ok(false),
            Some(overview::Pick::Provider(index)) => Some(index),
            Some(overview::Pick::AddAccount(index)) => {
                let dir = resources::agent_dir()?;
                note = if saved[index].id == crate::plan_usage::CODEX {
                    codex_accounts::add(&dir)?.unwrap_or_default()
                } else {
                    claude_accounts::add_from_page(agent.settings.fullscreen, &dir)?
                };
                continue;
            }
            Some(overview::Pick::Connect) => {
                let title = "Connect";
                let _esc = crate::modal::esc_says("back");
                // Text that matched no provider goes to adding an address.
                match crate::session_picker::select_provider_or_new(title, &options, &mut typed, None, true)? {
                    None => continue,
                    Some(choice) => Some(saved.len() + choice),
                }
            }
        };
        // A search that found its row is done; an address that is being added stays.
        if picked.is_some_and(|index| index + 1 < saved.len() + options.len()) {
            typed.clear();
        }
        let _esc = crate::modal::esc_says("back");
        let done = match picked {
            None => return Ok(false),
            Some(index) if saved.get(index).is_some_and(|p| p.id == crate::claude_code::PROVIDER) => claude_menu(agent, args, sink)?,
            // A row of one of several Codex accounts: that account's menu.
            Some(index) if saved.get(index).is_some_and(|p| p.id == crate::plan_usage::CODEX) && overview::opened_account().is_some() => {
                let has_models = catalog::available(&agent.prompt_resources.providers)?.iter().any(|m| m["provider"] == crate::plan_usage::CODEX);
                match codex_accounts::menu(agent.settings.fullscreen, overview::opened_account().as_deref(), has_models)? {
                    codex_accounts::Then::Model => {
                        let model = |agent: &Agent| agent.connection.as_ref().map(|c| (c.provider.clone(), c.model.clone()));
                        let before = model(agent);
                        super::select_model(agent, args, agent.settings.fullscreen, &format!("{}/", crate::plan_usage::CODEX), sink)?;
                        before != model(agent)
                    }
                    _ => false,
                }
            }
            Some(index) if index < saved.len() => {
                let provider = &saved[index];
                // It may be renamed in there before it is removed.
                let mut name = String::new();
                let done = provider_menu(agent, args, sink, provider, String::new(), &mut name)?;
                if !done && !saved_providers(agent)?.iter().any(|p| p.id == provider.id) {
                    note = if crate::freepi::is_freepi_provider(&provider.id) {
                        format!("Signed out of {name}.")
                    } else {
                        format!("Removed {name}.")
                    };
                }
                done
            }
            Some(index) => match index - saved.len() {
                0 => connect(agent, args, sink)?,
                1 => add_model(agent, args, sink)?,
                2 => {
                    manage_harnesses(agent, args, sink, HARNESS_NOTE)?;
                    false
                }
                _ => {
                    // Only an address or a key is worth carrying over, and a key never stays on this screen.
                    let entered = if is_address_or_key(&typed) { typed.clone() } else { String::new() };
                    if is_key(&typed) {
                        typed.clear();
                    }
                    add_custom_provider(agent, args, sink, None, &entered)?
                }
            },
        };
        if done {
            return Ok(true);
        }
    }
}

#[cfg_attr(test, derive(Default))]
struct SavedProvider {
    id: String,
    name: String,
    status: String,
    active: bool,
    /// The address is one the user gave, so it can be changed.
    own_address: bool,
    has_key: bool,
    /// Keys saved in auth.json: the main one and the extra ones.
    keys: usize,
    /// Those of them that requests can use.
    usable: usize,
    /// Typo saved something for it; otherwise an environment variable connects it.
    stored: bool,
    /// Signed in with an account instead of a key.
    account: bool,
    /// The model in use, when this provider is the one in use.
    model: Option<String>,
    /// Its address is on this computer or a local or private network.
    local: bool,
    /// A subscription, as the footer decides it.
    subscription: bool,
}

/// Providers the user connected or added, the one in use first.
fn saved_providers(agent: &Agent) -> Result<Vec<SavedProvider>, Error> {
    let dir = resources::agent_dir()?;
    let auth = resources::usable_auth_config(&dir)?;
    let disk = resources::config(&dir, "models.json")?;
    let active = agent.connection.as_ref().map(|c| c.provider.as_str());
    let mut ids: Vec<&str> = auth
        .entries()
        .filter(|(_, record)| matches!(record["type"].as_str(), Some("api_key" | "oauth")))
        .map(|(id, _)| id)
        .collect();
    // Codex accounts parked beside no sign-in in use (after /logout) stay reachable here.
    if !ids.contains(&crate::plan_usage::CODEX) && auth[crate::account_records::PARKED][crate::plan_usage::CODEX].is_object() {
        ids.push(crate::plan_usage::CODEX);
    }
    for (id, provider) in disk["providers"].entries() {
        if !ids.contains(&id) && provider["baseUrl"].is_string() {
            ids.push(id);
        }
    }
    let from_env = |id: &str| {
        catalog::env_name(id).is_some_and(|name| std::env::var(name).is_ok_and(|key| !key.is_empty()))
    };
    let known = ids.len();
    for &(id, _, _) in PROVIDERS {
        if !ids.contains(&id) && !crate::freepi::is_freepi_provider(id) && from_env(id) {
            ids.push(id);
        }
    }
    let environment: Vec<&str> = ids[known..].to_vec();
    let count = |id: &str| crate::connection::key_count(&auth[id]);
    let usable = |id: &str| count(id).min(1 + crate::connection::extra_keys(&auth[id]).len());
    let mut saved: Vec<_> = ids
        .into_iter()
        .map(|id| SavedProvider {
            id: id.to_owned(),
            name: super::printable(
                disk["providers"][id]["name"]
                    .as_str()
                    .unwrap_or_else(|| crate::provider_names::display_name(id)),
            ),
            keys: count(id),
            usable: usable(id),
            status: {
                let unchecked = auth[id]["unchecked"] == true;
                let keyless = disk["providers"][id]["apiKey"] == "local" && !auth[id].is_object();
                let status = match &agent.connection {
                    Some(c) if c.provider == id && unchecked => format!("in use · {} · key not checked", c.model),
                    // Signed out while still selected: say the key is gone.
                    Some(c) if c.provider == id && !auth[id].is_object() && !keyless && !environment.contains(&id)
                        && !disk["providers"][id].has_key("apiKey") && disk["providers"][id]["typoSetup"] == true =>
                    {
                        format!("in use · {} · no key saved", c.model)
                    }
                    Some(c) if c.provider == id => format!("in use · {}", c.model),
                    _ if environment.contains(&id) => "key from your environment".into(),
                    _ if unchecked => "key saved, not checked".into(),
                    _ if auth[id].is_object() => "connected".into(),
                    _ => match crate::catalog::unset_key_names(&disk["providers"][id]) {
                        names if names.is_empty() => match disk["providers"][id]["apiKey"].as_str() {
                            Some(key) if key != "local" => "key in models.json".into(),
                            _ => "added, no key saved".into(),
                        },
                        names => format!("needs {}, which is not set", names.join(", ")),
                    },
                };
                match usable(id) {
                    keys @ 2.. => format!("{status} · {keys} keys"),
                    _ => status,
                }
            },
            active: active == Some(id),
            own_address: disk["providers"][id]["baseUrl"].is_string() && !crate::freepi::is_freepi_provider(id),
            has_key: auth[id].is_object() || environment.contains(&id) || disk["providers"][id]["apiKey"].as_str().is_some_and(|key| key != "local"),
            stored: !environment.contains(&id),
            account: auth[id]["type"] == "oauth" || crate::freepi::is_freepi_provider(id),
            model: agent.connection.as_ref().filter(|c| c.provider == id).map(|c| super::printable(&c.model)),
            local: disk["providers"][id]["baseUrl"].as_str().is_some_and(endpoint::is_private_address),
            subscription: crate::footer::using_subscription(id, &agent.prompt_resources.providers),
        })
        .collect();
    saved.sort_by_cached_key(|p| (active != Some(p.id.as_str()), p.name.to_lowercase()));
    Ok(saved)
}

/// Claude Code, for the overview: listed when it is installed or in use. Typo saves nothing
/// for it, so it is not one of [`saved_providers`].
fn claude_row(agent: &Agent) -> Option<SavedProvider> {
    let id = crate::claude_code::PROVIDER;
    let model = agent.connection.as_ref().filter(|c| c.provider == id).map(|c| super::printable(&c.model));
    if model.is_none() && !crate::claude_code::installed() {
        return None;
    }
    let (paid, _) = crate::claude_code::paid_by();
    Some(SavedProvider {
        id: id.to_owned(),
        name: "Claude".to_owned(),
        status: crate::claude_code::status_words(crate::claude_code::ran_before(), model.is_some(), paid),
        active: model.is_some(),
        own_address: false,
        has_key: false,
        keys: 0,
        usable: 0,
        stored: false,
        account: true,
        model,
        local: false,
        subscription: crate::claude_code::is_subscription(paid),
    })
}

const CHOOSE_PAYER: &str = "Choose what pays for Claude Code";
const CHANGE_PAYER: &str = "Change what pays";

/// What Claude's menu offers: Typo stores no key, address or sign-in for it. `payer` is the
/// answer about a key in the terminal, when there is one: unanswered, choosing comes first.
fn claude_choices(has_models: bool, payer: Option<Option<bool>>) -> Vec<&'static str> {
    match (has_models, payer) {
        (false, _) => Vec::new(),
        (true, Some(None)) => vec![CHOOSE_PAYER, "Choose a model"],
        (true, Some(Some(_))) => vec!["Choose a model", CHANGE_PAYER],
        (true, None) => vec!["Choose a model"],
    }
}

/// Claude's accounts and models. Claude Code signs itself in; Typo lends it the terminal.
fn claude_menu(agent: &mut Agent, args: &Args, sink: &Events) -> Result<bool, Error> {
    let id = crate::claude_code::PROVIDER;
    let has_models = catalog::available(&agent.prompt_resources.providers)?.iter().any(|m| m["provider"] == id);
    let account = overview::opened_account();
    // What pays is a question of the first account alone: an added folder never has the key.
    let shown = match &account {
        Some(id) => id.clone(),
        None => crate::accounts::claude_in_use(&crate::resources::agent_dir()?).id,
    };
    let choices = claude_choices(has_models, crate::claude_code::payer_choice_for(&shown));
    if choices.is_empty() {
        super::emit_notice(agent.settings.fullscreen, crate::claude_code::NOT_INSTALLED);
        return Ok(false);
    }
    // What pays, after the account's own entries; first with one account while unanswered.
    let payer: Vec<&'static str> = choices.iter().copied().filter(|c| *c != "Choose a model").collect();
    let unanswered = choices.first() == Some(&CHOOSE_PAYER);
    let (then, _) = claude_accounts::menu(agent.settings.fullscreen, account.as_deref(), has_models, &payer, unanswered)?;
    match then {
        claude_accounts::Then::Nothing => Ok(false),
        claude_accounts::Then::Payer => {
            // Back on the page, on Claude's row; a new answer reads its limits at once.
            crate::claude_code::ask_payer(true)?;
            Ok(false)
        }
        claude_accounts::Then::Model => {
            let model = |agent: &Agent| agent.connection.as_ref().map(|c| (c.provider.clone(), c.model.clone()));
            let before = model(agent);
            super::select_model(agent, args, agent.settings.fullscreen, &format!("{id}/"), sink)?;
            Ok(before != model(agent))
        }
    }
}

pub(super) fn has_saved(agent: &Agent) -> Result<bool, Error> {
    Ok(!saved_providers(agent)?.is_empty())
}

fn provider_menu(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    provider: &SavedProvider,
    // What just happened on a screen below this one.
    mut note: String,
    // The name it had last.
    name: &mut String,
) -> Result<bool, Error> {
    name.clone_from(&provider.name);
    #[derive(Clone, Copy)]
    enum Do {
        Models,
        Reload,
        Key,
        AddKey,
        ExtraKeys,
        RemoveKey,
        Edit,
        Account,
        AddAccount,
        Remove,
    }
    let id = provider.id.as_str();
    let has_models = catalog::available(&agent.prompt_resources.providers)?
        .iter()
        .any(|m| m["provider"] == id);
    let mut choices = Vec::new();
    if has_models {
        choices.push(("Choose a model", Do::Models));
    }
    if provider.account {
        choices.push(("Sign in again", Do::Account));
        if id == crate::plan_usage::CODEX {
            choices.push(("Add another account", Do::AddAccount));
        }
    } else {
        if setup::can_list(id)? {
            choices.push(("Load its models", Do::Reload));
        }
        choices.push((if !provider.stored || !provider.has_key { "Add a key" } else { "Replace the key" }, Do::Key));
        if keys::allowed(id, provider.keys) {
            choices.push(("Add another key", Do::AddKey));
            if provider.keys > 1 {
                choices.push(("See or remove extra keys", Do::ExtraKeys));
            }
        }
        // Without an address of its own, removing the provider is the same thing.
        if provider.own_address && provider.keys > 0 {
            choices.push((if provider.keys > 1 { "Remove all its keys" } else { "Remove the key" }, Do::RemoveKey));
        }
    }
    if provider.own_address {
        choices.push(("Provider options: name, address, format", Do::Edit));
    }
    if provider.stored {
        choices.push((if crate::freepi::is_freepi_provider(id) { "Sign out" } else if provider.own_address { "Remove the provider" } else { "Remove" }, Do::Remove));
    }
    let labels: Vec<_> = choices.iter().map(|(label, _)| (*label).to_owned()).collect();
    // Two servers can offer the same models: the address tells them apart.
    let title = match resources::config(&resources::agent_dir()?, "models.json")?["providers"][id]["baseUrl"].as_str() {
        Some(address) => format!("{}\n{}", provider.name, super::printable(address)),
        None => provider.name.clone(),
    };
    let title = match provider.usable {
        _ if provider.has_key && !provider.stored => {
            format!("{title}\nIts key comes from your environment. Save one here to use several keys.")
        }
        keys @ 2.. => format!("{title}\n{keys} keys share the work."),
        _ => title,
    };
    let title = if id == "anthropic" {
        format!("{title}\nFor a Claude Pro/Max subscription, use Claude Code under Subscriptions.")
    } else {
        title
    };
    let title = match std::mem::take(&mut note) {
        done if done.is_empty() => title,
        done => format!("{title}\n{done}"),
    };
    let Some(index) = select_provider(&title, &labels, "")? else {
        return Ok(false);
    };
    let done = match choices[index].1 {
        Do::Models => {
            let model = |agent: &Agent| agent.connection.as_ref().map(|c| (c.provider.clone(), c.model.clone()));
            let before = model(agent);
            super::select_model(agent, args, agent.settings.fullscreen, &format!("{id}/"), sink)?;
            Ok(before != model(agent))
        }
        Do::Reload => setup::run(agent, args, sink, Some(id), setup::Action::Models, ""),
        Do::Key => setup::run(agent, args, sink, Some(id), setup::Action::Key, ""),
        Do::AddKey => {
            note = keys::add(agent, args, id, &provider.name)?;
            Ok(false)
        }
        Do::ExtraKeys => {
            note = keys::manage(agent, id, &provider.name)?;
            Ok(false)
        }
        Do::RemoveKey => {
            let dir = resources::agent_dir()?;
            let auth = resources::auth_config(&dir)?;
            if super::auth::remove_key(agent, &dir, &auth, id, &provider.name, false)? {
                agent.update_footer_providers()?;
                note = "Removed its key.".into();
            }
            Ok(false)
        }
        Do::Edit => {
            let done = setup::edit(agent, args, sink, id)?;
            if let Some(now) = saved_providers(agent)?.iter().find(|p| p.id == provider.id && p.name != provider.name) {
                note = format!("Renamed {} to {}.", provider.name, now.name);
            }
            Ok(done)
        }
        Do::Account => {
            super::auth::login_account(agent, args, id, sink)
        }
        Do::AddAccount => {
            note = codex_accounts::add(&resources::agent_dir()?)?.unwrap_or_default();
            Ok(false)
        }
        // Once removed, the check below goes back to the list. Esc on the question stays here.
        Do::Remove => remove_provider(agent, provider).map(|_| false),
    }?;
    if done {
        return Ok(true);
    }
    // Esc goes back one screen: to this provider, with what is now true of it.
    match saved_providers(agent)?.iter().find(|p| p.id == provider.id) {
        Some(provider) => provider_menu(agent, args, sink, provider, note, name),
        None => Ok(false),
    }
}

/// A server on this computer that lost its key is asked without one from now on, as when it is
/// added without a key.
pub(super) fn keep_without_key(dir: &std::path::Path, id: &str) -> Result<(), Error> {
    let provider = &resources::config(dir, "models.json")?["providers"][id];
    let local = provider["baseUrl"].as_str().and_then(|base| endpoint::parse(base).ok()).is_some_and(|ep| endpoint::is_local(&ep));
    if provider["typoSetup"] != true || provider.has_key("apiKey") || !local || catalog::env_name(id).is_some() {
        return Ok(());
    }
    resources::update_json_if(dir, "models.json", || resources::config(dir, "models.json"), |doc| {
        doc["providers"][id]["apiKey"] = "local".into();
        Ok(true)
    })?;
    Ok(())
}

/// Forget a provider: its key or sign-in, and the address and models Typo saved for it.
fn remove_provider(agent: &mut Agent, provider: &SavedProvider) -> Result<bool, Error> {
    let id = provider.id.as_str();
    let name = &provider.name;
    let dir = resources::agent_dir()?;
    if crate::freepi::is_freepi_provider(id) {
        if !crate::session_picker::confirm(&format!("Sign out of {name}? You can sign in again at any time."))? {
            return Ok(false);
        }
        let message = crate::freepi::auth::run_logout(&dir)?;
        let next = super::auth::after_removal(agent, id)?;
        super::emit_notice(agent.settings.fullscreen, format!("{message}{next}"));
        return Ok(true);
    }
    let configured = resources::config(&dir, "models.json")?["providers"].has_key(id);
    // Codex: every account confirmed, by its id, also those parked beside the one in use.
    let codex: Vec<String> = (id == crate::plan_usage::CODEX)
        .then(|| crate::account_records::read(&dir, id).ok())
        .flatten()
        .map(|doc| crate::account_records::accounts(&doc, id).list.into_iter().map(|account| account.id).collect())
        .unwrap_or_default();
    let forgets = match (provider.account || !codex.is_empty(), configured, provider.has_key) {
        (true, true, _) => "sign-in and its settings in models.json",
        (true, false, _) => "sign-in",
        (false, true, true) => "key, address and saved models",
        (false, true, false) => "address and saved models",
        (false, false, _) => "key",
    };
    let forgets = match provider.keys {
        keys @ 2.. => forgets.replacen("key", &format!("{keys} keys"), 1),
        _ => forgets.to_owned(),
    };
    let (forgets, one) = match codex.len() {
        accounts @ 2.. => (forgets.replacen("sign-in", &format!("{accounts} account sign-ins"), 1), " To remove just one, open its row in /provider."),
        _ => (forgets, ""),
    };
    let in_use = if provider.active { " You are using it now, so you will need to choose another model." } else { "" };
    if !crate::session_picker::confirm(&format!(
        "Remove {name}? Typo forgets its {forgets}.{in_use}{one} You can connect it again at any time."
    ))? {
        return Ok(false);
    }
    if codex.is_empty() {
        resources::update_auth_json(&dir, |doc| {
            doc.remove(id);
            Ok(true)
        })?;
    } else {
        crate::account_records::change(&dir, id, |doc| crate::account_records::remove_all_confirmed(doc, id, &codex))?;
        for account in &codex {
            crate::plan_usage::forget(&crate::plan_usage::key(id, account));
        }
    }
    // Written only when something changes, so the file keeps its comments and layout.
    resources::update_json_if(
        &dir,
        "models.json",
        || resources::config(&dir, "models.json"),
        |doc| {
            let found = doc["providers"].has_key(id);
            if found {
                doc["providers"].remove(id);
            }
            Ok(found)
        },
    )?;
    // A favourite of a removed provider would stay in /model and lead nowhere.
    agent.scope.retain(|favourite| favourite.model["provider"] != id);
    let was_default = resources::config(&dir, "settings.json")?["defaultProvider"] == id;
    // Otherwise Typo keeps looking for it, and the next model chosen is not remembered.
    resources::update_json_if(
        &dir,
        "settings.json",
        || resources::config(&dir, "settings.json"),
        |doc| {
            let default = doc["defaultProvider"] == id;
            if default {
                doc.remove("defaultProvider");
                doc.remove("defaultModel");
                // Typo must not start on some other provider nobody chose.
                doc["removedDefaultProvider"] = name.as_str().into();
            }
            Ok(default)
        },
    )?;
    let mut message = format!("Removed {name}.");
    message.push_str(super::auth::after_removal(agent, id)?);
    if was_default && agent.connection.is_some() {
        message.push_str(" It was your default: choose a new one with Ctrl+S in /model.");
    }
    message.push_str(&crate::model_config::kept_note());
    agent.update_footer_providers()?;
    super::emit_notice(agent.settings.fullscreen, crate::canvas::success(&message));
    Ok(true)
}

#[cfg(test)]
mod provider_selection_regressions {
    use super::*;

    #[test]
    fn claude_offers_only_what_typo_can_do_for_it() {
        assert_eq!(claude_choices(true, None), ["Choose a model"]);
        assert!(claude_choices(false, None).is_empty());
        assert!(claude_choices(false, Some(None)).is_empty());
        // A key in the terminal and no answer yet: choosing what pays comes first.
        assert_eq!(claude_choices(true, Some(None)), [CHOOSE_PAYER, "Choose a model"]);
        assert_eq!(claude_choices(true, Some(Some(true))), ["Choose a model", CHANGE_PAYER]);
        assert_eq!(claude_choices(true, Some(Some(false))), ["Choose a model", CHANGE_PAYER]);
        for payer in [None, Some(None), Some(Some(true))] {
            for missing in ["Remove", "address", "key", "Sign out"] {
                assert!(!claude_choices(true, payer).iter().any(|c| c.contains(missing)), "{missing}");
            }
        }
    }

    #[test]
    fn canonical_provider_id_precedes_a_custom_display_name() {
        let entries = vec![
            ("custom-openai".to_owned(), "OpenAI".to_owned()),
            ("openai".to_owned(), "OpenAI".to_owned()),
        ];
        assert_eq!(resolve_provider_reference(&entries, "openai"), Some(1));
    }

    #[test]
    fn known_provider_alias_resolves_to_its_canonical_id() {
        let entries = vec![
            ("custom-claude".to_owned(), "Claude".to_owned()),
            ("anthropic".to_owned(), "Anthropic".to_owned()),
        ];
        assert_eq!(resolve_provider_reference(&entries, "Claude"), Some(1));
    }

    #[test]
    fn ambiguous_provider_display_name_requires_picker_choice() {
        let entries = vec![
            ("east".to_owned(), "Gateway".to_owned()),
            ("west".to_owned(), "Gateway".to_owned()),
        ];
        assert_eq!(resolve_provider_reference(&entries, "Gateway"), None);
    }
}
/// Add a model to a provider in `models.json`. A model that is already listed
/// leaves the file, and its comments, alone.
fn add_model_definition(
    dir: &std::path::Path,
    provider_id: &str,
    model_id: &str,
    context_window: u64,
) -> Result<(), Error> {
    let read = || resources::config(dir, "models.json");
    resources::update_json_if(dir, "models.json", read, |doc| {
        if !doc["providers"].is_object() {
            doc["providers"] = Value::new_object();
        }
        let mut entry = if doc["providers"][provider_id].is_object() {
            doc["providers"][provider_id].clone()
        } else {
            Value::new_object()
        };
        if !entry["models"].is_array() {
            entry["models"] = Value::new_array();
        }
        let exists = entry["models"]
            .members()
            .any(|m| m["id"].as_str() == Some(model_id));
        if !exists {
            entry["models"].push(object! {
                id: model_id,
                name: model_id,
                contextWindow: context_window,
                maxTokens: 16384
            })?;
        }
        doc["providers"][provider_id] = entry;
        Ok(!exists)
    })?;
    Ok(())
}


#[cfg(test)]
mod add_model_tests {
    #[test]
    fn adding_a_listed_model_leaves_the_file_and_its_comments_alone() {
        let dir = std::env::temp_dir().join(format!("typo-add-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = "{\n  // my server\n  \"providers\": {\"local\": {\"models\": [{\"id\": \"m\"}]}}\n}\n";
        std::fs::write(dir.join("models.json"), text).unwrap();
        super::add_model_definition(&dir, "local", "m", 8000).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("models.json")).unwrap(), text);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod field_tests {
    #[test]
    fn the_cursor_moves_by_characters_and_stays_in_the_field() {
        assert_eq!(super::byte_at("héllo", 0), 6);
        assert_eq!(super::byte_at("héllo", 4), 1);
        assert_eq!(super::byte_at("héllo", 9), 0);
        assert_eq!(super::edited("abcdef", 1, 4, false), "a\x1b[7mb\x1b[27mcd");
        assert_eq!(super::edited("abcdef", 5, 4, true), "•••\x1b[7m•\x1b[27m");
    }
}

#[cfg(test)]
mod model_id_tests {
    #[test]
    fn quotes_and_spaces_around_a_model_id_are_dropped() {
        for typed in ["\"qwen3:32b\"", " 'qwen3:32b' ", "`qwen3:32b`", "\u{201c}qwen3:32b\u{201d}", "\" qwen3:32b \""] {
            assert_eq!(super::bare_id(typed), "qwen3:32b", "{typed}");
        }
        assert_eq!(super::bare_id("\"\""), "");
    }
}

#[cfg(test)]
mod field_row_tests {
    #[test]
    fn a_short_screen_keeps_the_field_and_its_message() {
        let lines = |name: &str, count| (0..count).map(|n| format!("{name}{n}")).collect::<Vec<_>>();
        for room in [4, 8, 30] {
            let mut rows = super::field_rows(lines("about", 7), "› key".into(), lines("error", 3), room);
            rows.truncate(room);
            assert!(rows.contains(&"› key".to_owned()) && rows.contains(&"error2".to_owned()), "{room}: {rows:?}");
        }
    }
}
