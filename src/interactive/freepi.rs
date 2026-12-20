//! Interactive actions that require a real, local FreePi session.
use super::{Agent, Args, Error, Events, emit_notice, strip_ansi_and_controls};
use crate::freepi::{checkpoints, shield, spending};
use crate::freepi::{
    room_policy::{self, RoomTrust},
    rooms::{self, CommandOrigin, Notice},
};
use crate::permissions::PermissionMode;
use crate::session_picker::{select_dialog, select_dialog_with_message};

fn origin(agent: &Agent) -> CommandOrigin {
    if agent.interactive_prompt_available {
        CommandOrigin::Interactive
    } else {
        CommandOrigin::NonInteractive
    }
}

pub(crate) fn byo_enabled() -> bool {
    std::env::var("FREEPI_BYO").is_ok_and(|value| value.trim() == "1")
}

pub(super) fn room_command(
    agent: &Agent,
    name: &str,
    arg: &str,
    offline: bool,
    fullscreen: bool,
) -> Result<(), Error> {
    if !agent.interactive_prompt_available {
        return Err("Use a local interactive terminal to manage this session.".into());
    }
    let starting = arg.trim().is_empty();
    let jwt = if starting {
        if !active(agent) || crate::resources::offline(offline) {
            return Err("Connect to FreePi to share a session.".into());
        }
        if !agent.prompt_resources.trusted
            || agent
                .session
                .as_ref()
                .is_none_or(|s| s.path.as_os_str().is_empty())
        {
            return Err("Use a saved session in a trusted project to share it.".into());
        }
        let token = crate::freepi::tools::active_jwt()?;
        let (title, detail) = if name == "/hive" {
            (
                "Start a Hive room?",
                "Guests can see new prompts, replies and tool activity. You decide who can suggest prompts. Use /hive end to stop sharing.",
            )
        } else {
            (
                "Link this session to Telegram?",
                "Telegram can receive replies and tool status, and send prompt requests. Use /remote off to disconnect.",
            )
        };
        if !confirm_room(title, detail, "Connect")? {
            return Ok(());
        }
        token
    } else {
        String::new()
    };
    let title = agent
        .settings
        .shell
        .cwd
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("Typo");
    let notices = rooms::command(
        name,
        arg,
        origin(agent),
        &crate::freepi::base_url(),
        &jwt,
        id(agent)?,
        &strip_ansi_and_controls(title, false),
    )
    .map_err(|error| error.to_string())?;
    for notice in notices {
        if let Notice::Info(message) = notice {
            emit_notice(fullscreen, strip_ansi_and_controls(&message, false));
        }
    }
    Ok(())
}

fn confirm_room(title: &str, detail: &str, accept: &str) -> Result<bool, Error> {
    Ok(
        select_dialog_with_message(title, Some(detail), &["Cancel", accept], None, false)?
            .as_deref()
            == Some(accept),
    )
}

/// Only the idle, local editor can accept inbound text. Chat and tool output
/// are display-only. Persist provenance before acknowledging a proposal.
pub(super) fn room_activity(
    agent: &mut Agent,
    editor: &mut crate::editor::Editor,
    idle: bool,
) -> Result<(), Error> {
    if !active(agent) || !agent.interactive_prompt_available || !agent.prompt_resources.trusted {
        rooms::stop();
        editor.room_notices.clear();
        return Ok(());
    }
    let session_id = id(agent)?.to_owned();
    for notice in std::mem::take(&mut editor.room_notices) {
        let message = match notice {
            Notice::StopTurn => continue,
            Notice::Info(text) | Notice::Warning(text) => text,
            Notice::Chat { handle, text } => format!("Hive · {handle}: {text}"),
            Notice::Linked(true) => {
                "Telegram connected. Use /remote off to disconnect.".to_string()
            }
            Notice::Linked(false) => "Waiting for a Telegram link.".to_string(),
            Notice::Members(members) => {
                let handles: Vec<_> = members.into_iter().map(|(_, handle)| handle).collect();
                format!(
                    "Hive guests: {}",
                    if handles.is_empty() {
                        "none".into()
                    } else {
                        handles.join(", ")
                    }
                )
            }
            Notice::ControlRequest {
                id,
                revision,
                handle,
                ..
            } => {
                let detail = format!(
                    "{} wants to suggest prompts. You can take control back with /hive take.",
                    strip_ansi_and_controls(&handle, false)
                );
                let grant = editor.room_prompt.is_none()
                    && rooms::bound_to(&session_id)
                    && confirm_room("Allow Hive control?", &detail, "Allow")?;
                if let Err(error) = rooms::decide_control(&id, revision, grant, origin(agent)) {
                    editor.show_status(&error.to_string());
                }
                continue;
            }
            Notice::PromptProposal { id, text, revision } => {
                let (source, trust) = match revision {
                    Some(_) => ("Hive", RoomTrust::Hive),
                    None => ("Telegram", RoomTrust::Remote),
                };
                let approve = idle
                    && editor.room_prompt.is_none()
                    && rooms::bound_to(&session_id)
                    && confirm_room(
                        &format!("Send this prompt from {source}?"),
                        &strip_ansi_and_controls(&text, true),
                        "Send",
                    )?;
                if !approve {
                    let _ = rooms::deny_prompt(&id, &session_id, origin(agent));
                    continue;
                }
                let session = agent.session.as_mut().ok_or("Session ended.")?;
                if let Err(error) = room_policy::mark_tainted(session, trust) {
                    let _ = rooms::deny_prompt(&id, &session_id, origin(agent));
                    return Err(error);
                }
                let prompt = rooms::accept_prompt(&id, &session_id, true, origin(agent))
                    .map_err(|e| e.to_string())?;
                if prompt != text || prompt.trim_start().starts_with(['/', '!', '@']) {
                    rooms::busy(true);
                    return Err("The shared prompt changed. Request a new prompt.".into());
                }
                editor.room_prompt = Some(prompt);
                continue;
            }
        };
        editor.show_status(&strip_ansi_and_controls(&message, false));
    }
    Ok(())
}

pub(super) fn active(agent: &Agent) -> bool {
    agent
        .connection
        .as_ref()
        .is_some_and(|connection| crate::freepi::is_freepi_provider(&connection.provider))
}

pub(super) fn id(agent: &Agent) -> Result<&str, Error> {
    agent
        .session
        .as_ref()
        .and_then(|s| s.header["id"].as_str())
        .ok_or_else(|| "Missing session ID.".into())
}

pub(super) fn shield_command(arg: &str) -> Result<String, Error> {
    let next = match arg.trim() {
        "" | "toggle" => !shield::enabled(),
        "enable" | "on" => true,
        "disable" | "off" => false,
        "status" => {
            let (on, count) = shield::status();
            return Ok(format!(
                "Secret Shield is {} · {count} local placeholders.",
                if on { "on" } else { "off" }
            ));
        }
        "reset" | "clear" => {
            shield::clear_all();
            return Ok("Cleared local Secret Shield placeholders.".into());
        }
        _ => return Err("Usage: /secret-shield [on|off|status|clear]".into()),
    };
    crate::resources::update_global_settings(|config| {
        config["freepiSecretShield"] = next.into();
        Ok(())
    })?;
    shield::set_enabled(next);
    crate::freepi::bump_ui_revision();
    Ok(if next {
        "Secret Shield is on. Typo masks recognized secrets before sending messages to FreePi."
    } else {
        "Secret Shield is off for new messages."
    }
    .into())
}

fn checkpoint_session(agent: &Agent) -> Result<&str, Error> {
    if !agent.prompt_resources.trusted || agent.permissions.mode == PermissionMode::ReadOnly {
        return Err("Checkpoints need a trusted project with write access.".into());
    }
    if !agent.settings.shell.cwd.join(".git").exists() {
        return Err("Open the root of a Git project to use checkpoints.".into());
    }
    if agent
        .session
        .as_ref()
        .is_none_or(|s| s.path.as_os_str().is_empty())
    {
        return Err("Checkpoints need a saved session.".into());
    }
    id(agent)
}

pub(super) fn capture(agent: &Agent, fullscreen: bool) {
    let Ok(session) = checkpoint_session(agent) else {
        return;
    };
    let cwd = &agent.settings.shell.cwd;
    let result = checkpoints::list(cwd, session).and_then(|items| {
        let seq = items.last().map_or(1, |last| last.seq.saturating_add(1));
        checkpoints::capture(cwd, session, seq)
    });
    if let Err(e) = result {
        emit_notice(
            fullscreen,
            format!(
                "Checkpoint skipped. {}",
                strip_ansi_and_controls(&e.to_string(), false)
            ),
        );
    }
}

pub(super) fn undo(agent: &Agent, arg: &str) -> Result<String, Error> {
    let session = checkpoint_session(agent)?;
    let cwd = &agent.settings.shell.cwd;
    let entries = checkpoints::list(cwd, session)?;
    if entries.is_empty() {
        return Ok("No file checkpoints for this session yet.".into());
    }
    let labels: Vec<_> = entries
        .iter()
        .rev()
        .map(|entry| {
            let time = crate::session::local_datetime(
                (entry.created_at.max(0) as u64).saturating_mul(1000),
            );
            format!("#{}  {time}  {}", entry.seq, &entry.commit_sha[..8])
        })
        .collect();
    let seq = match arg.trim() {
        "list" => {
            return Ok(format!(
                "File checkpoints\n{}\nUse /undo N to review a restore.",
                labels.join("\n")
            ));
        }
        "" => {
            let choices: Vec<_> = labels.iter().map(String::as_str).collect();
            let Some(selected) = select_dialog("Review a file checkpoint", &choices)? else {
                return Ok("Undo cancelled.".into());
            };
            let index = labels
                .iter()
                .position(|l| l == &selected)
                .ok_or("Unknown checkpoint.")?;
            entries[entries.len() - 1 - index].seq
        }
        n => n.parse::<u32>().map_err(|_| "Usage: /undo [list|N]")?,
    };
    let Some(confirmation) = checkpoints::preview(cwd, session, seq)? else {
        return Ok("Project files already match that checkpoint.".into());
    };
    let message = format!(
        "{}\nThis replaces changed files and removes files added since the checkpoint. Typo saves a recovery snapshot first.",
        strip_ansi_and_controls(&confirmation.summary, true)
    );
    if select_dialog_with_message(
        &format!(
            "Restore project files to checkpoint #{}?",
            confirmation.checkpoint.seq
        ),
        Some(&message),
        &["Cancel", "Restore files"],
        None,
        false,
    )?
    .as_deref()
        != Some("Restore files")
    {
        return Ok("Undo cancelled.".into());
    }
    let result = checkpoints::restore(cwd, session, seq, &confirmation.current_tree_sha)?;
    Ok(format!(
        "Restored checkpoint #{}. Removed {} added files. Recovery ref {}",
        result.restored.seq, result.removed_files, result.pre_undo_ref
    ))
}

/// Leave a declined prompt in the editor. Never send it after a failed
/// confirmation, compaction or session switch.
pub(super) fn before_send(
    agent: &mut Agent,
    args: &Args,
    line: &str,
    sink: &Events,
    fullscreen: bool,
    decisions: &mut super::TrustDecisions,
) -> Result<bool, Error> {
    if !active(agent) {
        return Ok(true);
    }
    let action = if crate::resources::offline(args.offline) {
        spending::Action::Send
    } else {
        spending::check(agent, line)?
    };
    match action {
        spending::Action::Send => {}
        spending::Action::SendWithNotice(message) => emit_notice(fullscreen, message),
        spending::Action::Edit => return Ok(false),
        spending::Action::Fresh => {
            super::command("/new", agent, args, decisions, fullscreen, sink)?;
            return Ok(false);
        }
        spending::Action::Compact => {
            let current = agent.selected()?;
            let models = crate::freepi::state()
                .lock()
                .ok()
                .and_then(|s| s.latest_client_version.as_ref().map(|v| v.models.clone()))
                .unwrap_or_default();
            let (provider, name) = spending::compact_free_model(&models, &current.model)
                .ok_or("No free model is available to compact this session.")?;
            let descriptor = crate::catalog::available(&agent.prompt_resources.providers)?
                .into_iter()
                .find(|m| m["provider"] == provider && m["id"] == name)
                .ok_or("The free compaction model is no longer available.")?;
            let connection = crate::connection::Connection::catalog_model(
                &descriptor,
                &agent.prompt_resources.providers,
            )?;
            let original = agent.connection.replace(connection);
            let result = agent.compact(None, sink);
            agent.connection = original;
            let result = result?;
            agent.show_compaction_cost(&result, sink)?;
            emit_notice(
                fullscreen,
                format!("Compacted with {name}. Review your prompt before sending."),
            );
            return Ok(false);
        }
    }
    capture(agent, fullscreen);
    Ok(true)
}
