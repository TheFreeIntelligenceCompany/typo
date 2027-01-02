use super::{Agent, Error, Events, Setting, apply, value};
use crate::interactive::markdown::Markdown;
use crate::modal::{self, Layout, Modal};
use crate::session_picker::clipped_ellipsis;
use crate::terminal::{Key, Terminal};
use std::io::Write;

/// Pi's automatic pair syntax: exactly one `/`, with both halves non-empty.
fn parse_theme_pair(setting: &str) -> Option<(String, String)> {
    let (light, dark) = setting.split_once('/')?;
    if dark.contains('/') {
        return None;
    }
    let (light, dark) = (light.trim(), dark.trim());
    (!light.is_empty() && !dark.is_empty()).then(|| (light.to_owned(), dark.to_owned()))
}

fn preferred_theme(available: &[String], preferred: Option<&str>) -> String {
    preferred
        .filter(|name| available.iter().any(|candidate| candidate == *name))
        .map(str::to_owned)
        .or_else(|| available.iter().find(|name| *name == "system").cloned())
        .or_else(|| available.first().cloned())
        .unwrap_or_else(|| "system".into())
}

fn available_themes(agent: &Agent) -> Vec<String> {
    let files = &agent.settings.theme_files;
    let colorfgbg = std::env::var("COLORFGBG").ok();
    let mut names = vec![
        "system".to_owned(),
        "obsidian".to_owned(),
        "freepi".to_owned(),
        "freepi-day".to_owned(),
        "ember".to_owned(),
        "nord".to_owned(),
        "paper".to_owned(),
        "dark".to_owned(),
        "light".to_owned(),
    ];
    names.extend(files.keys().filter(|name| !name.contains('/')).cloned());
    names.sort();
    names.dedup();
    // Pi only lists themes that load successfully. Built-ins always do.
    names.retain(|name| crate::export::theme_vars(Some(name), colorfgbg.as_deref(), files).is_ok());
    // Put curated Typo themes first (with `system` at top for Pi compatibility).
    for pinned in ["freepi-day", "freepi", "paper", "nord", "ember", "obsidian", "system"] {
        if let Some(index) = names.iter().position(|name| name == pinned) {
            let item = names.remove(index);
            names.insert(0, item);
        }
    }
    names
}

/// The names and descriptions `/theme ` completes: those of the picker, the one in use first.
pub(crate) fn completion_themes(agent: &Agent) -> Vec<(String, String)> {
    let current = agent.extension_commands().active_theme().or_else(|| agent.settings.theme.clone());
    let mut names = available_themes(agent);
    names.sort_by_key(|name| current.as_deref() != Some(name.as_str()));
    names
        .into_iter()
        .map(|name| {
            let about = builtin_description(&name).unwrap_or("Custom theme").to_owned();
            (name, about)
        })
        .collect()
}

/// One line per theme, the same on first run and in `/theme`.
fn builtin_description(name: &str) -> Option<&'static str> {
    match name {
        "obsidian" => Some("Black, off-white, cyan accents"),
        "freepi" => Some("Night, blue, a bot per agent"),
        "freepi-day" => Some("White, blue, a bot per agent"),
        "ember" => Some("Espresso, cream, amber accents"),
        "nord" => Some("Slate, frost, ice-blue accents"),
        "paper" => Some("Warm white, charcoal, cobalt"),
        "system" => Some("Your terminal's own colors"),
        "dark" => Some("Dark palette, terminal background"),
        "light" => Some("White, grey text, violet accents"),
        _ => None,
    }
}

fn theme_setting_valid(setting: &str, available: &[String]) -> bool {
    if let Some((light, dark)) = parse_theme_pair(setting) {
        return available.contains(&light) && available.contains(&dark);
    }
    !setting.contains('/') && available.iter().any(|name| name == setting)
}

/// Preview a valid setting. Pi leaves the active theme untouched when a
/// preview cannot be loaded, rather than falling back to no colors.
fn preview_theme(agent: &mut Agent, setting: &str, available: &[String]) {
    if theme_setting_valid(setting, available) {
        agent.settings.theme_preview = Some(setting.to_owned());
    }
}

fn terminal_is_light() -> bool {
    crate::export::terminal_is_light(std::env::var("COLORFGBG").ok().as_deref())
}

#[derive(Clone, Copy, PartialEq)]
enum ThemeMode {
    Single,
    Automatic,
}

struct ThemeState {
    mode: ThemeMode,
    single: String,
    light: String,
    dark: String,
    available: Vec<String>,
}

impl ThemeState {
    fn pair(&self) -> String {
        format!("{}/{}", self.light, self.dark)
    }

    fn active_automatic(&self) -> String {
        if terminal_is_light() {
            self.light.clone()
        } else {
            self.dark.clone()
        }
    }
}

#[derive(Clone)]
struct ThemeItem {
    value: String,
    label: String,
    description: Option<String>,
    /// A 3-cell colour chip drawn before the label (onboarding only).
    swatch: Option<String>,
}

/// A 3-cell chip in the theme's own canvas background and accent, so each mode is
/// recognisable on any previewed canvas. `system` uses the terminal's own colours.
fn swatch(agent: &Agent, id: &str) -> String {
    // As the rest of the interactive screen: only a dumb terminal drops colour.
    let styled = std::env::var("TERM").as_deref() != Ok("dumb");
    if !styled {
        return " ● ".into();
    }
    let Some((bg, _)) = crate::canvas::builtin_canvas_rgb(id) else {
        return "\x1b[49m\x1b[35m ● \x1b[0m".into();
    };
    let accent = crate::export::theme_vars(Some(id), None, &agent.settings.theme_files)
        .ok()
        .and_then(|css| {
            css.lines().find_map(|line| {
                let hex = line.strip_prefix("--accent:")?.trim().trim_end_matches(';').trim().strip_prefix('#')?;
                u32::from_str_radix(hex, 16).ok()
            })
        })
        .unwrap_or(0xffffff);
    let [_, r, g, b] = accent.to_be_bytes();
    format!("{}{} ● \x1b[0m", crate::canvas::bg_color([bg[0], bg[1], bg[2]]), crate::canvas::fg_color([r, g, b]))
}

fn theme_items(available: &[String], current: &str) -> Vec<ThemeItem> {
    available
        .iter()
        .map(|name| ThemeItem {
            value: name.clone(),
            label: format!("{}{name}", if name == current { "✓ " } else { "  " }),
            description: builtin_description(name).map(str::to_owned),
            swatch: None,
        })
        .collect()
}

fn single_items(state: &ThemeState) -> Vec<ThemeItem> {
    let mut items = vec![
        ThemeItem {
            value: "system".into(),
            label: format!(
                "{}system",
                if state.single == "system" {
                    "✓ "
                } else {
                    "  "
                }
            ),
            description: builtin_description("system").map(str::to_owned),
            swatch: None,
        },
        ThemeItem {
            value: "/".into(),
            label: "  automatic".into(),
            description: Some("One for light, one for dark".into()),
            swatch: None,
        },
    ];
    items.extend(
        state
            .available
            .iter()
            .filter(|name| *name != "system")
            .map(|name| ThemeItem {
                value: name.clone(),
                label: format!("{}{name}", if name == &state.single { "✓ " } else { "  " }),
                description: builtin_description(name).map(str::to_owned),
                swatch: None,
            }),
    );
    items
}

const AUTOMATIC_INTRO: &str = "Choose themes for terminal light and dark appearance. Light/dark detection requires terminal support.";

/// A hint for a screen where Esc returns to the previous one.
fn back_hint(term: &Terminal, verb: &str) -> String {
    term.selection_hint(verb, true).replace("cancel", "back")
}

/// The whole screen is cleared in the previewed theme first, so nothing keeps the old colors.
fn draw_preview(term: &mut Terminal, modal: &Modal) -> Result<(), Error> {
    write!(term.output, "\x1b[?2026h{}", crate::canvas::clear_screen_seq())?;
    crate::modal::forget();
    modal.draw(term)?;
    Ok(())
}

fn draw_theme_list(
    agent: &Agent,
    term: &mut Terminal,
    title: &str,
    intro: &str,
    items: &[ThemeItem],
    selected: usize,
    hint: &str,
    // The search line of a list the user can filter.
    query: Option<&str>,
) -> Result<Vec<(usize, usize)>, Error> {
    let md = Markdown::for_agent(agent);
    let layout = Layout::of(term);
    let w = layout.width;
    let mut modal = Modal {
        title: title.into(),
        hint: hint.into(),
        min_rows: layout.rows,
        ..Modal::default()
    };
    // The intro goes before the list is squeezed below three rows.
    let intro = modal::text(intro, w, crate::canvas::muted);
    if !intro.is_empty() && intro.len() + 1 + items.len().min(3) <= layout.rows {
        modal.rows = intro;
    }
    if let Some(query) = query {
        modal.rows.push(modal::search(query, w));
    }
    // One blank row between the header and the list, as in every other list.
    if !modal.rows.is_empty() {
        modal.rows.resize(modal.rows.len() + layout.gap, String::new());
    }
    let label_width = (items
        .iter()
        .map(|item| unicode_width::UnicodeWidthStr::width(item.label.as_str()))
        .max()
        .unwrap_or(0)
        + 2)
    .clamp(12, 32);
    let room = layout.rows.saturating_sub(modal.rows.len()).max(1);
    let visible = items.len().min(10).min(room);
    // First run has no search line, and a position there reads as a step.
    if query.is_some() {
        modal.counter = crate::session_picker::position(selected, items.len(), visible);
    }
    let start = selected
        .saturating_sub(visible / 2)
        .min(items.len() - visible);
    if items.is_empty() {
        modal.rows.push(crate::canvas::muted("No themes match. Ctrl+U clears the search."));
    }
    let mut rows_at = Vec::new();
    for (index, item) in items.iter().enumerate().skip(start).take(visible) {
        rows_at.push((layout.body_top() + modal.rows.len(), index));
        let chip = item.swatch.as_deref();
        let chip_width = if chip.is_some() { 4 } else { 0 };
        let room = w.saturating_sub(2 + chip_width);
        let mut label = clipped_ellipsis(&item.label, room);
        let mut detail = String::new();
        if let Some(description) = &item.description
            && room.saturating_sub(label_width) > 10
        {
            let gap = label_width.saturating_sub(unicode_width::UnicodeWidthStr::width(label.as_str()));
            label.push_str(&" ".repeat(gap));
            detail = clipped_ellipsis(description, room - label_width);
        }
        let row = match chip {
            None if index == selected => modal::choice(&format!("{label}{detail}"), true, w),
            None => format!("  {label}{}", crate::canvas::muted(&detail)),
            // The chip carries its own colours; the selection style resumes after it.
            Some(chip) => {
                let chip = chip.replace("\x1b[0m", &crate::canvas::reset_seq());
                if index == selected {
                    let pad = room.saturating_sub(unicode_width::UnicodeWidthStr::width(format!("{label}{detail}").as_str()));
                    // The space after the chip is part of the selection bar.
                    format!(
                        "{}{chip}{}",
                        crate::canvas::selected_row("→ "),
                        crate::canvas::selected_row(&format!(" {label}{detail}{}", " ".repeat(pad)))
                    )
                } else {
                    format!("  {chip} {label}{}", crate::canvas::muted(&detail))
                }
            }
        };
        modal.rows.push(row);
    }
    // A sample of what the interface will look like in this theme, if the box has room.
    let sample = sample_preview(&md, w, layout.rows.saturating_sub(modal.rows.len()));
    if !sample.is_empty() {
        modal.rows.push(String::new());
        // Keep the themed background across the resets inside each sample row.
        modal.rows.extend(sample.iter().map(|row| crate::canvas::paint_line(row).replacen("\x1b[K", "", 1)));
    }
    draw_preview(term, &modal)?;
    Ok(rows_at)
}

/// A short transcript in the previewed theme: a prompt, a reply with a code block and a diff,
/// a tool call, and the status colors. Empty when there is not room for it.
fn sample_preview(md: &Markdown, width: usize, rows: usize) -> Vec<String> {
    let mut sample: Vec<String> = Vec::new();
    let mut block = |text: String| sample.extend(text.lines().map(str::to_owned));
    block(md.render("Fix the failing test in cart.py", width, "user", false));
    block(md.render("The discount is applied before the quantity. A one-line change:", width, "assistant", false));
    block(md.render("```python\ndef total(items, discount=0.0):\n    return round(subtotal * (1 - discount), 2)\n```", width, "assistant", false));
    block(format!(
        " {} {}",
        crate::canvas::accent("● Bash"),
        crate::canvas::muted("python3 -m pytest -q")
    ));
    block(format!("   {}", crate::canvas::error("- subtotal += item[\"price\"]")));
    block(format!("   {}", crate::canvas::success("+ subtotal += item[\"price\"] * item[\"qty\"]")));
    block(format!(
        " {}   {}   {}",
        crate::canvas::success("✓ 12 passed"),
        crate::canvas::warning("⚠ 1 skipped"),
        crate::canvas::error("✗ 0 failed")
    ));
    sample.retain(|line| !line.trim().is_empty());
    if rows < sample.len() + 1 {
        return Vec::new();
    }
    sample
}

/// The rows of `items` that the search keeps, in their own order.
fn matching(items: &[ThemeItem], query: &str) -> Vec<usize> {
    (0..items.len())
        .filter(|&i| {
            // The automatic row's value is `/`: it is found by the name it shows.
            let name = items[i].label.trim_start_matches(['✓', ' ']);
            [items[i].value.as_str(), name].iter().any(|text| crate::session_picker::filter_score(query, text).is_some())
        })
        .collect()
}

/// Type to filter, move and choose. `None` on Esc; previews as the cursor moves.
#[allow(clippy::too_many_arguments)]
fn pick_theme(
    agent: &mut Agent,
    term: &mut Terminal,
    title: &str,
    intro: &str,
    items: &[ThemeItem],
    mut selected: usize,
    hint: &str,
    preview: &dyn Fn(&mut Agent, &str),
) -> Result<Option<String>, Error> {
    let mut query = String::new();
    loop {
        let rows = matching(items, &query);
        let shown: Vec<_> = rows.iter().map(|&i| items[i].clone()).collect();
        let at = rows.iter().position(|&i| i == selected).unwrap_or(0);
        let rows_at = draw_theme_list(agent, term, title, intro, &shown, at, hint, Some(&query))?;
        let next = match term.key()? {
            Key::Mouse(mouse) => {
                match crate::session_picker::row_mouse(mouse, &rows_at, Some(at), false) {
                    crate::session_picker::RowClick::Activate(row) if row < rows.len() => {
                        return Ok(Some(items[rows[row]].value.clone()));
                    }
                    crate::session_picker::RowClick::Select(row) if row < rows.len() => rows[row],
                    crate::session_picker::RowClick::Wheel(step) if !rows.is_empty() => {
                        rows[at.saturating_add_signed(step).min(rows.len().saturating_sub(1))]
                    }
                    _ => continue,
                }
            }
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => return Ok(None),
            Key::Up if !rows.is_empty() => rows[(at + rows.len() - 1) % rows.len()],
            Key::Down if !rows.is_empty() => rows[(at + 1) % rows.len()],
            Key::Enter if !rows.is_empty() => return Ok(Some(items[rows[at]].value.clone())),
            Key::Text(c) => {
                query.push(c);
                matching(items, &query).first().copied().unwrap_or(selected)
            }
            Key::Paste => {
                query.push_str(&term.paste_line()?);
                matching(items, &query).first().copied().unwrap_or(selected)
            }
            Key::Erase => {
                query.pop();
                selected
            }
            Key::Clear => {
                query.clear();
                selected
            }
            _ => continue,
        };
        if next != selected {
            selected = next;
            preview(agent, &items[selected].value);
        }
    }
}

fn draw_automatic(
    agent: &Agent,
    term: &mut Terminal,
    state: &ThemeState,
    selected: usize,
) -> Result<(), Error> {
    let items = [
        (
            "Light theme",
            state.light.as_str(),
            "Theme to use in automatic mode when the terminal is light",
        ),
        (
            "Dark theme",
            state.dark.as_str(),
            "Theme to use in automatic mode when the terminal is dark",
        ),
        ("Apply", "save and go back", "Save and go back"),
        (
            "Change mode",
            "switch to single theme",
            "Switch to one theme for light and dark",
        ),
    ];
    // Sets the previewed theme before anything is painted.
    let _ = Markdown::for_agent(agent);
    let layout = Layout::of(term);
    let w = layout.width;
    let mut modal = Modal {
        title: "Automatic theme".into(),
        hint: back_hint(term, match selected {
            0 | 1 => "open",
            2 => "save",
            _ => "change",
        }),
        min_rows: layout.rows,
        ..Modal::default()
    };
    let intro = modal::text(AUTOMATIC_INTRO, w, crate::canvas::muted);
    if intro.len() + 1 + items.len() <= layout.rows {
        modal.rows = intro;
        modal.rows.push(String::new());
    }
    for (index, (label, value, _)) in items.iter().enumerate() {
        modal.rows.push(modal::choice(&format!("{label:<11}  {value}"), index == selected, w));
    }
    // Only when the whole description fits; half a sentence says nothing.
    let description = modal::text(items[selected].2, w, crate::canvas::muted);
    if layout.rows > modal.rows.len() + description.len() {
        modal.rows.push(String::new());
        modal.rows.extend(description);
    }
    draw_preview(term, &modal)
}

fn nested_theme_menu(
    agent: &mut Agent,
    term: &mut Terminal,
    state: &ThemeState,
    light: bool,
) -> Result<Option<String>, Error> {
    let (title, description, current) = if light {
        (
            "Light theme",
            "Select the theme to use for light terminal appearance",
            &state.light,
        )
    } else {
        (
            "Dark theme",
            "Select the theme to use for dark terminal appearance",
            &state.dark,
        )
    };
    let items = theme_items(&state.available, current);
    let selected = state.available.iter().position(|name| name == current).unwrap_or(0);
    let hint = back_hint(term, "choose");
    pick_theme(agent, term, title, description, &items, selected, &hint, &|agent, name| {
        preview_theme(agent, name, &state.available)
    })
}

pub(super) fn select(
    agent: &mut Agent,
    sink: &Events,
    term: &mut Terminal,
    setting: &Setting,
) -> Result<Option<String>, Error> {
    let available = available_themes(agent);
    let original = value(agent, setting);
    let pair = parse_theme_pair(&original);
    let (light, dark) = match &pair {
        Some((light, dark)) => (light.clone(), dark.clone()),
        None => {
            let preferred = (!original.contains('/')).then_some(original.as_str());
            let name = preferred_theme(&available, preferred);
            if name == "system" {
                (name.clone(), name)
            } else {
                let is_light = matches!(name.as_str(), "paper" | "light");
                let light = if is_light {
                    name.clone()
                } else if available.iter().any(|t| t == "paper") {
                    "paper".to_owned()
                } else {
                    name.clone()
                };
                let dark = if !is_light {
                    name
                } else if available.iter().any(|t| t == "obsidian") {
                    "obsidian".to_owned()
                } else {
                    name
                };
                (light, dark)
            }
        }
    };
    let single = match &pair {
        Some(_) => {
            let active = if terminal_is_light() { &light } else { &dark };
            preferred_theme(&available, Some(active))
        }
        None => preferred_theme(
            &available,
            (!original.contains('/')).then_some(original.as_str()),
        ),
    };
    let mut state = ThemeState {
        mode: if pair.is_some() {
            ThemeMode::Automatic
        } else {
            ThemeMode::Single
        },
        single,
        light,
        dark,
        available,
    };
    agent.settings.theme_preview = None;
    loop {
        if state.mode == ThemeMode::Single {
            let items = single_items(&state);
            let selected = items.iter().position(|item| item.value == state.single).unwrap_or(0);
            let hint = term.selection_hint("choose", true);
            let pair = state.pair();
            let chosen = pick_theme(
                agent,
                term,
                "Theme",
                "Select a theme, or choose automatic to follow terminal appearance.",
                &items,
                selected,
                &hint,
                &|agent, name| preview_theme(agent, if name == "/" { &pair } else { name }, &state.available),
            )?;
            agent.settings.theme_preview = None;
            let Some(next) = chosen else { return Ok(None) };
            if next == "/" {
                state.mode = ThemeMode::Automatic;
                let preview = state.pair();
                preview_theme(agent, &preview, &state.available);
                continue;
            }
            state.single = next.clone();
            let saved = apply(agent, sink, setting, &next)?;
            return Ok(Some(saved));
        } else {
            let mut selected = 0usize;
            loop {
                draw_automatic(agent, term, &state, selected)?;
                match term.key()? {
                    Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => {
                        agent.settings.theme_preview = None;
                        return Ok(None);
                    }
                    Key::Up => selected = (selected + 3) % 4,
                    Key::Down => selected = (selected + 1) % 4,
                    Key::Enter | Key::Text(' ') => match selected {
                        0 => {
                            if let Some(theme) = nested_theme_menu(agent, term, &state, true)? {
                                state.light = theme;
                            }
                            let preview = state.pair();
                            preview_theme(agent, &preview, &state.available);
                        }
                        1 => {
                            if let Some(theme) = nested_theme_menu(agent, term, &state, false)? {
                                state.dark = theme;
                            }
                            let preview = state.pair();
                            preview_theme(agent, &preview, &state.available);
                        }
                        2 => {
                            let next = state.pair();
                            agent.settings.theme_preview = None;
                            let saved = apply(agent, sink, setting, &next)?;
                            return Ok(Some(saved));
                        }
                        3 => {
                            state.mode = ThemeMode::Single;
                            state.single = state.active_automatic();
                            let preview = state.single.clone();
                            preview_theme(agent, &preview, &state.available);
                            break;
                        }
                        _ => unreachable!(),
                    },
                    _ => {}
                }
            }
        }
    }
}

/// What `/theme` answers: the choice, and the project setting that beats it, if any.
fn with_override(agent: &Agent, chosen: String) -> String {
    match project_override(agent, &chosen) {
        Some(note) => format!("{chosen}. {note}"),
        None => chosen,
    }
}

/// What to say when the trusted project's own theme beats the one just saved.
pub(super) fn project_override(agent: &Agent, chosen: &str) -> Option<String> {
    let resources = crate::resources::Resources::load(&agent.settings.shell.cwd, Some(agent.prompt_resources.trusted)).ok()?;
    override_note(resources.trusted, &resources.project_settings, chosen)
}

fn override_note(trusted: bool, project: &json::JsonValue, chosen: &str) -> Option<String> {
    let theirs = project["theme"].as_str().filter(|theirs| trusted && *theirs != chosen)?;
    Some(format!("This folder's .pi/settings.json sets theme {theirs}, which wins at the next start here"))
}

#[cfg(test)]
mod override_tests {
    #[test]
    fn a_project_theme_that_wins_is_named() {
        let project = json::object! {theme:"paper"};
        assert!(super::override_note(true, &project, "nord").unwrap().contains("theme paper"));
        assert!(super::override_note(true, &project, "paper").is_none());
        assert!(super::override_note(false, &project, "nord").is_none());
    }
}

/// Interactive `/theme [name]` slash command with live full-screen preview.
pub(super) fn command(
    agent: &mut Agent,
    sink: &Events,
    setting: &Setting,
    arg: &str,
) -> Result<Option<String>, Error> {
    let available = available_themes(agent);
    let query = arg.trim();
    if !query.is_empty() {
        let matched = available
            .iter()
            .find(|name| name.eq_ignore_ascii_case(query))
            .cloned()
            .or_else(|| theme_setting_valid(query, &available).then(|| query.to_owned()))
            .ok_or_else(|| {
                // A near miss is offered, never applied.
                let next = crate::interactive::closest(query, available.iter().map(String::as_str)).map_or_else(
                    || "Choose one with /theme.".to_owned(),
                    |name| format!("Did you mean {name}?"),
                );
                format!("No theme \"{query}\". {next}")
            })?;
        let saved = apply(agent, sink, setting, &matched)?;
        let _ = Markdown::for_agent(agent);
        return Ok(Some(with_override(agent, saved)));
    }
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    let chosen = select(agent, sink, &mut term, setting)?;
    let _ = Markdown::for_agent(agent);
    Ok(chosen.map(|chosen| with_override(agent, chosen)))
}

/// First-run color mode chooser shown once on a fresh fullscreen launch.
///
/// Pre-selects `obsidian` (full-screen pure black + crisp off-white text) and
/// live-previews every color mode as the user moves the selection cursor.
pub(super) fn onboarding_picker(
    agent: &mut Agent,
    sink: &Events,
    setting: &Setting,
) -> Result<(), Error> {
    let available = available_themes(agent);
    let items: Vec<ThemeItem> = crate::canvas::CURATED_THEMES
        .iter()
        .filter(|(id, _, _)| available.iter().any(|name| name == id))
        .map(|(id, _, desc)| ThemeItem {
            value: (*id).to_owned(),
            // The name you would type after /theme.
            label: (*id).to_owned(),
            description: Some(builtin_description(id).unwrap_or(desc).to_owned()),
            swatch: Some(swatch(agent, id)),
        })
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    let mut selected = 0usize;
    let color_blind_at_start = agent.settings.color_blind;
    preview_theme(agent, &items[selected].value, &available);
    loop {
        let width = Layout::of(&term).width;
        let hint = first_run_hint(
            &term.key_label(Key::Enter, "Enter"),
            &term.key_label(Key::Cancel, "Esc"),
            agent.settings.color_blind,
            width,
        );
        let title = if width >= 34 { "Welcome to Typo · Theme" } else { "Theme" };
        let rows_at = draw_theme_list(
            agent,
            &mut term,
            title,
            "Choose a theme to get started. Change it any time with /theme.",
            &items,
            selected,
            &hint,
            None,
        )?;
        let key = {
            // Ctrl+C here leaves Typo, as on the other first-start questions.
            let _esc = modal::esc_says("skip");
            match term.key()? {
                Key::Mouse(mouse) => {
                    match crate::session_picker::row_mouse(mouse, &rows_at, Some(selected), false) {
                        crate::session_picker::RowClick::Activate(i) => {
                            selected = i;
                            Key::Enter
                        }
                        crate::session_picker::RowClick::Select(i) => {
                            selected = i;
                            preview_theme(agent, &items[selected].value, &available);
                            continue;
                        }
                        crate::session_picker::RowClick::Wheel(step) if !items.is_empty() => {
                            selected = selected
                                .saturating_add_signed(step)
                                .min(items.len().saturating_sub(1));
                            preview_theme(agent, &items[selected].value, &available);
                            continue;
                        }
                        _ => continue,
                    }
                }
                key => key,
            }
        };
        match key {
            Key::Cancel if !modal::quit_requested() => {
                // Esc: keep the fullscreen default (obsidian) and save it, so the
                // picker does not come back on every launch.
                agent.settings.theme_preview = None;
                agent.settings.color_blind = color_blind_at_start;
                let _ = apply(agent, sink, setting, "obsidian")?;
                let _ = Markdown::for_agent(agent);
                return Ok(());
            }
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => {
                agent.settings.theme_preview = None;
                agent.settings.color_blind = color_blind_at_start;
                let _ = Markdown::for_agent(agent);
                return Ok(());
            }
            Key::Text('c') => {
                agent.settings.color_blind = !agent.settings.color_blind;
                preview_theme(agent, &items[selected].value, &available);
            }
            Key::Up | Key::Text('k') => {
                selected = (selected + items.len() - 1) % items.len();
                preview_theme(agent, &items[selected].value, &available);
            }
            Key::Down | Key::Text('j') => {
                selected = (selected + 1) % items.len();
                preview_theme(agent, &items[selected].value, &available);
            }
            Key::Text(ch @ '1'..='9') => {
                let idx = (ch as usize) - ('1' as usize);
                if idx < items.len() {
                    selected = idx;
                    preview_theme(agent, &items[selected].value, &available);
                }
            }
            Key::Enter => {
                let choice = items[selected].value.clone();
                agent.settings.theme_preview = None;
                let _ = apply(agent, sink, setting, &choice)?;
                if agent.settings.color_blind != color_blind_at_start {
                    let on = agent.settings.color_blind;
                    crate::resources::update_global_settings(|settings| {
                        settings["colorBlindFriendly"] = on.into();
                        Ok(())
                    })?;
                }
                let _ = Markdown::for_agent(agent);
                return Ok(());
            }
            _ => {}
        }
    }
}

/// The footer of the first-start theme screen. When narrow, the move keys go first, so that
/// pressing `c` still shows what it changed; then its state goes. Esc is last.
fn first_run_hint(enter: &str, cancel: &str, color_blind: bool, width: usize) -> String {
    let choose = format!("{enter} choose");
    let esc = format!("{cancel} skip");
    let state = format!("c color-blind: {}", if color_blind { "on" } else { "off" });
    let all = ["↑↓ preview", choose.as_str(), state.as_str(), esc.as_str(), "c color-blind"];
    [&[0, 1, 2, 3][..], &[1, 2, 3], &[2, 3], &[1, 4, 3], &[1, 3]]
        .iter()
        .map(|keep| keep.iter().map(|&i| all[i]).collect::<Vec<_>>().join("   "))
        .find(|hint| unicode_width::UnicodeWidthStr::width(hint.as_str()) <= width)
        .unwrap_or_else(|| esc.clone())
}

#[cfg(test)]
mod first_run_hint_tests {
    #[test]
    fn the_color_blind_key_is_shown_at_sixty_columns() {
        let hint = super::first_run_hint("Enter", "Esc", false, 52);
        assert_eq!(hint, "Enter choose   c color-blind: off   Esc skip");
        assert!(super::first_run_hint("Enter", "Esc", true, 52).contains("c color-blind: on"));
        assert!(super::first_run_hint("Enter", "Esc", false, 92).contains("c color-blind: off"));
    }
}

#[cfg(test)]
mod search_tests {
    #[test]
    fn the_automatic_row_is_found_by_its_name() {
        let items = [super::ThemeItem { value: "/".into(), label: "  automatic".into(), description: None, swatch: None }];
        assert_eq!(super::matching(&items, "auto"), [0]);
    }
}
