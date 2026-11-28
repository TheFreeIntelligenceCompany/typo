//! Guided interactive setup for adding providers, API keys, and custom models.
use super::{Agent, Args, Error, Events};
use crate::{
    catalog,
    connection::Connection,
    provider_names::PROVIDERS,
    resources,
    session_picker::{clipped, select_provider},
    terminal::{Key, Mode, Terminal},
};
use json::{JsonValue as Value, object};
use std::io::Write;

const POPULAR_PROVIDERS: &[&str] = &[
    "anthropic",
    "openai",
    "openrouter",
    "google",
    "xai",
    "mistral",
    "groq",
    "deepseek",
    "fireworks",
    "together",
    "openai-codex",
    "github-copilot",
];

fn prompt_field(
    title: &str,
    subtitle: &str,
    placeholder: &str,
    secret: bool,
    allow_blank: bool,
) -> Result<Option<String>, Error> {
    prompt_field_validated(title, subtitle, placeholder, secret, allow_blank, |_| Ok(()))
}

fn prompt_field_validated(
    title: &str,
    subtitle: &str,
    placeholder: &str,
    secret: bool,
    allow_blank: bool,
    validate: impl Fn(&str) -> Result<(), String>,
) -> Result<Option<String>, Error> {
    let mut term = Terminal::open(Mode::DialogInput)?;
    let mut value = String::new();
    let mut error_note: Option<String> = None;
    loop {
        let mut screen = crate::canvas::clear_screen_seq();
        let push_row = |buf: &mut String, row: &str| {
            buf.push_str(&crate::canvas::paint_line(row));
            buf.push_str("\r\n");
        };
        push_row(&mut screen, &crate::canvas::bold_accent(&clipped(title, term.width)));
        if !subtitle.is_empty() {
            push_row(&mut screen, &crate::canvas::muted(&clipped(subtitle, term.width)));
        }
        push_row(&mut screen, "");
        let input_display = if value.is_empty() && !placeholder.is_empty() {
            crate::canvas::dim(&clipped(placeholder, term.width.saturating_sub(4)))
        } else if secret {
            "•".repeat(value.chars().count().min(term.width.saturating_sub(4)))
        } else {
            clipped(&value, term.width.saturating_sub(4))
        };
        push_row(
            &mut screen,
            &format!("{} {input_display}", crate::canvas::accent("›")),
        );
        if let Some(note) = &error_note {
            push_row(&mut screen, "");
            push_row(&mut screen, &crate::canvas::error(&clipped(note, term.width)));
        }
        push_row(&mut screen, "");
        let hint = if allow_blank {
            "Enter save (or skip if blank)   Esc cancel"
        } else {
            "Enter save   Esc cancel"
        };
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(&clipped(
            hint,
            term.width,
        ))));
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => return Ok(None),
            Key::Enter => {
                let trimmed = value.trim();
                if allow_blank || !trimmed.is_empty() {
                    match validate(trimmed) {
                        Ok(()) => return Ok(Some(trimmed.to_owned())),
                        Err(msg) => {
                            error_note = Some(msg);
                        }
                    }
                } else {
                    error_note = Some("Please enter a value, or press Esc to cancel.".into());
                }
            }
            Key::Text(ch) if !ch.is_control() => {
                value.push(ch);
                error_note = None;
            }
            Key::Paste => {
                value.extend(term.paste()?.chars().filter(|c| !c.is_control()));
                error_note = None;
            }
            Key::Erase => {
                value.pop();
                error_note = None;
            }
            Key::Clear => {
                value.clear();
                error_note = None;
            }
            _ => {}
        }
    }
}

fn provider_sort_key(id: &str, name: &str) -> (usize, String) {
    let rank = POPULAR_PROVIDERS
        .iter()
        .position(|&popular| popular == id)
        .unwrap_or(POPULAR_PROVIDERS.len());
    (rank, name.to_lowercase())
}

fn activate_model(
    agent: &mut Agent,
    provider: &str,
    model_id: &str,
    sink: &Events,
) -> Result<bool, Error> {
    let available = catalog::available(&agent.prompt_resources.providers)?;
    let chosen = available
        .iter()
        .find(|m| m["provider"] == provider && m["id"] == model_id)
        .or_else(|| {
            catalog::default_model(provider).and_then(|def| {
                available
                    .iter()
                    .find(|m| m["provider"] == provider && m["id"] == def)
            })
        })
        .or_else(|| available.iter().find(|m| m["provider"] == provider));
    let Some(model) = chosen else {
        return Ok(false);
    };
    for event in agent.switch_model(model, None, "set")? {
        agent.session_event(event, sink)?;
    }
    let id = model["id"].as_str().unwrap_or(model_id);
    let settings = resources::update_global_settings(|s| {
        s["defaultProvider"] = provider.into();
        s["defaultModel"] = id.into();
        Ok(())
    })?;
    agent
        .extension_commands()
        .settings_changed(settings, &[&["defaultProvider"], &["defaultModel"]])?;
    agent.update_footer_providers()?;
    Ok(true)
}

fn refresh_current_provider(agent: &mut Agent, provider: &str) -> Result<(), Error> {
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

/// Direct API-key setup for any built-in or configured provider.
pub(super) fn add_api_key(agent: &mut Agent, args: &Args, sink: &Events) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    let (config, _) = agent.prompt_resources.providers.config(&dir)?;
    let mut entries: Vec<(String, String, String)> = PROVIDERS
        .iter()
        .map(|&(id, name, key)| (id.to_owned(), name.to_owned(), key.to_owned()))
        .collect();
    for (id, provider) in config["providers"].entries() {
        if !entries.iter().any(|(existing, _, _)| existing == id) {
            let name = provider["name"].as_str().unwrap_or(id).to_owned();
            entries.push((id.to_owned(), name, "API key".to_owned()));
        }
    }
    entries.sort_by_key(|(id, name, _)| provider_sort_key(id, name));
    let labels: Vec<String> = entries
        .iter()
        .map(|(id, name, _)| {
            let status = if auth[id.as_str()].is_object() {
                " · ✓ saved key"
            } else {
                ""
            };
            format!("{name} ({id}){status}")
        })
        .collect();
    let Some(index) = select_provider("Add API key — select provider:", &labels, "")? else {
        return Ok(false);
    };
    let (id, name, key_name) = &entries[index];
    let Some(key) = prompt_field(
        &format!("{name} — Enter {key_name}"),
        &format!("Saved securely to {}", dir.join("auth.json").display()),
        "sk-...",
        true,
        false,
    )?
    else {
        return Ok(false);
    };
    resources::update_json(&dir, "auth.json", |doc| {
        doc[id.as_str()] = object! {"type": "api_key", key: key.as_str()};
        Ok(())
    })?;
    crate::radius_catalog::refresh_background(
        &agent.prompt_resources.providers,
        Some(id),
        args.offline,
    );
    refresh_current_provider(agent, id)?;
    let default_id = catalog::default_model(id).unwrap_or("");
    let switched = activate_model(agent, id, default_id, sink)?;
    if switched && let Some(conn) = &agent.connection {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::success(&format!(
                "✓ Saved API key for {name} and selected {}/{}.",
                conn.provider, conn.model
            )),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::success(&format!(
                "✓ Saved API key for {name}. Run /model or /provider model to select a model."
            )),
        );
    }
    Ok(true)
}

/// Guided wizard to add a custom OpenAI/Anthropic-compatible provider + model.
pub(super) fn add_custom_provider(agent: &mut Agent, sink: &Events) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    let sanitize_id = |raw: &str| {
        raw.trim()
            .to_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_', "-")
            .trim_matches('-')
            .to_owned()
    };
    let Some(raw_id) = prompt_field_validated(
        "Custom provider — Step 1/5: Provider ID",
        "Short identifier used in --provider and /model (e.g. ollama, lmstudio, deepseek, my-proxy)",
        "ollama",
        false,
        false,
        |input| {
            let id = sanitize_id(input);
            if id.chars().any(|c| c.is_ascii_alphanumeric()) {
                Ok(())
            } else {
                Err("Provider ID must contain at least one letter or digit.".into())
            }
        },
    )?
    else {
        return Ok(false);
    };
    let provider_id = sanitize_id(&raw_id);
    let default_url = if provider_id.contains("ollama") {
        "http://localhost:11434/v1"
    } else if provider_id.contains("lmstudio") {
        "http://localhost:1234/v1"
    } else {
        "https://api.example.com/v1"
    };
    let Some(entered_url) = prompt_field_validated(
        &format!("Custom provider ({provider_id}) — Step 2/5: Base URL"),
        "API base URL (leave blank to use placeholder)",
        default_url,
        false,
        true,
        |input| {
            if input.is_empty()
                || input.starts_with("http://")
                || input.starts_with("https://")
            {
                Ok(())
            } else {
                Err("Base URL must start with http:// or https://".into())
            }
        },
    )?
    else {
        return Ok(false);
    };
    let base_url = if entered_url.is_empty() {
        default_url.to_owned()
    } else {
        entered_url
    };
    let api_choices = [
        "openai-completions  — OpenAI Chat Completions (Ollama, vLLM, LM Studio, DeepSeek, Groq)".to_owned(),
        "openai-responses    — OpenAI Responses API".to_owned(),
        "anthropic-messages  — Anthropic Messages API".to_owned(),
    ];
    let Some(api_index) = select_provider(
        &format!("Custom provider ({provider_id}) — Step 3/5: API Protocol"),
        &api_choices,
        "",
    )?
    else {
        return Ok(false);
    };
    let api = match api_index {
        1 => "openai-responses",
        2 => "anthropic-messages",
        _ => "openai-completions",
    };
    let Some(api_key) = prompt_field(
        &format!("Custom provider ({provider_id}) — Step 4/5: API key (optional)"),
        "Paste an API key, or press Enter to leave blank for local servers (Ollama/vLLM)",
        "(optional — press Enter for local server)",
        true,
        true,
    )?
    else {
        return Ok(false);
    };
    let Some(model_id) = prompt_field(
        &format!("Custom provider ({provider_id}) — Step 5/5: Model ID"),
        "Exact model identifier expected by the endpoint (e.g. qwen3:32b, llama-3.3-70b, gpt-4o)",
        "qwen3:32b",
        false,
        false,
    )?
    else {
        return Ok(false);
    };

    if !api_key.is_empty() {
        resources::update_json(&dir, "auth.json", |doc| {
            doc[provider_id.as_str()] = object! {"type": "api_key", key: api_key.as_str()};
            Ok(())
        })?;
    }
    resources::update_json(&dir, "models.json", |doc| {
        if !doc["providers"].is_object() {
            doc["providers"] = Value::new_object();
        }
        let mut entry = if doc["providers"][provider_id.as_str()].is_object() {
            doc["providers"][provider_id.as_str()].clone()
        } else {
            Value::new_object()
        };
        entry["baseUrl"] = base_url.as_str().into();
        entry["api"] = api.into();
        if api_key.is_empty() && !entry["apiKey"].is_string() {
            entry["apiKey"] = "local".into();
        }
        if !entry["models"].is_array() {
            entry["models"] = Value::new_array();
        }
        let exists = entry["models"]
            .members()
            .any(|m| m["id"].as_str() == Some(model_id.as_str()));
        if !exists {
            entry["models"].push(object! {
                id: model_id.as_str(),
                name: model_id.as_str(),
                contextWindow: 128000,
                maxTokens: 16384
            })?;
        }
        doc["providers"][provider_id.as_str()] = entry;
        Ok(())
    })?;
    // Validate the written models.json immediately so any schema issue surfaces now.
    let _ = crate::model_config::load(&dir.join("models.json"))?;
    let switched = activate_model(agent, &provider_id, &model_id, sink)?;
    if switched {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::success(&format!(
                "✓ Added custom provider \"{provider_id}\" ({base_url}) and switched to {provider_id}/{model_id}."
            )),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::success(&format!(
                "✓ Saved custom provider \"{provider_id}\" in {}.",
                dir.join("models.json").display()
            )),
        );
    }
    Ok(true)
}

/// Add a new model ID to an existing built-in or custom provider in models.json.
pub(super) fn add_model(agent: &mut Agent, sink: &Events) -> Result<bool, Error> {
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
                provider["name"].as_str().unwrap_or(id).to_owned(),
            ));
        }
    }
    entries.sort_by_key(|(id, name)| {
        let active_rank = usize::from(active_provider != Some(id.as_str()));
        (active_rank, provider_sort_key(id, name))
    });
    let labels: Vec<String> = entries
        .iter()
        .map(|(id, name)| {
            let tag = if active_provider == Some(id.as_str()) {
                " · active"
            } else {
                ""
            };
            format!("{name} ({id}){tag}")
        })
        .collect();
    let Some(index) = select_provider("Add model — select provider:", &labels, "")? else {
        return Ok(false);
    };
    let (provider_id, provider_name) = &entries[index];
    let Some(model_id) = prompt_field(
        &format!("Add model to {provider_name} ({provider_id}) — Model ID"),
        "Exact model identifier sent to the API (e.g. claude-sonnet-5, gpt-5.5, qwen3:32b)",
        "model-id",
        false,
        false,
    )?
    else {
        return Ok(false);
    };
    let Some(display_name) = prompt_field(
        &format!("Add model ({model_id}) — Display name (optional)"),
        "Press Enter to reuse the Model ID",
        &model_id,
        false,
        true,
    )?
    else {
        return Ok(false);
    };
    let display_name = if display_name.is_empty() {
        model_id.clone()
    } else {
        display_name
    };
    let Some(ctx_str) = prompt_field_validated(
        &format!("Add model ({model_id}) — Context window tokens (optional)"),
        "Press Enter for default 200000",
        "200000",
        false,
        true,
        |input| {
            if input.is_empty() {
                return Ok(());
            }
            match input.replace([',', '_'], "").parse::<u64>() {
                Ok(n) if n > 0 => Ok(()),
                _ => Err("Context window must be a positive integer (e.g. 200000).".into()),
            }
        },
    )?
    else {
        return Ok(false);
    };
    let context_window: u64 = if ctx_str.is_empty() {
        200_000
    } else {
        ctx_str.replace([',', '_'], "").parse::<u64>().unwrap_or(200_000)
    };

    resources::update_json(&dir, "models.json", |doc| {
        if !doc["providers"].is_object() {
            doc["providers"] = Value::new_object();
        }
        let mut entry = if doc["providers"][provider_id.as_str()].is_object() {
            doc["providers"][provider_id.as_str()].clone()
        } else {
            Value::new_object()
        };
        if !entry["models"].is_array() {
            entry["models"] = Value::new_array();
        }
        let exists = entry["models"]
            .members()
            .any(|m| m["id"].as_str() == Some(model_id.as_str()));
        if !exists {
            entry["models"].push(object! {
                id: model_id.as_str(),
                name: display_name.as_str(),
                contextWindow: context_window,
                maxTokens: 16384
            })?;
        }
        doc["providers"][provider_id.as_str()] = entry;
        Ok(())
    })?;
    let _ = crate::model_config::load(&dir.join("models.json"))?;
    let switched = activate_model(agent, provider_id, &model_id, sink)?;
    if switched {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::success(&format!(
                "✓ Added model \"{model_id}\" to {provider_name} and selected {provider_id}/{model_id}."
            )),
        );
    } else {
        super::emit_notice(
            agent.settings.fullscreen,
            crate::canvas::warning(&format!(
                "✓ Added model \"{model_id}\" to {provider_name}. Add an API key with /provider key to use it."
            )),
        );
    }
    Ok(true)
}

/// Interactive `/provider` and `/setup` hub.
pub(super) fn run(
    agent: &mut Agent,
    args: &Args,
    arg: &str,
    sink: &Events,
) -> Result<bool, Error> {
    let sub = arg.trim().to_ascii_lowercase();
    match sub.as_str() {
        "key" | "api" | "apikey" | "api-key" => return add_api_key(agent, args, sink),
        "custom" | "add" | "new" => return add_custom_provider(agent, sink),
        "model" | "add-model" => return add_model(agent, sink),
        "oauth" | "login" | "account" => {
            super::auth::login(agent, args, "", sink)?;
            agent.update_footer_providers()?;
            return Ok(true);
        }
        "" => {}
        other => {
            // Allow `/provider anthropic` as a direct shortcut to `/login anthropic`.
            super::auth::login(agent, args, other, sink)?;
            agent.update_footer_providers()?;
            return Ok(true);
        }
    }
    let options = [
        "Add API key (Anthropic, OpenAI, OpenRouter, Gemini, xAI, Mistral, ...)".to_owned(),
        "Sign in with account / OAuth (ChatGPT, Claude, OpenRouter, Copilot, ...)".to_owned(),
        "Add custom provider (Ollama, LM Studio, vLLM, OpenAI/Anthropic compatible)".to_owned(),
        "Add a model to an existing provider".to_owned(),
    ];
    let Some(choice) = select_provider("Provider & Model Setup", &options, "")? else {
        return Ok(false);
    };
    match choice {
        0 => add_api_key(agent, args, sink),
        1 => {
            super::auth::login(agent, args, "", sink)?;
            agent.update_footer_providers()?;
            Ok(true)
        }
        2 => add_custom_provider(agent, sink),
        3 => add_model(agent, sink),
        _ => Ok(false),
    }
}
