//! Interactive `/coordinator` TUI manager for configuring, auditing, saving,
//! and activating Coordinator Mode profiles.
//!
//! Uses Typo's standard centered floating [`crate::modal::Modal`],
//! [`crate::modal::Layout`], and [`crate::modal::choice`] primitives, matching
//! `/model`, `/settings`, and `/panel`.

use super::{Agent, Error, Events, emit_notice, provider_setup, strip_ansi_and_controls};
use crate::{
    coordinator::{
        CONFIGURABLE_TOOLS, CoordinatorProfile, CoordinatorStore, DEFAULT_CODING_TOOLS,
        DEFAULT_COORDINATOR_TOOLS, DEFAULT_READ_ONLY_TOOLS, MUTATING_TOOLS, Severity,
        SpecialistAgent,
        audit::{AuditReport, audit_profile, improve_description},
    },
    modal::{self, Layout, Modal},
    session_picker::{
        self, ModelPick, clipped_ellipsis, column, confirm, position, select_dialog,
        select_thinking,
    },
    terminal::{Key, Mode, Terminal},
};

const THINKING_CHOICES: &[&str] = &[
    "(inherit)",
    "off",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnsavedAction {
    Save,
    Discard,
    KeepEditing,
}

#[cfg(any(unix, windows))]
fn prompt_unsaved(profile_name: &str) -> Result<UnsavedAction, Error> {
    let clean = strip_ansi_and_controls(profile_name, false);
    match select_dialog(
        &format!("Unsaved changes in {clean}"),
        &["Save", "Discard", "Keep editing"],
    )? {
        Some(choice) if choice == "Save" => Ok(UnsavedAction::Save),
        Some(choice) if choice == "Discard" => Ok(UnsavedAction::Discard),
        _ => Ok(UnsavedAction::KeepEditing),
    }
}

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
                        let _ =
                            agent.set_active_coordinator_profile(Some(profile.clone()), Some(sink));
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
            let store = agent.prompt_resources.coordinators.clone();
            let Some(new_profile) = create_new_profile(agent, &store, rest)? else {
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
    idx: &mut usize,
    dirty: &mut bool,
) -> Result<bool, Error> {
    if !*dirty || *idx >= store.profiles.len() {
        return Ok(true);
    }
    let profile = store.profiles[*idx].clone();
    match prompt_unsaved(&profile.name)? {
        UnsavedAction::Save => save(agent, &profile)?,
        UnsavedAction::Discard => {
            *store = agent.prompt_resources.coordinators.clone();
            *idx = store
                .profiles
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(&profile.name))
                .unwrap_or(0);
        }
        UnsavedAction::KeepEditing => return Ok(false),
    }
    *dirty = false;
    Ok(true)
}

/// Render a horizontally scrolling `/model`-style tab bar using `bold_accent`
/// for the active chip and `‹ ›` overflow markers so the active tab never
/// disappears on narrow terminals.
fn render_tab_bar(labels: &[String], active: usize, inner_w: usize) -> String {
    let chip_for = |idx: usize, lbl: &str| {
        let clean = strip_ansi_and_controls(lbl, false);
        if idx == active {
            format!("[ {} ]", clipped_ellipsis(&clean, inner_w.saturating_sub(8)))
        } else {
            format!(" {clean} ")
        }
    };
    // Find earliest start index where `active` still fits inside `inner_w`.
    let mut start = active;
    for candidate in 0..=active {
        let mut used = usize::from(candidate > 0) * 2;
        let mut fits = false;
        for (idx, lbl) in labels.iter().enumerate().skip(candidate) {
            let cw = crate::width::visible_width(&chip_for(idx, lbl));
            let reserve = if idx + 1 < labels.len() { 2 } else { 0 };
            if used + cw + reserve > inner_w {
                break;
            }
            used += cw + usize::from(used + cw < inner_w);
            if idx == active {
                fits = true;
                break;
            }
        }
        if fits {
            start = candidate;
            break;
        }
    }

    let mut bar = String::new();
    let mut used = 0usize;
    if start > 0 {
        bar.push_str(&crate::canvas::dim("‹ "));
        used += 2;
    }
    let mut truncated_right = false;
    for (idx, lbl) in labels.iter().enumerate().skip(start) {
        let chip = chip_for(idx, lbl);
        let cw = crate::width::visible_width(&chip);
        let reserve = if idx + 1 < labels.len() { 2 } else { 0 };
        if used > 0 && used + cw + reserve > inner_w {
            truncated_right = true;
            break;
        }
        if idx == active {
            bar.push_str(&crate::canvas::bold_accent(&chip));
        } else {
            bar.push_str(&crate::canvas::muted(&chip));
        }
        used += cw;
        if used + 1 < inner_w && idx + 1 < labels.len() {
            bar.push(' ');
            used += 1;
        }
    }
    if truncated_right {
        bar.push_str(&crate::canvas::dim(" ›"));
    }
    bar
}

fn scroll_window(cursor: usize, total: usize, visible: usize) -> usize {
    if total <= visible {
        0
    } else {
        cursor
            .saturating_sub(visible / 2)
            .min(total.saturating_sub(visible))
    }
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

    let mut active_tab = initial_profile
        .and_then(|name| {
            store
                .profiles
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(name))
        })
        .unwrap_or(0);
    let mut cursor: usize = 0; // 0 = Coordinator, 1..=N = specialists, N+1 = "+ Add specialist"
    let mut dirty = false;
    let mut status_msg: Option<(bool, String)> = store
        .problems()
        .first()
        .map(|problem| (true, problem.clone()));

    loop {
        let tab_count = store.profiles.len() + 1; // last tab = "+ New profile"
        active_tab = active_tab.min(tab_count.saturating_sub(1));
        let is_new_tab = active_tab == store.profiles.len();
        let row_count = if is_new_tab {
            1
        } else {
            1 + store.profiles[active_tab].agents.len() + 1
        };
        cursor = cursor.min(row_count.saturating_sub(1));

        let (key, list_page) = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let active_name = agent
                .active_coordinator
                .as_ref()
                .map(|c| c.name.as_str());

            let title = match active_name {
                Some(name) => format!("Coordinator · active: {}", strip_ansi_and_controls(name, false)),
                None => "Coordinator".to_owned(),
            };

            // A status is read in full, so it wraps and the list gives up rows for it.
            let status: Vec<String> = match &status_msg {
                Some((is_err, msg)) => {
                    let style: fn(&str) -> String = if *is_err {
                        crate::canvas::error
                    } else {
                        crate::canvas::success
                    };
                    modal::text(msg, inner_w, style)
                }
                None if dirty => {
                    modal::text("Unsaved changes — press s to save", inner_w, crate::canvas::warning)
                }
                None => Vec::new(),
            };
            // The footer drops keys on a narrow terminal, so these are listed below the list.
            let keys = if is_new_tab {
                Vec::new()
            } else {
                modal::text(
                    "s save   n new   d duplicate   x remove   o off",
                    inner_w,
                    crate::canvas::dim,
                )
            };
            let list_h = layout
                .rows
                .saturating_sub(5 + keys.len() + status.len().max(1))
                .max(1);
            let start = scroll_window(cursor, row_count, list_h);

            let mut modal = Modal {
                title,
                counter: if is_new_tab {
                    String::new()
                } else {
                    position(cursor, row_count, list_h)
                },
                min_rows: layout.rows.min(16),
                hint: if is_new_tab {
                    "←→ profile   Enter create   Esc close".to_owned()
                } else {
                    fit_hint(
                        &[
                            "Enter edit",
                            "Space use",
                            "a add",
                            "c check",
                            "s save",
                            "Esc close",
                        ],
                        inner_w,
                    )
                },
                ..Modal::default()
            };

            // Top profile tab bar (matches `/model` provider tabs).
            let mut tab_labels: Vec<String> = store
                .profiles
                .iter()
                .map(|p| {
                    let clean = strip_ansi_and_controls(&p.name, false);
                    if active_name.is_some_and(|a| a.eq_ignore_ascii_case(&p.name)) {
                        format!("✓ {clean}")
                    } else {
                        clean
                    }
                })
                .collect();
            tab_labels.push("+ New profile".to_owned());
            modal
                .rows
                .push(render_tab_bar(&tab_labels, active_tab, inner_w));
            modal.rows.push(String::new());

            if is_new_tab {
                modal.rows.push(crate::canvas::muted(
                    "Create a saved coordinator profile in ~/.typo/agent/coordinators.json.",
                ));
                modal.rows.push(String::new());
                modal
                    .rows
                    .push(modal::choice("+ Create new coordinator profile", true, inner_w));
            } else {
                let prof = &store.profiles[active_tab];
                // Compute aligned name column width (capped so model always has room).
                let name_w = prof
                    .agents
                    .iter()
                    .map(|a| crate::width::visible_width(&strip_ansi_and_controls(&a.name, false)))
                    .max()
                    .unwrap_or(11)
                    .max(11)
                    .min(18)
                    + 2;

                // Build all list rows, then slice by scroll window `[start..start + list_h]`.
                let mut list_rows: Vec<String> = Vec::with_capacity(row_count);

                // Row 0: Coordinator
                {
                    let model = strip_ansi_and_controls(
                        &prof
                            .coordinator
                            .model_ref()
                            .unwrap_or_else(|| "current model".to_owned()),
                        false,
                    );
                    let think = prof
                        .coordinator
                        .thinking
                        .as_deref()
                        .map(|th| format!(" · {}", strip_ansi_and_controls(th, false)))
                        .unwrap_or_default();
                    let label = format!("{}{model}{think}", column("Coordinator", name_w));
                    list_rows.push(modal::choice(&label, cursor == 0, inner_w));
                }

                // Rows 1..=N: Specialist agents
                for (i, spec) in prof.agents.iter().enumerate() {
                    let row_idx = i + 1;
                    let name_clean = strip_ansi_and_controls(&spec.name, false);
                    let right = if let Some(sub) = &spec.delegate_coordinator {
                        format!("sub-coordinator → {}", strip_ansi_and_controls(sub, false))
                    } else {
                        let m = strip_ansi_and_controls(
                            &spec.model_ref().unwrap_or_else(|| "inherit".to_owned()),
                            false,
                        );
                        let tag = if spec.read_only { " · read-only" } else { "" };
                        format!("{m}{tag}")
                    };
                    let label = format!(
                        "{}{right}",
                        column(&clipped_ellipsis(&name_clean, name_w.saturating_sub(2)), name_w)
                    );
                    list_rows.push(modal::choice(&label, cursor == row_idx, inner_w));
                }

                // Last row: + Add specialist
                let add_row = prof.agents.len() + 1;
                list_rows.push(modal::choice(
                    "+ Add specialist agent",
                    cursor == add_row,
                    inner_w,
                ));

                for row in list_rows.into_iter().skip(start).take(list_h) {
                    modal.rows.push(row);
                }

                // Reserved detail + status area at the bottom of the box (always visible at 60x18).
                modal.rows.push(String::new());
                let detail = if cursor == 0 {
                    let tools = prof.coordinator.effective_tools().join(", ");
                    format!("Tools: {tools}")
                } else if cursor <= prof.agents.len() {
                    let spec = &prof.agents[cursor - 1];
                    let when = strip_ansi_and_controls(&spec.when_to_use, false);
                    if when.is_empty() {
                        "When to use: (not set — press Enter to edit)".to_owned()
                    } else {
                        format!("When to use: {when}")
                    }
                } else {
                    "Add a custom specialist (tester, doc-writer, security-auditor)".to_owned()
                };
                modal
                    .rows
                    .push(crate::canvas::muted(&clipped_ellipsis(&detail, inner_w)));

            }
            modal.rows.extend(keys);
            modal.rows.extend(status);

            modal.draw(&mut term)?;
            (term.key()?, list_h)
        };

        status_msg = None;

        match key {
            Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                match settle_unsaved(agent, &mut store, &mut active_tab, &mut dirty) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            Key::Resize => continue,
            Key::Up if !is_new_tab => {
                cursor = (cursor + row_count - 1) % row_count;
            }
            Key::Down if !is_new_tab => {
                cursor = (cursor + 1) % row_count;
            }
            Key::PageUp if !is_new_tab => {
                cursor = cursor.saturating_sub(list_page);
            }
            Key::PageDown if !is_new_tab => {
                cursor = (cursor + list_page).min(row_count.saturating_sub(1));
            }
            Key::Home if !is_new_tab => cursor = 0,
            Key::End if !is_new_tab => cursor = row_count.saturating_sub(1),
            Key::Left | Key::Right | Key::Scope => {
                match settle_unsaved(agent, &mut store, &mut active_tab, &mut dirty) {
                    Ok(true) => {
                        let tabs = store.profiles.len() + 1;
                        let step = if matches!(key, Key::Left) { tabs - 1 } else { 1 };
                        active_tab = (active_tab + step) % tabs;
                        cursor = 0;
                    }
                    Ok(false) => {}
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            Key::Enter if is_new_tab => {
                match add_profile(agent, &mut store) {
                    Ok(Some((tab, name))) => {
                        active_tab = tab;
                        cursor = 0;
                        dirty = false;
                        status_msg = Some((false, format!("Created profile `{name}`.")));
                    }
                    Ok(None) => {}
                    Err(err) => status_msg = Some((true, format!("Could not create profile: {err}"))),
                }
            }
            Key::Enter | Key::Text('e') | Key::Text('a') if !is_new_tab => {
                let before = store.profiles[active_tab].clone();
                let add_row = before.agents.len() + 1;
                let result = if matches!(key, Key::Text('a')) || cursor == add_row {
                    add_specialist_wizard(agent, &before).map(|added| {
                        if let Some(spec) = added {
                            let name = spec.name.clone();
                            store.profiles[active_tab].agents.push(spec);
                            cursor = store.profiles[active_tab].agents.len();
                            status_msg = Some((false, format!("Added specialist `{name}`.")));
                        }
                    })
                } else if cursor == 0 {
                    edit_coordinator_node(agent, &mut store.profiles[active_tab]).map(|_| ())
                } else {
                    let snapshot = store.clone();
                    let names: Vec<String> =
                        snapshot.profiles.iter().map(|p| p.name.clone()).collect();
                    edit_specialist_agent(
                        agent,
                        &snapshot,
                        &mut store.profiles[active_tab],
                        cursor - 1,
                        &names,
                    )
                    .map(|_| ())
                };
                // Compared, not reported: a step that failed may have changed something first.
                dirty |= store.profiles[active_tab] != before;
                if let Err(err) = result {
                    status_msg = Some((true, err.to_string()));
                }
            }
            Key::Text('x') if !is_new_tab => {
                let prof_len = store.profiles[active_tab].agents.len();
                if cursor >= 1 && cursor <= prof_len {
                    let spec_name = store.profiles[active_tab].agents[cursor - 1].name.clone();
                    if confirm(&format!("Remove specialist `{spec_name}`?"))? {
                        store.profiles[active_tab].agents.remove(cursor - 1);
                        dirty = true;
                        status_msg = Some((false, format!("Removed specialist `{spec_name}`.")));
                    }
                } else if cursor == 0 && store.profiles.len() > 1 {
                    let pname = store.profiles[active_tab].name.clone();
                    if let Some(note) = project_scope_note(&store.profiles[active_tab]) {
                        status_msg = Some((true, note));
                    } else if confirm(&format!("Remove coordinator profile `{pname}`?"))? {
                        match CoordinatorStore::delete_profile_user(&pname) {
                            Ok(true) => {
                                agent.reload_coordinators();
                                store = agent.prompt_resources.coordinators.clone();
                                active_tab = 0;
                                cursor = 0;
                                dirty = false;
                                status_msg = Some((false, format!("Removed profile `{pname}`.")));
                            }
                            Ok(false) => {
                                status_msg = Some((
                                    true,
                                    format!("`{pname}` is not saved, so there is nothing to remove."),
                                ));
                            }
                            Err(err) => status_msg = Some((true, err.to_string())),
                        }
                    }
                }
            }
            Key::Text('n') => {
                let added = settle_unsaved(agent, &mut store, &mut active_tab, &mut dirty)
                    .and_then(|go| match go {
                        true => add_profile(agent, &mut store),
                        false => Ok(None),
                    });
                match added {
                    Ok(Some((tab, name))) => {
                        active_tab = tab;
                        cursor = 0;
                        status_msg = Some((false, format!("Created profile `{name}`.")));
                    }
                    Ok(None) => {}
                    Err(err) => status_msg = Some((true, format!("Could not create profile: {err}"))),
                }
            }
            Key::Text('d') if !is_new_tab => {
                match settle_unsaved(agent, &mut store, &mut active_tab, &mut dirty) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(err) => {
                        status_msg = Some((true, err.to_string()));
                        continue;
                    }
                }
                let source = store.profiles[active_tab].clone();
                let suggestion = format!("{}-copy", source.name);
                if let Some(new_name) = provider_setup::prompt_field_with_initial(
                    "Duplicate coordinator profile",
                    &format!("Clone `{}` into a new saved profile", source.name),
                    "e.g. backend, frontend, release",
                    &suggestion,
                    false,
                    false,
                    |v| new_profile_name(&store, v),
                )? {
                    let mut cloned = source;
                    cloned.name = new_name.clone();
                    cloned.scope = "user".to_owned();
                    match save(agent, &cloned) {
                        Ok(()) => {
                            store.profiles.push(cloned);
                            active_tab = store.profiles.len() - 1;
                            status_msg = Some((false, format!("Duplicated as `{new_name}`.")));
                        }
                        Err(err) => status_msg = Some((true, err.to_string())),
                    }
                }
            }
            Key::Text('c') if !is_new_tab => {
                let prof = store.profiles[active_tab].clone();
                let audited = audit_profile(agent, &store, &prof).and_then(|report| {
                    Ok(match show_audit_screen(&report, &prof.name)? {
                        true => report.apply_rewrites(&mut store.profiles[active_tab]),
                        false => 0,
                    })
                });
                match audited {
                    Ok(0) => {}
                    Ok(applied) => {
                        dirty = true;
                        status_msg =
                            Some((false, format!("Applied {applied} rewrite(s). Press s to save.")));
                    }
                    Err(err) => {
                        status_msg = Some((true, format!("Audit failed: {err} (run /model to check provider)")));
                    }
                }
            }
            Key::Text('s') | Key::Sort if !is_new_tab => {
                let prof = store.profiles[active_tab].clone();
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
                        status_msg = Some((false, format!("Saved profile `{}`.", prof.name)));
                    }
                    Err(err) => status_msg = Some((true, err.to_string())),
                }
            }
            Key::Text(' ') | Key::Text('u') if !is_new_tab => {
                let prof = store.profiles[active_tab].clone();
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
                match settle_unsaved(agent, &mut store, &mut active_tab, &mut dirty) {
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

/// Ask for a new profile, save it and give its tab and name.
#[cfg(any(unix, windows))]
fn add_profile(
    agent: &mut Agent,
    store: &mut CoordinatorStore,
) -> Result<Option<(usize, String)>, Error> {
    let Some(profile) = create_new_profile(agent, store, "")? else {
        return Ok(None);
    };
    let name = profile.name.clone();
    save(agent, &profile)?;
    store.profiles.push(profile);
    Ok(Some((store.profiles.len() - 1, name)))
}

#[cfg(any(unix, windows))]
fn create_new_profile(
    agent: &Agent,
    store: &CoordinatorStore,
    initial_name: &str,
) -> Result<Option<CoordinatorProfile>, Error> {
    let Some(name) = provider_setup::prompt_field_with_initial(
        "New coordinator profile",
        "Short profile name (saved in ~/.typo/agent/coordinators.json)",
        "e.g. backend, docs, release",
        initial_name,
        false,
        false,
        |v| new_profile_name(store, v),
    )? else {
        return Ok(None);
    };
    let desc = provider_setup::prompt_field_with_initial(
        "Profile description",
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
        "Add specialist agent",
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

    // Esc cancels cleanly instead of silently falling through.
    let Some((p, m)) = pick_model_for_agent(agent, None, None)? else {
        return Ok(None);
    };

    let Some(when_to_use) = provider_setup::prompt_field_with_initial(
        &format!("When to use `{name}`"),
        "Describe the trigger, phase, or task type for delegating to this agent",
        "e.g. Use after implementation to write and run unit/integration tests.",
        "",
        false,
        false,
        |_| Ok(()),
    )? else {
        return Ok(None);
    };

    // Esc cancels cleanly instead of granting write access.
    let Some(mode_choice) = select_dialog(
        &format!("Tool mode for `{name}`"),
        &[
            "Read-only (read, grep, find, ls)",
            "Coding (read, edit, write, bash, grep, find, ls)",
        ],
    )? else {
        return Ok(None);
    };
    let read_only = mode_choice.starts_with("Read-only");

    let tools = if read_only {
        DEFAULT_READ_ONLY_TOOLS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        DEFAULT_CODING_TOOLS.iter().map(|s| (*s).to_owned()).collect()
    };

    let mut spec = SpecialistAgent {
        name: name.clone(),
        when_to_use,
        provider: Some(p),
        model: Some(m),
        thinking: Some("medium".to_owned()),
        read_only,
        tools,
        instructions: String::new(),
        delegate_coordinator: None,
    };

    if confirm("Use default model to polish this `when to use` description?")? {
        let mut temp_profile = profile.clone();
        temp_profile.agents.push(spec.clone());
        if let Ok(suggestion) = improve_description(agent, &temp_profile, &name)
            && confirm(&format!(
                "Apply improved description?\n  {}\n  ({})",
                suggestion.improved, suggestion.rationale
            ))?
        {
            spec.when_to_use = suggestion.improved;
        }
    }

    Ok(Some(spec))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorTab {
    General,
    Advanced,
}

/// Tabbed floating modal editor for the top-level Coordinator node.
#[cfg(any(unix, windows))]
fn edit_coordinator_node(agent: &Agent, profile: &mut CoordinatorProfile) -> Result<bool, Error> {
    let mut tab = EditorTab::General;
    let mut cursor: usize = 0;
    let mut changed = false;

    loop {
        let row_count = match tab {
            EditorTab::General => 4,
            EditorTab::Advanced => CONFIGURABLE_TOOLS.len() + 1,
        };
        cursor = cursor.min(row_count.saturating_sub(1));

        let (key, list_page) = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;
            let list_h = layout.rows.saturating_sub(4).max(3);
            let start = scroll_window(cursor, row_count, list_h);

            let mut modal = Modal {
                title: format!("Coordinator · {}", strip_ansi_and_controls(&profile.name, false)),
                counter: position(cursor, row_count, list_h),
                min_rows: layout.rows.min(15),
                hint: fit_hint(&["↑↓ move", "←→ tab", "Enter edit", "Esc back"], inner_w),
                ..Modal::default()
            };

            let tabs = vec!["General".to_owned(), "Advanced (Tools)".to_owned()];
            modal.rows.push(render_tab_bar(
                &tabs,
                if tab == EditorTab::General { 0 } else { 1 },
                inner_w,
            ));
            modal.rows.push(String::new());

            let mut rows_buf: Vec<String> = Vec::new();
            match tab {
                EditorTab::General => {
                    let model = strip_ansi_and_controls(
                        &profile
                            .coordinator
                            .model_ref()
                            .unwrap_or_else(|| "(current model)".to_owned()),
                        false,
                    );
                    let think = strip_ansi_and_controls(
                        profile.coordinator.thinking.as_deref().unwrap_or("(inherit)"),
                        false,
                    );
                    let desc = if profile.description.is_empty() {
                        "(none)".to_owned()
                    } else {
                        strip_ansi_and_controls(&profile.description, false)
                    };
                    let instr = if profile.coordinator.instructions.is_empty() {
                        "(none)".to_owned()
                    } else {
                        strip_ansi_and_controls(&profile.coordinator.instructions, false)
                    };
                    let items = [
                        ("Model", model),
                        ("Thinking", think),
                        ("Summary", desc),
                        ("Instructions", instr),
                    ];
                    for (i, (label, val)) in items.iter().enumerate() {
                        let text = format!("{}{val}", column(label, 14));
                        rows_buf.push(modal::choice(&text, cursor == i, inner_w));
                    }
                }
                EditorTab::Advanced => {
                    modal.rows.push(crate::canvas::muted(&clipped_ellipsis(
                        "Built-in tools (subagent, messaging, todo stay enabled):",
                        inner_w,
                    )));
                    let eff = profile.coordinator.effective_tools();
                    for (i, tool) in CONFIGURABLE_TOOLS.iter().enumerate() {
                        let checked = if eff.iter().any(|t| t == tool) { "[x]" } else { "[ ]" };
                        rows_buf.push(modal::choice(&format!("{checked} {tool}"), cursor == i, inner_w));
                    }
                    let reset_idx = CONFIGURABLE_TOOLS.len();
                    rows_buf.push(modal::choice(
                        "Reset to default read/search tools (read, grep, find, ls)",
                        cursor == reset_idx,
                        inner_w,
                    ));
                }
            }

            for row in rows_buf.into_iter().skip(start).take(list_h) {
                modal.rows.push(row);
            }

            modal.draw(&mut term)?;
            (term.key()?, list_h)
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
            Key::PageUp => cursor = cursor.saturating_sub(list_page),
            Key::PageDown => cursor = (cursor + list_page).min(row_count.saturating_sub(1)),
            Key::Home => cursor = 0,
            Key::End => cursor = row_count.saturating_sub(1),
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
                            "Profile summary",
                            "Short description shown in /coordinator",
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
                            "Coordinator instructions",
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

/// Tabbed floating modal editor for a specialist agent.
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
        let row_count = match tab {
            EditorTab::General => 6,
            EditorTab::Advanced => 2 + CONFIGURABLE_TOOLS.len(),
        };
        cursor = cursor.min(row_count.saturating_sub(1));

        let (key, list_page) = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;
            let spec = &profile.agents[spec_idx];
            let list_h = layout.rows.saturating_sub(4).max(3);
            let start = scroll_window(cursor, row_count, list_h);

            let mut modal = Modal {
                title: format!("Specialist · {}", strip_ansi_and_controls(&spec.name, false)),
                counter: position(cursor, row_count, list_h),
                min_rows: layout.rows.min(16),
                hint: fit_hint(&["↑↓ move", "←→ tab", "Enter edit", "Esc back"], inner_w),
                ..Modal::default()
            };

            let tabs = vec!["General".to_owned(), "Advanced (Tools)".to_owned()];
            modal.rows.push(render_tab_bar(
                &tabs,
                if tab == EditorTab::General { 0 } else { 1 },
                inner_w,
            ));
            modal.rows.push(String::new());

            let mut rows_buf: Vec<String> = Vec::new();
            match tab {
                EditorTab::General => {
                    let model = strip_ansi_and_controls(
                        &spec
                            .model_ref()
                            .unwrap_or_else(|| "(inherit coordinator model)".to_owned()),
                        false,
                    );
                    let think = strip_ansi_and_controls(
                        spec.thinking.as_deref().unwrap_or("(inherit)"),
                        false,
                    );
                    let when = if spec.when_to_use.is_empty() {
                        "(empty — add a routing trigger)".to_owned()
                    } else {
                        strip_ansi_and_controls(&spec.when_to_use, false)
                    };
                    let instr = if spec.instructions.is_empty() {
                        "(none)".to_owned()
                    } else {
                        strip_ansi_and_controls(&spec.instructions, false)
                    };
                    let items = [
                        ("Name", strip_ansi_and_controls(&spec.name, false)),
                        ("Model", model),
                        ("Thinking", think),
                        ("When to use", when),
                        ("AI polish", "Improve `when to use` with default model".to_owned()),
                        ("Instructions", instr),
                    ];
                    for (i, (label, val)) in items.iter().enumerate() {
                        let text = format!("{}{val}", column(label, 14));
                        rows_buf.push(modal::choice(&text, cursor == i, inner_w));
                    }
                }
                EditorTab::Advanced => {
                    let ro_check = if spec.read_only { "[x]" } else { "[ ]" };
                    let sub_label = strip_ansi_and_controls(
                        spec.delegate_coordinator
                            .as_deref()
                            .unwrap_or("Off (leaf specialist)"),
                        false,
                    );
                    rows_buf.push(modal::choice(
                        &format!("{ro_check} Read-only mode (disallows edit/write/bash)"),
                        cursor == 0,
                        inner_w,
                    ));
                    rows_buf.push(modal::choice(
                        &format!("Sub-coordinator: {sub_label}"),
                        cursor == 1,
                        inner_w,
                    ));
                    let eff = spec.effective_tools();
                    for (i, tool) in CONFIGURABLE_TOOLS.iter().enumerate() {
                        let row = 2 + i;
                        let checked = if eff.iter().any(|t| t == tool) { "[x]" } else { "[ ]" };
                        let note = if spec.read_only && MUTATING_TOOLS.contains(tool) {
                            " (blocked while read-only)"
                        } else {
                            ""
                        };
                        rows_buf.push(modal::choice(
                            &format!("{checked} {tool}{note}"),
                            cursor == row,
                            inner_w,
                        ));
                    }
                }
            }

            for row in rows_buf.into_iter().skip(start).take(list_h) {
                modal.rows.push(row);
            }

            if let Some((is_err, msg)) = &status_msg {
                let clean = strip_ansi_and_controls(msg, false);
                modal.rows.push(if *is_err {
                    crate::canvas::error(&clipped_ellipsis(&clean, inner_w))
                } else {
                    crate::canvas::success(&clipped_ellipsis(&clean, inner_w))
                });
            }

            modal.draw(&mut term)?;
            (term.key()?, list_h)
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
            Key::PageUp => cursor = cursor.saturating_sub(list_page),
            Key::PageDown => cursor = (cursor + list_page).min(row_count.saturating_sub(1)),
            Key::Home => cursor = 0,
            Key::End => cursor = row_count.saturating_sub(1),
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
                            "Specialist name",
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
                                status_msg = Some((
                                    true,
                                    format!("AI polish failed: {err} (check /model)"),
                                ));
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
                        if let Some(choice) =
                            select_dialog("Nested sub-coordinator (advanced)", &refs)?
                            && let Some(pos) = options.iter().position(|o| o == &choice)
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

/// The audit's findings and proposed rewrites in full, wrapped to `inner_w`.
fn audit_lines(report: &AuditReport, inner_w: usize) -> Vec<String> {
    let mut all_rows: Vec<String> = Vec::new();
    let summary = strip_ansi_and_controls(
        &format!("Checked by {} — {}", report.model_used, report.summary),
        false,
    );
    for line in crate::wrap::wrap_text_with_ansi(&summary, inner_w) {
        all_rows.push(crate::canvas::muted(&line));
    }
    all_rows.push(String::new());

    if report.issues.is_empty() {
        all_rows.push(crate::canvas::success(
            "✓ No conflicts or clarity issues detected.",
        ));
    } else {
        for issue in &report.issues {
            let who = if issue.agents.is_empty() {
                String::new()
            } else {
                format!("[{}] ", issue.agents.join(", "))
            };
            let text = strip_ansi_and_controls(
                &format!("{} {who}{}", issue.severity.label(), issue.message),
                false,
            );
            for line in crate::wrap::wrap_text_with_ansi(&text, inner_w) {
                all_rows.push(match issue.severity {
                    Severity::Error => crate::canvas::error(&line),
                    Severity::Warning => crate::canvas::warning(&line),
                    Severity::Info => crate::canvas::muted(&line),
                });
            }
            if let Some(sug) = &issue.suggestion {
                let clean = strip_ansi_and_controls(&format!("  → {sug}"), false);
                for line in crate::wrap::wrap_text_with_ansi(&clean, inner_w) {
                    all_rows.push(crate::canvas::dim(&line));
                }
            }
        }
    }

    if !report.rewrites.is_empty() {
        all_rows.push(String::new());
        all_rows.push(crate::canvas::bold_accent(&format!(
            "Proposed rewrites ({}):",
            report.rewrites.len()
        )));
        for rw in &report.rewrites {
            let text = strip_ansi_and_controls(
                &format!("  • {}.{} → {}", rw.agent, rw.field.label(), rw.value),
                false,
            );
            for line in crate::wrap::wrap_text_with_ansi(&text, inner_w) {
                all_rows.push(crate::canvas::accent(&line));
            }
        }
    }
    all_rows
}

#[cfg(any(unix, windows))]
fn show_audit_screen(report: &AuditReport, profile_name: &str) -> Result<bool, Error> {
    let mut scroll = 0usize;
    let mut seen_end = false;
    loop {
        let (key, max_scroll, page) = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let all_rows = audit_lines(report, inner_w);

            let visible = layout.rows.max(3);
            let max_s = all_rows.len().saturating_sub(visible);
            scroll = scroll.min(max_s);
            seen_end |= scroll == max_s;

            let mut modal = Modal {
                title: format!(
                    "Coordinator audit · {}",
                    strip_ansi_and_controls(profile_name, false)
                ),
                counter: position(scroll, all_rows.len(), visible),
                min_rows: layout.rows.min(16),
                hint: if report.rewrites.is_empty() {
                    fit_hint(&["↑↓ scroll", "Esc close"], inner_w)
                } else {
                    fit_hint(&["↑↓ scroll", "Enter apply", "Esc close"], inner_w)
                },
                ..Modal::default()
            };
            modal.rows = all_rows.into_iter().skip(scroll).take(visible).collect();
            modal.draw(&mut term)?;
            (term.key()?, max_s, visible.saturating_sub(1).max(1))
        };

        match key {
            Key::Resize => continue,
            Key::Up => scroll = scroll.saturating_sub(1),
            Key::Down => scroll = (scroll + 1).min(max_scroll),
            Key::PageUp => scroll = scroll.saturating_sub(page),
            Key::PageDown => scroll = (scroll + page).min(max_scroll),
            Key::Home => scroll = 0,
            Key::End => scroll = max_scroll,
            // Nothing is applied that has not been on screen.
            Key::Text('a') | Key::Enter if !report.rewrites.is_empty() => {
                if seen_end {
                    return Ok(true);
                }
                scroll = (scroll + page).min(max_scroll);
            }
            Key::Enter | Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                return Ok(false);
            }
            _ => {}
        }
    }
}

/// Join footer hint items with 3 spaces, dropping middle items when narrow so
/// the last item (`Esc close` / `Esc back`) always fits and follows `modal.rs` rules.
fn fit_hint(items: &[&str], width: usize) -> String {
    if items.is_empty() {
        return String::new();
    }
    let full = items.join("   ");
    if crate::width::visible_width(&full) <= width {
        return full;
    }
    let last = *items.last().unwrap();
    let mut kept: Vec<&str> = Vec::new();
    for &item in &items[..items.len() - 1] {
        let mut trial = kept.clone();
        trial.push(item);
        trial.push(last);
        if crate::width::visible_width(&trial.join("   ")) <= width {
            kept.push(item);
        }
    }
    kept.push(last);
    kept.join("   ")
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
    use unicode_width::UnicodeWidthStr as _;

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
        let items = ["Enter edit", "Space use", "a add", "c check", "s save", "Esc close"];
        let hint = fit_hint(&items, 40);
        assert!(hint.width() <= 40 && hint.ends_with("Esc close"), "{hint}");
        for cursor in 0..30 {
            let start = scroll_window(cursor, 30, 8);
            assert!((start..start + 8).contains(&cursor) && start + 8 <= 30, "{cursor}: {start}");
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
