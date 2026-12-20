//! First-use Secret Shield choice for local interactive FreePi sessions.
use crate::{Error, agent::Agent};

fn eligible(
    interactive: bool,
    freepi: bool,
    trusted: bool,
    offline: bool,
    print: bool,
    mode: Option<&str>,
    agent_mode: bool,
    has_explicit_extensions: bool,
    peer_bus: bool,
) -> bool {
    interactive
        && freepi
        && trusted
        && !offline
        && !print
        && mode.is_none()
        && !agent_mode
        && !has_explicit_extensions
        && !peer_bus
}

/// Ask once before the first local interactive FreePi session. A choice is
/// persisted in the same global setting used by `/secret-shield`; closing the
/// dialog leaves the preference unset so the user can decide on a later run.
pub(crate) fn maybe_prompt(agent: &Agent) -> Result<(), Error> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal()
        || !std::io::stdout().is_terminal()
        || crate::media_file::remote()
        || super::rooms::active()
        || agent
            .session
            .as_ref()
            .and_then(super::room_policy::trust_for_session)
            .is_some()
    {
        return Ok(());
    }
    let freepi = agent
        .connection
        .as_ref()
        .is_some_and(|connection| crate::freepi::is_freepi_provider(&connection.provider));
    if !eligible(
        agent.interactive_prompt_available,
        freepi,
        agent.prompt_resources.trusted,
        crate::resources::offline(agent.args.offline),
        agent.args.print,
        agent.args.mode.as_deref(),
        agent.args.agent.is_some(),
        !agent.args.extension.is_empty(),
        agent.args.peer_bus,
    ) {
        return Ok(());
    }

    let dir = crate::resources::agent_dir()?;
    let settings = match crate::resources::config(&dir, "settings.json") {
        Ok(settings) if settings.is_object() => settings,
        // A broken or non-object settings file must never be rewritten by onboarding.
        _ => return Ok(()),
    };
    if settings["freepiSecretShield"].is_boolean() {
        return Ok(());
    }

    let Some(choice) = crate::session_picker::select_dialog_with_message(
        "Enable Secret Shield?",
        Some(
            "Secret Shield replaces recognized keys with local placeholders before FreePi requests. Originals stay in memory for this session and are restored in replies and tool calls.",
        ),
        &["Enable", "Skip"],
        None,
        false,
    )?
    else {
        return Ok(());
    };
    let mut enabled = choice == "Enable";
    crate::resources::update_global_settings(|settings| {
        if !settings.is_object() {
            return Err("Expected settings.json to contain an object".into());
        }
        if let Some(existing) = settings["freepiSecretShield"].as_bool() {
            enabled = existing;
        } else {
            settings["freepiSecretShield"] = enabled.into();
        }
        Ok(())
    })?;
    crate::freepi::shield::set_enabled(enabled);
    crate::freepi::bump_ui_revision();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::eligible;

    #[test]
    fn first_use_prompt_requires_local_trusted_online_freepi_tui() {
        assert!(eligible(
            true, true, true, false, false, None, false, false, false
        ));
        assert!(!eligible(
            false, true, true, false, false, None, false, false, false
        ));
        assert!(!eligible(
            true, false, true, false, false, None, false, false, false
        ));
        assert!(!eligible(
            true, true, false, false, false, None, false, false, false
        ));
        assert!(!eligible(
            true, true, true, true, false, None, false, false, false
        ));
        assert!(!eligible(
            true, true, true, false, true, None, false, false, false
        ));
        assert!(!eligible(
            true,
            true,
            true,
            false,
            false,
            Some("rpc"),
            false,
            false,
            false
        ));
        assert!(!eligible(
            true, true, true, false, false, None, true, false, false
        ));
        assert!(!eligible(
            true, true, true, false, false, None, false, true, false
        ));
        assert!(!eligible(
            true, true, true, false, false, None, false, false, true
        ));
    }
}
