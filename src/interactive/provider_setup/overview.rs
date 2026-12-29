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
    /// Another account of that provider.
    AddAccount(usize),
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

/// The row last opened with Enter, so that the cursor comes back to that very account.
static OPENED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The account whose row was opened last, when it was an account's row.
pub(super) fn opened_account() -> Option<String> {
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).as_deref().and_then(account_of).map(str::to_owned)
}

/// A row's provider: its index in `saved`. An account's row is `<index>:<account id>`.
fn index_of(id: &str) -> Option<usize> {
    id.split(':').next()?.parse().ok()
}

fn account_of(id: &str) -> Option<&str> {
    id.split_once(':').map(|(_, account)| account)
}

/// The accounts of a provider that has two or more, else none: one account keeps one row.
fn accounts_of(p: &SavedProvider) -> Option<crate::accounts::Accounts> {
    if !crate::accounts::several(&p.id) {
        return None;
    }
    let dir = crate::resources::agent_dir().ok()?;
    Some(crate::accounts::of_provider(&dir, &p.id)).filter(rows_of_accounts)
}

/// Accounts get rows of their own when there are several, and also when the ones left are
/// parked with none in use, so that "Use this account" reaches them.
fn rows_of_accounts(accounts: &crate::accounts::Accounts) -> bool {
    accounts.list.len() > 1 || !accounts.list.is_empty() && accounts.active.is_empty()
}

/// The figures key of a provider's row with one account: that account's, also when it is not
/// the first (a Codex sign-in has an id of its own).
fn own_key(p: &SavedProvider) -> String {
    let active = match crate::accounts::several(&p.id) {
        true => crate::resources::agent_dir().map(|dir| crate::accounts::of_provider(&dir, &p.id).active).unwrap_or_default(),
        false => String::new(),
    };
    figures_key(&p.id, &active)
}

/// The key a provider's row and its detail side both read figures under: the account in use's.
fn figures_key(provider: &str, active: &str) -> String {
    if !crate::accounts::several(provider) || active.is_empty() { provider.to_owned() } else { crate::plan_usage::key(provider, active) }
}

type Stamp = Option<(std::time::SystemTime, u64)>;

fn stamp(path: &std::path::Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// auth.json for the page, read again only when its file stamp changed: the page draws often.
fn auth_now(dir: &std::path::Path) -> Option<std::sync::Arc<json::JsonValue>> {
    static READ: std::sync::Mutex<Option<(Stamp, std::sync::Arc<json::JsonValue>)>> = std::sync::Mutex::new(None);
    let stamp = stamp(&dir.join("auth.json"));
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, auth)) = read.as_ref().filter(|(known, _)| *known == stamp && stamp.is_some()) {
        return Some(auth.clone());
    }
    let auth = std::sync::Arc::new(crate::account_records::read(dir, crate::plan_usage::CODEX).ok()?);
    *read = Some((stamp, auth.clone()));
    Some(auth)
}

/// What is known of an account's sign-in: Claude Code's answer, or what a Codex sign-in's token
/// names. Codex needs no program: a record without a token is not signed in.
pub(super) fn sign_in_of(provider: &str, id: &str) -> Option<crate::accounts::Status> {
    if provider == crate::claude_code::PROVIDER {
        return crate::claude_code::status_of(id);
    }
    let dir = crate::resources::agent_dir().ok()?;
    let auth = auth_now(&dir)?;
    match crate::account_records::record(&auth, provider, id)["access"].as_str() {
        Some(token) => Some(crate::codex_responses::who(token)),
        None => Some(crate::accounts::Status::default()),
    }
}

fn short_name(p: &SavedProvider) -> String {
    match p.id.as_str() {
        crate::claude_code::PROVIDER => "Claude".to_owned(),
        crate::plan_usage::CODEX => "Codex".to_owned(),
        CHATGPT if p.account => "ChatGPT".to_owned(),
        _ => p.name.clone(),
    }
}

/// OpenAI's own provider. Signed in with an account it is named as its sign-in is, not as the
/// one for keys.
const CHATGPT: &str = "openai";

/// A provider's row with one account: its name, and the email it is signed in with when known.
fn row_title(p: &SavedProvider) -> String {
    let email = p.account.then(|| {
        let dir = crate::resources::agent_dir().ok()?;
        match p.id.as_str() {
            CHATGPT => auth_now(&dir)?[CHATGPT]["access"].as_str().map(crate::codex_responses::who),
            id if crate::accounts::several(id) => sign_in_of(id, &crate::accounts::of_provider(&dir, id).active),
            _ => None,
        }?.email_shown()
    }).flatten();
    match email {
        Some(email) => format!("{} · {email}", short_name(p)),
        None => short_name(p),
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
    /// It answered without its limits, and Typo asks again soon.
    withheld: bool,
    /// A key is in the terminal and nobody has said yet whether it or the sign-in pays.
    unanswered: bool,
}

/// Why Claude shows no limits when a key or a cloud account may pay. `unanswered`: a key is
/// in the terminal and nobody has chosen yet whether it pays.
fn claude_billed_words(unanswered: bool) -> &'static str {
    if unanswered {
        "A key in this terminal may pay for Claude Code. Choose what pays to see its limits. Press Enter to choose."
    } else {
        "A key or a cloud account pays for Claude Code, so there are no limits to show."
    }
}

/// What the background gave since the last tick.
#[derive(Default, PartialEq)]
struct Live {
    // Rows and details can change in another window without any new usage figures.
    account_files: [Stamp; 2],
    accounts: Vec<(String, Account)>,
    claude: Option<ClaudeNow>,
    plans: Vec<(String, Plan)>,
    /// The keys are still being looked up.
    resolving: bool,
    /// Every read that was running has ended, or it has been long enough: the sentence shows.
    settled: bool,
}

/// The sentence waits this long at most for the reads that are running, so that it does not
/// say "Plenty left." just before a figure that says otherwise.
const SETTLE: Duration = Duration::from_secs(3);

/// Whether the sentence may show: nothing is being read any more, or the wait is over.
fn show_sentence(running: bool, since_open: Duration) -> bool {
    !running || since_open >= SETTLE
}

/// The status in words on the right, unless the row's title says it already. "in use", the
/// model and "connected" are said elsewhere.
fn status_line(status: &str, model: Option<&str>, title_note: &str) -> Option<String> {
    let rest: Vec<&str> = status.split(" · ").filter(|part| !matches!(*part, "in use" | "connected") && Some(*part) != model).collect();
    let words = rest.join(", ");
    (!words.is_empty() && words != title_note).then(|| capital(&words))
}

/// When nothing else is known about a provider, the right side still says something.
fn fallback(claude: bool) -> &'static str {
    if claude { "Its limits show here once Claude Code gives them. Enter opens its models." } else { "Enter opens it: its models, keys and options." }
}

/// The value at the right of a row: a subscription's tightest limit, a balance, or a status.
/// `key`: the figures key of the account the row is for, never another account's.
fn note(p: &SavedProvider, key: &str, account: Option<&Account>, claude: Option<&ClaudeNow>, resolving: bool, now: u64, offset: i64) -> ((Tone, String), Option<f64>) {
    if let Some((left, value, tone)) = plan(key).and_then(|plan| crate::interactive::panel::usage_row(&plan, now, offset)) {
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
    } else if resolving && matches!(p.id.as_str(), "openrouter" | "deepseek") {
        // Its key is still being looked up.
        "reading…".to_owned()
    } else if p.id == crate::plan_usage::CODEX && crate::plan_usage::reading_codex() {
        "reading…".to_owned()
    } else {
        match row_status(&p.status, p.model.as_deref()) {
            words if words == "connected" && p.account => "signed in".to_owned(),
            words => words,
        }
    };
    ((Tone::Dim, status), Some(-1.0))
}

/// The rows by group; then, set apart, the row to connect more.
fn items(saved: &[SavedProvider], live: &Live, now: u64, offset: i64, grow: f64) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for name in GROUPS {
        for (i, p) in saved.iter().enumerate().filter(|(_, p)| group(p, live.claude.as_ref()) == name) {
            let account = live.accounts.iter().find(|(id, _)| *id == p.id).map(|(_, a)| a);
            if let Some(accounts) = accounts_of(p) {
                for each in &accounts.list {
                    let key = crate::plan_usage::key(&p.id, &each.id);
                    let ((tone, value), meter) = match plan(&key).and_then(|plan| crate::interactive::panel::usage_row(&plan, now, offset)) {
                        Some((left, value, tone)) => ((tone, value), Some(left * grow)),
                        None if sign_in_of(&p.id, &each.id).is_some_and(|status| !status.signed_in) => ((Tone::Dim, "not signed in".to_owned()), Some(-1.0)),
                        None if p.id == crate::claude_code::PROVIDER && crate::claude_code::no_limits_given(&each.id) => ((Tone::Dim, "no limits given".to_owned()), Some(-1.0)),
                        None if each.id == accounts.active => note(p, &key, None, live.claude.as_ref(), live.resolving, now, offset),
                        None => ((Tone::Dim, "not read yet".to_owned()), Some(-1.0)),
                    };
                    let in_use = p.active && each.id == accounts.active;
                    items.push(Item {
                        id: format!("{i}:{}", each.id),
                        group: name.into(),
                        mark: if in_use { (Tone::Plain, "✓") } else { (Tone::Dim, " ") },
                        title: crate::accounts::label(&short_name(p), &accounts, &each.id),
                        note: (tone, value),
                        actions: Vec::new(),
                        meter,
                    });
                }
                continue;
            }
            let (note, meter) = note(p, &own_key(p), account, live.claude.as_ref(), live.resolving, now, offset);
            items.push(Item {
                id: format!("{i}"),
                group: name.into(),
                mark: if p.active { (Tone::Plain, "✓") } else { (Tone::Dim, " ") },
                title: row_title(p),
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
fn detail(
    p: &SavedProvider,
    account: Option<&Account>,
    claude: Option<&ClaudeNow>,
    reads: bool,
    resolving: bool,
    now: u64,
    offset: i64,
    width: usize,
    grow: f64,
) -> Vec<Line> {
    let width = width.min(46);
    let mut lines = Vec::new();
    if let Some(plan) = plan(&own_key(p)) {
        lines.extend(crate::interactive::panel::usage_lines(&plan, width, now, offset, grow));
    }
    let is_claude = p.id == crate::claude_code::PROVIDER;
    if is_claude {
        match claude {
            Some(c) if c.billed => lines.extend([dim(claude_billed_words(c.unanswered)), plain("")]),
            Some(c) if c.withheld => lines.extend([dim("Claude did not give its limits just now. Typo asks again in a moment."), plain("")]),
            Some(c) if c.reading => lines.extend([dim("Reading its limits…"), plain("")]),
            _ => {}
        }
    }
    if let Some(account) = account {
        lines.extend(balance_lines(p, account, width, grow));
    } else if reads && resolving {
        lines.extend([dim(value_line("Balance", "reading…", width)), plain("")]);
    } else if reads {
        lines.extend([dim("Its address was changed, or it has no key, so Typo does not read its balance."), plain("")]);
    }
    if let Some(model) = &p.model {
        lines.push(plain(format!("In use now, with {model}.")));
    }
    // Claude's words as they are now, not as they were when the page opened.
    let status = match claude {
        Some(c) if is_claude => c.status.as_str(),
        _ => p.status.as_str(),
    };
    let ((_, title_note), _) = note(p, &own_key(p), account, claude, resolving, now, offset);
    if let Some(line) = status_line(status, p.model.as_deref(), &title_note) {
        lines.push(dim(line));
    }
    let hint = if p.id == CHATGPT && p.account {
        Some("This sign-in holds one account and shows no limits. Sign in to OpenAI Codex with /login codex for both.")
    } else if p.id == crate::plan_usage::CODEX && p.account {
        Some("Have another Codex account? Press A to add it.")
    } else {
        None
    };
    if let Some(hint) = hint {
        if lines.last().is_some_and(|(_, text)| !text.is_empty()) {
            lines.push(plain(""));
        }
        lines.push(dim(hint));
    }
    if crate::freepi::is_freepi_provider(&p.id) {
        lines.push(dim("FreePi adds web search to any model."));
    }
    while lines.last().is_some_and(|(_, text)| text.is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        lines.push(dim(fallback(is_claude)));
    }
    lines
}

/// The right side of one account's row: its limits, then its name, and whether it is used next.
fn account_detail(p: &SavedProvider, id: &str, claude: Option<&ClaudeNow>, now: u64, offset: i64, width: usize, grow: f64) -> Vec<Line> {
    let Some(accounts) = accounts_of(p) else { return Vec::new() };
    let Some(account) = accounts.list.iter().find(|account| account.id == id) else { return Vec::new() };
    let width = width.min(46);
    let mut lines = Vec::new();
    let in_use = account.id == accounts.active;
    let status = sign_in_of(&p.id, id);
    let signed_out = status.as_ref().is_some_and(|status| !status.signed_in);
    match plan(&crate::plan_usage::key(&p.id, id)) {
        Some(plan) => lines.extend(crate::interactive::panel::usage_lines(&plan, width, now, offset, grow)),
        None if signed_out => {}
        None if p.id == crate::claude_code::PROVIDER && crate::claude_code::no_limits_given(id) => lines.extend([dim("Claude Code gives no limits for this account."), plain("")]),
        None if in_use && claude.is_some_and(|c| c.reading) => lines.extend([dim("Reading its limits…"), plain("")]),
        None => lines.extend([dim(if p.id == crate::claude_code::PROVIDER { "Its limits show here once Claude Code gives them." } else { "Its limits show here once Codex gives them." }), plain("")]),
    }
    // The title names the account: here only what Claude Code says of it.
    match &status {
        Some(status) if !status.signed_in => lines.push(plain("Not signed in. Press Enter to sign in.")),
        Some(status) if !status.words().is_empty() => lines.push(plain(status.words())),
        _ => {}
    }
    // A folder the user had already is shown; one Typo made only in "Remove from Typo".
    let made = crate::resources::agent_dir().ok().map(|dir| dir.join(crate::accounts::CLAUDE_FOLDERS));
    // The email says which account it is; the path only when it is not known.
    let email_known = status.as_ref().is_some_and(|status| status.email.is_some());
    if let Some(dir) = account.dir.as_ref().filter(|dir| !email_known && made.as_ref().is_none_or(|made| !dir.starts_with(made))) {
        lines.push(dim(crate::interactive::strip_ansi_and_controls(&dir.display().to_string(), false)));
    }
    match (in_use, p.active) {
        (true, true) => lines.push(dim(match &p.model { Some(model) => format!("In use now, with {model}."), None => "In use now.".to_owned() })),
        (true, false) => lines.push(dim(format!("Used next when you choose {}.", short_name(p)))),
        _ => {}
    }
    lines
}

/// Whether A adds another account to this provider.
fn takes_accounts(p: &SavedProvider) -> bool {
    p.account && crate::accounts::several(&p.id)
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
    // The account in use speaks first: low, with another of the same provider clearly fuller.
    for p in saved {
        let Some(several) = accounts_of(p) else { continue };
        let used = |id: &str| plan(&crate::plan_usage::key(&p.id, id)).and_then(|plan| plan.used_now());
        if let Some(sentence) = crate::accounts::better_sentence(&short_name(p), &several, used) {
            return Some(sentence);
        }
    }
    let mut figures: Vec<crate::balance::Figure> = saved
        .iter()
        .filter_map(|p| {
            // The figures and the name of the account in use.
            let (key, name) = match accounts_of(p) {
                Some(several) => (crate::plan_usage::key(&p.id, &several.active), crate::accounts::label(&short_name(p), &several, &several.active)),
                None => (own_key(p), short_name(p)),
            };
            let plan = plan(&key)?;
            let window = crate::balance::tightest(&plan.windows, now)?;
            Some(crate::balance::Figure::Limit {
                name,
                left: crate::balance::left(window, now),
                runs_out: crate::balance::runs_out(window, now),
                resets: window.resets,
            })
        })
        .collect();
    for (id, account) in accounts {
        let Some(p) = saved.iter().find(|p| p.id == *id) else { continue };
        if let Read::Known((amount, currency)) = &account.balance {
            figures.push(crate::balance::Figure::Balance { name: short_name(p), amount: *amount, text: crate::balance::money(*amount, currency) });
        }
        // The key's own limit counts as a limit, also when the balance could not be read.
        if let Read::Known(Some((limit, left, _))) = &account.limit {
            let share = if *limit > 0.0 { left / limit * 100.0 } else { 0.0 };
            figures.push(crate::balance::Figure::Limit { name: format!("{}'s key limit", short_name(p)), left: share, runs_out: None, resets: 0 });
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
#[derive(Clone)]
struct Reads {
    id: String,
    home: &'static str,
    key: String,
}

/// The keys looked up last, for which providers, and the files they came from as they were.
struct Keys {
    at: Instant,
    ids: Vec<String>,
    files: Vec<Option<(std::time::SystemTime, u64)>>,
    reads: Vec<Reads>,
}

/// Kept between openings, so that a `!command` key runs at most once a minute.
static KEYS: std::sync::Mutex<Option<Keys>> = std::sync::Mutex::new(None);
static LOOKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Keys and addresses are looked up again this often, or when their files change.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

fn keys() -> std::sync::MutexGuard<'static, Option<Keys>> {
    KEYS.lock().unwrap_or_else(|e| e.into_inner())
}

/// When and how big `auth.json` and `models.json` are: a saved or removed key changes them.
fn files() -> Vec<Option<(std::time::SystemTime, u64)>> {
    let Ok(dir) = crate::resources::agent_dir() else { return Vec::new() };
    ["auth.json", "models.json"]
        .iter()
        .map(|name| stamp(&dir.join(name)))
        .collect()
}

/// Whether to look the keys up again.
fn look_again(known: Option<(Duration, &[String], &[Option<(std::time::SystemTime, u64)>])>, ids: &[String], files: &[Option<(std::time::SystemTime, u64)>]) -> bool {
    known.is_none_or(|(ago, known_ids, known_files)| ago >= LOOK_AGAIN || known_ids != ids || known_files != files)
}

/// Where a balance may be read, as `/provider`'s own setup knows where the key goes.
fn official_home(id: &str, registry: &crate::catalog::ProviderRegistrations) -> Option<&'static str> {
    let dir = crate::resources::agent_dir().ok()?;
    let readable = crate::resources::config(&dir, "models.json").is_ok();
    let endpoint = super::setup::known_endpoint(registry, id).ok().flatten();
    let (config, _) = registry.describe_provider(&dir, id).ok()?;
    let headers = config.has_key("headers") || config["models"].members().any(|m| m.has_key("headers"));
    crate::balance::may_send(id, readable, endpoint.as_ref().map(|e| e.base.as_str()), headers)
}

/// Look the keys up in the background. A slow `!command` or a sign-in that waits holds up
/// nobody: the page draws "reading…" meanwhile, and closing it does not wait.
fn look_up(ids: &[String], registry: &crate::catalog::ProviderRegistrations) {
    let now = files();
    let due = {
        let known = keys();
        look_again(known.as_ref().map(|k| (k.at.elapsed(), k.ids.as_slice(), k.files.as_slice())), ids, &now)
    };
    if !due || LOOKING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let (ids, registry) = (ids.to_vec(), registry.clone());
    std::thread::spawn(move || {
        let reads: Vec<Reads> = ids
            .iter()
            .filter_map(|id| {
                let home = official_home(id, &registry)?;
                // The balance belongs to the account: the main key, also from the environment.
                let key = crate::connection::provider_key(id, &registry).ok().flatten()?;
                Some(Reads { id: id.clone(), home, key })
            })
            .collect();
        // A key that is gone takes what it read with it; a changed one starts over when read.
        for id in ids.iter().filter(|id| !reads.iter().any(|r| r.id == **id)) {
            crate::balance::forget(id);
        }
        *keys() = Some(Keys { at: Instant::now(), ids, files: now, reads });
        LOOKING.store(false, std::sync::atomic::Ordering::Release);
    });
}

/// The keys looked up for `ids`, as long as the files they came from are as they are now.
/// A key that was removed, or an address that now leads elsewhere, is never asked with: the
/// page waits for the lookup that follows the change.
fn current<'a>(keys: Option<&'a Keys>, ids: &[String], files: &[Option<(std::time::SystemTime, u64)>]) -> Option<&'a [Reads]> {
    keys.filter(|k| k.ids == ids && k.files == files).map(|k| k.reads.as_slice())
}

/// The ids whose balance Typo can read.
fn balance_ids(saved: &[SavedProvider]) -> Vec<String> {
    saved.iter().filter(|p| matches!(p.id.as_str(), "openrouter" | "deepseek")).map(|p| p.id.clone()).collect()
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
    let ids = balance_ids(saved);
    let claude_model = saved.iter().find(|p| p.id == crate::claude_code::PROVIDER).and_then(|p| p.model.clone());
    let ran_before = crate::claude_code::ran_before();
    let opened = Instant::now();
    // Once the sentence shows, it stays: a read a minute later does not hide it again.
    let mut settled = false;
    // Who pays reads settings: asked again only now and then.
    let mut claude_now: Option<ClaudeNow> = None;
    // Files are looked at once a second; what came from the background, on every tick.
    let mut looked: Option<Instant> = None;
    let mut account_files = [None; 2];
    // Dropped on the way out, which cancels what is still being read.
    let mut reader = crate::balance::Reader::default();
    let mut term = Terminal::open(Mode::TreeSelector)?;
    term.wheel(true)?;
    let result = drive(&mut term, saved, typed, at, note, &mut || {
        let offline = crate::resources::offline(offline);
        let second = looked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
        if second {
            looked = Some(Instant::now());
            if let Ok(dir) = crate::resources::agent_dir() {
                account_files = ["accounts.json", "auth.json"].map(|name| stamp(&dir.join(name)));
            }
            crate::plan_usage::refresh_codex(registry, offline);
            if !ids.is_empty() && !offline {
                look_up(&ids, registry);
            }
        }
        let reads = current(keys().as_ref(), &ids, &files()).map(<[Reads]>::to_vec);
        let failed = || Account { balance: Read::Failed, limit: Read::Failed };
        let accounts = if offline {
            // Nothing is read offline.
            ids.iter().map(|id| (id.clone(), failed())).collect()
        } else {
            for r in reads.iter().flatten() {
                reader.ask(&r.id, r.home, &r.key, offline);
            }
            reads.iter().flatten().filter_map(|r| Some((r.id.clone(), crate::balance::account(&r.id)?))).collect()
        };
        let claude = claude.as_ref().map(|cwd| {
            crate::claude_code::refresh_limits(cwd, claude_model.as_deref(), offline);
            crate::claude_code::refresh_statuses(offline);
            let reading = crate::claude_code::reading_limits();
            if second || claude_now.as_ref().is_none_or(|known| known.reading != reading || known.withheld != crate::claude_code::limits_withheld_now()) {
                let (paid, _) = crate::claude_code::paid_by();
                claude_now = Some(ClaudeNow {
                    reading,
                    billed: crate::claude_code::billed(),
                    status: crate::claude_code::status_words(ran_before || crate::claude_code::ran_before(), claude_model.is_some(), paid),
                    subscription: crate::claude_code::is_subscription(paid),
                    withheld: crate::claude_code::limits_withheld_now(),
                    unanswered: crate::claude_code::payer_choice() == Some(None),
                });
            }
            claude_now.clone().unwrap_or_default()
        });
        let resolving = !offline && !ids.is_empty() && reads.is_none();
        let running = resolving
            || LOOKING.load(std::sync::atomic::Ordering::Acquire)
            || reader.busy()
            || crate::plan_usage::reading_codex()
            || claude.as_ref().is_some_and(|c| c.reading);
        settled = settled || show_sentence(running, opened.elapsed());
        Live { account_files, accounts, claude, plans: crate::plan_usage::all(), resolving, settled }
    });
    // A read of Claude's limits stops with the page; it is reaped in the background.
    crate::claude_code::stop_limits();
    crate::modal::forget();
    term.wheel(false)?;
    drop(reader);
    result
}

/// The words on a row for a provider without figures. "connected" only when nothing else is
/// true of it: a key that was not checked or is missing is said.
fn row_status(status: &str, model: Option<&str>) -> String {
    let rest: Vec<&str> = status
        .split(" · ")
        .filter(|part| *part != "in use" && Some(*part) != model && !part.ends_with(" keys"))
        .collect();
    if rest.is_empty() { "connected".to_owned() } else { rest.join(", ") }
}

/// What a search finds: the same tolerance as the provider picker.
fn found(items: &[Item], saved: &[SavedProvider], typed: &str) -> Vec<usize> {
    let labels: Vec<String> = items
        .iter()
        .map(|i| {
            let p = index_of(&i.id).and_then(|n| saved.get(n));
            let (id, status) = p.map_or(("", ""), |p| (p.id.as_str(), p.status.as_str()));
            format!("{}  {}\t{id} {status} {}", i.title, i.note.1, i.group)
        })
        .collect();
    crate::session_picker::finds(&labels, typed)
}

/// What a paste does to the search: a key is never put in it, nor drawn.
fn pasted(search: &str, text: &str) -> (String, bool) {
    let text = crate::interactive::strip_ansi_and_controls(&text.replace(['\r', '\n', '\t'], " "), false);
    if super::is_key(text.trim()) {
        return (search.to_owned(), true);
    }
    (format!("{search}{}", if search.is_empty() { text.trim() } else { text.as_str() }), false)
}

const KEY_PASTED: &str = "That looks like a key. Choose its provider, then paste it there.";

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
    // What the last frame was made of: it is made again only when one of these changed.
    let mut dirty = true;
    let mut last: Option<(Live, u64, (usize, usize))> = None;
    let (mut items, mut hits, mut max_scroll, mut page, mut chosen): (Vec<Item>, Vec<view::Hit>, usize, usize, Option<String>) = Default::default();
    let mut height = 0;
    loop {
        let now = crate::session::millis() / 1000;
        let live = read();
        term.refresh_dimensions();
        let size = (term.width, term.height);
        let figures = !live.plans.is_empty()
            || live.accounts.iter().any(|(_, a)| matches!(a.balance, Read::Known(_)) || matches!(a.limit, Read::Known(Some(_))));
        if figures && grown.is_none() {
            grown = Some(Instant::now());
        }
        let grow = grown_by(grown.map(|start| start.elapsed()), still);
        let same = last.as_ref().is_some_and(|(seen, minute, at)| *seen == live && *minute == now / 60 && *at == size);
        if dirty || grow < 1.0 || !same {
            let moved = std::mem::take(&mut dirty);
            let (width, h) = size;
            height = h;
            let mut all = self::items(saved, &live, now, offset, grow);
            if !typed.is_empty() {
                let keep = found(&all, saved, typed);
                all = all.into_iter().enumerate().filter(|(i, _)| keep.contains(i)).map(|(_, item)| item).collect();
            }
            items = all;
            if !placed {
                placed = true;
                // `usize::MAX` stands for the row that connects more.
                let id = at.map(|a| if a == usize::MAX { CONNECT.to_owned() } else { a.to_string() });
                // The exact account row that was opened, else the provider's first row.
                let opened = OPENED.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let exact = opened.filter(|row| index_of(row) == at.filter(|a| *a != usize::MAX)).and_then(|row| items.iter().position(|it| it.id == row));
                if let Some(i) = exact.or_else(|| id.and_then(|id| items.iter().position(|it| it.id == id || index_of(&it.id).is_some_and(|n| Some(n) == index_of(&id))))) {
                    index = i;
                }
            }
            // Rows that came or went by themselves do not move the choice to another account.
            if !moved && let Some(i) = items.iter().position(|it| Some(&it.id) == chosen.as_ref()) {
                index = i;
            }
            index = index.min(items.len().saturating_sub(1));
            chosen = items.get(index).map(|i| i.id.clone());
            let picked = chosen.as_deref().and_then(index_of).and_then(|n| saved.get(n));
            let inner = width.saturating_sub(2);
            let sentence = if live.settled { said(saved, &live.accounts, now, offset) } else { None };
            // A sentence that wraps under the title takes its rows from the list.
            let above = view::heading("Providers", sentence.as_deref(), inner).len().saturating_sub(1);
            let room = height.saturating_sub(view::CHROME + above);
            let right = if inner + 2 >= 100 { inner.saturating_sub((inner * 45 / 100).min(70) + 3) } else { inner };
            let detail = match (picked, chosen.as_deref()) {
                (Some(p), Some(id)) if account_of(id).is_some() => account_detail(p, account_of(id).unwrap_or_default(), live.claude.as_ref(), now, offset, right, grow),
                (Some(p), _) => {
                    let account = live.accounts.iter().find(|(id, _)| *id == p.id).map(|(_, a)| a);
                    let reads = matches!(p.id.as_str(), "openrouter" | "deepseek");
                    detail(p, account, live.claude.as_ref(), reads, live.resolving, now, offset, right, grow)
                }
                (None, Some(CONNECT)) => connect_lines(saved.is_empty()),
                _ => Vec::new(),
            };
            let shown = masked(typed);
            let empty = vec![plain(format!("Nothing matches \"{shown}\". Enter adds it as a provider."))];
            let list = view::List { items: &items, selected: index, detail: &detail, full: false, scroll, empty: &empty };
            let mut body = view::body(&list, inner, room);
            max_scroll = body.max_scroll;
            page = body.page.max(1);
            scroll = scroll.min(max_scroll);
            body.keys = vec![("↑↓ move".into(), 5), ("Enter open".into(), 1), ("C connect".into(), 2)];
            if picked.is_some_and(|p| p.id == "openrouter") {
                body.keys.push(("T top up".into(), 3));
            }
            if picked.is_some_and(takes_accounts) {
                body.keys.push(("A add account".into(), 3));
            }
            body.keys.push(("/ search".into(), 4));
            body.keys.push((if filtering || !typed.is_empty() { "Esc show all" } else { "Esc close" }.into(), 0));
            let search = view::Search { text: &shown, typing: filtering, found: items.len() };
            let rows;
            (rows, hits) = view::titled("Providers", sentence.as_deref(), body, notice.as_ref(), &search, width, height);
            if rows != drawn {
                term.output.write_all(view::frame(&rows, width).as_bytes())?;
                term.output.flush()?;
                drawn = rows;
            }
            last = Some((live, now / 60, size));
        }
        // Short waits only while lines grow; a key ends any wait at once.
        let wait = if grow < 1.0 { Duration::from_millis(16) } else { Duration::from_millis(100) };
        let Some(mut key) = term.wait_key(wait)? else { continue };
        dirty = true;
        if matches!(key, Key::Resize) {
            drawn.clear();
            continue;
        }
        let openrouter = chosen.as_deref().and_then(index_of).and_then(|n| saved.get(n)).is_some_and(|p| p.id == "openrouter");
        let last_row = items.len().saturating_sub(1);
        if let Key::Mouse(mouse) = key {
            match crate::interactive::panel::pointer(&hits, mouse, height, false) {
                Pointer::Move(step) => {
                    // The wheel stops at the ends, as in the panel.
                    if (step == Key::Up && index == 0) || (step == Key::Down && index >= last_row) {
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
        if key == Key::Paste {
            // The pasted text on its own decides: a key never joins the search.
            let (search, key_pasted) = pasted(if filtering { typed } else { "" }, &term.paste_line()?);
            *typed = search;
            filtering = true;
            index = 0;
            notice = key_pasted.then(|| (Tone::Warn, KEY_PASTED.to_owned()));
            continue;
        }
        if filtering {
            match crate::interactive::panel::search_key(typed, term, key, items.len(), index)? {
                // Text that matches nothing, such as an address, is added.
                Searched::Enter if items.is_empty() => return Ok(Some(Pick::Connect)),
                Searched::Enter | Searched::Cancel => filtering = false,
                Searched::Select(i) => index = i,
                Searched::Typed => index = 0,
            }
            notice = None;
            continue;
        }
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
            Key::Text('a' | 'A') if chosen.as_deref().and_then(index_of).and_then(|n| saved.get(n)).is_some_and(takes_accounts) => {
                *at = chosen.as_deref().and_then(index_of);
                *OPENED.lock().unwrap_or_else(|e| e.into_inner()) = chosen.clone();
                return Ok(at.map(Pick::AddAccount));
            }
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
                *at = chosen.as_deref().map(|id| index_of(id).unwrap_or(usize::MAX));
                *OPENED.lock().unwrap_or_else(|e| e.into_inner()) = chosen.clone();
                return Ok(Some(match chosen.as_deref().map(index_of) {
                    Some(Some(n)) => Pick::Provider(n),
                    _ => Pick::Connect,
                }));
            }
            _ => continue,
        }
        scroll = 0;
        notice = None;
    }
}

/// A key typed into the search is never shown, also after other words.
fn masked(typed: &str) -> String {
    typed
        .split(' ')
        .map(|word| if super::is_key(word) { "•".repeat(word.chars().count().min(24)) } else { word.to_owned() })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::figures_key;
    #[test]
    fn the_row_and_its_detail_read_the_figures_under_the_key_they_are_kept_under() {
        let codex = crate::plan_usage::CODEX;
        let id = crate::account_records::derived_id(&json::object! {"type":"oauth",access:"made-up",refresh:"made-up-refresh"});
        // The key the usage read keeps Codex's figures under is the one both sides read.
        assert_eq!(figures_key(codex, &id), crate::plan_usage::key(codex, &id));
        assert_eq!(figures_key(crate::claude_code::PROVIDER, crate::accounts::FIRST), crate::claude_code::PROVIDER);
        assert_eq!(figures_key(codex, ""), codex, "no account in use");
        assert_eq!(figures_key("openrouter", "anything"), "openrouter", "one account only");
    }

    const KEY: &str = "sk-or-v1-0123456789abcdef0123456789abcdef0123456789abcdef0123456789ab";

    #[test]
    fn an_account_row_belongs_to_its_provider() {
        assert_eq!((super::index_of("3"), super::account_of("3")), (Some(3), None));
        assert_eq!((super::index_of("3:a2"), super::account_of("3:a2")), (Some(3), Some("a2")));
        assert_eq!(super::index_of(super::CONNECT), None);
    }

    #[test]
    fn a_key_in_the_search_is_never_shown() {
        assert!(!super::masked(KEY).contains("sk-or"));
        // Also after other words, as when it was typed by hand.
        let shown = super::masked(&format!("groq {KEY}"));
        assert!(shown.starts_with("groq ") && !shown.contains("sk-or"), "{shown}");
        assert_eq!(super::masked("localhost:8080"), "localhost:8080");
    }

    #[test]
    fn a_pasted_key_never_joins_the_search() {
        // The paste is judged on its own, before it joins what was typed.
        assert_eq!(super::pasted("groq ", KEY), ("groq ".to_owned(), true));
        assert_eq!(super::pasted("", &format!("{KEY}\n")), (String::new(), true));
        assert_eq!(super::pasted("", " localhost:8080\n"), ("localhost:8080".to_owned(), false));
        assert_eq!(super::pasted("deep", "seek"), ("deepseek".to_owned(), false));
        // Control characters in a paste are not drawn.
        assert_eq!(super::pasted("", "open\x1b[31mrouter"), ("openrouter".to_owned(), false));
    }

    #[test]
    fn connected_is_said_only_when_nothing_else_is_true() {
        assert_eq!(super::row_status("in use · gpt-5", Some("gpt-5")), "connected");
        assert_eq!(super::row_status("in use · gpt-5 · 3 keys", Some("gpt-5")), "connected");
        assert_eq!(super::row_status("in use · gpt-5 · key not checked", Some("gpt-5")), "key not checked");
        assert_eq!(super::row_status("in use · x · no key saved", Some("x")), "no key saved");
        assert_eq!(super::row_status("key from your environment", None), "key from your environment");
        assert_eq!(super::row_status("connected", None), "connected");
    }

    #[test]
    fn keys_are_looked_up_again_after_a_minute_or_a_change() {
        use std::time::{Duration, SystemTime};
        let ids = ["openrouter".to_owned()];
        let files = [Some((SystemTime::UNIX_EPOCH, 10)), None];
        assert!(super::look_again(None, &ids, &files));
        assert!(!super::look_again(Some((Duration::from_secs(59), &ids, &files)), &ids, &files));
        assert!(super::look_again(Some((Duration::from_secs(60), &ids, &files)), &ids, &files));
        // A key saved or removed changes auth.json; another provider changes the list.
        let changed = [Some((SystemTime::UNIX_EPOCH, 11)), None];
        assert!(super::look_again(Some((Duration::from_secs(5), &ids, &files)), &ids, &changed));
        assert!(super::look_again(Some((Duration::from_secs(5), &ids, &files)), &["deepseek".to_owned()], &files));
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
        assert!(super::claude_billed_words(true).ends_with("Press Enter to choose."));
        assert!(super::claude_billed_words(false).contains("no limits to show"));
    }

    #[test]
    fn keys_from_files_that_changed_are_not_used() {
        use std::time::{Instant, SystemTime};
        let ids = vec!["openrouter".to_owned()];
        let files = vec![Some((SystemTime::UNIX_EPOCH, 10)), None];
        let reads = vec![super::Reads { id: "openrouter".into(), home: "https://openrouter.ai/api/v1", key: "k".into() }];
        let keys = super::Keys { at: Instant::now(), ids: ids.clone(), files: files.clone(), reads };
        assert_eq!(super::current(Some(&keys), &ids, &files).map(<[_]>::len), Some(1));
        // auth.json or models.json changed: wait for the fresh lookup.
        let changed = vec![Some((SystemTime::UNIX_EPOCH, 11)), None];
        assert!(super::current(Some(&keys), &ids, &changed).is_none());
        assert!(super::current(Some(&keys), &["deepseek".to_owned()], &files).is_none());
    }

    #[test]
    fn a_used_up_key_limit_is_said_also_without_a_balance() {
        use crate::balance::{Account, Read};
        let saved = [super::SavedProvider { id: "openrouter".into(), name: "OpenRouter".into(), ..Default::default() }];
        let account = |limit| Account { balance: Read::Failed, limit };
        let used_up = [("openrouter".to_owned(), account(Read::Known(Some((10.0, 0.0, None)))))];
        let said = super::said(&saved, &used_up, 1_000, 0).unwrap_or_default();
        assert!(said.contains("OpenRouter") && said.contains("used up"), "{said}");
        let low = [("openrouter".to_owned(), account(Read::Known(Some((10.0, 1.0, Some("monthly".into()))))))];
        assert!(super::said(&saved, &low, 1_000, 0).unwrap_or_default().contains("low"));
        let plenty = [("openrouter".to_owned(), account(Read::Known(Some((10.0, 9.0, None)))))];
        assert_eq!(super::said(&saved, &plenty, 1_000, 0).as_deref(), Some("Plenty left."));
    }

    #[test]
    fn the_sentence_waits_for_running_reads_for_three_seconds_at_most() {
        use std::time::Duration;
        assert!(!super::show_sentence(true, Duration::from_millis(2900)));
        assert!(super::show_sentence(true, Duration::from_secs(3)));
        assert!(super::show_sentence(false, Duration::ZERO));
    }

    #[test]
    fn the_status_is_said_once_and_as_it_is_now() {
        // What the title shows is not said again on the right.
        assert_eq!(super::status_line("Claude subscription", None, "Claude subscription"), None);
        assert_eq!(super::status_line("Claude subscription", None, "62% left"), Some("Claude subscription.".to_owned()));
        assert_eq!(super::status_line("in use · gpt-5", Some("gpt-5"), "connected"), None);
        assert_eq!(super::status_line("key not checked", None, "key not checked"), None);
        assert_eq!(super::status_line("in use · x · key not checked", Some("x"), "$4.00"), Some("Key not checked.".to_owned()));
    }

    fn text(lines: &[super::Line]) -> String {
        lines.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_sign_in_is_named_as_it_was_chosen_and_says_how_to_have_two() {
        let account = |id: &str| super::SavedProvider { id: id.into(), name: "OpenAI".into(), status: "connected".into(), account: true, ..Default::default() };
        assert_eq!(super::short_name(&account(super::CHATGPT)), "ChatGPT");
        assert_eq!(super::short_name(&super::SavedProvider { account: false, ..account(super::CHATGPT) }), "OpenAI");
        let shown = text(&super::detail(&account(super::CHATGPT), None, None, false, false, 0, 0, 40, 1.0));
        assert!(shown.contains("/login codex"), "{shown}");
        assert!(super::takes_accounts(&account(crate::plan_usage::CODEX)) && !super::takes_accounts(&account(super::CHATGPT)));
    }

    #[test]
    fn the_right_side_is_never_empty() {
        let plain = super::SavedProvider { id: "acme-test".into(), name: "Acme".into(), status: "connected".into(), ..Default::default() };
        let lines = super::detail(&plain, None, None, false, false, 0, 0, 40, 1.0);
        assert_eq!(text(&lines), super::fallback(false));

        // Claude, with the words it has now and not those it had when the page opened.
        let claude = super::SavedProvider { id: crate::claude_code::PROVIDER.into(), name: "Claude".into(), status: "Claude Code sign-in".into(), ..Default::default() };
        let now = super::ClaudeNow { status: "Claude subscription".into(), subscription: true, ..Default::default() };
        let shown = text(&super::detail(&claude, None, Some(&now), false, false, 0, 0, 40, 1.0));
        assert!(!shown.contains("sign-in") && !shown.contains("Claude subscription"), "{shown}");
        assert_eq!(shown, super::fallback(true));

        let withheld = super::ClaudeNow { withheld: true, reading: true, ..now.clone() };
        let shown = text(&super::detail(&claude, None, Some(&withheld), false, false, 0, 0, 40, 1.0));
        assert!(shown.starts_with("Claude did not give its limits just now. Typo asks again in a moment."), "{shown}");

        let unanswered = super::ClaudeNow { billed: true, unanswered: true, ..now };
        let shown = text(&super::detail(&claude, None, Some(&unanswered), false, false, 0, 0, 40, 1.0));
        assert!(shown.contains("Press Enter to choose."), "{shown}");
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
