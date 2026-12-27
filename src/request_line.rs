//! One line per provider that every Typo process shares, so that many agents use all the
//! requests a provider allows without being told "too many requests" over and over.
//!
//! A request waits here until one of the provider's keys has room. Nobody waits until the
//! provider first says to slow down: from then on the line spaces the requests of that key out,
//! allows fewer at once, and slowly tries more again. Sessions take turns; the one the user
//! talks to goes first. With several keys, each has its own limits and the least busy one is used.
//!
//! The state is a small file under `<agent folder>/request-line`. A waiting or running request
//! holds a lock on a file of its own, which the system lets go when a process dies. If the state
//! cannot be read or written, requests go out as if there were no line.
use crate::{Error, connection::Connection, provider::Cancellation};
use json::{JsonValue as Value, object};
use regex_lite::Regex;
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const SECOND: u64 = 1000;
/// What was learned about a key is dropped when it was not used for this long.
const FORGET: u64 = 60 * 60 * SECOND;
/// How long a key that was refused, or has no credit left, is passed over for another one.
const BENCH: u64 = 10 * 60 * SECOND;
const LONGEST_PAUSE: u64 = 60 * SECOND;
const LONGEST_GAP: u64 = 5 * SECOND;
/// So many starts within a second before a "too many requests" mean that they came too fast,
/// not that too many were running.
const FAST: usize = 4;
/// ponytail: a request made while an extension of the same process holds the only slot would wait
/// for itself. It goes ahead when no request started for this long; track the owner if that matters.
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
/// A waiting request asks at least every 2 s. One that has not for this long is stopped
/// (Ctrl+Z), and nobody waits behind it until it asks again.
const ASLEEP: u64 = 10 * SECOND;
/// The lock is held for moments. Longer means its holder is stopped.
const LONGEST_LOCK: Duration = Duration::from_secs(5);

/// No credit left. Some providers send this as a 429 too, so it is looked for first.
static NO_CREDIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)insufficient_quota|insufficient.{0,20}(?:credit|balance|funds)|credit balance is too low|out of budget|available balance|monthly usage limit").unwrap()
});
static SLOW_DOWN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)rate.?limit|too many requests|\b429\b").unwrap());
static KEY_REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    // The number only where a status stands: errors also count tokens.
    Regex::new(r"(?i)(?:^|status |http |error |\()40[12]\b|quota exceeded|(?:invalid|incorrect).{0,20}api.?key|invalid_api_key|authentication_error").unwrap()
});

/// What the end of a request says about the key it used.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Fine,
    SlowDown,
    KeyRefused,
    /// Nothing: it was stopped, or failed for another reason.
    Other,
}

impl Outcome {
    fn of_error(error: &str) -> Self {
        if NO_CREDIT.is_match(error) {
            Self::KeyRefused
        } else if SLOW_DOWN.is_match(error) {
            Self::SlowDown
        } else if KEY_REFUSED.is_match(error) {
            Self::KeyRefused
        } else {
            Self::Other
        }
    }
}

/// One key of a provider.
#[derive(Default)]
struct Lane {
    /// Requests allowed at once; 0 while the provider has not complained.
    limit: f64,
    /// Milliseconds between two starts.
    gap: f64,
    /// No request starts before this time.
    until: u64,
    /// When the limits were last lowered. Older requests say nothing new.
    cut: u64,
    /// Times in a row that the provider said to slow down.
    strikes: u32,
    benched: u64,
    used: u64,
    /// Starts within the last second.
    starts: Vec<u64>,
    active: Vec<String>,
}

impl Lane {
    fn read(value: &Value) -> Self {
        Self {
            limit: value["limit"].as_f64().unwrap_or_default(),
            gap: value["gap"].as_f64().unwrap_or_default(),
            until: value["until"].as_u64().unwrap_or_default(),
            cut: value["cut"].as_u64().unwrap_or_default(),
            strikes: value["strikes"].as_u32().unwrap_or_default(),
            benched: value["benched"].as_u64().unwrap_or_default(),
            used: value["used"].as_u64().unwrap_or_default(),
            starts: value["starts"].members().filter_map(Value::as_u64).collect(),
            active: names(&value["active"]),
        }
    }

    fn write(&self) -> Value {
        object! {
            limit: self.limit, gap: self.gap, until: self.until, cut: self.cut, strikes: self.strikes,
            benched: self.benched, used: self.used, starts: self.starts.clone(), active: self.active.clone(),
        }
    }

    /// Times from before the clock was set back would hold requests up until it catches up.
    fn no_later_than(&mut self, now: u64) {
        self.until = self.until.min(now + LONGEST_PAUSE);
        self.benched = self.benched.min(now + BENCH);
        self.cut = self.cut.min(now);
        self.used = self.used.min(now);
        self.starts.retain(|at| *at <= now);
    }

    /// The limit in force, with the user's own.
    fn most(&self, cap: Option<usize>) -> usize {
        let learned = if self.limit > 0.0 { self.limit as usize } else { usize::MAX };
        learned.min(cap.unwrap_or(usize::MAX)).max(1)
    }

    /// When the next request may start, if one may at all.
    fn opens(&self, cap: Option<usize>) -> Option<u64> {
        (self.active.len() < self.most(cap))
            .then(|| self.until.max(self.starts.last().map_or(0, |last| last + self.gap as u64)))
    }

    fn start(&mut self, name: &str, now: u64) {
        if now.saturating_sub(self.used) > FORGET {
            *self = Self { active: std::mem::take(&mut self.active), ..Self::default() };
        }
        self.used = now;
        self.starts.retain(|at| now.saturating_sub(*at) < SECOND);
        self.starts.push(now);
        self.active.push(name.to_owned());
    }

    fn end(&mut self, name: &str, started: u64, outcome: Outcome, now: u64) {
        let running = self.active.len().max(1);
        self.active.retain(|other| other != name);
        match outcome {
            Outcome::Fine => {
                self.strikes = 0;
                self.benched = 0;
                self.gap = if self.gap > 10.0 { self.gap * 0.9 } else { 0.0 };
                // Only a full key shows that more might fit.
                if self.limit > 0.0 && running + 1 >= self.limit as usize {
                    self.limit += 1.0 / self.limit;
                }
            }
            // Many requests are refused in one go: the first one counts for all of them.
            Outcome::SlowDown if started >= self.cut => {
                let fast = self.starts.iter().filter(|at| started.abs_diff(**at) < SECOND).count();
                if fast >= FAST {
                    self.gap = (3000.0 / fast as f64).max(self.gap * 2.0).min(LONGEST_GAP as f64);
                } else {
                    let most = if self.limit > 0.0 { self.limit.min(running as f64) } else { running as f64 };
                    self.limit = (most * 0.8).max(1.0);
                }
                self.until = now + (SECOND << self.strikes.min(6)).min(LONGEST_PAUSE);
                self.strikes += 1;
                self.cut = now;
            }
            Outcome::KeyRefused => self.benched = now + BENCH,
            Outcome::SlowDown | Outcome::Other => {}
        }
    }
}

struct Waiting {
    name: String,
    lead: bool,
    lanes: Vec<String>,
    /// When it last asked; none from a Typo that does not say.
    seen: Option<u64>,
}

#[derive(Default)]
struct Line {
    lanes: HashMap<String, Lane>,
    waiting: Vec<Waiting>,
    /// When dead requests were last looked for.
    swept: u64,
}

fn names(value: &Value) -> Vec<String> {
    value.members().filter_map(|name| name.as_str().map(str::to_owned)).collect()
}

/// What a waiting request is told.
#[derive(Debug, PartialEq)]
enum Next {
    Go(String),
    /// Look again after so many milliseconds; so many are ahead.
    Wait(u64, usize),
}

impl Line {
    fn read(value: &Value) -> Self {
        Self {
            lanes: value["lanes"].entries().map(|(id, lane)| (id.to_owned(), Lane::read(lane))).collect(),
            waiting: value["waiting"].members().map(|entry| Waiting {
                name: entry["name"].as_str().unwrap_or_default().to_owned(),
                lead: entry["lead"] == true,
                lanes: names(&entry["lanes"]),
                seen: entry["seen"].as_u64(),
            }).collect(),
            swept: value["swept"].as_u64().unwrap_or_default(),
        }
    }

    fn write(&self) -> Value {
        let mut lanes = Value::new_object();
        for (id, lane) in &self.lanes {
            lanes[id.as_str()] = lane.write();
        }
        object! {
            lanes: lanes, swept: self.swept,
            waiting: self.waiting.iter().map(|entry| object! {
                name: entry.name.as_str(), lead: entry.lead, lanes: entry.lanes.clone(), seen: entry.seen,
            }).collect::<Vec<_>>(),
        }
    }

    /// Take a place (once), then start as soon as a key has room that nobody ahead could use.
    fn ask(&mut self, name: &str, lead: bool, keys: &[String], last: Option<&str>, cap: Option<usize>, now: u64) -> Next {
        let place = match self.waiting.iter().position(|entry| entry.name == name) {
            Some(place) => place,
            None => {
                // Sessions the user talks to go before agents; otherwise first come, first served.
                // A session asks for its next request only after the last one, so all take turns.
                let place = if lead { self.waiting.iter().take_while(|entry| entry.lead).count() } else { self.waiting.len() };
                self.waiting.insert(place, Waiting { name: name.to_owned(), lead, lanes: keys.to_vec(), seen: Some(now) });
                place
            }
        };
        // Written only every couple of seconds, so that looking does not rewrite the file.
        if self.waiting[place].seen.is_some_and(|seen| now.saturating_sub(seen) >= 2 * SECOND) {
            self.waiting[place].seen = Some(now);
        }
        for key in keys {
            self.lanes.entry(key.clone()).or_default();
        }
        // A refused key is passed over while another one is left.
        let mut open: Vec<&String> = keys.iter().filter(|key| self.lanes[*key].benched <= now).collect();
        if open.is_empty() {
            open = keys.iter().collect();
        }
        // A key is taken when those ahead would fill it; while starts are spaced, when anyone is ahead.
        let taken = |key: &String| {
            let ahead = self.waiting[..place].iter()
                .filter(|entry| entry.seen.is_none_or(|seen| now.saturating_sub(seen) < ASLEEP) && entry.lanes.contains(key))
                .count();
            let lane = &self.lanes[key.as_str()];
            let room = if lane.gap > 0.0 { 1 } else { lane.most(cap).saturating_sub(lane.active.len()) };
            ahead > 0 && ahead >= room
        };
        let free = open.iter().filter(|key| !taken(key))
            .filter_map(|key| self.lanes[key.as_str()].opens(cap).map(|at| (*key, at)));
        let ready = free.clone().filter(|(_, at)| *at <= now)
            // The provider's prompt cache belongs to a key: stay with it when it has room.
            .min_by_key(|(key, _)| (Some(key.as_str()) != last, self.lanes[*key].active.len()))
            .map(|(key, _)| key.clone());
        if let Some(key) = ready {
            self.waiting.remove(place);
            self.lanes.get_mut(&key).unwrap().start(name, now);
            return Next::Go(key);
        }
        let soonest = free.map(|(_, at)| at.saturating_sub(now)).min();
        // Those far back look less often, so that a long line does not keep the computer busy.
        let turn = (100 + 10 * place as u64).min(2000);
        Next::Wait(soonest.map_or(turn, |soonest| soonest.clamp(20, 500)), place)
    }

    fn all(&self) -> Vec<String> {
        self.waiting.iter().map(|entry| entry.name.clone())
            .chain(self.lanes.values().flat_map(|lane| lane.active.iter().cloned())).collect()
    }

    fn forget(&mut self, gone: &[String], now: u64) {
        self.waiting.retain(|entry| !gone.contains(&entry.name));
        for lane in self.lanes.values_mut() {
            lane.active.retain(|name| !gone.contains(name));
        }
        self.lanes.retain(|_, lane| !lane.active.is_empty() || now.saturating_sub(lane.used) <= FORGET);
    }
}

fn hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hasher.finalize()[..12].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The files of one line.
#[derive(Clone)]
struct Store {
    dir: PathBuf,
    id: String,
}

impl Store {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.{name}", self.id))
    }

    fn change<T>(&self, change: impl FnOnce(&mut Line, u64) -> T) -> Result<T, Error> {
        self.change_until(&Cancellation::default(), change)
    }

    fn change_until<T>(&self, cancel: &Cancellation, change: impl FnOnce(&mut Line, u64) -> T) -> Result<T, Error> {
        let lock = private(&self.file("lock"))?;
        let since = Instant::now();
        while let Err(error) = lock.try_lock() {
            if let fs::TryLockError::Error(error) = error {
                return Err(error.into());
            }
            if cancel.aborted() || since.elapsed() > LONGEST_LOCK {
                return Err("The line is locked".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let path = self.file("json");
        let now = crate::session::millis();
        // A state that cannot be read is started again: it holds nothing worth keeping.
        let before = fs::read_to_string(&path).unwrap_or_default();
        let mut line = json::parse(&before).map_or_else(|_| Line::default(), |value| Line::read(&value));
        line.swept = line.swept.min(now);
        line.waiting.iter_mut().for_each(|entry| entry.seen = entry.seen.map(|seen| seen.min(now)));
        line.lanes.values_mut().for_each(|lane| lane.no_later_than(now));
        if now.saturating_sub(line.swept) > 2 * SECOND {
            line.swept = now;
            let gone: Vec<_> = line.all().into_iter().filter(|name| self.dead(name)).collect();
            line.forget(&gone, now);
        }
        let result = change(&mut line, now);
        let text = line.write().dump();
        if text == before {
            return Ok(result);
        }
        let new = self.file("new");
        {
            use std::io::Write;
            let mut file = private(&new)?;
            file.set_len(0)?;
            file.write_all(text.as_bytes())?;
        }
        fs::rename(&new, &path)?;
        Ok(result)
    }

    /// Whether the process of this request is gone. Its file goes with it.
    fn dead(&self, name: &str) -> bool {
        let path = self.file(name);
        match fs::OpenOptions::new().read(true).write(true).open(&path) {
            Ok(file) => match file.try_lock() {
                Ok(()) => {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    true
                }
                Err(_) => false,
            },
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    }
}

fn private(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

thread_local! {
    /// This thread is already sending a request; one made on the way must not wait for it.
    static SENDING: Cell<bool> = const { Cell::new(false) };
}
/// The key each line last gave this process.
static LAST: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

/// A place in the line, then a running request.
struct Turn {
    store: Store,
    name: String,
    /// Locked for as long as this request waits or runs.
    alive: Option<fs::File>,
    key: Option<String>,
    started: u64,
    outcome: Outcome,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let _ = self.store.change(|line, now| {
            match self.key.as_ref().and_then(|key| line.lanes.get_mut(key)) {
                Some(lane) => lane.end(&self.name, self.started, self.outcome, now),
                None => line.waiting.retain(|entry| entry.name != self.name),
            }
        });
        drop(self.alive.take());
        let _ = fs::remove_file(self.store.file(&self.name));
    }
}

impl Turn {
    fn new(store: Store) -> Result<Self, Error> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(&store.dir)?;
        let name = format!("{}-{}-{}", std::process::id(), crate::session::millis(), COUNT.fetch_add(1, Ordering::Relaxed));
        let alive = private(&store.file(&name))?;
        alive.lock()?;
        Ok(Self { store, name, alive: Some(alive), key: None, started: 0, outcome: Outcome::Other })
    }

    /// Wait until a key has room. False when the user stopped it.
    fn wait(&mut self, keys: &[String], cap: Option<usize>, cancel: &Cancellation) -> Result<bool, Error> {
        let lead = std::env::var_os(crate::subagent::ENV_SUBAGENT_DEPTH).is_none();
        let last = LAST.lock().unwrap().get(&self.store.id).cloned();
        let since = Instant::now();
        // The last start of any request, and when this one first saw it.
        let mut moved = (0, since);
        let mut notice = None;
        loop {
            if cancel.aborted() {
                return Ok(false);
            }
            let asked = self.store.change_until(cancel, |line, now| {
                let next = line.ask(&self.name, lead, keys, last.as_deref(), cap, now);
                if matches!(next, Next::Go(_)) {
                    self.started = now;
                }
                (next, keys.iter().map(|key| line.lanes[key].used).max().unwrap_or_default())
            });
            let (next, started) = match asked {
                Ok(asked) => asked,
                Err(_) if cancel.aborted() => return Ok(false),
                Err(error) => return Err(error),
            };
            if started != moved.0 {
                moved = (started, Instant::now());
            }
            match next {
                Next::Go(key) => {
                    LAST.lock().unwrap().insert(self.store.id.clone(), key.clone());
                    self.key = Some(key);
                    return Ok(true);
                }
                Next::Wait(..) if moved.1.elapsed() > LONGEST_WAIT => return Err("The line does not move".into()),
                Next::Wait(delay, ahead) => {
                    if since.elapsed() > Duration::from_secs(1) {
                        notice.get_or_insert_with(crate::working_indicator::WaitingInLine::start).ahead(ahead);
                    }
                    std::thread::sleep(Duration::from_millis(delay));
                }
            }
        }
    }
}

/// The line of a connection, and its keys by lane. None for accounts that have limits of their own.
fn line_of(connection: &Connection) -> Option<(Store, Vec<(String, Option<String>)>)> {
    if crate::freepi::is_freepi_provider(&connection.provider) || connection.provider == crate::timp::ID {
        return None;
    }
    let dir = crate::resources::agent_dir().ok()?.join("request-line");
    let origin = url::Url::parse(&connection.url).ok()?.origin().ascii_serialization();
    let id = hash(&[&connection.provider, &origin]);
    let lane = |key: &str| hash(&["key", &connection.provider, &origin, key]);
    let mut keys = vec![(lane(connection.line_key()), None)];
    keys.extend(connection.more_keys().into_iter().map(|key| (lane(&key), Some(key))));
    Some((Store { dir, id }, keys))
}

/// Send a request when it is its turn, with the key that has room.
pub(crate) fn send<T>(
    connection: &Connection,
    cancel: &Cancellation,
    send: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    if SENDING.get() {
        return send(connection);
    }
    let Some((store, keys)) = line_of(connection) else { return send(connection) };
    let lanes: Vec<_> = keys.iter().map(|(lane, _)| lane.clone()).collect();
    let mut turn = match Turn::new(store).and_then(|mut turn| Ok((turn.wait(&lanes, connection.request_cap, cancel)?, turn))) {
        Ok((true, turn)) => turn,
        Ok((false, _)) => return Err("Request aborted".into()),
        // Without a working line the request goes out as before.
        Err(_) => return send(connection),
    };
    let other = keys.into_iter().find(|(lane, _)| Some(lane) == turn.key.as_ref()).and_then(|(_, key)| key)
        .map(|key| connection.with_key(key));
    struct Sending;
    impl Drop for Sending {
        fn drop(&mut self) {
            SENDING.set(false);
        }
    }
    SENDING.set(true);
    let _sending = Sending;
    let result = send(other.as_ref().unwrap_or(connection));
    turn.outcome = match &result {
        _ if cancel.aborted() => Outcome::Other,
        Ok(_) => Outcome::Fine,
        Err(error) => Outcome::of_error(&error.to_string()),
    };
    result
}

/// Whether requests of this connection wait in a line, which then also decides when to try again.
pub(crate) fn applies(connection: &Connection) -> bool {
    line_of(connection).is_some()
}

/// The connection with the key this process used last: the provider's prompt cache belongs to it.
pub(crate) fn last_used(connection: &Connection) -> Option<Connection> {
    let (store, keys) = line_of(connection).filter(|(_, keys)| keys.len() > 1)?;
    let last = LAST.lock().unwrap().get(&store.id).cloned()?;
    keys.into_iter().find(|(lane, _)| *lane == last)?.1.map(|key| connection.with_key(key))
}

/// Whether the process with this id has a request that waits for its turn.
pub(crate) fn waits(pid: u32) -> bool {
    let Ok(files) = crate::resources::agent_dir().and_then(|dir| Ok(fs::read_dir(dir.join("request-line"))?)) else {
        return false;
    };
    let mine = format!("{pid}-");
    files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|end| end == "json"))
        .filter_map(|path| json::parse(&fs::read_to_string(path).ok()?).ok())
        .any(|line| line["waiting"].members().any(|entry| entry["name"].as_str().is_some_and(|name| name.starts_with(&mine))))
}

/// After a key was refused or ran out of credit: is there another one to try? `tried` counts the
/// refusals in this turn, so that it ends when the line could not remember them.
pub(crate) fn another_key(connection: &Connection, error: &str, tried: usize) -> bool {
    if Outcome::of_error(error) != Outcome::KeyRefused {
        return false;
    }
    let Some((store, keys)) = line_of(connection).filter(|(_, keys)| tried < keys.len()) else { return false };
    store.change(|line, now| keys.iter().any(|(lane, _)| line.lanes.get(lane).is_none_or(|lane| lane.benched <= now)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn go(line: &mut Line, name: &str, keys: &[String], now: u64) -> Option<String> {
        match line.ask(name, false, keys, None, None, now) {
            Next::Go(key) => Some(key),
            Next::Wait(..) => None,
        }
    }

    #[test]
    fn nobody_waits_until_the_provider_complains() {
        let (mut line, k) = (Line::default(), keys(&["k"]));
        assert!((0..100).all(|n| go(&mut line, &format!("r{n}"), &k, 5000).is_some()));
    }

    #[test]
    fn too_many_at_once_lowers_the_limit_and_success_raises_it() {
        let (mut line, k) = (Line::default(), keys(&["k"]));
        for n in 0..10 {
            assert!(go(&mut line, &format!("r{n}"), &k, 10_000 + n * 2000).is_some());
        }
        line.lanes.get_mut("k").unwrap().end("r9", 28_000, Outcome::SlowDown, 28_100);
        // The one that was refused at the same moment does not lower it a second time.
        line.lanes.get_mut("k").unwrap().end("r8", 26_000, Outcome::SlowDown, 28_100);
        assert_eq!(line.lanes["k"].most(None), 8);
        assert!(go(&mut line, "a", &k, 28_200).is_none(), "the pause");
        assert!(go(&mut line, "a", &k, 29_200).is_none(), "eight still run");
        line.lanes.get_mut("k").unwrap().end("r0", 10_000, Outcome::Fine, 29_300);
        assert!(go(&mut line, "a", &k, 29_400).is_some());
        for n in 0..20 {
            let lane = line.lanes.get_mut("k").unwrap();
            lane.active = (0..lane.most(None)).map(|i| format!("x{i}")).collect();
            lane.end("x0", 30_000, Outcome::Fine, 30_000 + n);
        }
        assert!(line.lanes["k"].most(None) > 8);
        assert_eq!(line.lanes["k"].most(Some(3)), 3, "the user's own limit holds");
    }

    #[test]
    fn a_burst_is_spaced_out_instead() {
        let (mut line, k) = (Line::default(), keys(&["k"]));
        for n in 0..30 {
            go(&mut line, &format!("r{n}"), &k, 10_000);
        }
        line.lanes.get_mut("k").unwrap().end("r29", 10_000, Outcome::SlowDown, 10_100);
        assert_eq!(line.lanes["k"].limit, 0.0);
        assert!(go(&mut line, "a", &k, 11_200).is_some());
        assert!(go(&mut line, "b", &k, 11_250).is_none());
        assert!(go(&mut line, "b", &k, 11_300).is_some());
    }

    #[test]
    fn sessions_take_turns_and_the_user_goes_first() {
        let (mut line, k) = (Line::default(), keys(&["k"]));
        let mut ask = |name: &str, lead, now| line.ask(name, lead, &k, None, Some(1), now);
        assert_eq!(ask("a", false, 1), Next::Go("k".into()));
        assert!(matches!(ask("b", false, 2), Next::Wait(_, 0)));
        assert!(matches!(ask("c", false, 3), Next::Wait(_, 1)));
        assert!(matches!(ask("user", true, 4), Next::Wait(_, 0)));
        line.lanes.get_mut("k").unwrap().end("a", 1, Outcome::Fine, 5);
        let mut order = Vec::new();
        while order.len() < 4 {
            for (name, lead) in [("a", false), ("c", false), ("b", false), ("user", true)] {
                if !order.contains(&name) && line.ask(name, lead, &k, None, Some(1), 10) == Next::Go("k".into()) {
                    order.push(name);
                    line.lanes.get_mut("k").unwrap().end(name, 10, Outcome::Fine, 10);
                }
            }
        }
        assert_eq!(order, ["user", "b", "c", "a"]);
    }

    #[test]
    fn keys_share_the_work_and_a_refused_one_is_passed_over() {
        let (mut line, k) = (Line::default(), keys(&["one", "two"]));
        for n in 0..10 {
            go(&mut line, &format!("r{n}"), &k, 5000);
        }
        assert_eq!((line.lanes["one"].active.len(), line.lanes["two"].active.len()), (5, 5));
        assert_eq!(line.ask("s", false, &k, Some("two"), None, 5000), Next::Go("two".into()));
        line.lanes.get_mut("one").unwrap().end("r0", 5000, Outcome::KeyRefused, 5100);
        assert!((0..9).all(|n| go(&mut line, &format!("p{n}"), &k, 6000).as_deref() == Some("two")));
        // Somebody who waits for a full key does not hold up a request for another one.
        assert!(matches!(line.ask("w", false, &keys(&["two"]), None, Some(1), 6000), Next::Wait(..)));
        assert_eq!(line.ask("v", false, &keys(&["three"]), None, Some(1), 6000), Next::Go("three".into()));
    }

    #[test]
    fn free_slots_are_used_by_all_who_fit_and_a_stopped_request_holds_nobody() {
        let (mut line, k) = (Line::default(), keys(&["k"]));
        assert_eq!(line.ask("a", false, &k, None, Some(1), 0), Next::Go("k".into()));
        for name in ["b", "c", "d"] {
            assert!(matches!(line.ask(name, false, &k, None, Some(1), 1000), Next::Wait(..)));
        }
        // Three slots: the third in line need not wait for the two ahead to wake.
        assert_eq!(line.ask("d", false, &k, None, Some(4), 2000), Next::Go("k".into()));
        line.lanes.get_mut("k").unwrap().active.clear();
        // `b` was stopped: it no longer asks, and `c` does not wait for it.
        assert_eq!(line.ask("c", false, &k, None, Some(1), 1000 + ASLEEP), Next::Go("k".into()));
    }

    #[test]
    fn a_held_lock_ends_the_wait_when_the_user_stops_it() {
        let dir = std::env::temp_dir().join(format!("typo-line-lock-{}", std::process::id()));
        let store = Store { dir: dir.clone(), id: "p".into() };
        let mut turn = Turn::new(store.clone()).unwrap();
        let held = private(&store.file("lock")).unwrap();
        held.lock().unwrap();
        let since = Instant::now();
        assert!(!turn.wait(&keys(&["k"]), None, &Cancellation::with_timeout(Duration::from_millis(200))).unwrap());
        assert!(since.elapsed() < LONGEST_LOCK);
        drop(held);
        drop(turn);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn errors_say_what_happened_to_the_key() {
        for (error, outcome) in [
            ("HTTP 429: slow down", Outcome::SlowDown),
            ("Rate limit reached", Outcome::SlowDown),
            ("429 insufficient_quota", Outcome::KeyRefused),
            ("401 Incorrect API key provided", Outcome::KeyRefused),
            ("429 Rate limit reached: Limit 30000, Used 29600, Requested 402", Outcome::SlowDown),
            ("429 Quota exceeded for metric: requests per minute", Outcome::SlowDown),
            ("400 Your credit balance is too low to access the Anthropic API", Outcome::KeyRefused),
            ("400 maximum is 401 tokens", Outcome::Other),
            ("503 overloaded", Outcome::Other),
            ("request 14290 failed", Outcome::Other),
        ] {
            assert_eq!(Outcome::of_error(error), outcome, "{error}");
        }
    }

    #[test]
    fn a_clock_set_back_does_not_hold_requests_up() {
        let (mut line, k) = (Line::default(), keys(&["k"]));
        assert!(go(&mut line, "a", &k, 90_000_000).is_some());
        line.lanes.get_mut("k").unwrap().end("a", 90_000_000, Outcome::SlowDown, 90_000_000);
        line.lanes.get_mut("k").unwrap().no_later_than(1_000_000);
        assert!(go(&mut line, "b", &k, 1_000_000 + LONGEST_PAUSE).is_some());
    }

    #[test]
    fn a_dead_request_frees_its_place_and_no_key_is_written() {
        let dir = std::env::temp_dir().join(format!("typo-line-{}", std::process::id()));
        let store = Store { dir: dir.clone(), id: "p".into() };
        let k = keys(&["k"]);
        let mut first = Turn::new(store.clone()).unwrap();
        assert!(first.wait(&k, Some(1), &Cancellation::default()).unwrap());
        let mut second = Turn::new(store.clone()).unwrap();
        let stopped = Cancellation::with_timeout(Duration::from_millis(300));
        assert!(!second.wait(&k, Some(1), &stopped).unwrap());
        drop(second);
        // The process of the first one dies: the system lets go of its lock, nothing else happens.
        drop(first.alive.take());
        std::mem::forget(first);
        store.change(|line, _| line.swept = 0).unwrap();
        let mut third = Turn::new(store.clone()).unwrap();
        assert!(third.wait(&k, Some(1), &Cancellation::with_timeout(Duration::from_secs(20))).unwrap());
        drop(third);
        assert!(store.change(|line, _| line.all().is_empty()).unwrap());
        fs::remove_dir_all(dir).unwrap();
        assert!(!hash(&["key", "made-up-key"]).contains("made-up"));
    }
}
