//! Edit the ordered session scope independently from its saved defaults.
use super::{Agent, Error};
use crate::{
    modal::{self, Layout, Modal},
    model_scope::ScopedModel,
    resources,
    terminal::{Key, Mode, Terminal},
};
use json::JsonValue as Value;
use std::{
    collections::{HashMap, HashSet},
};

fn full_id(model: &Value) -> String {
    format!("{}/{}", model["provider"], model["id"])
}

pub(super) fn show(agent: &mut Agent) -> Result<(), Error> {
    let models = crate::catalog::available(&agent.prompt_resources.providers)?;
    let available = models.len();
    let mut ids: Vec<_> = models.iter().map(full_id).collect();
    let mut enabled = None;
    let refs = if agent.scope.is_empty() {
        let cfg = resources::Resources::load(
            &agent.settings.shell.cwd,
            Some(agent.prompt_resources.trusted),
        )?;
        let patterns: Vec<_> = cfg
            .setting("enabledModels")
            .members()
            .filter_map(|p| p.as_str())
            .collect();
        if patterns.is_empty() {
            None
        } else {
            let mut refs = Vec::new();
            let mut missing = Vec::new();
            for p in patterns {
                let (found, _) = crate::model_scope::resolve(&models, &[p]);
                if found.is_empty() {
                    missing.push(p.to_owned())
                }
                refs.extend(found.iter().map(|s| full_id(&s.model)));
            }
            refs.extend(missing);
            Some(refs)
        }
    } else {
        Some(agent.scope.iter().map(|s| full_id(&s.model)).collect())
    };
    if let Some(refs) = refs {
        let mut by_id: HashMap<_, _> = ids
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        let mut seen = HashSet::new();
        let mut indices = Vec::new();
        for id in refs {
            let index = *by_id.entry(id.clone()).or_insert_with(|| {
                ids.push(id);
                ids.len() - 1
            });
            if seen.insert(index) {
                indices.push(index);
            }
        }
        enabled = Some(indices);
    }

    let search: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            format!(
                "{} {}",
                id,
                models.get(i).and_then(|m| m["name"].as_str()).unwrap_or("")
            )
            .to_lowercase()
        })
        .collect();
    let mut t = Terminal::open(Mode::ScopedModels)?;
    let mut cursor = 0usize;
    let mut query = String::new();
    // What Esc goes back to: the list as it was opened, or as last saved.
    let mut kept = agent.scope.clone();
    let mut dirty = false;
    let mut saved = false;
    // A reordered model, for the cursor to stay on.
    let mut follow = None;
    loop {
        let set: HashSet<_> = enabled.iter().flatten().copied().collect();
        let mut ordered = enabled.clone().unwrap_or_default();
        ordered.extend((0..available).filter(|i| !set.contains(i)));
        let lower = query.to_lowercase();
        let words = crate::fuzzy::tokens(&crate::fuzzy::forgive(&lower, search.iter().map(String::as_str)));
        let mut rows: Vec<_> = ordered
            .into_iter()
            .filter_map(|i| {
                let score = crate::fuzzy::score_tokens(&search[i], &words)?;
                Some((score, i))
            })
            .collect();
        rows.sort_by_key(|(score, _)| *score);
        // A search hides rows, so the model may not have moved by one row, or at all.
        if let Some(model) = follow.take() {
            cursor = rows.iter().position(|&(_, i)| i == model).unwrap_or(cursor);
        }
        cursor = cursor.min(rows.len().saturating_sub(1));
        let layout = Layout::of(&t);
        let w = layout.width;
        let save = t.key_label(Key::Sort, "Ctrl+S").to_owned();
        let cancel = t.key_label(Key::Cancel, "Esc").to_owned();
        // Notes above and below the list, only where the list keeps at least three rows.
        let roomy = layout.rows >= 10;
        let status = if dirty {
            Some(crate::canvas::warning(&format!("Unsaved changes ({save})")))
        } else if saved {
            Some(crate::canvas::success("Favourites saved."))
        } else {
            None
        };
        let mut modal = Modal {
            title: "Favourite models".into(),
            min_rows: layout.rows,
            ..Modal::default()
        };
        let chosen = enabled.as_ref().map_or(0, Vec::len);
        // The status takes the intro's place, so the list never moves.
        if layout.rows >= 5 {
            modal.rows.push(status.unwrap_or_else(|| {
                let intro = format!("{chosen} chosen. In the chat, Ctrl+P switches between them; {save} saves.");
                crate::canvas::muted(&if crate::width::visible_width(&intro) <= w {
                    intro
                } else {
                    format!("{chosen} chosen for Ctrl+P")
                })
            }));
        }
        modal.rows.push(modal::search(&query, w));
        modal.rows.resize(modal.rows.len() + layout.gap, String::new());
        let footer = if roomy {
            let keys = [
                format!("{} all", t.key_label(Key::ModelsEnable(true), "Ctrl+A")),
                format!("{} none", t.key_label(Key::ModelsEnable(false), "Ctrl+X")),
                format!("{} whole provider", t.key_label(Key::ModelProvider, "Ctrl+P")),
                format!(
                    "{}/{} reorder",
                    t.key_label(Key::ModelReorder(true), "Alt+↑"),
                    t.key_label(Key::ModelReorder(false), "Alt+↓")
                ),
            ];
            // Whole keys move to the next row, never half of one.
            let mut legend = vec![String::new()];
            for key in keys {
                let line = legend.last_mut().expect("legend starts with a row");
                if line.is_empty() {
                    *line = key;
                } else if crate::width::visible_width(&format!("{line}   {key}")) <= w {
                    line.push_str(&format!("   {key}"));
                } else {
                    legend.push(key);
                }
            }
            let detail = match rows.get(cursor) {
                Some(&(_, i)) => match models.get(i) {
                    Some(m) => crate::canvas::muted(&format!(
                        "Model Name: {}",
                        super::printable(m["name"].as_str().unwrap_or(""))
                    )),
                    None => crate::canvas::warning("Model unavailable"),
                },
                None => String::new(),
            };
            let mut footer = vec![String::new(), detail];
            footer.extend(legend.iter().map(|line| crate::canvas::dim(line)));
            footer
        } else {
            Vec::new()
        };
        let height = layout.rows.saturating_sub(modal.rows.len() + footer.len()).max(1);
        modal.counter = crate::session_picker::position(cursor, rows.len(), height);
        let start = cursor
            .saturating_sub(height / 2)
            .min(rows.len().saturating_sub(height));
        let mut rows_at = Vec::new();
        for (n, &(_, i)) in rows.iter().enumerate().skip(start).take(height) {
            rows_at.push((layout.body_top() + modal.rows.len(), n));
            let check = if set.contains(&i) {
                "✓ "
            } else {
                "  "
            };
            let label = models.get(i).map_or_else(
                || format!("{} [unavailable]", ids[i]),
                |m| format!("{} [{}]", m["id"], m["provider"]),
            );
            modal.rows.push(modal::choice(&format!("{check}{}", super::printable(&label)), n == cursor, w));
        }
        if rows.is_empty() {
            modal.rows.push(crate::canvas::muted("No models match. Ctrl+U clears the search."));
        }
        // The notes stay at the bottom while a search narrows the list.
        while modal.rows.len() + footer.len() < layout.rows {
            modal.rows.push(String::new());
        }
        modal.rows.extend(footer);
        let esc = if dirty { "cancel" } else { "close" };
        modal.hint = [
            format!("↑↓ move   Enter toggle   {save} save   {cancel} {esc}"),
            format!("Enter toggle   {save} save   {cancel} {esc}"),
            format!("Enter toggle   {cancel} {esc}"),
        ]
        .into_iter()
        .find(|hint| crate::width::visible_width(hint) <= w)
        .unwrap_or_else(|| format!("{cancel} {esc}"));
        modal.draw(&mut t)?;
        let key = match t.key()? {
            Key::Mouse(mouse) => {
                match crate::session_picker::row_mouse(mouse, &rows_at, Some(cursor), true) {
                    crate::session_picker::RowClick::Activate(n) => {
                        cursor = n;
                        Key::Enter
                    }
                    crate::session_picker::RowClick::Select(n) => {
                        cursor = n;
                        continue;
                    }
                    crate::session_picker::RowClick::Wheel(step) if !rows.is_empty() => {
                        cursor = cursor
                            .saturating_add_signed(step)
                            .min(rows.len().saturating_sub(1));
                        continue;
                    }
                    _ => continue,
                }
            }
            key => key,
        };
        let item = rows.get(cursor).map(|&(_, i)| i);
        match key {
            Key::Cancel | Key::Eof => {
                agent.scope = kept;
                return Ok(());
            }
            Key::Interrupt if query.is_empty() => {
                agent.scope = kept;
                return Ok(());
            }
            Key::Interrupt | Key::Clear => {
                query.clear();
                continue;
            }
            Key::Up | Key::Down if !rows.is_empty() => {
                cursor = if key == Key::Up {
                    (cursor + rows.len() - 1) % rows.len()
                } else {
                    (cursor + 1) % rows.len()
                };
                continue;
            }
            Key::PageUp if !rows.is_empty() => {
                cursor = cursor.saturating_sub(height);
                continue;
            }
            Key::PageDown if !rows.is_empty() => {
                cursor = (cursor + height).min(rows.len().saturating_sub(1));
                continue;
            }
            Key::Home if !rows.is_empty() => {
                cursor = 0;
                continue;
            }
            Key::End if !rows.is_empty() => {
                cursor = rows.len().saturating_sub(1);
                continue;
            }
            Key::Resize => continue,
            Key::Text(c) => {
                query.push(c);
                continue;
            }
            Key::Paste => {
                query.push_str(t.paste_line()?.trim());
                continue;
            }
            Key::Erase => {
                query.pop();
                continue;
            }
            Key::Sort => {
                let settings = resources::update_global_settings(|doc| {
                    if enabled.is_none()
                        || (set.len() == available && set.iter().all(|i| *i < available))
                    {
                        doc.remove("enabledModels");
                    } else {
                        doc["enabledModels"] = enabled
                            .iter()
                            .flatten()
                            .map(|i| ids[*i].as_str())
                            .collect::<Vec<_>>()
                            .into();
                    }
                    Ok(())
                })?;
                agent
                    .extension_commands()
                    .settings_changed(settings, &[&["enabledModels"]])?;
                kept = agent.scope.clone();
                saved = true;
                dirty = false;
                continue;
            }
            Key::ModelReorder(up) => {
                let Some(list) = enabled.as_mut() else {
                    continue;
                };
                let Some(index) = item.and_then(|i| list.iter().position(|n| *n == i)) else {
                    continue;
                };
                let next = if up {
                    index.checked_sub(1)
                } else {
                    (index + 1 < list.len()).then_some(index + 1)
                };
                let Some(next) = next else { continue };
                list.swap(index, next);
                follow = item;
            }
            Key::ModelsEnable(_) | Key::ModelProvider | Key::Enter => {
                let (targets, enable) = match key {
                    Key::ModelsEnable(on) => {
                        let targets = if query.is_empty() {
                            if on {
                                (0..available).collect()
                            } else {
                                (0..ids.len()).collect()
                            }
                        } else {
                            rows.iter().map(|(_, i)| *i).collect()
                        };
                        (targets, on)
                    }
                    Key::ModelProvider => {
                        let Some(model) = item.and_then(|i| models.get(i)) else {
                            continue;
                        };
                        let targets: Vec<_> = models
                            .iter()
                            .enumerate()
                            .filter_map(|(i, m)| (m["provider"] == model["provider"]).then_some(i))
                            .collect();
                        let on = !targets.iter().all(|i| set.contains(i));
                        (targets, on)
                    }
                    _ => {
                        let Some(i) = item else { continue };
                        (vec![i], !set.contains(&i))
                    }
                };
                let list = enabled.get_or_insert_with(Vec::new);
                if enable {
                    let mut existing: HashSet<_> = list.iter().copied().collect();
                    for i in targets {
                        if existing.insert(i) {
                            list.push(i);
                        }
                    }
                } else {
                    let removed: HashSet<_> = targets.into_iter().collect();
                    list.retain(|n| !removed.contains(n));
                }
            }
            _ => continue,
        }
        dirty = true;
        saved = false;
        agent.scope = enabled
            .iter()
            .flatten()
            .filter_map(|&i| models.get(i))
            .map(|model| ScopedModel {
                model: model.clone(),
                level: None,
            })
            .collect();
        if agent.scope.len() == available {
            agent.scope.clear();
        }
    }
}
