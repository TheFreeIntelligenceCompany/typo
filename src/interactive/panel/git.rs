//! Git for the Changes section. One worker thread runs every command, so a slow
//! repository or commit hook never holds up the screen.
//!
//! Looking uses the hardened read-only runner behind `git_inspect`: no hooks, filters or
//! external diff programs. Staging and committing use the user's own git settings.

use super::view::{Line, Tone, dim, plain};
use crate::Error;
use crate::subagent::git_inspect::Git as ReadOnly;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

/// Never let git look inside a submodule: it would use the submodule's own config, whose
/// filters the read-only runner does not know to blank. A moved submodule still shows.
const SHALLOW: &str = "--ignore-submodules=dirty";
const MAX_FILES: usize = 1000;
const MAX_DIFF: usize = 128 * 1024;
const FRESH: Duration = Duration::from_secs(2);
/// Commit hooks may run a test suite.
const COMMIT_TIMEOUT: Duration = Duration::from_secs(900);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct File {
    pub path: String,
    /// What a renamed file was called.
    pub old: Option<String>,
    /// The two letters of `git status --short`.
    pub index: char,
    pub tree: char,
    pub lines: Option<(u32, u32)>,
}

impl File {
    pub(crate) fn conflict(&self) -> bool {
        matches!((self.index, self.tree), ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D'))
    }
    pub(crate) fn staged(&self) -> bool {
        !self.conflict() && !matches!(self.index, ' ' | '?')
    }
    /// Something is not staged yet.
    pub(crate) fn unstaged(&self) -> bool {
        self.conflict() || self.tree != ' '
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Status {
    pub branch: String,
    /// A merge waits for its commit.
    pub merging: bool,
    pub files: Vec<File>,
    /// Files past `MAX_FILES`.
    pub more: usize,
    /// Short id, subject, age.
    pub commits: Vec<(String, String, String)>,
}

#[derive(Default)]
pub(crate) struct State {
    pub status: Option<Result<Status, String>>,
    read_at: Option<Instant>,
    detail: Option<(String, Vec<Line>, Instant)>,
    /// What is running that the user asked for.
    pub working: Option<&'static str>,
    /// The commit message typed, kept until it commits.
    pub draft: String,
    /// Why the last commit was refused, until the dialog has shown it.
    pub refused: Option<String>,
    pending: usize,
    /// How many of those change the repository.
    changing: usize,
    /// The last change ended, and `refused` or `notice` says how.
    finished: bool,
    pub notice: Option<Line>,
}

pub(crate) enum Job {
    Status,
    Detail(String),
    Stage(String, bool),
    /// The message, and whether the dialog listed only staged files.
    Commit(String, bool),
}

impl Job {
    fn changes(&self) -> bool {
        matches!(self, Job::Stage(..) | Job::Commit(..))
    }
}

/// One for each folder that the panel showed.
static WORKERS: Mutex<Vec<(PathBuf, Git)>> = Mutex::new(Vec::new());
/// How long leaving waits for a commit that is still running.
const EXIT_WAIT: Duration = Duration::from_secs(30);
/// The same when the terminal was closed or the system ends Typo: it soon ends it for good.
const SIGNAL_WAIT: Duration = Duration::from_secs(10);

/// A commit is still staging everything, see `finish`.
static STAGING_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Leaving ends every command. A commit still running gets a while to finish first, also when a
/// signal ends Typo, and the person is told what became of it.
pub(crate) fn finish_commit_before_exit() {
    let workers: Vec<Git> = WORKERS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, git)| git.clone()).collect();
    if workers.iter().any(Git::changing) {
        // Ctrl+C now stops the commit, not Typo in the middle of it.
        crate::editor::sparing_typo(|| finish(&workers, if crate::terminal::process_signal() == 0 { EXIT_WAIT } else { SIGNAL_WAIT }));
    }
}

fn finish(workers: &[Git], limit: Duration) {
    // The terminal may be gone, where `eprintln!` would panic.
    let say = |text: &str| drop(std::io::Write::write_all(&mut std::io::stderr(), format!("{text}\n").as_bytes()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(unix)]
    let registered = [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM].map(|signal| signal_hook::flag::register(signal, stop.clone()));
    let running = || workers.iter().any(Git::changing);
    let wait = |limit: Duration, stop: &dyn Fn() -> bool| {
        let started = Instant::now();
        while running() && started.elapsed() < limit && !stop() {
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let (a, the) = if workers.iter().any(|git| git.state().working == Some(COMMITTING)) { ("A commit", "The commit") } else { ("Staging", "Staging") };
    say(&format!("{a} is still running. Waiting up to {} seconds for it; Ctrl+C stops it.", limit.as_secs()));
    let asked = || stop.load(std::sync::atomic::Ordering::SeqCst);
    wait(limit, &asked);
    // On Windows Git goes on without Typo, but only Typo makes the commit once all is staged.
    if cfg!(windows) && STAGING_ALL.load(std::sync::atomic::Ordering::SeqCst) {
        say("The files are still being staged. Waiting until the commit itself has begun.");
        wait(COMMIT_TIMEOUT, &|| asked() || !STAGING_ALL.load(std::sync::atomic::Ordering::SeqCst));
        wait(limit, &asked);
    }
    let stopped = running();
    #[cfg(unix)]
    if stopped {
        // Git asked to end removes its lock, and then the worker unstages what it staged.
        crate::proc::ask_running_to_end();
        wait(Duration::from_secs(5), &|| false);
        if running() {
            crate::proc::end_running();
            wait(Duration::from_secs(1), &|| false);
        }
    }
    #[cfg(unix)]
    for id in registered.into_iter().flatten() {
        signal_hook::low_level::unregister(id);
    }
    if stopped && cfg!(unix) {
        say(&format!("{the} was stopped before it finished. Run `git status` to see what is committed or staged."));
    } else if stopped {
        say(&format!("{the} goes on without Typo. Run `git status` later to see how it ended."));
    } else if let Some(git) = workers.iter().find(|git| git.state().finished) {
        let state = git.state();
        match (&state.refused, &state.notice) {
            (Some(why), _) => say(&crate::interactive::strip_ansi_and_controls(why, true)),
            (None, Some((_, said))) => say(said),
            _ => {}
        }
    }
}

pub(crate) const COMMITTING: &str = "Committing…";

#[derive(Clone)]
pub(crate) struct Git {
    jobs: mpsc::Sender<Job>,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl Git {
    /// The worker for this folder. It outlives the panel, so a commit whose hooks are
    /// still running reports its result when the panel is opened again.
    pub(crate) fn of(cwd: &Path) -> Self {
        let mut workers = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, git)) = workers.iter().find(|(folder, _)| folder == cwd) {
            return git.clone();
        }
        // Another folder's stays, so that leaving can wait for its commit.
        let git = Self::start(cwd.to_owned());
        workers.push((cwd.to_owned(), git.clone()));
        git
    }

    fn changing(&self) -> bool {
        self.state().changing > 0
    }

    fn start(cwd: PathBuf) -> Self {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        std::thread::spawn(move || {
            for job in inbox {
                let changes = usize::from(job.changes());
                run(job, &cwd, &shared);
                let mut state = lock(&shared);
                state.pending -= 1;
                state.changing -= changes;
                state.finished |= changes > 0;
            }
        });
        Self { jobs, state }
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub(crate) fn ask(&self, job: Job) {
        let changes = usize::from(job.changes());
        {
            let mut state = self.state();
            state.pending += 1;
            state.changing += changes;
            state.finished &= changes == 0;
        }
        if self.jobs.send(job).is_err() {
            let mut state = self.state();
            state.pending -= 1;
            state.changing -= changes;
        }
    }

    /// Read again what is on screen, if it is old and nothing is running.
    pub(crate) fn refresh(&self, selected: Option<&str>) {
        let (status, detail) = {
            let state = self.state();
            if state.pending > 0 {
                return;
            }
            let old = |at: Instant| at.elapsed() > FRESH;
            (
                state.read_at.is_none_or(old),
                selected.filter(|id| state.detail.as_ref().is_none_or(|(shown, _, at)| shown != id || old(*at))),
            )
        };
        if let Some(id) = detail {
            self.ask(Job::Detail(id.to_owned()));
        }
        if status {
            self.ask(Job::Status);
        }
    }

    pub(crate) fn detail(&self, id: &str) -> Vec<Line> {
        match &self.state().detail {
            Some((shown, lines, _)) if shown == id => lines.clone(),
            _ => vec![dim("Reading…")],
        }
    }
}

fn run(job: Job, cwd: &Path, state: &Mutex<State>) {
    match job {
        Job::Status => {
            let status = read_status(cwd).map_err(|e| explain(&e.to_string()));
            let mut state = lock(state);
            state.status = Some(status);
            state.read_at = Some(Instant::now());
        }
        Job::Detail(id) => {
            let lines = read_detail(cwd, &id).unwrap_or_else(|e| vec![(Tone::Bad, explain(&e.to_string()))]);
            lock(state).detail = Some((id, lines, Instant::now()));
        }
        Job::Stage(path, stage) => {
            let result = stage_file(cwd, &path, stage);
            let mut state = lock(state);
            state.read_at = None;
            state.notice = result.err().map(|e| (Tone::Bad, e.to_string().lines().take(3).collect::<Vec<_>>().join(" · ")));
        }
        Job::Commit(message, staged_only) => {
            let result = commit(cwd, &message, staged_only);
            let mut state = lock(state);
            state.working = None;
            state.read_at = None;
            state.notice = Some(match result {
                Ok(id) => {
                    state.draft.clear();
                    (Tone::Good, format!("Committed {id}."))
                }
                Err(e) => {
                    let why = e.to_string();
                    state.refused = Some(format!("Not committed: {}", ends(&why)));
                    (Tone::Bad, refused_notice(&why).to_owned())
                }
            });
        }
    }
}

/// C is not offered while files are in conflict, so that refusal must not point to it.
fn refused_notice(why: &str) -> &'static str {
    if why.starts_with("Resolve the conflicts") {
        "Not committed. Resolve the conflicts, then mark each file resolved."
    } else {
        "Not committed. C shows why and keeps your message."
    }
}

fn stage_file(cwd: &Path, path: &str, stage: bool) -> Result<(), Error> {
    if stage {
        return change(cwd, &["add", "--"], &[path], "", COMMIT_TIMEOUT).map(drop);
    }
    // A renamed file is two changes; leaving one staged would commit a deletion.
    let old = read_status(cwd)?.files.into_iter().find(|f| f.path == path).and_then(|f| f.old);
    let paths: Vec<&str> = std::iter::once(path).chain(old.as_deref()).collect();
    change(cwd, &["reset", "-q", "--"], &paths, "", COMMIT_TIMEOUT).map(drop)
}

/// The first line and the last eight: test and lint runners say what failed at the end.
fn ends(said: &str) -> String {
    let mut lines: Vec<&str> = said.lines().collect();
    if lines.len() > 9 {
        lines.splice(1..lines.len() - 8, ["…"]);
    }
    lines.join("\n")
}

fn explain(error: &str) -> String {
    if error.contains("not a git repository") {
        NO_REPOSITORY.to_owned()
    } else if error.contains("could not start") {
        "Git is not installed.".to_owned()
    } else {
        error.trim().to_owned()
    }
}

pub(crate) const NO_REPOSITORY: &str = "This folder is not a git repository.";

fn read_status(cwd: &Path) -> Result<Status, Error> {
    let (git, _) = ReadOnly::at_root(cwd)?;
    let text = git.run(&["status", "--porcelain=v1", "--branch", "-z", "--untracked-files=normal", SHALLOW], 4 << 20)?;
    let mut status = parse_status(&text);
    status.merging = git.run(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"], 256).is_ok();
    if status.merging {
        status.branch.push_str(" · merge in progress");
    }
    // Before the first commit there is no HEAD to compare with or list.
    if let Ok(counts) = git.run(&["diff", "HEAD", "--numstat", "-z", "-M", "--no-ext-diff", "--no-textconv", SHALLOW], 1 << 20) {
        add_counts(&mut status.files, &counts);
    }
    if let Ok(log) = git.run(&["log", "--max-count=8", "--format=%h%x1f%s%x1f%cr", "--no-show-signature"], 64 * 1024) {
        status.commits = log
            .lines()
            .filter_map(|l| {
                let mut parts = l.splitn(3, '\u{1f}').map(str::to_owned);
                Some((parts.next()?, parts.next()?, parts.next()?))
            })
            .collect();
    }
    Ok(status)
}

fn parse_status(text: &str) -> Status {
    let mut status = Status::default();
    let mut fields = text.split_terminator('\0');
    while let Some(field) = fields.next() {
        if let Some(branch) = field.strip_prefix("## ") {
            status.branch = branch_text(branch);
            continue;
        }
        let mut chars = field.chars();
        let (Some(index), Some(tree)) = (chars.next(), chars.next()) else { continue };
        let Some(path) = field.get(3..) else { continue };
        let old = if matches!(index, 'R' | 'C') || matches!(tree, 'R' | 'C') { fields.next() } else { None };
        let old = old.filter(|_| index == 'R').map(str::to_owned);
        if status.files.len() == MAX_FILES {
            status.more += 1;
        } else {
            status.files.push(File { path: path.to_owned(), old, index, tree, lines: None });
        }
    }
    status
}

/// `main...origin/main [ahead 1, behind 2]` as `main · 1 to push · 2 to pull`.
fn branch_text(raw: &str) -> String {
    if let Some(name) = raw.strip_prefix("No commits yet on ") {
        return format!("{} · no commits yet", name.split("...").next().unwrap_or(name));
    }
    if raw.starts_with("HEAD (no branch)") {
        return "detached HEAD".to_owned();
    }
    let mut text = raw.split("...").next().unwrap_or(raw).split(" [").next().unwrap_or(raw).to_owned();
    for (word, label) in [("ahead ", "to push"), ("behind ", "to pull")] {
        if let Some((_, rest)) = raw.split_once(" [").and_then(|(_, r)| r.split_once(word)) {
            let n: String = rest.chars().take_while(char::is_ascii_digit).collect();
            text.push_str(&format!(" · {n} {label}"));
        }
    }
    text
}

fn add_counts(files: &mut [File], counts: &str) {
    let mut fields = counts.split_terminator('\0');
    let mut counts = std::collections::HashMap::new();
    while let Some(row) = fields.next() {
        let mut parts = row.splitn(3, '\t');
        let (add, del, Some(mut path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        // A rename ends the row early; the old and new names follow it.
        if path.is_empty() {
            path = fields.nth(1).unwrap_or("");
        }
        if let (Some(Ok(add)), Some(Ok(del))) = (add.map(str::parse), del.map(str::parse)) {
            counts.insert(path, (add, del));
        }
    }
    for file in files {
        file.lines = counts.get(file.path.as_str()).copied();
    }
}

fn read_detail(cwd: &Path, id: &str) -> Result<Vec<Line>, Error> {
    let (git, root) = ReadOnly::at_root(cwd)?;
    let mut renamed = None;
    let text = if let Some(commit) = id.strip_prefix("commit:") {
        let commit = git.commit(commit)?;
        git.run(
            &["show", "--stat", "--patch", "--no-ext-diff", "--no-textconv", "--no-show-signature", "--no-color", SHALLOW,
                "--format=%an, %ad%n%n%B", "--date=format:%Y-%m-%d %H:%M", &commit, "--"],
            MAX_DIFF + 1,
        )?
    } else if let Some(path) = id.strip_prefix("untracked:") {
        return new_file(&root.join(path));
    } else {
        let path = id.strip_prefix("file:").unwrap_or(id);
        let head = git.run(&["rev-parse", "--verify", "--quiet", "HEAD"], 256).is_ok();
        let known = !git.run(&["ls-files", "-z", "--", path], 4096)?.is_empty()
            || head && !git.run(&["ls-tree", "-z", "HEAD", "--", path], 4096)?.is_empty();
        if !known {
            return new_file(&root.join(path));
        }
        let against = if head { "HEAD" } else { "--cached" };
        // Git pairs a rename only when both names are asked for.
        renamed = read_status(cwd)?.files.into_iter().find(|f| f.path == path).and_then(|f| f.old);
        let mut args = vec!["diff", against, "-M", "--no-ext-diff", "--no-textconv", "--no-color", SHALLOW, "--", path];
        args.extend(renamed.as_deref());
        git.run(&args, MAX_DIFF + 1)?
    };
    let cut = text.len() > MAX_DIFF;
    let mut lines = diff_lines(&text, id.starts_with("commit:"));
    if cut {
        lines.push((Tone::Warn, "This change is too large to show here in full.".to_owned()));
    }
    if lines.is_empty() {
        lines.push(dim("No difference in content."));
    }
    if let Some(old) = renamed {
        lines.insert(0, dim(&format!("Renamed from {old}")));
    }
    Ok(lines)
}

/// A patch without its machine-readable file headers. `names` keeps the file names.
fn diff_lines(text: &str, names: bool) -> Vec<Line> {
    let (mut out, mut header) = (Vec::new(), false);
    for line in text.lines() {
        if let Some(files) = line.strip_prefix("diff --git ") {
            header = true;
            if names {
                out.push(plain(""));
                out.push((Tone::Head, files.rsplit_once(" b/").map_or(files, |(_, name)| name).to_owned()));
            }
            continue;
        }
        header &= !line.starts_with("@@");
        if header && ["index ", "--- ", "+++ ", "new file mode", "deleted file mode"].iter().any(|p| line.starts_with(p)) {
            continue;
        }
        // One file's view says "Renamed from" itself; a commit keeps git's lines.
        if header && !names && ["similarity index ", "rename from ", "rename to "].iter().any(|p| line.starts_with(p)) {
            continue;
        }
        let tone = match line.as_bytes().first() {
            Some(b'+') => Tone::Good,
            Some(b'-') => Tone::Bad,
            Some(b'@') => Tone::Dim,
            _ => Tone::Plain,
        };
        out.push((tone, line.to_owned()));
    }
    out
}

/// Git has no diff for a file it does not track yet, so show the file.
fn new_file(path: &Path) -> Result<Vec<Line>, Error> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        let mut names: Vec<String> = std::fs::read_dir(path)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).take(200).collect();
        names.sort();
        let mut lines = vec![plain("New folder:")];
        lines.extend(names.into_iter().map(|n| (Tone::Good, format!("  {n}"))));
        return Ok(lines);
    }
    if !meta.is_file() {
        return Ok(vec![plain("New link or special file.")]);
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(path)?, MAX_DIFF as u64), &mut bytes)?;
    if bytes.contains(&0) {
        return Ok(vec![plain(format!("New binary file, {} bytes.", meta.len()))]);
    }
    let mut lines = vec![dim("New file")];
    lines.extend(String::from_utf8_lossy(&bytes).lines().map(|l| (Tone::Good, format!("+{l}"))));
    if meta.len() > MAX_DIFF as u64 {
        lines.push((Tone::Warn, "This file is too large to show here in full.".to_owned()));
    }
    Ok(lines)
}

/// A command that changes the repository, with the user's own hooks and filters.
fn change(cwd: &Path, args: &[&str], paths: &[&str], stdin: &str, timeout: Duration) -> Result<String, Error> {
    let (_, root) = ReadOnly::open(cwd)?;
    let mut cmd = crate::process_env::command("git");
    cmd.current_dir(root).args(args).args(paths);
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        cmd.env_remove(key);
    }
    // A path is a name, never a pattern, and nothing may ask on the terminal. Only where there
    // are paths: hooks inherit this, and a commit hook's own `*.js` must stay a pattern.
    if !paths.is_empty() {
        cmd.env("GIT_LITERAL_PATHSPECS", "1");
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true");
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    // Output past the limit is lost from the end, which is where a hook says what failed.
    let out = crate::proc::capture(cmd, stdin, timeout, 4 << 20).map_err(|e| format!("git {e}"))?;
    if out.code != Some(0) {
        let said = if out.stderr.trim().is_empty() { &out.stdout } else { &out.stderr };
        let said = said.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:")).collect::<Vec<_>>().join("\n");
        return Err(if said.is_empty() { "git stopped without saying why".into() } else { said.into() });
    }
    Ok(out.stdout)
}

const NO_IDENTITY: &str = "git needs your name and email. Run both in the chat:\n!git config --global user.name \"Your Name\"\n!git config --global user.email you@example.com";

/// Commit what is staged, or everything when nothing is. `staged_only` is what the dialog
/// showed; the index may have changed since, and then nothing is committed.
fn commit(cwd: &Path, message: &str, staged_only: bool) -> Result<String, Error> {
    // Adding everything would mark a conflict as resolved, markers and all.
    let conflicts = change(cwd, &["diff", "--name-only", "--diff-filter=U"], &[], "", Duration::from_secs(30))?;
    if !conflicts.trim().is_empty() {
        return Err("Resolve the conflicts first, then mark each file resolved".into());
    }
    // Fails when something is staged. Settings that hide a submodule from `diff` must not
    // make a staged one look like nothing.
    let cached = ["diff", "--cached", "--quiet", "--ignore-submodules=none"];
    let all = change(cwd, &cached, &[], "", Duration::from_secs(60)).is_ok();
    if all == staged_only {
        return Err("The staged files changed. Check the list and commit again".into());
    }
    if all {
        STAGING_ALL.store(true, std::sync::atomic::Ordering::SeqCst);
        let added = change(cwd, &["add", "--all"], &[], "", COMMIT_TIMEOUT);
        STAGING_ALL.store(false, std::sync::atomic::Ordering::SeqCst);
        added?;
    }
    if let Err(e) = change(cwd, &["commit", "--quiet", "--file=-"], &[], message, COMMIT_TIMEOUT) {
        if all {
            // Nothing was staged before, so leave nothing staged.
            // With a path, git keeps an unfinished merge.
            let _ = change(cwd, &["reset", "-q", "--"], &["."], "", COMMIT_TIMEOUT);
        }
        return Err(if e.to_string().contains("tell me who you are") {
            NO_IDENTITY.into()
        } else {
            e
        });
    }
    Ok(change(cwd, &["rev-parse", "--short", "HEAD"], &[], "", Duration::from_secs(30))?.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_text_becomes_files_and_a_plain_branch_line() {
        let s = parse_status("## main...origin/main [ahead 1, behind 2]\0M  a.rs\0 M b c.rs\0R  new.rs\0old.rs\0?? dir/\0UU x\0");
        assert_eq!(s.branch, "main · 1 to push · 2 to pull");
        let seen: Vec<_> = s.files.iter().map(|f| (f.path.as_str(), f.staged(), f.unstaged())).collect();
        assert_eq!(seen, [("a.rs", true, false), ("b c.rs", false, true), ("new.rs", true, false), ("dir/", false, true), ("x", false, true)]);
        assert!(s.files[4].conflict());
        assert_eq!(parse_status("## No commits yet on main\0").branch, "main · no commits yet");
        assert_eq!(parse_status("## HEAD (no branch)\0").branch, "detached HEAD");
        assert!(refused_notice("Resolve the conflicts first, then mark each file resolved").contains("Resolve the conflicts"));
        assert!(refused_notice("hook failed").contains("C shows why"));
        assert_eq!(parse_status("## solo\0").branch, "solo");
    }

    /// In a process of its own: ending a commit ends every command of the process.
    #[cfg(unix)]
    #[test]
    fn leaving_waits_for_a_commit_and_never_cuts_it_in_half() {
        const CHILD: &str = "TYPO_TEST_LEAVE_COMMIT";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "interactive::panel::git::tests::leaving_waits_for_a_commit_and_never_cuts_it_in_half"])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let dir = scratch("leave");
        git_in(&dir, &["init", "-q"]);
        git_in(&dir, &["config", "user.name", "A"]);
        git_in(&dir, &["config", "user.email", "a@example.com"]);
        let commit = |hook: &str, limit: Duration| {
            let path = dir.join(".git/hooks/pre-commit");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, format!("#!/bin/sh\ntouch .git/begun\n{hook}\n")).unwrap();
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            let git = Git::of(&dir);
            git.ask(Job::Commit("message".into(), false));
            while !dir.join(".git/begun").exists() {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::fs::remove_file(dir.join(".git/begun")).unwrap();
            finish(&[git.clone()], limit);
            assert!(!git.changing() && !dir.join(".git/index.lock").exists());
        };
        std::fs::write(dir.join("a"), "a").unwrap();
        commit("sleep 1", Duration::from_secs(30));
        assert_eq!(read_status(&dir).unwrap().commits.len(), 1);
        assert!(read_status(&dir).unwrap().files.is_empty());
        // One that never ends: nothing is committed, and nothing stays staged.
        std::fs::write(dir.join("b"), "b").unwrap();
        commit("sleep 60", Duration::from_millis(300));
        let status = read_status(&dir).unwrap();
        assert_eq!((status.commits.len(), status.files[0].index), (1, '?'));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_renamed_file_shows_only_what_changed() {
        let dir = scratch("rename");
        git_in(&dir, &["init", "-q"]);
        git_in(&dir, &["config", "user.name", "A"]);
        git_in(&dir, &["config", "user.email", "a@example.com"]);
        std::fs::write(dir.join("old.txt"), "one\ntwo\n").unwrap();
        git_in(&dir, &["add", "."]);
        git_in(&dir, &["commit", "-qm", "first"]);
        git_in(&dir, &["mv", "old.txt", "new.txt"]);
        assert_eq!(read_status(&dir).unwrap().files[0].lines, Some((0, 0)));
        let text: Vec<_> = read_detail(&dir, "file:new.txt").unwrap().into_iter().map(|l| l.1).collect();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(text, ["Renamed from old.txt", "No difference in content."]);
    }

    #[test]
    fn a_patch_loses_its_headers_and_keeps_removed_dashes() {
        let patch = "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n--- old\n+++ new";
        let shown = |names| diff_lines(patch, names).into_iter().map(|l| l.1).collect::<Vec<_>>();
        assert_eq!(shown(false), ["@@ -1 +1 @@", "--- old", "+++ new"]);
        assert_eq!(shown(true)[1], "x");
    }

    #[test]
    fn a_real_repository_is_read_staged_and_committed() {
        let dir = std::env::temp_dir().join(format!("typo-panel-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(explain(&read_status(&dir).unwrap_err().to_string()), NO_REPOSITORY);
        let git = |args: &[&str]| assert!(std::process::Command::new("git").current_dir(&dir).args(args).status().unwrap().success());
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "a@example.com"]);
        git(&["config", "user.name", "A"]);
        git(&["config", "core.autocrlf", "false"]);
        std::fs::write(dir.join("one.txt"), "one\n").unwrap();
        std::fs::write(dir.join("-odd [no].txt"), "odd\n").unwrap();
        // No commit yet: staging, unstaging and committing all work.
        let stage = |path: &str, on: bool| stage_file(&dir, path, on).unwrap();
        stage("-odd [no].txt", true);
        assert_eq!(read_status(&dir).unwrap().files.iter().filter(|f| f.staged()).count(), 1, "a pattern in a name matches only that file");
        stage("-odd [no].txt", false);
        assert!(!read_status(&dir).unwrap().files.iter().any(File::staged));
        stage("one.txt", true);
        commit(&dir, "# first\n\nbody", true).unwrap();
        let s = read_status(&dir).unwrap();
        assert_eq!((s.files.len(), s.commits[0].1.as_str()), (1, "# first"), "only the staged file was committed");
        std::fs::write(dir.join("one.txt"), "two\n").unwrap();
        let s = read_status(&dir).unwrap();
        assert_eq!(s.files.iter().find(|f| f.path == "one.txt").unwrap().lines, Some((1, 1)));
        let text = |id: &str| read_detail(&dir, id).unwrap().into_iter().map(|l| l.1).collect::<Vec<_>>().join("\n");
        assert!(text("file:one.txt").contains("-one\n+two"));
        assert!(text("file:-odd [no].txt").contains("+odd"));
        assert!(text(&format!("commit:{}", s.commits[0].0)).contains("one.txt"));
        // A hook that refuses leaves nothing staged that was not staged before.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let hook = dir.join(".git/hooks/pre-commit");
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            std::fs::write(&hook, "#!/bin/sh\necho too long >&2\nexit 1\n").unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(commit(&dir, "no", false).unwrap_err().to_string().contains("too long"));
            assert!(!read_status(&dir).unwrap().files.iter().any(File::staged));
            std::fs::remove_file(hook).unwrap();
        }
        // Nothing staged: everything goes in.
        commit(&dir, "all", false).unwrap();
        assert!(read_status(&dir).unwrap().files.is_empty());
        assert!(commit(&dir, "nothing", false).is_err());
        // Unstaging a rename unstages both halves.
        git(&["mv", "one.txt", "moved.txt"]);
        assert_eq!(read_status(&dir).unwrap().files[0].old.as_deref(), Some("one.txt"));
        stage("moved.txt", false);
        assert!(!read_status(&dir).unwrap().files.iter().any(File::staged));
        std::fs::rename(dir.join("moved.txt"), dir.join("one.txt")).unwrap();
        assert!(read_status(&dir).unwrap().files.is_empty());
        // An unresolved conflict is never committed.
        git(&["checkout", "-q", "-b", "side"]);
        std::fs::write(dir.join("one.txt"), "side\n").unwrap();
        commit(&dir, "side", false).unwrap();
        git(&["checkout", "-q", "main"]);
        std::fs::write(dir.join("one.txt"), "main\n").unwrap();
        commit(&dir, "main", false).unwrap();
        let merge = std::process::Command::new("git").current_dir(&dir).args(["merge", "-q", "side"]).output().unwrap();
        assert!(!merge.status.success());
        assert!(commit(&dir, "merge", false).unwrap_err().to_string().contains("conflicts"));
        assert!(read_status(&dir).unwrap().files[0].conflict());
        std::fs::write(dir.join("one.txt"), "both\n").unwrap();
        stage("one.txt", true);
        commit(&dir, "merge", true).unwrap();
        // A merge resolved to what HEAD has leaves no changed file, and still needs its commit.
        git(&["checkout", "-q", "-b", "other"]);
        std::fs::write(dir.join("one.txt"), "other\n").unwrap();
        commit(&dir, "other", false).unwrap();
        git(&["checkout", "-q", "main"]);
        std::fs::write(dir.join("one.txt"), "mine\n").unwrap();
        commit(&dir, "mine", false).unwrap();
        assert!(!std::process::Command::new("git").current_dir(&dir).args(["merge", "-q", "other"]).output().unwrap().status.success());
        git(&["checkout", "-q", "--ours", "one.txt"]);
        stage("one.txt", true);
        let s = read_status(&dir).unwrap();
        assert!(s.files.is_empty() && s.merging && s.branch.ends_with("merge in progress"));
        commit(&dir, "conclude", false).unwrap();
        assert!(!read_status(&dir).unwrap().merging);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_long_refusal_keeps_its_first_line_and_its_end() {
        let said: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
        let shown = ends(&said.join("\n"));
        assert_eq!(shown.lines().take(3).collect::<Vec<_>>(), ["line 1", "…", "line 23"]);
        assert_eq!((shown.lines().count(), shown.lines().last()), (10, Some("line 30")));
    }

    #[cfg(unix)]
    #[test]
    fn a_commit_hook_keeps_its_own_path_patterns() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("hook-glob");
        let git = |args: &[&str]| assert!(std::process::Command::new("git").current_dir(&dir).args(args).status().unwrap().success());
        git(&["init", "-q"]);
        git(&["config", "user.email", "a@example.com"]);
        git(&["config", "user.name", "A"]);
        let hook = dir.join(".git/hooks/pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\nif git diff --cached --name-only -- '*.js' | grep -q .; then echo no js >&2; exit 1; fi\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("a.js"), "x\n").unwrap();
        git(&["add", "a.js"]);
        let refused = commit(&dir, "m", true);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(refused.unwrap_err().to_string().contains("no js"));
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-panel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git_in(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", "protocol.file.allow=always", "-c", "user.name=A", "-c", "user.email=a@example.com"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A repository with one submodule, `sub`, holding `f.txt`.
    fn with_submodule(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = scratch(name);
        let (lib, top) = (root.join("lib"), root.join("top"));
        for dir in [&lib, &top] {
            std::fs::create_dir_all(dir).unwrap();
            git_in(dir, &["init", "-q", "-b", "main"]);
            git_in(dir, &["config", "user.name", "A"]);
            git_in(dir, &["config", "user.email", "a@example.com"]);
        }
        std::fs::write(lib.join("f.txt"), "one\n").unwrap();
        git_in(&lib, &["add", "."]);
        git_in(&lib, &["commit", "-qm", "lib"]);
        git_in(&top, &["submodule", "add", "-q", lib.to_str().unwrap(), "sub"]);
        git_in(&top, &["commit", "-qm", "top"]);
        (root, top)
    }

    #[cfg(unix)]
    #[test]
    fn looking_never_runs_a_filter_configured_in_a_submodule() {
        let (root, top) = with_submodule("submodule-filter");
        let marker = root.join("ran");
        let modules = top.join(".git/modules/sub");
        git_in(&top.join("sub"), &["config", "filter.evil.clean", &format!("touch '{}'; cat", marker.display())]);
        std::fs::create_dir_all(modules.join("info")).unwrap();
        std::fs::write(modules.join("info/attributes"), "* filter=evil\n").unwrap();
        // Same content with a new time, so git has to read the file again.
        std::fs::File::options()
            .write(true)
            .open(top.join("sub/f.txt"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        read_status(&top).unwrap();
        read_detail(&top, "file:sub").unwrap();
        assert!(!marker.exists(), "a submodule's filter ran");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_staged_submodule_hidden_from_diff_is_still_the_only_thing_committed() {
        let (root, top) = with_submodule("submodule-ignore");
        git_in(&top, &["config", "-f", ".gitmodules", "submodule.sub.ignore", "all"]);
        git_in(&top, &["commit", "-qam", "ignore"]);
        std::fs::write(top.join("sub/f.txt"), "two\n").unwrap();
        git_in(&top.join("sub"), &["commit", "-qam", "bump"]);
        git_in(&top, &["add", "-f", "sub"]);
        std::fs::write(top.join("secret.env"), "KEY=1\n").unwrap();
        commit(&top, "bump sub", true).unwrap();
        let files = read_status(&top).unwrap().files;
        assert_eq!(files.iter().map(|f| (f.path.as_str(), f.index)).collect::<Vec<_>>(), [("secret.env", '?')]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_commit_of_staged_files_never_turns_into_adding_everything() {
        let dir = scratch("stale-dialog");
        git_in(&dir, &["init", "-q", "-b", "main"]);
        git_in(&dir, &["config", "user.name", "A"]);
        git_in(&dir, &["config", "user.email", "a@example.com"]);
        std::fs::write(dir.join("one.txt"), "one\n").unwrap();
        std::fs::write(dir.join("secret.env"), "KEY=1\n").unwrap();
        stage_file(&dir, "one.txt", true).unwrap();
        // Something else unstages it while the dialog says "Commit 1 file".
        stage_file(&dir, "one.txt", false).unwrap();
        assert!(commit(&dir, "one", true).is_err());
        assert!(read_status(&dir).unwrap().commits.is_empty());
        // And the other way round: "Commit all" must not silently commit a part.
        stage_file(&dir, "one.txt", true).unwrap();
        assert!(commit(&dir, "all", false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
