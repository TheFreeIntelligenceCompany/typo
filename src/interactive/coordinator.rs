//! Interactive `/coordinator` TUI manager for configuring, auditing, saving,
//! and activating Coordinator Mode profiles.
//!
//! Uses Typo's standard centered floating [`crate::modal::Modal`] and
//! [`crate::modal::Layout`], matching `/model`, `/settings`, and `/panel`, and
//! reuses `session_picker::select_model`, `select_thinking`, `select_dialog`,
//! `confirm`, and `provider_setup::prompt_field_with_initial`.

use super::{Agent, Error, Events, emit_notice, provider_setup};
use crate::{
    coordinator::{
        CONFIGURABLE_TOOLS, CoordinatorProfile, CoordinatorStore, DEFAULT_CODING_TOOLS,
        DEFAULT_COORDINATOR_TOOLS, DEFAULT_READ_ONLY_TOOLS, MUTATING_TOOLS, Severity,
        SpecialistAgent,
        audit::{AuditReport, audit_profile, improve_description},
    },
    modal::{Layout, Modal},
    session_picker::{
        self, ModelPick, clipped_ellipsis, column, confirm, select_dialog, select_thinking,
    },
    terminal::{Key, Mode, Terminal},
};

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
            let store = agent.prompt_resources.coordinators.clone();
            let Some(new_profile) = create_new_profile(agent, &store, rest)? else {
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

/// Render a `/model`-style tab bar (`[ Active ]  Inactive  + New`).
fn render_tab_bar(labels: &[String], active: usize, inner_w: usize) -> String {
    let mut bar = String::new();
    let mut used = 0usize;
    for (idx, lbl) in labels.iter().enumerate() {
        let chip = if idx == active {
            format!("[ {} ]", clipped_ellipsis(lbl, inner_w.saturating_sub(8)))
        } else {
            format!(" {lbl} ")
        };
        let cw = crate::width::visible_width(&chip);
        if used > 0 && used + 1 + cw > inner_w {
            break;
        }
        if used > 0 {
            bar.push(' ');
            used += 1;
        }
        if idx == active {
            bar.push_str(&crate::canvas::selected_row(&chip));
        } else {
            bar.push_str(&crate::canvas::muted(&chip));
        }
        used += cw;
    }
    bar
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
    let mut status_msg: Option<(bool, String)> = None;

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

        let key = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let active_name = agent
                .active_coordinator
                .as_ref()
                .map(|c| c.name.as_str());

            let title = match active_name {
                Some(name) => format!("Coordinator · active: {name}"),
                None => "Coordinator".to_owned(),
            };
            let mut modal = Modal {
                title,
                counter: if store.profiles.len() > 1 && !is_new_tab {
                    format!("({}/{})", active_tab + 1, store.profiles.len())
                } else {
                    String::new()
                },
                min_rows: layout.rows.min(16),
                hint: if is_new_tab {
                    "←→ profile   Enter create   Esc close".to_owned()
                } else {
                    fit_hint(
                        &[
                            "↑↓ move",
                            "←→ profile",
                            "Enter edit",
                            "Space activate",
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
                    if active_name.is_some_and(|a| a.eq_ignore_ascii_case(&p.name)) {
                        format!("● {}", p.name)
                    } else {
                        p.name.clone()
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
                    "Create a new saved coordinator profile in ~/.typo/agent/coordinators.json.",
                ));
                modal.rows.push(String::new());
                modal
                    .rows
                    .push(crate::canvas::selected_row("→ + Create new coordinator profile"));
            } else {
                let prof = &store.profiles[active_tab];
                if !prof.description.is_empty() {
                    modal
                        .rows
                        .push(crate::canvas::muted(&clipped_ellipsis(&prof.description, inner_w)));
                    modal.rows.push(String::new());
                }

                // Compute aligned name column width.
                let name_w = prof
                    .agents
                    .iter()
                    .map(|a| crate::width::visible_width(&a.name))
                    .max()
                    .unwrap_or(11)
                    .max(11)
                    .min(20)
                    + 2;

                // Row 0: Coordinator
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
                        .map(|th| format!(" · {th}"))
                        .unwrap_or_default();
                    let right = format!("{model}{think}");
                    let line = format!("{mark}{}{right}", column("Coordinator", name_w));
                    if cursor == 0 {
                        modal.rows.push(crate::canvas::selected_row(&line));
                    } else {
                        modal.rows.push(format!(
                            "{mark}{} {}",
                            crate::canvas::bold_accent(&column("Coordinator", name_w)),
                            crate::canvas::muted(&right)
                        ));
                    }
                }

                // Rows 1..=N: Specialist agents
                for (i, spec) in prof.agents.iter().enumerate() {
                    let row_idx = i + 1;
                    let mark = if cursor == row_idx { "→ " } else { "  " };
                    let right = if let Some(sub) = &spec.delegate_coordinator {
                        format!("sub-coordinator → {sub}")
                    } else {
                        let m = spec.model_ref().unwrap_or_else(|| "inherit".to_owned());
                        let tag = if spec.read_only { " · read-only" } else { "" };
                        format!("{m}{tag}")
                    };
                    let name_col = column(&spec.name, name_w);
                    if cursor == row_idx {
                        modal
                            .rows
                            .push(crate::canvas::selected_row(&format!("{mark}{name_col}{right}")));
                    } else {
                        modal.rows.push(format!(
                            "{mark}{name_col}{}",
                            crate::canvas::muted(&right)
                        ));
                    }
                }

                // Last row: + Add specialist
                let add_row = prof.agents.len() + 1;
                let add_line = format!(
                    "{}+ Add specialist agent",
                    if cursor == add_row { "→ " } else { "  " }
                );
                if cursor == add_row {
                    modal.rows.push(crate::canvas::selected_row(&add_line));
                } else {
                    modal.rows.push(crate::canvas::accent(&add_line));
                }

                // Bottom detail preview of the highlighted item (matches `/settings` & `/model`).
                modal.rows.push(String::new());
                let detail = if cursor == 0 {
                    let tools = prof.coordinator.effective_tools().join(", ");
                    format!("Tools: {tools}   (d duplicate · x delete · o off)")
                } else if cursor <= prof.agents.len() {
                    let spec = &prof.agents[cursor - 1];
                    if spec.when_to_use.is_empty() {
                        "When to use: (not set — press Enter to edit)".to_owned()
                    } else {
                        format!("When to use: {}", spec.when_to_use)
                    }
                } else {
                    "Add a custom specialist (e.g. tester, doc-writer, security-auditor)".to_owned()
                };
                for wrapped in crate::wrap::wrap_text_with_ansi(&detail, inner_w)
                    .into_iter()
                    .take(2)
                {
                    modal.rows.push(crate::canvas::muted(&wrapped));
                }

                if let Some((is_err, msg)) = &status_msg {
                    modal.rows.push(if *is_err {
                        crate::canvas::error(msg)
                    } else {
                        crate::canvas::success(msg)
                    });
                } else if dirty {
                    modal.rows.push(crate::canvas::warning(
                        "Unsaved changes — press s to save or Space to save & activate",
                    ));
                }
            }

            modal.draw(&mut term)?;
            term.key()?
        };

        status_msg = None;

        match key {
            Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                if dirty && !is_new_tab && confirm("Save unsaved coordinator profile changes?")? {
                    let prof = &store.profiles[active_tab];
                    CoordinatorStore::save_profile_user(prof, false)?;
                    agent.reload_coordinators();
                }
                crate::modal::closed();
                return Ok(());
            }
            Key::Resize => continue,
            Key::Up if !is_new_tab => {
                cursor = (cursor + row_count - 1) % row_count;
            }
            Key::Down if !is_new_tab => {
                cursor = (cursor + 1) % row_count;
            }
            Key::Left => {
                if dirty && !is_new_tab {
                    if confirm("Save changes before switching profiles?")? {
                        CoordinatorStore::save_profile_user(&store.profiles[active_tab], false)?;
                        agent.reload_coordinators();
                    } else {
                        store = agent.prompt_resources.coordinators.clone();
                    }
                    dirty = false;
                }
                active_tab = (active_tab + tab_count - 1) % tab_count;
                cursor = 0;
            }
            Key::Right | Key::Scope => {
                if dirty && !is_new_tab {
                    if confirm("Save changes before switching profiles?")? {
                        CoordinatorStore::save_profile_user(&store.profiles[active_tab], false)?;
                        agent.reload_coordinators();
                    } else {
                        store = agent.prompt_resources.coordinators.clone();
                    }
                    dirty = false;
                }
                active_tab = (active_tab + 1) % tab_count;
                cursor = 0;
            }
            Key::Enter if is_new_tab => {
                if let Some(new_prof) = create_new_profile(agent, &store, "")? {
                    CoordinatorStore::save_profile_user(&new_prof, false)?;
                    store.profiles.push(new_prof);
                    active_tab = store.profiles.len() - 1;
                    cursor = 0;
                    dirty = false;
                    agent.reload_coordinators();
                    status_msg = Some((false, "Created new coordinator profile.".to_owned()));
                }
            }
            Key::Enter | Key::Text('e') if !is_new_tab => {
                let add_row = store.profiles[active_tab].agents.len() + 1;
                if cursor == 0 {
                    if edit_coordinator_node(agent, &mut store.profiles[active_tab])? {
                        dirty = true;
                    }
                } else if cursor == add_row {
                    if let Some(new_spec) =
                        add_specialist_wizard(agent, &store.profiles[active_tab])?
                    {
                        store.profiles[active_tab].agents.push(new_spec);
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
                    if edit_specialist_agent(
                        agent,
                        &store_snapshot,
                        &mut store.profiles[active_tab],
                        spec_idx,
                        &all_profiles,
                    )? {
                        dirty = true;
                    }
                }
            }
            Key::Text('a') if !is_new_tab => {
                if let Some(new_spec) = add_specialist_wizard(agent, &store.profiles[active_tab])? {
                    store.profiles[active_tab].agents.push(new_spec);
                    cursor = store.profiles[active_tab].agents.len();
                    dirty = true;
                }
            }
            Key::Text('x') if !is_new_tab => {
                let prof_len = store.profiles[active_tab].agents.len();
                if cursor >= 1 && cursor <= prof_len {
                    let spec_name = store.profiles[active_tab].agents[cursor - 1].name.clone();
                    if confirm(&format!("Remove specialist `{spec_name}`?"))? {
                        store.profiles[active_tab].agents.remove(cursor - 1);
                        dirty = true;
                        status_msg = Some((false, format!("Removed `{spec_name}`.")));
                    }
                } else if cursor == 0 && store.profiles.len() > 1 {
                    let pname = store.profiles[active_tab].name.clone();
                    if confirm(&format!("Delete coordinator profile `{pname}`?"))? {
                        let _ = CoordinatorStore::delete_profile_user(&pname)?;
                        store.profiles.remove(active_tab);
                        agent.reload_coordinators();
                        dirty = false;
                        status_msg = Some((false, format!("Deleted profile `{pname}`.")));
                    }
                }
            }
            Key::Text('n') => {
                if let Some(new_prof) = create_new_profile(agent, &store, "")? {
                    CoordinatorStore::save_profile_user(&new_prof, false)?;
                    store.profiles.push(new_prof);
                    active_tab = store.profiles.len() - 1;
                    cursor = 0;
                    dirty = false;
                    agent.reload_coordinators();
                    status_msg = Some((false, "Created new coordinator profile.".to_owned()));
                }
            }
            Key::Text('d') if !is_new_tab => {
                let source = store.profiles[active_tab].clone();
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
                    active_tab = store.profiles.len() - 1;
                    dirty = false;
                    agent.reload_coordinators();
                    status_msg = Some((false, "Duplicated profile.".to_owned()));
                }
            }
            Key::Text('c') if !is_new_tab => {
                let prof = store.profiles[active_tab].clone();
                match audit_profile(agent, &store, &prof) {
                    Ok(report) => {
                        if show_audit_screen(&report, &prof.name)? {
                            let applied = report.apply_rewrites(&mut store.profiles[active_tab]);
                            if applied > 0 {
                                dirty = true;
                                status_msg = Some((
                                    false,
                                    format!("Applied {applied} rewrite(s). Press s to save."),
                                ));
                            }
                        }
                    }
                    Err(err) => {
                        status_msg = Some((true, format!("Audit failed: {err}")));
                    }
                }
            }
            Key::Text('s') | Key::Sort if !is_new_tab => {
                let prof = &mut store.profiles[active_tab];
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
                status_msg = Some((false, format!("Saved `{}`.", prof.name)));
            }
            Key::Text(' ') | Key::Text('u') if !is_new_tab => {
                let prof = store.profiles[active_tab].clone();
                if dirty {
                    CoordinatorStore::save_profile_user(&prof, false)?;
                    agent.reload_coordinators();
                }
                let activated = agent.set_active_coordinator_profile(Some(prof), Some(sink))?;
                crate::modal::closed();
                if let Some(p) = activated {
                    emit_notice(fullscreen, activation_notice(&p));
                }
                return Ok(());
            }
            Key::Text('o') => {
                agent.set_active_coordinator(None, Some(sink))?;
                crate::modal::closed();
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
fn create_new_profile(
    agent: &Agent,
    store: &CoordinatorStore,
    initial_name: &str,
) -> Result<Option<CoordinatorProfile>, Error> {
    let Some(name) = provider_setup::prompt_field_with_initial(
        "New Coordinator Profile",
        "Short profile name (saved in ~/.typo/agent/coordinators.json)",
        "e.g. backend, docs, release",
        initial_name,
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

    let Some(when_to_use) = provider_setup::prompt_field_with_initial(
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
        DEFAULT_READ_ONLY_TOOLS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        DEFAULT_CODING_TOOLS.iter().map(|s| (*s).to_owned()).collect()
    };

    let mut spec = SpecialistAgent {
        name: name.clone(),
        when_to_use,
        provider,
        model,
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

        let key = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let mut modal = Modal {
                title: format!("Coordinator · {}", profile.name),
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

            match tab {
                EditorTab::General => {
                    let model = profile
                        .coordinator
                        .model_ref()
                        .unwrap_or_else(|| "(current model)".to_owned());
                    let think = profile.coordinator.thinking.as_deref().unwrap_or("(inherit)");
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
                        ("Model", model.as_str()),
                        ("Thinking", think),
                        ("Summary", desc),
                        ("Instructions", instr),
                    ];
                    for (i, (label, val)) in items.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let col = column(label, 16);
                        if cursor == i {
                            modal
                                .rows
                                .push(crate::canvas::selected_row(&format!("{mark}{col}{val}")));
                        } else {
                            modal
                                .rows
                                .push(format!("{mark}{col}{}", crate::canvas::muted(val)));
                        }
                    }
                }
                EditorTab::Advanced => {
                    modal.rows.push(crate::canvas::muted(
                        "Built-in tools (subagent, messaging, and todo stay enabled):",
                    ));
                    modal.rows.push(String::new());
                    let eff = profile.coordinator.effective_tools();
                    for (i, tool) in CONFIGURABLE_TOOLS.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let checked = if eff.iter().any(|t| t == tool) { "[x]" } else { "[ ]" };
                        let line = format!("{mark}{checked} {tool}");
                        if cursor == i {
                            modal.rows.push(crate::canvas::selected_row(&line));
                        } else {
                            modal.rows.push(line);
                        }
                    }
                    let reset_idx = CONFIGURABLE_TOOLS.len();
                    let line = format!(
                        "{}Reset to default read/search tools (read, grep, find, ls)",
                        if cursor == reset_idx { "→ " } else { "  " }
                    );
                    if cursor == reset_idx {
                        modal.rows.push(crate::canvas::selected_row(&line));
                    } else {
                        modal.rows.push(crate::canvas::muted(&line));
                    }
                }
            }

            modal.draw(&mut term)?;
            term.key()?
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

        let key = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;
            let spec = &profile.agents[spec_idx];

            let mut modal = Modal {
                title: format!("Specialist · {}", spec.name),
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
                        ("Name", spec.name.as_str()),
                        ("Model", model.as_str()),
                        ("Thinking", think),
                        ("When to use", when),
                        ("AI polish", "Improve `when to use` with default model"),
                        ("Instructions", instr),
                    ];
                    for (i, (label, val)) in items.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let col = column(label, 16);
                        if cursor == i {
                            modal
                                .rows
                                .push(crate::canvas::selected_row(&format!("{mark}{col}{val}")));
                        } else if i == 4 {
                            modal
                                .rows
                                .push(format!("{mark}{col}{}", crate::canvas::accent(val)));
                        } else {
                            modal
                                .rows
                                .push(format!("{mark}{col}{}", crate::canvas::muted(val)));
                        }
                    }
                }
                EditorTab::Advanced => {
                    let ro_check = if spec.read_only { "[x]" } else { "[ ]" };
                    let sub_label = spec
                        .delegate_coordinator
                        .as_deref()
                        .unwrap_or("Off (leaf specialist)");
                    let top_items = [
                        format!("{ro_check} Read-only mode (disallows edit/write/bash)"),
                        format!("Sub-coordinator: {sub_label}"),
                    ];
                    for (i, item) in top_items.iter().enumerate() {
                        let mark = if cursor == i { "→ " } else { "  " };
                        let line = format!("{mark}{item}");
                        if cursor == i {
                            modal.rows.push(crate::canvas::selected_row(&line));
                        } else {
                            modal.rows.push(line);
                        }
                    }
                    modal.rows.push(String::new());
                    modal.rows.push(crate::canvas::muted("Allowed built-in tools:"));
                    let eff = spec.effective_tools();
                    for (i, tool) in CONFIGURABLE_TOOLS.iter().enumerate() {
                        let row = 2 + i;
                        let mark = if cursor == row { "→ " } else { "  " };
                        let checked = if eff.iter().any(|t| t == tool) { "[x]" } else { "[ ]" };
                        let note = if spec.read_only && MUTATING_TOOLS.contains(tool) {
                            " (blocked while read-only)"
                        } else {
                            ""
                        };
                        let line = format!("{mark}{checked} {tool}{note}");
                        if cursor == row {
                            modal.rows.push(crate::canvas::selected_row(&line));
                        } else {
                            modal.rows.push(line);
                        }
                    }
                }
            }

            if let Some((is_err, msg)) = &status_msg {
                modal.rows.push(String::new());
                modal.rows.push(if *is_err {
                    crate::canvas::error(msg)
                } else {
                    crate::canvas::success(msg)
                });
            }

            modal.draw(&mut term)?;
            term.key()?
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
                            "Nested Sub-Coordinator (Advanced)",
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
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let mut modal = Modal {
                title: format!("Coordinator Audit · {profile_name}"),
                min_rows: layout.rows.min(16),
                hint: if report.rewrites.is_empty() {
                    "Esc close".to_owned()
                } else {
                    "Enter apply   Esc close".to_owned()
                },
                ..Modal::default()
            };

            modal.rows.push(crate::canvas::muted(&format!(
                "Checked by {} — {}",
                report.model_used, report.summary
            )));
            modal.rows.push(String::new());

            if report.issues.is_empty() {
                modal
                    .rows
                    .push(crate::canvas::success("✓ No conflicts or clarity issues detected."));
            } else {
                for issue in &report.issues {
                    let who = if issue.agents.is_empty() {
                        String::new()
                    } else {
                        format!("[{}] ", issue.agents.join(", "))
                    };
                    let text = format!("{} {who}{}", issue.severity.label(), issue.message);
                    for line in crate::wrap::wrap_text_with_ansi(&text, inner_w) {
                        modal.rows.push(match issue.severity {
                            Severity::Error => crate::canvas::error(&line),
                            Severity::Warning => crate::canvas::warning(&line),
                            Severity::Info => crate::canvas::muted(&line),
                        });
                    }
                    if let Some(sug) = &issue.suggestion {
                        for line in crate::wrap::wrap_text_with_ansi(&format!("  → {sug}"), inner_w)
                        {
                            modal.rows.push(crate::canvas::dim(&line));
                        }
                    }
                }
            }

            if !report.rewrites.is_empty() {
                modal.rows.push(String::new());
                modal.rows.push(crate::canvas::bold_accent(&format!(
                    "Proposed rewrites ({}):",
                    report.rewrites.len()
                )));
                for rw in &report.rewrites {
                    let text = format!("  • {}.{} → {}", rw.agent, rw.field.label(), rw.value);
                    for line in crate::wrap::wrap_text_with_ansi(&text, inner_w) {
                        modal.rows.push(crate::canvas::accent(&line));
                    }
                }
            }

            modal.draw(&mut term)?;
            term.key()?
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

/// Reuse the exact tabbed provider + fuzzy model picker from `/model`,
/// refreshing live provider catalogs from the API first so newly released
/// models (e.g. Opus 5.6 / Sonnet 5.6) are always included.
#[cfg(any(unix, windows))]
fn pick_model_for_agent(
    agent: &Agent,
    current_provider: Option<&str>,
    current_model: Option<&str>,
) -> Result<Option<(String, String)>, Error> {
    let cancel = crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(10));
    let _ = crate::catalog::refresh_providers_with_counts(
        None,
        true,
        &agent.prompt_resources.providers,
        &cancel,
        agent
            .connection
            .as_ref()
            .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider)),
    );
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
