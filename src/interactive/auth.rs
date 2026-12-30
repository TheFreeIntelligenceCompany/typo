//! Interactive API key authentication for model providers.
use super::{Agent, Args, Error, Events, printable};
use crate::{
    catalog,
    connection::Connection,
    resources,
    session_picker::select_provider,
    terminal::{Key, Mode, Terminal},
};
use json::{JsonValue as Value, object};
use std::path::Path;
use std::collections::BTreeMap;

use crate::provider_names::PROVIDERS;

struct Provider {
    id: String,
    name: String,
    key_name: String,
    api: bool,
    oauth: bool,
    subscription: bool,
    radius_gateway: Option<String>,
}

fn providers(registry: &catalog::ProviderRegistrations) -> Result<Vec<Provider>, Error> {
    let mut methods: BTreeMap<&str, (&str, &str)> = PROVIDERS
        .iter()
        .map(|&(id, name, key)| (id, (name, key)))
        .collect();
    methods.insert("openai-codex", ("OpenAI Codex", "API key"));
    let (config, registrations) = registry.config(&resources::agent_dir()?)?;
    for (id, provider) in config["providers"].entries() {
        let entry = methods.entry(id).or_insert((crate::provider_names::display_name(id), "API key"));
        if let Some(name) = provider["name"]
            .as_str()
            .or_else(|| registrations[id]["oauth"]["name"].as_str())
        {
            entry.0 = name;
        }
    }
    let mut choices: Vec<_> = methods
        .into_iter()
        .filter(|(id, _)| *id != crate::timp::ID || crate::timp::enabled())
        .map(|(id, (name, key))| Provider {
            id: id.into(),
            name: printable(name),
            key_name: key.into(),
            oauth: crate::extensions::oauth::supported(id, &config["providers"][id]),
            subscription: registry.supports_subscription(id),
            radius_gateway: crate::radius_catalog::gateway(id, &config["providers"][id])
                .map(str::to_owned),
            api: PROVIDERS.iter().any(|(p, _, _)| *p == id)
                || config["providers"][id]["apiKey"].is_string()
                || (id != "openai-codex" && !registrations[id]["oauth"].is_object()),
        })
        .collect();
    choices.sort_by_cached_key(|p| p.name.to_lowercase());
    Ok(choices)
}

pub(crate) fn completion_rows(
    registry: &catalog::ProviderRegistrations,
) -> Vec<(String, String, String)> {
    providers(registry)
        .unwrap_or_default()
        .into_iter()
        .map(|provider| {
            let oauth = if provider.subscription {
                "subscription"
            } else {
                "account"
            };
            let kind = match (provider.oauth, provider.api) {
                (true, true) => format!("{oauth}/API key"),
                (true, false) => oauth.into(),
                _ => "API key".into(),
            };
            let description = if provider.name == provider.id {
                kind
            } else {
                format!("{} · {kind}", provider.name)
            };
            let also = crate::provider_names::also(&provider.id);
            let search = format!(
                "{} {also} {} {} {}",
                provider.id,
                description,
                if provider.oauth { "oauth" } else { "" },
                if provider.api { "api_key" } else { "" }
            );
            (search, provider.id, description)
        })
        .chain(crate::provider_names::STOCK.iter().map(|&(id, name, base, _)| {
            (format!("{id} {name} {base} {}", crate::provider_names::also(id)), id.to_owned(), format!("{name} · {}", if base.starts_with("http://") { "this computer" } else { "API key" }))
        }))
        .collect()
}
fn field(title: &str, secret: bool) -> Result<Option<String>, Error> {
    read_field(title, secret, false)
}
/// A field with more steps after it.
fn step(title: &str) -> Result<Option<String>, Error> {
    super::provider_setup::prompt_field_validated("next", title, "", "", false, false, |_| Ok(()))
}
fn read_field(title: &str, secret: bool, allow_blank: bool) -> Result<Option<String>, Error> {
    super::provider_setup::prompt_field(title, "", "", secret, allow_blank)
}

const BYO_CONNECT_PROVIDERS: [(&str, &str, &str); 5] = [
    ("openai", "OpenAI", "OPENAI_API_KEY"),
    ("anthropic", "Anthropic", "ANTHROPIC_API_KEY"),
    ("opencode-go", "OpenCode Go", "OPENCODE_API_KEY"),
    ("opencode", "OpenCode Zen", "OPENCODE_API_KEY"),
    ("openrouter", "OpenRouter", "OPENROUTER_API_KEY"),
];

fn byo_provider(id_or_label: &str) -> Option<(&'static str, &'static str, &'static str)> {
    BYO_CONNECT_PROVIDERS
        .iter()
        .copied()
        .find(|(id, label, _)| {
            id.eq_ignore_ascii_case(id_or_label) || label.eq_ignore_ascii_case(id_or_label)
        })
}

fn normalize_byo_key(raw: &str, provider: &str) -> Option<String> {
    let (_, _, env_name) = byo_provider(provider)?;
    let mut key = raw.trim();
    for prefix in [format!("{env_name}="), format!("export {env_name}=")] {
        if let Some(rest) = key.strip_prefix(&prefix) {
            key = rest.trim();
            break;
        }
    }
    if key.len() >= 2
        && ((key.starts_with('"') && key.ends_with('"'))
            || (key.starts_with('\'') && key.ends_with('\'')))
    {
        key = &key[1..key.len() - 1];
    }
    Some(key.trim().to_owned())
}

fn byo_key_problem(provider: &str, key: &str) -> Option<&'static str> {
    if byo_provider(provider).is_none() {
        return Some("Unsupported provider.");
    }
    if !(8..=512).contains(&key.len())
        || !key.is_ascii()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.~+/=".contains(&b))
    {
        return Some("Paste one API key using letters, digits, and - _ . ~ + / = only.");
    }
    if key
        .find('=')
        .is_some_and(|index| key[index..].bytes().any(|b| b != b'='))
    {
        return Some("Paste only the API key, not a command or environment assignment.");
    }
    if crate::connection::is_claude_subscription_token(key) {
        return Some(crate::connection::CLAUDE_SUBSCRIPTION_HELP);
    }
    None
}

fn read_byo_key(provider_label: &str, provider: &str) -> Result<Option<String>, Error> {
    let title = format!("Connect {provider_label}");
    let key = super::provider_setup::prompt_field_validated(
        "save",
        &title,
        "Paste one API key.",
        "API key",
        true,
        false,
        |raw| match normalize_byo_key(raw, provider) {
            Some(key) => byo_key_problem(provider, &key).map_or(Ok(()), |problem| Err(problem.into())),
            None => Err("Unsupported Freepi BYO provider.".into()),
        },
    )?;
    Ok(key.and_then(|raw| normalize_byo_key(&raw, provider)))
}

/// Add an API key for one of Freepi's supported BYO provider aliases.
/// The caller owns the opt-in command gate (`FREEPI_BYO=1`).
pub(super) fn byo_connect(agent: &mut Agent) -> Result<(), Error> {
    let options: Vec<String> = BYO_CONNECT_PROVIDERS
        .iter()
        .map(|(id, label, _)| format!("{label} ({id})"))
        .collect();
    let Some(index) = select_provider("Connect your API key", &options, "")? else {
        return Ok(());
    };
    let (provider, label, _) = BYO_CONNECT_PROVIDERS[index];
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    let retired = crate::connection::is_retired_claude_login(&auth[provider]);
    if auth[provider]["type"] == "oauth" && !retired {
        super::emit_notice(
            agent.settings.fullscreen,
            format!("{label} already has OAuth credentials. `/connect` will not replace them."),
        );
        return Ok(());
    }
    if !auth[provider].is_null() && !retired && auth[provider]["type"] != "api_key" {
        super::emit_notice(
            agent.settings.fullscreen,
            format!("{label} has another stored credential type. Nothing was changed."),
        );
        return Ok(());
    }
    let extra = if auth[provider].has_key("moreKeys") { " Its extra keys are removed too." } else { "" };
    if auth[provider]["type"] == "api_key"
        && !crate::session_picker::confirm(&format!(
            "Replace the existing {label} API key in auth.json?{extra} The old key cannot be restored by `/disconnect`."
        ))?
    {
        return Ok(());
    }
    if !crate::session_picker::confirm(&format!(
        "Store a {label} API key in Typo's auth.json. Typo will use the selected provider configuration; no provider request is made during setup. Continue?"
    ))? {
        return Ok(());
    }
    let previous_record = auth[provider].clone();
    let Some(key) = read_byo_key(label, provider)? else {
        return Ok(());
    };
    super::provider_setup::save_byo_api_key(agent, provider, &key, &previous_record)?;
    super::emit_notice(
        agent.settings.fullscreen,
        format!("Connected your {label} API key. Choose a model with `/model` to use it."),
    );
    Ok(())
}

/// Remove only an API key previously recorded by `byo_connect`.
pub(super) fn byo_disconnect(agent: &mut Agent, reference: &str) -> Result<(), Error> {
    let auth = resources::auth_config(&resources::agent_dir()?)?;
    let connected: Vec<_> = BYO_CONNECT_PROVIDERS
        .iter()
        .copied()
        .filter(|(provider, _, _)| {
            auth[*provider]["type"] == "api_key" && auth[*provider]["freepiByo"] == true
        })
        .collect();
    if connected.is_empty() {
        super::emit_notice(
            agent.settings.fullscreen,
            "No API key added with `/connect` is stored on this computer.",
        );
        return Ok(());
    }
    let selected = if reference.trim().is_empty() {
        let options: Vec<_> = connected
            .iter()
            .map(|(provider, label, _)| format!("{label} ({provider})"))
            .collect();
        let Some(index) = select_provider("Remove which connected API key?", &options, "")? else {
            return Ok(());
        };
        connected[index]
    } else {
        let Some((provider, _, _)) = byo_provider(reference.trim()) else {
            super::emit_notice(
                agent.settings.fullscreen,
                "Choose one of the providers listed by `/disconnect`.",
            );
            return Ok(());
        };
        let Some(item) = connected.iter().copied().find(|(id, _, _)| *id == provider) else {
            super::emit_notice(
                agent.settings.fullscreen,
                "That provider has no API key added with `/connect`.",
            );
            return Ok(());
        };
        item
    };
    let (provider, label, _) = selected;
    if agent
        .connection
        .as_ref()
        .is_some_and(|connection| connection.provider == provider)
    {
        super::emit_notice(
            agent.settings.fullscreen,
            format!("Switch away from {label} with `/model`, then run `/disconnect {provider}`."),
        );
        return Ok(());
    }
    if !crate::session_picker::confirm(&format!(
        "Remove the {label} API key that was added with `/connect`? This removes it from this computer; revoke it separately with {label}."
    ))? {
        return Ok(());
    }
    if super::provider_setup::remove_byo_api_key(agent, provider)? {
        super::emit_notice(
            agent.settings.fullscreen,
            format!("Removed the connected {label} API key from this computer."),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            "The connected API key changed before removal. Nothing was removed.",
        );
    }
    Ok(())
}

/// The `auth.json` record for a llama.cpp sign-in with the key as typed.
fn llama_record(url: &str, key: &str) -> Value {
    let mut record = object! {"type":"api_key",env:{LLAMA_BASE_URL:url}};
    if !key.is_empty() {
        record["key"] = crate::catalog::literal_config_value(key).into();
    }
    record
}

fn credential(
    registry: &crate::catalog::ProviderRegistrations,
    provider: &Provider,
    offline: bool,
) -> Result<Option<Value>, Error> {
    if provider.id == crate::llama::ID {
        let default =
            std::env::var("LLAMA_BASE_URL").unwrap_or_else(|_| crate::llama::DEFAULT_URL.into());
        let title = "llama.cpp server address";
        let subtitle = format!("Press Enter for {default}, or type another address.");
        let valid_url = |typed: &str| {
            if super::provider_setup::is_key(typed) {
                Err("That looks like an API key. Type the server's address; the key is asked for next.".to_owned())
            } else if typed.is_empty() || crate::llama::typed_url(typed).is_ok() {
                Ok(())
            } else {
                Err("Type the server's address, such as http://127.0.0.1:8080.".to_owned())
            }
        };
        let (mut entered, mut key, mut note) = (String::new(), String::new(), String::new());
        loop {
            if !super::provider_setup::retry_field("next", title, &subtitle, false, &mut entered, &note, valid_url)? {
                return Ok(None);
            }
            note.clear();
            let url = crate::llama::typed_url(if entered.is_empty() { &default } else { &entered })?;
            let subtitle = "Paste your key, or leave this blank if the server needs none.";
            if !super::provider_setup::retry_field("save", "API key (optional)", subtitle, true, &mut key, "", super::provider_setup::valid_key)? {
                return Ok(None);
            }
            let typed = super::provider_setup::clean_key(&key)?;
            let client = crate::llama::Client::new(&url, (!typed.is_empty()).then(|| typed.clone()))?;
            match client.list(false) {
                Ok(_) => return Ok(Some(llama_record(&url, &typed))),
                Err(error) => note = format!("{error} Check that the server is running, and the address and key."),
            }
        }
    }
    if provider.id == "amazon-bedrock" {
        let options = [
            "Bearer token",
            "AWS profile",
            "Existing AWS credential chain",
        ]
        .map(str::to_owned);
        match select_provider("Connect Amazon Bedrock", &options, "")? {
            None => return Ok(None),
            Some(1) => {
                return Ok(field("Enter AWS profile name", false)?
                    .map(|profile| object! {"type":"api_key",env:object! {AWS_PROFILE:profile}}));
            }
            Some(2) => {
                return Ok(crate::session_picker::confirm(
                    "Configure AWS credentials, then press Enter to continue",
                )?
                .then(|| object! {"type":"api_key"}));
            }
            _ => {}
        }
    }
    if provider.id == "google-vertex" {
        let options = [
            "Google Cloud API key",
            "Application Default Credentials",
            "Service account credentials file",
        ]
        .map(str::to_owned);
        let Some(method) = select_provider(
            "Connect Google Vertex AI",
            &options,
            "",
        )?
        else {
            return Ok(None);
        };
        if method != 0 {
            let Some(project) = step("Enter Google Cloud project ID")? else {
                return Ok(None);
            };
            let location = if method == 2 { step("Enter Google Cloud location")? } else { field("Enter Google Cloud location", false)? };
            let Some(location) = location else {
                return Ok(None);
            };
            let mut stored = object! {"type":"api_key",env:object! {GOOGLE_CLOUD_PROJECT:project,GOOGLE_CLOUD_LOCATION:location}};
            if method == 2 {
                let Some(path) = field("Enter service account credentials file path", false)?
                else {
                    return Ok(None);
                };
                stored["env"]["GOOGLE_APPLICATION_CREDENTIALS"] = path.into();
            }
            return Ok(Some(stored));
        }
    }
    if provider.id == crate::timp::ID {
        let token = super::provider_setup::prompt_field(
            "Connect TIMP",
            "Leave this blank to use the TIMP proxy on this computer.",
            "Proxy token",
            true,
            true,
        )?;
        return Ok(token.map(|token| {
            let token = token.trim();
            object! {"type":"api_key",key:if token.is_empty() { crate::timp::DEFAULT_API_KEY } else { token }}
        }));
    }
    let title = if provider.key_name.ends_with("API key") {
        format!("API key · {}", provider.name)
    } else {
        provider.key_name.clone()
    };
    let Some((key, checked)) = super::provider_setup::read_checked_key(registry, &title, &provider.id, offline, "")?
    else {
        return Ok(None);
    };
    let mut stored = object! {"type":"api_key",key:key};
    if !checked {
        stored["unchecked"] = true.into();
    }
    if matches!(
        provider.id.as_str(),
        "cloudflare-ai-gateway" | "cloudflare-workers-ai"
    ) {
        let account = "Enter Cloudflare account ID";
        let account = if provider.id == "cloudflare-ai-gateway" { step(account)? } else { field(account, false)? };
        let Some(account) = account else {
            return Ok(None);
        };
        stored["env"]["CLOUDFLARE_ACCOUNT_ID"] = account.into();
        if provider.id == "cloudflare-ai-gateway" {
            let Some(gateway) = field("Enter Cloudflare AI Gateway ID", false)? else {
                return Ok(None);
            };
            stored["env"]["CLOUDFLARE_GATEWAY_ID"] = gateway.into();
        }
    }
    Ok(Some(stored))
}

fn refresh_target<'a>(active: &'a str, changed: &str) -> Option<&'a str> {
    // All three routes share the FreePi sign-in. Keep the selected route,
    // especially a private one, while rebuilding its credentials.
    (active == changed
        || (crate::freepi::is_freepi_provider(active)
            && crate::freepi::is_freepi_provider(changed)))
    .then_some(active)
}

pub(super) fn refresh_current(agent: &mut Agent, provider: &str) -> Result<(), Error> {
    if let Some(active) = agent
        .connection
        .as_ref()
        .and_then(|c| refresh_target(&c.provider, provider))
        .map(str::to_owned)
    {
        // A failed reload must not leave an old account connected.
        let old = agent.connection.take().unwrap();
        agent.publish_coordinator();
        let mut next = Connection::load(
            &active,
            &old.model,
            old.fallback_template.as_deref(),
            &agent.prompt_resources.providers,
        )?;
        next.thinking = old.thinking;
        agent.connection = Some(next);
        agent.publish_coordinator();
        if crate::freepi::is_freepi_provider(provider) {
            agent.sync_provider_tools()?;
        }
    }
    Ok(())
}

/// After a key or sign-in is removed: reload the current model, or let go of it when
/// nothing can reach it any more. Returns what to do next, for the end of the notice.
pub(super) fn after_removal(agent: &mut Agent, provider: &str) -> Result<&'static str, Error> {
    let Some(active) = agent.connection.as_ref().and_then(|c| refresh_target(&c.provider, provider)).map(str::to_owned) else {
        return Ok("");
    };
    let models = catalog::available(&agent.prompt_resources.providers)?;
    // An environment variable can still connect a built-in provider.
    if models.iter().any(|model| model["provider"] == active) {
        refresh_current(agent, provider)?;
        return Ok("");
    }
    agent.connection = None;
    agent.publish_coordinator();
    if crate::freepi::is_freepi_provider(provider) {
        agent.sync_provider_tools()?;
    }
    Ok(if models.is_empty() { " Connect a provider with /login." } else { " Choose another model with /model." })
}

/// Ask for FreePi consent once, before anything is sent.
fn ensure_freepi_consent(term: &mut Terminal, dir: &Path) -> Result<bool, Error> {
    if crate::freepi::credentials::has_current_consent_receipt(dir) {
        return Ok(true);
    }
    if !freepi_consent(term)? {
        return Ok(false);
    }
    crate::freepi::credentials::save_consent_receipt(dir, crate::freepi::CONSENT_VERSION)?;
    Ok(true)
}

/// A failure to reach FreePi in the words other failures use, not `curl`'s.
fn freepi_words(error: Error, base: &str) -> Error {
    let endpoint = ("FreePi".to_owned(), base.to_owned());
    match super::transcript::plain_error(&error.to_string(), Some(&endpoint)) {
        Some(plain) => plain.into(),
        None => error,
    }
}

/// Ask for a FreePi token and check it with FreePi before it is saved.
fn freepi_token(dir: &Path, offline: bool) -> Result<Option<Value>, Error> {
    {
        let mut term = Terminal::open(Mode::DialogInput)?;
        if !ensure_freepi_consent(&mut term, dir)? {
            return Ok(None);
        }
    }
    let mut issue = String::new();
    loop {
        let Some(token) = super::provider_setup::read_token("FreePi token", &issue)? else {
            return Ok(None);
        };
        let base = crate::freepi::base_url();
        if offline {
            return Ok(Some(crate::freepi::credentials::account_record(&token, &base)));
        }
        match crate::freepi::api::fetch_me(&base, &token) {
            Ok(_) => return Ok(Some(crate::freepi::credentials::account_record(&token, &base))),
            Err(error) if error.to_string().starts_with("unauthorized") => {
                issue = "FreePi rejected this token. Paste another one, or press Esc.".to_owned();
            }
            Err(error) => issue = printable(&freepi_words(error, &base).to_string()),
        }
    }
}

/// Run the FreePi sign-in. Esc or Ctrl+C (also kitty-encoded, and on Windows) cancels
/// the consent question and the wait for approval as keys, never as a signal that could
/// end Typo. `None` when the user backed out.
fn freepi_login(dir: &Path, device_login: bool) -> Result<Option<String>, Error> {
    use crate::freepi::auth::Step;
    let mut term = Terminal::open(Mode::DialogInput)?;
    if !ensure_freepi_consent(&mut term, dir)? {
        return Ok(None);
    }
    term.with_text_selection(|term| {
        let mut prompt = super::sign_in::Prompt::link("FreePi", "", "", "Contacting FreePi…");
        prompt.tick(term)?;
        let mut cancelled = false;
        let result = crate::freepi::auth::run_login(dir, device_login, &mut |step| {
            match step {
                Step::Show(link) => {
                    prompt = super::sign_in::Prompt::link("FreePi", &link.url, &link.code, link.guidance);
                    cancelled = prompt.tick(term).is_err();
                }
                Step::Wait => cancelled |= prompt.cancelled(term),
            }
            cancelled
        });
        if cancelled { Ok(None) } else { result.map(Some).map_err(|error| freepi_words(error, &crate::freepi::base_url())) }
    })?
}

fn save_login(
    dir: &Path,
    provider: &str,
    previous: &Value,
    stored: &Value,
    pre_persisted_freepi: bool,
) -> Result<(), Error> {
    resources::update_auth_json(dir, |doc| {
        // One Codex account is saved as Pi saves it; only another account is recorded beside it.
        if provider == crate::plan_usage::CODEX && crate::account_records::needs_records(doc, provider, stored) {
            // Another ChatGPT account is kept beside the one in use, never put in its place silently.
            crate::account_records::reconcile(doc, provider);
            if doc[provider] != *previous && !(previous.is_null() && !doc[provider].is_object()) {
                return Err("Credentials changed during sign-in. Sign in again to continue.".into());
            }
            // The same workspace and user updates that account; any other is added and used,
            // with the previous one parked. One write, under this lock.
            let mut next = stored.clone();
            crate::connection::keep_extra_keys(previous, &mut next);
            crate::account_records::add(doc, provider, &next, true)?;
            return Ok(true);
        }
        update_login_record(doc, provider, previous, stored, pre_persisted_freepi)?;
        Ok(true)
    })?;
    Ok(())
}

fn update_login_record(
    doc: &mut Value,
    provider: &str,
    previous: &Value,
    stored: &Value,
    pre_persisted_freepi: bool,
) -> Result<(), Error> {
    if !doc.is_object() {
        return Err("Credentials changed during sign-in. Sign in again to continue.".into());
    }
    if pre_persisted_freepi
        && provider == crate::freepi::PROVIDER_ID
        && stored["freepiIssuer"].is_string()
    {
        if doc[provider] != *stored {
            return Err("Credentials changed during sign-in. Sign in again to continue.".into());
        }
        return Ok(());
    }
    if doc[provider] != *previous {
        return Err("Credentials changed during sign-in. Sign in again to continue.".into());
    }
    let mut next = stored.clone();
    crate::connection::keep_extra_keys(previous, &mut next);
    doc[provider] = next;
    Ok(())
}

fn is_guest_login_request(reference: &str) -> bool {
    reference.trim().eq_ignore_ascii_case("guest")
}

fn looks_like_project(cwd: &Path) -> bool {
    if let Some(home) = crate::path_input::home_dir()
        && let (Ok(cwd), Ok(home)) = (cwd.canonicalize(), home.canonicalize())
        && cwd == home
    {
        return false;
    }
    [
        ".git",
        "package.json",
        "pyproject.toml",
        "Cargo.toml",
        "go.mod",
        "pom.xml",
        "Gemfile",
        "composer.json",
    ]
    .iter()
    .any(|marker| cwd.join(marker).exists())
        || std::fs::read_dir(cwd).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(".sln") || name.ends_with(".csproj"))
            })
        })
}

fn freepi_guest_login(
    dir: &Path,
    offline: bool,
    first_task_project: Option<bool>,
) -> Result<Option<crate::freepi::auth::GuestLoginResult>, Error> {
    if crate::resources::offline(offline) {
        return Err("/login guest requires an online connection.".into());
    }
    if !std::io::IsTerminal::is_terminal(&std::io::stdin())
        || !std::io::IsTerminal::is_terminal(&std::io::stdout())
    {
        return Err("/login guest requires an interactive terminal.".into());
    }
    if crate::freepi::credentials::guest_credential_conflict(dir)? {
        return Err(
            "A FreePi credential is already stored. Guest sign-in left it unchanged.".into(),
        );
    }

    let mut term = Terminal::open(Mode::DialogInput)?;
    if !ensure_freepi_consent(&mut term, dir)? {
        return Ok(None);
    }
    crate::modal::Modal {
        rows: vec![crate::canvas::muted("Starting your guest trial…")],
        ..crate::modal::Modal::new("Try FreePi as a guest")
    }
    .draw(&mut term)?;
    let result = crate::freepi::auth::run_guest_login(dir)
        .map_err(|error| freepi_words(error, &crate::freepi::base_url()))?;
    let me = crate::freepi::api::MeResponse {
        guest: true,
        ..Default::default()
    };
    let mut notes: Vec<String> = crate::freepi::auth::guest_startup_note(&me)
        .map(str::to_owned)
        .into_iter()
        .collect();
    if let (Some(code), Some(credits)) = (result.claim_code.as_deref(), result.github_bonus_credits)
        && let Some(box_text) = crate::freepi::auth::format_guest_bonus_box(code, credits)
    {
        notes.push(box_text);
    }
    if result.first_task_treatment
        && let Some(project) = first_task_project
    {
        notes.push(crate::freepi::auth::first_task_hint(project).to_owned());
    }
    // The claim code is shown once, here. It is not attached to a session event or a
    // login status record, so the box stays until the user has read it.
    while !notes.is_empty() {
        let width = crate::modal::Layout::of(&term).width;
        crate::modal::Modal {
            rows: crate::modal::text(&notes.join("\n\n"), width, |line| line.to_owned()),
            hint: "Enter continue".into(),
            ..crate::modal::Modal::new("Your guest trial is ready")
        }
        .draw(&mut term)?;
        if matches!(term.key()?, Key::Enter | Key::Cancel | Key::Interrupt | Key::Eof) {
            break;
        }
    }
    Ok(Some(result))
}

/// The FreePi consent question. Declining is the default; `y` and `n` move the choice.
fn freepi_consent(term: &mut Terminal) -> Result<bool, Error> {
    use crate::modal::{self, Layout, Modal};
    let mut accept = false;
    loop {
        let w = Layout::of(term).width;
        let mut rows = modal::text(crate::freepi::auth::CONSENT_TEXT, w, |line| line.to_owned());
        rows.truncate(Layout::of(term).rows.saturating_sub(2));
        if rows.len() + 3 <= Layout::of(term).rows {
            rows.push(String::new());
        }
        rows.push(modal::choice("Not now", !accept, w));
        rows.push(modal::choice("Accept and continue", accept, w));
        Modal {
            rows,
            hint: term.selection_hint("choose", true),
            tone: modal::Tone::Caution,
            ..Modal::new("Before you use FreePi")
        }
        .draw(term)?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(false),
            Key::Enter => return Ok(accept),
            Key::Up | Key::Down => accept = !accept,
            Key::Text(ch) => accept = ch.eq_ignore_ascii_case(&'y') || accept && !ch.eq_ignore_ascii_case(&'n'),
            _ => {}
        }
    }
}

/// Logging into the other mode should make it usable immediately. An
/// explicit CLI selection always stays, as does a model in the same mode.
fn switch_after_login(provider: &str, current: Option<&str>, explicit: bool) -> bool {
    current.is_none_or(|current| {
        !explicit
            && crate::freepi::is_freepi_provider(provider)
                != crate::freepi::is_freepi_provider(current)
    })
}

/// Whether switching to `provider` after a login must first ask the FreePi
/// privacy question (send this conversation, start fresh, or cancel): when
/// leaving another provider's model, or when a resumed session already holds
/// conversation history even though no model connection is active.
fn needs_privacy_choice(provider: &str, current: Option<&str>, has_history: bool) -> bool {
    crate::freepi::is_freepi_provider(provider) && (current.is_some() || has_history)
}

/// The model to select after logging in to `provider`: its default model, or
/// for FreePi the first available FreePi model while the catalog refreshes.
/// `scope` is the explicit `--models` scope; when set, only models inside it
/// are eligible. `Err` is the reason no model could be selected.
fn login_model<'a>(
    provider: &str,
    available: &'a [Value],
    scope: Option<&[Value]>,
) -> Result<&'a Value, String> {
    let in_scope = |m: &&Value| {
        scope.is_none_or(|scope| {
            scope
                .iter()
                .any(|s| s["provider"] == m["provider"] && s["id"] == m["id"])
        })
    };
    let ours = || {
        available
            .iter()
            .filter(|m| m["provider"] == provider)
            .filter(in_scope)
    };
    let default = catalog::default_model(provider);
    default
        .and_then(|default| ours().find(|m| m["id"] == default))
        .or_else(|| {
            crate::freepi::is_freepi_provider(provider)
                .then(|| ours().next())
                .flatten()
        })
        .ok_or_else(|| match default {
            Some(default) => format!("its default model \"{default}\" is not available"),
            None => format!("no default model is configured for provider \"{provider}\""),
        })
}

pub(super) fn login(
    agent: &mut Agent,
    args: &Args,
    reference: &str,
    sink: &Events,
) -> Result<bool, Error> {
    login_with_method(agent, args, reference, sink, false)
}

pub(super) fn login_account(
    agent: &mut Agent,
    args: &Args,
    reference: &str,
    sink: &Events,
) -> Result<bool, Error> {
    login_with_method(agent, args, reference, sink, true)
}

fn account_alias(reference: &str) -> Option<&'static str> {
    match reference.trim().to_ascii_lowercase().as_str() {
        "chatgpt" => Some("openai"),
        "codex" => Some("openai-codex"),
        _ => None,
    }
}

/// Connect a provider. `false` when the user backed out.
fn login_with_method(
    agent: &mut Agent,
    args: &Args,
    reference: &str,
    sink: &Events,
    account_only: bool,
) -> Result<bool, Error> {
    let guest_requested = is_guest_login_request(reference);
    let mut choices = providers(&agent.prompt_resources.providers)?;
    if guest_requested
        && (resources::offline(args.offline)
            || !std::io::IsTerminal::is_terminal(&std::io::stdin())
            || !std::io::IsTerminal::is_terminal(&std::io::stdout()))
    {
        return Err("/login guest requires an online interactive terminal.".into());
    }
    let reference = reference.trim();
    let alias = account_alias(reference)
        .filter(|_| !choices.iter().any(|p| p.id.eq_ignore_ascii_case(reference)));
    let reference = alias.unwrap_or(reference);
    let exact = if guest_requested {
        choices
            .iter()
            .position(|p| p.id == crate::freepi::PROVIDER_ID)
    } else {
        choices.iter().position(|p| {
            p.id.eq_ignore_ascii_case(reference) || p.name.eq_ignore_ascii_case(reference)
        })
        .or_else(|| {
            let id = crate::provider_names::named(reference)?;
            choices.iter().position(|p| p.id == id)
        })
    };
    if guest_requested && exact.is_none() {
        return Err("FreePi is not available as a provider in this configuration.".into());
    }
    if exact.is_none()
        && !account_only
        && let Some((id, ..)) = crate::provider_names::named(reference).and_then(crate::provider_names::stock)
    {
        return super::provider_setup::add_custom_provider(agent, args, sink, Some(id), "");
    }
    let direct = exact.is_some();
    if let Some(index) = exact {
        choices = vec![choices.remove(index)];
    }
    let custom_oauth: Vec<String> = choices
        .iter()
        .filter(|p| agent.prompt_resources.providers.has_extension_oauth(&p.id))
        .map(|p| p.id.clone())
        .collect();
    if account_only {
        choices.retain(|p| p.oauth);
    }
    choices.sort_by_cached_key(|p| super::provider_setup::provider_sort_key(&p.id, &p.name));
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    let disk = resources::config(&dir, "models.json")?;
    let name_of = |p: &Provider| match p.id.as_str() {
        "openai" => "OpenAI / ChatGPT".to_owned(),
        "anthropic" => "Anthropic / Claude".to_owned(),
        "google" => "Google / Gemini".to_owned(),
        "xai" => "xAI / Grok".to_owned(),
        "moonshotai" => "Moonshot AI / Kimi".to_owned(),
        "free-pi" => "FreePi, free models".to_owned(),
        _ => p.name.clone(),
    };
    let allow_custom = !direct && !account_only;
    const LOCAL: [&str; 2] = ["ollama", "lmstudio"];
    // Stock providers not connected yet. A connected one is among the choices already.
    let stock: Vec<_> = crate::provider_names::STOCK
        .iter()
        .filter(|(id, ..)| allow_custom && !LOCAL.contains(id) && !(*id == "llama-cpp" && choices.iter().any(|p| p.id == crate::llama::ID)) && !choices.iter().any(|p| p.id == *id))
        .collect();
    let name_width = choices.iter().map(|p| crate::width::visible_width(&name_of(p))).max().unwrap_or(0).min(28);
    enum Row {
        Known(usize),
        Stock(&'static str),
    }
    let mut rows: Vec<(Row, String)> = choices
        .iter()
        .enumerate()
        .map(|(index, p)| {
            let name = crate::session_picker::clipped_ellipsis(&name_of(p), name_width);
            let pad = " ".repeat(name_width - crate::width::visible_width(&name));
            let keyless = disk["providers"][&p.id]["apiKey"] == "local" && !auth[&p.id].is_object();
            let method = match (p.oauth, p.api && !account_only) {
                _ if keyless => "needs no key",
                _ if p.id == crate::llama::ID => "this computer",
                (true, true) => "account or key",
                (true, false) => "account",
                _ if p.id == "anthropic" => "account or key",
                _ => "API key",
            };
            let record = &auth[&p.id];
            let status = match record.is_object() && !crate::connection::is_retired_claude_login(record) {
                true if record["unchecked"] == true => "key saved, not checked",
                true => "connected",
                false => "",
            };
            // One column: what you have, or else how to connect. A second one was cut
            // at 60 columns, and `/provider` words a connected row the same way.
            let note = if status.is_empty() { method } else { status };
            // After the tab: words the search also finds.
            (Row::Known(index), format!("{name}{pad}  {note}\t{} {} {}{}", p.id, p.name, crate::provider_names::also(&p.id), if p.id == crate::llama::ID { " local server free offline" } else { "" }))
        })
        .collect();
    // The best-known local servers follow the popular providers, where they are seen without scrolling.
    let local_at = choices
        .iter()
        .take_while(|p| super::provider_setup::is_popular(&p.id))
        .count();
    // The rest is alphabetical, whichever list a provider comes from.
    for &&(id, name, base, _) in &stock {
        let on_this_computer = base.starts_with("http://");
        let (method, words) = if on_this_computer { ("this computer", "local server free offline") } else { ("API key", "") };
        let label = format!("{name:<name_width$}  {method:<14}  \t{id} {base} {words} {}", crate::provider_names::also(id));
        let at = rows[local_at..]
            .iter()
            .position(|(row, _)| match row {
                Row::Known(index) => choices[*index].name.to_lowercase() > name.to_lowercase(),
                Row::Stock(other) => crate::provider_names::display_name(other).to_lowercase() > name.to_lowercase(),
            })
            .map_or(rows.len(), |at| at + local_at);
        rows.insert(at, (Row::Stock(id), label));
    }
    if allow_custom {
        rows.splice(local_at..local_at, LOCAL.iter().map(|id| {
            let name = crate::provider_names::display_name(id);
            (Row::Stock(id), format!("{name:<name_width$}  {:<14}  \tlocal server free offline", "this computer"))
        }));
    }
    let (rows, mut labels): (Vec<Row>, Vec<String>) = rows.into_iter().unzip();
    if allow_custom {
        labels.push("+ Add a provider by address\tanother url custom local server vllm llama.cpp openai anthropic compatible endpoint".to_owned());
    }
    let mut picked = None;
    let mut guest_result = None;
    // Kept while looking around, so coming back finds the list as it was left.
    let mut typed = reference.to_owned();
    let (provider, stored, pre_persisted_freepi, use_oauth) = 'connect: loop {
        let p = if direct {
            &choices[0]
        } else {
            // Text that matches no provider goes to the last row, which can be an address.
            let Some(index) = crate::session_picker::select_provider_or_new(
                "Connect a provider",
                &labels,
                &mut typed,
                picked,
                allow_custom,
            )?
            else {
                return Ok(false);
            };
            if typed.starts_with('/') && index + 1 == labels.len() {
                // A command typed here was meant for the message box.
                sink.edit_draft(crate::events::EditorChange::Set(typed));
                return Ok(false);
            }
            picked = Some(index);
            let (known, stock) = match rows.get(index) {
                Some(Row::Known(index)) => (Some(*index), None),
                Some(Row::Stock(id)) => (None, Some(*id)),
                None => (None, None),
            };
            let Some(known) = known else {
                // Only an address is worth carrying over; "local" or "custom" was a search.
                let address = stock.is_none() && super::provider_setup::is_address_or_key(&typed);
                // It stays in the search box, so Esc comes back to it; a key never does.
                let entered = if !address {
                    String::new()
                } else if super::provider_setup::is_key(&typed) {
                    std::mem::take(&mut typed)
                } else {
                    typed.clone()
                };
                let done = {
                    let _esc = crate::modal::esc_says("back");
                    super::provider_setup::add_custom_provider(agent, args, sink, stock, &entered)?
                };
                if done {
                    return Ok(true);
                }
                continue;
            };
            &choices[known]
        };
        let _esc = (!direct).then(|| crate::modal::esc_says("back"));
        let mut issue = String::new();
        // How to connect, asked only when there is a choice. Esc goes back one screen.
        loop {
        let mut pre_persisted_freepi = false;
        let mut guest_requested = guest_requested;
        let mut asked = false;
        let use_oauth = if guest_requested || (account_only || alias.is_some()) && p.oauth {
            true
        } else if p.id == "anthropic" && !account_only && !custom_oauth.iter().any(|custom| custom == &p.id) {
            asked = true;
            let options = ["Use an API key", "Claude Code and its own sign-in"].map(str::to_owned);
            match select_provider("Connect Anthropic", &options, "")? {
                Some(1) => {
                    if !crate::claude_code::installed() {
                        return Err(crate::claude_code::NOT_INSTALLED.into());
                    }
                    let _esc = crate::modal::esc_says("back");
                    super::select_model(agent, args, agent.settings.fullscreen, "claude-code/", sink)?;
                    if agent.connection.as_ref().is_some_and(|c| c.provider == crate::claude_code::PROVIDER) {
                        return Ok(true);
                    }
                    continue;
                }
                Some(_) => false,
                None if direct => return Ok(false),
                None => continue 'connect,
            }
        } else if p.oauth && p.api {
            asked = true;
            let account = match p.id.as_str() {
                id if custom_oauth.iter().any(|custom| custom == id) => "Sign in with an account",
                "openai" => "Sign in with ChatGPT",
                "xai" => "Sign in with SuperGrok or X Premium",
                "meta" => "Sign in with Meta",
                "free-pi" => "Sign in or create an account",
                _ => "Sign in with an account",
            };
            let mut options = vec![account.to_owned(), format!("Use an {}", if p.id == "free-pi" { "existing FreePi token" } else { "API key" })];
            if p.id == "free-pi"
                && !resources::offline(args.offline)
                && !crate::freepi::credentials::guest_credential_conflict(&dir)?
            {
                options.insert(1, "Try it as a guest, no account needed".to_owned());
            }
            let title = format!("Connect {}{}{issue}", if p.id == "free-pi" { "FreePi" } else { p.name.as_str() }, if issue.is_empty() { "" } else { "\n" });
            issue.clear();
            let Some(index) = select_provider(&title, &options, "")? else {
                if direct {
                    return Ok(false);
                }
                continue 'connect;
            };
            guest_requested = options.len() == 3 && index == 1;
            index == 0 || guest_requested
        } else {
            p.oauth
        };
        if !use_oauth
            && (matches!(p.id.as_str(), "fireworks" | "boundless")
                || resources::config(&dir, "models.json")?["providers"][&p.id]["typoSetup"] == true)
        {
            let _esc = asked.then(|| crate::modal::esc_says("back"));
            if super::provider_setup::login_key(agent, args, sink, &p.id)? {
                return Ok(true);
            }
            match (asked, direct) {
                (true, _) => continue,
                (_, true) => return Ok(false),
                _ => continue 'connect,
            }
        }
        let _esc = asked.then(|| crate::modal::esc_says("back"));
        let stored = if use_oauth {
            let registry = &agent.prompt_resources.providers;
            if guest_requested {
                let first_task_project = (!agent.has_conversation_turns()
                    && args.messages.is_empty()
                    && args.prompt_template.is_empty()
                    && args.file_args.is_empty())
                .then(|| looks_like_project(&agent.settings.shell.cwd));
                let started = match freepi_guest_login(&dir, args.offline, first_task_project) {
                    // Another way to connect is one key away, so stay where it is offered.
                    Err(error) if asked => {
                        issue = printable(&error.to_string());
                        // Signing in needs the same network, so it is no way around that.
                        if !issue.starts_with("Could not reach") {
                            issue.push_str(" Sign in or create an account instead: it is free too.");
                        }
                        continue;
                    }
                    started => started?,
                };
                started.map(|result| {
                    let record = crate::freepi::credentials::account_record(
                        &result.token,
                        &crate::freepi::base_url(),
                    );
                    guest_result = Some(result);
                    record
                })
            } else if registry.has_extension_oauth(&p.id) {
                registry
                    .host
                    .upgrade()
                    .ok_or("OAuth extension host exited")?
                    .oauth_login(&p.id, |update| {
                        if let Some(message) = update["notice"].as_str() {
                            println!("{}", printable(message));
                        }
                        Ok(())
                    })
                    .map_err(crate::oauth_http::with_next_step)?
            } else if p.id == "free-pi" {
                freepi_login(&dir, args.device_login)?.map(|token| {
                    pre_persisted_freepi = true;
                    crate::freepi::credentials::account_record(&token, &crate::freepi::base_url())
                })
            } else {
                (|| -> Result<_, Error> {
                    Ok(if p.id == "openrouter" {
                        crate::openrouter_oauth::login()?
                    } else if p.id == "openai" {
                        let client = (auth["openai"]["type"] == "oauth")
                            .then(|| auth["openai"]["clientId"].as_str())
                            .flatten();
                        crate::chatgpt_oauth::login(client)?
                    } else if p.id == "github-copilot" {
                        match super::provider_setup::prompt_field_validated(
                            "next",
                            "Connect GitHub Copilot",
                            "Press Enter to use github.com, or type your company's GitHub address.",
                            "github.com",
                            false,
                            true,
                            |_| Ok(()),
                        )? {
                            Some(domain) => crate::copilot_oauth::login(&domain)?,
                            None => None,
                        }
                    } else if p.id == "xai" {
                        crate::xai_oauth::login()?
                    } else if p.id == "meta" {
                        crate::meta_oauth::login()?
                    } else if p.id == "kimi-coding" {
                        crate::kimi_oauth::login()?
                    } else if let Some(gateway) = &p.radius_gateway {
                        crate::radius_oauth::login(&p.name, gateway)?
                    } else {
                        crate::codex_oauth::login()?
                    })
                })()
                .map_err(crate::oauth_http::with_next_step)?
            }
        } else if p.id == "free-pi" {
            freepi_token(&dir, resources::offline(args.offline))?
        } else {
            credential(&agent.prompt_resources.providers, p, resources::offline(args.offline))?
        };
        if let Some(stored) = stored {
            break 'connect (p, stored, pre_persisted_freepi, use_oauth);
        }
        if asked {
            continue;
        }
        if direct {
            if p.id == "free-pi" {
                super::emit_notice(
                    agent.settings.fullscreen,
                    "FreePi is not connected. Run /login to connect it or any other provider.",
                );
            }
            return Ok(false);
        }
        continue 'connect;
        }
    };
    let keep = super::provider_setup::keep_default(agent, args)?;
    if guest_result.is_none() {
        save_login(
            &dir,
            &provider.id,
            &auth[&provider.id],
            &stored,
            pre_persisted_freepi,
        )?;
    }
    crate::radius_catalog::refresh_background(
        &agent.prompt_resources.providers,
        Some(&provider.id),
        args.offline,
    );
    crate::sound::play(crate::sound::Cue::Success);
    if provider.id == crate::llama::ID && !resources::offline(args.offline) {
        crate::llama::refresh_stored(&agent.prompt_resources.providers)?;
    }
    let current = agent.connection.as_ref().map(|c| c.provider.clone());
    refresh_current(agent, &provider.id)?;
    let mut selected = None;
    let mut guidance = None;
    let explicit = args.model.is_some() || args.provider.is_some() || !args.models.is_empty();
    if switch_after_login(&provider.id, current.as_deref(), explicit) {
        let available = catalog::available(&agent.prompt_resources.providers)?;
        let scope: Option<Vec<Value>> = (!args.models.is_empty())
            .then(|| agent.scope.iter().map(|s| s.model.clone()).collect());
        match login_model(&provider.id, &available, scope.as_deref()) {
            Ok(model) => {
                let id = model["id"].as_str().unwrap_or_default().to_owned();
                // Leaving a private provider for FreePi asks the same privacy
                // question as `/model` and `/free`. Cancelling keeps the old
                // model and defaults; the login itself still succeeded.
                let fullscreen = agent.settings.fullscreen;
                let has_history = agent
                    .session
                    .as_ref()
                    .is_some_and(|s| !s.transcript.is_empty());
                let switched =
                    if needs_privacy_choice(&provider.id, current.as_deref(), has_history) {
                        super::confirm_and_switch_to_freepi(agent, args, fullscreen, model, sink)?
                    } else {
                        for event in agent.switch_model(model, None, "set")? {
                            agent.session_event(event, sink)?;
                        }
                        true
                    };
                if switched && !keep {
                    let settings = resources::update_global_settings(|s| {
                        s["defaultProvider"] = provider.id.as_str().into();
                        s["defaultModel"] = id.as_str().into();
                        Ok(())
                    })?;
                    agent
                        .extension_commands()
                        .settings_changed(settings, &[&["defaultProvider"], &["defaultModel"]])?;
                }
                if switched {
                    selected = Some(id);
                }
            }
            Err(reason) => guidance = Some(reason),
        }
    }
    if agent
        .connection
        .as_ref()
        .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider))
        && crate::freepi::is_freepi_provider(&provider.id)
        && (current
            .as_deref()
            .is_some_and(crate::freepi::is_freepi_provider)
            || current.is_none() && !agent.has_conversation_turns())
    {
        // A confirmed switch with existing history already refreshed the account.
        crate::freepi::refresh_session_async(args.offline);
    }
    let selection = selected
        .as_ref()
        .map(|id| format!(" Selected {id}."))
        .unwrap_or_default();
    let success = if guest_result.is_some() {
        format!("Started a guest trial with {}.", provider.name)
    } else if use_oauth {
        format!("Signed in to {}.", provider.name)
    } else {
        super::provider_setup::saved_key_note(&provider.name, auth[&provider.id]["key"].is_string())
    };
    let check = if stored["unchecked"] == true {
        super::provider_setup::not_checked_for(&agent.prompt_resources.providers, &provider.id, args.offline)?
    } else {
        String::new()
    };
    let choose = match &agent.connection {
        _ if selected.is_some() || guidance.is_some() => String::new(),
        Some(conn) => format!(" You are still on {}. Use /model to switch.", conn.model),
        None => " Use /model to choose a model.".to_owned(),
    };
    let next = super::provider_setup::default_note(agent)?;
    super::emit_notice(agent.settings.fullscreen, crate::canvas::success(&format!("{success}{selection}{choose}{next}{check}")));
    if let Some(reason) = guidance {
        super::emit_notice(
            agent.settings.fullscreen,
            format!(
                "{} is connected, but {reason}. Use /model to choose a {}model.",
                provider.name,
                if crate::freepi::is_freepi_provider(&provider.id) {
                    "FreePi "
                } else {
                    ""
                }
            ),
        );
    }
    Ok(true)
}

pub(super) fn logout(agent: &mut Agent) -> Result<(), Error> {
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    if !auth.is_object() {
        return Err("Expected auth.json to contain an object".into());
    }
    let providers = providers(&agent.prompt_resources.providers)?;
    let mut stored: Vec<_> = auth
        .entries()
        .filter(|(_, record)| matches!(record["type"].as_str(), Some("api_key" | "oauth")))
        .map(|(id, record)| {
            let name = providers
                .iter()
                .find(|p| p.id == id)
                .map_or(id, |p| p.name.as_str());
            (id, name, record["type"] == "oauth")
        })
        .collect();
    stored.sort_by_cached_key(|p| p.1.to_lowercase());
    if stored.is_empty() {
        super::emit_notice(
            agent.settings.fullscreen,
            "No keys or sign-ins to remove. To remove a server you added, open /provider.",
        );
        return Ok(());
    }
    let labels = stored
        .iter()
        .map(|(id, name, _)| format!("{name}\t{id}"))
        .collect::<Vec<_>>();
    let Some(index) = select_provider("Remove a key or sign-in", &labels, "")? else {
        return Ok(());
    };
    let (id, name, oauth) = stored[index];
    remove_key(agent, &dir, &auth, id, name, oauth).map(|_| ())
}

/// Asks, then forgets a provider's keys or sign-in. Its address and models stay.
pub(super) fn remove_key(agent: &mut Agent, dir: &Path, auth: &Value, id: &str, name: &str, oauth: bool) -> Result<bool, Error> {
    let keys = crate::connection::key_count(&auth[id]);
    // Codex: the account confirmed is named, and only it is signed out, by its id.
    let codex = id == crate::plan_usage::CODEX;
    let confirmed = codex.then(|| crate::account_records::read(dir, id).ok()).flatten().map(|doc| {
        let accounts = crate::account_records::accounts(&doc, id);
        let label = crate::accounts::label(name, &accounts, &accounts.active);
        (crate::account_records::in_use(&doc, id), label, accounts.list.len() > 1)
    });
    let question = if let Some((_, label, others)) = &confirmed {
        let rest = if *others { " Your other Codex accounts stay." } else { "" };
        format!("Sign out of {label}? You can sign in again at any time.{rest}")
    } else if oauth || crate::freepi::is_freepi_provider(id) {
        format!("Sign out of {name}? You can sign in again at any time.")
    } else if keys > 1 {
        format!("Remove all {keys} {name} keys? Typo forgets them. You can paste them again at any time.")
    } else {
        format!("Remove the {name} key? Typo forgets it. You can paste it again at any time.")
    };
    if !crate::session_picker::confirm(&question)? {
        return Ok(false);
    }
    if crate::freepi::is_freepi_provider(id) {
        let msg = crate::freepi::auth::run_logout(dir)?;
        let next = after_removal(agent, id)?;
        super::emit_notice(agent.settings.fullscreen, format!("{msg}{next}"));
        return Ok(true);
    }
    if let Some((account, ..)) = &confirmed {
        crate::account_records::change(dir, id, |doc| crate::account_records::logout(doc, id, account.as_deref()))?;
        if let Some(account) = account {
            crate::plan_usage::forget(&crate::plan_usage::key(id, account));
        }
    } else {
        resources::update_auth_json(dir, |doc| {
            doc.remove(id);
            Ok(true)
        })?;
    }
    super::provider_setup::keep_without_key(dir, id)?;
    let next = after_removal(agent, id)?;
    if oauth {
        super::emit_notice(
            agent.settings.fullscreen,
            format!("Signed out of {}.{next}", printable(name)),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            format!(
                "Removed {}.{}",
                match keys {
                    2.. => format!("all {keys} {} keys", printable(name)),
                    _ => format!("the {} key", printable(name)),
                },
                if catalog::env_name(id).is_some_and(|name| std::env::var(name).is_ok_and(|key| !key.is_empty())) {
                    " Your environment still has one, so it stays connected."
                } else {
                    next
                }
            ),
        );
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_llama_key_is_sent_as_typed() {
        for key in ["sk$local", "!starts-like-a-command", "a$$b"] {
            let record = llama_record("http://127.0.0.1:8080", key);
            let client = crate::llama::Client::with_stored_key(&record).unwrap().unwrap();
            assert_eq!(client.inference_key(), key);
        }
    }

    #[test]
    fn short_and_long_json_text_equals_the_same_string() {
        for text in ["groq", "a-provider-name-longer-than-thirty-bytes"] {
            let parsed = &json::parse(&format!("{{\"provider\":\"{text}\"}}")).unwrap()["provider"];
            let owned = text.to_owned();
            assert!(*parsed == owned && parsed == owned && owned == *parsed, "{text}");
        }
    }

    #[test]
    fn a_finished_sign_in_is_saved_after_a_token_refresh_releases_the_lock() {
        let dir = std::env::temp_dir().join(format!("typo-login-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (_, refresh) = resources::lock_auth_json(&dir, || false).unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(600));
            drop(refresh);
        });
        let stored = object! {type:"api_key", key:"new"};
        let saved = save_login(&dir, "openai", &Value::Null, &stored, false);
        holder.join().unwrap();
        saved.unwrap();
        assert_eq!(resources::auth_config(&dir).unwrap()["openai"], stored);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn model(provider: &str, id: &str) -> Value {
        object! {provider: provider, id: id}
    }

    #[test]
    fn claude_opens_the_choice_and_never_an_account_sign_in() {
        assert_eq!(account_alias("claude"), None);
        assert_eq!(crate::provider_names::named(" Claude "), Some("anthropic"));
    }

    #[test]
    fn changing_freepi_accounts_refreshes_all_freepi_routes_in_place() {
        for active in ["free-pi", "free-pi-defense", "free-pi-private"] {
            assert_eq!(refresh_target(active, "free-pi"), Some(active));
            assert_eq!(refresh_target(active, "openai"), None);
            assert_eq!(refresh_target("openai", active), None);
        }
        assert_eq!(refresh_target("anthropic", "anthropic"), Some("anthropic"));
        assert_eq!(refresh_target("free-pi-other", "free-pi"), None);
    }

    #[test]
    fn freepi_without_a_network_reads_like_other_failures() {
        // A real request to a port nothing listens on.
        let base = "http://127.0.0.1:9";
        let error = crate::freepi::api::fetch_me(base, "token").err().unwrap();
        let shown = freepi_words(error, base).to_string();
        assert_eq!(shown, "Could not reach FreePi (127.0.0.1:9). Check your connection, then try again.");
    }

    #[test]
    fn freepi_login_accepts_its_exact_persisted_account_record() {
        let stored = crate::freepi::credentials::account_record(
            "fixture-returned-token",
            "https://free-pi.example",
        );
        let mut doc = object! {"free-pi": stored.clone()};
        update_login_record(&mut doc, "free-pi", &Value::Null, &stored, true).unwrap();
        assert_eq!(doc["free-pi"], stored);

        for persisted in [
            crate::freepi::credentials::account_record(
                "different-token",
                "https://free-pi.example",
            ),
            crate::freepi::credentials::account_record(
                "fixture-returned-token",
                "https://other-free-pi.example",
            ),
        ] {
            let mut changed = object! {"free-pi": persisted.clone()};
            assert!(update_login_record(
                &mut changed,
                "free-pi",
                &Value::Null,
                &stored,
                true,
            )
            .is_err());
            assert_eq!(changed["free-pi"], persisted);
        }

        let extension_record = object! {type:"api_key", key:"concurrent"};
        let mut extension_changed = object! {"free-pi":extension_record.clone()};
        assert!(update_login_record(
            &mut extension_changed,
            "free-pi",
            &Value::Null,
            &stored,
            false,
        )
        .is_err());
        assert_eq!(extension_changed["free-pi"], extension_record);
    }

    #[test]
    fn other_login_conflicts_keep_the_original_record_guard() {
        let original = object! {type:"oauth", access:"previous"};
        let returned = object! {type:"oauth", access:"returned"};
        let mut changed = object! {anthropic:{type:"oauth", access:"concurrent"}};
        assert!(update_login_record(
            &mut changed,
            "anthropic",
            &original,
            &returned,
            false,
        )
        .is_err());
        assert_eq!(changed["anthropic"]["access"], "concurrent");
    }

    #[test]
    fn guest_shortcut_is_explicit_and_does_not_capture_freepi_login() {
        assert!(is_guest_login_request("guest"));
        assert!(is_guest_login_request(" GUEST "));
        assert!(!is_guest_login_request("free-pi"));
        assert!(!is_guest_login_request(""));
    }

    #[test]
    fn byo_provider_classification_is_exact_and_limited_to_supported_aliases() {
        let expected = [
            ("openai", "OpenAI"),
            ("anthropic", "Anthropic"),
            ("opencode-go", "OpenCode Go"),
            ("opencode", "OpenCode Zen"),
            ("openrouter", "OpenRouter"),
        ];
        for (id, label) in expected {
            assert_eq!(
                byo_provider(id).map(|(found, name, _)| (found, name)),
                Some((id, label))
            );
            assert_eq!(
                byo_provider(label).map(|(found, name, _)| (found, name)),
                Some((id, label))
            );
        }
        for unsupported in [
            "free-pi",
            "free-pi-defense",
            "github-copilot",
            "openai-codex",
            "unknown",
        ] {
            assert!(byo_provider(unsupported).is_none());
        }
    }

    #[test]
    fn logging_into_the_other_mode_preserves_explicit_models() {
        assert!(switch_after_login("free-pi", Some("anthropic"), false));
        assert!(switch_after_login("free-pi", None, false));
        assert!(!switch_after_login("free-pi", Some("free-pi"), false));
        assert!(!switch_after_login(
            "free-pi",
            Some("free-pi-defense"),
            false
        ));
        assert!(switch_after_login("anthropic", Some("free-pi"), false));
        assert!(!switch_after_login("anthropic", Some("free-pi"), true));
        // Signing into another personal account keeps a personal selection.
        assert!(!switch_after_login("anthropic", Some("openai"), false));
        assert!(switch_after_login("anthropic", None, false));
        // A model chosen with --model/--provider/--models is never overridden.
        assert!(!switch_after_login("free-pi", Some("anthropic"), true));
        assert!(switch_after_login("free-pi", None, true));
    }

    #[test]
    fn privacy_choice_follows_history_not_only_the_connection() {
        assert!(needs_privacy_choice("free-pi", Some("anthropic"), false));
        // A resumed conversation with no active model still holds history.
        assert!(needs_privacy_choice("free-pi", None, true));
        assert!(!needs_privacy_choice("free-pi", None, false));
        assert!(!needs_privacy_choice("anthropic", None, true));
    }

    #[test]
    fn login_model_prefers_the_default_then_any_freepi_model() {
        let default = crate::freepi::DEFAULT_MODEL_ID;
        let available = [
            model("anthropic", "claude-opus-4-8"),
            model("free-pi", "other/model"),
            model("free-pi", default),
        ];
        assert_eq!(
            login_model("free-pi", &available, None).unwrap()["id"],
            default
        );
        let refreshing = [
            model("anthropic", "claude-opus-4-8"),
            model("free-pi", "other/model"),
        ];
        assert_eq!(
            login_model("free-pi", &refreshing, None).unwrap()["id"],
            "other/model"
        );
        let none = [model("anthropic", "claude-opus-4-8")];
        assert!(login_model("free-pi", &none, None).is_err());
        // FreePi Defense has no built-in default; its first model is used.
        let defense = [
            model("anthropic", "claude-opus-4-8"),
            model("free-pi-defense", "d/1"),
        ];
        assert_eq!(
            login_model("free-pi-defense", &defense, None).unwrap()["id"],
            "d/1"
        );
        // An explicit --models scope limits the choice to models inside it.
        let scope = [model("free-pi", "other/model")];
        assert_eq!(
            login_model("free-pi", &available, Some(&scope)).unwrap()["id"],
            "other/model"
        );
        let anthropic_only = [model("anthropic", "claude-opus-4-8")];
        assert!(login_model("free-pi", &available, Some(&anthropic_only)).is_err());
        // Other providers still require their own default model.
        let openai = [model("openai", "gpt-4o")];
        assert!(login_model("openai", &openai, None).is_err());
    }
}
