//! Interactive `/coordinator` TUI manager for configuring, auditing, saving,
//! and activating Coordinator Mode profiles.
//!
//! Reuses Typo's existing modal pickers (`session_picker::select_model`,
//! `select_thinking`, `select_dialog`, `confirm`), shared input prompt
//! (`provider_setup::prompt_field_with_initial`), and `canvas::*` theme styling.

use super::{Agent, Error, Events, emit_notice, provider_setup};
use crate::{
    coordinator::{
        CONFIGURABLE_TOOLS, CoordinatorProfile, CoordinatorStore, DEFAULT_CODING_TOOLS,
        DEFAULT_COORDINATOR_TOOLS, DEFAULT_READ_ONLY_TOOLS, MUTATING_TOOLS, Severity,
        SpecialistAgent,
        audit::{AuditReport, audit_profile, improve_description},
    },
    session_picker::{self, ModelPick, clipped_ellipsis, confirm, select_dialog, select_thinking},
    terminal::{Key, Mode, Terminal},
};
use std::io::Write;

const THINKING_CHOICES: &[&str] = &["(inherit)", "off", "minimal", "low", "medium", "high", "xhigh"];

pub(super) fn run(
    agent: &mut Agent,
    fullscreen: bool,
    raw_arg: &str,
    sink: &Events,
) -> Result<(), Error> {
    agent.reload_coordinators();
    let trimmed = raw_arg.trim();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();
    let low = head.to_ascii_lowercase();

    if matches!(low.as_str(), "off" | "default" | "none" | "clear") && rest.is_empty() {
        agent.set_active_coordinator(None, Some(sink))?;
        emit_notice(
            fullscreen,
            crate::canvas::muted("Coordinator mode: off (restored previous model & tools)"),
        );
        return Ok(());
    }

    if low == "check" || low == "audit" {
        let store = agent.prompt_resources.coordinators.clone();
        let target_name = if !rest.is_empty() {
            rest.to_owned()
        } else if let Some(active) = &agent.active_coordinator {
            active.name.clone()
        } else {
            store.default_profile.clone()
        };
        let Some(mut profile) = store.find(&target_name).cloned() else {
            return Err(format!("Coordinator profile `{target_name}` not found.").into());
        };
        emit_notice(
            fullscreen,
            crate::canvas::muted(&format!(
                "Auditing coordinator profile `{}` with default model...",
                profile.name
            )),
        );
        let report = audit_profile(agent, &store, &profile)?;
        #[cfg(any(unix, windows))]
        {
            if show_audit_screen(&report, &profile.name)? {
                let applied = report.apply_rewrites(&mut profile);
                if applied > 0 {
                    CoordinatorStore::save_profile_user(&profile, false)?;
                    agent.reload_coordinators();
                    if agent
                        .active_coordinator
                        .as_ref()
                        .is_some_and(|a| a.name.eq_ignore_ascii_case(&profile.name))
                    {
                        let _ = agent.set_active_coordinator_profile(Some(profile.clone()), Some(sink));
                    }
                    emit_notice(
                        fullscreen,
                        crate::canvas::success(&format!(
                            "Applied {applied} suggested rewrite(s) and saved `{}`.",
                            profile.name
                        )),
                    );
                }
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            emit_notice(
                fullscreen,
                format!("Audit ({}): {}", report.model_used, report.summary),
            );
        }
        return Ok(());
    }

    if low == "new" {
        #[cfg(any(unix, windows))]
        {
            let initial_name = rest;
            let Some(new_profile) = create_new_profile(agent, initial_name)? else {
                return Ok(());
            };
            CoordinatorStore::save_profile_user(&new_profile, false)?;
            agent.reload_coordinators();
            open_manager(agent, fullscreen, Some(&new_profile.name), sink)?;
            return Ok(());
        }
    }

    if !trimmed.is_empty() && low != "edit" && low != "ui" {
        let activated = agent.set_active_coordinator(Some(trimmed), Some(sink))?;
        if let Some(p) = activated {
            emit_notice(fullscreen, activation_notice(&p));
        }
        return Ok(());
    }

    #[cfg(any(unix, windows))]
    {
        let initial_focus: Option<String> = if !rest.is_empty() {
            Some(rest.to_owned())
        } else {
            agent.active_coordinator.as_ref().map(|c| c.name.clone())
        };
        open_manager(agent, fullscreen, initial_focus.as_deref(), sink)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let list: Vec<&str> = agent
            .prompt_resources
            .coordinators
            .profiles
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        emit_notice(
            fullscreen,
            crate::canvas::muted(&format!("Coordinator profiles: {}", list.join(", "))),
        );
        Ok(())
    }
}

fn activation_notice(p: &CoordinatorProfile) -> String {
    let model = p
        .coordinator
        .model_ref()
        .unwrap_or_else(|| "current model".to_owned());
    let agents: Vec<&str> = p.agents.iter().map(|a| a.name.as_str()).collect();
    crate::canvas::success(&format!(
        "Coordinator mode: {} [{}] — specialists: {}",
        p.name,
        model,
        if agents.is_empty() {
            "none".to_owned()
        } else {
            agents.join(", ")
        }
    ))
}

#[cfg(any(unix, windows))]
fn open_manager(
    agent: &mut Agent,
    fullscreen: bool,
    initial_profile: Option<&str>,
    sink: &Events,
) -> Result<(), Error> {
    let mut store = agent.prompt_resources.coordinators.clone();
    if store.profiles.is_empty() {
        let fallback = agent
            .connection
            .as_ref()
            .map(|c| (c.provider.as_str(), c.model.as_str()));
        store
            .profiles
            .push(CoordinatorProfile::starter_default(fallback));
    }

    let mut profile_idx = initial_profile
        .and_then(|name| {
            store
                .profiles
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(name))
        })
        .unwrap_or(0);
    let mut cursor: usize = 0; // 0 = coordinator, 1..=N = specialists, N+1 = "+ Add specialist"
    let mut dirty = false;
    let mut status_msg: Option<(bool, String)> = None;

    loop {
        profile_idx = profile_idx.min(store.profiles.len().saturating_sub(1));
        let row_count = 1 + store.profiles[profile_idx].agents.len() + 1;
        cursor = cursor.min(row_count.saturating_sub(1));

        let key = {
            let mut t = Terminal::open(Mode::ConfigSelector)?;
            let w = t.width.max(24);
            let prof = &store.profiles[profile_idx];
            let active_name = agent
                .active_coordinator
                .as_ref()
                .map(|c| c.name.as_str());

            let mut screen = crate::canvas::clear_screen_seq();
            let mut push_line = |styled: String| {
                screen.push_str(&crate::canvas::paint_line(&styled));
                screen.push_str("\r\n");
            };

            let active_badge = match active_name {
                Some(name) if name.eq_ignore_ascii_case(&prof.name) => " ● ACTIVE".to_owned(),
                Some(name) => format!(" (active: {name})"),
                None => " (inactive)".to_owned(),
            };
            push_line(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!(
                    "Coordinator Profiles ({}/{}) — {}{active_badge}",
                    profile_idx + 1,
                    store.profiles.len(),
                    prof.name
                ),
                w,
            )));
            if !prof.description.is_empty() {
                push_line(crate::canvas::muted(&clipped_ellipsis(&prof.description, w)));
            }
            push_line(String::new());

            // Row 0: Top-level Coordinator
            {
                let mark = if cursor == 0 { "→ " } else { "  " };
                let model = prof
                    .coordinator
                    .model_ref()
                    .unwrap_or_else(|| "current model".to_owned());
                let think = prof
                    .coordinator
                    .thinking
                    .as_deref()
                    .map(|th| format!(" · thinking:{th}"))
                    .unwrap_or_default();
                let tools = prof.coordinator.effective_tools().join(",");
                let raw = clipped_ellipsis(
                    &format!("{mark}Coordinator: {}  [{model}{think} · tools:{tools}]", prof.name),
                    w,
                );
                if cursor == 0 {
                    push_line(crate::canvas::selected_row(&raw));
                } else {
                    push_line(crate::canvas::bold_accent(&raw));
                }
            }

            // Rows 1..=N: Specialists
            for (i, spec) in prof.agents.iter().enumerate() {
                let row = i + 1;
                let mark = if cursor == row { "→ " } else { "  " };
                let branch = if i + 1 == prof.agents.len() { "├─" } else { "├─" };
                let badge = if let Some(sub) = &spec.delegate_coordinator {
                    format!("sub-coordinator → {sub}")
                } else {
                    let m = spec
                        .model_ref()
                        .unwrap_or_else(|| "inherit".to_owned());
                    let mode_tag = if spec.read_only { " · read-only" } else { "" };
                    format!("{m}{mode_tag}")
                };
                let desc = if spec.when_to_use.is_empty() {
                    "(no when-to-use description)"
                } else {
                    spec.when_to_use.as_str()
                };
                let raw = clipped_ellipsis(
                    &format!("{mark}  {branch} {}  [{badge}] — {desc}", spec.name),
                    w,
                );
                if cursor == row {
                    push_line(crate::canvas::selected_row(&raw));
                } else {
                    push_line(raw);
                }
            }

            // Last row: + Add specialist
            let add_row = prof.agents.len() + 1;
            {
                let mark = if cursor == add_row { "→ " } else { "  " };
                let raw = clipped_ellipsis(&format!("{mark}  └─ + Add specialist agent..."), w);
                if cursor == add_row {
                    push_line(crate::canvas::selected_row(&raw));
                } else {
                    push_line(crate::canvas::accent(&raw));
                }
            }

            push_line(String::new());
            if let Some((is_err, msg)) = &status_msg {
                let line = clipped_ellipsis(msg, w);
                push_line(if *is_err {
                    crate::canvas::error(&line)
                } else {
                    crate::canvas::success(&line)
                });
            } else if dirty {
                push_line(crate::canvas::warning(&clipped_ellipsis(
                    "Unsaved changes — press s to save or Space to save & activate",
                    w,
                )));
            }

            push_line(crate::canvas::dim(&clipped_ellipsis(
                "Enter edit (General/Advanced)   a add agent   x remove   c AI check setup",
                w,
            )));
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
                &clipped_ellipsis(
                    "←/→ switch profile   n new   d duplicate   s save   Space activate   o off   Esc close",
                    w,
                ),
            )));
            t.output.write_all(screen.as_bytes())?;
            t.output.flush()?;
            t.key()?
        };

        status_msg = None;

        match key {
            Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                if dirty
                    && confirm("Save unsaved coordinator profile changes before closing?")?
                {
                    let prof = &store.profiles[profile_idx];
                    CoordinatorStore::save_profile_user(prof, false)?;
                    agent.reload_coordinators();
                }
                return Ok(());
            }
            Key::Resize => continue,
            Key::Up => {
                cursor = (cursor + row_count - 1) % row_count;
            }
            Key::Down => {
                cursor = (cursor + 1) % row_count;
            }
            Key::Left if store.profiles.len() > 1 => {
                if dirty {
                    if confirm("Save changes before switching profiles?")? {
                        CoordinatorStore::save_profile_user(&store.profiles[profile_idx], false)?;
                        agent.reload_coordinators();
                    } else {
                        store = agent.prompt_resources.coordinators.clone();
                    }
                    dirty = false;
                }
                profile_idx = (profile_idx + store.profiles.len() - 1) % store.profiles.len();
                cursor = 0;
            }
            Key::Right if store.profiles.len() > 1 => {
                if dirty {
                    if confirm("Save changes before switching profiles?")? {
                        CoordinatorStore::save_profile_user(&store.profiles[profile_idx], false)?;
                        agent.reload_coordinators();
                    } else {
                        store = agent.prompt_resources.coordinators.clone();
                    }
                    dirty = false;
                }
                profile_idx = (profile_idx + 1) % store.profiles.len();
                cursor = 0;
            }
            Key::Enter | Key::Text('e') => {
                let add_row = store.profiles[profile_idx].agents.len() + 1;
                if cursor == 0 {
                    if edit_coordinator_node(agent, &mut store.profiles[profile_idx])? {
                        dirty = true;
                    }
                } else if cursor == add_row {
                    if let Some(new_spec) =
                        add_specialist_wizard(agent, &store.profiles[profile_idx])?
                    {
                        store.profiles[profile_idx].agents.push(new_spec);
                        dirty = true;
                    }
                } else {
                    let spec_idx = cursor - 1;
                    let store_snapshot = store.clone();
                    let all_profiles: Vec<String> = store_snapshot
                        .profiles
                        .iter()
                        .map(|p| p.name.clone())
                        .collect();
                    let changed = edit_specialist_agent(
                        agent,
                        &store_snapshot,
                        &mut store.profiles[profile_idx],
                        spec_idx,
                        &all_profiles,
                    )?;
                    if changed {
                        dirty = true;
                    }
                }
            }
            Key::Text('a') => {
                if let Some(new_spec) =
                    add_specialist_wizard(agent, &store.profiles[profile_idx])?
                {
                    store.profiles[profile_idx].agents.push(new_spec);
                    cursor = store.profiles[profile_idx].agents.len();
                    dirty = true;
                }
            }
            Key::Text('x') => {
                let prof_len = store.profiles[profile_idx].agents.len();
                if cursor >= 1 && cursor <= prof_len {
                    let spec_name = store.profiles[profile_idx].agents[cursor - 1].name.clone();
                    if confirm(&format!("Remove specialist `{spec_name}` from this profile?"))? {
                        store.profiles[profile_idx].agents.remove(cursor - 1);
                        dirty = true;
                        status_msg = Some((false, format!("Removed specialist `{spec_name}`.")));
                    }
                } else if cursor == 0 && store.profiles.len() > 1 {
                    let pname = store.profiles[profile_idx].name.clone();
                    if confirm(&format!("Delete coordinator profile `{pname}`?"))? {
                        let _ = CoordinatorStore::delete_profile_user(&pname)?;
                        store.profiles.remove(profile_idx);
                        agent.reload_coordinators();
                        dirty = false;
                        status_msg = Some((false, format!("Deleted profile `{pname}`.")));
                    }
                }
            }
            Key::Text('n') => {
                if let Some(new_prof) = create_new_profile(agent, "")? {
                    CoordinatorStore::save_profile_user(&new_prof, false)?;
                    store.profiles.push(new_prof);
                    profile_idx = store.profiles.len() - 1;
                    cursor = 0;
                    dirty = false;
                    agent.reload_coordinators();
                    status_msg = Some((false, "Created new coordinator profile.".to_owned()));
                }
            }
            Key::Text('d') => {
                let source = store.profiles[profile_idx].clone();
                let suggestion = format!("{}-copy", source.name);
                if let Some(new_name) = provider_setup::prompt_field_with_initial(
                    "Duplicate Coordinator Profile",
                    &format!("Clone `{}` into a new saved profile", source.name),
                    "e.g. backend, frontend, release",
                    &suggestion,
                    false,
                    false,
                    |v| {
                        if v.chars().any(char::is_whitespace) {
                            return Err("Profile name cannot contain spaces.".into());
                        }
                        if store.find(v).is_some() {
                            return Err(format!("Profile `{v}` already exists."));
                        }
                        Ok(())
                    },
                )? {
                    let mut cloned = source;
                    cloned.name = new_name;
                    cloned.scope = "user".to_owned();
                    CoordinatorStore::save_profile_user(&cloned, false)?;
                    store.profiles.push(cloned);
                    profile_idx = store.profiles.len() - 1;
                    dirty = false;
                    agent.reload_coordinators();
                    status_msg = Some((false, "Duplicated profile.".to_owned()));
                }
            }
            Key::Text('c') => {
                let prof = store.profiles[profile_idx].clone();
                match audit_profile(agent, &store, &prof) {
                    Ok(report) => {
                        if show_audit_screen(&report, &prof.name)? {
                            let applied =
                                report.apply_rewrites(&mut store.profiles[profile_idx]);
                            if applied > 0 {
                                dirty = true;
                                status_msg = Some((
                                    false,
                                    format!("Applied {applied} suggested rewrite(s). Press s to save."),
                                ));
                            }
                        }
                    }
                    Err(err) => {
                        status_msg = Some((true, format!("Audit failed: {err}")));
                    }
                }
            }
            Key::Text('s') | Key::Sort => {
                let prof = &mut store.profiles[profile_idx];
                prof.scope = "user".to_owned();
                CoordinatorStore::save_profile_user(prof, false)?;
                agent.reload_coordinators();
                dirty = false;
                if agent
                    .active_coordinator
                    .as_ref()
                    .is_some_and(|a| a.name.eq_ignore_ascii_case(&prof.name))
                {
                    let _ = agent.set_active_coordinator_profile(Some(prof.clone()), Some(sink));
                }
                status_msg = Some((
                    false,
                    format!("Saved profile `{}` to ~/.typo/agent/coordinators.json.", prof.name),
                ));
            }
            Key::Text(' ') | Key::Text('u') => {
                let prof = store.profiles[profile_idx].clone();
                if dirty {
                    CoordinatorStore::save_profile_user(&prof, false)?;
                    agent.reload_coordinators();
                }
                let activated = agent.set_active_coordinator_profile(Some(prof), Some(sink))?;
                if let Some(p) = activated {
                    emit_notice(fullscreen, activation_notice(&p));
                }
                return Ok(());
            }
            Key::Text('o') => {
                agent.set_active_coordinator(None, Some(sink))?;
                emit_notice(
                    fullscreen,
                    crate::canvas::muted("Coordinator mode: off (restored previous model & tools)"),
                );
                return Ok(());
            }
            _ => {}
        }
    }
}

#[cfg(any(unix, windows))]
fn create_new_profile(agent: &Agent, initial_name: &str) -> Result<Option<CoordinatorProfile>, Error> {
    let Some(name) = provider_setup::prompt_field_with_initial(
        "New Coordinator Profile",
        "Short profile name (saved in ~/.typo/agent/coordinators.json)",
        "e.g. backend, docs, release",
        initial_name,
        false,
        false,
        |v| {
            if v.chars().any(char::is_whitespace) {
                Err("Profile name cannot contain spaces.".into())
            } else {
                Ok(())
            }
        },
    )? else {
        return Ok(None);
    };
    let desc = provider_setup::prompt_field_with_initial(
        "Profile Description",
        "Optional short description of when you use this coordinator profile",
        "e.g. Full-stack feature delivery with tester",
        "",
        false,
        true,
        |_| Ok(()),
    )?
    .unwrap_or_default();

    let fallback = agent
        .connection
        .as_ref()
        .map(|c| (c.provider.as_str(), c.model.as_str()));
    let mut profile = CoordinatorProfile::starter_default(fallback);
    profile.name = name;
    if !desc.is_empty() {
        profile.description = desc;
    }
    profile.scope = "user".to_owned();
    Ok(Some(profile))
}

#[cfg(any(unix, windows))]
fn add_specialist_wizard(
    agent: &Agent,
    profile: &CoordinatorProfile,
) -> Result<Option<SpecialistAgent>, Error> {
    let Some(name) = provider_setup::prompt_field_with_initial(
        "Add Specialist Agent",
        "Short unique agent name (e.g. tester, doc-writer, security-auditor)",
        "tester",
        "",
        false,
        false,
        |v| {
            if v.chars().any(char::is_whitespace) {
                return Err("Agent name cannot contain spaces.".into());
            }
            if profile.find_agent(v).is_some() {
                return Err(format!("Agent `{v}` already exists in this profile."));
            }
            Ok(())
        },
    )? else {
        return Ok(None);
    };

    let (provider, model) = match pick_model_for_agent(agent, None, None)? {
        Some((p, m)) => (Some(p), Some(m)),
        None => (
            profile.coordinator.provider.clone(),
            profile.coordinator.model.clone(),
        ),
    };

    let Some(mut when_to_use) = provider_setup::prompt_field_with_initial(
        &format!("When should Coordinator use `{name}`?"),
        "Describe the trigger, phase, or task type for delegating to this agent",
        "e.g. Use after implementation to write and run unit/integration tests.",
        "",
        false,
        false,
        |_| Ok(()),
    )? else {
        return Ok(None);
    };

    let read_only = match select_dialog(
        &format!("Tool Mode for `{name}`"),
        &[
            "Coding (read, edit, write, bash, grep, find, ls)",
            "Read-only (read, grep, find, ls)",
        ],
    )? {
        Some(choice) => choice.starts_with("Read-only"),
        None => false,
    };

    let tools = if read_only {
        DEFAULT_READ_ONLY_TOOLS
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    } else {
        DEFAULT_CODING_TOOLS
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    };

    let mut spec = SpecialistAgent {
        name: name.clone(),
        when_to_use: when_to_use.clone(),
        provider,
        model,
        thinking: Some("medium".to_owned()),
        read_only,
        tools,
        instructions: String::new(),
        delegate_coordinator: None,
    };

    // Offer instant AI polish on the description using the default model.
    if confirm("Use default model to polish this `when to use` description?")? {
        let mut temp_profile = profile.clone();
        temp_profile.agents.push(spec.clone());
        if let Ok(suggestion) = improve_description(agent, &temp_profile, &name)
            && confirm(&format!(
                "Apply improved description?\n  {}\n  ({})",
                suggestion.improved, suggestion.rationale
            ))?
        {
            when_to_use = suggestion.improved;
            spec.when_to_use = when_to_use;
        }
    }

    Ok(Some(spec))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorTab {
    General,
    Advanced,
}

/// Tabbed editor for the top-level Coordinator node: `[General]` and `[Advanced]` (Tools).
#[cfg(any(unix, windows))]
fn edit_coordinator_node(agent: &Agent, profile: &mut CoordinatorProfile) -> Result<bool, Error> {
    let mut tab = EditorTab::General;
    let mut cursor: usize = 0;
    let mut changed = false;

    loop {
        let general_rows = 4usize; // Model, Thinking, Description, Instructions
        let adv_rows = CONFIGURABLE_TOOLS.len() + 1; // tools + reset defaults
        let row_count = match tab {
            EditorTab::General => general_rows,
            EditorTab::Advanced => adv_rows,
        };
        cursor = cursor.min(row_count.saturating_sub(1));

        let key = {
            let mut t = Terminal::open(Mode::ConfigSelector)?;
            let w = t.width.max(24);
            let mut screen = crate::canvas::clear_screen_seq();
            let mut push_line = |styled: String| {
                screen.push_str(&crate::canvas::paint_line(&styled));
                screen.push_str("\r\n");
            };

            push_line(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!("Edit Coordinator — {}", profile.name),
                w,
            )));
            push_line(render_tabs(tab));
            push_line(String::new());

            match tab {
                EditorTab::General => {
                    let model = profile
                        .coordinator
                        .model_ref()
                        .unwrap_or_else(|| "(current model)".to_owned());
                    let think = profile
                        .coordinator
                        .thinking
                        .as_deref()
                        .unwrap_or("(inherit)");
                    let desc = if profile.description.is_empty() {
                        "(none)"
                    } else {
                        profile.description.as_str()
                    };
                    let instr = if profile.coordinator.instructions.is_empty() {
                        "(none)"
                    } else {
                        profile.coordinator.instructions.as_str()
                    };
                    let items = [
                        format!("Provider / Model:  {model}"),
                        format!("Thinking level:    {think}"),
                        format!("Profile summary:   {desc}"),
                        format!("Instructions:      {instr}"),
                    ];
                    for (i, item) in items.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let raw = clipped_ellipsis(&format!("{mark}{item}"), w);
                        push_line(if cursor == i {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                }
                EditorTab::Advanced => {
                    push_line(crate::canvas::muted(&clipped_ellipsis(
                        "Coordinator built-in tools (subagent/messaging/todo stay enabled automatically):",
                        w,
                    )));
                    let eff = profile.coordinator.effective_tools();
                    for (i, tool) in CONFIGURABLE_TOOLS.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let checked = if eff.iter().any(|t| t == tool) {
                            "[x]"
                        } else {
                            "[ ]"
                        };
                        let raw = clipped_ellipsis(&format!("{mark}{checked} {tool}"), w);
                        push_line(if cursor == i {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                    let reset_idx = CONFIGURABLE_TOOLS.len();
                    let mark = if cursor == reset_idx { "→ " } else { "  " };
                    let raw = clipped_ellipsis(
                        &format!("{mark}Reset to default read/search tools (read, grep, find, ls)"),
                        w,
                    );
                    push_line(if cursor == reset_idx {
                        crate::canvas::selected_row(&raw)
                    } else {
                        crate::canvas::muted(&raw)
                    });
                }
            }

            push_line(String::new());
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
                &clipped_ellipsis(
                    "Enter/Space edit or toggle   Tab / ←→ switch General/Advanced   Esc back",
                    w,
                ),
            )));
            t.output.write_all(screen.as_bytes())?;
            t.output.flush()?;
            t.key()?
        };

        match key {
            Key::Cancel | Key::Eof | Key::Interrupt => return Ok(changed),
            Key::Resize => continue,
            Key::Scope | Key::Left | Key::Right => {
                tab = if tab == EditorTab::General {
                    EditorTab::Advanced
                } else {
                    EditorTab::General
                };
                cursor = 0;
            }
            Key::Up => cursor = (cursor + row_count - 1) % row_count,
            Key::Down => cursor = (cursor + 1) % row_count,
            Key::Enter | Key::Text(' ') => match tab {
                EditorTab::General => match cursor {
                    0 => {
                        if let Some((p, m)) = pick_model_for_agent(
                            agent,
                            profile.coordinator.provider.as_deref(),
                            profile.coordinator.model.as_deref(),
                        )? {
                            profile.coordinator.provider = Some(p);
                            profile.coordinator.model = Some(m);
                            changed = true;
                        }
                    }
                    1 => {
                        if let Some(level) = pick_thinking(profile.coordinator.thinking.as_deref())?
                        {
                            profile.coordinator.thinking = level;
                            changed = true;
                        }
                    }
                    2 => {
                        if let Some(val) = provider_setup::prompt_field_with_initial(
                            "Profile Summary",
                            "Short description shown in the /coordinator header",
                            "",
                            &profile.description,
                            false,
                            true,
                            |_| Ok(()),
                        )? {
                            profile.description = val;
                            changed = true;
                        }
                    }
                    3 => {
                        if let Some(val) = provider_setup::prompt_field_with_initial(
                            "Coordinator Instructions",
                            "Top-level orchestration guidance injected into <coordinator_profile>",
                            "",
                            &profile.coordinator.instructions,
                            false,
                            true,
                            |_| Ok(()),
                        )? {
                            profile.coordinator.instructions = val;
                            changed = true;
                        }
                    }
                    _ => {}
                },
                EditorTab::Advanced => {
                    if cursor < CONFIGURABLE_TOOLS.len() {
                        let tool = CONFIGURABLE_TOOLS[cursor];
                        if profile.coordinator.tools.is_empty() {
                            profile.coordinator.tools = profile.coordinator.effective_tools();
                        }
                        toggle_tool(&mut profile.coordinator.tools, tool);
                        changed = true;
                    } else {
                        profile.coordinator.tools = DEFAULT_COORDINATOR_TOOLS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect();
                        changed = true;
                    }
                }
            },
            _ => {}
        }
    }
}

/// Tabbed editor for a specialist agent: `[General]` and `[Advanced]` (Tools, Read-only, Nested sub-coordinator).
#[cfg(any(unix, windows))]
fn edit_specialist_agent(
    agent: &Agent,
    store: &CoordinatorStore,
    profile: &mut CoordinatorProfile,
    spec_idx: usize,
    all_profile_names: &[String],
) -> Result<bool, Error> {
    let mut tab = EditorTab::General;
    let mut cursor: usize = 0;
    let mut changed = false;
    let mut status_msg: Option<(bool, String)> = None;

    loop {
        let general_rows = 6usize; // Name, Model, Thinking, When to use, AI Improve, Instructions
        let adv_rows = 2 + CONFIGURABLE_TOOLS.len(); // Read-only, Nested coordinator, + each tool
        let row_count = match tab {
            EditorTab::General => general_rows,
            EditorTab::Advanced => adv_rows,
        };
        cursor = cursor.min(row_count.saturating_sub(1));

        let key = {
            let mut t = Terminal::open(Mode::ConfigSelector)?;
            let w = t.width.max(24);
            let spec = &profile.agents[spec_idx];
            let mut screen = crate::canvas::clear_screen_seq();
            let mut push_line = |styled: String| {
                screen.push_str(&crate::canvas::paint_line(&styled));
                screen.push_str("\r\n");
            };

            push_line(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!("Edit Specialist — {} (in {})", spec.name, profile.name),
                w,
            )));
            push_line(render_tabs(tab));
            push_line(String::new());

            match tab {
                EditorTab::General => {
                    let model = spec
                        .model_ref()
                        .unwrap_or_else(|| "(inherit coordinator model)".to_owned());
                    let think = spec.thinking.as_deref().unwrap_or("(inherit)");
                    let when = if spec.when_to_use.is_empty() {
                        "(empty — add a routing trigger)"
                    } else {
                        spec.when_to_use.as_str()
                    };
                    let instr = if spec.instructions.is_empty() {
                        "(none)"
                    } else {
                        spec.instructions.as_str()
                    };
                    let items = [
                        format!("Name:                  {}", spec.name),
                        format!("Provider / Model:      {model}"),
                        format!("Thinking level:        {think}"),
                        format!("When to use:           {when}"),
                        "✨ AI Improve description (uses default model)".to_owned(),
                        format!("Instructions:          {instr}"),
                    ];
                    for (i, item) in items.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let raw = clipped_ellipsis(&format!("{mark}{item}"), w);
                        push_line(if cursor == i {
                            crate::canvas::selected_row(&raw)
                        } else if i == 4 {
                            crate::canvas::accent(&raw)
                        } else {
                            raw
                        });
                    }
                }
                EditorTab::Advanced => {
                    let ro_check = if spec.read_only { "[x]" } else { "[ ]" };
                    let sub_label = spec
                        .delegate_coordinator
                        .as_deref()
                        .unwrap_or("Off (normal leaf specialist)");
                    let top_items = [
                        format!("{ro_check} Read-only mode (disallows edit/write/bash)"),
                        format!("Nested sub-coordinator (advanced): {sub_label}"),
                    ];
                    for (i, item) in top_items.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let raw = clipped_ellipsis(&format!("{mark}{item}"), w);
                        push_line(if cursor == i {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                    push_line(String::new());
                    push_line(crate::canvas::muted(&clipped_ellipsis(
                        "Allowed built-in tools for this specialist:",
                        w,
                    )));
                    let eff = spec.effective_tools();
                    for (i, tool) in CONFIGURABLE_TOOLS.iter().enumerate() {
                        let row = 2 + i;
                        let mark = if cursor == row { "→ " } else { "  " };
                        let checked = if eff.iter().any(|t| t == tool) {
                            "[x]"
                        } else {
                            "[ ]"
                        };
                        let note = if spec.read_only && MUTATING_TOOLS.contains(tool) {
                            " (blocked while read-only)"
                        } else {
                            ""
                        };
                        let raw = clipped_ellipsis(&format!("{mark}{checked} {tool}{note}"), w);
                        push_line(if cursor == row {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                }
            }

            if let Some((is_err, msg)) = &status_msg {
                push_line(String::new());
                let line = clipped_ellipsis(msg, w);
                push_line(if *is_err {
                    crate::canvas::error(&line)
                } else {
                    crate::canvas::success(&line)
                });
            }

            push_line(String::new());
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
                &clipped_ellipsis(
                    "Enter/Space edit or toggle   Tab / ←→ switch General/Advanced   Esc back",
                    w,
                ),
            )));
            t.output.write_all(screen.as_bytes())?;
            t.output.flush()?;
            t.key()?
        };

        status_msg = None;

        match key {
            Key::Cancel | Key::Eof | Key::Interrupt => return Ok(changed),
            Key::Resize => continue,
            Key::Scope | Key::Left | Key::Right => {
                tab = if tab == EditorTab::General {
                    EditorTab::Advanced
                } else {
                    EditorTab::General
                };
                cursor = 0;
            }
            Key::Up => cursor = (cursor + row_count - 1) % row_count,
            Key::Down => cursor = (cursor + 1) % row_count,
            Key::Enter | Key::Text(' ') => match tab {
                EditorTab::General => match cursor {
                    0 => {
                        let cur = profile.agents[spec_idx].name.clone();
                        let existing_names: Vec<String> = profile
                            .agents
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != spec_idx)
                            .map(|(_, a)| a.name.to_ascii_lowercase())
                            .collect();
                        if let Some(val) = provider_setup::prompt_field_with_initial(
                            "Specialist Name",
                            "Short unique identifier used by `subagent(agent: \"...\")`",
                            "tester",
                            &cur,
                            false,
                            false,
                            |v| {
                                if v.chars().any(char::is_whitespace) {
                                    return Err("Agent name cannot contain spaces.".into());
                                }
                                if existing_names.contains(&v.to_ascii_lowercase()) {
                                    return Err(format!("Specialist `{v}` already exists."));
                                }
                                Ok(())
                            },
                        )? {
                            profile.agents[spec_idx].name = val;
                            changed = true;
                        }
                    }
                    1 => {
                        let (cp, cm) = (
                            profile.agents[spec_idx].provider.clone(),
                            profile.agents[spec_idx].model.clone(),
                        );
                        if let Some((p, m)) =
                            pick_model_for_agent(agent, cp.as_deref(), cm.as_deref())?
                        {
                            profile.agents[spec_idx].provider = Some(p);
                            profile.agents[spec_idx].model = Some(m);
                            changed = true;
                        }
                    }
                    2 => {
                        let cur = profile.agents[spec_idx].thinking.clone();
                        if let Some(level) = pick_thinking(cur.as_deref())? {
                            profile.agents[spec_idx].thinking = level;
                            changed = true;
                        }
                    }
                    3 => {
                        let cur = profile.agents[spec_idx].when_to_use.clone();
                        if let Some(val) = provider_setup::prompt_field_with_initial(
                            &format!("When to use `{}`", profile.agents[spec_idx].name),
                            "Tell the Coordinator clearly when to delegate to this specialist",
                            "",
                            &cur,
                            false,
                            false,
                            |_| Ok(()),
                        )? {
                            profile.agents[spec_idx].when_to_use = val;
                            changed = true;
                        }
                    }
                    4 => {
                        let spec_name = profile.agents[spec_idx].name.clone();
                        match improve_description(agent, profile, &spec_name) {
                            Ok(s) => {
                                let msg = format!(
                                    "Apply improved description ({})?\n\n  {}\n\nRationale: {}",
                                    s.model_used, s.improved, s.rationale
                                );
                                if confirm(&msg)? {
                                    profile.agents[spec_idx].when_to_use = s.improved;
                                    changed = true;
                                    status_msg =
                                        Some((false, "Updated `when to use` description.".into()));
                                }
                            }
                            Err(err) => {
                                status_msg = Some((true, format!("AI improve failed: {err}")));
                            }
                        }
                    }
                    5 => {
                        let cur = profile.agents[spec_idx].instructions.clone();
                        if let Some(val) = provider_setup::prompt_field_with_initial(
                            &format!("Instructions for `{}`", profile.agents[spec_idx].name),
                            "Role-specific system instructions prepended to delegated tasks",
                            "",
                            &cur,
                            false,
                            true,
                            |_| Ok(()),
                        )? {
                            profile.agents[spec_idx].instructions = val;
                            changed = true;
                        }
                    }
                    _ => {}
                },
                EditorTab::Advanced => match cursor {
                    0 => {
                        let spec = &mut profile.agents[spec_idx];
                        spec.read_only = !spec.read_only;
                        if spec.read_only {
                            if spec.tools.is_empty() {
                                spec.tools = DEFAULT_READ_ONLY_TOOLS
                                    .iter()
                                    .map(|s| (*s).to_owned())
                                    .collect();
                            } else {
                                spec.tools.retain(|t| !MUTATING_TOOLS.contains(&t.as_str()));
                            }
                        }
                        changed = true;
                    }
                    1 => {
                        let mut options: Vec<String> =
                            vec!["Off (normal leaf specialist)".to_owned()];
                        let mut names: Vec<Option<String>> = vec![None];
                        for pname in all_profile_names {
                            if !store.would_create_cycle(&profile.name, pname) {
                                options.push(format!("Delegate to coordinator `{pname}`"));
                                names.push(Some(pname.clone()));
                            }
                        }
                        let refs: Vec<&str> = options.iter().map(String::as_str).collect();
                        if let Some(choice) = select_dialog(
                            "Nested Sub-Coordinator (Advanced — opt-in)",
                            &refs,
                        )? && let Some(pos) = options.iter().position(|o| o == &choice)
                        {
                            profile.agents[spec_idx].delegate_coordinator = names[pos].clone();
                            changed = true;
                        }
                    }
                    row if row >= 2 && row < 2 + CONFIGURABLE_TOOLS.len() => {
                        let tool = CONFIGURABLE_TOOLS[row - 2];
                        let spec = &mut profile.agents[spec_idx];
                        if spec.read_only && MUTATING_TOOLS.contains(&tool) {
                            status_msg = Some((
                                true,
                                format!("Disable read-only mode first to enable `{tool}`."),
                            ));
                        } else {
                            if spec.tools.is_empty() {
                                spec.tools = spec.effective_tools();
                            }
                            toggle_tool(&mut spec.tools, tool);
                            changed = true;
                        }
                    }
                    _ => {}
                },
            },
            _ => {}
        }
    }
}

#[cfg(any(unix, windows))]
fn show_audit_screen(report: &AuditReport, profile_name: &str) -> Result<bool, Error> {
    loop {
        let key = {
            let mut t = Terminal::open(Mode::ConfigSelector)?;
            let w = t.width.max(24);
            let mut screen = crate::canvas::clear_screen_seq();
            let mut push_line = |styled: String| {
                screen.push_str(&crate::canvas::paint_line(&styled));
                screen.push_str("\r\n");
            };

            push_line(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!(
                    "Coordinator Audit — {} (checked by {})",
                    profile_name, report.model_used
                ),
                w,
            )));
            push_line(crate::canvas::muted(&clipped_ellipsis(&report.summary, w)));
            push_line(String::new());

            if report.issues.is_empty() {
                push_line(crate::canvas::success(
                    "✓ No conflicts or clarity issues detected.",
                ));
            } else {
                for issue in &report.issues {
                    let who = if issue.agents.is_empty() {
                        String::new()
                    } else {
                        format!("[{}] ", issue.agents.join(", "))
                    };
                    let text = clipped_ellipsis(
                        &format!("{} {who}{}", issue.severity.label(), issue.message),
                        w,
                    );
                    push_line(match issue.severity {
                        Severity::Error => crate::canvas::error(&text),
                        Severity::Warning => crate::canvas::warning(&text),
                        Severity::Info => crate::canvas::muted(&text),
                    });
                    if let Some(sug) = &issue.suggestion {
                        push_line(crate::canvas::dim(&clipped_ellipsis(
                            &format!("    → {sug}"),
                            w,
                        )));
                    }
                }
            }

            if !report.rewrites.is_empty() {
                push_line(String::new());
                push_line(crate::canvas::bold_accent(&clipped_ellipsis(
                    &format!("Proposed rewrites ({}):", report.rewrites.len()),
                    w,
                )));
                for rw in &report.rewrites {
                    push_line(crate::canvas::accent(&clipped_ellipsis(
                        &format!("  • {}.{} → {}", rw.agent, rw.field.label(), rw.value),
                        w,
                    )));
                }
            }

            push_line(String::new());
            let hint = if report.rewrites.is_empty() {
                "Enter / Esc close"
            } else {
                "a / Enter apply proposed rewrites   Esc close without applying"
            };
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
                &clipped_ellipsis(hint, w),
            )));
            t.output.write_all(screen.as_bytes())?;
            t.output.flush()?;
            t.key()?
        };

        match key {
            Key::Resize => continue,
            Key::Text('a') | Key::Enter if !report.rewrites.is_empty() => return Ok(true),
            Key::Enter | Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                return Ok(false);
            }
            _ => {}
        }
    }
}

fn render_tabs(active: EditorTab) -> String {
    let general_tab = if active == EditorTab::General {
        crate::canvas::selected_row(" General ")
    } else {
        crate::canvas::muted(" General ")
    };
    let adv_tab = if active == EditorTab::Advanced {
        crate::canvas::selected_row(" Advanced (Tools) ")
    } else {
        crate::canvas::muted(" Advanced (Tools) ")
    };
    format!("{general_tab}  {adv_tab}")
}

fn toggle_tool(tools: &mut Vec<String>, name: &str) {
    if let Some(pos) = tools.iter().position(|t| t == name) {
        tools.remove(pos);
    } else {
        tools.push(name.to_owned());
    }
}

#[cfg(any(unix, windows))]
fn pick_thinking(current: Option<&str>) -> Result<Option<Option<String>>, Error> {
    let labels: Vec<String> = THINKING_CHOICES.iter().map(|s| (*s).to_owned()).collect();
    let cur_idx = current
        .and_then(|c| THINKING_CHOICES.iter().position(|t| t.eq_ignore_ascii_case(c)))
        .or(Some(0));
    match select_thinking(&labels, cur_idx)? {
        Some((0, _)) => Ok(Some(None)),
        Some((idx, _)) if idx < THINKING_CHOICES.len() => {
            Ok(Some(Some(THINKING_CHOICES[idx].to_owned())))
        }
        _ => Ok(None),
    }
}

/// Reuse the exact tabbed provider + fuzzy model picker from `/model`.
#[cfg(any(unix, windows))]
fn pick_model_for_agent(
    agent: &Agent,
    current_provider: Option<&str>,
    current_model: Option<&str>,
) -> Result<Option<(String, String)>, Error> {
    let models = crate::catalog::available(&agent.prompt_resources.providers)?;
    if models.is_empty() {
        return Err("No models available. Run /setup or /provider to add a provider.".into());
    }
    let picker_items = super::build_model_picker_items(agent, &models)?;
    let current = match (current_provider, current_model) {
        (Some(p), Some(m)) => models.iter().position(|entry| {
            entry["provider"]
                .as_str()
                .is_some_and(|ep| ep.eq_ignore_ascii_case(p))
                && entry["id"]
                    .as_str()
                    .is_some_and(|em| em.eq_ignore_ascii_case(m))
        }),
        _ => None,
    };
    match session_picker::select_model(&picker_items, "", current)? {
        Some(ModelPick::Selected { index, .. }) => {
            let chosen = &models[index];
            let p = chosen["provider"].as_str().unwrap_or("").to_owned();
            let m = chosen["id"].as_str().unwrap_or("").to_owned();
            if p.is_empty() || m.is_empty() {
                Ok(None)
            } else {
                Ok(Some((p, m)))
            }
        }
        _ => Ok(None),
    }
}
