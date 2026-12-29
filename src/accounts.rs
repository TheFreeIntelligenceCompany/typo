//! Several subscription accounts of one provider, for example a personal and a work Claude.
//!
//! Typo never switches accounts by itself: the user chooses, and the choice is saved here. For
//! Claude an account is a config folder given to the unmodified `claude` program as
//! `CLAUDE_CONFIG_DIR`, Anthropic's documented way to stay signed in to several accounts. Typo
//! never reads, copies or passes on what is inside such a folder; it only checks that the folder
//! looks like Claude Code's by the names of files in it.
//!
//! The first account of a provider is the one that works today (for Claude: no
//! `CLAUDE_CONFIG_DIR` set by Typo, or the one already in the environment). It has the id
//! [`FIRST`] and no folder.
use crate::Error;
use json::{JsonValue as Value, object};
use std::path::{Path, PathBuf};

/// The id of the account that works without any choice.
pub(crate) const FIRST: &str = "first";
const FILE: &str = "accounts.json";
const NAME_LIMIT: usize = 32;
/// Where accounts Typo adds keep their Claude Code config, under the agent folder.
pub(crate) const CLAUDE_FOLDERS: &str = "claude-accounts";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Account {
    pub id: String,
    pub name: String,
    /// Claude: the config folder; `None` for the first account.
    pub dir: Option<PathBuf>,
}

/// The accounts of one provider, in the order added, and the one in use.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Accounts {
    pub list: Vec<Account>,
    pub active: String,
}

/// A name the user typed: no control characters, no surrounding space, at most 32 characters.
/// It is shown only, never used as a path.
pub(crate) fn clean_name(typed: &str) -> String {
    let plain: String = typed.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(NAME_LIMIT).collect::<String>().trim_end().to_owned()
}

/// What a row on `/provider` and the footer say: the provider alone with one account, the
/// provider and the account's name with two or more.
pub(crate) fn label(provider_label: &str, accounts: &Accounts, id: &str) -> String {
    match accounts.list.iter().find(|account| account.id == id) {
        Some(account) if accounts.list.len() > 1 => format!("{provider_label} · {}", account.name),
        _ => provider_label.to_owned(),
    }
}

impl Accounts {
    fn first(name: &str) -> Self {
        Self { list: vec![Account { id: FIRST.into(), name: name.into(), dir: None }], active: FIRST.into() }
    }

    /// Accounts as another store holds them.
    pub(crate) fn of(list: Vec<Account>, active: String) -> Self {
        Self { list, active }
    }

    pub(crate) fn in_use(&self) -> &Account {
        self.list.iter().find(|account| account.id == self.active).unwrap_or(&self.list[0])
    }

    /// A free id: short, only letters and digits, never taken from the name.
    fn new_id(&self) -> String {
        (2..).map(|n| format!("a{n}")).find(|id| self.list.iter().all(|account| &account.id != id)).unwrap_or_default()
    }

    /// Adds an account and returns its id. A folder already listed is not added twice.
    pub(crate) fn add(&mut self, name: &str, dir: Option<PathBuf>) -> String {
        if let Some(known) = self.list.iter().find(|account| account.dir.is_some() && account.dir == dir) {
            return known.id.clone();
        }
        let id = self.new_id();
        let name = match clean_name(name) {
            name if name.is_empty() => format!("account {}", self.list.len() + 1),
            name => name,
        };
        // Two accounts never share a name: "work", then "work 2".
        let taken = |name: &str| self.list.iter().any(|account| account.name == name);
        let name = if taken(&name) { (2..).map(|n| format!("{name} {n}")).find(|name| !taken(name)).unwrap_or(name) } else { name };
        self.list.push(Account { id: id.clone(), name, dir });
        id
    }

    pub(crate) fn rename(&mut self, id: &str, name: &str) -> bool {
        let name = clean_name(name);
        match self.list.iter_mut().find(|account| account.id == id) {
            Some(account) if !name.is_empty() => { account.name = name; true }
            _ => false,
        }
    }

    /// Forgets an account; its folder stays where it is. The first account cannot be removed.
    /// Removing the one in use goes back to the first.
    pub(crate) fn remove(&mut self, id: &str) -> Option<Account> {
        if id == FIRST {
            return None;
        }
        let at = self.list.iter().position(|account| account.id == id)?;
        if self.active == id {
            self.active = FIRST.into();
        }
        Some(self.list.remove(at))
    }

    pub(crate) fn choose(&mut self, id: &str) -> bool {
        let known = self.list.iter().any(|account| account.id == id);
        if known {
            self.active = id.into();
        }
        known
    }

    /// The account that clearly has more left than the one in use, when the one in use is low:
    /// at least 85% used, and another with at least 30 points more left.
    /// `used` gives the highest share used of an account's limits, 0 to 100, when known.
    pub(crate) fn better(&self, used: &impl Fn(&str) -> Option<f64>) -> Option<&Account> {
        let now = used(&self.active)?;
        if now < 85.0 {
            return None;
        }
        self.list.iter().filter(|account| account.id != self.active)
            .filter_map(|account| Some((account, used(&account.id)?)))
            .filter(|(_, other)| now - other >= 30.0)
            .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(account, _)| account)
    }

    fn to_json(&self) -> Value {
        let mut list = Value::new_array();
        for account in &self.list {
            let mut entry = object! {id: account.id.as_str(), name: account.name.as_str()};
            if let Some(dir) = &account.dir {
                entry["dir"] = dir.to_string_lossy().as_ref().into();
            }
            let _ = list.push(entry);
        }
        object! {active: self.active.as_str(), accounts: list}
    }

    fn from_json(value: &Value, first_name: &str) -> Self {
        let mut accounts = Self::first(first_name);
        for entry in value["accounts"].members() {
            let (Some(id), Some(name)) = (entry["id"].as_str(), entry["name"].as_str()) else { continue };
            let name = clean_name(name);
            if id == FIRST {
                if !name.is_empty() {
                    accounts.list[0].name = name;
                }
                continue;
            }
            let dir = entry["dir"].as_str().map(PathBuf::from);
            let valid_id = !id.is_empty() && id.len() <= 16 && id.chars().all(|c| c.is_ascii_alphanumeric());
            if valid_id && !name.is_empty() && accounts.list.iter().all(|known| known.id != id) {
                accounts.list.push(Account { id: id.into(), name, dir });
            }
        }
        accounts.choose(value["active"].as_str().unwrap_or(FIRST));
        accounts
    }
}

/// The saved accounts of `provider`; just the first account when none were added.
pub(crate) fn load(agent_dir: &Path, provider: &str, first_name: &str) -> Accounts {
    let saved = std::fs::read_to_string(agent_dir.join(FILE)).ok().and_then(|text| json::parse(&text).ok());
    match saved {
        Some(saved) if saved[provider].is_object() => Accounts::from_json(&saved[provider], first_name),
        _ => Accounts::first(first_name),
    }
}

/// Saves the accounts of `provider` next to those of other providers, atomically and 0600.
pub(crate) fn save(agent_dir: &Path, provider: &str, accounts: &Accounts) -> Result<(), Error> {
    let path = agent_dir.join(FILE);
    let _lock = crate::fsutil::lock(&agent_dir.join("accounts.lock"), true)?;
    let mut saved = std::fs::read_to_string(&path).ok().and_then(|text| json::parse(&text).ok())
        .filter(Value::is_object).unwrap_or_else(Value::new_object);
    saved[provider] = accounts.to_json();
    crate::fsutil::write_private(&path, saved.pretty(2).as_bytes())
}

/// A new, empty folder for a Claude account Typo adds: `claude-accounts/<id>`, mode 0700.
pub(crate) fn new_claude_folder(agent_dir: &Path, id: &str) -> Result<PathBuf, Error> {
    let dir = agent_dir.join(CLAUDE_FOLDERS).join(id);
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(dir)
}

/// Whether Claude Code has used `dir`, judged by the names of what is in it only.
pub(crate) fn looks_like_claude_folder(dir: &Path) -> bool {
    dir.is_dir() && ["projects", "settings.json", ".claude.json", "statsig", "todos", "shell-snapshots"]
        .iter().any(|name| dir.join(name).exists())
}

/// Folders that Claude Code has used, for "Add another account": `~/.claude-*`, and one level
/// down in `~/.claude-*/accounts/*` and `~/.claude-accounts/*`, where other tools keep them.
pub(crate) fn claude_folders_in(home: &Path) -> Vec<PathBuf> {
    let children = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
    };
    let tops: Vec<PathBuf> = std::fs::read_dir(home).into_iter().flatten().flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.starts_with(".claude-") && name.len() > 8))
        .map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    let mut found: Vec<PathBuf> = Vec::new();
    for top in &tops {
        found.push(top.clone());
        found.extend(children(&top.join("accounts")));
        if top.file_name().is_some_and(|name| name == ".claude-accounts") {
            found.extend(children(top));
        }
    }
    let mut found: Vec<PathBuf> = found.into_iter().filter(|path| looks_like_claude_folder(path)).collect();
    found.sort();
    found.dedup();
    found
}

/// The name an existing folder suggests: `~/.claude-work` is "work", `~/.claude-accounts/ops`
/// is "ops".
pub(crate) fn name_of_folder(dir: &Path) -> String {
    let name = dir.file_name().and_then(|name| name.to_str()).unwrap_or("");
    clean_name(name.strip_prefix(".claude-").unwrap_or(name))
}

/// The Claude account in use now.
pub(crate) fn claude_in_use(agent_dir: &Path) -> Account {
    claude(agent_dir).in_use().clone()
}

/// The name of the first account until the user renames it.
pub(crate) const FIRST_NAME: &str = "main";

/// The id of `provider`'s account in use; the first when none were added.
pub(crate) fn in_use_id(agent_dir: &Path, provider: &str) -> String {
    of_provider(agent_dir, provider).active
}

/// The accounts of `provider` where they are kept: Claude's in accounts.json, Codex's in
/// auth.json beside its sign-in. For showing only: a damaged file shows as no accounts here and
/// stops every change where it is changed.
pub(crate) fn of_provider(agent_dir: &Path, provider: &str) -> Accounts {
    if provider == crate::plan_usage::CODEX {
        return crate::account_records::read(agent_dir, provider)
            .map(|doc| crate::account_records::accounts(&doc, provider))
            .unwrap_or_else(|_| Accounts::of(Vec::new(), String::new()));
    }
    load(agent_dir, provider, FIRST_NAME)
}

/// The saved Claude accounts.
pub(crate) fn claude(agent_dir: &Path) -> Accounts {
    load(agent_dir, crate::claude_code::PROVIDER, FIRST_NAME)
}

/// For the footer, looked at once a second at most: the id of `provider`'s account in use, and
/// its name when there are several.
pub(crate) fn footer_account(provider: &str) -> (String, Option<String>) {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static NOW: Mutex<BTreeMap<String, (Instant, String, Option<String>)>> = Mutex::new(BTreeMap::new());
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, id, name)) = now.get(provider).filter(|(at, ..)| at.elapsed() < Duration::from_secs(1)) {
        return (id.clone(), name.clone());
    }
    let accounts = crate::resources::agent_dir().map(|dir| of_provider(&dir, provider)).unwrap_or_else(|_| Accounts::first(FIRST_NAME));
    let id = accounts.active.clone();
    let name = (accounts.list.len() > 1).then(|| accounts.list.iter().find(|a| a.id == id).map(|a| a.name.clone())).flatten();
    now.insert(provider.to_owned(), (Instant::now(), id.clone(), name.clone()));
    (id, name)
}

/// The providers whose subscription can hold several accounts.
pub(crate) fn several(provider: &str) -> bool {
    provider == crate::claude_code::PROVIDER || provider == crate::plan_usage::CODEX
}

/// The footer's words: the account's name, only with several, before its limits.
pub(crate) fn footer_words(name: Option<&str>, limits: Option<String>) -> Option<String> {
    match (name, limits) {
        (Some(name), Some(limits)) => Some(format!("{name} · {limits}")),
        (Some(name), None) => Some(name.to_owned()),
        (None, limits) => limits,
    }
}

/// What is known of an account at its limit: the highest share used of its limits, 0 to 100, and
/// when the used-up ones are back (seconds since 1970, 0 when not said).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Left {
    pub used: f64,
    pub back: u64,
}

/// What the message about a reached limit offers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AtLimit {
    /// Another account: its id, and how much is left when known.
    Switch(String, Option<f64>),
    /// Every other account is used up too: when the first one is back, if said.
    AllUsed(Option<u64>),
    Nothing,
}

/// The account in use has reached its limit. Offers the other account with the most left that
/// is not known to be signed out; one whose figures are unknown comes after those known to have
/// some left. Never chooses by itself: this is only what the message names.
pub(crate) fn at_limit(accounts: &Accounts, left: impl Fn(&str) -> Option<Left>, signed_out: impl Fn(&str) -> bool) -> AtLimit {
    let others: Vec<(&Account, Option<Left>)> = accounts.list.iter()
        .filter(|account| account.id != accounts.active && !signed_out(&account.id))
        .map(|account| (account, left(&account.id))).collect();
    if others.is_empty() {
        return AtLimit::Nothing;
    }
    let usable = others.iter().filter(|(_, left)| left.is_none_or(|left| left.used < 100.0));
    // Known and fullest first, then unknown, in the order added.
    let best = usable.min_by(|a, b| match (a.1, b.1) {
        (Some(a), Some(b)) => a.used.total_cmp(&b.used),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    match best {
        Some((account, left)) => AtLimit::Switch(account.id.clone(), left.map(|left| (100.0 - left.used).max(0.0).round())),
        None => AtLimit::AllUsed(others.iter().filter_map(|(_, left)| left.map(|left| left.back)).filter(|back| *back > 0).min()),
    }
}

/// Another account of `provider` to offer when the one in use is at its limit: words naming it,
/// and its id when there is one to switch to. Nothing is switched here.
pub(crate) fn other_account_at_limit(provider: &str, provider_label: &str, accounts: &Accounts, signed_out: impl Fn(&str) -> bool) -> Option<(String, Option<String>)> {
    let plans = crate::plan_usage::all();
    let left = |id: &str| {
        let key = crate::plan_usage::key(provider, id);
        let (_, plan) = plans.iter().find(|(k, _)| *k == key)?;
        let used = plan.windows.iter().map(|w| w.used).reduce(f64::max)?;
        let back = plan.windows.iter().filter(|w| w.used >= 100.0).map(|w| w.resets).max().unwrap_or(0);
        Some(Left { used, back })
    };
    let name = |id: &str| label(provider_label, accounts, id);
    match at_limit(accounts, left, signed_out) {
        AtLimit::Switch(id, Some(left)) => Some((format!("{} has {left}% left.", name(&id)), Some(id))),
        AtLimit::Switch(id, None) => Some((format!("You also have {}.", name(&id)), Some(id))),
        AtLimit::AllUsed(back) => {
            let now = crate::session::millis() / 1000;
            Some((match back.filter(|at| *at > now) {
                Some(at) => format!("Your other {provider_label} accounts are used up too; the first is back in {}.", crate::claude_code::about(at - now)),
                None => format!("Your other {provider_label} accounts are used up too."),
            }, None))
        }
        AtLimit::Nothing => None,
    }
}

/// The saved account that is the same vendor account as `new`: same email and organisation.
/// Accounts are looked at in their order, so the first account counts first.
pub(crate) fn same_as<'a>(known: &'a [(String, Status)], new: &Status) -> Option<&'a str> {
    let email = new.email.as_deref()?;
    known.iter().find(|(_, status)| status.signed_in && status.email.as_deref() == Some(email) && status.org == new.org).map(|(id, _)| id.as_str())
}

/// The accounts a subagent was started with, from its parent: `claude-code=a2;openai-codex=first`.
pub(crate) const ENV_PINS: &str = "TYPO_SUBAGENT_ACCOUNTS";

/// The accounts in use now, for a subagent that starts now.
pub(crate) fn pins_now() -> String {
    let Ok(dir) = crate::resources::agent_dir() else { return String::new() };
    [crate::claude_code::PROVIDER, crate::plan_usage::CODEX].iter()
        .map(|provider| format!("{provider}={}", in_use_id(&dir, provider))).collect::<Vec<_>>().join(";")
}

/// The account `pins` names for `provider`, when it is still saved; else none.
pub(crate) fn pinned(pins: &str, provider: &str, accounts: &Accounts) -> Option<String> {
    let id = pins.split(';').find_map(|pin| pin.strip_prefix(provider)?.strip_prefix('='))?;
    accounts.list.iter().any(|account| account.id == id).then(|| id.to_owned())
}

/// This process's own pin for `provider`, when it is a subagent its parent gave accounts to.
pub(crate) fn pinned_here(agent_dir: &Path, provider: &str) -> Option<String> {
    let pins = std::env::var(ENV_PINS).ok().filter(|pins| !pins.is_empty())?;
    pinned(&pins, provider, &of_provider(agent_dir, provider))
}

/// The id the parent named for `provider`, whether or not it is still saved.
pub(crate) fn pin_from_parent(provider: &str) -> Option<String> {
    let pins = std::env::var(ENV_PINS).ok()?;
    pins.split(';').find_map(|pin| pin.strip_prefix(provider)?.strip_prefix('=')).filter(|id| !id.is_empty()).map(str::to_owned)
}

/// What an account's menu offers, in its order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Entry {
    SignIn,
    Use,
    Model,
    Rename,
    Add,
    Remove,
}

impl Entry {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Entry::SignIn => "Sign in",
            Entry::Use => "Use this account",
            Entry::Model => "Choose a model",
            Entry::Rename => "Rename",
            Entry::Add => "Add another account",
            Entry::Remove => "Remove from Typo",
        }
    }
}

/// The menu of account `id`: "Sign in" first when it is known not to be signed in, "Use this
/// account" except on the one in use, and "Remove from Typo" except on the first account.
pub(crate) fn menu(accounts: &Accounts, id: &str, signed_in: Option<bool>, has_models: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    if signed_in == Some(false) {
        entries.push(Entry::SignIn);
    }
    if id != accounts.active {
        entries.push(Entry::Use);
    }
    if has_models {
        entries.push(Entry::Model);
    }
    entries.extend([Entry::Rename, Entry::Add]);
    if id != FIRST {
        entries.push(Entry::Remove);
    }
    entries
}

/// The sentence at the top when the account in use is low and another has clearly more left.
/// `used` gives each account's highest share used, 0 to 100.
pub(crate) fn better_sentence(provider_label: &str, accounts: &Accounts, used: impl Fn(&str) -> Option<f64>) -> Option<String> {
    let other = accounts.better(&used)?;
    let left = (100.0 - used(&other.id)?).clamp(0.0, 100.0).round();
    Some(format!("{} is nearly used up. {} has {left}% left.",
        label(provider_label, accounts, &accounts.active), label(provider_label, accounts, &other.id)))
}

/// A new account's id, before it is added: its folder is made under this name.
pub(crate) fn next_id(accounts: &Accounts) -> String {
    accounts.new_id()
}

/// What `claude auth status` says about an account: Claude Code's own answer, never a credential.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Status {
    pub signed_in: bool,
    pub email: Option<String>,
    pub plan: Option<String>,
    /// Claude Code's `orgId`: with the email, which account it is.
    pub org: Option<String>,
}

impl Status {
    pub(crate) fn of(answer: &Value) -> Self {
        let text = |names: &[&str]| names.iter().find_map(|name| answer[*name].as_str()).map(clean_name).filter(|text| !text.is_empty());
        Self { signed_in: answer["loggedIn"].as_bool() == Some(true), email: text(&["email"]), plan: text(&["subscriptionType"]), org: text(&["orgId"]) }
    }

    /// The right side's words after the limits: email and plan when reported.
    pub(crate) fn words(&self) -> String {
        if !self.signed_in {
            return "not signed in".into();
        }
        [self.email.as_deref(), self.plan.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-accounts-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn status_is_claude_codes_answer() {
        // As Claude Code 2.1.336 answered for an empty folder.
        let none = json::parse(r#"{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}"#).unwrap();
        assert_eq!(Status::of(&none).words(), "not signed in");
        let some = object! {loggedIn:true,email:"me@example.com\u{1b}",subscriptionType:"max"};
        assert_eq!(Status::of(&some).words(), "me@example.com · max");
        assert_eq!(Status::of(&object! {loggedIn:true}).words(), "");
    }

    #[test]
    fn the_menu_offers_what_fits_the_account() {
        let mut accounts = Accounts::first("personal");
        let work = accounts.add("work", None);
        use Entry::*;
        assert_eq!(menu(&accounts, FIRST, Some(true), true), [Model, Rename, Add]);
        assert_eq!(menu(&accounts, &work, Some(false), true), [SignIn, Use, Model, Rename, Add, Remove]);
        assert_eq!(menu(&accounts, &work, None, false), [Use, Rename, Add, Remove]);
    }

    #[test]
    fn the_sentence_names_the_account_with_more_left() {
        let mut accounts = Accounts::first("personal");
        accounts.add("work", None);
        let used = |id: &str| Some(if id == FIRST { 92.0 } else { 19.0 });
        assert_eq!(better_sentence("Claude", &accounts, used).unwrap(), "Claude · personal is nearly used up. Claude · work has 81% left.");
        assert_eq!(better_sentence("Claude", &accounts, |_| Some(50.0)), None);
    }

    #[test]
    fn the_footer_names_the_account_only_with_several() {
        assert_eq!(footer_words(None, Some("5h 50% left".into())).as_deref(), Some("5h 50% left"));
        assert_eq!(footer_words(Some("work"), Some("5h 50% left".into())).as_deref(), Some("work · 5h 50% left"));
        assert_eq!(footer_words(Some("work"), None).as_deref(), Some("work"));
        assert_eq!(footer_words(None, None), None);
    }

    #[test]
    fn at_the_limit_the_fullest_signed_in_account_is_offered() {
        let mut accounts = Accounts::first("personal");
        let work = accounts.add("work", None);
        let spare = accounts.add("spare", None);
        let known = |w: f64, s: f64| move |id: &str| Some(Left { used: if id == "a2" { w } else if id == "a3" { s } else { 100.0 }, back: if id == "a2" { 500 } else { 300 } });
        let nobody_out = |_: &str| false;
        assert_eq!(at_limit(&accounts, known(19.0, 50.0), nobody_out), AtLimit::Switch(work.clone(), Some(81.0)));
        // Known to be signed out: never offered.
        assert_eq!(at_limit(&accounts, known(19.0, 50.0), |id: &str| id == work), AtLimit::Switch(spare.clone(), Some(50.0)));
        // Unknown figures are offered, after known ones with some left.
        assert_eq!(at_limit(&accounts, |id: &str| (id == "a3").then_some(Left { used: 99.0, back: 0 }), nobody_out), AtLimit::Switch(spare.clone(), Some(1.0)));
        assert_eq!(at_limit(&accounts, |_: &str| None, nobody_out), AtLimit::Switch(work.clone(), None));
        // All used up: when the first is back, and nothing to switch to.
        assert_eq!(at_limit(&accounts, known(100.0, 100.0), nobody_out), AtLimit::AllUsed(Some(300)));
        assert_eq!(at_limit(&accounts, known(19.0, 50.0), |_: &str| true), AtLimit::Nothing);
        assert_eq!(at_limit(&Accounts::first("personal"), |_: &str| None, nobody_out), AtLimit::Nothing);
    }

    #[test]
    fn the_same_account_in_another_folder_is_found() {
        let status = |email: &str, org: &str| Status { signed_in: true, email: Some(email.into()), plan: None, org: Some(org.into()) };
        let known = vec![(FIRST.to_owned(), status("me@example.com", "o1")), ("a2".to_owned(), status("me@example.com", "o1")), ("a3".to_owned(), status("me@work.example", "o2"))];
        assert_eq!(same_as(&known, &status("me@example.com", "o1")), Some(FIRST), "the first account counts");
        assert_eq!(same_as(&known, &status("me@example.com", "o2")), None, "another organisation is another account");
        assert_eq!(same_as(&known, &Status { email: None, ..status("x", "o1") }), None);
    }

    #[test]
    fn a_subagent_keeps_the_accounts_it_started_with_while_they_exist() {
        let mut accounts = Accounts::first("personal");
        let work = accounts.add("work", None);
        let pins = format!("claude-code={work};openai-codex=first");
        assert_eq!(pinned(&pins, "claude-code", &accounts), Some(work.clone()));
        assert_eq!(pinned(&pins, "openai-codex", &accounts).as_deref(), Some(FIRST));
        accounts.remove(&work);
        assert_eq!(pinned(&pins, "claude-code", &accounts), None, "gone: the one in use");
        assert_eq!(pinned("", "claude-code", &accounts), None);
    }

    #[test]
    fn names_come_clean_and_short() {
        assert_eq!(clean_name("  work\u{1b}[31m\n acct  "), "work [31m acct");
        assert_eq!(clean_name(&"x".repeat(80)).chars().count(), 32);
        assert_eq!(clean_name("\u{7}\t"), "");
    }

    #[test]
    fn names_show_only_with_two_or_more() {
        let mut accounts = Accounts::first("personal");
        assert_eq!(label("Claude", &accounts, FIRST), "Claude");
        let work = accounts.add("work", Some("/tmp/w".into()));
        assert_eq!(label("Claude", &accounts, FIRST), "Claude · personal");
        assert_eq!(label("Claude", &accounts, &work), "Claude · work");
        // The same folder is one account; a name never becomes the id.
        assert_eq!(accounts.add("again", Some("/tmp/w".into())), work);
        assert_eq!(accounts.add("../../etc", None), "a3");
        accounts.add("work", None);
        assert_eq!(accounts.list.last().unwrap().name, "work 2");
    }

    #[test]
    fn removing_forgets_and_goes_back_to_the_first() {
        let mut accounts = Accounts::first("personal");
        let work = accounts.add("work", Some("/tmp/w".into()));
        assert!(accounts.choose(&work));
        assert!(!accounts.choose("nobody"));
        assert_eq!(accounts.remove(FIRST), None);
        assert_eq!(accounts.remove(&work).unwrap().dir, Some("/tmp/w".into()));
        assert_eq!(accounts.active, FIRST);
    }

    #[test]
    fn another_account_is_offered_only_when_clearly_better() {
        let mut accounts = Accounts::first("personal");
        let work = accounts.add("work", None);
        let used = |personal: f64, other: f64| move |id: &str| Some(if id == FIRST { personal } else { other });
        assert_eq!(accounts.better(&used(90.0, 19.0)).map(|a| a.id.clone()), Some(work.clone()));
        assert!(accounts.better(&used(80.0, 0.0)).is_none(), "not low yet");
        assert!(accounts.better(&used(95.0, 70.0)).is_none(), "not clearly more");
        assert!(accounts.better(&|id: &str| (id == FIRST).then_some(99.0)).is_none(), "unknown is not better");
    }

    #[test]
    fn the_choice_is_saved_with_other_providers_kept() {
        let dir = temp();
        std::fs::write(dir.join(FILE), r#"{"openai-codex":{"active":"first"}}"#).unwrap();
        let mut accounts = load(&dir, "claude-code", "personal");
        let work = accounts.add("work", Some(dir.join("w")));
        accounts.choose(&work);
        save(&dir, "claude-code", &accounts).unwrap();
        assert_eq!(load(&dir, "claude-code", "personal"), accounts);
        let saved = json::parse(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert!(saved["openai-codex"].is_object());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join(FILE)).unwrap().permissions()) & 0o777, 0o600);
        // A hand-edited id that could be a path is dropped.
        std::fs::write(dir.join(FILE), r#"{"claude-code":{"active":"../x","accounts":[{"id":"../x","name":"bad"}]}}"#).unwrap();
        let loaded = load(&dir, "claude-code", "personal");
        assert_eq!((loaded.list.len(), loaded.active.as_str()), (1, FIRST));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_folders_are_found_by_file_names_only() {
        let home = temp();
        std::fs::create_dir_all(home.join(".claude-work/projects")).unwrap();
        std::fs::create_dir_all(home.join(".claude-empty")).unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude-file"), "").unwrap();
        assert_eq!(claude_folders_in(&home), vec![home.join(".claude-work")]);
        // One level down, where other tools keep them.
        std::fs::create_dir_all(home.join(".claude-tool/accounts/ops/projects")).unwrap();
        std::fs::create_dir_all(home.join(".claude-accounts/lab")).unwrap();
        std::fs::write(home.join(".claude-accounts/lab/settings.json"), "{}").unwrap();
        std::fs::create_dir_all(home.join(".claude-accounts/empty")).unwrap();
        assert_eq!(claude_folders_in(&home), vec![home.join(".claude-accounts/lab"), home.join(".claude-tool/accounts/ops"), home.join(".claude-work")]);
        assert_eq!(name_of_folder(&home.join(".claude-accounts/lab")), "lab");
        assert_eq!(name_of_folder(&home.join(".claude-work")), "work");
        let made = new_claude_folder(&home, "a2").unwrap();
        assert_eq!(made, home.join(CLAUDE_FOLDERS).join("a2"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&made).unwrap().permissions()) & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&home);
    }
}
