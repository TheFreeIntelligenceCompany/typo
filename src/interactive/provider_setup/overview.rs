//! `/provider` with no argument: everything connected and what is left on each, drawn
//! by the panel's own view and moved by the panel's own keys, so it lines up with `/panel`.

use super::SavedProvider;
use crate::Error;
use crate::balance::{Account, Read};
use crate::interactive::panel::view::{self, Item, Line, Target, Tone, dim, plain};
use crate::interactive::panel::{Pointer, Searched, Step};
use crate::plan_usage::Plan;
use crate::terminal::{Key, Mode, Terminal};
use std::io::Write;
use std::time::{Duration, Instant};

/// What was chosen.
pub(super) enum Pick {
    /// A saved provider, by its place in the list it was given.
    Provider(usize),
    /// The ways to connect something: a provider, a model, a coding agent, an address.
    Connect,
}

const CONNECT: &str = "connect";
const TOP_UP: &str = "https://openrouter.ai/settings/credits";
/// How long new hairlines take to grow in.
const GROW: Duration = Duration::from_millis(300);

const GROUPS: [&str; 4] = ["Subscriptions", "Pay as you go", "On your computer or network", "Free"];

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

fn group(p: &SavedProvider, claude: Option<&ClaudeNow>) -> &'static str {
    let subscription = match claude {
        Some(c) if p.id == crate::claude_code::PROVIDER => c.subscription,
        _ => p.subscription,
    };
    if crate::freepi::is_freepi_provider(&p.id) {
        "Free"
    } else if p.local {
        "On your computer or network"
    } else if subscription {
        "Subscriptions"
    } else {
        "Pay as you go"
    }
}

/// Muted while healthy; warning when low; error when nothing is left.
fn money_tone(amount: f64) -> Tone {
    match amount {
        a if a <= 0.0 => Tone::Bad,
        a if a < crate::balance::LOW_BALANCE => Tone::Warn,
        _ => Tone::Dim,
    }
}

/// Claude Code as it stands now: Typo learns who pays only once it has run.
#[derive(Clone, Debug, Default, PartialEq)]
struct ClaudeNow {
    reading: bool,
    billed: bool,
    status: String,
    subscription: bool,
}

/// Why Claude shows no limits when a key or a cloud account may pay. `unknown`: Claude Code
/// has not said yet what pays, and a key in the terminal would.
fn claude_billed_words(unknown: bool) -> &'static str {
    if unknown {
        "A key in this terminal may pay for Claude Code. Typo asks what should pay before your first Claude message, and reads no limits until then."
    } else {
        "A key or a cloud account pays for Claude Code, so there are no limits to show."
    }
}

/// What the background gave since the last tick.
#[derive(Default)]
struct Live {
    accounts: Vec<(String, Account)>,
    claude: Option<ClaudeNow>,
}

/// The value at the right of a row: a subscription's tightest limit, a balance, or a status.
fn note(p: &SavedProvider, account: Option<&Account>, claude: Option<&ClaudeNow>, now: u64) -> ((Tone, String), Option<f64>) {
    if let Some((left, value, tone)) = plan(&p.id).and_then(|plan| crate::interactive::panel::usage_row(&plan, now)) {
        return ((tone, value), Some(left));
    }
    if p.id == crate::claude_code::PROVIDER {
        let words = match claude {
            Some(c) if c.reading => "reading…".to_owned(),
            Some(c) => c.status.clone(),
            None => p.status.clone(),
        };
        return ((Tone::Dim, words), Some(-1.0));
    }
    if let Some(account) = account {
        let value = match (&account.balance, &account.limit) {
            (Read::Known((amount, currency)), _) => (money_tone(*amount), crate::balance::money(*amount, currency)),
            (_, Read::Known(Some((_, left, _)))) => (money_tone(*left), crate::balance::money(*left, "USD")),
            (Read::Reading, _) => (Tone::Dim, "reading…".to_owned()),
            _ => (Tone::Dim, "not available".to_owned()),
        };
        return (value, Some(-1.0));
    }
    let status = if crate::freepi::is_freepi_provider(&p.id) {
        "signed in".to_owned()
    } else if p.model.is_some() {
        "connected".to_owned()
    } else {
        p.status.clone()
    };
    ((Tone::Dim, status), Some(-1.0))
}

/// The rows by group; then, set apart, the row to connect more.
fn items(saved: &[SavedProvider], live: &Live, now: u64, grow: f64) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for name in GROUPS {
        for (i, p) in saved.iter().enumerate().filter(|(_, p)| group(p, live.claude.as_ref()) == name) {
            let account = live.accounts.iter().find(|(id, _)| *id == p.id).map(|(_, a)| a);
            let (note, meter) = note(p, account, live.claude.as_ref(), now);
            items.push(Item {
                id: format!("{i}"),
                group: name.into(),
                mark: if p.active { (Tone::Plain, "✓") } else { (Tone::Dim, " ") },
                title: short_name(p),
                note,
                actions: Vec::new(),
                meter: meter.map(|m| if m >= 0.0 { m * grow } else { m }),
            });
        }
    }
    items.push(Item { id: CONNECT.to_owned(), mark: (Tone::Dim, "+"), title: "Connect another".to_owned(), ..Item::default() });
    items
}

/// `Balance                 $24.10`, the value at the right of `width`.
fn value_line(name: &str, value: &str, width: usize) -> String {
    let pad = width.saturating_sub(crate::width::visible_width(name) + crate::width::visible_width(value)).max(2);
    format!("{name}{}{value}", " ".repeat(pad))
}

fn balance_lines(p: &SavedProvider, account: &Account, width: usize, grow: f64) -> Vec<Line> {
    let mut lines = Vec::new();
    match &account.balance {
        Read::Known((amount, currency)) => {
            let tone = if money_tone(*amount) == Tone::Dim { Tone::Plain } else { money_tone(*amount) };
            lines.push((tone, value_line("Balance", &crate::balance::money(*amount, currency), width)));
        }
        Read::Reading => lines.push(dim(value_line("Balance", "reading…", width))),
        Read::Failed => lines.push(dim(value_line("Balance", "not available", width))),
    }
    if p.id == "openrouter" {
        match &account.limit {
            Read::Known(Some((limit, left, reset))) => {
                let share = if *limit > 0.0 { left / limit * 100.0 } else { 0.0 };
                lines.extend([
                    plain(""),
                    plain("This key's limit"),
                    (crate::interactive::panel::usage_tone(share), crate::balance::meter(share * grow, width)),
                    dim(crate::balance::limit_text(*left, *limit, reset.as_deref())),
                ]);
            }
            Read::Known(None) => lines.extend([plain(""), dim("This key has no limit of its own.")]),
            Read::Failed => lines.extend([plain(""), dim(value_line("This key's limit", "not available", width))]),
            Read::Reading => {}
        }
        lines.extend([plain(""), plain("Auto top-up"), dim("Set on OpenRouter's site. T opens it.")]);
    }
    lines.push(plain(""));
    lines
}

/// The right side for one provider: what is left, then its status in plain words.
#[allow(clippy::too_many_arguments)]
fn detail(p: &SavedProvider, account: Option<&Account>, claude: Option<&ClaudeNow>, reads: bool, now: u64, offset: i64, width: usize, grow: f64) -> Vec<Line> {
    let width = width.min(46);
    let mut lines = Vec::new();
    if let Some(plan) = plan(&p.id) {
        lines.extend(crate::interactive::panel::usage_lines(&plan, width, now, offset, grow));
    }
    if p.id == crate::claude_code::PROVIDER {
        match claude {
            Some(c) if c.billed && c.subscription => lines.extend([dim(claude_billed_words(true)), plain("")]),
            Some(c) if c.billed => lines.extend([dim(claude_billed_words(false)), plain("")]),
            Some(c) if c.reading => lines.extend([dim("Reading its limits…"), plain("")]),
            _ => {}
        }
    }
    if let Some(account) = account {
        lines.extend(balance_lines(p, account, width, grow));
    } else if reads {
        lines.extend([dim("Its address was changed, or it has no key, so Typo does not read its balance."), plain("")]);
    }
    if let Some(model) = &p.model {
        lines.push(plain(format!("In use now, with {model}.")));
    }
    // What the status says beyond "in use · model" and "connected", which are said already;
    // when the row shows the status itself, it is in the title too.
    let model = p.model.as_deref();
    let rest: Vec<&str> = p.status.split(" · ").filter(|part| !matches!(*part, "in use" | "connected") && Some(*part) != model).collect();
    let in_title = p.model.is_none() && plan(&p.id).is_none() && account.is_none();
    if !rest.is_empty() && !in_title {
        lines.push(dim(capital(&rest.join(", "))));
    }
    if crate::freepi::is_freepi_provider(&p.id) {
        lines.push(dim("FreePi adds web search to any model."));
    }
    lines
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| format!("{}{}.", c.to_uppercase(), chars.as_str()))
}

fn connect_lines(nothing: bool) -> Vec<Line> {
    let mut lines = if nothing { vec![plain("Nothing is connected yet. Pick one of these to start."), plain("")] } else { Vec::new() };
    lines.extend([
        plain("Connect a provider"),
        plain("Add a model by its ID"),
        plain("External coding agents"),
        plain("Add a provider by address"),
        plain(""),
        dim("Enter or C shows these. Paste an address or key to add it."),
    ]);
    lines
}

/// The quiet sentence beside the title, from the figures that are known.
fn said(saved: &[SavedProvider], accounts: &[(String, Account)], now: u64, offset: i64) -> Option<String> {
    let mut figures: Vec<crate::balance::Figure> = saved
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
    for (id, account) in accounts {
        if let (Read::Known((amount, currency)), Some(p)) = (&account.balance, saved.iter().find(|p| p.id == *id)) {
            figures.push(crate::balance::Figure::Balance { name: short_name(p), amount: *amount, text: crate::balance::money(*amount, currency) });
        }
    }
    crate::balance::sentence(&figures, now, offset)
}

/// How far the hairlines have grown, from 0 to 1, this long after figures first showed.
fn grown_by(since: Option<Duration>, still: bool) -> f64 {
    match since {
        Some(since) if !still => (since.as_secs_f64() / GROW.as_secs_f64()).min(1.0),
        _ => 1.0,
    }
}

/// Lines grow in only where the terminal wants motion.
fn still() -> bool {
    std::env::var("TERM").is_ok_and(|t| t == "dumb") || std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
}

/// A provider whose balance can be read: its official address and its main key.
struct Reads {
    id: String,
    home: &'static str,
    key: String,
}

/// The providers whose balance may be read, and only from their own official address.
fn targets(saved: &[SavedProvider], registry: &crate::catalog::ProviderRegistrations) -> Vec<Reads> {
    let Ok(dir) = crate::resources::agent_dir() else { return Vec::new() };
    let disk = crate::resources::config(&dir, "models.json").unwrap_or_else(|_| json::JsonValue::new_object());
    saved
        .iter()
        .filter(|p| matches!(p.id.as_str(), "openrouter" | "deepseek"))
        .filter_map(|p| {
            let home = crate::balance::configured_official(&p.id, registry.registered(&p.id), &disk)?;
            // The balance belongs to the account: the main key, also from the environment.
            let key = crate::connection::provider_key(&p.id, registry).ok().flatten()?;
            Some(Reads { id: p.id.clone(), home, key })
        })
        .collect()
}

/// Shows the overview until something is picked or it is closed. `typed` is the search,
/// kept for adding an address; `at` is the row to come back to.
pub(super) fn show(
    saved: &[SavedProvider],
    typed: &mut String,
    at: &mut Option<usize>,
    note: &str,
    registry: &crate::catalog::ProviderRegistrations,
    offline: bool,
    // The folder to start Claude Code in, when it is listed.
    claude: Option<std::path::PathBuf>,
) -> Result<Option<Pick>, Error> {
    let targets = targets(saved, registry);
    let claude_model = saved.iter().find(|p| p.id == crate::claude_code::PROVIDER).and_then(|p| p.model.clone());
    let ran_before = crate::claude_code::ran_before();
    // Who pays reads settings: asked again only now and then.
    let mut claude_now: Option<(Instant, ClaudeNow)> = None;
    // Dropped on the way out, which cancels what is still being read.
    let mut reader = crate::balance::Reader::default();
    let mut term = Terminal::open(Mode::TreeSelector)?;
    term.wheel(true)?;
    // Asked on every tick; both limit themselves to once a minute.
    let result = drive(&mut term, saved, typed, at, note, &mut || {
        crate::plan_usage::refresh_codex(registry, offline);
        for t in &targets {
            reader.ask(&t.id, t.home, &t.key, offline);
        }
        let accounts = targets.iter().filter_map(|t| Some((t.id.clone(), crate::balance::account(&t.id)?))).collect();
        let claude = claude.as_ref().map(|cwd| {
            crate::claude_code::refresh_limits(cwd, claude_model.as_deref(), offline);
            let reading = crate::claude_code::reading_limits();
            if claude_now.as_ref().is_none_or(|(at, known)| at.elapsed() > Duration::from_secs(1) || known.reading != reading) {
                let (paid, _) = crate::claude_code::paid_by();
                let now = ClaudeNow {
                    reading,
                    billed: crate::claude_code::billed(),
                    status: crate::claude_code::status_words(ran_before || crate::claude_code::ran_before(), claude_model.is_some(), paid),
                    subscription: crate::claude_code::is_subscription(paid),
                };
                claude_now = Some((Instant::now(), now));
            }
            claude_now.as_ref().map(|(_, now)| now.clone()).unwrap_or_default()
        });
        Live { accounts, claude }
    });
    // A read of Claude's limits stops with the page; it is reaped in the background.
    crate::claude_code::stop_limits();
    crate::modal::forget();
    term.wheel(false)?;
    drop(reader);
    result
}

#[allow(clippy::too_many_lines)]
fn drive(
    term: &mut Terminal,
    saved: &[SavedProvider],
    typed: &mut String,
    at: &mut Option<usize>,
    note: &str,
    read: &mut dyn FnMut() -> Live,
) -> Result<Option<Pick>, Error> {
    let offset = crate::session::local_utc_offset_ms().unwrap_or(0);
    let mut filtering = false;
    let mut index = 0;
    let mut scroll = 0;
    let mut drawn: Vec<String> = Vec::new();
    let mut notice: Option<Line> = (!note.is_empty()).then(|| (Tone::Good, note.to_owned()));
    let mut placed = false;
    // When figures first showed on this page; they grow in from then.
    let mut grown: Option<Instant> = None;
    let still = still();
    loop {
        let now = crate::session::millis() / 1000;
        let live = read();
        let accounts = &live.accounts;
        let figures = saved.iter().any(|p| plan(&p.id).is_some())
            || accounts.iter().any(|(_, a)| matches!(a.balance, Read::Known(_)) || matches!(a.limit, Read::Known(Some(_))));
        if figures && grown.is_none() {
            grown = Some(Instant::now());
        }
        let grow = grown_by(grown.map(|start| start.elapsed()), still);
        let mut items = items(saved, &live, now, grow);
        if !typed.is_empty() {
            items.retain(|i| {
                let p = i.id.parse::<usize>().ok().and_then(|n| saved.get(n));
                let (id, status) = p.map_or(("", ""), |p| (p.id.as_str(), p.status.as_str()));
                crate::interactive::panel::matches(typed, &[&i.title, &i.note.1, &i.group, id, status])
            });
        }
        if !placed {
            placed = true;
            // `usize::MAX` stands for the row that connects more.
            let id = at.map(|a| if a == usize::MAX { CONNECT.to_owned() } else { a.to_string() });
            if let Some(i) = id.and_then(|id| items.iter().position(|it| it.id == id)) {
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
            (Some(p), _) => {
                let account = accounts.iter().find(|(id, _)| *id == p.id).map(|(_, a)| a);
                detail(p, account, live.claude.as_ref(), matches!(p.id.as_str(), "openrouter" | "deepseek"), now, offset, right, grow)
            }
            (None, Some(CONNECT)) => connect_lines(saved.is_empty()),
            _ => Vec::new(),
        };
        let shown = masked(typed);
        let empty = vec![plain(format!("Nothing matches \"{shown}\". Enter adds it as a provider."))];
        let list = view::List { items: &items, selected: index, detail: &detail, full: false, scroll, empty: &empty };
        let mut body = view::body(&list, inner, room);
        let max_scroll = body.max_scroll;
        scroll = scroll.min(max_scroll);
        body.keys = vec![("↑↓ move".into(), 5), ("Enter open".into(), 1), ("C connect".into(), 2)];
        let openrouter = picked.is_some_and(|p| p.id == "openrouter");
        if openrouter {
            body.keys.push(("T top up".into(), 3));
        }
        body.keys.push(("/ search".into(), 4));
        body.keys.push((if filtering || !typed.is_empty() { "Esc show all" } else { "Esc close" }.into(), 0));
        let search = view::Search { text: &shown, typing: filtering, found: items.len() };
        let sentence = said(saved, &accounts, now, offset);
        let (rows, hits) = view::titled("Providers", sentence.as_deref(), body, notice.as_ref(), &search, width, height);
        if rows != drawn {
            term.output.write_all(view::frame(&rows, width).as_bytes())?;
            term.output.flush()?;
            drawn = rows;
        }
        // Short waits only while lines grow; a key ends any wait at once.
        let wait = if grow < 1.0 { Duration::from_millis(16) } else { Duration::from_millis(100) };
        let Some(mut key) = term.wait_key(wait)? else { continue };
        if matches!(key, Key::Resize) {
            drawn.clear();
            continue;
        }
        let last = items.len().saturating_sub(1);
        if let Key::Mouse(mouse) = key {
            match crate::interactive::panel::pointer(&hits, mouse, height, false) {
                Pointer::Move(step) => {
                    // The wheel stops at the ends, as in the panel.
                    if (step == Key::Up && index == 0) || (step == Key::Down && index >= last) {
                        continue;
                    }
                    key = step;
                }
                Pointer::Scroll => {}
                Pointer::At(Target::Row(i)) if i != index => {
                    index = i;
                    scroll = 0;
                    notice = None;
                    continue;
                }
                Pointer::At(Target::Row(_)) => key = Key::Enter,
                Pointer::At(Target::Key(k)) => key = k,
                Pointer::At(_) | Pointer::Nothing => continue,
            }
        }
        if filtering {
            match crate::interactive::panel::search_key(typed, term, key, items.len(), index)? {
                // Text that matches nothing, such as an address or a key, is added.
                Searched::Enter if items.is_empty() => return Ok(Some(Pick::Connect)),
                Searched::Enter | Searched::Cancel => filtering = false,
                Searched::Select(i) => index = i,
                Searched::Typed => index = 0,
            }
            notice = None;
            continue;
        }
        let page = room.saturating_sub(3).max(1);
        match crate::interactive::panel::step(key, items.len(), index, false, scroll, max_scroll, page) {
            Some(Step::Select(i)) => {
                index = i;
                scroll = 0;
                notice = None;
                continue;
            }
            Some(Step::Scroll(to)) => {
                scroll = to;
                continue;
            }
            None => {}
        }
        match key {
            Key::Cancel | Key::Interrupt | Key::Text('q' | 'Q') if !typed.is_empty() => typed.clear(),
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Text('q' | 'Q') => return Ok(None),
            Key::Text('/') => filtering = true,
            Key::Text('c' | 'C') => return Ok(Some(Pick::Connect)),
            Key::Text('t' | 'T') if openrouter => {
                notice = Some(if crate::freepi::auth::open_browser(TOP_UP) {
                    (Tone::Dim, "Opened OpenRouter's credits page in your browser.".to_owned())
                } else {
                    (Tone::Dim, format!("Open {TOP_UP} in your browser."))
                });
                continue;
            }
            Key::Enter if items.is_empty() && !typed.is_empty() => return Ok(Some(Pick::Connect)),
            Key::Enter => {
                *at = chosen.as_deref().map(|id| id.parse().unwrap_or(usize::MAX));
                return Ok(Some(match chosen.as_deref().map(str::parse::<usize>) {
                    Some(Ok(n)) => Pick::Provider(n),
                    _ => Pick::Connect,
                }));
            }
            Key::Paste => {
                // A pasted address or key opens the search with it, a key hidden.
                let pasted = crate::interactive::strip_ansi_and_controls(&term.paste()?.replace(['\r', '\n', '\t'], " "), false);
                *typed = pasted.trim().to_owned();
                filtering = !typed.is_empty();
                index = 0;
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

    #[test]
    fn lines_grow_in_once_over_300_ms_unless_the_terminal_wants_stillness() {
        use std::time::Duration;
        assert_eq!(super::grown_by(Some(Duration::ZERO), false), 0.0);
        assert!((super::grown_by(Some(Duration::from_millis(150)), false) - 0.5).abs() < 1e-9);
        assert_eq!(super::grown_by(Some(Duration::from_secs(5)), false), 1.0);
        assert_eq!(super::grown_by(Some(Duration::ZERO), true), 1.0);
        assert_eq!(super::grown_by(None, false), 1.0);
    }

    #[test]
    fn claude_without_limits_says_why_in_words_that_fit_its_group() {
        assert!(super::claude_billed_words(true).contains("asks what should pay"));
        assert!(super::claude_billed_words(false).contains("no limits to show"));
    }

    #[test]
    fn low_balances_are_coloured_and_healthy_ones_quiet() {
        use super::Tone;
        assert_eq!(super::money_tone(24.1), Tone::Dim);
        assert_eq!(super::money_tone(4.99), Tone::Warn);
        assert_eq!(super::money_tone(0.0), Tone::Bad);
        assert_eq!(super::value_line("Balance", "$24.10", 20), "Balance       $24.10");
        assert_eq!(super::capital("key not checked, 2 keys"), "Key not checked, 2 keys.");
    }
}
