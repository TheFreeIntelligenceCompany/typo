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
use json::JsonValue as Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The id of the account that works without any choice.
pub(crate) const FIRST: &str = "first";
const FILE: &str = "accounts.json";
const NAME_LIMIT: usize = 32;
/// An email given as the name, as one taken from a sign-in is, is kept whole up to this.
const EMAIL_NAME_LIMIT: usize = 64;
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

/// A name the user typed: no control characters, no surrounding space, at most 32 characters,
/// or 64 for an email (one word with an `@`), as names taken from a sign-in are.
/// It is shown only, never used as a path.
pub(crate) fn clean_name(typed: &str) -> String {
    // The terminal's own sanitizer: escape sequences, control characters and the Unicode
    // direction marks and overrides that could reorder the footer around the name.
    let plain = crate::interactive::strip_ansi_and_controls(typed, false);
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let email = !words.contains(' ') && words.contains('@');
    words.chars().take(if email { EMAIL_NAME_LIMIT } else { NAME_LIMIT }).collect::<String>().trim_end().to_owned()
}

/// Keep the number when the saved name is read back. The space before it makes
/// even a numbered email subject to the ordinary name length limit.
pub(crate) fn distinct_name(name: String, taken: impl Fn(&str) -> bool) -> String {
    if !taken(&name) {
        return name;
    }
    let mut n = 2usize;
    loop {
        let suffix = format!(" {n}");
        let stem: String = name.chars().take(NAME_LIMIT - suffix.len()).collect();
        let candidate = format!("{}{suffix}", stem.trim_end());
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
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
    pub(crate) fn first(name: &str) -> Self {
        Self { list: vec![Account { id: FIRST.into(), name: name.into(), dir: None }], active: FIRST.into() }
    }

    /// Accounts as another store holds them.
    pub(crate) fn of(list: Vec<Account>, active: String) -> Self {
        Self { list, active }
    }

    pub(crate) fn in_use(&self) -> &Account {
        self.list.iter().find(|account| account.id == self.active).unwrap_or(&self.list[0])
    }

    /// A new id: random, so never one an account had before, and never taken from the name.
    fn new_id(&self) -> String {
        loop {
            let mut bytes = [0u8; 6];
            let _ = getrandom::getrandom(&mut bytes);
            let id = format!("a{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
            if self.list.iter().all(|account| account.id != id) {
                return id;
            }
        }
    }

    /// Adds an account under `id`, an id made for it with [`next_id`].
    pub(crate) fn add_as(&mut self, id: &str, name: &str, dir: Option<PathBuf>) {
        let name = match clean_name(name) {
            name if name.is_empty() => format!("account {}", self.list.len() + 1),
            name => name,
        };
        let taken = |name: &str| self.list.iter().any(|account| account.name == name);
        let name = distinct_name(name, taken);
        self.list.push(Account { id: id.to_owned(), name, dir });
    }

    /// Adds an account and returns its id. A folder already listed is not added twice.
    pub(crate) fn add(&mut self, name: &str, dir: Option<PathBuf>) -> String {
        if let Some(known) = self.list.iter().find(|account| account.dir.is_some() && account.dir == dir) {
            return known.id.clone();
        }
        let id = self.new_id();
        self.add_as(&id, name, dir);
        id
    }

    pub(crate) fn rename(&mut self, id: &str, name: &str) -> bool {
        let name = clean_name(name);
        // Two accounts never share a name, as when one is added: "work", then "work 2".
        let taken = |name: &str| self.list.iter().any(|account| account.id != id && account.name == name);
        let name = distinct_name(name, taken);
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
        // Decimal percentages (and fractions scaled by 100) can put an exact
        // 30-point gap just below the cutoff, e.g. 92.74 minus 62.74.
        const ROUNDING: f64 = 100.0 * f64::EPSILON;
        let now = used(&self.active)?;
        if now < 85.0 {
            return None;
        }
        self.list.iter().filter(|account| account.id != self.active)
            .filter_map(|account| Some((account, used(&account.id)?)))
            .filter(|(_, other)| now - other >= 30.0 - ROUNDING)
            .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(account, _)| account)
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

/// accounts.json as it is: an absent file is empty; one that cannot be read or is not an object
/// is an error, never taken for empty.
fn read_file(agent_dir: &Path) -> Result<Value, Error> {
    let path = agent_dir.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => match json::parse(&text) {
            Ok(value) if value.is_object() => Ok(value),
            _ => Err(format!("{} is damaged; Typo changes no account until it is fixed or removed.", path.display()).into()),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Value::new_object()),
        Err(error) => Err(format!("{}: {error}", path.display()).into()),
    }
}

/// The saved accounts of `provider`, or an error when accounts.json is damaged.
pub(crate) fn try_load(agent_dir: &Path, provider: &str, first_name: &str) -> Result<Accounts, Error> {
    let saved = read_file(agent_dir)?;
    Ok(if saved[provider].is_object() { Accounts::from_json(&saved[provider], first_name) } else { Accounts::first(first_name) })
}

/// The saved accounts of `provider` for showing and choosing; a damaged file shows the first
/// account alone, and every change stops with its error.
pub(crate) fn load(agent_dir: &Path, provider: &str, first_name: &str) -> Accounts {
    try_load(agent_dir, provider, first_name).unwrap_or_else(|_| Accounts::first(first_name))
}

/// One change of `provider`'s accounts: under the lock, the file is read again, `apply` changes
/// what is there now, and only that is written back, atomically and 0600. Fields Typo does not
/// know, in the file and in each account, are kept. A damaged file stops the change.
pub(crate) fn change<T>(agent_dir: &Path, provider: &str, apply: impl FnOnce(&mut Accounts) -> Result<T, Error>) -> Result<T, Error> {
    let _lock = crate::fsutil::lock(&agent_dir.join("accounts.lock"), true)?;
    let mut saved = read_file(agent_dir)?;
    let mut accounts = if saved[provider].is_object() { Accounts::from_json(&saved[provider], FIRST_NAME) } else { Accounts::first(FIRST_NAME) };
    let out = apply(&mut accounts)?;
    if !saved[provider].is_object() {
        saved[provider] = Value::new_object();
    }
    let section = &mut saved[provider];
    let before: Vec<Value> = section["accounts"].members().cloned().collect();
    let mut list = Value::new_array();
    for account in &accounts.list {
        let mut entry = before.iter().find(|entry| entry["id"] == account.id.as_str()).cloned().unwrap_or_else(Value::new_object);
        entry["id"] = account.id.as_str().into();
        entry["name"] = account.name.as_str().into();
        match &account.dir {
            Some(dir) => entry["dir"] = dir.to_string_lossy().as_ref().into(),
            None => { entry.remove("dir"); }
        }
        let _ = list.push(entry);
    }
    section["accounts"] = list;
    section["active"] = accounts.active.as_str().into();
    crate::fsutil::write_private(&agent_dir.join(FILE), saved.pretty(2).as_bytes())?;
    Ok(out)
}

/// A new, empty folder for a Claude account Typo adds: `claude-accounts/<id>`, mode 0700. It is
/// created by this call alone: an existing folder is an error, never reused.
pub(crate) fn new_claude_folder(agent_dir: &Path, id: &str) -> Result<PathBuf, Error> {
    let parent = agent_dir.join(CLAUDE_FOLDERS);
    let dir = parent.join(id);
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true);
    builder.create(&parent)?;
    builder.recursive(false);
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
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    /// By provider: when it was read, the id in use and its name.
    type Read = BTreeMap<String, (Instant, String, Option<String>)>;
    static NOW: Mutex<Read> = Mutex::new(BTreeMap::new());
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

/// The most columns an account's name takes in the footer.
const FOOTER_NAME: usize = 24;

/// The footer's words: the account's name, only with several, before its limits.
pub(crate) fn footer_words(name: Option<&str>, limits: Option<String>) -> Option<String> {
    // A long name, such as an email, is shortened so that the limits after it still show.
    let name = name.map(|name| crate::interactive::panel::view::shortened(name, FOOTER_NAME));
    let name = name.as_deref();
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

/// The failure reported where nobody can be asked (`-p`, `--mode json`, RPC): the provider's
/// words, then the other account and how to choose it.
pub(crate) fn at_limit_error(shown: &str, words: &str, other: bool) -> String {
    let how = if other { " Choose it on /provider to use it." } else { "" };
    [shown, &format!("{words}{how}")].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" ")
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
        Some((account, left)) => AtLimit::Switch(account.id.clone(), left.map(|left| (100.0 - left.used).max(0.0))),
        None => AtLimit::AllUsed(others.iter().filter_map(|(_, left)| left.map(|left| left.back)).filter(|back| *back > 0).min()),
    }
}

/// Another account of `provider` to offer when the one in use is at its limit: words naming it,
/// and its id when there is one to switch to. Nothing is switched here.
pub(crate) fn other_account_at_limit(provider: &str, provider_label: &str, accounts: &Accounts, signed_out: impl Fn(&str) -> bool) -> Option<(String, Option<String>)> {
    // Reset-aware: a limit whose reset time has passed is available again.
    let left = |id: &str| {
        let plan = crate::plan_usage::of(&crate::plan_usage::key(provider, id))?;
        Some(Left { used: plan.used_now()?, back: plan.back() })
    };
    let name = |id: &str| label(provider_label, accounts, id);
    match at_limit(accounts, left, signed_out) {
        AtLimit::Switch(id, Some(left)) => Some((format!("{} has {}.", name(&id), crate::plan_usage::percent_left(left)), Some(id))),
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

/// The account of each subscription that one user turn uses, fixed when the turn starts and
/// carried with every request of it: tool calls, retries, compaction, continuations, the
/// coordinator's answers and every subagent, on any transport, and their children. Only an
/// explicit "switch and resend" replaces it. Ids only; a name is kept to say which one is gone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Pins(BTreeMap<String, (String, String)>);

impl Pins {
    const PROVIDERS: [&'static str; 2] = [crate::claude_code::PROVIDER, crate::plan_usage::CODEX];

    /// The accounts in use now.
    pub(crate) fn now(agent_dir: &Path) -> Self {
        // Codex without a sign-in has none in use: its requests take whatever is there then.
        Self(Self::PROVIDERS.iter().filter_map(|provider| {
            let accounts = of_provider(agent_dir, provider);
            let name = accounts.list.iter().find(|a| a.id == accounts.active).map(|a| a.name.clone()).unwrap_or_default();
            (!accounts.active.is_empty()).then(|| (provider.to_string(), (accounts.active, name)))
        }).collect())
    }

    /// `claude-code=<id>;openai-codex=<id>`, as a parent passes it on; names from the files.
    pub(crate) fn parse(text: &str, agent_dir: &Path) -> Self {
        Self(text.split(';').filter_map(|pin| pin.split_once('=')).filter(|(_, id)| !id.is_empty()).map(|(provider, id)| {
            let name = of_provider(agent_dir, provider).list.into_iter().find(|a| a.id == id).map(|a| a.name).unwrap_or_default();
            (provider.to_owned(), (id.to_owned(), name))
        }).collect())
    }

    /// What this process's parent gave it, when it is a subagent started as its own process.
    pub(crate) fn from_parent(agent_dir: &Path) -> Option<Self> {
        let text = std::env::var(ENV_PINS).ok().filter(|text| !text.is_empty())?;
        Some(Self::parse(&text, agent_dir))
    }

    pub(crate) fn get(&self, provider: &str) -> Option<&str> {
        self.0.get(provider).map(|(id, _)| id.as_str())
    }

    /// The id and the name it had, for [`gone`].
    pub(crate) fn pin(&self, provider: &str) -> Option<(&str, &str)> {
        self.0.get(provider).map(|(id, name)| (id.as_str(), name.as_str()))
    }

    /// The user chose another account to resend with.
    pub(crate) fn set(&mut self, provider: &str, id: &str, name: &str) {
        self.0.insert(provider.to_owned(), (id.to_owned(), name.to_owned()));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// For the environment of a child process.
    pub(crate) fn text(&self) -> String {
        self.0.iter().map(|(provider, (id, _))| format!("{provider}={id}")).collect::<Vec<_>>().join(";")
    }
}

/// Whether the account `pins` names for `provider` is still saved; true without a pin.
pub(crate) fn pin_saved(agent_dir: &Path, pins: &Pins, provider: &str) -> bool {
    pins.get(provider).is_none_or(|id| of_provider(agent_dir, provider).list.iter().any(|a| a.id == id))
}

/// The sentence for a request whose account was removed while it ran: it stops, it never
/// changes to another account by itself.
pub(crate) fn gone(provider_label: &str, id: &str, name: &str) -> String {
    let which = if name.is_empty() { format!("with id {id}") } else { format!("\"{name}\"") };
    format!("The {provider_label} account {which} that this request uses is no longer saved. Choose an account on /provider and send your message again.")
}

/// The Claude account `pin` names, or the one in use when there is no pin. A pinned account
/// that is no longer saved is an error that names it.
pub(crate) fn claude_account(agent_dir: &Path, pin: Option<(&str, &str)>) -> Result<Account, crate::Error> {
    let accounts = try_load(agent_dir, crate::claude_code::PROVIDER, FIRST_NAME)?;
    match pin {
        None => Ok(accounts.in_use().clone()),
        Some((id, name)) => accounts.list.iter().find(|a| a.id == id).cloned().ok_or_else(|| gone("Claude", id, name).into()),
    }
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
    let left = (100.0 - used(&other.id)?).clamp(0.0, 100.0);
    Some(format!("{} is nearly used up. {} has {}.",
        label(provider_label, accounts, &accounts.active), label(provider_label, accounts, &other.id), crate::plan_usage::percent_left(left)))
}

/// A new account's id, before it is added: its folder is made under this name. Random, so two
/// processes adding at once never pick the same.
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
        // Kept in full, as Claude Code said them: an account is compared by these, and they are
        // shortened only where they are shown.
        let text = |name: &str| answer[name].as_str().filter(|text| !text.trim().is_empty()).map(str::to_owned);
        Self { signed_in: answer["loggedIn"].as_bool() == Some(true), email: text("email"), plan: text("subscriptionType"), org: text("orgId") }
    }

    /// The email as it is shown: without control characters, at most 64 characters.
    pub(crate) fn email_shown(&self) -> Option<String> {
        self.email.as_deref().map(clean_name).filter(|email| !email.is_empty())
    }

    /// The right side's words after the limits: email and plan when reported.
    pub(crate) fn words(&self) -> String {
        if !self.signed_in {
            return "not signed in".into();
        }
        [self.email_shown(), self.plan.as_deref().map(clean_name)].into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-accounts-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_childs_pin_counts_only_while_its_account_is_saved() {
        let dir = std::env::temp_dir().join(format!("typo-pin-saved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let codex = "openai-codex";
        // A made-up sign-in, not due for a refresh.
        let far = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64) + 3_600_000;
        std::fs::write(dir.join("auth.json"), format!(r#"{{"{codex}":{{"type":"oauth","access":"made-up-access","refresh":"made-up-refresh","expires":{far}}}}}"#)).unwrap();
        let pins = Pins::now(&dir);
        assert!(pins.get(codex).is_some());
        assert!(pin_saved(&dir, &pins, codex));
        assert!(pin_saved(&dir, &Pins::default(), codex), "no pin: nothing to miss");
        std::fs::write(dir.join("auth.json"), "{}").unwrap();
        assert!(!pin_saved(&dir, &pins, codex), "the child's account is gone: the user is asked");
        let _ = std::fs::remove_dir_all(&dir);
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
        let (w_id, s_id) = (work.clone(), spare.clone());
        let known = move |w: f64, s: f64| { let (w_id, s_id) = (w_id.clone(), s_id.clone()); move |id: &str| Some(Left { used: if id == w_id { w } else if id == s_id { s } else { 100.0 }, back: if id == w_id { 500 } else { 300 } }) };
        let nobody_out = |_: &str| false;
        assert_eq!(at_limit(&accounts, known(19.0, 50.0), nobody_out), AtLimit::Switch(work.clone(), Some(81.0)));
        // Known to be signed out: never offered.
        assert_eq!(at_limit(&accounts, known(19.0, 50.0), |id: &str| id == work), AtLimit::Switch(spare.clone(), Some(50.0)));
        // Unknown figures are offered, after known ones with some left.
        assert_eq!(at_limit(&accounts, |id: &str| (id == spare).then_some(Left { used: 99.0, back: 0 }), nobody_out), AtLimit::Switch(spare.clone(), Some(1.0)));
        assert_eq!(at_limit(&accounts, |_: &str| None, nobody_out), AtLimit::Switch(work.clone(), None));
        // All used up: when the first is back, and nothing to switch to.
        assert_eq!(at_limit(&accounts, known(100.0, 100.0), nobody_out), AtLimit::AllUsed(Some(300)));
        assert_eq!(at_limit(&accounts, known(19.0, 50.0), |_: &str| true), AtLimit::Nothing);
        assert_eq!(at_limit(&Accounts::first("personal"), |_: &str| None, nobody_out), AtLimit::Nothing);
    }

    #[test]
    fn accounts_are_told_apart_by_their_whole_email() {
        let long = |end: &str| Status::of(&object! {loggedIn:true,email:format!("{}{end}@example.com", "x".repeat(40)),orgId:"o1"});
        let known = vec![("a".to_owned(), long("one"))];
        assert_eq!(same_as(&known, &long("two")), None, "the same first 32 characters are not the same account");
        assert_eq!(same_as(&known, &long("one")), Some("a"));
        assert_eq!(long("one").email_shown().unwrap().chars().count(), 55, "an email is kept whole up to 64 characters");
        let longer = Status::of(&object! {loggedIn:true,email:format!("{}@example.com", "x".repeat(80)),orgId:"o1"});
        assert_eq!(longer.email_shown().unwrap().chars().count(), 64, "and shortened only where shown");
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
    fn names_come_clean_and_short() {
        assert_eq!(clean_name("  work\u{1b}[31m\n acct  "), "work acct");
        assert_eq!(clean_name("work\u{202E}lanosrep\u{2066}x\u{200F}"), "worklanosrepx", "no direction controls");
        assert_eq!(clean_name(&"x".repeat(80)).chars().count(), 32);
        let email = format!("{}@example.com", "a".repeat(40));
        assert_eq!(clean_name(&email), email, "an email of 52 characters is kept whole");
        assert_eq!(clean_name(&format!("{}@example.com", "a".repeat(80))).chars().count(), 64);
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
        let odd = accounts.add("../../etc", None);
        assert!(odd.starts_with('a') && odd.chars().all(|c| c.is_ascii_alphanumeric()));
        accounts.add("work", None);
        assert_eq!(accounts.list.last().unwrap().name, "work 2");
    }

    #[test]
    fn numbered_names_stay_distinct_after_reloading_a_full_length_name() {
        let dir = temp();
        let name = "木".repeat(NAME_LIMIT);
        let saved = change(&dir, crate::claude_code::PROVIDER, |accounts| {
            assert!(accounts.rename(FIRST, &name));
            for _ in 2..=9 {
                accounts.add(&name, None);
            }
            let last = accounts.add("work", None);
            assert!(accounts.rename(&last, &name));
            Ok(accounts.clone())
        }).unwrap();
        let loaded = claude(&dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(loaded.list[1].name, format!("{} 2", "木".repeat(NAME_LIMIT - 2)));
        assert_eq!(loaded.list[9].name, format!("{} 10", "木".repeat(NAME_LIMIT - 3)));
        assert_eq!(loaded, saved);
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
    fn exactly_thirty_points_more_left_qualifies_with_fractional_usage() {
        let mut accounts = Accounts::first("personal");
        accounts.add_as("a1", "work", None);
        let suggestion = |other| accounts.better(&|id| Some(if id == FIRST { 92.74 } else { other }));
        assert_eq!(suggestion(62.74).map(|a| a.name.as_str()), Some("work"));
        assert!(suggestion(62.75).is_none());
    }

    #[test]
    fn an_account_whose_limit_has_reset_is_offered_at_the_limit() {
        use crate::plan_usage::{Plan, Window};
        let now = crate::session::millis() / 1000;
        let provider = "test-offer";
        let accounts = Accounts::of(vec![
            Account { id: FIRST.into(), name: "personal".into(), dir: None },
            Account { id: "a1".into(), name: "work".into(), dir: None },
        ], FIRST.into());
        // "work" was used up, but its reset time has passed: it is full again, as the footer says.
        let full = |resets| Plan { windows: vec![Window { key: (300, String::new()), used: 100.0, resets }], reset_credits: 0 };
        crate::plan_usage::put(&crate::plan_usage::key(provider, "a1"), full(now - 5));
        let (words, id) = other_account_at_limit(provider, "Claude", &accounts, |_| false).unwrap();
        assert_eq!((words.as_str(), id.as_deref()), ("Claude · work has 100% left.", Some("a1")));
        // Still before its reset: used up, and when it is back is said.
        crate::plan_usage::put(&crate::plan_usage::key(provider, "a1"), full(now + 7200));
        let (words, id) = other_account_at_limit(provider, "Claude", &accounts, |_| false).unwrap();
        assert!(id.is_none() && words.contains("used up too"), "{words}");
    }

    #[test]
    fn a_fraction_left_is_not_zero_in_the_footer_or_switch_offer() {
        let mut accounts = Accounts::first("home");
        let work = accounts.add("work", None);
        let provider = "fraction-left";
        let key = crate::plan_usage::key(provider, &work);
        crate::plan_usage::claude_report(&key, &json::object! {rate_limits:{five_hour:{utilization:99.7}}});
        let footer = crate::plan_usage::footer(&key, false).unwrap();
        let (offer, id) = other_account_at_limit(provider, "Claude", &accounts, |_| false).unwrap();
        crate::plan_usage::forget(&key);
        assert_eq!(id, Some(work));
        assert_eq!((footer.as_str(), offer.as_str()), ("5h under 1% left", "Claude · work has under 1% left."));
    }

    #[test]
    fn without_a_terminal_the_other_account_is_part_of_the_error() {
        let shown = "You've hit your limit · resets 3pm";
        assert_eq!(at_limit_error(shown, "Claude · work has 60% left.", true), "You've hit your limit · resets 3pm Claude · work has 60% left. Choose it on /provider to use it.");
        assert_eq!(at_limit_error(shown, "Your other Claude accounts are used up too.", false), "You've hit your limit · resets 3pm Your other Claude accounts are used up too.");
        // Still one line of plain text: a JSON string stays valid.
        assert!(!at_limit_error(shown, "x", true).contains('\n'));
    }

    #[test]
    fn a_long_name_in_the_footer_leaves_room_for_the_limits() {
        let words = footer_words(Some("someone.with.a.long.name@example-company.com"), Some("5h 88% left".into())).unwrap();
        assert_eq!(words, "someone.wit….long.name@… · 5h 88% left");
        assert_eq!(footer_words(Some("work"), Some("5h 88% left".into())).unwrap(), "work · 5h 88% left");
    }

    #[test]
    fn a_turn_keeps_its_claude_account_and_stops_when_it_is_gone() {
        let dir = temp();
        let work = change(&dir, crate::claude_code::PROVIDER, |now| Ok(now.add("work", Some(dir.join("work"))))).unwrap();
        change(&dir, crate::claude_code::PROVIDER, |now| { now.choose(&work); Ok(()) }).unwrap();
        let turn = Pins::now(&dir);
        assert_eq!(turn.pin(crate::claude_code::PROVIDER), Some((work.as_str(), "work")));
        // Passed on to a child as ids alone, read back with the names saved.
        let child = Pins::parse(&turn.text(), &dir);
        assert_eq!(child, turn);
        // Another process switches back: the turn's requests stay on "work".
        change(&dir, crate::claude_code::PROVIDER, |now| { now.choose(FIRST); Ok(()) }).unwrap();
        assert_eq!(claude_account(&dir, child.pin(crate::claude_code::PROVIDER)).unwrap().id, work);
        assert_eq!(claude_account(&dir, None).unwrap().id, FIRST, "outside a turn: the one in use now");
        // Removed meanwhile: an error that names it, never the account in use instead.
        change(&dir, crate::claude_code::PROVIDER, |now| { now.remove(&work); Ok(()) }).unwrap();
        let error = claude_account(&dir, child.pin(crate::claude_code::PROVIDER)).unwrap_err().to_string();
        assert!(error.contains("\"work\"") && error.contains("/provider"), "{error}");
    }

    #[test]
    fn changes_apply_to_what_the_file_holds_now_and_keep_the_rest() {
        let dir = temp();
        std::fs::write(dir.join(FILE), r#"{"other":{"x":1},"claude-code":{"active":"first","note":"kept","accounts":[{"id":"first","name":"personal","color":"blue"}]}}"#).unwrap();
        // Two independent writers, each a change of what is there when it runs.
        let writers: Vec<_> = (0..6).map(|n| {
            let dir = dir.clone();
            std::thread::spawn(move || change(&dir, "claude-code", |now| Ok(now.add(&format!("w{n}"), Some(dir.join(format!("w{n}")))))).unwrap())
        }).collect();
        let ids: Vec<String> = writers.into_iter().map(|w| w.join().unwrap()).collect();
        let now = try_load(&dir, "claude-code", "personal").unwrap();
        assert_eq!(now.list.len(), 7);
        // A switch here and a rename from an older list there: both survive.
        change(&dir, "claude-code", |now| { now.choose(&ids[0]); Ok(()) }).unwrap();
        change(&dir, "claude-code", |now| { now.rename(FIRST, "home"); Ok(()) }).unwrap();
        let now = try_load(&dir, "claude-code", "personal").unwrap();
        assert_eq!((now.active.as_str(), now.list[0].name.as_str()), (ids[0].as_str(), "home"));
        let saved = json::parse(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!((saved["other"]["x"].as_u8(), saved["claude-code"]["note"].as_str(), saved["claude-code"]["accounts"][0]["color"].as_str()), (Some(1), Some("kept"), Some("blue")));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join(FILE)).unwrap().permissions()) & 0o777, 0o600);
        // Ids are never reused: a removed account's id is not given again.
        change(&dir, "claude-code", |now| { now.remove(&ids[1]); Ok(()) }).unwrap();
        let again = change(&dir, "claude-code", |now| Ok(now.add("new", Some(dir.join("new"))))).unwrap();
        assert!(!ids.contains(&again));
        // A damaged file is an error and stays as it is.
        std::fs::write(dir.join(FILE), "{oops").unwrap();
        assert!(try_load(&dir, "claude-code", "personal").is_err());
        assert!(change(&dir, "claude-code", |now| Ok(now.add("x", None))).is_err());
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "{oops");
        // A hand-edited id that could be a path is dropped.
        std::fs::write(dir.join(FILE), r#"{"claude-code":{"active":"../x","accounts":[{"id":"../x","name":"bad"}]}}"#).unwrap();
        let loaded = load(&dir, "claude-code", "personal");
        assert_eq!((loaded.list.len(), loaded.active.as_str()), (1, FIRST));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_folder_is_made_by_one_caller_only() {
        let dir = temp();
        assert!(new_claude_folder(&dir, "a1").is_ok());
        assert!(new_claude_folder(&dir, "a1").is_err(), "an existing folder is never reused");
        let racers: Vec<_> = (0..4).map(|_| { let dir = dir.clone(); std::thread::spawn(move || new_claude_folder(&dir, "a2").is_ok()) }).collect();
        assert_eq!(racers.into_iter().map(|r| r.join().unwrap()).filter(|made| *made).count(), 1);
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

    #[test]
    fn renaming_to_a_name_another_account_has_keeps_the_names_apart() {
        let mut accounts = Accounts::first("main");
        let work = accounts.add("work", None);
        assert!(accounts.rename(&work, "main"));
        let names: Vec<_> = accounts.list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["main", "main 2"], "two accounts never share a name, as when added");
        // Its own name again is no change.
        assert!(accounts.rename(&work, "main 2"));
        assert_eq!(accounts.list[1].name, "main 2");
    }
}
