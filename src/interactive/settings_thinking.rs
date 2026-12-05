//! Pi 1.0.0's two-step per-model thinking-level submenu.
//!
//! The persisted key is the exact `provider/modelId` reference. Selecting a
//! level applies it to the current session immediately when the edited model is
//! active; clearing it restores the global default the same way.
use super::{Agent, Error, Events};
use crate::session_picker::filter_score;
use crate::terminal::{Key, Terminal};
use json::{JsonValue as Value, object};
use std::io::Write;

struct ModelChoice {
    key: String,
    model: Value,
    label: String,
}

fn model_key(model: &Value) -> Option<String> {
    Some(format!(
        "{}/{}",
        model["provider"].as_str()?,
        model["id"].as_str()?
    ))
}

fn session_settings(agent: &Agent) -> Value {
    agent
        .extension_commands()
        .settings_snapshot()
        .map_or_else(Value::new_object, |snapshot| {
            crate::resources::merge_settings(&snapshot.global, &snapshot.project)
        })
}

pub(super) fn summary(agent: &Agent) -> String {
    match session_settings(agent)["modelThinkingLevels"]
        .entries()
        .count()
    {
        0 => "none".into(),
        count => format!("{count} configured"),
    }
}

fn save_override(key: &str, level: Option<&str>) -> Result<Value, Error> {
    crate::resources::update_global_settings(|settings| {
        if let Some(level) = level {
            if !settings["modelThinkingLevels"].is_object() {
                settings["modelThinkingLevels"] = object! {};
            }
            settings["modelThinkingLevels"][key] = level.into();
        } else if settings["modelThinkingLevels"].is_object() {
            settings["modelThinkingLevels"].remove(key);
            if settings["modelThinkingLevels"].is_empty() {
                settings.remove("modelThinkingLevels");
            }
        }
        Ok(())
    })
}

fn apply_to_session(
    agent: &mut Agent,
    sink: &Events,
    key: &str,
    level: Option<&str>,
    global_default: &str,
) -> Result<(), Error> {
    let current = agent
        .connection
        .as_ref()
        .map(|connection| format!("{}/{}", connection.provider, connection.model));
    if current.as_deref() != Some(key) {
        return Ok(());
    }
    if let Some(connection) = &mut agent.connection {
        connection.model_default_thinking = level.map(str::to_owned);
    }
    let level = level.unwrap_or(global_default);
    if let Some(event) = agent.set_thinking(level)? {
        agent.session_event(event, sink)?;
    }
    Ok(())
}

fn apply_choice(
    agent: &mut Agent,
    sink: &Events,
    choice: &ModelChoice,
    level: Option<&str>,
    overrides: &mut Value,
    global_default: &str,
) -> Result<(), Error> {
    let saved = save_override(&choice.key, level)?;
    agent
        .extension_commands()
        .settings_changed(saved, &[&["modelThinkingLevels"]])?;
    if let Some(level) = level {
        overrides[&choice.key] = level.into();
    } else {
        overrides.remove(&choice.key);
    }
    apply_to_session(agent, sink, &choice.key, level, global_default)
}

fn filtered_models<'a>(
    models: &'a [ModelChoice],
    overrides: &Value,
    query: &str,
) -> Vec<(usize, &'a ModelChoice)> {
    let mut visible: Vec<_> = models
        .iter()
        .enumerate()
        .filter_map(|(index, choice)| {
            let search = format!(
                "{} {}",
                choice.label,
                overrides[&choice.key].as_str().unwrap_or("")
            );
            Some((index, filter_score(query, &search)?))
        })
        .collect();
    visible.sort_by_key(|(_, score)| *score);
    visible
        .into_iter()
        .map(|(index, _)| (index, &models[index]))
        .collect()
}

fn draw_models(
    term: &mut Terminal,
    visible: &[(usize, &ModelChoice)],
    overrides: &Value,
    query: &str,
    cursor: usize,
    empty_catalog: bool,
) -> Result<(), Error> {
    let w = term.width.max(20);
    let mut screen = crate::canvas::clear_screen_seq();
    let mut push_line = |styled: String| {
        screen.push_str(&crate::canvas::paint_line(&styled));
        screen.push_str("\r\n");
    };
    push_line(crate::canvas::bold_accent(
        &crate::session_picker::clipped_ellipsis("Per-Model Thinking Level", w),
    ));
    push_line(crate::canvas::muted(
        &crate::session_picker::clipped_ellipsis("Step 1/2 · Select a model to configure", w),
    ));
    push_line(format!(
        "{} {}",
        crate::canvas::muted("Search:"),
        crate::session_picker::clipped_ellipsis(query, w.saturating_sub(8))
    ));
    let height = term.height.saturating_sub(7).max(1);
    let start = cursor.saturating_sub(height - 1);
    for (row, (_, choice)) in visible.iter().enumerate().skip(start).take(height) {
        let marker = if row == cursor { ">" } else { " " };
        let override_level = overrides[&choice.key].as_str();
        let line = match override_level {
            Some(level) => format!("{marker} {}  {level}", choice.label),
            None => format!("{marker} {}", choice.label),
        };
        let clipped_line = crate::session_picker::clipped_ellipsis(&line, w);
        if row == cursor {
            push_line(crate::canvas::selected_row(&clipped_line));
        } else {
            push_line(clipped_line);
        }
    }
    if empty_catalog {
        push_line(crate::canvas::muted(
            &crate::session_picker::clipped_ellipsis("  No models available", w),
        ));
        push_line(crate::canvas::dim(
            &crate::session_picker::clipped_ellipsis(
                "  Log in to a provider or configure an API key first",
                w,
            ),
        ));
    } else if visible.is_empty() {
        push_line(crate::canvas::muted(
            &crate::session_picker::clipped_ellipsis("  No matching models", w),
        ));
    }
    let enter = term.key_label(Key::Enter, "Enter").to_owned();
    let cancel = term.key_label(Key::Cancel, "Esc").to_owned();
    screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
        &crate::session_picker::clipped_ellipsis(
            &format!("Type to filter · {enter} to select · {cancel} to go back"),
            w,
        ),
    )));
    term.output.write_all(screen.as_bytes())?;
    term.output.flush()?;
    Ok(())
}

fn draw_levels(
    term: &mut Terminal,
    choice: &ModelChoice,
    overrides: &Value,
    cursor: usize,
    global_default: &str,
) -> Result<(), Error> {
    let active = overrides[&choice.key].as_str();
    let levels = crate::thinking::available(&choice.model);
    let w = term.width.max(20);
    let mut screen = crate::canvas::clear_screen_seq();
    let mut push_line = |styled: String| {
        screen.push_str(&crate::canvas::paint_line(&styled));
        screen.push_str("\r\n");
    };
    push_line(crate::canvas::bold_accent(
        &crate::session_picker::clipped_ellipsis(
            &format!("Thinking Level for {}", choice.label),
            w,
        ),
    ));
    push_line(crate::canvas::muted(
        &crate::session_picker::clipped_ellipsis(
            "Step 2/2 · Select default thinking level for this model",
            w,
        ),
    ));
    for (row, level) in levels.iter().enumerate() {
        let marker = if row == cursor { ">" } else { " " };
        let check = if active == Some(*level) { "✓" } else { " " };
        let raw = crate::session_picker::clipped_ellipsis(
            &format!(
                "{marker} {check} {:<10} {}",
                level,
                crate::thinking::description(level)
            ),
            w,
        );
        if row == cursor {
            push_line(crate::canvas::selected_row(&raw));
        } else {
            push_line(raw);
        }
    }
    let has_override = overrides.has_key(&choice.key);
    if has_override {
        let row = levels.len();
        let marker = if row == cursor { ">" } else { " " };
        let raw = crate::session_picker::clipped_ellipsis(
            &format!("{marker}   (clear override)  Revert to global default ({global_default})"),
            w,
        );
        if row == cursor {
            push_line(crate::canvas::selected_row(&raw));
        } else {
            push_line(raw);
        }
    }
    let enter = term.key_label(Key::Enter, "Enter").to_owned();
    let cancel = term.key_label(Key::Cancel, "Esc").to_owned();
    screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
        &crate::session_picker::clipped_ellipsis(
            &format!("{enter} to select · {cancel} to go back"),
            w,
        ),
    )));
    term.output.write_all(screen.as_bytes())?;
    term.output.flush()?;
    Ok(())
}

/// Open the model picker, then the supported-level picker. Pi loops back to
/// step 1 after a change so several models can be configured in one visit.
pub(super) fn show(agent: &mut Agent, sink: &Events, term: &mut Terminal) -> Result<(), Error> {
    let mut models = crate::catalog::available(&agent.prompt_resources.providers)?
        .into_iter()
        .filter_map(|model| {
            Some(ModelChoice {
                key: model_key(&model)?,
                label: format!(
                    "{} [{}]",
                    model["id"].as_str()?,
                    model["provider"].as_str()?
                ),
                model,
            })
        })
        .collect::<Vec<_>>();

    let settings = session_settings(agent);
    let global_default = settings["defaultThinkingLevel"]
        .as_str()
        .unwrap_or("medium")
        .to_owned();
    let mut overrides = settings["modelThinkingLevels"].clone();
    if !overrides.is_object() {
        overrides = Value::new_object();
    }
    let current = agent
        .connection
        .as_ref()
        .map(|connection| format!("{}/{}", connection.provider, connection.model));
    let default = match (
        settings["defaultProvider"].as_str(),
        settings["defaultModel"].as_str(),
    ) {
        (Some(provider), Some(model)) => Some(format!("{provider}/{model}")),
        _ => None,
    }
    .filter(|key| models.iter().any(|choice| &choice.key == key));

    models.sort_by_key(|choice| {
        let priority = if current.as_deref() == Some(&choice.key) {
            0
        } else if default.as_deref() == Some(&choice.key) {
            1
        } else {
            2
        };
        (
            priority,
            choice.model["provider"].as_str().unwrap_or("").to_owned(),
        )
    });

    let mut query = String::new();
    let mut cursor = 0usize;
    let mut selected: Option<usize> = None;
    let mut step = 0u8;
    let mut level_cursor = 0usize;

    if models.is_empty() {
        loop {
            draw_models(term, &[], &overrides, &query, 0, true)?;
            match term.key()? {
                Key::Cancel | Key::Interrupt | Key::Eof => return Ok(()),
                _ => {}
            }
        }
    }

    loop {
        if step == 0 {
            let visible = filtered_models(&models, &overrides, &query);
            cursor = cursor.min(visible.len().saturating_sub(1));
            draw_models(term, &visible, &overrides, &query, cursor, false)?;
            match term.key()? {
                Key::Cancel | Key::Interrupt | Key::Eof => return Ok(()),
                Key::Up if !visible.is_empty() => {
                    cursor = (cursor + visible.len() - 1) % visible.len();
                }
                Key::Down if !visible.is_empty() => {
                    cursor = (cursor + 1) % visible.len();
                }
                Key::PageUp if !visible.is_empty() => {
                    let page = term.height.saturating_sub(7).max(1);
                    cursor = cursor.saturating_sub(page);
                }
                Key::PageDown if !visible.is_empty() => {
                    let page = term.height.saturating_sub(7).max(1);
                    cursor = (cursor + page).min(visible.len().saturating_sub(1));
                }
                Key::Home if !visible.is_empty() => cursor = 0,
                Key::End if !visible.is_empty() => cursor = visible.len().saturating_sub(1),
                Key::Enter => {
                    if let Some((index, choice)) = visible.get(cursor) {
                        selected = Some(*index);
                        let active = overrides[&choice.key].as_str();
                        level_cursor = active
                            .and_then(|level| {
                                crate::thinking::available(&choice.model)
                                    .iter()
                                    .position(|candidate| *candidate == level)
                            })
                            .unwrap_or(0);
                        step = 1;
                    }
                }
                Key::Text(character) => {
                    query.push(character);
                    cursor = 0;
                }
                Key::Paste => {
                    query.push_str(&term.paste()?);
                    cursor = 0;
                }
                Key::Erase => {
                    query.pop();
                    cursor = 0;
                }
                Key::Clear => {
                    query.clear();
                    cursor = 0;
                }
                _ => {}
            }
        } else {
            let Some(choice) = selected.map(|index| &models[index]) else {
                step = 0;
                continue;
            };
            let levels = crate::thinking::available(&choice.model);
            let actions = levels.len() + usize::from(overrides.has_key(&choice.key));
            level_cursor = level_cursor.min(actions.saturating_sub(1));
            draw_levels(term, choice, &overrides, level_cursor, &global_default)?;
            match term.key()? {
                Key::Cancel | Key::Interrupt | Key::Eof => {
                    cursor = 0;
                    query.clear();
                    step = 0;
                }
                Key::Up if actions > 0 => {
                    level_cursor = (level_cursor + actions - 1) % actions;
                }
                Key::Down if actions > 0 => {
                    level_cursor = (level_cursor + 1) % actions;
                }
                Key::Enter if actions > 0 => {
                    let level = levels.get(level_cursor).copied();
                    apply_choice(agent, sink, choice, level, &mut overrides, &global_default)?;
                    cursor = 0;
                    query.clear();
                    step = 0;
                }
                _ => {}
            }
        }
    }
}
