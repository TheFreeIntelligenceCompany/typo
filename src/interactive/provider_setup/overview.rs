//! `/provider` with no argument: everything connected and what is left on each, drawn
//! by the panel's own view so it lines up with `/panel`.

use super::SavedProvider;
use crate::Error;
use crate::interactive::panel::view::{self, Item, Line, Target, Tone, dim, plain};
use crate::plan_usage::Plan;
use crate::terminal::{Key, Mode, Terminal};
use std::io::Write;
use std::time::Duration;

/// What was chosen.
pub(super) enum Pick {
    /// A saved provider, by its place in the list it was given.
    Provider(usize),
    /// The ways to connect something: a provider, a model, a coding agent, an address.
    Connect,
}

const CONNECT: &str = "connect";
const TOP_UP: &str = "https://openrouter.ai/settings/credits";

fn plan(id: &str) -> Option<Plan> {
    crate::plan_usage::all().into_iter().find(|(p, _)| *p == id).map(|(_, plan)| plan)
}

fn short_name(p: &SavedProvider) -> String {
    match p.id.as_str() {
        crate::claude_code::PROVIDER => "Claude".to_owned(),
        crate::plan_usage::CODEX => "Codex".to_owned(),
        _ => p.name.clone(),
    }
}

fn group(p: &SavedProvider) -> &'static str {
    if crate::freepi::is_freepi_provider(&p.id) {
        "Free"
    } else if p.account || p.id == crate::claude_code::PROVIDER || p.id == crate::plan_usage::CODEX {
        "Subscriptions"
    } else {
        "Pay as you go"
    }
}

/// The rows, grouped as Subscriptions, Pay as you go, Free; then the row to connect more.
fn items(saved: &[SavedProvider], now: u64) -> Vec<Item> {
    let order = ["Subscriptions", "Pay as you go", "Free"];
    let mut items: Vec<Item> = Vec::new();
    for name in order {
        for (i, p) in saved.iter().enumerate().filter(|(_, p)| group(p) == name) {
            let figures = plan(&p.id).and_then(|plan| crate::interactive::panel::usage_row(&plan, now));
            let (note, meter) = match figures {
                Some((left, value, tone)) => ((tone, value), Some(left)),
                // Right-aligned like a figure, without a hairline.
                None if crate::freepi::is_freepi_provider(&p.id) => ((Tone::Dim, "signed in".to_owned()), Some(-1.0)),
                None if p.status.starts_with("in use") => ((Tone::Dim, "connected".to_owned()), Some(-1.0)),
                None => ((Tone::Dim, p.status.clone()), Some(-1.0)),
            };
            items.push(Item {
                id: format!("{i}"),
                group: name.into(),
                mark: if p.active { (Tone::Plain, "✓") } else { (Tone::Dim, " ") },
                title: short_name(p),
                note,
                actions: Vec::new(),
                meter,
            });
        }
    }
    items.push(Item { id: CONNECT.to_owned(), group: " ".into(), mark: (Tone::Dim, "+"), title: "Connect another".to_owned(), ..Item::default() });
    items
}

/// The right side for one provider: its status, then every limit it has.
fn detail(p: &SavedProvider, now: u64, offset: i64, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    if let Some(plan) = plan(&p.id) {
        lines.extend(crate::interactive::panel::usage_lines(&plan, width.min(46), now, offset));
    }
    lines.push(dim(p.status.clone()));
    if p.has_key && !p.stored {
        lines.push(dim("Its key comes from your environment."));
    }
    if crate::freepi::is_freepi_provider(&p.id) {
        lines.push(dim("FreePi adds web search to any model."));
    }
    if p.id == "openrouter" {
        lines.extend([plain(""), plain("Auto top-up"), dim("Set on OpenRouter's site. T opens it.")]);
    }
    lines
}

fn connect_lines(nothing: bool) -> Vec<Line> {
    let mut lines = if nothing { vec![plain("Nothing is connected yet. Pick one of these to start."), plain("")] } else { Vec::new() };
    lines.extend([
        plain("Connect a provider"),
        plain("Add a model by its ID"),
        plain("External coding agents"),
        plain("Add a provider by address"),
        plain(""),
        dim("Enter or C shows these. Typing an address or key in the search adds it."),
    ]);
    lines
}

/// The quiet sentence beside the title, from the figures that are known.
fn said(saved: &[SavedProvider], now: u64, offset: i64) -> Option<String> {
    let figures: Vec<crate::balance::Figure> = saved
        .iter()
        .filter_map(|p| {
            let plan = plan(&p.id)?;
            let window = crate::balance::tightest(&plan.windows, now)?;
            Some(crate::balance::Figure::Limit {
                name: short_name(p),
                left: crate::balance::left(window, now),
                runs_out: crate::balance::runs_out(window, now),
                resets: window.resets,
            })
        })
        .collect();
    crate::balance::sentence(&figures, now, offset)
}

/// Shows the overview until something is picked or it is closed. `typed` is the search,
/// kept for adding an address; `at` is the row to come back to.
pub(super) fn show(saved: &[SavedProvider], typed: &mut String, at: &mut Option<usize>, note: &str) -> Result<Option<Pick>, Error> {
    let mut term = Terminal::open(Mode::TreeSelector)?;
    term.wheel(true)?;
    let result = drive(&mut term, saved, typed, at, note);
    crate::modal::forget();
    term.wheel(false)?;
    result
}

fn drive(term: &mut Terminal, saved: &[SavedProvider], typed: &mut String, at: &mut Option<usize>, note: &str) -> Result<Option<Pick>, Error> {
    let offset = crate::session::local_utc_offset_ms().unwrap_or(0);
    let mut filtering = !typed.is_empty();
    let mut index = 0;
    let mut scroll = 0;
    let mut drawn: Vec<String> = Vec::new();
    let mut notice: Option<Line> = (!note.is_empty()).then(|| (Tone::Good, note.to_owned()));
    let mut placed = false;
    loop {
        let now = crate::session::millis() / 1000;
        let mut items = items(saved, now);
        if !typed.is_empty() {
            let words = typed.to_lowercase();
            items.retain(|i| {
                let p = i.id.parse::<usize>().ok().and_then(|n| saved.get(n));
                let text = format!("{} {} {}", i.title, i.note.1, p.map_or(String::new(), |p| format!("{} {}", p.id, p.status))).to_lowercase();
                words.split_whitespace().all(|w| text.contains(w))
            });
        }
        if !placed {
            placed = true;
            if let Some(i) = at.and_then(|a| items.iter().position(|it| it.id == a.to_string())) {
                index = i;
            }
        }
        index = index.min(items.len().saturating_sub(1));
        let chosen = items.get(index).map(|i| i.id.clone());
        let picked = chosen.as_deref().and_then(|id| id.parse::<usize>().ok()).and_then(|n| saved.get(n));
        term.refresh_dimensions();
        let (width, height) = (term.width, term.height);
        let (inner, room) = (width.saturating_sub(2), height.saturating_sub(view::CHROME));
        let right = if inner + 2 >= 100 { inner - (inner * 45 / 100).min(70) - 3 } else { inner };
        let detail = match (picked, chosen.as_deref()) {
            (Some(p), _) => detail(p, now, offset, right),
            (None, Some(CONNECT)) => connect_lines(saved.is_empty()),
            _ => Vec::new(),
        };
        let empty = if typed.is_empty() {
            vec![plain("Nothing is connected yet. C connects a provider.")]
        } else {
            vec![plain(format!("Nothing matches \"{}\". Enter adds it as a provider.", masked(typed)))]
        };
        let list = view::List { items: &items, selected: index, detail: &detail, full: false, scroll, empty: &empty };
        let mut body = view::body(&list, inner, room);
        scroll = scroll.min(body.max_scroll);
        body.keys = vec![("↑↓ move".into(), 5), ("Enter open".into(), 1), ("C connect".into(), 2)];
        if picked.is_some_and(|p| p.id == "openrouter") {
            body.keys.push(("T top up".into(), 3));
        }
        body.keys.push(("/ search".into(), 4));
        body.keys.push((if filtering || !typed.is_empty() { "Esc show all" } else { "Esc close" }.into(), 0));
        let shown = masked(typed);
        let search = view::Search { text: &shown, typing: filtering, found: items.len() };
        let sentence = said(saved, now, offset);
        let (rows, hits) = view::titled("Providers", sentence.as_deref(), body, notice.as_ref(), &search, width, height);
        if rows != drawn {
            term.output.write_all(view::frame(&rows, width).as_bytes())?;
            term.output.flush()?;
            drawn = rows;
        }
        let Some(mut key) = term.wait_key(Duration::from_millis(250))? else { continue };
        if matches!(key, Key::Resize) {
            drawn.clear();
            continue;
        }
        if let Key::Mouse(mouse) = key {
            if let Some(step) = mouse.wheel() {
                key = if step < 0 { Key::Up } else { Key::Down };
            } else if mouse.left_press() {
                match hits.iter().find(|h| h.y == mouse.y && h.x.contains(&mouse.x)).map(|h| h.target.clone()) {
                    Some(Target::Row(i)) if i != index => {
                        index = i;
                        scroll = 0;
                        continue;
                    }
                    Some(Target::Row(_)) => key = Key::Enter,
                    Some(Target::Key(k)) => key = k,
                    _ => continue,
                }
            } else {
                continue;
            }
        }
        let last = items.len().saturating_sub(1);
        let open = |id: Option<&str>| match id {
            Some(CONNECT) | None => Pick::Connect,
            Some(n) => n.parse().map_or(Pick::Connect, Pick::Provider),
        };
        if filtering {
            match key {
                Key::Enter if items.is_empty() => return Ok(Some(Pick::Connect)),
                // As in every list: Enter opens the row the search found.
                Key::Enter => {
                    *at = chosen.as_deref().and_then(|id| id.parse().ok());
                    return Ok(Some(open(chosen.as_deref())));
                }
                Key::Up => index = if index == 0 { last } else { index - 1 },
                Key::Down => index = if index >= last { 0 } else { index + 1 },
                Key::Cancel | Key::Interrupt | Key::Eof => {
                    filtering = false;
                    typed.clear();
                }
                Key::Mouse(_) => {}
                key => crate::interactive::panel::type_into(typed, term, key)?,
            }
            notice = None;
            continue;
        }
        match key {
            Key::Cancel | Key::Interrupt | Key::Text('q' | 'Q') if !typed.is_empty() => typed.clear(),
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Text('q' | 'Q') => return Ok(None),
            Key::Up | Key::Text('k') => index = if index == 0 { last } else { index - 1 },
            Key::Down | Key::Text('j') => index = if index >= last { 0 } else { index + 1 },
            Key::Home => index = 0,
            Key::End => index = last,
            Key::PageUp => {
                scroll = scroll.saturating_sub(room.saturating_sub(3).max(1));
                continue;
            }
            Key::PageDown => {
                scroll += room.saturating_sub(3).max(1);
                continue;
            }
            Key::Text('/') => filtering = true,
            Key::Text('c' | 'C') => return Ok(Some(Pick::Connect)),
            Key::Text('t' | 'T') if picked.is_some_and(|p| p.id == "openrouter") => {
                notice = Some(if crate::freepi::auth::open_browser(TOP_UP) {
                    (Tone::Dim, "Opened OpenRouter's credits page in your browser.".to_owned())
                } else {
                    (Tone::Dim, format!("Open {TOP_UP} in your browser."))
                });
                continue;
            }
            Key::Enter => {
                let pick = open(chosen.as_deref());
                *at = chosen.as_deref().and_then(|id| id.parse().ok());
                return Ok(Some(pick));
            }
            // Any other letter starts a search, as the old list did.
            Key::Text(c) if !c.is_control() && c != ' ' => {
                typed.push(c);
                filtering = true;
            }
            Key::Paste => {
                // Pasted text goes into the search, where an address or key can be added.
                crate::interactive::panel::type_into(typed, term, Key::Paste)?;
                filtering = true;
            }
            _ => continue,
        }
        scroll = 0;
        notice = None;
    }
}

/// A key typed into the search is never shown.
fn masked(typed: &str) -> String {
    if super::is_key(typed) { "•".repeat(typed.chars().count().min(24)) } else { typed.to_owned() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_in_the_search_is_never_shown() {
        let key = "sk-or-v1-0123456789abcdef0123456789abcdef";
        assert!(!super::masked(key).contains("sk-or"));
        assert_eq!(super::masked("localhost:8080"), "localhost:8080");
    }
}
