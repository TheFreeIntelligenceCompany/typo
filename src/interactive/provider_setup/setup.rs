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
    if let Some(id) = crate::provider_names::named(text) {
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

/// `valid_key`, also catching a key that belongs to another provider before it is sent.
pub(super) fn valid_key_for(id: &str, text: &str) -> Result<(), String> {
    valid_key(text)?;
    let key = endpoint::api_key(text)?;
    crate::provider_names::key_of_another(id, &key).map_or(Ok(()), |owner| {
        let name = crate::provider_names::display_name(id);
        Err(format!("This is a key for {owner}, not {name}. Paste your {name} key, or press Esc and connect {owner}."))
    })
}

/// `current` is the address being replaced: leaving the field blank keeps it.
fn endpoint_field(title: &str, value: &mut String, current: Option<&str>) -> Result<Option<Endpoint>, Error> {
    let subtitle = current.map_or_else(
        || "Paste its API address, or type a name like Groq, Ollama or LM Studio.".to_owned(),
        |current| format!("Now {current}\nPaste the new address, or press Enter to keep this one."),
    );
    let field = Field {
        title,
        subtitle: &subtitle,
        placeholder: if current.is_some() { "New address" } else { "localhost:11434 or https://…/v1" },
        action: "next",
        allow_blank: current.is_some(),
        secret: false,
        options: false,
    };
    let offered = std::cell::RefCell::new(String::new());
    let valid = |s: &str| {
        if s.is_empty() && current.is_some() || known_provider(s).is_some() {
            return Ok(());
        }
        if endpoint::parse(s).is_err() && let Some(meant) = suggestion(s) {
            // Enter on the same text again takes the suggestion.
            if offered.replace(s.to_owned()) == s {
                return Ok(());
            }
            return Err(format!("Did you mean {meant}? Press Enter to use it, or type another."));
        }
        offered.take();
        endpoint::parse(s).map(|_| ()).map_err(|error| {
            endpoint::address_problem(s).map_or(error, str::to_owned)
        })
    };
    // A key pasted here must not stay readable on the screen.
    let mut note = String::new();
    if endpoint::looks_like_key(value) {
        note = endpoint::address_problem(value).unwrap_or_default().to_owned();
        value.clear();
    } else if !value.trim().is_empty() && let Err(problem) = valid(value) {
        note = problem;
    }
    if !matches!(field.read_with_note(value, valid, &note)?, Answer::Submit) {
        return Ok(None);
    }
    if value.is_empty() {
        return Ok(None);
    }
    if known_provider(value).is_none() && endpoint::parse(value).is_err() && let Some(meant) = suggestion(value) {
        *value = meant;
    }
    resolve(value).map(Some)
}

/// What a misspelled name or address most likely means, when Typo can use it as it stands.
fn suggestion(text: &str) -> Option<String> {
    near_name(text)
        .map(str::to_owned)
        .or_else(|| endpoint::broken_scheme(text.trim()))
        .filter(|meant| known_provider(meant).is_some() || endpoint::parse(meant).is_ok())
}

/// A provider name with a letter or two left out, or one wrong, such as `antropic`.
fn near_name(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let length = text.chars().count();
    if length < 5 || !text.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    let typed = text.to_ascii_lowercase();
    crate::provider_names::PROVIDERS
        .iter()
        .map(|&(id, _, _)| id)
        .find(|id| {
            (length..=length + 2).contains(&id.len()) && crate::fuzzy::score_word(id, &typed).is_some()
        })
        .or_else(|| {
            crate::provider_names::PROVIDERS
                .iter()
                .map(|&(id, _, _)| id)
                .find(|id| crate::fuzzy::one_letter_off(&crate::fuzzy::squeeze(id), &typed))
        })
        .map(crate::provider_names::display_name)
}

fn resolve(text: &str) -> Result<Endpoint, Error> {
    Ok(match known_provider(text) {
        Some(id) => endpoint::builtin(id).unwrap_or(Endpoint { id: id.into(), base: String::new(), api: "" }),
        None => endpoint::parse(text)?,
    })
}

/// The name people see. The ID made from it is what `--provider` takes.
fn read_name(current: &str) -> Result<Option<String>, Error> {
    let mut value = String::new();
    let field = Field {
        title: &format!("Name · {current}"),
        subtitle: "What to call it in Typo, such as Acme Server.",
        placeholder: current,
        action: "save",
        // Enter on the untouched field keeps the name.
        allow_blank: true,
        secret: false,
        options: false,
    };
    // Another provider's name would put two look-alikes in every list.
    let disk = resources::config(&resources::agent_dir()?, "models.json")?;
    let taken = |typed: &str| {
        let same = |other: &str| crate::fuzzy::squeeze(other) == crate::fuzzy::squeeze(typed);
        disk["providers"].entries().any(|(id, provider)| {
            let name = provider["name"].as_str();
            // Its own name or ID stays free to it.
            name.unwrap_or(id) != current && id != current
                && (same(id) || name.is_some_and(same))
        })
    };
    let free = |typed: &str| {
        if typed.is_empty() {
            return Ok(());
        }
        // A name is shown on every screen and saved in plain text.
        if crate::provider_names::has_key_prefix(typed) {
            return Err("That looks like an API key. Type a name for the provider.".to_owned());
        }
        if taken(typed) {
            return Err("You already have a provider with that name. Pick another name.".to_owned());
        }
        match crate::provider_names::named(typed) {
            Some(taken) if Some(taken) != crate::provider_names::named(current) => Err(format!(
                "{} is a provider Typo already knows. Pick another name.",
                crate::provider_names::display_name(taken)
            )),
            _ => endpoint::provider_id(typed).map(|_| ()),
        }
    };
    if !matches!(
        field.read(&mut value, free)?,
        Answer::Submit
    ) {
        return Ok(None);
    }
    Ok(Some(value).filter(|name| !name.is_empty()))
}

/// The detected format is nearly always right, so say when to touch it.
fn read_format(current: &str, name: &str) -> Result<Option<&'static str>, Error> {
    let items: Vec<_> = FORMATS
        .iter()
        .map(|(api, name)| format!("{} {name}", if *api == current { "✓" } else { " " }))
        .collect();
    let title = format!("API format · {name}\nTypo picks this from the address. Change it only if messages fail. Most servers use OpenAI Chat Completions.");
    let now = FORMATS.iter().position(|(api, _)| *api == current);
    Ok(crate::session_picker::select_provider_at(&title, &items, "", now)?.map(|index| FORMATS[index].0))
}

/// `keep_format`: the format is a saved provider's, so a new address that names none keeps it.
/// `typed`: an address to put right first, or empty. False when Esc left without a change.
fn options(ep: &mut Endpoint, name: &mut Option<String>, keep_format: bool, typed: &mut String) -> Result<bool, Error> {
    let shown = name.clone().unwrap_or_else(|| crate::provider_names::display_name(&ep.id).to_owned());
    let choices = [
        format!("Name · {shown}"),
        format!("Address · {}", ep.base),
        format!("API format · {}", format_name(ep.api)),
    ];
    // Esc in a field goes back to this list; a saved value or Esc on the list leaves it.
    loop {
        let _esc = crate::modal::esc_says("back");
        let picked = if typed.is_empty() { select_provider(&format!("Provider options · {shown}"), &choices, "")? } else { Some(1) };
        match picked {
            Some(0) => {
                if let Some(typed) = read_name(&shown)? {
                    ep.id = endpoint::provider_id(&typed)?;
                    *name = Some(typed);
                    return Ok(true);
                }
            }
            Some(1) => {
                if let Some(next) = endpoint_field(&format!("Address · {shown}"), typed, Some(&ep.base))?.filter(|next| !next.base.is_empty()) {
                    // A name the user chose outlives a corrected address.
                    let id = if name.is_some() { ep.id.clone() } else { next.id.clone() };
                    let keep = keep_format && !endpoint::names_format(typed, &next);
                    let next = Endpoint { id, ..next };
                    *ep = if keep { endpoint::with_api(&next, ep.api) } else { next };
                    return Ok(true);
                }
                typed.clear();
            }
            Some(2) => {
                if let Some(api) = read_format(ep.api, &shown)? {
                    *ep = endpoint::with_api(ep, api);
                    return Ok(true);
                }
            }
            _ => return Ok(false),
        }
    }
}

fn edit_options(
    dir: &std::path::Path,
    ep: &mut Endpoint,
    saved: &mut Saved,
    raw: &mut String,
    name: &mut Option<String>,
) -> Result<(), Error> {
    let previous = ep.clone();
    options(ep, name, false, &mut String::new())?;
    // A key typed for one server never goes to another. A new format only moves the path.
    if !same_server(&ep.base, &previous.base) {
        raw.clear();
    }
    if ep.id != previous.id {
        *saved = Saved::read(dir, &ep.id)?;
    }
    Ok(())
}

fn same_server(a: &str, b: &str) -> bool {
    a == b || matches!((url::Url::parse(a), url::Url::parse(b)), (Ok(a), Ok(b)) if a.has_host() && a.origin() == b.origin())
}

/// The key typed for an address, unless `base` is now another server.
fn key_typed_for(base: &str, typed: Option<(String, String)>) -> Option<String> {
    typed.filter(|(at, _)| same_server(base, at)).map(|(_, key)| key)
}

/// Whether a `models.json` provider sets headers: its own, a model's or an override's.
fn has_headers(provider: &json::JsonValue) -> bool {
    std::iter::once(provider)
        .chain(provider["models"].members())
        .chain(provider["modelOverrides"].entries().map(|(_, model)| model))
        .any(|entry| entry["headers"].entries().next().is_some())
}

/// Rename a saved provider or point it somewhere else, keeping its key and models.
pub(super) fn edit(agent: &mut Agent, args: &Args, sink: &Events, id: &str) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let saved = Saved::read(&dir, id)?;
    let Some(before) = configured(id, &saved)? else {
        return Err("Change this provider in models.json: it uses a format Typo cannot edit here.".into());
    };
    let name = saved.provider["name"].as_str().unwrap_or_else(|| crate::provider_names::display_name(id)).to_owned();
    // No to a question about the address goes back to the address, still filled in.
    let mut typed = String::new();
    let (after, new_name) = loop {
        let mut after = before.clone();
        let mut renamed = Some(name.clone());
        if !options(&mut after, &mut renamed, true, &mut typed)? {
            return Ok(false);
        }
        let new_name = renamed.unwrap_or_else(|| name.clone());
        if new_name == name && after.base == before.base && after.api == before.api {
            return Ok(false);
        }
        let host = |base: &str| url::Url::parse(base).ok().map(|u| (u.host_str().map(str::to_owned), u.port_or_known_default()));
        // `key` also finds one in the environment; an account sign-in goes to the address too.
        let has_key = saved.key(&before).is_some()
            || saved.auth.is_object()
            || saved.provider["apiKey"].as_str().is_some_and(|key| key != "local");
        // Losing TLS sends the key in the clear, even to the same host and port.
        let unencrypted = before.base.starts_with("https:") && !after.base.starts_with("https:");
        // Headers written in models.json can authenticate too, and they go with every message.
        let word = if crate::connection::key_count(&saved.auth) > 1 { "keys" } else { "key" };
        let sent = if has_key { Some(word) } else { has_headers(&saved.provider).then_some("custom headers") };
        if let Some(sent) = sent
            && (unencrypted || host(&after.base) != host(&before.base))
            && !crate::session_picker::confirm(&format!("Send your {name} {sent} to {}? {} saved for {}.", after.base, if sent == "key" { "It was" } else { "They were" }, before.base))?
        {
            continue;
        }
        // A working address is not replaced by a dead one without saying so. No key is sent here.
        if after.base != before.base && !resources::offline(args.offline) {
            let Some(answer) = fetch(&after, "")? else {
                continue;
            };
            let nothing = match answer {
                Err(DiscoveryError::Unreachable) => Some("Nothing answered at"),
                Err(DiscoveryError::WebPage) => Some("There is only a web page at"),
                _ => None,
            };
            if let Some(nothing) = nothing
                && !crate::session_picker::confirm(&format!("Save this address anyway? {nothing} {}. Esc keeps {}.", after.base, before.base))?
            {
                continue;
            }
        }
        break (after, new_name);
    };
    resources::update_json(&dir, "models.json", |doc| {
        let provider = &mut doc["providers"][id];
        if *provider != saved.provider {
            return Err("Provider changed during setup. Reopen it to retry.".into());
        }
        // The ID stays, so sessions and settings that name it keep working.
        provider["name"] = new_name.as_str().into();
        // `before.api` can be a stand-in for a protocol this screen cannot show, so only a
        // real change is written.
        if after.base != before.base {
            provider["baseUrl"] = after.base.as_str().into();
        }
        if after.api != before.api {
            provider["api"] = after.api.into();
        }
        Ok(())
    })?;
    super::refresh_current_provider(agent, id)?;
    agent.update_footer_providers()?;
    if after.base == before.base && after.api == before.api {
        let kept = crate::model_config::kept_note();
        super::super::emit_notice(agent.settings.fullscreen, canvas::success(&format!("Renamed {name} to {new_name}.{kept}")));
        // Back to the provider, like every other change to it.
        return Ok(false);
    }
    // A new address is worth trying at once.
    let note = format!("The new address is saved.{}", crate::model_config::kept_note());
    run(agent, args, sink, Some(id), Action::Models, &note)
}

pub(super) fn fetch(
    ep: &Endpoint,
    key: &str,
) -> Result<Option<Result<Vec<DiscoveredModel>, DiscoveryError>>, Error> {
    let mut term = Terminal::open(Mode::DialogInput)?;
    let title = format!("Connect {}", crate::provider_names::shown_name(&ep.id));
    let started = std::time::Instant::now();
    let cancel = Cancellation::with_timeout(Duration::from_secs(10));
    std::thread::scope(|scope| {
        let job =
            scope.spawn(|| catalog::discover_endpoint(&ep.id, &ep.base, ep.api, key, &cancel));
        let mut shown = None;
        while !job.is_finished() {
            // It moves and counts, so a slow server does not look like a hang.
            let elapsed = started.elapsed();
            let frame = (elapsed.as_millis() / 100) as usize;
            if shown != Some(frame) {
                shown = Some(frame);
                let frames = crate::working_indicator::FRAMES;
                let line = format!(
                    "{} Checking with {}… {}s",
                    frames[frame % frames.len()],
                    ep.base,
                    elapsed.as_secs()
                );
                crate::modal::Modal {
                    rows: crate::modal::text(&line, crate::modal::Layout::of(&term).width, canvas::muted),
                    hint: "Esc cancel".into(),
                    ..crate::modal::Modal::new(title.as_str())
                }
                .draw(&mut term)?;
            }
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
    stored_or_catalog(id, &Saved::read(&resources::agent_dir()?, id)?)
}

fn stored_or_catalog(id: &str, saved: &Saved) -> Result<Option<Endpoint>, Error> {
    let endpoint = configured(id, saved)?;
    // A saved address is where this key goes, even when Typo cannot list its models.
    if saved.provider["baseUrl"].is_string() {
        return Ok(endpoint);
    }
    Ok(endpoint.or_else(|| catalog_endpoint(id)))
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
    matches!(result, Err(DiscoveryError::Http(300..=399 | 404 | 405) | DiscoveryError::Invalid | DiscoveryError::WebPage))
}

pub(super) fn native_api(id: &str) -> Option<&'static str> {
    let models = crate::catalog::provider(id)?;
    crate::catalog::default_model(id)
        .and_then(|default| models.get(default))
        .or_else(|| models.values().next())?["api"]
        .as_str()
}

/// The same, as the setup screens show it: they stand in OpenAI's for one they do not know.
pub(super) fn shown_native_api(id: &str) -> Option<&'static str> {
    native_api(id).map(|native| if FORMATS.iter().any(|&(key, _)| key == native) { native } else { "openai-completions" })
}

fn configured(id: &str, saved: &Saved) -> Result<Option<Endpoint>, Error> {
    let Some(base) = saved.provider["baseUrl"].as_str() else {
        return Ok(endpoint::builtin(id).filter(|ep| ep.id == id));
    };
    // A plain `baseUrl` override keeps the protocol the provider already speaks.
    let api = saved.provider["api"]
        .as_str()
        .or_else(|| shown_native_api(id))
        .unwrap_or("openai-completions");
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

/// What leaving the key screen drops. A provider that is already saved stays saved.
fn leave_question(name: &str, lost: &str, saved_already: bool) -> String {
    if saved_already {
        format!("Discard the new {lost} for {name}? What you typed will be lost.")
    } else {
        format!("Exit without saving {name}? The {lost} you typed will be lost.")
    }
}

/// What the key screen asks for. After a refusal there is nothing else to choose there.
fn key_instruction(allow_blank: bool, can_reuse: bool, offline: bool, refused: bool) -> &'static str {
    if allow_blank && can_reuse {
        "Leave blank to use the configured key."
    } else if allow_blank {
        "Paste your key, or leave this blank if the server needs none."
    } else if offline {
        "Paste your key.\nYou are offline, so it is not checked."
    } else if refused {
        "Paste your key."
    } else {
        "Typo checks the key first. If that fails, you choose what to do."
    }
}

fn key_prompt(
    ep: &Endpoint,
    saved: &Saved,
    action: Action,
    // The server has already turned a request away for want of a key.
    required: bool,
    issue: &str,
    raw: &mut String,
    name: &str,
    offline: bool,
) -> Result<Answer, Error> {
    let can_reuse = saved.key(ep).is_some();
    let replacing = saved.auth["key"].is_string() || can_reuse;
    // Every hosted provider Typo knows needs a key.
    let needs_key = !endpoint::is_local(ep) && endpoint::builtin(&ep.id).is_some_and(|known| known == *ep);
    let allow_blank = issue.is_empty()
        && !required
        && action != Action::Key
        && (can_reuse || saved.auth.is_null() && !needs_key);
    let instruction = key_instruction(allow_blank, can_reuse, offline, !issue.is_empty());
    let title = if replacing && !allow_blank {
        format!("Replace API key · {name}")
    } else {
        format!("API key · {name}")
    };
    let page = crate::provider_names::key_page(&ep.id).map_or_else(String::new, |page| format!("\nNo key yet? Make one at {page}."));
    let subtitle = format!("{}\n{}\n{instruction}{page}", ep.base, format_name(ep.api));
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
    field.read_with_note(raw, |key| valid_key_for(&ep.id, key), issue)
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
    name: &str,
    current: Option<&str>,
    has_key: bool,
    note: &str,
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
            format!("Choose a model · {name}")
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
        Err(DiscoveryError::WebPage) => format!("That is a web page\n{} answered with a page for people, not a list of models. Look for the API address in the provider's documentation; it often ends in /v1.", ep.base),
        Err(DiscoveryError::Http(404 | 405) | DiscoveryError::Invalid) => format!("This provider does not list its models\n{} answered. Type the model ID from its documentation.", ep.base),
        Err(DiscoveryError::Http(status)) => format!("The provider returned an error (HTTP {status})\n{} could not list its models.", ep.base),
    };
    let title = match note {
        "" => title,
        note => format!("{title}\n{note}"),
    };
    let mut add = |name: &str, value| {
        options.push(name.to_owned());
        actions.push(value);
    };
    let page = matches!(listing, Err(DiscoveryError::WebPage));
    if page {
        add("Change the address", Edit);
    }
    let unlisted = not_here(listing);
    if unlisted {
        add("Add a model by its ID", Manual(String::new()));
    }
    if listing.is_err() && !offline {
        add("Try again", Retry);
        if page {
            // No key was sent to a web page, so there is none to change.
        } else if !matches!(listing, Err(DiscoveryError::Unreachable)) {
            add("Replace the key", Key);
        } else if action == Action::Add {
            // A server on this computer can want a key too.
            add(if has_key { "Replace the key" } else { "Add a key" }, Key);
        }
        if !page {
            add("Provider options: name, address, format", Edit);
        }
    }
    if !unlisted {
        add("Add a model by its ID", Manual(String::new()));
    }
    if listing.is_ok() {
        let them = if listing.as_ref().is_ok_and(|models| models.len() == 1) { "it" } else { "them all" };
        match current {
            Some(model) if action == Action::Add => add(&format!("Add {them}, keep using {model}"), Save),
            None if action == Action::Add => add(&format!("Add {them}, choose later"), Save),
            // Already saved: this only declines a switch.
            Some(model) => add(&format!("Keep using {model}"), Save),
            None => add("Choose later", Save),
        }
        if action == Action::Add {
            add("Provider options: name, address, format", Edit);
        }
    } else if action != Action::Models {
        add(if action == Action::Key { "Save the key anyway" } else { "Save without a model" }, Save);
    }
    loop {
        let Some(index) = select_provider(&title, &options, "")? else {
            return Ok(Cancel);
        };
        if matches!(actions[index], Manual(_)) {
            if let Some(id) = super::prompt_field_validated(
                "save",
                &format!("Add a model · {name}"),
                "Type the model ID from the provider's documentation.",
                "such as qwen3:32b",
                false,
                false,
                |id| {
                    let id = super::bare_id(id);
                    if id.is_empty() {
                        Err("Enter a model ID.".into())
                    } else if id.len() > 512 || id.chars().any(char::is_whitespace) {
                        Err("Enter one model ID without spaces.".into())
                    } else {
                        Ok(())
                    }
                },
            )? {
                return Ok(Manual(super::bare_id(&id).to_owned()));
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
    // What was typed to get here; when reloading models, a line to show above the choices.
    typed: &str,
) -> Result<bool, Error> {
    let mut typed = typed.to_owned();
    let mut from_field = false;
    // Esc after the address step goes back to the address, still filled in.
    loop {
        if attempt(agent, args, sink, id, action, &mut typed, &mut from_field)? {
            return Ok(true);
        }
        if !from_field {
            return Ok(false);
        }
    }
}

fn attempt(
    agent: &mut Agent,
    args: &Args,
    sink: &Events,
    id: Option<&str>,
    action: Action,
    typed: &mut String,
    from_field: &mut bool,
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
        let ready = !*from_field && (known_provider(typed).is_some() || endpoint::parse(typed).is_ok());
        let entered = if ready { resolve(typed).map(Some)? } else { endpoint_field("Add a provider by address", typed, None)? };
        *from_field = !ready && entered.is_some();
        let Some(ep) = entered else {
            return Ok(false);
        };
        if ep.base.is_empty() {
            // Typo knows this one: use its own sign-in.
            return super::super::auth::login(agent, args, &ep.id, sink);
        }
        let saved = Saved::read(&dir, &ep.id)?;
        (ep, saved)
    };
    let mut raw = String::new();
    let mut issue = String::new();
    let mut chosen_name = saved.provider["name"].as_str().map(str::to_owned);
    let mut numbered: Option<(String, u32)> = None;
    let mut again = false;
    let mut prompted = false;
    let mut required = false;
    // The key field was opened from the list of choices: Esc goes back there, with the key
    // that was typed for this address. It never goes to another server.
    let mut from_list: Option<(String, String)> = None;
    let mut saved_name = chosen_name.clone();
    // Servers on this computer rarely need a key. Ask only if this one does.
    let mut ask = action == Action::Key || action == Action::Add && !endpoint::is_local(&ep);
    // An address nobody vouched for is tried without a key first: a typing mistake shows
    // at once, and a web page never gets the key.
    let unknown = |ep: &Endpoint| {
        action == Action::Add && !endpoint::is_local(ep) && !resources::offline(args.offline)
            && endpoint::builtin(&ep.id).is_none_or(|known| known.base != ep.base)
    };
    let mut probing = unknown(&ep) && saved.key(&ep).is_none();
    if probing {
        ask = false;
    }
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
            // `localhost` and `127.0.0.1` are one server, not two providers.
            let plain = |base: &str| base.replacen("://localhost", "://127.0.0.1", 1);
            if let Some(known) = &expected
                && known.api == ep.api
                && plain(&known.base) == plain(&ep.base)
            {
                ep.base = known.base.clone();
            }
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
                // The other provider's name stays with it; one typed here is kept.
                if chosen_name == saved_name {
                    saved_name = saved.provider["name"].as_str().map(str::to_owned);
                    chosen_name = saved_name.clone();
                }
                continue;
            }
        }
        saved.can_edit()?;
        let name = chosen_name.clone().unwrap_or_else(|| crate::provider_names::display_name(&ep.id).to_owned());
        if ask {
            match key_prompt(&ep, &saved, action, required, &issue, &mut raw, &name, resources::offline(args.offline))? {
                Answer::Cancel => {
                    if let Some(before) = key_typed_for(&ep.base, from_list.take()) {
                        (raw, ask) = (before, false);
                        issue.clear();
                        continue;
                    }
                    // What was typed is gone once this screen closes, so say so first.
                    let lost = match (!raw.is_empty(), chosen_name != saved_name) {
                        (true, true) => "key and name",
                        (true, false) => "key",
                        (false, true) => "name",
                        (false, false) => return Ok(false),
                    };
                    let saved_already = saved.provider.is_object() || saved.auth.is_object();
                    if crate::session_picker::confirm_leaving(&leave_question(&name, lost, saved_already))? {
                        return Ok(false);
                    }
                    continue;
                }
                Answer::Options => {
                    let base = ep.base.clone();
                    edit_options(&dir, &mut ep, &mut saved, &mut raw, &mut chosen_name)?;
                    issue.clear();
                    if ep.base != base {
                        required = false;
                        probing = unknown(&ep);
                        ask = !probing && !endpoint::is_local(&ep);
                    }
                    continue;
                }
                Answer::Submit => prompted = true,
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
                // Stopped: back one screen, to the key, with the key still in it.
                if prompted {
                    (ask, probing) = (true, false);
                    continue;
                }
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
        if std::mem::take(&mut probing) {
            if matches!(listing, Err(DiscoveryError::Unreachable | DiscoveryError::WebPage)) {
                probing = true;
            } else {
                ask = true;
                continue;
            }
        }
        let checked = new_key.is_none() || !matches!(listing, Err(DiscoveryError::Unreachable));
        let rejected = rejects_key(&ep, &listing);
        if rejected || matches!(listing, Err(DiscoveryError::Http(403))) {
            issue = if rejected {
                if key.is_empty() {
                    format!("{name} needs a key. Paste it to continue.")
                } else {
                    super::rejected(&name, &ep.id)
                }
            } else {
                format!("{name} denied access (403). Check the key and what it is allowed to use.")
            };
            raw.clear();
            ask = true;
            required = true;
            continue;
        }
        let repair =
            action == Action::Key && (saved.auth.is_object() || saved.provider.is_object());
        let choice = if repair && (listing.is_ok() || offline) {
            Choice::Save
        } else {
            {
            let current = agent.connection.as_ref().map(|c| {
                format!("{} on {}", c.model, crate::provider_names::shown_name(&c.provider))
            });
            let note = if action == Action::Models { typed.as_str() } else { "" };
            choose(&ep, &listing, action, offline, std::mem::take(&mut again), &name, current.as_deref(), !key.is_empty(), note)?
        }
        };
        issue.clear();
        let models = listing.as_deref().unwrap_or_default();
        let mut manual = None;
        let selected = match choice {
            Choice::Model(index) => Some(models[index].id.as_str()),
            Choice::Manual(ref value) => {
                manual = Some(value.as_str());
                manual
            }
            Choice::Save => None,
            // Back one screen, to the key, with the key still in it.
            Choice::Cancel if std::mem::take(&mut prompted) => {
                ask = true;
                probing = false;
                continue;
            }
            Choice::Cancel => return Ok(false),
            Choice::Key => {
                from_list = Some((ep.base.clone(), std::mem::take(&mut raw)));
                ask = true;
                probing = false;
                continue;
            }
            Choice::Retry => {
                again = true;
                ask = false;
                continue;
            }
            Choice::Edit if action != Action::Add => {
                if edit(agent, args, sink, &ep.id)? {
                    return Ok(true);
                }
                // Back to these choices, for the provider as it is saved now.
                saved = Saved::read(&dir, &ep.id)?;
                let now = configured(&ep.id, &saved)?.unwrap_or_else(|| ep.clone());
                // A key typed for one server never goes to another.
                if !same_server(&now.base, &ep.base) {
                    raw.clear();
                }
                ep = now;
                saved_name = saved.provider["name"].as_str().map(str::to_owned);
                chosen_name = saved_name.clone();
                ask = false;
                continue;
            }
            Choice::Edit => {
                let base = ep.base.clone();
                edit_options(&dir, &mut ep, &mut saved, &mut raw, &mut chosen_name)?;
                if ep.base != base {
                    probing = unknown(&ep);
                    ask = !probing && !endpoint::is_local(&ep);
                } else {
                    ask = false;
                }
                continue;
            }
        };
        let mut entry = saved.entry(&ep, new_key, models, manual);
        if let Some(name) = &chosen_name {
            entry["name"] = name.as_str().into();
        }
        let keep = super::keep_default(agent, args)?;
        saved.publish(&dir, &ep.id, new_key, Some(entry))?;
        // Listing again with the saved key also checks it.
        if new_key.is_some() || !matches!(listing, Err(DiscoveryError::Unreachable)) && !key.is_empty() {
            super::mark_key(&ep.id, checked)?;
        }
        super::refresh_current_provider(agent, &ep.id)?;
        let mut message = if new_key.is_some() {
            super::saved_key_note(&name, saved.auth["key"].is_string())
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
        let silent = matches!(listing, Err(DiscoveryError::Unreachable)) && !offline;
        if let (true, Some(_), Some(conn)) = (silent, selected, agent.connection.as_ref().filter(|c| c.provider != ep.id)) {
            // Never move a working chat to a server that does not answer.
            message.push_str(&format!(
                " Nothing answers at {}, so you are still on {}. Start that server, then pick its model in /model.",
                ep.base, conn.model
            ));
            agent.update_footer_providers()?;
        } else if let Some(model) = selected
            && super::activate_model(agent, &ep.id, model, keep, sink)?
        {
            message.push_str(&format!(" Selected {model}."));
            if silent {
                message.push_str(&format!(" Nothing answers at {}: start that server before you send a message.", ep.base));
            }
        } else {
            agent.update_footer_providers()?;
            if models.is_empty() && selected.is_none() {
                if action == Action::Add {
                    message = format!("Added {name}.");
                }
                message.push_str(&format!(" To load its models, type /provider, choose {name}, then Load its models."));
                if let Some(conn) = &agent.connection {
                    message.push_str(&format!(" You are still on {}.", conn.model));
                }
            } else if agent.connection.is_none() {
                message.push_str(" Use /model to choose one.");
            } else {
                message.push_str(" Use /model to switch.");
            }
        }
        message.push_str(&super::default_note(agent)?);
        message.push_str(&crate::model_config::kept_note());
        if url::Url::parse(&ep.base).is_ok_and(|url| endpoint::crosses_internet_in_clear(&url)) {
            message.push_str(" This address is http, so your key and messages can be read on the way. Use https if it has it.");
        }
        if new_key.is_some() && !checked {
            // With no models there is nothing to send a first message to.
            if models.is_empty() && selected.is_none() {
                message.push_str(" The key is not checked yet.");
            } else if offline {
                message.push_str(&super::not_checked(super::Unchecked::Offline));
            } else {
                message.push_str(&super::not_checked(super::Unchecked::Unreachable(&ep.base)));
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
        // Protocols the setup screens cannot show stay the provider's own too.
        for id in ["azure-openai-responses", "mistral"] {
            let saved = Saved { provider: object! {baseUrl:"https://proxy.invalid/v1"}, auth: Value::Null };
            let endpoint = configured(id, &saved).unwrap().unwrap();
            assert!(!saved.entry(&endpoint, None, &[], None).has_key("api"), "{id}");
        }
    }
}

#[cfg(test)]
mod address_tests {
    use super::*;

    fn saved(provider: json::JsonValue) -> Saved {
        Saved { provider, auth: json::JsonValue::Null }
    }

    /// A key saved for a proxy must not be tried against the vendor's address.
    #[test]
    fn a_saved_address_never_falls_back_to_the_catalog() {
        let proxy = saved(json::object! {baseUrl:"https://proxy.invalid/v1",api:"mistral-conversations"});
        assert!(catalog_endpoint("mistral").is_some());
        assert!(stored_or_catalog("mistral", &proxy).unwrap().is_none());
        let builtin = saved(json::JsonValue::Null);
        assert!(stored_or_catalog("mistral", &builtin).unwrap().is_some());
    }
}

#[cfg(test)]
mod spelling_tests {
    #[test]
    fn a_key_screen_names_what_leaving_drops_and_promises_no_choice_after_a_refusal() {
        assert_eq!(super::leave_question("Acme", "key", true), "Discard the new key for Acme? What you typed will be lost.");
        assert!(super::leave_question("Acme", "key", false).starts_with("Exit without saving Acme?"));
        assert_eq!(super::key_instruction(false, false, false, true), "Paste your key.");
        assert!(super::key_instruction(false, false, false, false).contains("you choose what to do"));
    }

    #[test]
    fn a_typed_key_stays_only_with_its_server() {
        assert!(super::same_server("https://api.acme.com/v1", "https://api.acme.com"));
        let typed = || Some(("https://api.acme.com/v1".to_owned(), "key".to_owned()));
        assert_eq!(super::key_typed_for("https://api.acme.com", typed()).as_deref(), Some("key"));
        assert_eq!(super::key_typed_for("https://api.other.com/v1", typed()), None);
        for other in ["http://api.acme.com/v1", "https://api.acme.com:8443/v1", "https://acme.com/v1", "acme"] {
            assert!(!super::same_server("https://api.acme.com/v1", other), "{other}");
        }
    }

    #[test]
    fn a_name_with_a_missing_letter_is_suggested() {
        assert_eq!(super::near_name("antropic"), Some("Anthropic"));
        assert_eq!(super::near_name("openroutr"), Some("OpenRouter"));
        assert_eq!(super::near_name("mistrel"), Some("Mistral"));
        assert_eq!(super::near_name("blorpity"), None);
        assert_eq!(super::near_name("https"), None);
    }
}
