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
use std::{collections::BTreeMap, io::Write};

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
        let entry = methods.entry(id).or_insert((id, "API key"));
        if let Some(name) = provider["name"]
            .as_str()
            .or_else(|| registrations[id]["oauth"]["name"].as_str())
        {
            entry.0 = name;
        }
    }
    let mut choices: Vec<_> = methods
        .into_iter()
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
            let search = format!(
                "{} {} {} {}",
                provider.id,
                description,
                if provider.oauth { "oauth" } else { "" },
                if provider.api { "api_key" } else { "" }
            );
            (search, provider.id, description)
        })
        .collect()
}
fn field(title: &str, secret: bool) -> Result<Option<String>, Error> {
    read_field(title, secret, false)
}
fn read_field(title: &str, secret: bool, allow_blank: bool) -> Result<Option<String>, Error> {
    let mut term = Terminal::open(Mode::DialogInput)?;
    let mut value = String::new();
    loop {
        let visible = if secret {
            "•".repeat(value.chars().count().min(term.width.saturating_sub(2)))
        } else {
            value.clone()
        };
        let mut screen = crate::canvas::clear_screen_seq();
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::bold_accent(title)));
        screen.push_str("\r\n\r\n");
        screen.push_str(&crate::canvas::paint_line(&format!(
            "{} {visible}",
            crate::canvas::accent("›")
        )));
        screen.push_str("\r\n\r\n");
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
            "Enter submit   Esc cancel",
        )));
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => return Ok(None),
            Key::Enter if allow_blank || !value.trim().is_empty() => {
                return Ok(Some(value.trim().into()));
            }
            Key::Text(ch) if !ch.is_control() => value.push(ch),
            Key::Paste => value.extend(term.paste()?.chars().filter(|c| !c.is_control())),
            Key::Erase => {
                value.pop();
            }
            Key::Clear => value.clear(),
            _ => {}
        }
    }
}

fn credential(provider: &Provider) -> Result<Option<Value>, Error> {
    if provider.id == crate::llama::ID {
        let default =
            std::env::var("LLAMA_BASE_URL").unwrap_or_else(|_| crate::llama::DEFAULT_URL.into());
        let Some(entered) = read_field(&format!("llama.cpp server URL [{default}]"), false, true)?
        else {
            return Ok(None);
        };
        let url = crate::llama::normalize(if entered.is_empty() {
            &default
        } else {
            &entered
        })?;
        let Some(key) = read_field("API key (optional)", true, true)? else {
            return Ok(None);
        };
        let client = crate::llama::Client::new(&url, (!key.is_empty()).then(|| key.clone()))?;
        client.list(false)?;
        let mut record = object! {"type":"api_key",env:{LLAMA_BASE_URL:url.as_str()}};
        if !key.is_empty() {
            record["key"] = key.into()
        }
        return Ok(Some(record));
    }
    if provider.id == "amazon-bedrock" {
        let options = [
            "Bearer token",
            "AWS profile",
            "Existing AWS credential chain",
        ]
        .map(str::to_owned);
        match select_provider("Select Amazon Bedrock authentication method:", &options, "")? {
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
            "Select Google Vertex AI authentication method:",
            &options,
            "",
        )?
        else {
            return Ok(None);
        };
        if method != 0 {
            let Some(project) = field("Enter Google Cloud project ID", false)? else {
                return Ok(None);
            };
            let Some(location) = field("Enter Google Cloud location", false)? else {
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
    let Some(key) = field(&format!("Enter {}", provider.key_name), true)? else {
        return Ok(None);
    };
    let mut stored = object! {"type":"api_key",key:key};
    if matches!(
        provider.id.as_str(),
        "cloudflare-ai-gateway" | "cloudflare-workers-ai"
    ) {
        let Some(account) = field("Enter Cloudflare account ID", false)? else {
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

fn refresh_current(agent: &mut Agent, provider: &str) -> Result<(), Error> {
    if agent
        .connection
        .as_ref()
        .is_some_and(|c| c.provider == provider)
    {
        let old = agent.connection.take().unwrap();
        let mut next = Connection::load(
            provider,
            &old.model,
            old.fallback_template.as_deref(),
            &agent.prompt_resources.providers,
        )?;
        next.thinking = old.thinking;
        agent.connection = Some(next);
    }
    Ok(())
}

/// Run the FreePi sign-in in a dialog shown on the terminal's normal screen
/// with mouse reporting off, so the printed URL and code can be selected and
/// copied. Input stays raw: Esc or Ctrl+C (also kitty-encoded, and on
/// Windows) cancels the consent prompt and the wait for approval as keys,
/// never as a signal that could end Typo.
fn freepi_login(dir: &std::path::Path, device_login: bool) -> Result<String, Error> {
    let mut term = Terminal::open(Mode::DialogInput)?;
    term.on_main_screen(|term| {
        if !crate::freepi::credentials::has_current_consent_receipt(dir) {
            if !freepi_consent(term)? {
                return Err("FreePi consent declined.".into());
            }
            crate::freepi::credentials::save_consent_receipt(
                dir,
                crate::freepi::CONSENT_VERSION,
            )?;
        }
        crate::freepi::auth::run_login(dir, device_login, || {
            matches!(
                term.poll_key(),
                Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
            )
        })
    })?
}

/// The FreePi consent prompt, read as raw keys: `y` or `yes` and Enter accepts.
fn freepi_consent(term: &mut Terminal) -> Result<bool, Error> {
    write!(term.output, "\r\n{}\r\n", crate::freepi::auth::CONSENT_TEXT.replace('\n', "\r\n"))?;
    let mut answer = String::new();
    loop {
        write!(term.output, "\r\x1b[2KAccept? [y/N] {answer}")?;
        term.output.flush()?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => answer.clear(),
            Key::Enter => {}
            Key::Text(ch) if !ch.is_control() => {
                answer.push(ch);
                continue;
            }
            Key::Erase => {
                answer.pop();
                continue;
            }
            _ => continue,
        }
        write!(term.output, "\r\n")?;
        return Ok(crate::freepi::auth::parse_consent_answer(&answer));
    }
}

/// Logging into the other mode should make it usable immediately. An
/// explicit CLI selection always stays, as does a model in the same mode.
fn switch_after_login(provider: &str, current: Option<&str>, explicit: bool) -> bool {
    current.is_none_or(|current| {
        !explicit && crate::freepi::is_freepi_provider(provider) != crate::freepi::is_freepi_provider(current)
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
) -> Result<(), Error> {
    let mut choices = providers(&agent.prompt_resources.providers)?;
    let reference = reference.trim();
    let exact = choices.iter().position(|p| {
        p.id.eq_ignore_ascii_case(reference) || p.name.eq_ignore_ascii_case(reference)
    });
    let direct = exact.is_some();
    if let Some(index) = exact {
        choices = vec![choices.remove(index)];
    }
    let oauth = choices.iter().any(|p| p.oauth);
    let api = choices.iter().any(|p| p.api);
    let use_oauth = if oauth && api {
        let label = if direct
            && !agent
                .prompt_resources
                .providers
                .has_extension_oauth(&choices[0].id)
        {
            match choices[0].id.as_str() {
                "openai" => "Sign in with ChatGPT",
                "xai" => "Sign in with SuperGrok or X Premium",
                "meta" => "Sign in with Meta",
                _ => "Sign in with an account",
            }
        } else {
            "Sign in with an account"
        };
        let options = [label.into(), "Sign in with an API key".into()];
        let Some(index) = select_provider("Select authentication method:", &options, "")? else {
            return Ok(());
        };
        index == 0
    } else {
        oauth
    };
    choices.retain(|p| if use_oauth { p.oauth } else { p.api });
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    let mut labels: Vec<_> = choices
        .iter()
        .map(|p| {
            let status = if auth[&p.id].is_object() {
                " · stored credential"
            } else {
                ""
            };
            let name = if use_oauth
                && p.id == "meta"
                && !agent.prompt_resources.providers.has_extension_oauth("meta")
            {
                "Meta (Muse subscription)"
            } else {
                &p.name
            };
            format!("{name} ({}){status}", p.id)
        })
        .collect();
    let allow_custom = !direct && !use_oauth;
    if allow_custom {
        labels.push("+ Add custom provider (OpenAI / Anthropic compatible)...".to_owned());
    }
    let (provider, stored) = loop {
        let p = if direct {
            &choices[0]
        } else {
            let Some(index) = select_provider("Select provider to log in:", &labels, reference)?
            else {
                return Ok(());
            };
            if allow_custom && index == choices.len() {
                super::provider_setup::add_custom_provider(agent, sink)?;
                return Ok(());
            }
            &choices[index]
        };
        let stored = if use_oauth {
            let registry = &agent.prompt_resources.providers;
            if registry.has_extension_oauth(&p.id) {
                registry
                    .host
                    .upgrade()
                    .ok_or("OAuth extension host exited")?
                    .oauth_login(&p.id, |update| {
                        if let Some(message) = update["notice"].as_str() {
                            println!("{}", printable(message));
                        }
                        Ok(())
                    })?
            } else if p.id == "free-pi" {
                let token = freepi_login(&dir, args.device_login)?;
                Some(object! {"type": "api_key", "key": token})
            } else if p.id == "anthropic" {
                crate::anthropic_oauth::login()?
            } else if p.id == "openrouter" {
                crate::openrouter_oauth::login()?
            } else if p.id == "openai" {
                crate::chatgpt_oauth::login()?
            } else if p.id == "github-copilot" {
                match read_field(
                    "GitHub Enterprise URL/domain (blank for github.com)",
                    false,
                    true,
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
            }
        } else {
            credential(p)?
        };
        if let Some(stored) = stored {
            break (p, stored);
        }
        if direct {
            return Ok(());
        }
    };
    resources::update_json(&dir, "auth.json", |doc| {
        doc[&provider.id] = stored;
        Ok(())
    })?;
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
                let switched = if needs_privacy_choice(&provider.id, current.as_deref(), has_history) {
                    super::confirm_and_switch_to_freepi(
                        agent,
                        args,
                        fullscreen,
                        model,
                        sink,
                    )?
                } else {
                    for event in agent.switch_model(model, None, "set")? {
                        agent.session_event(event, sink)?;
                    }
                    true
                };
                if switched {
                    let settings = resources::update_global_settings(|s| {
                        s["defaultProvider"] = provider.id.as_str().into();
                        s["defaultModel"] = id.as_str().into();
                        Ok(())
                    })?;
                    agent
                        .extension_commands()
                        .settings_changed(settings, &[&["defaultProvider"], &["defaultModel"]])?;
                    selected = Some(id);
                }
            }
            Err(reason) => guidance = Some(reason),
        }
    }
    if agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider))
        && crate::freepi::is_freepi_provider(&provider.id)
        && (current.as_deref().is_some_and(crate::freepi::is_freepi_provider)
            || current.is_none() && !agent.has_conversation_turns())
    {
        // A confirmed switch with existing history already refreshed the account.
        crate::freepi::refresh_session_async(args.offline);
    }
    let selection = selected
        .map(|id| format!(" Selected {id}."))
        .unwrap_or_default();
    let success = if use_oauth {
        "Logged in to"
    } else {
        "Saved API key for"
    };
    let notice = if crate::freepi::is_freepi_provider(&provider.id) {
        crate::canvas::success(&format!(
            "✓ Connected — {success} {}.{selection} Credentials saved to {}",
            provider.name,
            dir.join("auth.json").display()
        ))
    } else {
        format!(
            "{success} {}.{selection} Credentials saved to {}",
            provider.name,
            dir.join("auth.json").display()
        )
    };
    super::emit_notice(agent.settings.fullscreen, notice);
    if let Some(reason) = guidance {
        super::emit_notice(
            agent.settings.fullscreen,
            format!(
                "{success} {}, but {reason}. Use /model to select a {}model.",
                provider.name,
                if crate::freepi::is_freepi_provider(&provider.id) {
                    "FreePi "
                } else {
                    ""
                }
            ),
        );
    }
    Ok(())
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
            "No stored credentials to remove. /logout only removes credentials saved by /login; environment variables and models.json config are unchanged.",
        );
        return Ok(());
    }
    let labels = stored
        .iter()
        .map(|(id, name, _)| format!("{name} ({id}) · stored credential"))
        .collect::<Vec<_>>();
    let Some(index) = select_provider("Select provider to log out:", &labels, "")? else {
        return Ok(());
    };
    let (id, name, oauth) = stored[index];
    if crate::freepi::is_freepi_provider(id) {
        let msg = crate::freepi::auth::run_logout(&dir)?;
        refresh_current(agent, id)?;
        super::emit_notice(agent.settings.fullscreen, msg);
        return Ok(());
    }
    resources::update_json(&dir, "auth.json", |doc| {
        doc.remove(id);
        Ok(())
    })?;
    refresh_current(agent, id)?;
    if oauth {
        super::emit_notice(
            agent.settings.fullscreen,
            format!("Logged out of {}", printable(name)),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            format!(
                "Removed stored API key for {}. Environment variables and models.json config are unchanged.",
                printable(name)
            ),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: &str, id: &str) -> Value {
        object! {provider: provider, id: id}
    }

    #[test]
    fn logging_into_the_other_mode_preserves_explicit_models() {
        assert!(switch_after_login("free-pi", Some("anthropic"), false));
        assert!(switch_after_login("free-pi", None, false));
        assert!(!switch_after_login("free-pi", Some("free-pi"), false));
        assert!(!switch_after_login("free-pi", Some("free-pi-defense"), false));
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
        assert_eq!(login_model("free-pi", &available, None).unwrap()["id"], default);
        let refreshing = [model("anthropic", "claude-opus-4-8"), model("free-pi", "other/model")];
        assert_eq!(
            login_model("free-pi", &refreshing, None).unwrap()["id"],
            "other/model"
        );
        let none = [model("anthropic", "claude-opus-4-8")];
        assert!(login_model("free-pi", &none, None).is_err());
        // FreePi Defense has no built-in default; its first model is used.
        let defense = [model("anthropic", "claude-opus-4-8"), model("free-pi-defense", "d/1")];
        assert_eq!(login_model("free-pi-defense", &defense, None).unwrap()["id"], "d/1");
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
