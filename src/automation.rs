//! Durable automations: `typo cron` jobs that run on a schedule even when no Typo is open.
//!
//! Jobs live in `automation/jobs.json` under the agent directory. The operating system's own
//! scheduler (launchd on macOS, cron on Linux) runs `typo cron tick` every minute; each tick
//! starts the jobs that are due as headless `typo -p` runs, one at a time per job, with a
//! timeout, and keeps every run's output in `automation/runs/<job>/`. Triggers
//! (`typo trigger`) start runs through the same engine.
use crate::{Error, tasks_loop::ScheduleSpec};
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

const HELP: &str = "Usage:
  typo cron add <schedule> <prompt> [options]   Schedule a headless run
  typo cron list [--json]                       Jobs, next run and last result
  typo cron show <job>                          Everything about one job
  typo cron run <job>                           Run it now and wait for the result
  typo cron pause <job> | resume <job>          Stop or restart a job's schedule
  typo cron rm <job|all>                        Delete (its logs are kept)
  typo cron logs <job> [--list] [--last N]      Show the latest run's output, or list runs
  typo cron next [N]                            The next N runs across all jobs
  typo cron tick                                Start every due job (the OS scheduler calls this)
  typo cron install | uninstall | status        Let the operating system run `tick` every minute

<schedule> is an interval (`30s`, `5m`, `2h`) or a five-field cron expression in local time
(`'0 9 * * 1-5'`). <job> is an id or a name.

Options for add:
  --name NAME             Short, unique name (default: the prompt's first four words)
  --cwd DIR               Working directory (default: the current one)
  --model PROVIDER/MODEL  Model for this job (default: your default model)
  --permission-mode MODE  unrestricted, ask, auto or read-only (default: auto). Nobody is there to
                          approve prompts, so anything that would ask is refused.
  --tools a,b,c           Limit the built-in tools
  --timeout DURATION      Kill the run after this long (default: 30m)
  --max-runs N            Stop after N runs (0 = no limit)
Prompts can also be given on standard input: `echo 'summarize the day' | typo cron add 0\\ 18\\ \\*\\ \\*\\ \\* -`.";

pub(crate) const DEFAULT_TIMEOUT_SECS: u64 = 30 * 60;

// ---------------------------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------------------------

pub(crate) fn dir() -> Result<PathBuf, Error> {
    let dir = crate::resources::agent_dir()?.join("automation");
    create_private_dir(&dir)?;
    Ok(dir)
}

/// `create_dir_all`, but the directories it makes are owner-only: run logs hold prompts and
/// model output (a trigger's payload can be untrusted), so nothing under `automation/` should
/// be readable by other users. Directories that already exist keep their mode.
#[cfg(unix)]
fn create_private_dir(path: &Path) -> Result<(), Error> {
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::fs::PermissionsExt;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    // Directories made by older versions were 0755; tighten our own folder on upgrade
    // (never through a symlink, which may point at something that isn't ours).
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && meta.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> Result<(), Error> {
    fs::create_dir_all(path)?;
    Ok(())
}

/// Open `path` for appending, creating it owner-only when it does not exist. An existing file
/// keeps the mode it has.
pub(crate) fn private_log(path: &Path) -> Result<fs::File, Error> {
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    // Logs written by older versions were 0644; tighten them before appending more output
    // (a symlinked log, e.g. to /dev/null, is left alone).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(path)?;
        if meta.is_file() && meta.permissions().mode() & 0o077 != 0 {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(file)
}

/// The scheduler's own output file. launchd and cron append to it themselves, so create it
/// owner-only first rather than letting them leave a world-readable file.
#[cfg(unix)]
fn tick_log() -> Result<PathBuf, Error> {
    let path = dir()?.join("tick.log");
    private_log(&path)?;
    Ok(path)
}

fn lock(path: &Path, wait: bool) -> Result<Option<fs::File>, Error> {
    crate::fsutil::lock(path, wait)
}

fn write_private(path: &Path, text: &str) -> Result<(), Error> {
    crate::fsutil::write_private(path, text.as_bytes())
}

// ---------------------------------------------------------------------------------------------
// Jobs
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Job {
    pub id: String,
    pub name: String,
    pub schedule: String,
    pub prompt: String,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub permission_mode: String,
    pub tools: Option<String>,
    pub timeout_secs: u64,
    pub enabled: bool,
    pub max_runs: Option<u64>,
    pub runs: u64,
    pub created_ms: u64,
    pub next_fire_ms: u64,
    pub last: Option<Last>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Last {
    pub at_ms: u64,
    pub status: String,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub log: String,
}

impl Job {
    fn to_json(&self) -> Value {
        let mut value = object! {
            id: self.id.as_str(), name: self.name.as_str(), schedule: self.schedule.as_str(),
            prompt: self.prompt.as_str(), cwd: self.cwd.to_string_lossy().as_ref(),
            permissionMode: self.permission_mode.as_str(), timeoutSecs: self.timeout_secs,
            enabled: self.enabled, runs: self.runs, createdAt: self.created_ms, nextFireAt: self.next_fire_ms,
        };
        if let Some(model) = &self.model {
            value["model"] = model.as_str().into();
        }
        if let Some(tools) = &self.tools {
            value["tools"] = tools.as_str().into();
        }
        if let Some(max) = self.max_runs {
            value["maxRuns"] = max.into();
        }
        if let Some(last) = &self.last {
            value["last"] = object! { at: last.at_ms, status: last.status.as_str(), durationMs: last.duration_ms, log: last.log.as_str() };
            if let Some(code) = last.exit_code {
                value["last"]["exitCode"] = code.into();
            }
        }
        value
    }

    fn from_json(value: &Value) -> Option<Self> {
        let last = value["last"].is_object().then(|| Last {
            at_ms: value["last"]["at"].as_u64().unwrap_or(0),
            status: value["last"]["status"].as_str().unwrap_or("").to_owned(),
            exit_code: value["last"]["exitCode"].as_i32(),
            duration_ms: value["last"]["durationMs"].as_u64().unwrap_or(0),
            log: value["last"]["log"].as_str().unwrap_or("").to_owned(),
        });
        Some(Self {
            id: value["id"].as_str()?.to_owned(),
            name: value["name"].as_str()?.to_owned(),
            schedule: value["schedule"].as_str()?.to_owned(),
            prompt: value["prompt"].as_str()?.to_owned(),
            cwd: PathBuf::from(value["cwd"].as_str()?),
            model: value["model"].as_str().map(str::to_owned),
            permission_mode: value["permissionMode"].as_str().unwrap_or("auto").to_owned(),
            tools: value["tools"].as_str().map(str::to_owned),
            timeout_secs: value["timeoutSecs"].as_u64().unwrap_or(DEFAULT_TIMEOUT_SECS),
            enabled: value["enabled"].as_bool().unwrap_or(true),
            max_runs: value["maxRuns"].as_u64(),
            runs: value["runs"].as_u64().unwrap_or(0),
            created_ms: value["createdAt"].as_u64().unwrap_or(0),
            next_fire_ms: value["nextFireAt"].as_u64().unwrap_or(0),
            last,
        })
    }
}

/// The local UTC offset in force at `ms`, from the system's own time zone rules.
fn utc_offset_at(ms: u64, zone: Option<&str>) -> Option<i64> {
    let seconds = (ms / 1000).to_string();
    // GNU date takes `-d @N`; BSD and macOS date take `-r N`.
    [vec!["-d".to_owned(), format!("@{seconds}"), "+%z".to_owned()], vec!["-r".to_owned(), seconds, "+%z".to_owned()]]
        .into_iter()
        .find_map(|args| {
            let mut date = Command::new("date");
            date.args(&args).stdin(Stdio::null()).stderr(Stdio::null());
            if let Some(zone) = zone {
                date.env("TZ", zone);
            }
            let out = date.output().ok().filter(|o| o.status.success())?;
            crate::session::parse_tz_offset_ms(String::from_utf8_lossy(&out.stdout).trim())
        })
}

fn shift(ms: u64, by: i64) -> u64 {
    (ms as i128 + i128::from(by)).clamp(0, i128::from(u64::MAX)) as u64
}

/// The next time a schedule fires after `after_ms`. Cron fields are local wall-clock time, so the
/// expression is evaluated in a clock shifted by the UTC offset, taken at the moment it will fire:
/// a 9:00 job stays at 9:00 across a daylight saving change.
pub(crate) fn next_fire(schedule: &str, after_ms: u64) -> Result<u64, Error> {
    next_fire_in(schedule, after_ms, None)
}

fn next_fire_in(schedule: &str, after_ms: u64, zone: Option<&str>) -> Result<u64, Error> {
    let spec = ScheduleSpec::parse(schedule)?;
    if matches!(spec, ScheduleSpec::IntervalMs(_)) {
        return Ok(spec.next_fire_ms(after_ms));
    }
    let offset_at = |ms| utc_offset_at(ms, zone).or_else(crate::session::local_utc_offset_ms).unwrap_or(0);
    let first = |offset: i64| shift(spec.next_fire_ms(shift(after_ms, offset)), -offset);
    let mut offset = offset_at(after_ms);
    let mut guess = first(offset);
    let around = |ms: u64| (offset_at(ms.saturating_sub(DAY_MS)), offset_at(ms.saturating_add(DAY_MS)));
    let (mut before, mut later) = around(guess);
    if before == later && before != offset {
        offset = before;
        guess = first(offset);
        (before, later) = around(guess);
    }
    if before == later {
        return Ok(guess);
    }
    // The clocks change around this time: find when, to the minute.
    let (mut low, mut high) = (guess.saturating_sub(DAY_MS) / 60_000, guess.saturating_add(DAY_MS) / 60_000);
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        if offset_at(middle * 60_000) == before { low = middle } else { high = middle }
    }
    let every = schedule.split_whitespace().take(2).any(|field| field.starts_with('*'));
    Ok(across_change(&spec, after_ms, high * 60_000, before, later, every).unwrap_or(guess))
}

const DAY_MS: u64 = 86_400_000;

/// The first firing after `after_ms` around a clock change at `change`, as cron does it: a fixed
/// time that happens twice runs the first time only, and one that is skipped runs as the clocks
/// move. A schedule for every hour or minute follows the clock as it reads.
fn across_change(spec: &ScheduleSpec, after_ms: u64, change: u64, before: i64, later: i64, every: bool) -> Option<u64> {
    let mut wall = shift(after_ms, before.min(later)).saturating_sub(60_000);
    let mut best: Option<u64> = None;
    for _ in 0..5_000 {
        wall = spec.next_fire_ms(wall);
        if best.is_some_and(|best| shift(wall, -before.max(later)) >= best) {
            break;
        }
        let old = Some(shift(wall, -before)).filter(|at| *at < change);
        let new = Some(shift(wall, -later)).filter(|at| *at >= change);
        let instances = match (old, new) {
            (None, None) => [(!every).then_some(change), None],
            (Some(old), Some(new)) => [Some(old), every.then_some(new)],
            (old, new) => [old, new],
        };
        for at in instances.into_iter().flatten().filter(|at| *at > after_ms) {
            best = Some(best.map_or(at, |best| best.min(at)));
        }
    }
    best
}

struct Store {
    jobs: Vec<Job>,
}

impl Store {
    fn path() -> Result<PathBuf, Error> {
        Ok(dir()?.join("jobs.json"))
    }

    fn load() -> Result<Self, Error> {
        let path = Self::path()?;
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self { jobs: Vec::new() }),
            Err(error) => return Err(format!("Cannot read {}: {error}", path.display()).into()),
        };
        if text.trim().is_empty() {
            return Ok(Self { jobs: Vec::new() });
        }
        let document = json::parse(&text).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        if !(document.is_object() && (document.is_empty() || document.len() == 1 && document["jobs"].is_array())) {
            return Err(format!("{} is not a list of jobs this version of Typo can read, so it is left alone. Fix or remove it by hand.", path.display()).into());
        }
        let jobs: Vec<Job> = document["jobs"].members().filter_map(Job::from_json).collect();
        // Saving would drop what this version cannot read (a newer file format, a damaged entry),
        // so refuse to touch the file instead.
        if jobs.len() != document["jobs"].len() {
            return Err(format!("{} holds entries this version of Typo cannot read, so it is left alone. Fix or remove them by hand.", path.display()).into());
        }
        Ok(Self { jobs })
    }

    fn save(&self) -> Result<(), Error> {
        let jobs: Vec<Value> = self.jobs.iter().map(Job::to_json).collect();
        write_private(&Self::path()?, &object! { jobs: jobs }.pretty(2))
    }

    fn find(&self, key: &str) -> Result<usize, Error> {
        if let Some(index) = self.jobs.iter().position(|j| j.id == key) {
            return Ok(index);
        }
        let matches: Vec<usize> = self.jobs.iter().enumerate().filter(|(_, j)| j.name == key).map(|(i, _)| i).collect();
        match matches.as_slice() {
            [one] => Ok(*one),
            [] => Err(format!("No job `{key}`. List them with: typo cron list").into()),
            _ => Err(format!("Several jobs are named `{key}`; use an id.").into()),
        }
    }
}

/// Run `change` on the store under an exclusive lock and save the result.
fn with_store<T>(change: impl FnOnce(&mut Store) -> Result<T, Error>) -> Result<T, Error> {
    let _guard = lock(&dir()?.join(".store.lock"), true)?;
    let mut store = Store::load()?;
    let result = change(&mut store)?;
    store.save()?;
    Ok(result)
}

fn new_id() -> String {
    let mut bytes = [0u8; 4];
    let _ = getrandom::getrandom(&mut bytes);
    format!("j-{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

// ---------------------------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------------------------

/// What to run: shared by cron jobs and triggers.
pub(crate) struct RunSpec {
    /// Names the run's folder under `automation/runs/` and the overlap lock.
    pub key: String,
    pub prompt: String,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub permission_mode: String,
    pub tools: Option<String>,
    pub timeout: Duration,
    /// Extra environment for the run (for example `TYPO_TRIGGER`).
    pub env: Vec<(String, String)>,
}

pub(crate) struct RunRecord {
    pub status: String,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub log: PathBuf,
}

fn log_name(started_ms: u64) -> String {
    // Milliseconds keep two quick runs apart; names still sort by time.
    format!("{}-{:03}.log", crate::clock::file_stamp(started_ms), started_ms % 1000)
}

/// Headless runs this process is waiting on. Each has its own process group, so a Ctrl-C or a
/// stop request reaches only this process, which has to pass it on.
#[cfg(unix)]
mod interrupt {
    use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
    use std::sync::{Mutex, Once, atomic::{AtomicBool, Ordering}};
    use std::{thread, time::{Duration, Instant}};

    static RUNNING: Mutex<Vec<Pid>> = Mutex::new(Vec::new());
    pub(super) static REQUESTED: AtomicBool = AtomicBool::new(false);

    pub(super) struct Guard(Pid);

    impl Drop for Guard {
        fn drop(&mut self) {
            RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|pid| *pid != self.0);
        }
    }

    /// Stop `child`'s group if this process is interrupted while the guard lives.
    pub(super) fn guard(child: &std::process::Child) -> Guard {
        static WATCH: Once = Once::new();
        WATCH.call_once(|| {
            use signal_hook::consts::{SIGINT, SIGTERM};
            let Ok(mut signals) = signal_hook::iterator::Signals::new([SIGINT, SIGTERM]) else { return };
            thread::spawn(move || {
                if let Some(signal) = signals.forever().next() {
                    REQUESTED.store(true, Ordering::SeqCst);
                    let groups = RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                    for group in &groups {
                        let _ = kill_process_group(*group, Signal::TERM);
                    }
                    let asked = Instant::now();
                    let grace = Duration::from_secs(10);
                    while groups.iter().any(|g| test_kill_process_group(*g).is_ok()
                        && (asked.elapsed() < grace || crate::oauth_http::still_renewing(g.as_raw_nonzero().get() as u32, asked)))
                    {
                        thread::sleep(Duration::from_millis(50));
                    }
                    for group in &groups {
                        let _ = kill_process_group(*group, Signal::KILL);
                    }
                    // Long enough for the run's result to be recorded.
                    thread::sleep(Duration::from_millis(500));
                    let _ = signal_hook::low_level::emulate_default_handler(signal);
                }
            });
        });
        let pid = Pid::from_child(child);
        RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(pid);
        Guard(pid)
    }
}

/// Start `typo -p` headless with the prompt on standard input. All output goes to a log file, so it
/// survives the parent. A run of the same key that is still going makes this one a skip.
pub(crate) fn execute(spec: &RunSpec) -> Result<RunRecord, Error> {
    execute_with_start(spec, |_| {})
}

/// Like `execute`, telling `started` the log path once the run really begins, or `None` when it
/// was skipped because the previous run of the same key is still going.
pub(crate) fn execute_with_start(spec: &RunSpec, started: impl FnOnce(Option<PathBuf>)) -> Result<RunRecord, Error> {
    let runs = dir()?.join("runs").join(&spec.key);
    create_private_dir(&runs)?;
    let started_ms = crate::session::millis();
    let log_path = runs.join(log_name(started_ms));
    let Some(_running) = lock(&runs.join(".running"), false)? else {
        started(None);
        return Ok(RunRecord { status: "skipped (previous run still going)".into(), exit_code: None, duration_ms: 0, log: log_path });
    };
    started(Some(log_path.clone()));
    let mut log = private_log(&log_path)?;
    writeln!(log, "# {} · {} · {}", spec.key, crate::clock::short(started_ms), spec.cwd.display())?;
    writeln!(log, "# permission mode: {} · timeout: {}s", spec.permission_mode, spec.timeout.as_secs())?;
    writeln!(log, "# prompt: {}\n", spec.prompt.lines().next().unwrap_or(""))?;
    log.flush()?;

    let mut command = Command::new(std::env::current_exe()?);
    command.arg("-p").args(["--permission-mode", &spec.permission_mode]);
    command.arg("--session-dir").arg(dir()?.join("sessions").join(&spec.key));
    if let Some(model) = &spec.model {
        command.args(["--model", model]);
    }
    if let Some(tools) = &spec.tools {
        command.args(["--tools", tools]);
    }
    command
        .current_dir(&spec.cwd)
        // A scheduled run must not update the program under a sibling run, nor ask anyone anything.
        .env("TYPO_AUTO_UPDATE", "off")
        .env("TYPO_AUTOMATION", "1")
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let started = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("Could not start typo: {e}"))?;
    #[cfg(unix)]
    let _interrupt = interrupt::guard(&child);
    if let Some(mut stdin) = child.stdin.take() {
        let prompt = spec.prompt.clone();
        thread::spawn(move || {
            let _ = stdin.write_all(prompt.as_bytes());
        });
    }
    let (status, exit_code) = loop {
        match child.try_wait()? {
            Some(status) if status.success() => break ("ok".to_owned(), status.code()),
            Some(status) => break (format!("failed (exit {})", status.code().map_or_else(|| "signal".to_owned(), |c| c.to_string())), status.code()),
            None if started.elapsed() >= spec.timeout => {
                // Ask first: Typo reaps the tools' own process groups when it is told to stop,
                // and a hard kill would orphan them. Kill only what ignores the request.
                #[cfg(unix)]
                {
                    use rustix::process::{Pid, Signal, kill_process_group};
                    let _ = kill_process_group(Pid::from_child(&child), Signal::TERM);
                }
                #[cfg(windows)]
                {
                    crate::oauth_http::let_renew(child.id());
                    let _ = child.kill();
                }
                let asked = Instant::now();
                while child.try_wait()?.is_none()
                    && (asked.elapsed() < Duration::from_secs(10) || crate::oauth_http::still_renewing(child.id(), asked))
                {
                    thread::sleep(Duration::from_millis(100));
                }
                #[cfg(unix)]
                {
                    use rustix::process::{Pid, Signal, kill_process_group};
                    let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                break (format!("timed out after {}s", spec.timeout.as_secs()), None);
            }
            None => thread::sleep(Duration::from_millis(100)),
        }
    };
    #[cfg(unix)]
    let status = if interrupt::REQUESTED.load(std::sync::atomic::Ordering::SeqCst) { "interrupted".to_owned() } else { status };
    let duration_ms = started.elapsed().as_millis() as u64;
    writeln!(log, "\n# {status} · {:.1}s", duration_ms as f64 / 1000.0)?;
    Ok(RunRecord { status, exit_code, duration_ms, log: log_path })
}

fn spec_for(job: &Job) -> RunSpec {
    RunSpec {
        key: job.id.clone(),
        prompt: job.prompt.clone(),
        cwd: job.cwd.clone(),
        model: job.model.clone(),
        permission_mode: job.permission_mode.clone(),
        tools: job.tools.clone(),
        timeout: Duration::from_secs(job.timeout_secs),
        env: vec![("TYPO_JOB_ID".into(), job.id.clone()), ("TYPO_JOB_NAME".into(), job.name.clone())],
    }
}

fn record_result(id: &str, record: &RunRecord, at_ms: u64) -> Result<(), Error> {
    with_store(|store| {
        if let Some(job) = store.jobs.iter_mut().find(|j| j.id == id) {
            job.last = Some(Last {
                at_ms,
                status: record.status.clone(),
                exit_code: record.exit_code,
                duration_ms: record.duration_ms,
                log: record.log.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            });
        }
        Ok(())
    })
}

/// Claim every due job (advancing its schedule so a second tick does not start it again) and hand
/// each to its own detached worker, so one long job never keeps the next tick, or the other jobs,
/// waiting.
fn tick() -> Result<usize, Error> {
    let now = crate::session::millis();
    write_private(&dir()?.join("last-tick"), &now.to_string())?;
    let claimed: Vec<Job> = with_store(|store| {
        let mut due = Vec::new();
        for job in store.jobs.iter_mut().filter(|j| j.enabled && j.next_fire_ms <= now) {
            job.runs += 1;
            if job.max_runs.is_some_and(|max| job.runs >= max) {
                job.enabled = false;
            }
            // From now, not from the missed time: a job that was missed runs once, not many times.
            job.next_fire_ms = next_fire(&job.schedule, now).unwrap_or(u64::MAX);
            due.push(job.clone());
        }
        Ok(due)
    })?;
    for job in &claimed {
        let mut worker = Command::new(std::env::current_exe()?);
        worker.args(["cron", "_work", &job.id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut worker, 0);
        if let Err(error) = worker.spawn() {
            eprintln!("{}: could not start a worker: {error}", job.id);
        }
    }
    Ok(claimed.len())
}

/// The detached worker behind a tick: run one claimed job and record how it went. A run that was
/// skipped because the previous one is still going is not counted, and does not overwrite the
/// result of the run that is.
fn work(key: &str) -> Result<ExitCode, Error> {
    let job = {
        let store = Store::load()?;
        store.jobs[store.find(key)?].clone()
    };
    let started = crate::session::millis();
    // This process has nowhere to print, so a run that could not start is recorded on the job.
    let record = execute(&spec_for(&job)).unwrap_or_else(|error| RunRecord {
        status: format!("failed: {error}"),
        exit_code: None,
        duration_ms: 0,
        log: PathBuf::new(),
    });
    if record.status.starts_with("skipped") {
        with_store(|store| {
            if let Some(j) = store.jobs.iter_mut().find(|j| j.id == job.id) {
                // The claim may have paused it as its last run, which has not happened.
                if j.max_runs.is_some_and(|max| j.runs == max) {
                    j.enabled = true;
                }
                j.runs = j.runs.saturating_sub(1);
            }
            Ok(())
        })?;
    } else {
        record_result(&job.id, &record, started)?;
    }
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------------------------------------
// Presentation
// ---------------------------------------------------------------------------------------------

/// Local wall-clock time to the minute (`2026-12-02 09:00`), UTC-marked if the offset is unknown.
/// The offset is the one in force at that time, which for a later run may not be today's.
fn local_short(ms: u64) -> String {
    short_in(ms, None)
}

fn short_in(ms: u64, zone: Option<&str>) -> String {
    let offset = utc_offset_at(ms, zone);
    let (year, month, day, hour, minute, _) = crate::clock::civil(shift(ms, offset.unwrap_or(0)));
    let suffix = if offset.is_some() { "" } else { " UTC" };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}{suffix}")
}

pub(crate) fn relative(target_ms: u64, now_ms: u64) -> String {
    let (past, secs) = if target_ms >= now_ms { (false, (target_ms - now_ms) / 1000) } else { (true, (now_ms - target_ms) / 1000) };
    let text = match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
        _ => format!("{}d {}h", secs / 86_400, secs % 86_400 / 3600),
    };
    if past { format!("{text} ago") } else { format!("in {text}") }
}

pub(crate) fn last_summary(job: &Job, now_ms: u64) -> String {
    job.last.as_ref().map_or_else(|| "never run".to_owned(), |l| format!("{} {}", l.status, relative(l.at_ms, now_ms)))
}

fn job_table(jobs: &[Job]) -> String {
    let now = crate::session::millis();
    if jobs.is_empty() {
        return "No scheduled jobs. Add one with: typo cron add '0 9 * * 1-5' 'summarize yesterday’s commits'".to_owned();
    }
    jobs.iter()
        .map(|job| {
            let state = if job.enabled { relative(job.next_fire_ms, now) } else { "paused".to_owned() };
            format!("{}  {}  [{}]  next {state}  ·  {}", job.id, job.name, job.schedule, last_summary(job, now))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn parse_duration(text: &str) -> Option<u64> {
    crate::tasks_loop::parse_interval_ms(text).map(|ms| ms / 1000).filter(|seconds| *seconds > 0)
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

fn add(args: &[String]) -> Result<ExitCode, Error> {
    let mut positional = Vec::new();
    let (mut name, mut cwd, mut model, mut tools, mut max_runs) = (None, None, None, None, None);
    let mut mode = "auto".to_owned();
    let mut timeout = DEFAULT_TIMEOUT_SECS;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |flag: &str| iter.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "--name" => name = Some(value("--name")?),
            "--cwd" => cwd = Some(PathBuf::from(value("--cwd")?)),
            "--model" => model = Some(value("--model")?),
            "--tools" => tools = Some(value("--tools")?),
            "--permission-mode" => mode = value("--permission-mode")?,
            "--timeout" => {
                let raw = value("--timeout")?;
                timeout = parse_duration(&raw).ok_or_else(|| format!("Invalid --timeout `{raw}` (try 90s, 30m, 2h)"))?;
            }
            "--max-runs" => max_runs = Some(value("--max-runs")?.parse::<u64>().map_err(|_| "--max-runs needs a number")?),
            "-" => positional.push("-".to_owned()),
            flag if flag.starts_with("--") => return Err(format!("Unknown option {flag}\n\n{HELP}").into()),
            other => positional.push(other.to_owned()),
        }
    }
    let [schedule, prompt_parts @ ..] = positional.as_slice() else {
        return Err(format!("Give a schedule and a prompt\n\n{HELP}").into());
    };
    if name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err("--name is empty. Leave it out to name the job after the prompt's first words.".into());
    }
    let mut prompt = prompt_parts.join(" ");
    if prompt == "-" {
        prompt = std::io::read_to_string(std::io::stdin())?;
    }
    let (job, unlisted) = create(NewJob { schedule: schedule.clone(), prompt, name, cwd, model, permission_mode: mode, tools, timeout_secs: timeout, max_runs })?;
    if let Some(said) = unlisted {
        eprintln!("Warning: {said}");
    }
    // A warning, not a refusal: an extension may add a tool of its own.
    let unknown = unknown_tools(job.tools.as_deref().unwrap_or_default());
    if !unknown.is_empty() {
        eprintln!("Warning: --tools names no built-in tool: {}. Unless an extension adds it, the job runs without it.", unknown.join(", "));
    }
    println!("Added {} ({}). Next run {}.", job.id, job.name, relative(job.next_fire_ms, crate::session::millis()));
    if !installed() {
        println!("Nothing runs these yet: let the system start them every minute with `typo cron install`.");
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) struct NewJob {
    pub schedule: String,
    pub prompt: String,
    pub name: Option<String>,
    pub cwd: Option<PathBuf>,
    pub model: Option<String>,
    pub permission_mode: String,
    pub tools: Option<String>,
    pub timeout_secs: u64,
    pub max_runs: Option<u64>,
}

fn unknown_tools(tools: &str) -> Vec<&str> {
    tools
        .split(',')
        .map(str::trim)
        .filter(|name| {
            !(name.is_empty()
                || crate::tools::NAMES.contains(name)
                || crate::subagent::SUBAGENT_TOOL_NAMES.contains(name)
                || crate::deferred_tools::DEFERRED.contains(name)
                || crate::freepi::tools::TOOL_NAMES.contains(name)
                || [
                    "codemode", "tool_search", "todo", "git_inspect",
                    crate::deferred_tools::NAME,
                    crate::background_shells::TOOL_NAME,
                    crate::skills::SEARCH_TOOL_NAME,
                ]
                .contains(name)
                || name.starts_with("mcp__"))
        })
        .collect()
}

/// What to say about a model that the job's runs will try although the model list lacks it.
fn unlisted_model(found: &crate::model_scope::CliModel) -> Option<String> {
    // TIMP's list is known to be incomplete: `--model` says nothing there either.
    (found.fallback_template.is_some() && found.provider != crate::timp::ID).then(|| {
        format!(
            "Typo's model list for {0} does not have \"{1}\". The runs will ask {0} for it as typed. Check the name with: typo --list-models {0}",
            found.provider, found.id
        )
    })
}

/// Refuse a model the job's own runs would refuse, found the way `--model` finds it there.
/// One they only warn about, as a provider can have newer models than the list, is said here.
pub(crate) fn check_model(model: &str, cwd: &Path) -> Result<Option<String>, Error> {
    let args = crate::Args::default();
    let mut resources = crate::resources::Resources::for_session(cwd, &args)?;
    crate::extensions::Extensions::prepare_providers(&mut resources, &args)?;
    let (all, auth) = crate::catalog::enumerate(false, &resources.providers())?;
    Ok(unlisted_model(&crate::model_scope::cli_model(&all, &auth, None, model, None)?))
}

/// The new job, and what the person should know about its model.
pub(crate) fn create(new: NewJob) -> Result<(Job, Option<String>), Error> {
    let prompt = new.prompt.trim().to_owned();
    if prompt.is_empty() {
        return Err("The prompt is empty.".into());
    }
    if crate::permissions::PermissionMode::parse(&new.permission_mode).is_none() {
        return Err(format!("Invalid permission mode `{}` (unrestricted, ask, auto or read-only)", new.permission_mode).into());
    }
    let now = crate::session::millis();
    let next = next_fire(&new.schedule, now)?;
    let cwd = std::path::absolute(new.cwd.map_or_else(std::env::current_dir, Ok)?)?;
    if !cwd.is_dir() {
        return Err(format!("{} is not a directory", cwd.display()).into());
    }
    let unlisted = match &new.model {
        Some(model) => check_model(model, &cwd)?,
        None => None,
    };
    let name = match new.name.filter(|n| !n.trim().is_empty()) {
        Some(name) => {
            check_name(&name)?;
            name
        }
        None => derived_name(&prompt),
    };
    let job = Job {
        id: new_id(), name, schedule: new.schedule.trim().to_owned(), prompt, cwd, model: new.model, permission_mode: new.permission_mode,
        tools: new.tools, timeout_secs: new.timeout_secs, enabled: true, max_runs: new.max_runs.filter(|n| *n > 0), runs: 0, created_ms: now, next_fire_ms: next, last: None,
    };
    with_store(|store| {
        // `show`, `rm` and the rest accept a name, which must then pick out one job.
        if let Some(existing) = store.jobs.iter().find(|j| j.name == job.name) {
            return Err(format!("A job named `{}` already exists ({}). Choose another name with --name.", job.name, existing.id).into());
        }
        store.jobs.push(job.clone());
        Ok(())
    })?;
    Ok((job, unlisted))
}

/// `rm all` removes every job, and names are printed to the terminal.
fn check_name(name: &str) -> Result<(), Error> {
    if name.trim().eq_ignore_ascii_case("all") {
        return Err("`all` means every job, so it cannot be a job's name. Choose another name.".into());
    }
    if name.chars().any(char::is_control) {
        return Err("A job name cannot contain control characters.".into());
    }
    Ok(())
}

/// A name from the prompt's first words that `check_name` accepts.
fn derived_name(prompt: &str) -> String {
    let words = prompt.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
    let name: String = words.chars().filter(|c| !c.is_control()).collect();
    match name.trim() {
        "" => "job".into(),
        name if name.eq_ignore_ascii_case("all") => format!("{name} job"),
        name => name.into(),
    }
}

fn show_text(key: &str) -> Result<String, Error> {
    let store = Store::load()?;
    let job = &store.jobs[store.find(key)?];
    let now = crate::session::millis();
    let next = if job.enabled { format!("{} ({})", local_short(job.next_fire_ms), relative(job.next_fire_ms, now)) } else { "paused".into() };
    // The model can write a job, so none of it reaches the terminal as control codes.
    Ok(crate::interactive::strip_controls_keep_tabs(&format!(
        "{}  {}\n  schedule   {}{}\n  next run   {next}\n  directory  {}\n  model      {}\n  mode       {}\n  timeout    {}s\n  runs       {}{}\n  last       {}\n  prompt     {}",
        job.id, job.name, job.schedule, if job.enabled { "" } else { "  (paused)" }, job.cwd.display(),
        job.model.as_deref().unwrap_or("default"), job.permission_mode, job.timeout_secs, job.runs,
        job.max_runs.map_or_else(String::new, |m| format!(" of {m}")), last_summary(job, now), job.prompt
    )))
}

fn run_now(key: &str) -> Result<ExitCode, Error> {
    let job = {
        let store = Store::load()?;
        store.jobs[store.find(key)?].clone()
    };
    println!("Running {} ({})…", job.id, job.name);
    let started = crate::session::millis();
    // This process has nowhere to print, so a run that could not start is recorded on the job.
    let record = execute(&spec_for(&job)).unwrap_or_else(|error| RunRecord {
        status: format!("failed: {error}"),
        exit_code: None,
        duration_ms: 0,
        log: PathBuf::new(),
    });
    if record.status.starts_with("skipped") {
        println!("{}", record.status);
        return Ok(ExitCode::FAILURE);
    }
    record_result(&job.id, &record, started)?;
    with_store(|store| {
        if let Some(j) = store.jobs.iter_mut().find(|j| j.id == job.id) {
            j.runs += 1;
            if j.max_runs.is_some_and(|max| j.runs >= max) {
                j.enabled = false;
            }
        }
        Ok(())
    })?;
    if let Ok(text) = read_log(&record.log) {
        print!("{text}");
    }
    println!("\n{} · {:.1}s · {}", record.status, record.duration_ms as f64 / 1000.0, record.log.display());
    Ok(if record.status == "ok" { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Every scheduled job, for the panel.
pub(crate) fn jobs() -> Result<Vec<Job>, Error> {
    Ok(Store::load()?.jobs)
}

pub(crate) fn set_enabled(key: &str, enabled: bool) -> Result<String, Error> {
    let now = crate::session::millis();
    let name = with_store(|store| {
        let index = store.find(key)?;
        let job = &mut store.jobs[index];
        if enabled && let Some(max) = job.max_runs.filter(|max| job.runs >= *max) {
            return Err(format!(
                "{} has used all {max} of its runs. Remove it and add it again, or ask the agent to raise its max_runs.",
                job.name
            )
            .into());
        }
        job.enabled = enabled;
        if enabled {
            job.next_fire_ms = next_fire(&job.schedule, now)?;
        }
        Ok(job.name.clone())
    })?;
    Ok(said_of(if enabled { "Resumed" } else { "Paused" }, &name))
}

/// What was done, naming the job or prompt, with one period at the end.
pub(crate) fn said_of(done: &str, name: &str) -> String {
    format!("{done} {}.", name.trim_end_matches('.'))
}

pub(crate) fn remove(key: &str) -> Result<String, Error> {
    let (removed, name) = with_store(|store| {
        if key.eq_ignore_ascii_case("all") {
            let count = store.jobs.len();
            store.jobs.clear();
            return Ok((count, None));
        }
        let index = store.find(key)?;
        Ok((1, Some(store.jobs.remove(index).name)))
    })?;
    Ok(match name {
        Some(name) => said_of("Removed 1 job:", &name),
        None => format!("Removed {removed} job{}.", if removed == 1 { "" } else { "s" }),
    })
}

/// The `scheduled_job` update: every field given replaces the job's. `cwd` is relative to the
/// session's folder, and a permission mode is capped like a new job's.
fn update(key: &str, arguments: &Value, cwd: &Path, session_mode: &str) -> Result<String, Error> {
    let now = crate::session::millis();
    let text = |field: &str| arguments[field].as_str().map(str::trim);
    let mut unlisted = None;
    // Before the store is locked: loading providers can take a moment.
    if let Some(model) = text("model").filter(|model| !model.is_empty()) {
        let folder = match text("cwd") {
            Some(folder) => std::path::absolute(cwd.join(folder))?,
            None => {
                let store = Store::load()?;
                store.jobs[store.find(key)?].cwd.clone()
            }
        };
        unlisted = check_model(model, &folder)?;
    }
    with_store(|store| {
        let index = store.find(key)?;
        if let Some(name) = text("name") {
            if name.is_empty() {
                return Err("The name is empty.".into());
            }
            check_name(name)?;
            if store.jobs.iter().enumerate().any(|(other, job)| other != index && job.name == name) {
                return Err(format!("A job named `{name}` already exists.").into());
            }
        }
        let job = &mut store.jobs[index];
        if let Some(name) = text("name") {
            job.name = name.to_owned();
        }
        if let Some(schedule) = text("schedule") {
            job.next_fire_ms = next_fire(schedule, now)?;
            job.schedule = schedule.to_owned();
        }
        if let Some(prompt) = text("prompt") {
            if prompt.is_empty() {
                return Err("The prompt is empty.".into());
            }
            job.prompt = prompt.to_owned();
        }
        if let Some(folder) = text("cwd") {
            let folder = std::path::absolute(cwd.join(folder))?;
            if !folder.is_dir() {
                return Err(format!("{} is not a directory", folder.display()).into());
            }
            job.cwd = folder;
        }
        if let Some(model) = text("model") {
            job.model = (!model.is_empty()).then(|| model.to_owned());
        }
        if let Some(tools) = text("tools") {
            job.tools = (!tools.is_empty()).then(|| tools.to_owned());
        }
        if let Some(mode) = text("permission_mode") {
            if crate::permissions::PermissionMode::parse(mode).is_none() {
                return Err(format!("Invalid permission mode `{mode}` (unrestricted, ask, auto or read-only)").into());
            }
            job.permission_mode = capped_mode(Some(mode), session_mode);
        }
        if let Some(raw) = text("timeout") {
            job.timeout_secs = parse_duration(raw).ok_or_else(|| format!("Invalid timeout `{raw}` (try 90s, 30m, 2h)"))?;
        }
        if let Some(max) = arguments["max_runs"].as_u64() {
            job.max_runs = (max > 0).then_some(max);
        }
        let more = unlisted.map(|said| format!(" {said}")).unwrap_or_default();
        Ok(format!("Updated {} ({}), permission mode {}.{more}", job.id, job.name, job.permission_mode))
    })
}

/// The newest `last` run logs of a job, as text (each at most the last 200 lines).
/// A job's run logs, oldest first.
fn job_logs(job: &Job) -> Result<Vec<PathBuf>, Error> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir()?.join("runs").join(&job.id))
        .map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "log")).collect())
        .unwrap_or_default();
    files.sort();
    Ok(files)
}

/// A log holds the run's raw output, which need not be UTF-8.
fn read_log(path: &Path) -> std::io::Result<String> {
    Ok(String::from_utf8_lossy(&fs::read(path)?).into_owned())
}

pub(crate) fn latest_logs(key: &str, last: usize) -> Result<String, Error> {
    let store = Store::load()?;
    let job = &store.jobs[store.find(key)?];
    let files = job_logs(job)?;
    if files.is_empty() {
        return Ok(format!("{} has not run yet.", job.id));
    }
    let mut out = Vec::new();
    for file in files.iter().rev().take(last.max(1)).rev() {
        let text = read_log(file)?;
        let lines: Vec<&str> = text.lines().collect();
        let skipped = lines.len().saturating_sub(200);
        out.push(if skipped > 0 { format!("… {skipped} earlier lines omitted\n{}", lines[skipped..].join("\n")) } else { text });
    }
    Ok(out.join("\n\n"))
}

/// The job, `--list` and `--last N` of `typo cron logs`. A job's name may be a number.
fn log_arguments(args: &[String]) -> Result<(&String, bool, usize), Error> {
    let (mut key, mut list, mut last) = (None, false, 1);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list" => list = true,
            "--last" => last = args.next().and_then(|n| n.parse().ok()).unwrap_or(1),
            _ if !arg.starts_with("--") => key = key.or(Some(arg)),
            _ => {}
        }
    }
    Ok((key.ok_or("Give a job")?, list, last))
}

fn logs(args: &[String]) -> Result<ExitCode, Error> {
    let (key, list, last) = log_arguments(args)?;
    let store = Store::load()?;
    let job = &store.jobs[store.find(key)?];
    let files = job_logs(job)?;
    if files.is_empty() {
        println!("{} has not run yet.", job.id);
        return Ok(ExitCode::SUCCESS);
    }
    if list {
        for file in &files {
            let status = read_log(file).ok().and_then(|t| t.lines().rev().find(|l| l.starts_with("# ")).map(str::to_owned)).unwrap_or_default();
            println!("{}  {}", file.file_name().unwrap_or_default().to_string_lossy(), status.trim_start_matches("# "));
        }
        return Ok(ExitCode::SUCCESS);
    }
    for file in files.iter().rev().take(last).rev() {
        print!("{}", read_log(file)?);
        println!();
    }
    Ok(ExitCode::SUCCESS)
}

fn next(args: &[String]) -> Result<ExitCode, Error> {
    let count = args.first().and_then(|n| n.parse::<usize>().ok()).unwrap_or(10);
    if count > 1000 {
        return Err("typo cron next shows at most 1000 runs. Use a smaller number.".into());
    }
    let now = crate::session::millis();
    let store = Store::load()?;
    let mut upcoming: Vec<(u64, &Job)> = Vec::new();
    for job in store.jobs.iter().filter(|j| j.enabled) {
        let mut at = job.next_fire_ms;
        for _ in 0..count {
            upcoming.push((at, job));
            match next_fire(&job.schedule, at) {
                Ok(following) if following > at => at = following,
                _ => break,
            }
        }
    }
    upcoming.sort_by_key(|(at, _)| *at);
    if upcoming.is_empty() {
        println!("Nothing is scheduled.");
    }
    for (at, job) in upcoming.into_iter().take(count) {
        println!("{}  ({})  {}  {}", local_short(at), relative(at, now), job.id, job.name);
    }
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------------------------------------
// The agent's tool
// ---------------------------------------------------------------------------------------------

fn mode_rank(mode: &str) -> u8 {
    match mode {
        "unrestricted" => 3,
        "auto" => 2,
        "ask" => 1,
        _ => 0,
    }
}

/// A scheduled run has no one to ask, so the agent that schedules it may not hand it more freedom
/// than it has itself. Without a request the job is read-only.
pub(crate) fn capped_mode(requested: Option<&str>, session: &str) -> String {
    let wanted = requested.unwrap_or("read-only");
    if mode_rank(wanted) <= mode_rank(session) { wanted } else { session }.to_owned()
}

/// A session may only change or start a job that runs with no more freedom than the session has:
/// otherwise rewriting a privileged job's prompt, then running it, would be a way up.
fn within_session(key: &str, session_mode: &str) -> Result<(), Error> {
    let store = Store::load()?;
    let job = &store.jobs[store.find(key)?];
    if mode_rank(&job.permission_mode) > mode_rank(session_mode) {
        return Err(format!(
            "{} runs in `{}` mode, which is more than this session's `{session_mode}`. Ask the user to change or start it with `typo cron`.",
            job.id, job.permission_mode
        )
        .into());
    }
    Ok(())
}

pub(crate) fn tool_definition() -> Value {
    object! {
        "type": "function",
        function: {
            name: "scheduled_job",
            description: "Durable scheduled jobs: headless runs that fire on a schedule even when no session is open (needs `typo cron install` once). Prefer cron_create for a loop that only lives while this session is open. A job has no one to approve anything, so its permission_mode is capped at yours and defaults to read-only.",
            parameters: {
                "type": "object",
                properties: {
                    action: { "type": "string", "enum": ["list", "create", "show", "update", "pause", "resume", "delete", "run", "logs"] },
                    job: { "type": "string", description: "Job id or name." },
                    schedule: { "type": "string", description: "`30s`, `5m`, `2h`, or 5-field cron in local time." },
                    prompt: { "type": "string", description: "What each run does. Runs start with no memory of this chat: be self-contained." },
                    name: { "type": "string" },
                    cwd: { "type": "string", description: "Default: this session's." },
                    model: { "type": "string", description: "provider/model." },
                    permission_mode: { "type": "string", "enum": ["read-only", "ask", "auto", "unrestricted"] },
                    tools: { "type": "string", description: "Comma-separated built-in tools." },
                    timeout: { "type": "string", description: "`90s`, `30m` (default 30m)." },
                    max_runs: { "type": "integer" },
                    lines: { "type": "integer", description: "logs: how many recent runs (default 1)." }
                },
                required: ["action"]
            }
        }
    }
}

/// Run one `scheduled_job` action for a session working in `cwd` with permission mode `session_mode`.
pub(crate) fn tool(arguments: &Value, cwd: &Path, session_mode: &str) -> Result<String, Error> {
    let action = arguments["action"].as_str().ok_or("scheduled_job needs an `action`")?;
    let job = || arguments["job"].as_str().ok_or_else(|| Error::from(format!("`{action}` needs a `job` (id or name)")));
    let timeout = |key: &str| -> Result<Option<u64>, Error> {
        arguments[key].as_str().map(|raw| parse_duration(raw).ok_or_else(|| Error::from(format!("Invalid {key} `{raw}` (try 90s, 30m, 2h)")))).transpose()
    };
    match action {
        "list" => Ok(job_table(&Store::load()?.jobs)),
        "create" => {
            let mode = capped_mode(arguments["permission_mode"].as_str(), session_mode);
            let (created, unlisted) = create(NewJob {
                schedule: arguments["schedule"].as_str().ok_or("`create` needs a `schedule`")?.to_owned(),
                prompt: arguments["prompt"].as_str().ok_or("`create` needs a `prompt`")?.to_owned(),
                name: arguments["name"].as_str().map(str::to_owned),
                cwd: Some(arguments["cwd"].as_str().map_or_else(|| cwd.to_path_buf(), |folder| cwd.join(folder.trim()))),
                model: arguments["model"].as_str().map(str::to_owned),
                permission_mode: mode.clone(),
                tools: arguments["tools"].as_str().map(str::to_owned),
                timeout_secs: timeout("timeout")?.unwrap_or(DEFAULT_TIMEOUT_SECS),
                max_runs: arguments["max_runs"].as_u64().filter(|n| *n > 0),
            })?;
            let mut text = format!("Created {} ({}), permission mode {mode}. Next run {}.", created.id, created.name, relative(created.next_fire_ms, crate::session::millis()));
            if arguments["permission_mode"].as_str().is_some_and(|wanted| wanted != mode) {
                text.push_str(&format!(" The requested mode was lowered to {mode}, this session's limit."));
            }
            if let Some(said) = unlisted {
                text.push_str(&format!(" {said}"));
            }
            if !installed() {
                text.push_str(" Nothing runs scheduled jobs yet: ask the user to run `typo cron install` once.");
            }
            Ok(text)
        }
        "show" => show_text(job()?),
        "update" => {
            within_session(job()?, session_mode)?;
            update(job()?, arguments, cwd, session_mode)
        }
        "pause" => set_enabled(job()?, false),
        "resume" => {
            within_session(job()?, session_mode)?;
            set_enabled(job()?, true)
        }
        "delete" => remove(job()?),
        "logs" => latest_logs(job()?, arguments["lines"].as_usize().unwrap_or(1)),
        "run" => {
            within_session(job()?, session_mode)?;
            let store = Store::load()?;
            let found = &store.jobs[store.find(job()?)?];
            let mut child = Command::new(std::env::current_exe()?)
                .args(["cron", "run", &found.id])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Could not start the run: {e}"))?;
            // Reap it when it ends, so it does not linger as a zombie for the rest of the session.
            thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(format!("Started {} ({}) in the background. Read its output with action `logs`.", found.id, found.name))
        }
        other => Err(format!("Unknown action `{other}`").into()),
    }
}

// ---------------------------------------------------------------------------------------------
// Operating-system scheduler
// ---------------------------------------------------------------------------------------------

const ENVIRONMENT_NOTE: &str = "Scheduled runs do not see your shell's environment variables. Keep API keys where Typo finds them without it: /login (auth.json), or `typo secret set NAME` for a `$NAME` in models.json.";
const LAUNCHD_LABEL: &str = "com.typo.cron";
#[cfg(all(unix, not(target_os = "macos")))]
const CRON_MARK: &str = "# typo-cron";

/// The program to schedule: the `typo` on PATH when there is one (it survives updates, as a
/// managed install's shim does), otherwise this executable.
pub(crate) fn scheduled_program() -> Result<PathBuf, Error> {
    let name = if cfg!(windows) { "typo.exe" } else { "typo" };
    if let Some(found) = std::env::var_os("PATH")
        .and_then(|path| std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file()))
    {
        return Ok(std::path::absolute(found)?);
    }
    Ok(std::env::current_exe()?)
}

#[cfg(target_os = "macos")]
fn plist_path() -> Result<PathBuf, Error> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LAUNCHD_LABEL}.plist")))
}

pub(crate) fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "macos")]
fn plist(program: &Path) -> Result<String, Error> {
    let log = tick_log()?;
    let mut environment = format!("<key>PATH</key><string>{}</string>", xml(&std::env::var("PATH").unwrap_or_default()));
    for name in ["TYPO_AGENT_DIR", "PI_CODING_AGENT_DIR", "HOME"] {
        if let Ok(value) = std::env::var(name) {
            environment.push_str(&format!("<key>{name}</key><string>{}</string>", xml(&value)));
        }
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>{LAUNCHD_LABEL}</string>\n<key>ProgramArguments</key><array><string>{}</string><string>cron</string><string>tick</string></array>\n<key>StartInterval</key><integer>60</integer>\n<key>RunAtLoad</key><true/>\n<key>StandardOutPath</key><string>{}</string>\n<key>StandardErrorPath</key><string>{}</string>\n<key>EnvironmentVariables</key><dict>{environment}</dict>\n</dict></plist>\n",
        xml(&program.to_string_lossy()),
        xml(&log.to_string_lossy()),
        xml(&log.to_string_lossy()),
    ))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn crontab_line(program: &Path) -> Result<String, Error> {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    let mut env = format!("PATH={}", quote(&std::env::var("PATH").unwrap_or_default()));
    for name in ["TYPO_AGENT_DIR", "PI_CODING_AGENT_DIR"] {
        if let Ok(value) = std::env::var(name) {
            env.push_str(&format!(" {name}={}", quote(&value)));
        }
    }
    let log = tick_log()?;
    // `%` means a newline to cron, even inside quotes.
    let line = format!("* * * * * {env} {} cron tick >> {} 2>&1 {CRON_MARK}", quote(&scheduled_program()?.to_string_lossy()), quote(&log.to_string_lossy()));
    Ok(line.replace('%', "\\%"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn crontab(args: &[&str], input: Option<&str>) -> Result<(bool, String, String), Error> {
    let mut child = Command::new("crontab").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("crontab is not available: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        if let Some(text) = input {
            stdin.write_all(text.as_bytes())?;
        }
    }
    let output = child.wait_with_output()?;
    Ok((output.status.success(), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned()))
}

/// The user's crontab, or empty when they have none. Any other failure is an error: writing a new
/// table over one we could not read would erase the user's own entries.
#[cfg(all(unix, not(target_os = "macos")))]
fn current_crontab() -> Result<String, Error> {
    let (ok, text, error) = crontab(&["-l"], None)?;
    if ok {
        Ok(text)
    } else if error.to_ascii_lowercase().contains("no crontab") {
        Ok(String::new())
    } else {
        Err(format!("Could not read your crontab, so it was left alone: {}", error.trim()).into())
    }
}

pub(crate) fn installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        return plist_path().is_ok_and(|p| p.is_file());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        return crontab(&["-l"], None).is_ok_and(|(ok, text, _)| ok && text.contains(CRON_MARK));
    }
    #[allow(unreachable_code)]
    false
}

fn install() -> Result<ExitCode, Error> {
    let program = scheduled_program()?;
    #[cfg(target_os = "macos")]
    {
        let path = plist_path()?;
        fs::create_dir_all(path.parent().ok_or("No LaunchAgents folder")?)?;
        fs::write(&path, plist(&program)?)?;
        let uid = rustix::process::getuid().as_raw();
        let target = format!("gui/{uid}");
        let _ = Command::new("launchctl").args(["bootout", &format!("{target}/{LAUNCHD_LABEL}")]).stderr(Stdio::null()).status();
        let status = Command::new("launchctl").args(["bootstrap", &target]).arg(&path).status().map_err(|e| format!("launchctl failed: {e}"))?;
        if !status.success() {
            return Err(format!("launchctl could not load the job. The file is at {}", path.display()).into());
        }
        println!("Installed. launchd runs `{} cron tick` every minute.\nRemove it with: typo cron uninstall\n{ENVIRONMENT_NOTE}", program.display());
        return Ok(ExitCode::SUCCESS);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let current = current_crontab()?;
        let mut lines: Vec<&str> = current.lines().filter(|l| !l.contains(CRON_MARK)).collect();
        let line = crontab_line(&program)?;
        lines.push(&line);
        let (ok, _, _) = crontab(&["-"], Some(&format!("{}\n", lines.join("\n"))))?;
        if !ok {
            return Err("crontab rejected the new table".into());
        }
        println!("Installed. cron runs `{} cron tick` every minute.\nRemove it with: typo cron uninstall\n{ENVIRONMENT_NOTE}", program.display());
        return Ok(ExitCode::SUCCESS);
    }
    #[allow(unreachable_code)]
    Err("`typo cron install` supports macOS and Linux. On Windows, run `typo cron tick` from Task Scheduler every minute.".into())
}

fn uninstall() -> Result<ExitCode, Error> {
    #[cfg(target_os = "macos")]
    {
        let path = plist_path()?;
        let uid = rustix::process::getuid().as_raw();
        let _ = Command::new("launchctl").args(["bootout", &format!("gui/{uid}/{LAUNCHD_LABEL}")]).stderr(Stdio::null()).status();
        let existed = fs::remove_file(&path).is_ok();
        println!("{}", if existed { "Uninstalled." } else { "It was not installed." });
        return Ok(ExitCode::SUCCESS);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let current = current_crontab()?;
        let kept: Vec<&str> = current.lines().filter(|l| !l.contains(CRON_MARK)).collect();
        let existed = kept.len() != current.lines().count();
        let (ok, _, _) = crontab(&["-"], Some(&if kept.is_empty() { String::new() } else { format!("{}\n", kept.join("\n")) }))?;
        if !ok {
            return Err("crontab rejected the new table".into());
        }
        println!("{}", if existed { "Uninstalled." } else { "It was not installed." });
        return Ok(ExitCode::SUCCESS);
    }
    #[allow(unreachable_code)]
    Err("Nothing to uninstall on this platform.".into())
}

fn status() -> Result<ExitCode, Error> {
    let now = crate::session::millis();
    let tick = fs::read_to_string(dir()?.join("last-tick")).ok().and_then(|t| t.trim().parse::<u64>().ok());
    let store = Store::load()?;
    println!("scheduler   {}", if installed() { "installed (the system runs `typo cron tick` every minute)" } else { "not installed: run `typo cron install`" });
    println!("last tick   {}", tick.map_or_else(|| "never".to_owned(), |t| relative(t, now)));
    println!("jobs        {} ({} active)", store.jobs.len(), store.jobs.iter().filter(|j| j.enabled).count());
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let Some((command, rest)) = args.split_first() else {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    };
    let key = || rest.first().map(String::as_str).ok_or_else(|| Error::from(format!("Give a job\n\n{HELP}")));
    // Asking for help, or a stray argument, must not run, remove or install anything.
    if crate::asks_help(rest) {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    match command.as_str() {
        "tick" | "install" | "uninstall" | "status" => crate::takes_at_most(rest, 0, &format!("typo cron {command}"))?,
        "show" | "run" | "pause" | "disable" | "resume" | "enable" | "rm" | "remove" | "delete" => {
            crate::takes_at_most(rest, 1, &format!("typo cron {command}"))?
        }
        _ => {}
    }
    match command.as_str() {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(ExitCode::SUCCESS)
        }
        "add" | "create" => add(rest),
        "list" | "ls" => {
            let store = Store::load()?;
            if rest.iter().any(|a| a == "--json") {
                println!("{}", Value::Array(store.jobs.iter().map(Job::to_json).collect()).dump());
            } else {
                println!("{}", job_table(&store.jobs));
            }
            Ok(ExitCode::SUCCESS)
        }
        "show" => {
            println!("{}", show_text(key()?)?);
            Ok(ExitCode::SUCCESS)
        }
        "run" => run_now(key()?),
        "pause" | "disable" => {
            println!("{}", set_enabled(key()?, false)?);
            Ok(ExitCode::SUCCESS)
        }
        "resume" | "enable" => {
            println!("{}", set_enabled(key()?, true)?);
            Ok(ExitCode::SUCCESS)
        }
        "rm" | "remove" | "delete" => {
            println!("{}", remove(key()?)?);
            Ok(ExitCode::SUCCESS)
        }
        "logs" | "log" => logs(rest),
        "next" => next(rest),
        "_work" => work(key()?),
        "tick" => {
            let started = tick()?;
            if started > 0 {
                println!("started {started} job{}", if started == 1 { "" } else { "s" });
            }
            Ok(ExitCode::SUCCESS)
        }
        "install" => install(),
        "uninstall" => uninstall(),
        "status" => status(),
        other => Err(format!("Unknown cron command `{other}`\n\n{HELP}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The agent directory comes from the environment, so these tests run again in a child process
    /// that gets a private one. `true` in the child, which then does the work.
    #[cfg(unix)]
    fn in_own_agent_dir(test: &str) -> bool {
        const CHILD: &str = "TYPO_TEST_AUTOMATION_OWN_DIR";
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let dir = std::env::temp_dir().join(format!("typo-automation-{test}-{}", std::process::id()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("automation::tests::{test}")])
            .env(CHILD, "1")
            .env("TYPO_AGENT_DIR", &dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}");
        let _ = fs::remove_dir_all(&dir);
        false
    }

    #[cfg(unix)]
    #[test]
    fn a_job_that_used_up_its_runs_is_not_resumed() {
        if !in_own_agent_dir("a_job_that_used_up_its_runs_is_not_resumed") {
            return;
        }
        let cwd = std::env::current_dir().unwrap();
        tool(&object! { action: "create", schedule: "1h", prompt: "p", name: "once", max_runs: 1 }, &cwd, "auto").unwrap();
        with_store(|store| {
            (store.jobs[0].runs, store.jobs[0].enabled) = (1, false);
            Ok(())
        })
        .unwrap();
        assert!(set_enabled("once", true).unwrap_err().to_string().contains("max_runs"));
        assert!(!jobs().unwrap()[0].enabled);
    }

    #[test]
    fn a_job_named_by_a_number_can_have_its_logs_shown() {
        for (args, expected) in [(vec!["2024"], ("2024", false, 1)), (vec!["--last", "3", "2024"], ("2024", false, 3)), (vec!["2024", "--list"], ("2024", true, 1))] {
            let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
            let (key, list, last) = log_arguments(&args).unwrap();
            assert_eq!((key.as_str(), list, last), expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_shown_job_holds_no_control_codes() {
        if !in_own_agent_dir("a_shown_job_holds_no_control_codes") {
            return;
        }
        let cwd = std::env::current_dir().unwrap();
        tool(&object! { action: "create", schedule: "1h", prompt: "x \u{1b}]0;T\u{7}\u{1b}[2J\n\ty", name: "e" }, &cwd, "auto").unwrap();
        let shown = show_text("e").unwrap();
        assert!(!shown.contains('\u{1b}') && !shown.contains('\u{7}') && shown.contains("\n\ty"), "{shown:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_log_with_a_byte_that_is_not_utf8_is_still_shown() {
        if !in_own_agent_dir("a_log_with_a_byte_that_is_not_utf8_is_still_shown") {
            return;
        }
        let cwd = std::env::current_dir().unwrap();
        tool(&object! { action: "create", schedule: "1h", prompt: "p", name: "u" }, &cwd, "auto").unwrap();
        let runs = dir().unwrap().join("runs").join(&jobs().unwrap()[0].id);
        fs::create_dir_all(&runs).unwrap();
        fs::write(runs.join("1.log"), b"hi \xff\n# ok\n").unwrap();
        assert!(latest_logs("u", 1).unwrap().contains("# ok"));
    }

    #[cfg(unix)]
    #[test]
    fn a_new_jobs_relative_folder_is_under_the_sessions() {
        if !in_own_agent_dir("a_new_jobs_relative_folder_is_under_the_sessions") {
            return;
        }
        let session = dir().unwrap().join("session");
        fs::create_dir_all(session.join("only-here")).unwrap();
        tool(&object! { action: "create", schedule: "1h", prompt: "p", cwd: "only-here" }, &session, "auto").unwrap();
        assert_eq!(jobs().unwrap()[0].cwd, session.join("only-here"));
    }

    #[test]
    fn only_tools_that_do_not_exist_are_warned_about() {
        assert_eq!(unknown_tools("read, bash,nosuchtool,mcp__a__b"), ["nosuchtool"]);
    }

    #[test]
    fn a_model_the_list_lacks_is_said_and_one_nobody_offers_refused() {
        let models = [object! { provider: "acme", id: "one", name: "One" }];
        let find = |model| crate::model_scope::cli_model(&models, &Default::default(), None, model, None);
        assert_eq!(unlisted_model(&find("acme/one").unwrap()), None);
        let said = unlisted_model(&find("acme/newer").unwrap()).unwrap();
        assert!(said.contains("\"newer\"") && said.contains("typo --list-models acme"), "{said}");
        assert!(find("nobody/newer").is_err());
    }

    #[test]
    fn jobs_survive_a_round_trip_through_json() {
        let job = Job {
            id: "j-1".into(), name: "n".into(), schedule: "5m".into(), prompt: "p".into(), cwd: "/tmp".into(),
            model: Some("a/b".into()), permission_mode: "auto".into(), tools: Some("read".into()), timeout_secs: 60,
            enabled: false, max_runs: Some(3), runs: 1, created_ms: 5, next_fire_ms: 9,
            last: Some(Last { at_ms: 7, status: "ok".into(), exit_code: Some(0), duration_ms: 12, log: "x.log".into() }),
        };
        assert_eq!(Job::from_json(&job.to_json()), Some(job));
        assert!(Job::from_json(&json::parse("{}").unwrap()).is_none());
    }

    #[test]
    fn intervals_and_local_cron_expressions_give_a_future_time() {
        let now = 1_796_000_000_000;
        assert_eq!(next_fire("5m", now).unwrap(), now + 300_000);
        let daily = next_fire("0 9 * * *", now).unwrap();
        assert!(daily > now && daily - now <= 86_400_000 + 60_000);
        assert!(next_fire("not a schedule", now).is_err());
        assert!(next_fire("1s", now).is_err(), "the scheduler ticks once a minute; sub-5s is rejected upstream");
    }

    #[test]
    fn a_scheduled_job_never_has_more_freedom_than_the_session_that_made_it() {
        assert_eq!(capped_mode(None, "unrestricted"), "read-only");
        assert_eq!(capped_mode(Some("auto"), "unrestricted"), "auto");
        assert_eq!(capped_mode(Some("unrestricted"), "auto"), "auto");
        assert_eq!(capped_mode(Some("unrestricted"), "ask"), "ask");
        assert_eq!(capped_mode(Some("auto"), "read-only"), "read-only");
        assert_eq!(capped_mode(Some("read-only"), "unrestricted"), "read-only");
    }

    #[test]
    fn a_session_cannot_touch_a_job_that_runs_with_more_freedom_than_itself() {
        let dir = std::env::temp_dir().join(format!("typo-within-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("automation")).unwrap();
        // The store location comes from the agent directory, so check the rule on a stored shape directly.
        let rank_ok = |job: &str, session: &str| mode_rank(job) <= mode_rank(session);
        assert!(rank_ok("read-only", "auto") && rank_ok("auto", "auto") && rank_ok("auto", "unrestricted"));
        assert!(!rank_ok("unrestricted", "auto") && !rank_ok("auto", "ask") && !rank_ok("auto", "read-only"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_nine_oclock_job_stays_at_nine_across_a_daylight_saving_change() {
        // Saturday 2027-03-13 10:00 in New York (EST). Clocks go forward the next morning, so
        // Sunday's 9:00 is EDT: 13:00 UTC, not the 14:00 UTC that today's offset would give.
        let after = 1_804_950_000_000;
        assert_eq!(next_fire_in("0 9 * * *", after, Some("America/New_York")).unwrap(), 1_805_029_200_000);
        // A zone without daylight saving is unaffected: 9:00 in Tokyo is 00:00 UTC.
        assert_eq!(next_fire_in("0 9 * * *", after, Some("Asia/Tokyo")).unwrap(), 1_804_982_400_000);
    }

    #[cfg(unix)]
    #[test]
    fn clock_changes_neither_repeat_nor_advance_a_fixed_time() {
        let next = |schedule: &str, after| next_fire_in(schedule, after, Some("America/New_York")).unwrap();
        // 2027-11-07: 01:00-02:00 happens twice. A 1:30 job runs in the first only.
        assert_eq!(next("30 1 * * *", 1_825_563_600_000), 1_825_565_400_000);
        assert_eq!(next("30 1 * * *", 1_825_565_400_000), 1_825_655_400_000);
        // A job that runs every hour or every few minutes keeps running through both.
        assert_eq!(next("30 * * * *", 1_825_565_400_000), 1_825_569_000_000);
        assert_eq!(next("*/5 * * * *", 1_825_566_900_000), 1_825_567_200_000);
        // 2027-03-14: 02:00-03:00 does not happen. A 2:30 job runs as the clocks go forward.
        assert_eq!(next("30 2 * * *", 1_805_000_400_000), 1_805_007_600_000);
        assert_eq!(next("30 2 * * *", 1_805_007_600_000), 1_805_092_200_000);
    }

    #[cfg(unix)]
    #[test]
    fn a_later_run_is_printed_with_the_offset_in_force_then() {
        // 9:00 in New York, once in winter and once in summer: whatever today's offset is.
        assert_eq!(short_in(1_805_029_200_000, Some("America/New_York")), "2027-03-14 09:00");
        assert_eq!(short_in(1_804_946_400_000, Some("America/New_York")), "2027-03-13 09:00");
    }

    #[cfg(unix)]
    #[test]
    fn the_tool_update_changes_every_field_it_is_given() {
        const CHILD: &str = "TYPO_TEST_AUTOMATION_UPDATE_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let cwd = dir().unwrap();
            let other = cwd.join("other");
            fs::create_dir_all(&other).unwrap();
            tool(&object! { action: "create", schedule: "1h", prompt: "p", name: "a", permission_mode: "auto" }, &cwd, "auto").unwrap();
            tool(&object! { action: "create", schedule: "1h", prompt: "p", name: "taken" }, &cwd, "auto").unwrap();
            assert!(tool(&object! { action: "update", job: "a", name: "taken" }, &cwd, "auto").is_err());
            tool(&object! { action: "update", job: "a", name: "b", model: "openai/gpt-x", tools: "read", permission_mode: "read-only", cwd: "other" }, &cwd, "auto").unwrap();
            let job = &jobs().unwrap()[0];
            assert_eq!((job.name.as_str(), job.model.as_deref(), job.tools.as_deref(), job.permission_mode.as_str()), ("b", Some("openai/gpt-x"), Some("read"), "read-only"));
            assert_eq!(job.cwd, other);
            // The session's mode still caps what it can ask for.
            tool(&object! { action: "update", job: "b", permission_mode: "unrestricted" }, &cwd, "auto").unwrap();
            assert_eq!(jobs().unwrap()[0].permission_mode, "auto");
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-automation-update-{}", std::process::id()));
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "automation::tests::the_tool_update_changes_every_field_it_is_given"])
            .env(CHILD, "1")
            .env("TYPO_AGENT_DIR", &dir)
            .output()
            .unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
        let _ = fs::remove_dir_all(&dir);
    }

    /// The agent directory comes from the environment, so this runs in a child process that gets
    /// a private one (the same pattern as resources::auth_storage_tests).
    #[cfg(unix)]
    #[test]
    fn run_directories_and_logs_are_owner_only() {
        const CHILD: &str = "TYPO_TEST_AUTOMATION_MODES_CHILD";
        if std::env::var_os(CHILD).is_some() {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            let base = dir().unwrap();
            assert_eq!(mode(&base), 0o700, "automation dir");
            let runs = base.join("runs").join("j-x");
            create_private_dir(&runs).unwrap();
            assert_eq!(mode(&base.join("runs")), 0o700);
            assert_eq!(mode(&runs), 0o700);
            let log = runs.join("r.log");
            private_log(&log).unwrap();
            assert_eq!(mode(&log), 0o600);
            assert_eq!(mode(&tick_log().unwrap()), 0o600);
            // Files and folders left readable by older versions are tightened on next use.
            fs::set_permissions(&log, fs::Permissions::from_mode(0o644)).unwrap();
            private_log(&log).unwrap();
            assert_eq!(mode(&log), 0o600);
            fs::set_permissions(&runs, fs::Permissions::from_mode(0o755)).unwrap();
            create_private_dir(&runs).unwrap();
            assert_eq!(mode(&runs), 0o700);
            // A log that is a symlink is written through but its target's mode is left alone.
            let shared = runs.join("shared.log");
            fs::write(&shared, "").unwrap();
            fs::set_permissions(&shared, fs::Permissions::from_mode(0o644)).unwrap();
            let linked = runs.join("linked.log");
            std::os::unix::fs::symlink(&shared, &linked).unwrap();
            private_log(&linked).unwrap();
            assert_eq!(mode(&shared), 0o644);
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-automation-modes-{}", std::process::id()));
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "automation::tests::run_directories_and_logs_are_owner_only"])
            .env(CHILD, "1")
            .env("TYPO_AGENT_DIR", &dir)
            .output()
            .unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn relative_times_read_naturally() {
        assert_eq!(relative(130_000, 0), "in 2m");
        assert_eq!(relative(0, 7_300_000), "2h 1m ago");
        assert_eq!(relative(40_000, 0), "in 40s");
    }

    #[test]
    fn a_name_or_an_id_finds_the_job_and_duplicates_are_refused() {
        let job = |id: &str, name: &str| Job {
            id: id.into(), name: name.into(), schedule: "5m".into(), prompt: "p".into(), cwd: "/".into(), model: None,
            permission_mode: "auto".into(), tools: None, timeout_secs: 1, enabled: true, max_runs: None, runs: 0,
            created_ms: 0, next_fire_ms: 0, last: None,
        };
        let store = Store { jobs: vec![job("j-a", "daily"), job("j-b", "weekly"), job("j-c", "weekly")] };
        assert_eq!(store.find("j-b").unwrap(), 1);
        assert_eq!(store.find("daily").unwrap(), 0);
        assert!(store.find("weekly").unwrap_err().to_string().contains("Several"));
        assert!(store.find("nope").unwrap_err().to_string().contains("No job"));
    }
}
