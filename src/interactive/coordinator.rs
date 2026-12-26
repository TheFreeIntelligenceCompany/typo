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
    session_picker::{self, ModelPick, clipped_ellipsis, confirm, select_dialog, select_thinking, wrap_with_hang},
    terminal::{Key, Mode, Terminal},
};
use std::io::Write;
use unicode_width::UnicodeWidthStr as _;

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

    // `default` is the starter profile's name, so it does not mean "off".
    if matches!(low.as_str(), "off" | "none" | "clear") && rest.is_empty() {
        return turn_off(agent, fullscreen, sink);
    }
    // The manager repaints the screen, so it shows these itself.
    if !trimmed.is_empty() && !matches!(low.as_str(), "new" | "edit" | "ui") {
        for problem in agent.prompt_resources.coordinators.problems() {
            emit_notice(fullscreen, crate::canvas::warning(&problem));
        }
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
                    save(agent, &profile)?;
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
            save(agent, &new_profile)?;
            open_manager(agent, fullscreen, Some(&new_profile.name), sink)?;
            return Ok(());
        }
    }

    if !trimmed.is_empty() && low != "edit" && low != "ui" {
        let activated = agent.set_active_coordinator(Some(trimmed), Some(sink))?;
        if let Some(p) = activated {
            emit_notice(fullscreen, activation_notice(agent, &p));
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

fn activation_notice(agent: &Agent, p: &CoordinatorProfile) -> String {
    let wanted = p.coordinator.model_ref();
    let missing = wanted
        .as_deref()
        .and_then(|wanted| agent.model_ref_unless(wanted));
    let model = missing
        .clone()
        .or(wanted.clone())
        .unwrap_or_else(|| "current model".to_owned());
    let agents: Vec<&str> = p.agents.iter().map(|a| a.name.as_str()).collect();
    let line = crate::canvas::success(&format!(
        "Coordinator mode: {} [{}] — specialists: {}",
        p.name,
        model,
        if agents.is_empty() {
            "none".to_owned()
        } else {
            agents.join(", ")
        }
    ));
    match (missing, wanted) {
        (Some(using), Some(wanted)) => format!(
            "{line}\n{}",
            crate::canvas::warning(&format!(
                "{wanted} is not available, so {using} is used. Connect its provider with /provider."
            ))
        ),
        _ => line,
    }
}

fn turn_off(agent: &mut Agent, fullscreen: bool, sink: &Events) -> Result<(), Error> {
    let before = agent.model_before_coordinator();
    agent.set_active_coordinator(None, Some(sink))?;
    let notice = match before.and_then(|before| Some((agent.model_ref_unless(&before)?, before))) {
        Some((using, before)) => crate::canvas::warning(&format!(
            "Coordinator mode: off. {before} is not available, so {using} stays. Pick another with /model."
        )),
        None => crate::canvas::muted("Coordinator mode: off (restored previous model & tools)"),
    };
    emit_notice(fullscreen, notice);
    Ok(())
}

/// A trusted project's profile overrides the user's by name, so a user copy of it
/// would be saved and never used.
fn project_scope_note(profile: &CoordinatorProfile) -> Option<String> {
    (profile.scope == "project").then(|| {
        format!(
            "`{}` comes from .pi/coordinators.json in this project. Change it in that file.",
            profile.name
        )
    })
}

fn save(agent: &mut Agent, profile: &CoordinatorProfile) -> Result<(), Error> {
    if let Some(note) = project_scope_note(profile) {
        return Err(note.into());
    }
    CoordinatorStore::save_profile_user(profile, false)?;
    agent.reload_coordinators();
    Ok(())
}

/// Ask what to do with unsaved edits before they would be dropped. `false` means stay.
#[cfg(any(unix, windows))]
fn settle_unsaved(
    agent: &mut Agent,
    store: &mut CoordinatorStore,
    profile_idx: usize,
    dirty: &mut bool,
) -> Result<bool, Error> {
    if !*dirty {
        return Ok(true);
    }
    let profile = store.profiles[profile_idx].clone();
    let title = format!("Save changes to `{}`?", profile.name);
    match select_dialog(&title, &["Save changes", "Discard changes"])?.as_deref() {
        Some("Save changes") => save(agent, &profile)?,
        Some(_) => *store = agent.prompt_resources.coordinators.clone(),
        None => return Ok(false),
    }
    *dirty = false;
    Ok(true)
}

/// Key hints, broken between items so none is cut off.
fn wrap_hint(hint: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for item in hint.split("   ") {
        match lines.last_mut() {
            Some(line) if line.width() + 3 + item.width() <= width => {
                line.push_str("   ");
                line.push_str(item);
            }
            _ => lines.push(clipped_ellipsis(item, width)),
        }
    }
    lines
}

/// Text a person must read, wrapped under an indent.
fn wrap_text(text: &str, first: &str, hang: &str, width: usize) -> Vec<String> {
    wrap_with_hang(text, first, hang, width)
        .into_iter()
        .map(|line| clipped_ellipsis(&line, width))
        .collect()
}

/// The rows of `body` to show in `room` rows, keeping `cursor` among them.
fn window(len: usize, cursor: usize, room: usize) -> std::ops::Range<usize> {
    let room = room.max(1).min(len);
    let start = (cursor + 1).saturating_sub(room).min(len - room);
    start..start + room
}

/// Draw already styled lines: `head`, as much of `body` as fits around `cursor`, `foot`.
#[cfg(any(unix, windows))]
fn paint(
    t: &mut Terminal,
    head: &[String],
    body: &[String],
    cursor: usize,
    foot: &[String],
) -> Result<(), Error> {
    let mut room = t.height.saturating_sub(head.len() + foot.len() + 1);
    let cut = body.len() > room;
    if cut {
        room = room.saturating_sub(1);
    }
    let shown = window(body.len(), cursor, room);
    let count = cut.then(|| crate::canvas::dim(&format!("  ({}/{})", cursor + 1, body.len())));
    let lines: Vec<String> = head
        .iter()
        .chain(&body[shown])
        .chain(count.iter())
        .chain(foot)
        .map(|line| crate::canvas::paint_line(line))
        .collect();
    let screen = crate::canvas::clear_screen_seq() + &lines.join("\r\n");
    t.output.write_all(screen.as_bytes())?;
    t.output.flush()?;
    Ok(())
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
    let mut status_msg: Option<(bool, String)> = store
        .problems()
        .first()
        .map(|problem| (true, problem.clone()));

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

            let mut head = Vec::new();
            let mut body = Vec::new();

            let active_badge = match active_name {
                Some(name) if name.eq_ignore_ascii_case(&prof.name) => " ● ACTIVE".to_owned(),
                Some(name) => format!(" (active: {name})"),
                None => " (inactive)".to_owned(),
            };
            head.push(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!(
                    "Coordinator Profiles ({}/{}) — {}{active_badge}",
                    profile_idx + 1,
                    store.profiles.len(),
                    prof.name
                ),
                w,
            )));
            if !prof.description.is_empty() {
                head.push(crate::canvas::muted(&clipped_ellipsis(&prof.description, w)));
            }
            head.push(String::new());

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
                    body.push(crate::canvas::selected_row(&raw));
                } else {
                    body.push(crate::canvas::bold_accent(&raw));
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
                    body.push(crate::canvas::selected_row(&raw));
                } else {
                    body.push(raw);
                }
            }

            // Last row: + Add specialist
            let add_row = prof.agents.len() + 1;
            {
                let mark = if cursor == add_row { "→ " } else { "  " };
                let raw = clipped_ellipsis(&format!("{mark}  └─ + Add specialist agent..."), w);
                if cursor == add_row {
                    body.push(crate::canvas::selected_row(&raw));
                } else {
                    body.push(crate::canvas::accent(&raw));
                }
            }

            let mut foot = vec![String::new()];
            if let Some((is_err, msg)) = &status_msg {
                foot.extend(wrap_text(msg, "", "", w).iter().map(|line| {
                    if *is_err {
                        crate::canvas::error(line)
                    } else {
                        crate::canvas::success(line)
                    }
                }));
            } else if dirty {
                foot.extend(
                    wrap_text("Unsaved changes — press s to save or Space to save & activate", "", "", w)
                        .iter()
                        .map(|line| crate::canvas::warning(line)),
                );
            }
            for hint in [
                "Enter edit   a add agent   x remove   c AI check setup   ↑↓ move",
                "←/→ switch profile   n new   d duplicate   s save   Space activate   o off   Esc close",
            ] {
                foot.extend(wrap_hint(hint, w).iter().map(|line| crate::canvas::dim(line)));
            }
            paint(&mut t, &head, &body, cursor, &foot)?;
            t.key()?
        };

        status_msg = None;

        match key {
            Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                match settle_unsaved(agent, &mut store, profile_idx, &mut dirty) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            Key::Resize => continue,
            Key::Up => {
                cursor = (cursor + row_count - 1) % row_count;
            }
            Key::Down => {
                cursor = (cursor + 1) % row_count;
            }
            Key::Left | Key::Right if store.profiles.len() > 1 => {
                let step = if matches!(key, Key::Left) { store.profiles.len() - 1 } else { 1 };
                let next = store.profiles[(profile_idx + step) % store.profiles.len()].name.clone();
                match settle_unsaved(agent, &mut store, profile_idx, &mut dirty) {
                    Ok(true) => {
                        profile_idx = store.profiles.iter().position(|p| p.name == next).unwrap_or(0);
                        cursor = 0;
                    }
                    Ok(false) => {}
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            Key::Enter | Key::Text('e') | Key::Text('a') => {
                let before = store.profiles[profile_idx].clone();
                let add_row = before.agents.len() + 1;
                let result = if matches!(key, Key::Text('a')) || cursor == add_row {
                    add_specialist_wizard(agent, &before).map(|added| {
                        if let Some(spec) = added {
                            store.profiles[profile_idx].agents.push(spec);
                            cursor = store.profiles[profile_idx].agents.len();
                        }
                    })
                } else if cursor == 0 {
                    edit_coordinator_node(agent, &mut store.profiles[profile_idx]).map(|_| ())
                } else {
                    let snapshot = store.clone();
                    let names: Vec<String> =
                        snapshot.profiles.iter().map(|p| p.name.clone()).collect();
                    edit_specialist_agent(
                        agent,
                        &snapshot,
                        &mut store.profiles[profile_idx],
                        cursor - 1,
                        &names,
                    )
                    .map(|_| ())
                };
                dirty |= store.profiles[profile_idx] != before;
                if let Err(err) = result {
                    status_msg = Some((true, err.to_string()));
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
                    if let Some(note) = project_scope_note(&store.profiles[profile_idx]) {
                        status_msg = Some((true, note));
                    } else if confirm(&format!("Delete coordinator profile `{pname}`?"))? {
                        match CoordinatorStore::delete_profile_user(&pname) {
                            Ok(true) => {
                                agent.reload_coordinators();
                                store = agent.prompt_resources.coordinators.clone();
                                profile_idx = 0;
                                dirty = false;
                                status_msg = Some((false, format!("Deleted profile `{pname}`.")));
                            }
                            Ok(false) => {
                                status_msg = Some((true, format!("`{pname}` is not saved, so there is nothing to delete.")));
                            }
                            Err(err) => status_msg = Some((true, err.to_string())),
                        }
                    }
                }
            }
            Key::Text('n') => {
                let result = settle_unsaved(agent, &mut store, profile_idx, &mut dirty)
                    .and_then(|go| {
                        let Some(new_prof) = go.then(|| create_new_profile(agent, "")).transpose()?.flatten()
                        else {
                            return Ok(());
                        };
                        save(agent, &new_prof)?;
                        store = agent.prompt_resources.coordinators.clone();
                        profile_idx = store.profiles.iter().position(|p| p.name == new_prof.name).unwrap_or(0);
                        cursor = 0;
                        status_msg = Some((false, "Created new coordinator profile.".to_owned()));
                        Ok(())
                    });
                if let Err(err) = result {
                    status_msg = Some((true, err.to_string()));
                }
            }
            Key::Text('d') => {
                match settle_unsaved(agent, &mut store, profile_idx, &mut dirty) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(err) => {
                        status_msg = Some((true, err.to_string()));
                        continue;
                    }
                }
                profile_idx = profile_idx.min(store.profiles.len() - 1);
                let source = store.profiles[profile_idx].clone();
                let suggestion = format!("{}-copy", source.name);
                if let Some(new_name) = provider_setup::prompt_field_with_initial(
                    "Duplicate Coordinator Profile",
                    &format!("Clone `{}` into a new saved profile", source.name),
                    "e.g. backend, frontend, release",
                    &suggestion,
                    false,
                    false,
                    |v| new_profile_name(&store, v),
                )? {
                    let mut cloned = source;
                    cloned.name = new_name;
                    cloned.scope = "user".to_owned();
                    match save(agent, &cloned) {
                        Ok(()) => {
                            store = agent.prompt_resources.coordinators.clone();
                            profile_idx = store.profiles.iter().position(|p| p.name == cloned.name).unwrap_or(0);
                            status_msg = Some((false, "Duplicated profile.".to_owned()));
                        }
                        Err(err) => status_msg = Some((true, err.to_string())),
                    }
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
                let prof = store.profiles[profile_idx].clone();
                match save(agent, &prof) {
                    Ok(()) => {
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
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            Key::Text(' ') | Key::Text('u') => {
                let prof = store.profiles[profile_idx].clone();
                // A project profile's edits last for this run only.
                if dirty
                    && project_scope_note(&prof).is_none()
                    && let Err(err) = save(agent, &prof)
                {
                    status_msg = Some((true, err.to_string()));
                    continue;
                }
                let activated = agent.set_active_coordinator_profile(Some(prof), Some(sink))?;
                if let Some(p) = activated {
                    emit_notice(fullscreen, activation_notice(agent, &p));
                }
                return Ok(());
            }
            Key::Text('o') => {
                match settle_unsaved(agent, &mut store, profile_idx, &mut dirty) {
                    Ok(true) => return turn_off(agent, fullscreen, sink),
                    Ok(false) => {}
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            _ => {}
        }
    }
}

/// A new or duplicated profile must not replace a saved one.
fn new_profile_name(store: &CoordinatorStore, name: &str) -> Result<(), String> {
    if name.chars().any(char::is_whitespace) {
        return Err("Profile name cannot contain spaces.".into());
    }
    if store.find(name).is_some() {
        return Err(format!("Profile `{name}` already exists."));
    }
    Ok(())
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
        |v| new_profile_name(&agent.prompt_resources.coordinators, v),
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

    let Some((provider, model)) = pick_model_for_agent(agent, None, None)? else {
        return Ok(None);
    };
    let (provider, model) = (Some(provider), Some(model));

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
        None => return Ok(None),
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
            let mut head = Vec::new();
            let mut body = Vec::new();
            let mut at = 0;

            head.push(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!("Edit Coordinator — {}", profile.name),
                w,
            )));
            head.push(render_tabs(tab));
            head.push(String::new());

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
                        body.push(if cursor == i {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                }
                EditorTab::Advanced => {
                    body.push(crate::canvas::muted(&clipped_ellipsis(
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
                        body.push(if cursor == i {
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
                    body.push(if cursor == reset_idx {
                        crate::canvas::selected_row(&raw)
                    } else {
                        crate::canvas::muted(&raw)
                    });
                }
            }

            // The cursor's row is the one that carries the arrow.
            at = body.iter().position(|line: &String| line.contains("→ ")).unwrap_or(at);
            let mut foot = vec![String::new()];
            let hint = "↑↓ move   Enter edit or toggle   Tab / ←→ switch General/Advanced   Esc back";
            foot.extend(wrap_hint(hint, w).iter().map(|line| crate::canvas::dim(line)));
            paint(&mut t, &head, &body, at, &foot)?;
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
            let mut head = Vec::new();
            let mut body = Vec::new();
            let mut at = 0;

            head.push(crate::canvas::bold_accent(&clipped_ellipsis(
                &format!("Edit Specialist — {} (in {})", spec.name, profile.name),
                w,
            )));
            head.push(render_tabs(tab));
            head.push(String::new());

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
                        body.push(if cursor == i {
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
                        body.push(if cursor == i {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                    body.push(String::new());
                    body.push(crate::canvas::muted(&clipped_ellipsis(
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
                        body.push(if cursor == row {
                            crate::canvas::selected_row(&raw)
                        } else {
                            raw
                        });
                    }
                }
            }

            // The cursor's row is the one that carries the arrow.
            at = body.iter().position(|line: &String| line.contains("→ ")).unwrap_or(at);
            let mut foot = vec![String::new()];
            if let Some((is_err, msg)) = &status_msg {
                for line in wrap_text(msg, "", "", w) {
                    foot.push(if *is_err {
                        crate::canvas::error(&line)
                    } else {
                        crate::canvas::success(&line)
                    });
                }
            }
            let hint = "↑↓ move   Enter edit or toggle   Tab / ←→ switch General/Advanced   Esc back";
            foot.extend(wrap_hint(hint, w).iter().map(|line| crate::canvas::dim(line)));
            paint(&mut t, &head, &body, at, &foot)?;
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
                            spec.tools.retain(|t| !MUTATING_TOOLS.contains(&t.as_str()));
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
    let mut top = 0;
    let mut seen_end = false;
    loop {
        let (key, room) = {
            let mut t = Terminal::open(Mode::ConfigSelector)?;
            let w = t.width.max(24);
            let head: Vec<String> = wrap_text(
                &format!(
                    "Coordinator Audit — {} (checked by {})",
                    profile_name, report.model_used
                ),
                "",
                "",
                w,
            )
            .iter()
            .map(|line| crate::canvas::bold_accent(line))
            .collect();
            let body = audit_lines(report, w);
            let hints = if report.rewrites.is_empty() {
                "↑↓ scroll   Esc close"
            } else {
                "↑↓ scroll   Enter apply   Esc close"
            };
            let hints = wrap_hint(hints, w);
            let room = t
                .height
                .saturating_sub(head.len() + hints.len() + 2)
                .max(1);
            top = top.min(body.len().saturating_sub(room));
            let end = (top + room).min(body.len());
            seen_end |= end == body.len();
            let mut foot = vec![String::new()];
            foot.extend(hints.iter().map(|line| crate::canvas::dim(line)));
            let mut shown = body[top..end].to_vec();
            if body.len() > room {
                shown.push(crate::canvas::dim(&format!("  ({end}/{})", body.len())));
            }
            paint(&mut t, &head, &shown, 0, &foot)?;
            (t.key()?, room)
        };

        match key {
            Key::Up => top = top.saturating_sub(1),
            Key::Down => top += 1,
            Key::PageUp => top = top.saturating_sub(room),
            Key::PageDown => top += room,
            // Nothing is applied that has not been on screen.
            Key::Text('a') | Key::Enter if !report.rewrites.is_empty() => {
                if seen_end {
                    return Ok(true);
                }
                top += room;
            }
            Key::Enter | Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                return Ok(false);
            }
            _ => {}
        }
    }
}

/// The audit's findings and proposed rewrites in full, wrapped to `w`.
fn audit_lines(report: &AuditReport, w: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut add = |text: &str, first: &str, hang: &str, style: fn(&str) -> String| {
        lines.extend(wrap_text(text, first, hang, w).iter().map(|line| style(line)));
    };
    add(&report.summary, "", "", |l| crate::canvas::muted(l));
    if report.issues.is_empty() {
        add("✓ No conflicts or clarity issues detected.", "", "  ", |l| crate::canvas::success(l));
    }
    for issue in &report.issues {
        let who = if issue.agents.is_empty() {
            String::new()
        } else {
            format!("[{}] ", issue.agents.join(", "))
        };
        let style: fn(&str) -> String = match issue.severity {
            Severity::Error => |l| crate::canvas::error(l),
            Severity::Warning => |l| crate::canvas::warning(l),
            Severity::Info => |l| crate::canvas::muted(l),
        };
        add(&format!("{} {who}{}", issue.severity.label(), issue.message), "", "  ", style);
        if let Some(suggestion) = &issue.suggestion {
            add(suggestion, "    → ", "      ", |l| crate::canvas::dim(l));
        }
    }
    if !report.rewrites.is_empty() {
        add(&format!("Proposed rewrites ({}):", report.rewrites.len()), "", "", |l| {
            crate::canvas::bold_accent(l)
        });
        for rewrite in &report.rewrites {
            add(
                &format!("{}.{} → {}", rewrite.agent, rewrite.field.label(), rewrite.value),
                "  • ",
                "    ",
                |l| crate::canvas::accent(l),
            );
        }
    }
    lines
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_profile_cannot_take_a_saved_name() {
        let store = CoordinatorStore {
            profiles: vec![CoordinatorProfile::starter_default(None)],
            ..CoordinatorStore::default()
        };
        assert_eq!(new_profile_name(&store, "Default").unwrap_err(), "Profile `Default` already exists.");
        assert!(new_profile_name(&store, "two words").is_err());
        assert!(new_profile_name(&store, "backend").is_ok());
    }

    #[test]
    fn default_activates_the_starter_profile_and_off_leaves_it() {
        let args = typo::Args {
            offline: true,
            no_context_files: true,
            no_extensions: true,
            no_session: true,
            provider: Some("openrouter".into()),
            model: Some("openrouter/auto".into()),
            api_key: Some("unused".into()),
            ..typo::Args::default()
        };
        let mut agent = Agent::load(&args, None).unwrap();
        let sink = Events::new(false);
        run(&mut agent, false, "default", &sink).unwrap();
        assert_eq!(agent.active_coordinator.as_ref().unwrap().name, "default");
        run(&mut agent, false, "off", &sink).unwrap();
        assert!(agent.active_coordinator.is_none());
    }

    #[test]
    fn hints_and_long_lists_fit_a_small_terminal() {
        let hint = "←/→ switch profile   n new   d duplicate   s save   Space activate   o off   Esc close";
        let lines = wrap_hint(hint, 60);
        assert!(lines.len() > 1 && lines.iter().all(|line| line.width() <= 60), "{lines:?}");
        assert_eq!(lines.join("   "), hint);
        for cursor in 0..30 {
            let shown = window(30, cursor, 8);
            assert!(shown.len() == 8 && shown.contains(&cursor), "{cursor}: {shown:?}");
        }
    }

    #[test]
    fn the_audit_shows_findings_and_rewrites_in_full() {
        let long = "word ".repeat(60);
        let report = AuditReport {
            summary: format!("{long}SUMMARY-END"),
            issues: vec![crate::coordinator::ValidationIssue {
                severity: Severity::Error,
                agents: vec!["planner".into()],
                message: format!("{long}MESSAGE-END"),
                suggestion: Some(format!("{long}SUGGESTION-END")),
            }],
            rewrites: vec![crate::coordinator::audit::ProposedRewrite {
                agent: "planner".into(),
                field: crate::coordinator::audit::RewriteField::Instructions,
                value: format!("{long}REWRITE-END"),
            }],
            model_used: "p/m".into(),
        };
        let lines = audit_lines(&report, 60);
        let plain: Vec<String> = lines
            .iter()
            .map(|line| crate::interactive::strip_ansi_and_controls(line, false))
            .collect();
        let all = plain.join("\n");
        for end in ["SUMMARY-END", "MESSAGE-END", "SUGGESTION-END", "REWRITE-END"] {
            assert!(all.contains(end), "{end} is cut off");
        }
        for line in &plain {
            assert!(line.width() <= 60, "{} {line:?}", line.width());
        }
    }
}
