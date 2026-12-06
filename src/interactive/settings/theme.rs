use super::{Agent, Error, Events, Setting, apply, value};
use crate::interactive::markdown::Markdown;
use crate::session_picker::clipped;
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
    for pinned in ["paper", "nord", "ember", "obsidian", "system"] {
        if let Some(index) = names.iter().position(|name| name == pinned) {
            let item = names.remove(index);
            names.insert(0, item);
        }
    }
    names
}

fn builtin_description(name: &str) -> Option<&'static str> {
    match name {
        "obsidian" => Some("Pure black canvas with crisp off-white text & cyan accents"),
        "ember" => Some("Deep warm espresso canvas with cream text & amber accents"),
        "nord" => Some("Cool polar night slate with frost white text & glacier blue"),
        "paper" => Some("Warm off-white daylight canvas with charcoal ink & cobalt"),
        "system" => Some("Theme created from your terminal's colors"),
        "dark" => Some("Classic dark palette on terminal background"),
        "light" => Some("Classic light palette on terminal background"),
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
    let styled = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
        && std::env::var("TERM").as_deref() != Ok("dumb");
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
    format!(
        "\x1b[48;2;{};{};{}m\x1b[38;2;{};{};{}m ● \x1b[0m",
        bg[0], bg[1], bg[2], accent >> 16, (accent >> 8) & 255, accent & 255
    )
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
            description: Some("Theme created from your terminal's colors".into()),
            swatch: None,
        },
        ThemeItem {
            value: "/".into(),
            label: "  automatic".into(),
            description: Some("Use separate themes for light and dark terminal appearance".into()),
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

fn automatic_header() -> [&'static str; 5] {
    [
        "Automatic Theme",
        "",
        "Choose themes for terminal light and dark appearance.",
        "Light/dark detection requires terminal support.",
        "",
    ]
}

fn select_hint(term: &Terminal) -> String {
    format!(
        "  {} to select · {} to go back",
        term.key_label(Key::Enter, "Enter"),
        term.key_label(Key::Cancel, "Esc")
    )
}

fn change_hint(term: &Terminal) -> String {
    format!(
        "  {}/Space to change · {} to cancel",
        term.key_label(Key::Enter, "Enter"),
        term.key_label(Key::Cancel, "Esc")
    )
}

fn draw_theme_list(
    agent: &Agent,
    term: &mut Terminal,
    header: &[&str],
    title: &str,
    description: &str,
    items: &[ThemeItem],
    selected: usize,
    hint: &str,
) -> Result<(), Error> {
    let md = Markdown::for_agent(agent);
    let mut screen = crate::canvas::clear_screen_seq();
    let push_row = |buf: &mut String, row: &str| {
        buf.push_str(&crate::canvas::paint_line(row));
        buf.push_str("\r\n");
    };
    for (index, line) in header.iter().enumerate() {
        let line = crate::footer::truncate(line, term.width, "…");
        let painted = if index == 0 {
            md.bold(&md.paint("accent", &line))
        } else {
            md.paint("muted", &line)
        };
        push_row(&mut screen, &painted);
    }
    push_row(
        &mut screen,
        &md.bold(&md.paint("accent", &crate::footer::truncate(title, term.width, "…"))),
    );
    if !description.is_empty() {
        push_row(&mut screen, "");
        push_row(
            &mut screen,
            &md.paint("muted", &crate::footer::truncate(description, term.width, "…")),
        );
    }
    push_row(&mut screen, "");
    let label_width = (items
        .iter()
        .map(|item| unicode_width::UnicodeWidthStr::width(item.label.as_str()))
        .max()
        .unwrap_or(0)
        + 2)
    .clamp(12, 32);
    // Fit the terminal: rows already drawn, plus the position line, a blank and
    // the hint below the list. Otherwise the title and selection scroll away.
    let above = screen.matches("\r\n").count();
    let room = term.height.saturating_sub(above + 3).max(1);
    let visible = items.len().min(10).min(room);
    let start = selected
        .saturating_sub(visible / 2)
        .min(items.len() - visible);
    for (index, item) in items.iter().enumerate().skip(start).take(visible) {
        let marker = if index == selected { "→ " } else { "  " };
        let selected_row = index == selected;
        let chip = item.swatch.as_deref().unwrap_or("");
        let max_content = term.width.saturating_sub(if chip.is_empty() { 4 } else { 8 });
        let mut line = format!("{marker}{}", clipped(&item.label, max_content));
        let column = label_width.min(max_content);
        let description_width = max_content.saturating_sub(column);
        if let Some(description) = &item.description
            && term.width > 40
            && description_width > 10
        {
            let label = clipped(&item.label, column.saturating_sub(2));
            let gap = column.saturating_sub(unicode_width::UnicodeWidthStr::width(label.as_str()));
            let detail = format!(
                "{}{}",
                " ".repeat(gap),
                clipped(description, description_width)
            );
            line = format!("{marker}{label}");
            if selected_row {
                line.push_str(&detail);
            } else {
                line.push_str(&md.paint("muted", &detail));
            }
        }
        let rest = line.strip_prefix(marker).unwrap_or(&line);
        let chip = if chip.is_empty() { String::new() } else { format!("{chip} ") };
        // The chip carries its own colours; the selection style resumes after it.
        let painted = if selected_row {
            format!("{}{chip}{}", crate::canvas::selected_row(marker), crate::canvas::selected_row(rest))
        } else {
            format!("{marker}{chip}{rest}")
        };
        push_row(&mut screen, &painted);
    }
    if items.len() > visible {
        let position = format!("  ({}/{})", selected + 1, items.len());
        push_row(
            &mut screen,
            &md.paint("muted", &clipped(&position, term.width.saturating_sub(2))),
        );
    }
    push_row(&mut screen, "");
    // A sample of what the interface will look like in this theme, if the screen has room.
    let used = screen.matches("\r\n").count() + 2;
    let sample = sample_preview(&md, term.width.min(100), term.height.saturating_sub(used));
    for row in &sample {
        push_row(&mut screen, row);
    }
    if !sample.is_empty() {
        push_row(&mut screen, "");
    }
    push_row(
        &mut screen,
        &md.paint("dim", &crate::footer::truncate(hint, term.width, "…")),
    );
    term.output.write_all(screen.as_bytes())?;
    term.output.flush()?;
    Ok(())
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
    let md = Markdown::for_agent(agent);
    let mut screen = crate::canvas::clear_screen_seq();
    let push_row = |buf: &mut String, row: &str| {
        buf.push_str(&crate::canvas::paint_line(row));
        buf.push_str("\r\n");
    };
    for (index, line) in automatic_header().iter().enumerate() {
        let line = crate::footer::truncate(line, term.width, "…");
        let painted = if index == 0 {
            md.bold(&md.paint("accent", &line))
        } else {
            md.paint("muted", &line)
        };
        push_row(&mut screen, &painted);
    }
    for (index, (label, value, _)) in items.iter().enumerate() {
        let marker = if index == selected { "→ " } else { "  " };
        let line = crate::footer::truncate(&format!("{marker}{label:<11}  {value}"), term.width, "…");
        let painted = if index == selected {
            crate::canvas::selected_row(&line)
        } else {
            line
        };
        push_row(&mut screen, &painted);
    }
    push_row(&mut screen, "");
    push_row(
        &mut screen,
        &md.paint(
            "dim",
            &crate::footer::truncate(&format!("  {}", items[selected].2), term.width, "…"),
        ),
    );
    push_row(
        &mut screen,
        &md.paint(
            "dim",
            &crate::footer::truncate(&change_hint(term), term.width, "…"),
        ),
    );
    term.output.write_all(screen.as_bytes())?;
    term.output.flush()?;
    Ok(())
}

fn nested_theme_menu(
    agent: &mut Agent,
    term: &mut Terminal,
    state: &ThemeState,
    light: bool,
) -> Result<Option<String>, Error> {
    let (title, description, current) = if light {
        (
            "Light Theme",
            "Select the theme to use for light terminal appearance",
            &state.light,
        )
    } else {
        (
            "Dark Theme",
            "Select the theme to use for dark terminal appearance",
            &state.dark,
        )
    };
    let items = theme_items(&state.available, current);
    let mut selected = state
        .available
        .iter()
        .position(|name| name == current)
        .unwrap_or(0);
    loop {
        draw_theme_list(
            agent,
            term,
            &automatic_header(),
            title,
            description,
            &items,
            selected,
            &select_hint(term),
        )?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => return Ok(None),
            Key::Up => {
                selected = (selected + state.available.len() - 1) % state.available.len();
                let preview = state.available[selected].clone();
                preview_theme(agent, &preview, &state.available);
            }
            Key::Down => {
                selected = (selected + 1) % state.available.len();
                let preview = state.available[selected].clone();
                preview_theme(agent, &preview, &state.available);
            }
            Key::Enter => return Ok(Some(state.available[selected].clone())),
            _ => {}
        }
    }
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
            let mut selected = items
                .iter()
                .position(|item| item.value == state.single)
                .unwrap_or(0);
            loop {
                draw_theme_list(
                    agent,
                    term,
                    &[],
                    "Theme",
                    "Select a theme, or choose automatic to follow terminal appearance.",
                    &items,
                    selected,
                    &select_hint(term),
                )?;
                match term.key()? {
                    Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => {
                        agent.settings.theme_preview = None;
                        return Ok(None);
                    }
                    Key::Up => {
                        selected = (selected + items.len() - 1) % items.len();
                        let preview = if items[selected].value == "/" {
                            state.pair()
                        } else {
                            items[selected].value.clone()
                        };
                        preview_theme(agent, &preview, &state.available);
                    }
                    Key::Down => {
                        selected = (selected + 1) % items.len();
                        let preview = if items[selected].value == "/" {
                            state.pair()
                        } else {
                            items[selected].value.clone()
                        };
                        preview_theme(agent, &preview, &state.available);
                    }
                    Key::Enter => {
                        let next = items[selected].value.clone();
                        if next == "/" {
                            state.mode = ThemeMode::Automatic;
                            let preview = state.pair();
                            preview_theme(agent, &preview, &state.available);
                            break;
                        }
                        state.single = next.clone();
                        agent.settings.theme_preview = None;
                        let saved = apply(agent, sink, setting, &next)?;
                        return Ok(Some(saved));
                    }
                    _ => {}
                }
            }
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
                format!(
                    "Unknown theme \"{query}\". Available themes: {}",
                    available.join(", ")
                )
            })?;
        let saved = apply(agent, sink, setting, &matched)?;
        let _ = Markdown::for_agent(agent);
        return Ok(Some(saved));
    }
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    let chosen = select(agent, sink, &mut term, setting)?;
    let _ = Markdown::for_agent(agent);
    Ok(chosen)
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
        .map(|(id, name, desc)| ThemeItem {
            value: (*id).to_owned(),
            label: (*name).to_owned(),
            description: Some((*desc).to_owned()),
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
        // Hint items in priority order; only whole items that fit are shown.
        let items_hint = [
            format!("{} save", term.key_label(Key::Enter, "Enter")),
            format!("{} skip", term.key_label(Key::Cancel, "Esc")),
            "↑↓ preview".to_owned(),
            format!("c color-blind: {}", if agent.settings.color_blind { "on" } else { "off" }),
        ];
        let mut hint = String::from(" ");
        for (n, item) in items_hint.iter().enumerate() {
            let piece = if n == 0 { format!(" {item}") } else { format!(" · {item}") };
            if unicode_width::UnicodeWidthStr::width(format!("{hint}{piece}").as_str()) > term.width.saturating_sub(1) {
                break;
            }
            hint.push_str(&piece);
        }
        // The intro wraps rather than being cut; a short terminal gets a one-row title.
        let intro = crate::session_picker::wrap_with_hang(
            "Choose a color mode to get started — change it anytime with /theme.",
            "",
            "",
            term.width.saturating_sub(1).max(20),
        );
        let mut header: Vec<&str> = vec!["Welcome to Typo"];
        header.extend(intro.iter().map(String::as_str));
        header.push("");
        let compact = term.height < header.len() + 2 + items.len() + 2;
        let (header, title): (&[&str], &str) = if compact {
            (&[], "Welcome to Typo · Color Mode")
        } else {
            (&header, "Color Mode")
        };
        draw_theme_list(
            agent,
            &mut term,
            header,
            title,
            "",
            &items,
            selected,
            &hint,
        )?;
        match term.key()? {
            Key::Cancel => {
                // "Esc skip": keep the fullscreen default (obsidian) and save it, so the
                // picker does not come back on every launch.
                agent.settings.theme_preview = None;
                agent.settings.color_blind = color_blind_at_start;
                let _ = apply(agent, sink, setting, "obsidian")?;
                let _ = Markdown::for_agent(agent);
                return Ok(());
            }
            Key::Interrupt | Key::Eof | Key::Delete => {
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
