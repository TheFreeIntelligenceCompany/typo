//! Endpoint-first setup and key repair share the same model list and recovery steps.
use super::{
    Agent, Answer, Args, Error, Events, Field, Key, Mode, Terminal, catalog,
    endpoint::{self, Endpoint},
    resources,
    save::Saved,
    select_provider,
};
use crate::{
    canvas,
    catalog::{DiscoveredModel, DiscoveryError},
    provider::Cancellation,
};
use std::time::Duration;

const FORMATS: &[(&str, &str)] = &[
    ("openai-completions", "OpenAI Chat Completions"),
    ("openai-responses", "OpenAI Responses"),
    ("anthropic-messages", "Anthropic Messages"),
    ("google-generative-ai", "Google Gemini"),
];

fn format_name(api: &str) -> &'static str {
    FORMATS
        .iter()
        .find(|(key, _)| *key == api)
        .map_or("Custom", |(_, name)| name)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Add,
    Key,
    Models,
}

/// A hosted provider Typo already supports, by name or by its own address.
fn known_provider(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let named = crate::provider_names::PROVIDERS
        .iter()
        .find(|(id, name, _)| id.eq_ignore_ascii_case(text) || name.eq_ignore_ascii_case(text));
    if let Some((id, _, _)) = named {
        return Some(id);
    }
    let ep = endpoint::parse(text).ok()?;
    if endpoint::builtin(&ep.id).is_some() {
        return None;
    }
    let plain = |url: &str| url.trim_end_matches('/').trim_end_matches("/v1").to_owned();
    let anthropic = |api: &str| api == "anthropic-messages";
    crate::provider_names::PROVIDERS.iter().map(|(id, _, _)| *id).find(|id| {
        catalog::provider(id).is_some_and(|models| {
            models.values().any(|m| {
                m["api"].as_str().is_some_and(|api| anthropic(api) == anthropic(ep.api))
                    && m["baseUrl"].as_str().is_some_and(|url| plain(url) == plain(&ep.base))
            })
        })
    })
}

/// Where a built-in provider's key can be tried out.
pub(super) fn catalog_endpoint(id: &str) -> Option<Endpoint> {
    catalog::provider(id)?.values().find_map(|m| {
        let base = m["baseUrl"].as_str().filter(|url| !url.contains('{'))?.trim_end_matches('/');
        let (api, base) = match m["api"].as_str()? {
            "mistral-conversations" => ("openai-completions", format!("{base}/v1")),
            api => (api, base.to_owned()),
        };
        let &(api, _) = FORMATS.iter().find(|(key, _)| *key == api)?;
        Some(Endpoint { id: id.into(), base, api })
    })
}

/// Checks a key field before anything is sent.
pub(super) fn valid_key(text: &str) -> Result<(), String> {
    if crate::connection::is_claude_subscription_token(text) {
        return Err(crate::connection::CLAUDE_SUBSCRIPTION_HELP.into());
    }
    endpoint::key_problem(text).map_or_else(
        || endpoint::api_key(text).map(|_| ()),
        |problem| Err(problem.into()),
    )
}

fn endpoint_field(value: &mut String) -> Result<Option<Endpoint>, Error> {
    let field = Field {
        title: "Add a provider",
        subtitle: "Paste its API address, or type a name like Groq, Ollama or LM Studio.",
        placeholder: "localhost:11434 or https://…/v1",
        action: "next",
        allow_blank: false,
        secret: false,
        options: false,
    };
    let valid = |s: &str| {
        if known_provider(s).is_some() {
            return Ok(());
        }
        endpoint::parse(s)
            .map(|_| ())
            .map_err(|error| endpoint::address_problem(s).map_or(error, str::to_owned))
    };
    if !matches!(field.read(value, valid)?, Answer::Submit) {
        return Ok(None);
    }
    resolve(value).map(Some)
}

fn resolve(text: &str) -> Result<Endpoint, Error> {
    Ok(match known_provider(text) {
        Some(id) => endpoint::builtin(id).unwrap_or(Endpoint { id: id.into(), base: String::new(), api: "" }),
        None => endpoint::parse(text)?,
    })
}

fn edit_id(ep: &mut Endpoint, reason: &str) -> Result<bool, Error> {
    let mut value = String::new();
    let field = Field {
        title: "Provider name",
        subtitle: reason,
        placeholder: &ep.id,
        action: "use name",
        allow_blank: false,
        secret: false,
        options: false,
    };
    if !matches!(
        field.read(&mut value, |s| endpoint::provider_id(s).map(|_| ()))?,
        Answer::Submit
    ) {
        return Ok(false);
    }
    ep.id = endpoint::provider_id(&value)?;
    Ok(true)
}

fn options(ep: &mut Endpoint) -> Result<(), Error> {
    let choices = [
        format!("API format · {}", format_name(ep.api)),
        format!("Provider name · {}", ep.id),
        format!("Address · {}", ep.base),
    ];
    match select_provider("Options", &choices, "")? {
        Some(0) => {
            let items: Vec<_> = FORMATS.iter().map(|(_, n)| n.to_string()).collect();
            if let Some(index) = select_provider("API format", &items, "")? {
                *ep = endpoint::with_api(ep, FORMATS[index].0);
            }
        }
        Some(1) => {
            edit_id(ep, "Used by /model and --provider")?;
        }
        Some(2) => {
            if let Some(next) = endpoint_field(&mut ep.base.clone())?.filter(|next| !next.base.is_empty()) {
                *ep = next;
            }
        }
        _ => {}
    }
    Ok(())
}

fn edit_options(
    dir: &std::path::Path,
    ep: &mut Endpoint,
    saved: &mut Saved,
    raw: &mut String,
) -> Result<(), Error> {
    let previous = ep.clone();
    options(ep)?;
    if ep.base != previous.base {
        raw.clear();
    }
    if ep.id != previous.id {
        *saved = Saved::read(dir, &ep.id)?;
    }
    Ok(())
}

pub(super) fn fetch(
    ep: &Endpoint,
    key: &str,
) -> Result<Option<Result<Vec<DiscoveredModel>, DiscoveryError>>, Error> {
    let mut term = Terminal::open(Mode::DialogInput)?;
    crate::modal::Modal {
        rows: vec![canvas::muted(&format!("Checking with {}…", ep.base))],
        hint: "Esc cancel".into(),
        ..crate::modal::Modal::new(format!("Connect {}", crate::provider_names::display_name(&ep.id)))
    }
    .draw(&mut term)?;
    let cancel = Cancellation::with_timeout(Duration::from_secs(10));
    std::thread::scope(|scope| {
        let job =
            scope.spawn(|| catalog::discover_endpoint(&ep.id, &ep.base, ep.api, key, &cancel));
        while !job.is_finished() {
            match term.wait_key(Duration::from_millis(35))? {
                Some(Key::Cancel | Key::Interrupt | Key::Eof) => {
                    cancel.abort();
                    return Ok(None);
                }
                Some(Key::Paste) => {
                    term.paste()?;
                }
                _ => {}
            }
        }
        Ok(Some(
            job.join().map_err(|_| "Could not load the model list.")?,
        ))
    })
}

/// The address a stored or built-in provider's key goes to, when it can list models.
/// `None` when an extension registers the provider or its models name their own
/// addresses: the key is not for the address known here, so it must not be sent there.
pub(super) fn known_endpoint(
    providers: &catalog::ProviderRegistrations,
    id: &str,
) -> Result<Option<Endpoint>, Error> {
    let (config, registered) = providers.describe_provider(&resources::agent_dir()?, id)?;
    let own_address = |models: &json::JsonValue| {
        models.members().chain(models.entries().map(|(_, m)| m)).any(|m| m["baseUrl"].is_string())
    };
    if registered || own_address(&config["models"]) || own_address(&config["modelOverrides"]) {
        return Ok(None);
    }
    Ok(configured(id, &Saved::read(&resources::agent_dir()?, id)?)?.or_else(|| catalog_endpoint(id)))
}

/// Whether `run` can ask this provider for its models.
pub(super) fn can_list(id: &str) -> Result<bool, Error> {
    Ok(configured(id, &Saved::read(&resources::agent_dir()?, id)?)?.is_some())
}

pub(super) fn rejects_key(ep: &Endpoint, result: &Result<Vec<DiscoveredModel>, DiscoveryError>) -> bool {
    // Google and xAI answer 400 for an unknown key. A 403 can be a valid key that may not
    // list models, so it is not a rejection.
    match result {
        Err(DiscoveryError::Http(401)) => true,
        Err(DiscoveryError::Http(400)) => {
            ep.api == "google-generative-ai" || ep.base.starts_with("https://api.x.ai/")
        }
        _ => false,
    }
}

/// The server answered, but not with a model list.
fn not_here(result: &Result<Vec<DiscoveredModel>, DiscoveryError>) -> bool {
    matches!(result, Err(DiscoveryError::Http(300..=399 | 404 | 405) | DiscoveryError::Invalid))
}

pub(super) fn native_api(id: &str) -> Option<&'static str> {
    let models = crate::catalog::provider(id)?;
    crate::catalog::default_model(id)
        .and_then(|default| models.get(default))
        .or_else(|| models.values().next())?["api"]
        .as_str()
}

fn configured(id: &str, saved: &Saved) -> Result<Option<Endpoint>, Error> {
    let Some(base) = saved.provider["baseUrl"].as_str() else {
        return Ok(endpoint::builtin(id).filter(|ep| ep.id == id));
    };
    // A plain `baseUrl` override keeps the protocol the provider already speaks.
    let api = saved.provider["api"].as_str().unwrap_or_else(|| {
        native_api(id)
            .filter(|native| FORMATS.iter().any(|&(key, _)| key == *native))
            .unwrap_or("openai-completions")
    });
    let Some(&(api, _)) = FORMATS.iter().find(|&&(key, _)| key == api) else {
        return Ok(None);
    };
    // Never reinterpret a hand-edited destination while using its credential.
    let url = url::Url::parse(base)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || base.chars().any(char::is_control)
    {
        return Err("Check this provider's base URL in models.json before using its key.".into());
    }
    Ok(Some(Endpoint {
        id: id.into(),
        base: base.trim_end_matches('/').into(),
        api,
    }))
}

fn key_prompt(
    ep: &Endpoint,
    saved: &Saved,
    action: Action,
    issue: &str,
    raw: &mut String,
) -> Result<Answer, Error> {
    let can_reuse = saved.key(ep).is_some();
    let replacing = saved.auth["key"].is_string() || can_reuse;
    // Every hosted provider Typo knows needs a key.
    let needs_key = !endpoint::is_local(ep) && endpoint::builtin(&ep.id).is_some_and(|known| known == *ep);
    let allow_blank = issue.is_empty()
        && action != Action::Key
        && (can_reuse || saved.auth.is_null() && !needs_key);
    let instruction = if allow_blank && can_reuse {
        "Leave blank to use the configured key."
    } else if allow_blank {
        "Paste your key, or leave this blank if the server needs none."
    } else {
        "Paste your key. Typo checks it before saving."
    };
    let name = crate::provider_names::display_name(&ep.id);
    let title = if replacing && !allow_blank {
        format!("Replace API key · {name}")
    } else {
        format!("API key · {name}")
    };
    let subtitle = format!("{}\n{}\n{instruction}", ep.base, format_name(ep.api));
    let field = Field {
        title: &title,
        subtitle: &subtitle,
        placeholder: if replacing && !allow_blank {
            "New API key"
        } else {
            "API key"
        },
        action: if action == Action::Key && replacing {
            "save"
        } else {
            "next"
        },
        allow_blank,
        secret: true,
        options: action == Action::Add,
    };
    field.read_with_note(raw, valid_key, issue)
}

enum Choice {
    Model(usize),
    Manual(String),
    Save,
    Retry,
    Key,
    Edit,
    Cancel,
}

fn choose(
    ep: &Endpoint,
    listing: &Result<Vec<DiscoveredModel>, DiscoveryError>,
    action: Action,
    offline: bool,
    again: bool,
) -> Result<Choice, Error> {
    use Choice::*;
    let mut options = Vec::new();
    let mut actions = Vec::new();
    // Say that a retry happened, or the same screen looks like a dead key.
    let still = if again { "still " } else { "" };
    let title = match listing {
        Ok(models) => {
            for (i, m) in models.iter().enumerate() {
                let title = m
                    .name
                    .as_deref()
                    .filter(|name| *name != m.id)
                    .map_or_else(|| m.id.clone(), |name| format!("{name}  {}", m.id));
                options.push(title);
                actions.push(Model(i));
            }
            format!("Choose a model · {}", crate::provider_names::display_name(&ep.id))
        }
        Err(_) if offline => "You are offline\nTypo could not look up the models.".to_owned(),
        Err(DiscoveryError::Unreachable) => match ep.id.as_str() {
            "ollama" => format!("Ollama is {still}not running\nNothing answered at {}. Open Ollama, or run `ollama serve`, then try again.", ep.base),
            "lmstudio" => format!("LM Studio is {still}not running\nNothing answered at {}. Start its server in LM Studio, or run `lms server start`, then try again.", ep.base),
            _ => format!("{}\nTypo could not reach {}. Check that it is running and that the address is right.", if again { "Still no answer" } else { "Nothing answered" }, ep.base),
        },
        Err(DiscoveryError::Empty) if ep.id == "ollama" => "Ollama has no models yet\nDownload one with `ollama pull qwen3`, then try again.".into(),
        Err(DiscoveryError::Empty) if ep.id == "lmstudio" => "LM Studio has no models yet\nDownload one in LM Studio, then try again.".into(),
        Err(DiscoveryError::Empty) => format!("No models there yet\n{} answered with an empty model list.", ep.base),
        Err(DiscoveryError::Http(404 | 405) | DiscoveryError::Invalid) => format!("This provider does not list its models\n{} answered. Type the model ID from its documentation.", ep.base),
        Err(DiscoveryError::Http(status)) => format!("The provider returned an error (HTTP {status})\n{} could not list its models.", ep.base),
    };
    let mut add = |name: &str, value| {
        options.push(name.to_owned());
        actions.push(value);
    };
    let unlisted = not_here(listing);
    if unlisted {
        add("Type a model ID", Manual(String::new()));
    }
    if listing.is_err() && !offline {
        add("Try again", Retry);
        if !matches!(listing, Err(DiscoveryError::Unreachable)) {
            add("Change the key", Key);
        }
        if action == Action::Add {
            add("Change the address or format", Edit);
        }
    }
    if !unlisted {
        add("Type a model ID", Manual(String::new()));
    }
    if listing.is_ok() {
        add("Save all, keep my current model", Save);
    } else if action != Action::Models {
        add("Save without a model", Save);
    }
    loop {
        let Some(index) = select_provider(&title, &options, "")? else {
            return Ok(Cancel);
        };
        if matches!(actions[index], Manual(_)) {
            if let Some(id) = super::prompt_field_validated(
                "Model ID",
                "Use the ID the provider expects.",
                "qwen3:32b",
                false,
                false,
                |id| {
                    if id.len() > 512 || id.chars().any(char::is_whitespace) {
                        Err("Enter one model ID without spaces.".into())
                    } else {
                        Ok(())
                    }
                },
            )? {
                return Ok(Manual(id));
            }
        } else {
            return Ok(actions.swap_remove(index));
        }
    }
}

/// The normal case is a URL, a masked key, and a selection. Editing a key
/// checks it against the same server without changing the active model.
pub(super) fn run(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    id: Option<&str>,
    action: Action,
    typed: &str,
) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let (mut ep, mut saved) = if let Some(id) = id {
        let saved = Saved::read(&dir, id)?;
        if agent
            .prompt_resources
            .providers
            .describe_provider(&dir, id)?
            .1
        {
            if action == Action::Key {
                return super::save_key(agent, args, sink, id, &saved);
            }
            return Err("This provider is managed by an extension. Use /model refresh to reload its models.".into());
        }
        match configured(id, &saved)? {
            Some(ep) => (ep, saved),
            None if action == Action::Key => return super::save_key(agent, args, sink, id, &saved),
            None => {
                return Err(
                    "Use /model refresh for this provider, or /provider model to add an ID.".into(),
                );
            }
        }
    } else {
        // An address already typed in the provider list is not asked for again.
        let ready = known_provider(typed).is_some() || endpoint::parse(typed).is_ok();
        let entered = if ready { resolve(typed).map(Some)? } else { endpoint_field(&mut typed.to_owned())? };
        let Some(ep) = entered else {
            return Ok(false);
        };
        if ep.base.is_empty() {
            // Typo knows this one: use its own sign-in.
            super::super::auth::login(agent, args, &ep.id, sink)?;
            return Ok(true);
        }
        let saved = Saved::read(&dir, &ep.id)?;
        (ep, saved)
    };
    let mut raw = String::new();
    let mut issue = "";
    let mut numbered: Option<(String, u32)> = None;
    let mut again = false;
    // Servers on this computer rarely need a key. Ask only if this one does.
    let mut ask = action == Action::Key || action == Action::Add && !endpoint::is_local(&ep);
    loop {
        if action == Action::Add {
            let expected = configured(&ep.id, &saved)?;
            let occupied = saved.provider.is_object()
                || !saved.auth.is_null()
                || catalog::provider(&ep.id).is_some()
                || crate::provider_names::PROVIDERS
                    .iter()
                    .any(|(id, _, _)| *id == ep.id)
                || crate::freepi::is_freepi_provider(&ep.id)
                || agent
                    .prompt_resources
                    .providers
                    .custom_names()
                    .contains(&ep.id);
            let same_endpoint = expected.is_some_and(|known| {
                known.base == ep.base
                    || (saved.auth.is_null()
                        && saved.provider.is_null()
                        && endpoint::with_api(&known, ep.api).base == ep.base)
            });
            if occupied
                && (!same_endpoint
                    || saved.can_edit().is_err()
                    || agent
                        .prompt_resources
                        .providers
                        .describe_provider(&dir, &ep.id)?
                        .1)
            {
                // Keep both, under a name of its own. Tab on the next step renames it.
                // Only a number added here counts up: in `192-168-1-5` it is part of the address.
                let (root, n) = match numbered.take().filter(|(root, n)| ep.id == format!("{root}-{n}")) {
                    Some((root, n)) => (root, n + 1),
                    None => (ep.id.clone(), 2),
                };
                ep.id = if ep.api == "anthropic-messages" && !root.ends_with("-anthropic") {
                    format!("{root}-anthropic")
                } else {
                    numbered = Some((root.clone(), n));
                    format!("{root}-{n}")
                };
                saved = Saved::read(&dir, &ep.id)?;
                continue;
            }
        }
        saved.can_edit()?;
        if ask {
            match key_prompt(&ep, &saved, action, issue, &mut raw)? {
                Answer::Cancel => return Ok(false),
                Answer::Options => {
                    edit_options(&dir, &mut ep, &mut saved, &mut raw)?;
                    issue = "";
                    continue;
                }
                Answer::Submit => {}
            }
        }
        let normalized = endpoint::api_key(&raw)?;
        let new_key = (!normalized.is_empty()).then_some(normalized.as_str());
        let existing = new_key.is_none().then(|| saved.key(&ep)).flatten();
        let key = new_key.or(existing.as_deref()).unwrap_or("");
        let offline = resources::offline(args.offline);
        let listing = if offline {
            Err(DiscoveryError::Unreachable)
        } else {
            let Some(mut result) = fetch(&ep, key)? else {
                return Ok(false);
            };
            if action == Action::Add && not_here(&result) {
                for other in endpoint::alternatives(&ep) {
                    let Some(next) = fetch(&other, key)? else {
                        return Ok(false);
                    };
                    if !not_here(&next) && !matches!(next, Err(DiscoveryError::Unreachable)) {
                        (ep, result) = (other, next);
                        break;
                    }
                }
            }
            result
        };
        let rejected = rejects_key(&ep, &listing);
        if rejected || matches!(listing, Err(DiscoveryError::Http(403))) {
            issue = if rejected {
                if key.is_empty() {
                    "This provider needs a key. Paste it to continue."
                } else {
                    "The provider rejected this key. Paste another one, or press Esc."
                }
            } else {
                "Access denied (403). Check the key and its model permissions."
            };
            raw.clear();
            ask = true;
            continue;
        }
        let repair =
            action == Action::Key && (saved.auth.is_object() || saved.provider.is_object());
        let choice = if repair && (listing.is_ok() || offline) {
            Choice::Save
        } else {
            choose(&ep, &listing, action, offline, std::mem::take(&mut again))?
        };
        issue = "";
        let models = listing.as_deref().unwrap_or_default();
        let mut manual = None;
        let selected = match choice {
            Choice::Model(index) => Some(models[index].id.as_str()),
            Choice::Manual(ref value) => {
                manual = Some(value.as_str());
                manual
            }
            Choice::Save => None,
            Choice::Cancel => return Ok(false),
            Choice::Key => {
                raw.clear();
                ask = true;
                continue;
            }
            Choice::Retry => {
                again = true;
                ask = false;
                continue;
            }
            Choice::Edit => {
                edit_options(&dir, &mut ep, &mut saved, &mut raw)?;
                ask = !endpoint::is_local(&ep);
                continue;
            }
        };
        let entry = saved.entry(&ep, new_key, models, manual);
        saved.publish(&dir, &ep.id, new_key, Some(entry))?;
        super::refresh_current_provider(agent, &ep.id)?;
        let name = crate::provider_names::display_name(&ep.id);
        let mut message = if new_key.is_some() {
            format!("Saved API key for {name}.")
        } else {
            format!("Saved {name}.")
        };
        if !models.is_empty() {
            message.push_str(&format!(
                " Loaded {} model{}.",
                models.len(),
                if models.len() == 1 { "" } else { "s" }
            ));
        }
        if let Some(model) = selected
            && super::activate_model(agent, &ep.id, model, sink)?
        {
            message.push_str(&format!(" Selected {model}."));
            if matches!(listing, Err(DiscoveryError::Unreachable)) && !offline {
                message.push_str(" Start it before you send a message.");
            }
        } else {
            agent.update_footer_providers()?;
            if models.is_empty() && selected.is_none() {
                message.push_str(" Load its models from /provider when it is ready.");
            } else {
                message.push_str(" Use /model to switch.");
            }
        }
        super::super::emit_notice(agent.settings.fullscreen, canvas::success(&message));
        return Ok(true);
    }
}

#[cfg(test)]
mod override_tests {
    use super::*;
    use json::{JsonValue as Value, object};

    #[test]
    fn a_plain_proxy_override_keeps_the_providers_own_protocol() {
        for (id, native) in [
            ("anthropic", "anthropic-messages"),
            ("google", "google-generative-ai"),
            ("openai", "openai-responses"),
        ] {
            let saved = Saved {
                provider: object! {baseUrl:"https://proxy.invalid/v1"},
                auth: Value::Null,
            };
            let endpoint = configured(id, &saved).unwrap().unwrap();
            assert_eq!(endpoint.api, native, "{id}");
            let entry = saved.entry(&endpoint, None, &[], None);
            assert!(!entry.has_key("api"), "{id}");
        }
    }
}
