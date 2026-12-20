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
        let clip = |text: &str| crate::session_picker::clipped_ellipsis(text, term.width.saturating_sub(1).max(1));
        push_row(&mut screen, &crate::canvas::bold_accent(&clip(title)));
        if !subtitle.is_empty() {
            push_row(&mut screen, &crate::canvas::muted(&clip(subtitle)));
        }
        push_row(&mut screen, "");
        // A block cursor marks where typing goes, so an empty field with a dim
        // placeholder no longer looks already filled in.
        let cursor = "\x1b[7m \x1b[27m";
        let input_display = if value.is_empty() && !placeholder.is_empty() {
            format!("{cursor}{}", crate::canvas::dim(&clipped(&format!("e.g. {placeholder}"), term.width.saturating_sub(5))))
        } else if secret {
            format!("{}{cursor}", "•".repeat(value.chars().count().min(term.width.saturating_sub(5))))
        } else {
            format!("{}{cursor}", clipped(&value, term.width.saturating_sub(5)))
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
        // Wizard steps before the last move on; only the last one saves.
        let last_step = title.contains("Step 5/5") || !title.contains("Step ");
        let verb = if last_step { "save" } else { "next" };
        let hint = if allow_blank {
            format!("Enter {verb} (or leave blank)   Esc cancel")
        } else {
            format!("Enter {verb}   Esc cancel")
        };
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(&clip(&hint))));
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
    resources::update_json(&dir, "auth.json", |doc| {
        if doc[provider].dump() != expected_record.dump() {
            return Err("Stored credentials changed during setup. Nothing was changed.".into());
        }
        if doc[provider]["type"] == "oauth" {
            return Err("This provider already has OAuth credentials. Nothing was changed.".into());
        }
        doc[provider] = object! {"type":"api_key", "key":key, "freepiByo":true};
        Ok(())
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
    resources::update_json_if(
        &dir,
        "auth.json",
        || resources::auth_config(&dir),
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
        if default_url.contains("example.com") {
            "API base URL of your server"
        } else {
            "API base URL (leave blank for the local default)"
        },
        default_url,
        false,
        // A blank answer only makes sense when the default is a real local server.
        !default_url.contains("example.com"),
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

/// Manage official external harnesses (Claude Code, OpenAI Codex, OpenCode,
/// Gemini CLI via API key, and custom ACP/CLI harnesses).
pub(super) fn manage_harnesses(agent: &mut Agent) -> Result<bool, Error> {
    let dir = resources::agent_dir()?;
    loop {
        let registry = crate::harness::HarnessRegistry::load(
            &agent.settings.shell.cwd,
            &dir,
            agent.prompt_resources.trusted,
        );
        let probes = registry.probe_all();
        let mut options: Vec<String> = probes
            .iter()
            .map(|p| {
                let badge = match p.auth {
                    crate::harness::HarnessAuthState::Ready => "✓ ready",
                    crate::harness::HarnessAuthState::LoginRequired => "⚠ login required",
                    crate::harness::HarnessAuthState::NotInstalled => "○ not installed",
                    crate::harness::HarnessAuthState::Unknown => "? unknown",
                };
                let ver = p
                    .version
                    .as_deref()
                    .map(|v| format!(" · {v}"))
                    .unwrap_or_default();
                let state = if p.enabled { "" } else { " · disabled" };
                format!("{} ({}) · {badge}{ver}{state}", p.display_name, p.id)
            })
            .collect();
        options.push("+ Add custom ACP / CLI harness (saves to harnesses.json)".to_owned());

        let Some(choice) = select_provider("Official Subscription Harnesses", &options, "")? else {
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
            "Disable harness"
        } else {
            "Enable harness"
        };
        let login_label = format!("Sign in via official CLI (`{}`)", spec.login_hint());
        let model_label = format!(
            "Set default model (current: {})",
            spec.default_model.as_deref().unwrap_or("harness default")
        );
        let perm_label = format!(
            "Toggle coding permission mode (current: {})",
            spec.permission_mode
        );
        let actions = [
            login_label.as_str(),
            toggle_label,
            model_label.as_str(),
            perm_label.as_str(),
            "Back",
        ];
        let title = format!(
            "{} ({}) — {} · {}",
            probe.display_name,
            probe.id,
            probe.auth.as_str(),
            probe.auth_detail
        );
        let Some(action) = crate::session_picker::select_dialog(&title, &actions)? else {
            continue;
        };
        if action == actions[0] {
            if !probe.installed {
                super::emit_notice(
                    agent.settings.fullscreen,
                    crate::canvas::warning(&format!(
                        "`{}` is not installed on PATH. {}",
                        spec.command, probe.auth_detail
                    )),
                );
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
        } else if action == actions[1] {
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
        } else if action == actions[2] {
            if let Some(m) = prompt_field(
                &format!("Default model for {} ({})", spec.display_name, spec.id),
                "Leave blank to use the harness's own default model",
                spec.default_model.as_deref().unwrap_or(""),
                false,
                true,
            )? {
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
        } else if action == actions[3] {
            let next_mode = if spec.permission_mode == "plan" {
                "acceptEdits"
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

fn add_custom_harness(dir: &std::path::Path, fullscreen: bool) -> Result<(), Error> {
    let Some(id) = prompt_field_validated(
        "Add Custom Harness — ID",
        "Short lowercase slug used in subagent(harness: \"<id>\")",
        "my-acp-agent",
        false,
        false,
        |s| crate::hot_reload::validate_slug(s).map(|_| ()),
    )?
    else {
        return Ok(());
    };
    let Some(command) = prompt_field(
        &format!("Add Custom Harness ({id}) — Command"),
        "Executable name on PATH or absolute path",
        "my-agent",
        false,
        false,
    )?
    else {
        return Ok(());
    };
    let Some(args_raw) = prompt_field(
        &format!("Add Custom Harness ({id}) — Arguments (optional)"),
        "Space-separated arguments (e.g. `acp --stdio`)",
        "acp --stdio",
        false,
        true,
    )?
    else {
        return Ok(());
    };
    let proto_choices = ["acp", "claude-stream-json", "codex-exec-json", "opencode-jsonl"];
    let Some(protocol) = crate::session_picker::select_dialog(
        &format!("Add Custom Harness ({id}) — Protocol"),
        &proto_choices,
    )?
    else {
        return Ok(());
    };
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
            "✓ Saved custom harness `{id}` ({protocol}) to ~/.typo/agent/harnesses.json."
        )),
    );
    Ok(())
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
        "harnesses" | "harness" | "subscriptions" | "subscription" => {
            return manage_harnesses(agent);
        }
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
        "External CLI harnesses (Claude Code, Codex, OpenCode, Gemini ACP, custom)".to_owned(),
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
        4 => manage_harnesses(agent),
        _ => Ok(false),
    }
}
