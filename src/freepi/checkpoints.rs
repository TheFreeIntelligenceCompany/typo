//! Explicit, reversible snapshots of non-ignored project files between turns.
//!
//! A Git project keeps them in its own repository. A folder no Git project holds
//! gets a private bare repository under the agent directory; nothing is added to
//! the folder itself.

use crate::Error;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, OpenOptions},
    io::{self, BufRead, Read, Seek, Write},
    path::{Component, Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const PREFIX: &str = "refs/freepi/checkpoints/v1";
/// Starts the commit message line that records what a snapshot does not cover.
const RECORD: &str = "freepi-paths: ";
const MAX_PER_SESSION: usize = 30;
const MAX_FILES: usize = 10_000;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
// Tests get longer: they check what is saved, not how fast a busy machine is.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 2 });
const RESTORE_SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(120);
/// What opening the `/undo` list may spend counting files.
const COUNT_BUDGET: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 1 });
const MAX_GIT_OUTPUT: usize = 8 * 1024 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);
/// How long a private repository keeps a checkpoint, or itself when unused.
const PRIVATE_KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Generated folders that a private repository does not save.
const HEAVY: &[&str] = &["node_modules", "target", ".venv", "venv", "__pycache__", ".cache", ".next", "dist"];
/// Folders that use a private repository, set by `repo_root`, read by `run_git_limited`.
static PRIVATE: LazyLock<Mutex<HashMap<PathBuf, PathBuf>>> = LazyLock::new(Default::default);

/// Told before each file what is being done to it, how many are done, and of how many.
/// Answers whether to go on.
pub(crate) type Watch<'a> = &'a dyn Fn(&str, usize, usize) -> bool;
/// Files being written, which stopping puts back.
pub(crate) const RESTORING: &str = "Restoring";
/// After a stop or a failure. This part runs to its end.
pub(crate) const PUTTING_BACK: &str = "Putting back";
/// Said when `Watch` ended an undo, once that is true.
pub(crate) const STOPPED: &str = "Undo stopped. Your files are as they were.";

fn step(watch: Watch, what: &str, done: usize, all: usize) -> Result<(), Error> {
    if watch(what, done, all) { Ok(()) } else { Err(STOPPED.into()) }
}

#[derive(Clone, Debug)]
pub(crate) struct Checkpoint {
    pub seq: u32,
    pub commit_sha: String,
    pub tree_sha: String,
    pub reference: String,
    pub created_at: i64,
}

#[derive(Clone, Debug)]
pub(crate) struct RestorePreview {
    pub checkpoint: Checkpoint,
    pub current_tree_sha: String,
    pub summary: String,
    /// Every path a restore would write or remove.
    pub files: Vec<String>,
    /// Those of `files` that it would remove.
    pub removals: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct RestoreResult {
    pub restored: Checkpoint,
    pub pre_undo_ref: String,
    /// Paths put back and paths removed.
    pub written: Vec<String>,
    pub removed: Vec<String>,
    /// After an undo that was cut off: files that are still not as they should be.
    pub missing: Vec<String>,
    /// No undo that was cut off is left, so `/undo back` takes this one back.
    pub settled: bool,
    /// Copies this undo made that another program keeps from being removed.
    pub left: Vec<String>,
}

/// The checkpoint being made beside the request, and how the last one ended.
static RUNNING: Mutex<Option<thread::JoinHandle<Result<(), String>>>> = Mutex::new(None);
static ENDED: Mutex<Option<Result<(), String>>> = Mutex::new(None);

/// Start the next checkpoint beside the request, which takes longer to answer than this to finish.
/// Whatever may change files calls `settle` first.
pub(crate) fn begin(cwd: &Path, session_id: &str) {
    settle();
    let (cwd, session, at) = (cwd.to_owned(), session_id.to_owned(), now());
    let task = thread::spawn(move || save(&cwd, &session, None, at).map(|_| ()).map_err(|error| error.to_string()));
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(task);
}

/// Wait until the checkpoint that `begin` started is made.
pub(crate) fn settle() {
    // Held while waiting: a second caller must not go on before the checkpoint is made.
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(task) = running.take() {
        let ended = task.join().unwrap_or_else(|_| Err("Saving the files stopped unexpectedly.".into()));
        *ENDED.lock().unwrap_or_else(|e| e.into_inner()) = Some(ended);
    }
}

/// How the last checkpoint ended, once.
pub(crate) fn take_ended() -> Option<Result<(), String>> {
    ENDED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
pub(crate) fn capture(cwd: &Path, session_id: &str, seq: u32) -> Result<Option<Checkpoint>, Error> {
    save(cwd, session_id, Some(seq), now())
}

/// Save the files as checkpoint `seq`, or as the next one. `at` is its time in seconds:
/// `/undo list` names a checkpoint by the first message sent from then on.
fn save(cwd: &Path, session_id: &str, seq: Option<u32>, at: i64) -> Result<Option<Checkpoint>, Error> {
    if seq == Some(0) {
        return Err("Checkpoint sequence numbers start at one.".into());
    }
    let root = repo_root(cwd)?;
    let session = safe_session(session_id);
    // A damaged one keeps its number: it is not listed, and not written over.
    let (existing, highest) = readable(&root, session_id)?;
    let chosen = seq.is_some();
    let mut seq = seq.unwrap_or_else(|| highest.saturating_add(1));
    let mut reference = format!("{PREFIX}/{session}/{seq:04}");
    if existing.iter().any(|item| item.seq == seq) {
        return Err("Checkpoint sequence already exists.".into());
    }
    if highest == 0 && private_dir(&root).is_some() {
        expire_private(&root);
    }
    let key = (root.clone(), session.clone());
    let remember = |blocked: Blocked| {
        if let Ok(mut all) = BLOCKED.lock() {
            all.insert(key.clone(), blocked);
        }
    };
    let earlier = BLOCKED.lock().ok().and_then(|mut all| all.remove(&key));
    if let Some(earlier) = &earlier
        && earlier.strikes >= earlier.allowed
        && earlier.still_holds(&root)
    {
        remember(earlier.clone());
        return Err(earlier.message.clone().into());
    }
    let snapshot = match snapshot_tree(&root, CAPTURE_TIMEOUT, &|_, _, _| true) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let message = error.to_string();
            if message.contains("limit") || message.contains("timed out") {
                let strikes = earlier.map_or(0, |e| e.strikes) + 1;
                remember(Blocked::new(&root, message, strikes));
            }
            return Err(error);
        }
    };
    if let Some(last) = existing.last()
        && last.tree_sha == snapshot.tree_sha
        && read_record(&root, &last.commit_sha)?.as_ref() == Some(&snapshot.record)
    {
        // Nothing changed since: move its time to now, so /undo list names the request
        // about to run and not an earlier one that changed nothing.
        let commit = make_commit(&root, &snapshot, "Typo turn checkpoint", at)?;
        // Only its time would change, so a lock left on it does not matter.
        match update_ref(&root, &last.reference, &commit) {
            Err(error) if !is_locked(&error) => return Err(error),
            _ => return Ok(None),
        }
    }
    let commit = make_commit(&root, &snapshot, "Typo turn checkpoint", at)?;
    let mut passed = 0;
    while let Err(error) = update_ref(&root, &reference, &commit) {
        // A Git that was killed leaves its lock behind for good: take the next number.
        if chosen || passed == 100 || !is_locked(&error) {
            return Err(error);
        }
        passed += 1;
        seq = seq.saturating_add(1);
        reference = format!("{PREFIX}/{session}/{seq:04}");
    }
    let excess = (existing.len() + 1).saturating_sub(MAX_PER_SESSION);
    for old in &existing[..excess] {
        delete_ref(&root, &old.reference, &old.commit_sha);
    }
    Ok(Some(Checkpoint {
        seq,
        commit_sha: commit,
        tree_sha: snapshot.tree_sha,
        reference,
        created_at: at,
    }))
}

/// Holds a line for each undo from before its first change until its last, under a lock that ends
/// with the process however it ends. Lines nobody locks are an undo that was cut off. The file is
/// emptied, never removed, so that all processes lock the same one. A line with `left` is not an
/// undo: it names a copy that one which ended could not remove, for `remove_left`.
const UNDO_LOG: &str = "typo-undo";

struct UndoLog {
    file: fs::File,
    lines: String,
    /// The lock, where the disk that holds the log has none.
    _elsewhere: Option<fs::File>,
}

/// The log of `root`, locked; `None` while another Typo is changing files.
fn undo_log(root: &Path, create: bool) -> Result<Option<UndoLog>, Error> {
    let path = match private_dir(root) {
        Some(dir) => dir,
        // Without asking Git: this runs at every start.
        None if root.join(".git").is_dir() => root.join(".git"),
        None => {
            let link = fs::read_to_string(root.join(".git"))?;
            root.join(link.strip_prefix("gitdir:").ok_or("Git returned an invalid directory")?.trim())
        }
    }
    .join(UNDO_LOG);
    let mut file = open_log(&path, create)?;
    let elsewhere = match file.try_lock() {
        Ok(()) => None,
        Err(fs::TryLockError::WouldBlock) => return Ok(None),
        Err(fs::TryLockError::Error(_)) => match lock_elsewhere(root)? {
            None => return Ok(None),
            lock => lock,
        },
    };
    let mut lines = Vec::new();
    file.read_to_end(&mut lines)?;
    Ok(Some(UndoLog { file, lines: String::from_utf8_lossy(&lines).into_owned(), _elsewhere: elsewhere }))
}

fn open_log(path: &Path, create: bool) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(create);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// For a project on a disk without locks, such as some network and FUSE ones: a lock with the
/// project's name in the temporary folder, which two Typos with different own folders share, or
/// else in Typo's own. Every Typo tries them in the same order. `None` while another has it. Without any lock two undos could mix, so that is an error.
fn lock_elsewhere(root: &Path) -> Result<Option<fs::File>, Error> {
    let own = private_path(root)?;
    if let Some(base) = own.parent() {
        let _ = fs::create_dir_all(base);
    }
    let name = own.file_name().unwrap_or_default().to_string_lossy();
    for path in [std::env::temp_dir().join(format!("typo-undo-{name}.lock")), own.with_extension("lock")] {
        let Ok(file) = open_log(&path, true) else { continue };
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(_)) => {}
        }
    }
    Err("Typo could not make sure that no other undo runs in this folder: no disk here can lock a file.".into())
}

/// Everything written so far is on the disk, also after a power loss.
fn flush(log: &fs::File) -> Result<(), Error> {
    #[cfg(unix)]
    rustix::fs::sync();
    Ok(log.sync_all()?)
}

/// The lines of undos: not those that only name a copy to remove.
fn undo_lines(lines: &str) -> impl Iterator<Item = &str> {
    lines.lines().filter(|line| !line.trim().is_empty() && !json::parse(line).is_ok_and(|line| line["left"].is_string()))
}

/// Remove the copies that `lines` name for undos that ended. Returns the lines of those that
/// another program still keeps, as one can on Windows.
fn remove_left(root: &Path, lines: &str) -> Vec<String> {
    lines.lines().filter(|text| {
        let Ok(line) = json::parse(text) else { return false };
        let (Some(path), Some(oid)) = (line["left"].as_str(), line["oid"].as_str()) else { return false };
        // Never a file of another name, nor one that was changed since: that is an edit.
        is_temp(path) && match oid_of(root, &root.join(path)) {
            Some(now) => now == oid && remove_regular_file(root, Path::new(path)).is_err(),
            None => fs::symlink_metadata(root.join(path)).is_ok(),
        }
    }).map(str::to_owned).collect()
}

/// Take the undo that ended out of the log, which keeps its first `earlier` bytes, or when all is
/// settled none. The copies it could not remove are noted there instead, so that a later start
/// removes them, and tried for a moment more. Returns the names of those that stay.
fn end_undo(root: &Path, log: &UndoLog, earlier: Option<u64>, stuck: Vec<String>) -> Result<Vec<String>, Error> {
    // What stays in the log needs no second line.
    let older = if earlier.is_none() { remove_left(root, &log.lines) } else { Vec::new() };
    let note = |left: &[String]| -> Result<(), Error> {
        let kept: String = older.iter().chain(left).map(|line| format!("\n{line}\n")).collect();
        log.file.set_len(earlier.unwrap_or(0))?;
        (&log.file).seek(io::SeekFrom::End(0))?;
        Ok((&log.file).write_all(kept.as_bytes())?)
    };
    flush(&log.file)?;
    note(&stuck)?;
    let mut left = stuck;
    if !left.is_empty() {
        for _ in 0..20 {
            left = remove_left(root, &left.join("\n"));
            if left.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        note(&left)?;
    }
    Ok(left.iter().filter_map(|line| Some(json::parse(line).ok()?["left"].as_str()?.to_owned())).collect())
}

/// What to say of copies that could not be removed.
pub(crate) fn told_left(left: &[String]) -> String {
    match left {
        [] => String::new(),
        [one] => format!(" Another program keeps {one} open, a copy the undo made. Typo removes it at a later start here or /undo."),
        _ => format!(" Another program keeps copies the undo made open: {}. Typo removes them at a later start here or /undo.", named(left)),
    }
}

/// What the files were before the undo that was cut off: the first one, when taking it back was
/// cut off too.
fn cut_off_ref(root: &Path, lines: &str) -> Option<String> {
    lines
        .lines()
        .filter_map(|line| Some(json::parse(line).ok()?["before"].as_str()?.to_owned()))
        .find(|reference| resolve_ref(root, reference).is_ok())
}

fn unfinished(root: &Path) -> Option<String> {
    cut_off_ref(root, &undo_log(root, false).ok()??.lines)
}

/// The folders as they were before the first undo in the log that changed them.
fn logged_folders(lines: &str) -> Folders {
    let mut folders = Folders::new();
    for line in lines.lines().filter_map(|line| json::parse(line).ok()) {
        for (folder, mode) in line["folders"].entries().filter(|(folder, _)| safe_relative(folder)) {
            folders.entry(folder.to_owned()).or_insert(mode.as_u32());
        }
    }
    folders
}

/// Which files that the undos in the log could change are not as `target` has them, whatever kept
/// them from it. Files that `target` does not cover do not count.
fn left_out(root: &Path, lines: &str, target: &Checkpoint, blobs: &mut Blobs) -> Result<Vec<String>, Error> {
    let record = read_record(root, &target.commit_sha)?.unwrap_or_default();
    let wanted = read_tree_files_from_tree(root, &target.tree_sha)?;
    let mut paths = BTreeSet::new();
    for line in undo_lines(lines) {
        let trees = |line: json::JsonValue| -> Option<_> {
            let before = resolve_ref(root, line["before"].as_str()?).ok()?;
            let skipped = read_record(root, &before).ok()?.unwrap_or_default().skipped;
            Some((skipped, read_tree_files_from_tree(root, &before).ok()?, read_tree_files_from_tree(root, line["to"].as_str()?).ok()?))
        };
        // Damaged, or from an older Typo: it does not say which files that undo could change, so
        // it could be any of them.
        let Some((skipped, before, to)) = json::parse(line).ok().and_then(trees) else {
            paths.extend(wanted.keys().cloned());
            continue;
        };
        paths.extend(before.keys().chain(to.keys())
            .filter(|path| match (before.get(*path), to.get(*path)) {
                (Some(before), Some(to)) => before.oid != to.oid || before.executable != to.executable,
                _ => true,
            })
            .filter(|path| !covers(&skipped, path))
            .cloned());
    }
    let mut left = Vec::new();
    for path in paths {
        let there = root.join(&path);
        let right = covers(&record.skipped, &path) || match wanted.get(&path) {
            Some(entry) => !has_symlink_parent(root, Path::new(&path)) && is_saved(&there, entry, blobs).unwrap_or(false),
            None => record.may_keep(&path) || fs::symlink_metadata(&there).map_or(true, |meta| meta.is_dir()) || !is_listed(&there),
        };
        if !right {
            left.push(path);
        }
    }
    Ok(left)
}

/// Whether the folder holds this very name. Where case does not count, `Name` also opens `name`.
fn is_listed(path: &Path) -> bool {
    path.parent().and_then(|folder| fs::read_dir(folder).ok())
        .is_none_or(|entries| entries.flatten().any(|entry| Some(entry.file_name().as_os_str()) == path.file_name()))
}

/// After going to `target` with an undo that was cut off in the log: which files are still not as
/// they should be. With none, and the files back to before that undo, the folders follow.
fn finish_cut_off(root: &Path, lines: &str, target: &Checkpoint, blobs: &mut Blobs) -> Result<Vec<String>, Error> {
    let left = left_out(root, lines, target, blobs)?;
    if left.is_empty() && cut_off_ref(root, lines).is_some_and(|cut_off| cut_off == target.reference) {
        let folders = logged_folders(lines);
        make_folders(root, &folders)?;
        set_folder_modes(root, &folders)?;
    }
    Ok(left)
}

/// Whether an undo in this folder was cut off, by a kill or a power loss, and not yet settled.
/// Removes the half-written copies it left.
pub(crate) fn cut_off(cwd: &Path) -> bool {
    let Ok(root) = cwd.canonicalize() else { return false };
    // `git init` came after the folder's private copies were made: they are still what counts.
    if private_dir(&root).is_none()
        && let Some(lines) = private_path(&root).ok().and_then(|dir| fs::read(dir.join(UNDO_LOG)).ok())
    {
        let lines = String::from_utf8_lossy(&lines);
        if undo_lines(&lines).next().is_none() {
            remove_left(&root, &lines);
        } else if open_private(&root).is_err() {
            return false;
        }
    }
    let Ok(Some(log)) = undo_log(&root, false) else { return false };
    let left = remove_left(&root, &log.lines);
    if left.is_empty() && !log.lines.trim().is_empty() && undo_lines(&log.lines).next().is_none() {
        let _ = log.file.set_len(0);
    }
    for line in log.lines.lines().filter_map(|line| json::parse(line).ok()) {
        let Some(token) = line["token"].as_str().filter(|token| token.len() == 16) else { continue };
        let folders = line["folders"].entries().map(|(folder, _)| folder).filter(|folder| safe_relative(folder));
        for folder in std::iter::once("").chain(folders) {
            for entry in fs::read_dir(root.join(folder)).into_iter().flatten().flatten() {
                if let Some(name) = entry.file_name().to_str().filter(|name| is_temp_of(name, token))
                    // An edit made at the last moment may be only here.
                    && (!name.ends_with(ASIDE) || is_in_checkpoint(&root, &line, &entry.path()))
                {
                    let _ = remove_regular_file(&root, Path::new(&inside(folder, name)));
                }
            }
        }
    }
    cut_off_ref(&root, &log.lines).is_some()
}

/// Go on with the files as they are now after the undo that was cut off with `reference`.
pub(crate) fn keep_files(cwd: &Path, reference: &str) -> Result<(), Error> {
    let root = repo_root(cwd)?;
    if let Some(log) = undo_log(&root, false)?
        && cut_off_ref(&root, &log.lines).as_deref() == Some(reference)
    {
        end_undo(&root, &log, None, Vec::new())?;
    }
    Ok(())
}

/// Sixteen characters that only the files of one undo carry in their names.
fn new_token() -> Result<String, Error> {
    let mut bytes = [0; 8];
    getrandom::getrandom(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.map(|byte| format!("{byte:02x}")).concat())
}

fn temp_name(token: &str, number: u64) -> String {
    format!(".typo-restore-{token}-{number}.tmp")
}

/// Ends the name of a file that `swap` moved aside.
const ASIDE: &str = ".old.tmp";

fn oid_of(root: &Path, path: &Path) -> Option<String> {
    // From `root`, where Git runs: on Windows it cannot open the long form of a whole path.
    let path = path.strip_prefix(root).unwrap_or(path);
    let args = ["hash-object", "--no-filters", "--", &path.to_string_lossy()].map(str::to_owned);
    let oid = run_git(root, &args, &[], None, Duration::from_secs(10)).ok()?;
    Some(String::from_utf8_lossy(&oid).trim().to_owned())
}

/// Whether a checkpoint that the undo of this log line went from or to holds the content of this
/// file. That Git has it is not enough: it drops what no checkpoint holds.
fn is_in_checkpoint(root: &Path, line: &json::JsonValue, path: &Path) -> bool {
    let Some(oid) = oid_of(root, path) else { return false };
    let before = line["before"].as_str().and_then(|before| resolve_ref(root, before).ok());
    before.iter().map(String::as_str).chain(line["to"].as_str())
        .any(|tree| read_tree_files_from_tree(root, tree).is_ok_and(|files| files.values().any(|file| file.oid == oid)))
}

fn is_temp_of(name: &str, token: &str) -> bool {
    name.strip_prefix(".typo-restore-")
        .and_then(|name| name.strip_prefix(token)?.strip_prefix('-')?.strip_suffix(".tmp"))
        .map(|number| number.strip_suffix(".old").unwrap_or(number))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether an undo gave the file its name.
fn is_temp(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_prefix(".typo-restore-").and_then(|name| name.get(..16)).is_some_and(|token| is_temp_of(name, token))
}

/// The path of `name` in `folder`, both as Git writes them, on Windows too.
fn inside(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

/// Size and times of a converted file, to see that it is the one already saved.
type Stamp = (u64, Option<SystemTime>, i64);
/// Objects already holding the bytes of a file, so a clean converted file is read once a run and
/// a restore does not read again what its preview read.
static RAW: LazyLock<Mutex<HashMap<PathBuf, (Stamp, String)>>> = LazyLock::new(Default::default);

fn stamp(metadata: &fs::Metadata) -> Stamp {
    #[cfg(unix)]
    let changed = std::os::unix::fs::MetadataExt::ctime_nsec(metadata)
        + 1_000_000_000 * std::os::unix::fs::MetadataExt::ctime(metadata);
    #[cfg(not(unix))]
    let changed = 0;
    (metadata.len(), metadata.modified().ok(), changed)
}

/// A project too big or slow to save is not tried again on every message.
static BLOCKED: LazyLock<Mutex<HashMap<(PathBuf, String), Blocked>>> =
    LazyLock::new(Default::default);
/// How long the check for a change may hold up a message.
const RECHECK_TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Clone)]
struct Blocked {
    message: String,
    strikes: u32,
    allowed: u32,
    cause: Cause,
}

#[derive(Clone)]
enum Cause {
    /// One file is over the size limit.
    File(String),
    /// Too many files, bytes or seconds: worth another try after a commit, or
    /// once fewer files are changed.
    Project { head: String, changed: usize },
}

impl Blocked {
    fn new(root: &Path, message: String, strikes: u32) -> Self {
        // A slow first run is often a cold disk cache, so time gets one retry.
        let slow = message.contains("time limit") || message.contains("timed out");
        let cause = match message.split_once("size limit: ") {
            Some((_, path)) => Cause::File(path.to_owned()),
            None => {
                let (head, changed) = project_state(root);
                Cause::Project {
                    head,
                    changed: changed.unwrap_or(0),
                }
            }
        };
        Self {
            message,
            strikes,
            allowed: if slow { 2 } else { 1 },
            cause,
        }
    }

    fn still_holds(&self, root: &Path) -> bool {
        match &self.cause {
            Cause::File(path) => fs::symlink_metadata(root.join(path))
                .is_ok_and(|meta| meta.len() > MAX_FILE_BYTES),
            Cause::Project { head, changed } => {
                let (now_head, now_changed) = project_state(root);
                now_head == *head && now_changed.is_none_or(|count| count >= *changed)
            }
        }
    }
}

/// HEAD and the number of changed files, or `None` when counting is too slow.
fn project_state(root: &Path) -> (String, Option<usize>) {
    let head = resolve_head(root).unwrap_or_default();
    let changed = run_git(
        root,
        &[
            "status".into(),
            "--porcelain=v1".into(),
            "-z".into(),
            "--untracked-files=all".into(),
        ],
        &[],
        None,
        RECHECK_TIMEOUT,
    )
    .ok()
    .map(|out| out.split(|b| *b == 0).filter(|r| !r.is_empty()).count());
    (head, changed)
}

fn resolve_head(root: &Path) -> Option<String> {
    run_git(
        root,
        &["rev-parse".into(), "--verify".into(), "HEAD".into()],
        &[],
        None,
        Duration::from_secs(2),
    )
    .ok()
    .and_then(|s| String::from_utf8(s).ok())
    .map(|s| s.trim().to_owned())
    .filter(|s| valid_oid(s))
}

pub(crate) fn list(cwd: &Path, session_id: &str) -> Result<Vec<Checkpoint>, Error> {
    Ok(readable(cwd, session_id)?.0)
}

/// The checkpoints Git can still read, and the highest number any has.
fn readable(cwd: &Path, session_id: &str) -> Result<(Vec<Checkpoint>, u32), Error> {
    let root = repo_root(cwd)?;
    let session = safe_session(session_id);
    let prefix = format!("{PREFIX}/{session}/");
    let output = run_git(
        &root,
        &[
            "for-each-ref".into(),
            "--sort=refname".into(),
            "--format=%(refname) %(objectname)".into(),
            prefix.clone().into(),
        ],
        &[],
        None,
        Duration::from_secs(2),
    )?;
    let mut refs = Vec::new();
    for line in String::from_utf8_lossy(&output).lines() {
        let Some((reference, sha)) = line.split_once(' ') else {
            continue;
        };
        let Some(seq) = reference
            .strip_prefix(&prefix)
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if reference != format!("{prefix}{seq:04}") {
            continue;
        }
        if valid_oid(sha) {
            refs.push((seq, reference.to_owned(), sha.to_owned()));
        }
    }
    let highest = refs.iter().map(|(seq, _, _)| *seq).max().unwrap_or(0);
    if refs.is_empty() {
        return Ok((Vec::new(), highest));
    }
    let log = |shas: &[&(u32, String, String)]| {
        let mut args = vec![
            "log".into(),
            "--no-walk=unsorted".into(),
            "--format=%H %T %ct".into(),
        ];
        args.extend(shas.iter().map(|(_, _, sha)| sha.clone()));
        run_git(&root, &args, &[], None, Duration::from_secs(2))
    };
    // One damaged commit fails them all: then ask for each and leave that one out.
    let commits = log(&refs.iter().collect::<Vec<_>>()).or_else(|error| {
        let each: Vec<u8> = refs.iter().filter_map(|one| log(&[one]).ok()).flatten().collect();
        // All of them damaged is no reason to stop saving new ones; a Git too slow to say is.
        if each.is_empty() && error.to_string().contains("timed out") { Err(error) } else { Ok(each) }
    })?;
    let mut metadata = BTreeMap::new();
    for line in String::from_utf8_lossy(&commits).lines() {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() == 3 && valid_oid(fields[0]) && valid_oid(fields[1]) {
            metadata.insert(
                fields[0].to_owned(),
                (fields[1].to_owned(), fields[2].parse::<i64>().unwrap_or(0)),
            );
        }
    }
    let mut entries = refs
        .into_iter()
        .filter_map(|(seq, reference, sha)| {
            let (tree_sha, created_at) = metadata.get(&sha)?.clone();
            Some(Checkpoint {
                seq,
                commit_sha: sha,
                tree_sha,
                reference,
                created_at,
            })
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|item| item.seq);
    Ok((entries, highest))
}

/// The number that stands for the files the last undo replaced; the one before it is this plus one, and so on.
pub(crate) const BEFORE_LAST_UNDO: u32 = 1 << 31;

/// What each undo replaced, newest first, saved by `restore` under `pre-undo-*`. One that was cut
/// off comes before all, also when another session made it.
pub(crate) fn recoveries(cwd: &Path, session_id: &str) -> Result<Vec<Checkpoint>, Error> {
    let root = repo_root(cwd)?;
    let cut_off = unfinished(&root);
    let output = run_git(
        &root,
        &[
            "for-each-ref".into(),
            "--sort=-refname".into(),
            "--format=%(refname) %(objectname) %(tree) %(committerdate:unix)".into(),
            format!("{PREFIX}/{}/pre-undo-*", safe_session(session_id)).into(),
        ]
        .into_iter()
        .chain(cut_off.clone())
        .collect::<Vec<_>>(),
        &[],
        None,
        Duration::from_secs(2),
    )?;
    let output = String::from_utf8_lossy(&output);
    let mut found: Vec<_> = output
        .lines()
        .filter_map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
            [reference, commit, tree, time] if valid_oid(commit) && valid_oid(tree) => Some((reference, commit, tree, time)),
            _ => None,
        })
        .collect();
    found.sort_by_key(|(reference, ..)| Some(*reference) != cut_off.as_deref());
    Ok(found
        .into_iter()
        .zip(BEFORE_LAST_UNDO..)
        .map(|((reference, commit, tree, time), seq)| Checkpoint {
            seq,
            commit_sha: commit.to_owned(),
            tree_sha: tree.to_owned(),
            reference: reference.to_owned(),
            created_at: time.parse().unwrap_or(0),
        })
        .collect())
}

/// The first few names, and how many more there are.
pub(crate) fn named(names: &[impl AsRef<str>]) -> String {
    const SHOWN: usize = 10;
    let mut said = names.iter().take(SHOWN).map(|name| name.as_ref()).collect::<Vec<_>>().join(", ");
    if names.len() > SHOWN {
        said.push_str(&format!(", and {} more", names.len() - SHOWN));
    }
    said
}

/// What going to `checkpoint` would change.
pub(crate) fn preview(
    cwd: &Path,
    checkpoint: &Checkpoint,
    watch: Watch,
) -> Result<Option<RestorePreview>, Error> {
    let root = repo_root(cwd)?;
    // The user asked and is waiting: a large turn must not time out here.
    let current = snapshot_against(&root, RESTORE_SNAPSHOT_TIMEOUT, checkpoint, false, watch)?;
    let plan = plan(&root, checkpoint, &current)?;
    let mut stuck = Vec::new();
    if plan.writes.is_empty() && plan.removals.is_empty()
        && let Some(log) = undo_log(&root, false).ok().flatten()
        && cut_off_ref(&root, &log.lines).as_ref() == Some(&checkpoint.reference)
    {
        // It was cut off before its first change, or the files were put back by hand.
        let mut blobs = Blobs { root: &root, running: None, token: String::new(), stuck: Vec::new() };
        stuck = finish_cut_off(&root, &log.lines, checkpoint, &mut blobs).unwrap_or_else(|error| vec![error.to_string()]);
        if stuck.is_empty() {
            log.file.set_len(0)?;
        }
        stuck.retain(|path| !plan.blocked.contains(path));
    }
    if plan.writes.is_empty() && plan.removals.is_empty() && plan.not_covered.is_empty() && plan.blocked.is_empty() && stuck.is_empty() {
        return Ok(None);
    }
    // Said with the rest, but no reason on its own to ask anything.
    let mut not_covered = plan.not_covered.clone();
    not_covered.extend(submodules(&root));
    if private_dir(&root).is_some() {
        let heavy = |path: &&String| {
            path.strip_suffix('/')
                .is_some_and(|dir| HEAVY.contains(&dir.rsplit('/').next().unwrap_or(dir)))
        };
        not_covered.extend(current.record.kept.iter().filter(heavy).cloned());
    }
    let summary = [
        ("Restore", plan.writes.keys().collect::<Vec<_>>()),
        ("Remove", plan.removals.iter().collect()),
        ("Not restored, something else is in the way (move it, then /undo again)", plan.blocked.iter().collect()),
        ("Still not as before the undo that was cut off", stuck.iter().collect()),
        ("Not covered by undo, left as they are", not_covered.iter().collect()),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .map(|(what, names)| format!("{what}: {}", named(&names)))
    .collect::<Vec<_>>()
    .join("\n");
    Ok(Some(RestorePreview {
        files: plan.writes.keys().chain(plan.removals.iter()).cloned().collect(),
        removals: plan.removals.into_iter().collect(),
        checkpoint: checkpoint.clone(),
        current_tree_sha: current.tree_sha,
        summary,
    }))
}

/// The Git submodules of the project, checked out or not, and those inside them, as `dir/`. Undo saves
/// nothing in them. Only their lists of files are read.
pub(crate) fn submodules(cwd: &Path) -> Vec<String> {
    fn within(root: &Path, prefix: &str, found: &mut Vec<String>) {
        let args = ["ls-files", "--stage", "-z"].map(str::to_owned);
        let Ok(files) = run_git(root, &args, &[], None, Duration::from_secs(2)) else {
            return;
        };
        for entry in files.split(|byte| *byte == 0).filter(|entry| entry.starts_with(b"160000 ")) {
            let entry = String::from_utf8_lossy(entry);
            let Some((_, path)) = entry.split_once('\t') else { continue };
            let name = format!("{prefix}{path}/");
            // A conflicted one is listed once for each side.
            if found.contains(&name) {
                continue;
            }
            found.push(name.clone());
            // Without its own `.git`, Git would list this project again.
            let inner = root.join(path);
            if safe_relative(path) && !inner.is_symlink() && inner.join(".git").exists() {
                within(&inner, &name, found);
            }
        }
    }
    let mut found = Vec::new();
    if let Ok(root) = repo_root(cwd)
        && private_dir(&root).is_none()
    {
        within(&root, "", &mut found);
    }
    found.sort();
    found
}

/// How many files restoring each checkpoint would write or remove, for the list to say.
/// One snapshot serves every row. A row the time does not reach says nothing.
pub(crate) fn change_counts(cwd: &Path, checkpoints: &[Checkpoint], watch: Watch) -> Result<Vec<Option<usize>>, Error> {
    let deadline = Instant::now() + COUNT_BUDGET;
    let mut counts = vec![None; checkpoints.len()];
    let Ok((root, current)) = repo_root(cwd).and_then(|root| {
        let current = snapshot_tree(&root, COUNT_BUDGET, watch)?;
        Ok((root, current))
    }) else {
        step(watch, "Comparing", 0, 0)?;
        return Ok(counts);
    };
    for (checkpoint, count) in checkpoints.iter().zip(&mut counts) {
        step(watch, "Comparing", 0, 0)?;
        if Instant::now() >= deadline {
            break;
        }
        // Taking back an undo that created files has to read them, ignored or not.
        let created = checkpoint.seq >= BEFORE_LAST_UNDO
            && read_record(&root, &checkpoint.commit_sha).ok().flatten().is_some_and(|r| !r.created.is_empty());
        let own = created.then(|| snapshot_against(&root, COUNT_BUDGET, checkpoint, false, watch).ok()).flatten();
        *count = plan(&root, checkpoint, own.as_ref().unwrap_or(&current))
            .ok()
            .map(|plan| plan.writes.len() + plan.removals.len());
    }
    Ok(counts)
}

struct Plan {
    /// The pre-undo tree, saved in the recovery commit.
    expected: BTreeMap<String, TreeFile>,
    writes: BTreeMap<String, TreeFile>,
    removals: Vec<String>,
    not_covered: BTreeSet<String>,
    /// Saved files that something else now stands in the way of.
    blocked: BTreeSet<String>,
    /// Permissions of the saved files that not everyone could read.
    modes: BTreeMap<String, u32>,
}

/// Decide every change before making any. A file is left alone when either
/// snapshot lacks its content, or when the checkpoint cannot show that it did
/// not exist then.
fn plan(root: &Path, checkpoint: &Checkpoint, current: &Snapshot) -> Result<Plan, Error> {
    let record = read_record(root, &checkpoint.commit_sha)?;
    let expected = read_tree_files_from_tree(root, &current.tree_sha)?;
    let target = read_tree_files_from_tree(root, &checkpoint.tree_sha)?;
    let mut not_covered = current.record.skipped.clone();
    if let Some(record) = &record {
        not_covered.extend(record.skipped.iter().cloned());
    }
    let skipped = not_covered.clone();
    let mut writes = BTreeMap::new();
    for (path, entry) in &target {
        let previous = expected.get(path);
        if covers(&skipped, path)
            || previous.is_some_and(|p| p.oid == entry.oid && p.executable == entry.executable)
        {
            continue;
        }
        // There now but not saved, such as one ignored now: the recovery commit would not
        // have its content. Git does not always list it, as under a path it tracks as a file.
        if previous.is_none()
            && fs::symlink_metadata(root.join(path)).is_ok_and(|meta| !meta.is_dir())
            && (covers(&current.record.kept, path)
                // A rename that only changes case looks the same on some disks.
                || !expected.keys().any(|old| old.to_lowercase() == path.to_lowercase()))
        {
            not_covered.insert(path.clone());
            continue;
        }
        writes.insert(path.clone(), entry.clone());
    }
    let mut removals = Vec::new();
    for path in expected.keys() {
        if target.contains_key(path) || covers(&skipped, path) {
            continue;
        }
        // It may have existed at the checkpoint without being saved.
        if record.as_ref().is_none_or(|r| r.may_keep(path)) {
            not_covered.insert(path.clone());
        } else {
            removals.push(path.clone());
        }
    }
    // A folder that is a link now is never written through: it is left as it is and named.
    let linked = |path: &str| {
        Path::new(path)
            .ancestors()
            .skip(1)
            .filter(|dir| !dir.as_os_str().is_empty() && root.join(dir).is_symlink())
            .last()
            .map(|dir| dir.to_string_lossy().into_owned())
    };
    let folders: BTreeSet<String> = writes.keys().chain(&not_covered).filter_map(|p| linked(p)).collect();
    for folder in folders {
        let inside = format!("{folder}/");
        writes.retain(|path, _| !path.starts_with(&inside));
        not_covered.retain(|path| *path != folder && !path.starts_with(&inside));
        not_covered.insert(inside);
    }
    // A new file that only a rule being undone ignores is left behind: say which.
    let rules = |path: &String| Path::new(path).file_name().is_some_and(|name| name == ".gitignore");
    if writes.keys().chain(&removals).any(rules)
        && let Some(record) = &record
    {
        not_covered.extend(current.record.kept.difference(&record.kept).cloned());
    }
    let gone: BTreeSet<&str> = removals.iter().map(String::as_str).collect();
    let blocked: BTreeSet<String> = writes.keys().filter(|path| in_the_way(root, path, &gone)).cloned().collect();
    writes.retain(|path, _| !blocked.contains(path));
    Ok(Plan {
        expected,
        writes,
        removals,
        not_covered,
        blocked,
        modes: record.map(|record| record.modes).unwrap_or_default(),
    })
}

/// Whether writing `path` would meet something the removals do not clear away: a file where
/// a folder must be, a link, or a folder that holds something.
fn in_the_way(root: &Path, path: &str, gone: &BTreeSet<&str>) -> bool {
    let file_above = Path::new(path).ancestors().skip(1).any(|dir| {
        !dir.as_os_str().is_empty()
            && !dir.to_str().is_some_and(|dir| gone.contains(dir))
            && fs::symlink_metadata(root.join(dir)).is_ok_and(|meta| !meta.is_dir())
    });
    file_above
        || match fs::symlink_metadata(root.join(path)) {
            Ok(meta) if meta.is_dir() => !only_removed(root, path, gone),
            Ok(meta) => !meta.is_file(),
            Err(_) => false,
        }
}

/// Whether the folder holds nothing but empty folders and files the undo removes.
fn only_removed(root: &Path, folder: &str, gone: &BTreeSet<&str>) -> bool {
    let Ok(mut entries) = fs::read_dir(root.join(folder)) else {
        return false;
    };
    entries.all(|entry| {
        let Ok(entry) = entry else { return false };
        let Some(path) = entry.file_name().to_str().map(|name| format!("{folder}/{name}")) else {
            return false;
        };
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            only_removed(root, &path, gone)
        } else {
            gone.contains(path.as_str())
        }
    })
}

/// Remove `folder` and the folders in it that are empty. `remove_dir` refuses one that holds
/// anything, and links are not followed.
fn remove_empty_folders(folder: &Path) {
    if !fs::symlink_metadata(folder).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        remove_empty_folders(&entry.path());
    }
    let _ = fs::remove_dir(folder);
}

/// Whether `set` names this path or a directory (`dir/`) above it.
fn covers(set: &BTreeSet<String>, path: &str) -> bool {
    set.contains(path) || path.match_indices('/').any(|(at, _)| set.contains(&path[..=at]))
}

/// Go to `checkpoint`, the one a preview showed: its place in the list may be another's by now.
pub(crate) fn restore(
    cwd: &Path,
    session_id: &str,
    checkpoint: &Checkpoint,
    expected_current_tree: &str,
    only: Option<&str>,
    watch: Watch,
) -> Result<RestoreResult, Error> {
    let root = repo_root(cwd)?;
    // A file with the size and times it had at the preview is not read again here: each one that
    // will change is compared with what was saved, byte for byte, before it does.
    let mut current = snapshot_against(&root, RESTORE_SNAPSHOT_TIMEOUT, checkpoint, true, watch)?;
    if current.tree_sha != expected_current_tree {
        return Err(
            "Files changed after the undo preview. Review the changes again before undoing.".into(),
        );
    }
    let mut plan = plan(&root, checkpoint, &current)?;
    if let Some(only) = only {
        plan.writes.retain(|path, _| path == only);
        // Along with what has to go for it to be put back.
        let related = |path: &str| {
            path == only
                || Path::new(path).starts_with(only)
                || Path::new(only).starts_with(path)
        };
        plan.removals.retain(|path| related(path));
    }
    // Check everything up front so an unsafe path stops the undo untouched.
    let mut blobs = Blobs { root: &root, running: None, token: new_token()?, stuck: Vec::new() };
    let changes = plan.removals.len() + plan.writes.len();
    crate::permissions::sharing_credential_store(|| -> Result<(), Error> {
        for (done, path) in plan.removals.iter().chain(plan.writes.keys()).enumerate() {
            step(watch, "Checking", done, changes)?;
            if let Some(expected) = plan.expected.get(path) {
                verify_unchanged_since_preview(&root, path, Some(expected), &mut blobs)
                    .map_err(|error| format!("Undo changed nothing. {error}"))?;
            }
        }
        Ok(())
    })?;
    let Some(mut log) = undo_log(&root, true)? else {
        return Err("Another Typo is undoing changes in this folder. Try again when it is done.".into());
    };
    let earlier = log.file.metadata()?.len();
    // Saved only once nothing stands in the way: the newest such ref is what
    // `/undo back` restores, and a refused undo must not take that over.
    current.record.created = plan.writes.keys().filter(|path| !plan.expected.contains_key(*path)).cloned().collect();
    let modes: BTreeMap<String, u32> = plan
        .expected
        .keys()
        .filter_map(|path| Some((path.clone(), file_mode(&root.join(path))?)))
        .collect();
    // For the files that change, all of the permissions: taking this back gives them again.
    let changed = plan.writes.keys().chain(&plan.removals);
    current.record.modes.extend(changed.filter_map(|path| Some((path.clone(), *modes.get(path)?))));
    let pre_commit = make_commit(&root, &current, "Typo recovery checkpoint before undo", now())?;
    // By the time alone, so that they sort by age also when two processes make them in one second.
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let pre_ref = format!("{PREFIX}/{}/pre-undo-{}-{:08x}", safe_session(session_id), time.as_secs(), time.subsec_nanos());
    create_ref(&root, &pre_ref, &pre_commit)?;
    let folders = folders_now(&root, &plan);
    let mut logged = json::JsonValue::new_object();
    for (folder, mode) in &folders {
        logged[folder.as_str()] = (*mode).into();
    }
    let line = json::object! {before: pre_ref.as_str(), to: checkpoint.tree_sha.as_str(), token: blobs.token.as_str(), folders: logged};
    // After what is there, which stays the state to go back to until an undo ends. The files
    // change only once this and what they were are safe on the disk.
    if let Err(error) = log.file.write_all(format!("\n{}\n", line.dump()).as_bytes()).map_err(Into::into).and_then(|()| flush(&log.file)) {
        let _ = log.file.set_len(earlier);
        delete_ref(&root, &pre_ref, &pre_commit);
        return Err(format!("Undo changed nothing. {error}").into());
    }
    let mut touched = Vec::new();
    let removed = match apply(&root, &plan, checkpoint.seq >= BEFORE_LAST_UNDO, &mut touched, &mut blobs, watch) {
        Ok(removed) => removed,
        Err(error) => {
            let error = error.to_string();
            return Err(match roll_back(&root, &plan, &modes, &folders, &touched, &mut blobs, watch) {
                Ok(left) => {
                    let copies = told_left(&end_undo(&root, &log, Some(earlier), std::mem::take(&mut blobs.stuck)).unwrap_or_default());
                    if !left.is_empty() {
                        // How they were is only in the recovery commit now.
                        format!(
                            "{}. Every other file is as it was. Changed while the undo ran, so left alone: {}. /undo back can bring back how they were before the undo.{copies}",
                            if error == STOPPED { "Undo stopped" } else { error.trim_end_matches('.') }, named(&left)
                        )
                    } else {
                        delete_ref(&root, &pre_ref, &pre_commit);
                        match error == STOPPED {
                            true if copies.is_empty() => error,
                            true => format!("Undo stopped. Every file is as it was.{copies}"),
                            false => format!("Undo changed nothing. {error}{copies}"),
                        }
                    }
                }
                Err(failed) => format!(
                    "Undo stopped part way: {} Putting files back also failed: {failed} Every earlier file is in {pre_ref}",
                    if error == STOPPED { "you stopped it." } else { &error }
                ),
            }
            .into());
        }
    };
    // An earlier undo that was cut off is settled only when nothing it could change is left out.
    let missing = finish_cut_off(&root, &log.lines, checkpoint, &mut blobs);
    // One file from another checkpoint does not settle it, even if the others happen to match.
    let another = only.is_some() && cut_off_ref(&root, &log.lines).is_some_and(|cut_off| cut_off != checkpoint.reference);
    let settled = missing.as_ref().is_ok_and(Vec::is_empty) && !another;
    let left = end_undo(&root, &log, (!settled).then_some(earlier), std::mem::take(&mut blobs.stuck)).unwrap_or_default();
    // Only now: an undo that was taken back must not cost the oldest recovery point its place, nor
    // may one that is still needed go.
    if settled {
        let _ = prune_recovery_refs(&root, &safe_session(session_id));
    }
    Ok(RestoreResult {
        restored: checkpoint.clone(),
        settled,
        missing: missing.unwrap_or_else(|error| vec![error.to_string()]),
        pre_undo_ref: pre_ref,
        left,
        written: plan.writes.into_keys().collect(),
        removed,
    })
}

/// Make the changes, stopping only between files. A file joins `touched` once it is changed;
/// one that fails is as it was. `back` is for taking an undo back, which knows all permissions.
fn apply(root: &Path, plan: &Plan, back: bool, touched: &mut Vec<String>, blobs: &mut Blobs, watch: Watch) -> Result<Vec<String>, Error> {
    let mut removed = Vec::new();
    let all = plan.removals.len() + plan.writes.len();
    for (done, path) in plan.removals.iter().enumerate() {
        step(watch, RESTORING, done, all)?;
        let reservation = crate::file_mutation::reserve(&root.join(path))?;
        reservation.wait();
        verify_unchanged_since_preview(root, path, plan.expected.get(path), blobs)?;
        if !swap(root, path, plan.expected.get(path), None, blobs).map_err(|error| format!("{path}: {error}"))? {
            return Err(changed(path));
        }
        touched.push(path.clone());
        removed.push(path.clone());
        remove_empty_parents(root, path);
    }
    for (done, (path, entry)) in plan.writes.iter().enumerate() {
        step(watch, RESTORING, plan.removals.len() + done, all)?;
        let reservation = crate::file_mutation::reserve(&root.join(path))?;
        reservation.wait();
        verify_unchanged_since_preview(root, path, plan.expected.get(path), blobs)?;
        let target = root.join(path);
        // A folder left empty where the file was, such as after a module became a package.
        remove_empty_folders(&target);
        // A file that is there keeps its own permissions; one that is gone gets the saved ones.
        let mode = plan.modes.get(path).copied().filter(|_| back || file_mode(&target).is_none());
        if !write_project_file(root, path, entry, mode, plan.expected.get(path), blobs).map_err(|error| format!("{path}: {error}"))? {
            return Err(changed(path));
        }
        touched.push(path.clone());
    }
    Ok(removed)
}

fn changed(path: &str) -> Error {
    format!("File changed after undo preview: {path}").into()
}

/// The folders, inside `root` and named as Git does, that `apply` can make or remove: their
/// permissions, or `None` for one that is not there.
type Folders = BTreeMap<String, Option<u32>>;

fn folders_now(root: &Path, plan: &Plan) -> Folders {
    fn mode(path: &Path) -> Option<u32> {
        // Without Unix permissions, any number says that it is there.
        fs::symlink_metadata(path).ok().filter(|meta| meta.is_dir()).map(|_| file_mode(path).unwrap_or(0o755))
    }
    fn within(root: &Path, folder: &str, found: &mut Folders) {
        let Some(now) = mode(&root.join(folder)) else { return };
        found.insert(folder.to_owned(), Some(now));
        for entry in fs::read_dir(root.join(folder)).into_iter().flatten().flatten() {
            if let Some(name) = entry.file_name().to_str() {
                within(root, &inside(folder, name), found);
            }
        }
    }
    let mut found = Folders::new();
    for path in plan.removals.iter().chain(plan.writes.keys()) {
        for (at, _) in path.rmatch_indices('/') {
            let folder = &path[..at];
            if found.contains_key(folder) {
                break;
            }
            found.insert(folder.to_owned(), mode(&root.join(folder)));
        }
    }
    for path in plan.writes.keys() {
        within(root, path, &mut found);
    }
    found
}

/// Leave `folders` as they are listed, apart from their permissions.
fn make_folders(root: &Path, folders: &Folders) -> Result<(), Error> {
    // Inner folders come after the ones that hold them.
    for (folder, _) in folders.iter().rev().filter(|(_, was)| was.is_none()) {
        // Refuses one that holds anything, and one that was never made is not there.
        let _ = fs::remove_dir(root.join(folder));
    }
    let mut failed = Ok(());
    for (folder, _) in folders.iter().filter(|(_, was)| was.is_some()) {
        failed = failed.and(ensure_safe_parent(root, Path::new(&inside(folder, "file"))).map(drop));
    }
    failed
}

/// Last, as some of them may forbid changes inside.
fn set_folder_modes(root: &Path, folders: &Folders) -> Result<(), Error> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut failed = Ok(());
    #[cfg(unix)]
    for (folder, was) in folders.iter().rev() {
        use std::os::unix::fs::PermissionsExt;
        let path = root.join(folder);
        if let Some(was) = *was
            && fs::symlink_metadata(&path).is_ok_and(|now| now.is_dir())
            && file_mode(&path) != Some(was)
        {
            failed = failed.and(fs::set_permissions(&path, fs::Permissions::from_mode(was)).map_err(Into::into));
        }
    }
    #[cfg(not(unix))]
    let _ = (root, folders);
    failed
}

/// Return every file `apply` touched to its recovery commit content, and the folders around them
/// to what they were. A file changed since `apply` wrote or removed it is left alone, and named in
/// the answer.
fn roll_back(
    root: &Path,
    plan: &Plan,
    modes: &BTreeMap<String, u32>,
    folders: &Folders,
    touched: &[String],
    blobs: &mut Blobs,
    watch: Watch,
) -> Result<Vec<String>, Error> {
    // Newest change first, so that what was written makes room for what was removed, and
    // on past a failure, so that one file does not keep the others from coming back.
    let mut failed = Ok(());
    let mut left: Vec<String> = Vec::new();
    for path in touched.iter().filter(|path| !plan.expected.contains_key(*path)) {
        match swap(root, path, plan.writes.get(path), None, blobs) {
            Ok(true) => {}
            Ok(false) => left.push(path.clone()),
            Err(error) => failed = failed.and(Err(error)),
        }
    }
    // Nothing goes back below a file that was left.
    let below = |left: &[String], path: &str| left.iter().any(|file| path.strip_prefix(file.as_str()).is_some_and(|rest| rest.starts_with('/')));
    let mut free = folders.clone();
    free.retain(|folder, _| !left.contains(folder) && !below(&left, folder));
    failed = failed.and(make_folders(root, &free));
    for (done, path) in touched.iter().rev().enumerate() {
        watch(PUTTING_BACK, done, touched.len());
        let Some(entry) = plan.expected.get(path) else { continue };
        let was = plan.writes.get(path);
        let untouched = was.is_some() || fs::symlink_metadata(root.join(path)).is_err();
        let done = match untouched && !below(&left, path) {
            true => write_project_file(root, path, entry, modes.get(path).copied(), was, blobs),
            false => Ok(false),
        };
        match done {
            Ok(true) => {}
            Ok(false) => left.push(path.clone()),
            Err(error) => failed = failed.and(Err(error)),
        }
    }
    failed = failed.and(set_folder_modes(root, &free));
    left.sort();
    failed.map(|()| left)
}

/// Put `new` where `was` stands, or nothing. What stands there is moved aside first and compared
/// only then, so that an edit made at the last moment is seen. `false`: it is not `was`, and is
/// left as it is.
fn swap(root: &Path, relative: &str, was: Option<&TreeFile>, new: Option<&Path>, blobs: &mut Blobs) -> Result<bool, Error> {
    let target = root.join(relative);
    let place = |from: &Path| match crate::resources::rename_without_replacing(from, &target) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    };
    let Some(was) = was else {
        return Ok(new.map_or(Ok(true), place)?);
    };
    if has_symlink_parent(root, Path::new(relative)) {
        return Ok(false);
    }
    // Nobody can guess that name from another one, so nothing has it, and this can be done in one
    // step on every disk.
    let mut number = [0; 8];
    getrandom::getrandom(&mut number).map_err(|error| error.to_string())?;
    let aside = target.with_file_name(temp_name(&blobs.token, u64::from_le_bytes(number)).replace(".tmp", ASIDE));
    match fs::rename(&target, &aside) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        moved => moved?,
    }
    // Compared before anything takes its place: whatever is saved there meanwhile stays.
    let done = match is_saved(&aside, was, blobs) {
        Ok(true) => new.map_or(Ok(true), place).map_err(Into::into),
        other => other,
    };
    if matches!(done, Ok(true)) {
        // Saved in the project's checkpoints, so nothing is lost with it.
        blobs.discard(relative, &aside, &was.oid);
    } else if crate::resources::rename_without_replacing(&aside, &target).is_err() {
        return Err(format!("it changed meanwhile. The version from before that is now in {}", aside.display()).into());
    }
    done
}

/// `remove_dir` refuses a directory that still holds anything.
fn remove_empty_parents(root: &Path, relative: &str) {
    for parent in Path::new(relative).ancestors().skip(1) {
        if parent.as_os_str().is_empty() || fs::remove_dir(root.join(parent)).is_err() {
            break;
        }
    }
}

/// Saved file contents, read through one `git cat-file --batch` however many files there are.
/// They come piece by piece: a big file is never held whole.
struct Blobs<'a> {
    root: &'a Path,
    running: Option<Batch>,
    /// In the names of the files this undo puts beside others.
    token: String,
    /// Log lines for those of them that could not be removed, for `end_undo`.
    stuck: Vec<String>,
}

struct Batch {
    child: Child,
    /// Always there until the end.
    asks: Option<ChildStdin>,
    answers: Pieces,
}

impl Drop for Batch {
    fn drop(&mut self) {
        // Without more questions Git ends by itself. On Windows `git` can be a small program that
        // starts the real one, which outlives a kill for a moment and keeps the folder in use.
        self.asks = None;
        for _ in 0..100 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What Git writes, handed over by a thread so that a Git that hangs is noticed.
struct Pieces {
    from: mpsc::Receiver<Vec<u8>>,
    piece: Vec<u8>,
    at: usize,
}

impl BufRead for Pieces {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.at == self.piece.len() {
            self.at = 0;
            self.piece = match self.from.recv_timeout(Duration::from_secs(15)) {
                Ok(piece) => piece,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.piece.clear();
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "Git checkpoint command timed out."));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => Vec::new(),
            };
        }
        Ok(&self.piece[self.at..])
    }
    fn consume(&mut self, count: usize) {
        self.at += count;
    }
}

impl Read for Pieces {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(into)?;
        self.consume(count);
        Ok(count)
    }
}

impl Blobs<'_> {
    /// Remove a copy that this undo put beside `relative` and that holds `oid`.
    fn discard(&mut self, relative: &str, copy: &Path, oid: &str) {
        if let Err(error) = fs::remove_file(copy)
            && error.kind() != io::ErrorKind::NotFound
        {
            let name = copy.file_name().unwrap_or_default().to_string_lossy();
            let left = inside(relative.rsplit_once('/').map_or("", |(folder, _)| folder), &name);
            self.stuck.push(json::object! {left: left, oid: oid}.dump());
        }
    }

    fn start(&self) -> Result<Batch, Error> {
        let mut child = git_command(self.root, &["cat-file".into(), "--batch".into()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Never read, so it must not be able to fill up.
            .stderr(Stdio::null())
            .spawn()?;
        let asks = child.stdin.take().ok_or("Could not ask Git")?;
        let mut output = child.stdout.take().ok_or("Could not read Git output")?;
        let (send, from) = mpsc::sync_channel(4);
        thread::spawn(move || {
            loop {
                let mut piece = vec![0; 32 * 1024];
                match output.read(&mut piece) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Ok(count) if count > 0 => {
                        piece.truncate(count);
                        if send.send(piece).is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        });
        Ok(Batch { child, asks: Some(asks), answers: Pieces { from, piece: Vec::new(), at: 0 } })
    }

    /// Give the content of `oid` to `each`, in order. One question is asked at a time and its
    /// answer read to the end, so neither side can wait for the other.
    fn read(&mut self, oid: &str, mut each: impl FnMut(&[u8]) -> Result<(), Error>) -> Result<(), Error> {
        // Left out after any trouble with Git: the next read then starts a new one.
        let mut batch = match self.running.take() {
            Some(batch) => batch,
            None => self.start()?,
        };
        batch.asks.as_mut().ok_or("Could not ask Git")?.write_all(format!("{oid}\n").as_bytes())?;
        let mut header = Vec::new();
        batch.answers.by_ref().take(200).read_until(b'\n', &mut header)?;
        let header = String::from_utf8_lossy(&header);
        let size = match header.split_whitespace().collect::<Vec<_>>()[..] {
            [name, "blob", size] if name == oid => size.parse::<u64>().ok(),
            _ => None,
        };
        let mut left = size
            .filter(|size| *size <= MAX_FILE_BYTES)
            .ok_or("Git could not read a saved file.")?;
        let mut result = Ok(());
        while left > 0 {
            let piece = batch.answers.fill_buf()?;
            if piece.is_empty() {
                return Err("Git stopped while reading a saved file.".into());
            }
            let count = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            if result.is_ok() {
                result = each(&piece[..count]);
            }
            batch.answers.consume(count);
            left -= count as u64;
        }
        let mut end = [0];
        batch.answers.read_exact(&mut end)?;
        if end != [b'\n'] {
            return Err("Git returned an invalid saved file.".into());
        }
        self.running = Some(batch);
        result
    }
}

struct Snapshot {
    tree_sha: String,
    record: Record,
}
/// Paths a snapshot's tree does not hold. A trailing `/` means a whole directory.
#[derive(Default, PartialEq)]
struct Record {
    /// Changed files that were not saved, such as ones that look secret.
    skipped: BTreeSet<String>,
    /// Ignored files and tracked links. They existed, so undo never removes them.
    kept: BTreeSet<String>,
    /// Permissions of saved files that not everyone may read. Git keeps only the executable bit.
    modes: BTreeMap<String, u32>,
    /// In a recovery commit: files that undo put where none was. Taking it back has to
    /// see them even when they are ignored.
    created: BTreeSet<String>,
}
impl Record {
    /// Whether `path` may have been there without being saved, so that undo leaves it. Not one
    /// that an undo is known to have put there.
    fn may_keep(&self, path: &str) -> bool {
        covers(&self.kept, path) && !self.created.contains(path)
    }
}
#[derive(Clone)]
struct TreeFile {
    oid: String,
    executable: bool,
}

/// The folder holding a `.git`, at or above `cwd`.
fn git_project(cwd: &Path) -> Option<&Path> {
    cwd.ancestors().find(|dir| dir.join(".git").exists())
}

/// Why no checkpoint can be made in this folder, in words for the user.
pub(crate) fn unavailable(cwd: &Path) -> Option<String> {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_owned());
    match git_project(&cwd) {
        Some(project) if project != cwd => {
            return Some("Undo needs Typo started in the top folder of this Git project.".into());
        }
        Some(_) => {}
        None => {
            let home = crate::path_input::home_dir().and_then(|home| home.canonicalize().ok());
            // On Windows the top of a second drive is not above the home folder.
            if cwd.parent().is_none() || home.is_some_and(|home| home.starts_with(&cwd)) {
                return Some("Undo is not available in your home folder, above it, or at the top of a disk. Start Typo in a project folder.".into());
            }
        }
    }
    static GIT: OnceLock<bool> = OnceLock::new();
    let installed = *GIT.get_or_init(|| {
        // Without Apple's developer tools, starting the built-in `git` opens their
        // install window. `xcode-select -p` only answers.
        #[cfg(target_os = "macos")]
        if std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path).map(|dir| dir.join("git")).find(|git| git.is_file())
        }).is_some_and(|git| git == Path::new("/usr/bin/git"))
            && !Command::new("/usr/bin/xcode-select").arg("-p")
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .status().is_ok_and(|status| status.success())
        {
            return false;
        }
        Command::new("git")
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    });
    (!installed).then(|| "Undo needs Git, which is not installed. Install Git, then start Typo again.".into())
}

/// Whether this folder's checkpoints live in a private repository.
pub(crate) fn outside_git(cwd: &Path) -> bool {
    cwd.canonicalize().is_ok_and(|cwd| git_project(&cwd).is_none())
}

fn private_dir(root: &Path) -> Option<PathBuf> {
    PRIVATE.lock().ok()?.get(root).cloned()
}

fn repo_root(cwd: &Path) -> Result<PathBuf, Error> {
    let cwd = cwd.canonicalize()?;
    // `git init` during a session, often by the model, must not lose what is saved already:
    // the private copies stay in use until the next start.
    if git_project(&cwd).is_none() || private_dir(&cwd).is_some() {
        if let Some(reason) = unavailable(&cwd) {
            return Err(reason.into());
        }
        open_private(&cwd)?;
        return Ok(cwd);
    }
    let output = run_git(
        &cwd,
        &["rev-parse".into(), "--show-toplevel".into()],
        &[],
        None,
        Duration::from_secs(2),
    )?;
    let text = std::str::from_utf8(&output)
        .map_err(|_| "Git returned an invalid worktree path")?
        .trim();
    let root = PathBuf::from(text).canonicalize()?;
    if !root.is_dir() {
        return Err("Git worktree is unavailable.".into());
    }
    Ok(root)
}

fn private_base() -> Result<PathBuf, Error> {
    // Unit tests leave the developer's own agent folder alone.
    #[cfg(test)]
    let agent = std::env::temp_dir().join(format!("typo-agent-{}", std::process::id()));
    #[cfg(not(test))]
    let agent = crate::resources::agent_dir()?;
    Ok(agent.join("checkpoints"))
}

fn private_path(root: &Path) -> Result<PathBuf, Error> {
    use sha2::{Digest, Sha256};
    Ok(private_base()?.join(format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()))))
}

/// Create or reopen the private repository of `root`, a canonical folder.
fn open_private(root: &Path) -> Result<(), Error> {
    let base = private_base()?;
    let dir = private_path(root)?;
    if !dir.join("HEAD").exists() {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        remove_unused_private(&base, &dir);
        let args = ["init", "-q", "--bare", "--shared=0600", "--template="].map(str::to_owned);
        let mut args = args.to_vec();
        args.push(dir.to_string_lossy().into_owned());
        run_git(root, &args, &[], None, Duration::from_secs(5))?;
    }
    let mut exclude: String = HEAVY.iter().map(|name| format!("{name}/\n")).collect();
    // Typo's own folder, kept inside this one, must not be saved into itself, and
    // undo must not rewind a conversation.
    if let Some(agent) = base.parent().and_then(|dir| dir.canonicalize().ok())
        && let Ok(inside) = agent.strip_prefix(root)
    {
        if inside.as_os_str().is_empty() {
            exclude.push_str("/checkpoints/\n/sessions/\n");
        } else {
            let literal: String = inside.to_string_lossy().chars().flat_map(|c| {
                matches!(c, '\\' | '[' | ']' | '*' | '?').then_some('\\').into_iter().chain([c])
            }).collect();
            exclude.push_str(&format!("/{literal}/\n"));
        }
    }
    let info = dir.join("info");
    fs::create_dir_all(&info)?;
    fs::write(info.join("exclude"), exclude)?;
    // Its time says when the folder was last used.
    fs::write(dir.join("folder"), root.as_os_str().as_encoded_bytes())?;
    #[cfg(unix)]
    for (path, mode) in [(info.clone(), 0o700), (info.join("exclude"), 0o600), (dir.join("folder"), 0o600)] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    if let Ok(mut private) = PRIVATE.lock() {
        private.insert(root.to_owned(), dir);
    }
    Ok(())
}

/// Delete private repositories of folders not used for a month. Only a directory
/// this module named and marked is removed.
fn remove_unused_private(base: &Path, keep: &Path) {
    for entry in fs::read_dir(base).into_iter().flatten().flatten() {
        let path = entry.path();
        let ours = entry.file_name().to_str().is_some_and(valid_oid);
        let unused = fs::metadata(path.join("folder"))
            .and_then(|meta| meta.modified())
            .is_ok_and(|used| used.elapsed().is_ok_and(|age| age > PRIVATE_KEEP));
        if ours && unused && path != keep {
            let _ = fs::remove_dir_all(path);
        }
    }
}

/// Drop month-old checkpoints of every session and the objects only they held.
/// Failing only leaves them for the next session.
fn expire_private(root: &Path) {
    let args = ["for-each-ref", "--format=%(refname) %(objectname) %(committerdate:unix)", PREFIX].map(str::to_owned);
    let Ok(output) = run_git(root, &args, &[], None, Duration::from_secs(2)) else {
        return;
    };
    let oldest = now() - PRIVATE_KEEP.as_secs() as i64;
    for line in String::from_utf8_lossy(&output).lines() {
        if let [reference, oid, time] = line.split(' ').collect::<Vec<_>>()[..]
            && time.parse::<i64>().is_ok_and(|time| time < oldest)
        {
            delete_ref(root, reference, oid);
        }
    }
    let prune = ["prune", "--expire=1.day.ago"].map(str::to_owned);
    let _ = run_git(root, &prune, &[], None, Duration::from_secs(2));
}

fn snapshot_tree(root: &Path, budget: Duration, watch: Watch) -> Result<Snapshot, Error> {
    snapshot_reading(root, budget, budget / 3, &BTreeSet::new(), false, watch)
}

/// The files as they are, for going back to `target`: what an undo created is read too.
fn snapshot_against(root: &Path, budget: Duration, target: &Checkpoint, previewed: bool, watch: Watch) -> Result<Snapshot, Error> {
    let also = match target.seq >= BEFORE_LAST_UNDO {
        true => read_record(root, &target.commit_sha)?.map(|record| record.created),
        false => None,
    };
    snapshot_reading(root, budget, budget / 3, &also.unwrap_or_default(), previewed, watch)
}

/// `converted_time` is how much of `budget` may pass while clean converted files are still read.
/// `previewed` also takes changed files as already read when their size and times are the same.
fn snapshot_reading(
    root: &Path,
    budget: Duration,
    converted_time: Duration,
    also: &BTreeSet<String>,
    previewed: bool,
    watch: Watch,
) -> Result<Snapshot, Error> {
    let index = temp_index()?;
    let start = Instant::now();
    let deadline = start + budget;
    let env = vec![(
        "GIT_INDEX_FILE".into(),
        index.path.to_string_lossy().into_owned(),
    )];
    crate::permissions::sharing_credential_store(|| {
        reject_configured_content_filters(root, deadline)?;
        let head = match run_git_before(
            root,
            &["rev-parse".into(), "--verify".into(), "HEAD".into()],
            &[],
            None,
            deadline,
        ) {
            Ok(bytes) => Some(
                String::from_utf8(bytes)
                    .map_err(|_| "Git returned an invalid HEAD id")?
                    .trim()
                    .to_owned(),
            ),
            Err(error) if error.to_string().contains("Needed a single revision") => None,
            Err(error) => return Err(error),
        };
        let read_tree = if let Some(head) = head.as_ref() {
            vec!["read-tree".into(), head.clone()]
        } else {
            vec!["read-tree".into(), "--empty".into()]
        };
        run_git_before(root, &read_tree, &env, None, deadline)?;
        let base_output = run_git_before(
            root,
            &["ls-files".into(), "--stage".into(), "-z".into()],
            &env,
            None,
            deadline,
        )?;
        let mut index_entries = parse_index_entries(&base_output)?;
        if index_entries.len() > MAX_FILES {
            return Err("Working tree exceeds checkpoint file count limit.".into());
        }
        let status = run_git_before(
            root,
            &[
                "status".into(),
                "--porcelain=v1".into(),
                "-z".into(),
                "--untracked-files=all".into(),
                "--no-renames".into(),
                "--ignore-submodules=all".into(),
            ],
            &[],
            None,
            deadline,
        )?;
        let mut dirty = parse_status_paths(&status)?;
        let flags = run_git_before(
            root,
            &["ls-files".into(), "-v".into(), "-z".into()],
            &[],
            None,
            deadline,
        )?;
        dirty.extend(parse_flagged_paths(&flags)?);
        // Copies an undo could not remove are not the user's.
        dirty.retain(|path| !is_temp(path) || index_entries.contains_key(path));
        dirty.extend(also.iter().cloned());
        // Git calls a converted file clean, but its HEAD blob is not the bytes on disk.
        // Read after the real changes, and only while there is time for it.
        let mut converted = converted_paths(root, &index_entries, deadline)?;
        converted.retain(|path| !dirty.contains(path));
        // Refuse before reading thousands of files, not after.
        if dirty.len() > MAX_FILES {
            return Err("Working tree exceeds checkpoint file count limit.".into());
        }
        let mut record = Record::default();
        let ignored = run_git_before(
            root,
            &[
                "ls-files".into(),
                "-z".into(),
                "--others".into(),
                "--ignored".into(),
                "--exclude-standard".into(),
                "--directory".into(),
            ],
            &[],
            None,
            deadline,
        )?;
        for path in ignored.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            // A non-UTF-8 name can never match a saved path.
            record.kept.insert(String::from_utf8_lossy(path).into_owned());
        }
        let mut updates = Vec::new();
        // Accepted bytes wait in the private directory to be hashed in one go,
        // so Git stores exactly what was checked.
        let mut staged: Vec<(&str, String, Stamp)> = Vec::new();
        let mut staged_bytes = 0u64;
        for (path, entry) in &index_entries {
            if protected_path(path)
                || !safe_relative(path)
                || !matches!(entry.mode.as_str(), "100644" | "100755")
            {
                append_index_remove(&mut updates, path, &entry.oid);
            }
            // A link or submodule that is there now; a plain file or nothing in its place
            // is undone like any other.
            let meta = fs::symlink_metadata(root.join(path));
            if !matches!(entry.mode.as_str(), "100644" | "100755") {
                if meta.is_ok_and(|meta| meta.is_symlink() || meta.is_dir()) {
                    record.kept.insert(path.clone());
                }
            } else if cfg!(unix) && !dirty.contains(path) && !protected_path(path) && safe_relative(path)
                && let Ok(meta) = meta
                && meta.is_file()
                && is_executable(&meta) != (entry.mode == "100755")
            {
                // Git can be told to ignore this bit and call the file clean.
                let mode = if is_executable(&meta) { "100755" } else { "100644" };
                append_index_update(&mut updates, mode, &entry.oid, path);
            }
        }
        let clean = converted.iter().map(|path| (path, true));
        let to_read = dirty.len() + converted.len();
        for (done, (relative, clean)) in dirty.iter().map(|path| (path, false)).chain(clean).enumerate() {
            step(watch, "Reading", done, to_read)?;
            if Instant::now() >= deadline {
                return Err("Checkpoint operation exceeded its time limit.".into());
            }
            let relative: &str = relative;
            let previous = index_entries.get(relative);
            // A name with a backslash cannot be restored safely: that file alone is left out.
            if protected_path(relative) || !safe_relative(relative) {
                record.skipped.insert(relative.to_owned());
                if let Some(entry) = previous {
                    append_index_remove(&mut updates, relative, &entry.oid);
                }
                continue;
            }
            let path = root.join(relative);
            // Fails for a link that points at itself, or below one.
            let reservation = crate::file_mutation::reserve(&path);
            if let Ok(reservation) = &reservation {
                reservation.wait();
            }
            // One file or folder nobody may read is left out, not the whole project.
            let locked = fs::symlink_metadata(&path)
                .and_then(|meta| if meta.is_file() { fs::File::open(&path).map(drop) } else { Ok(()) })
                .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied);
            if locked || reservation.is_err() {
                record.skipped.insert(relative.to_owned());
                if let Some(entry) = previous {
                    append_index_remove(&mut updates, relative, &entry.oid);
                }
                continue;
            }
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                    metadata
                }
                Ok(metadata) => {
                    // A directory that replaced a tracked file is listed file by
                    // file. `dir/` is a nested repository, which is not saved.
                    if !metadata.is_dir() || relative.ends_with('/') {
                        record.skipped.insert(relative.to_owned());
                    }
                    if let Some(entry) = previous {
                        append_index_remove(&mut updates, relative, &entry.oid);
                    }
                    continue;
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    if let Some(entry) = previous {
                        append_index_remove(&mut updates, relative, &entry.oid);
                    }
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if has_symlink_parent(root, Path::new(relative)) {
                record.skipped.insert(relative.to_owned());
                if let Some(entry) = previous {
                    append_index_remove(&mut updates, relative, &entry.oid);
                }
                continue;
            }
            let stamp = stamp(&metadata);
            if clean || previewed {
                let saved = RAW.lock().ok().and_then(|all| {
                    all.get(&path).filter(|(seen, _)| *seen == stamp).map(|(_, oid)| oid.clone())
                });
                if let Some(oid) = saved {
                    let mode = if is_executable(&metadata) { "100755" } else { "100644" };
                    append_index_update(&mut updates, mode, &oid, relative);
                    continue;
                }
                // A checkout where Git converted everything is too much to read at once.
                // What is left is named, and read before a later message.
                if clean && start.elapsed() >= converted_time {
                    record.skipped.insert(relative.to_owned());
                    if let Some(entry) = previous {
                        append_index_remove(&mut updates, relative, &entry.oid);
                    }
                    continue;
                }
            }
            if metadata.len() > MAX_FILE_BYTES {
                return Err(format!("File exceeds checkpoint size limit: {relative}").into());
            }
            let bytes = read_file(root, relative)?;
            if bytes.len() as u64 != metadata.len() {
                return Err(format!("File changed during checkpoint capture: {relative}").into());
            }
            let text = String::from_utf8_lossy(&bytes);
            if holds_secret(relative, text.as_ref()) {
                record.skipped.insert(relative.to_owned());
                if let Some(entry) = previous {
                    append_index_remove(&mut updates, relative, &entry.oid);
                }
                continue;
            }
            staged_bytes = staged_bytes.saturating_add(bytes.len() as u64);
            if staged_bytes > MAX_TOTAL_BYTES {
                return Err("Working tree exceeds the 512 MiB checkpoint size limit.".into());
            }
            let mode = if is_executable(&metadata) {
                "100755"
            } else {
                "100644"
            };
            let copy = index.dir.join(staged.len().to_string());
            fs::write(&copy, &bytes)?;
            staged.push((mode, relative.to_owned(), stamp));
        }
        // One Git process for many files, allowed the whole remaining budget. Not one for all:
        // between them the user can see how far it is, and stop it.
        const AT_ONCE: usize = 500;
        for (batch, files) in staged.chunks(AT_ONCE).enumerate() {
            let first = batch * AT_ONCE;
            step(watch, "Saving", first, staged.len())?;
            let copies = (first..first + files.len())
                .flat_map(|at| format!("{}\n", index.dir.join(at.to_string()).to_string_lossy()).into_bytes())
                .collect();
            let oids = run_git_limited(
                root,
                &[
                    "hash-object".into(),
                    "-w".into(),
                    "--no-filters".into(),
                    "--stdin-paths".into(),
                ],
                &[],
                Some(copies),
                deadline.saturating_duration_since(Instant::now()),
                MAX_GIT_OUTPUT,
            )?;
            let oids = String::from_utf8_lossy(&oids);
            let oids: Vec<_> = oids.lines().collect();
            if oids.len() != files.len() || !oids.iter().all(|oid| valid_oid(oid)) {
                return Err("Git returned an invalid checkpoint object id.".into());
            }
            let mut saved = RAW.lock().ok();
            for ((mode, relative, stamp), oid) in files.iter().zip(oids) {
                if let Some(saved) = saved.as_mut() {
                    saved.insert(root.join(relative), (*stamp, oid.to_owned()));
                }
                append_index_update(&mut updates, mode, oid, relative);
            }
        }
        if !updates.is_empty() {
            let updates = deduplicate_index_info(&updates)?;
            run_git_before(
                root,
                &[
                    "update-index".into(),
                    "--add".into(),
                    "-z".into(),
                    "--index-info".into(),
                ],
                &env,
                Some(updates),
                deadline,
            )?;
        }
        index_entries = parse_index_entries(&run_git_before(
            root,
            &["ls-files".into(), "--stage".into(), "-z".into()],
            &env,
            None,
            deadline,
        )?)?;
        if index_entries.len() > MAX_FILES {
            return Err("Working tree exceeds checkpoint file count limit.".into());
        }
        let mut object_ids = Vec::with_capacity(index_entries.len());
        for entry in index_entries.values() {
            object_ids.extend_from_slice(entry.oid.as_bytes());
            object_ids.push(b'\n');
        }
        let sizes = run_git_before(
            root,
            &[
                "cat-file".into(),
                "--batch-check=%(objectname) %(objecttype) %(objectsize)".into(),
            ],
            &[],
            Some(object_ids),
            deadline,
        )?;
        let mut total = 0u64;
        for line in sizes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
            let fields = std::str::from_utf8(line)
                .map_err(|_| "Git returned invalid object metadata")?
                .split_whitespace()
                .collect::<Vec<_>>();
            if fields.len() != 3 || fields[1] != "blob" {
                return Err("Checkpoint tree contains an invalid object.".into());
            }
            let size = fields[2]
                .parse::<u64>()
                .map_err(|_| "Git returned an invalid blob size")?;
            if size > MAX_FILE_BYTES {
                return Err("Checkpoint contains a file above the per-file size limit.".into());
            }
            total = total.saturating_add(size);
            if total > MAX_TOTAL_BYTES {
                return Err("Working tree exceeds the 512 MiB checkpoint size limit.".into());
            }
        }
        for path in index_entries.keys() {
            if let Some(mode) = file_mode(&root.join(path))
                && mode & 0o044 != 0o044
            {
                record.modes.insert(path.clone(), mode);
            }
        }
        let tree = run_git_before(root, &["write-tree".into()], &env, None, deadline)?;
        let tree_sha = String::from_utf8_lossy(&tree).trim().to_owned();
        if !valid_oid(&tree_sha) {
            return Err("Git returned an invalid checkpoint tree.".into());
        }
        Ok(Snapshot { tree_sha, record })
    })
}

#[derive(Clone)]
struct IndexFile {
    mode: String,
    oid: String,
}
/// Checkpoints name files in text, so a project with another kind of name has none.
fn utf8_name(bytes: &[u8]) -> Result<&str, Error> {
    std::str::from_utf8(bytes).map_err(|_| {
        let name = crate::interactive::printable(&String::from_utf8_lossy(bytes));
        format!("No undo here: the file name {name:?} is not UTF-8. Rename that file to save checkpoints.").into()
    })
}
fn parse_index_entries(bytes: &[u8]) -> Result<BTreeMap<String, IndexFile>, Error> {
    let mut entries = BTreeMap::new();
    for record in bytes.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .ok_or("Invalid Git index entry")?;
        let header = std::str::from_utf8(&record[..tab]).map_err(|_| "Invalid Git index entry")?;
        let path = utf8_name(&record[tab + 1..])?;
        let mut fields = header.split_whitespace();
        let (Some(mode), Some(oid), Some(stage)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err("Invalid Git index entry".into());
        };
        if stage != "0" || !valid_oid(oid) {
            return Err("Unmerged or invalid index entries cannot be checkpointed.".into());
        }
        entries.insert(
            path.to_owned(),
            IndexFile {
                mode: mode.into(),
                oid: oid.into(),
            },
        );
    }
    Ok(entries)
}
fn parse_status_paths(bytes: &[u8]) -> Result<BTreeSet<String>, Error> {
    let mut paths = BTreeSet::new();
    for record in bytes.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        if record.len() < 4 || record[2] != b' ' {
            return Err("Invalid Git status output.".into());
        }
        if record[0] == b'U'
            || record[1] == b'U'
            || (record[0] == b'A' && record[1] == b'A')
            || (record[0] == b'D' && record[1] == b'D')
        {
            return Err("Unmerged files cannot be checkpointed safely.".into());
        }
        let path = utf8_name(&record[3..])?;
        paths.insert(path.to_owned());
    }
    Ok(paths)
}

/// Tracked files whose bytes on disk can differ from their blob: a different size
/// (line endings, `ident`), or an attribute that rewrites content.
fn converted_paths(
    root: &Path,
    entries: &BTreeMap<String, IndexFile>,
    deadline: Instant,
) -> Result<BTreeSet<String>, Error> {
    let mut paths = BTreeSet::new();
    if entries.is_empty() {
        return Ok(paths);
    }
    let names = entries.keys().flat_map(|path| path.bytes().chain([0])).collect();
    let attributes = run_git_before(
        root,
        &["check-attr", "-z", "--stdin", "filter", "ident", "working-tree-encoding"].map(str::to_owned),
        &[],
        Some(names),
        deadline,
    )?;
    let mut fields = attributes.split(|b| *b == 0);
    while let (Some(path), Some(_), Some(value)) = (fields.next(), fields.next(), fields.next()) {
        if !matches!(value, b"unspecified" | b"unset") {
            paths.insert(String::from_utf8_lossy(path).into_owned());
        }
    }
    // Line endings always change the size. `core.autocrlf` cannot be asked about, because
    // global settings are kept from these Git commands, and reading every file to compare
    // endings is too slow for a large project.
    let files: Vec<_> = entries
        .iter()
        .filter(|(_, entry)| matches!(entry.mode.as_str(), "100644" | "100755"))
        .collect();
    let ids = files.iter().flat_map(|(_, entry)| entry.oid.bytes().chain([b'\n'])).collect();
    let sizes = run_git_before(
        root,
        &["cat-file", "--batch-check=%(objectsize)"].map(str::to_owned),
        &[],
        Some(ids),
        deadline,
    )?;
    for ((path, _), size) in files.iter().zip(sizes.split(|b| *b == b'\n')) {
        let size = std::str::from_utf8(size).ok().and_then(|size| size.parse::<u64>().ok());
        if let Some(size) = size
            && fs::symlink_metadata(root.join(path)).is_ok_and(|meta| meta.is_file() && meta.len() != size)
        {
            paths.insert((*path).clone());
        }
    }
    Ok(paths)
}

fn reject_configured_content_filters(root: &Path, deadline: Instant) -> Result<(), Error> {
    let keys = run_git_before(
        root,
        &[
            "config".into(),
            "--null".into(),
            "--name-only".into(),
            "--local".into(),
            "--list".into(),
        ],
        &[],
        None,
        deadline,
    )?;
    for key in keys.split(|byte| *byte == 0).filter(|key| !key.is_empty()) {
        let key = std::str::from_utf8(key).map_err(|_| "Invalid local Git configuration key")?;
        let key = key.to_ascii_lowercase();
        if key.starts_with("filter.") && (key.ends_with(".clean") || key.ends_with(".process")) {
            return Err("Checkpoint capture is disabled because this project configures a Git content filter.".into());
        }
    }
    Ok(())
}
fn parse_flagged_paths(bytes: &[u8]) -> Result<BTreeSet<String>, Error> {
    let mut paths = BTreeSet::new();
    for record in bytes.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        if record.len() < 3 || record[1] != b' ' {
            return Err("Invalid Git index flag output.".into());
        }
        let flag = record[0];
        if flag.is_ascii_lowercase() || matches!(flag, b'S' | b's') {
            let path = std::str::from_utf8(&record[2..])
                .map_err(|_| "Project contains a non-UTF8 flagged path")?;
            paths.insert(path.to_owned());
        }
    }
    Ok(paths)
}
fn append_index_remove(output: &mut Vec<u8>, path: &str, previous_oid: &str) {
    output.extend_from_slice(format!("0 {previous_oid} 0\t{path}\0").as_bytes());
}
fn append_index_update(output: &mut Vec<u8>, mode: &str, oid: &str, path: &str) {
    output.extend_from_slice(format!("{mode} {oid} 0\t{path}\0").as_bytes());
}
fn deduplicate_index_info(input: &[u8]) -> Result<Vec<u8>, Error> {
    let mut latest = BTreeMap::<String, Vec<u8>>::new();
    for record in input.split(|b| *b == 0).filter(|record| !record.is_empty()) {
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .ok_or("Invalid temporary index update")?;
        let path =
            std::str::from_utf8(&record[tab + 1..]).map_err(|_| "Changed path is not UTF-8")?;
        latest.insert(path.to_owned(), record.to_vec());
    }
    let mut output = Vec::new();
    for record in latest.into_values() {
        output.extend_from_slice(&record);
        output.push(0);
    }
    Ok(output)
}

fn read_record(root: &Path, commit: &str) -> Result<Option<Record>, Error> {
    let output = run_git(
        root,
        &["cat-file".into(), "commit".into(), commit.into()],
        &[],
        None,
        Duration::from_secs(5),
    )?;
    let text = String::from_utf8_lossy(&output);
    let Some(line) = text.lines().find_map(|line| line.strip_prefix(RECORD)) else {
        return Ok(None);
    };
    let value = json::parse(line)?;
    let set = |name: &str| {
        value[name]
            .members()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect()
    };
    Ok(Some(Record {
        skipped: set("skipped"),
        kept: set("kept"),
        created: set("created"),
        modes: value["modes"]
            .entries()
            .filter_map(|(path, mode)| Some((path.to_owned(), mode.as_u32()?)))
            .collect(),
    }))
}

fn make_commit(root: &Path, snapshot: &Snapshot, title: &str, at: i64) -> Result<String, Error> {
    let head = resolve_head(root);
    let mut args = vec![
        "-c".into(),
        "commit.gpgsign=false".into(),
        "commit-tree".into(),
        snapshot.tree_sha.clone(),
        "-F".into(),
        "-".into(),
    ];
    if let Some(head) = head {
        args.extend(["-p".into(), head]);
    }
    let env = vec![
        ("GIT_AUTHOR_NAME".into(), "Typo Checkpoints".into()),
        ("GIT_AUTHOR_EMAIL".into(), "checkpoints@typo.invalid".into()),
        (
            "GIT_COMMITTER_NAME".into(),
            "Typo Checkpoints".into(),
        ),
        (
            "GIT_COMMITTER_EMAIL".into(),
            "checkpoints@typo.invalid".into(),
        ),
        ("GIT_COMMITTER_DATE".into(), format!("@{at} +0000").into()),
    ];
    let paths = |set: &BTreeSet<String>| set.iter().cloned().collect::<Vec<_>>();
    let mut modes = json::JsonValue::new_object();
    for (path, mode) in &snapshot.record.modes {
        modes[path.as_str()] = (*mode).into();
    }
    let record = json::object! {
        skipped: paths(&snapshot.record.skipped),
        kept: paths(&snapshot.record.kept),
        modes: modes,
        created: paths(&snapshot.record.created),
    };
    let message = format!("{title}\n\n{RECORD}{}\n", record.dump()).into_bytes();
    let output = run_git(root, &args, &env, Some(message), Duration::from_secs(5))?;
    let sha = String::from_utf8_lossy(&output).trim().to_owned();
    if !valid_oid(&sha) {
        return Err("Could not create checkpoint commit.".into());
    }
    Ok(sha)
}

fn is_locked(error: &Error) -> bool {
    error.to_string().contains("cannot lock ref")
}

/// Refuses a reference that is there: what an undo that was cut off started from may need it.
fn create_ref(root: &Path, reference: &str, oid: &str) -> Result<(), Error> {
    set_ref(root, reference, oid, Some("0".repeat(oid.len())))
}

fn update_ref(root: &Path, reference: &str, oid: &str) -> Result<(), Error> {
    set_ref(root, reference, oid, None)
}

fn set_ref(root: &Path, reference: &str, oid: &str, was: Option<String>) -> Result<(), Error> {
    if !reference.starts_with(&format!("{PREFIX}/")) || reference.contains("..") || !valid_oid(oid)
    {
        return Err("Invalid checkpoint reference.".into());
    }
    run_git(
        root,
        &[
            "update-ref".into(),
            "--no-deref".into(),
            reference.into(),
            oid.into(),
        ]
        .into_iter()
        .chain(was)
        .collect::<Vec<_>>(),
        &[],
        None,
        Duration::from_secs(2),
    )?;
    Ok(())
}

/// A ref that fails to delete only leaves one extra checkpoint behind.
fn delete_ref(root: &Path, reference: &str, oid: &str) {
    let _ = run_git(
        root,
        &[
            "update-ref".into(),
            "--no-deref".into(),
            "-d".into(),
            reference.into(),
            oid.into(),
        ],
        &[],
        None,
        Duration::from_secs(2),
    );
}

/// Recovery ref names start with their time, so name order is age order.
fn prune_recovery_refs(root: &Path, session: &str) -> Result<(), Error> {
    let output = run_git(
        root,
        &[
            "for-each-ref".into(),
            "--sort=refname".into(),
            "--format=%(refname) %(objectname)".into(),
            format!("{PREFIX}/{session}/pre-undo-*"),
        ],
        &[],
        None,
        Duration::from_secs(2),
    )?;
    let text = String::from_utf8_lossy(&output);
    let refs: Vec<_> = text.lines().filter_map(|line| line.split_once(' ')).collect();
    for (reference, oid) in &refs[..refs.len().saturating_sub(MAX_PER_SESSION)] {
        delete_ref(root, reference, oid);
    }
    Ok(())
}

fn resolve_ref(root: &Path, reference: &str) -> Result<String, Error> {
    if !reference.starts_with(&format!("{PREFIX}/")) || reference.contains("..") {
        return Err("Invalid checkpoint reference.".into());
    }
    let output = run_git(
        root,
        &["rev-parse".into(), "--verify".into(), reference.into()],
        &[],
        None,
        Duration::from_secs(2),
    )?;
    let oid = String::from_utf8_lossy(&output).trim().to_owned();
    if !valid_oid(&oid) {
        return Err("Checkpoint ref is invalid.".into());
    }
    Ok(oid)
}

fn read_tree_files_from_tree(root: &Path, oid: &str) -> Result<BTreeMap<String, TreeFile>, Error> {
    let output = run_git(
        root,
        &[
            "ls-tree".into(),
            "-r".into(),
            "-z".into(),
            "--full-tree".into(),
            oid.into(),
        ],
        &[],
        None,
        Duration::from_secs(5),
    )?;
    let mut result = BTreeMap::new();
    for entry in output.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
            continue;
        };
        let header =
            std::str::from_utf8(&entry[..tab]).map_err(|_| "Invalid checkpoint tree entry")?;
        let relative = std::str::from_utf8(&entry[tab + 1..])
            .map_err(|_| "Checkpoint contains a non-UTF8 path")?;
        let mut fields = header.split_whitespace();
        let (Some(mode), Some(kind), Some(oid)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if kind != "blob"
            || !matches!(mode, "100644" | "100755")
            || !safe_relative(relative)
            || protected_path(relative)
        {
            continue;
        }
        result.insert(
            relative.to_owned(),
            TreeFile {
                oid: oid.to_owned(),
                executable: mode == "100755",
            },
        );
        if result.len() > MAX_FILES {
            return Err("Checkpoint contains too many files.".into());
        }
    }
    Ok(result)
}

/// Open a file to compare it with its saved copy. The full check for credential files is slow and
/// is made once: where the content is saved, or here for a file no snapshot had to read.
fn open_to_compare(root: &Path, relative: &str) -> Result<fs::File, Error> {
    let path = root.join(relative);
    if !RAW.lock().is_ok_and(|read| read.contains_key(&path)) {
        return Ok(crate::media_file::open(root, relative, MAX_FILE_BYTES)?.1);
    }
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        fs::File::from(open(&path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW, Mode::empty())?)
    };
    #[cfg(not(unix))]
    let file = fs::File::open(&path)?;
    if !file.metadata()?.is_file() || has_symlink_parent(root, Path::new(relative)) || !crate::permissions::same_open_file(&file, &path) {
        return Err(format!("Restore refused a linked or changed path: {relative}").into());
    }
    Ok(file)
}

/// Whether the file at `path` is what `saved` holds, and may be executed or not as then.
fn is_saved(path: &Path, saved: &TreeFile, blobs: &mut Blobs) -> Result<bool, Error> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Ok(false);
    }
    holds(Box::new(fs::File::open(path)?), &meta, saved, blobs)
}

fn holds(mut file: Box<dyn Read>, meta: &fs::Metadata, saved: &TreeFile, blobs: &mut Blobs) -> Result<bool, Error> {
    let mut same = !cfg!(unix) || is_executable(meta) == saved.executable;
    let mut found = Vec::new();
    blobs.read(&saved.oid, |saved| {
        if same {
            found.resize(saved.len(), 0);
            match file.read_exact(&mut found) {
                Err(error) if error.kind() != io::ErrorKind::UnexpectedEof => return Err(error.into()),
                read => same = read.is_ok() && found == saved,
            }
        }
        Ok(())
    })?;
    Ok(same && file.read(&mut [0])? == 0)
}

fn verify_unchanged_since_preview(
    root: &Path,
    relative: &str,
    expected: Option<&TreeFile>,
    blobs: &mut Blobs,
) -> Result<(), Error> {
    let target = root.join(relative);
    if expected.is_some() && has_symlink_parent(root, Path::new(relative)) {
        return Err(format!("Restore refused a linked or changed path: {relative}").into());
    }
    match expected {
        Some(expected) => {
            let before = fs::symlink_metadata(&target)?;
            // The shared media reader refuses empty files.
            let file: Box<dyn Read> = match before.len() {
                0 => Box::new(io::empty()),
                _ => Box::new(open_to_compare(root, relative)?),
            };
            if !holds(file, &before, expected, blobs)? {
                return Err(changed(relative));
            }
        }
        // The write itself refuses a linked parent and creates a missing one.
        None if fs::symlink_metadata(&target).is_ok_and(|meta| !meta.is_dir()) => {
            return Err(format!("A new file appeared after undo preview: {relative}").into());
        }
        None => {}
    }
    Ok(())
}

fn safe_session(raw: &str) -> String {
    let clean = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(48)
        .collect::<String>();
    if clean == raw && !clean.is_empty() {
        return clean;
    }
    // Ids that differ only in what a ref name cannot hold keep their own checkpoints (FNV-1a).
    let hash = raw.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    format!("{clean}-{hash:08x}")
}
fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.chars().any(|c| c == '\0' || c == '\\')
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}
fn protected_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let parts = lower.split('/').collect::<Vec<_>>();
    parts
        .iter()
        .any(|part| *part == ".env" || *part == ".envrc" || part.starts_with(".env."))
        || parts
            .windows(2)
            .any(|pair| matches!(pair[0], ".typo" | ".pi" | ".free-pi") && matches!(pair[1], "agent" | "timp"))
        || parts
            .iter()
            .any(|part| matches!(*part, "vault" | ".vault" | ".secrets" | ".timp"))
        || parts.iter().any(|part| {
            matches!(
                *part,
                "credentials.json" | "auth.json" | "byo-credentials.json" | "secrets.json"
                    | ".netrc" | "_netrc" | ".pgpass" | ".git-credentials" | "id_rsa" | "id_ecdsa" | "id_ed25519"
            )
        })
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
}
/// Read a project file. The shared media reader refuses empty files.
fn read_file(root: &Path, relative: &str) -> Result<Vec<u8>, Error> {
    if fs::symlink_metadata(root.join(relative))?.len() == 0 {
        return Ok(Vec::new());
    }
    let (_, file) = crate::media_file::open(root, relative, MAX_FILE_BYTES)?;
    crate::media_file::read(file, MAX_FILE_BYTES)
}

/// Whether a changed file looks like it holds a secret. Such content must not be
/// written into Git's object store.
fn holds_secret(path: &str, text: &str) -> bool {
    const CODE: &[&str] = &[
        "c", "cc", "cjs", "cpp", "cs", "dart", "ex", "exs", "go", "h", "hpp", "java", "js", "jsx",
        "kt", "lua", "m", "mjs", "mm", "php", "py", "rb", "rs", "scala", "svelte", "swift", "ts",
        "tsx", "vue",
    ];
    let code = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| CODE.contains(&e.to_ascii_lowercase().as_str()));
    let redacted = if code {
        crate::freepi::ads::redact_secrets_in_code(text)
    } else {
        crate::freepi::ads::redact_secrets(text)
    };
    redacted != text
}
fn has_symlink_parent(root: &Path, relative: &Path) -> bool {
    let mut current = root.to_path_buf();
    let Some(parent) = relative.parent() else {
        return true;
    };
    for part in parent.components() {
        let Component::Normal(name) = part else {
            return true;
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => return true,
            Err(_) => return true,
            _ => {}
        }
    }
    let target = root.join(relative);
    fs::symlink_metadata(target).is_ok_and(|meta| meta.file_type().is_symlink() || !meta.is_file())
}
fn ensure_safe_parent(root: &Path, relative: &Path) -> Result<PathBuf, Error> {
    if !safe_relative(&relative.to_string_lossy()) {
        return Err("Checkpoint path is unsafe.".into());
    }
    let mut parent = root.to_path_buf();
    let count = relative.components().count();
    for (index, part) in relative.components().enumerate() {
        let Component::Normal(name) = part else {
            return Err("Checkpoint path is unsafe.".into());
        };
        parent.push(name);
        if index + 1 < count {
            match fs::symlink_metadata(&parent) {
                Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                    return Err("Restore refused to traverse a linked or blocked directory.".into());
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir(&parent)?
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    if !parent.starts_with(root) {
        return Err("Checkpoint path escapes the project.".into());
    }
    Ok(parent)
}
/// Write `entry` where `was` stands, which `false` says is not there any more: see `swap`.
fn write_project_file(
    root: &Path,
    relative: &str,
    entry: &TreeFile,
    previous_mode: Option<u32>,
    was: Option<&TreeFile>,
    blobs: &mut Blobs,
) -> Result<bool, Error> {
    let executable = entry.executable;
    let target = ensure_safe_parent(root, Path::new(relative))?;
    if fs::symlink_metadata(&target)
        .is_ok_and(|meta| !meta.is_file() || meta.file_type().is_symlink())
    {
        return Err(format!("Restore refused to replace a linked or non-file path: {}. Move it, then /undo again.", relative).into());
    }
    // Git keeps only the executable bit: keep the rest of the file's own mode.
    #[cfg(unix)]
    let mode = match previous_mode.or_else(|| file_mode(&target)) {
        Some(mode) if executable == (mode & 0o111 != 0) => mode,
        Some(mode) if executable => mode | ((mode & 0o444) >> 2),
        Some(mode) => mode & !0o111,
        None if executable => 0o755,
        None => 0o644,
    };
    #[cfg(not(unix))]
    let _ = (executable, previous_mode);
    let parent = target.parent().ok_or("Invalid restore destination")?;
    let temp = parent.join(temp_name(&blobs.token, TEMP_ID.fetch_add(1, Ordering::Relaxed)));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options.open(&temp)?;
    let written = blobs.read(&entry.oid, |piece| Ok(file.write_all(piece)?));
    // The umask narrowed the mode at creation. Set before the file takes its place: once it
    // has, nothing can fail any more.
    #[cfg(unix)]
    let written = written.and_then(|()| {
        use std::os::unix::fs::PermissionsExt;
        Ok(file.set_permissions(fs::Permissions::from_mode(mode))?)
    });
    drop(file);
    if let Err(error) = written {
        let _ = fs::remove_file(temp);
        return Err(error);
    }
    let swapped = swap(root, relative, was, Some(&temp), blobs);
    if !matches!(swapped, Ok(true)) {
        blobs.discard(relative, &temp, &entry.oid);
    }
    swapped
}
fn file_mode(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::symlink_metadata(path)
            .ok()
            .map(|meta| meta.permissions().mode() & 0o7777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

fn remove_regular_file(root: &Path, relative: &Path) -> Result<bool, Error> {
    if !safe_relative(&relative.to_string_lossy()) || has_symlink_parent(root, relative) {
        return Ok(false);
    }
    let target = root.join(relative);
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
            fs::remove_file(target)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}
#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}
fn valid_oid(oid: &str) -> bool {
    (oid.len() == 40 || oid.len() == 64) && oid.bytes().all(|b| b.is_ascii_hexdigit())
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

struct TempIndex {
    dir: PathBuf,
    path: PathBuf,
}
impl Drop for TempIndex {
    fn drop(&mut self) {
        // Private to this snapshot: the index, its lock and the staged copies.
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn temp_index() -> Result<TempIndex, Error> {
    for _ in 0..8 {
        let dir = std::env::temp_dir().join(format!(
            "typo-index-{}-{}",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            match builder.create(&dir) {
                Ok(()) => {
                    return Ok(TempIndex {
                        path: dir.join("index"),
                        dir,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        #[cfg(not(unix))]
        match fs::create_dir(&dir) {
            Ok(()) => {
                return Ok(TempIndex {
                    path: dir.join("index"),
                    dir,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err("Could not allocate a private checkpoint index.".into())
}

fn run_git(
    root: &Path,
    args: &[String],
    extra_env: &[(String, String)],
    input: Option<Vec<u8>>,
    timeout: Duration,
) -> Result<Vec<u8>, Error> {
    run_git_limited(root, args, extra_env, input, timeout, MAX_GIT_OUTPUT)
}

fn run_git_before(
    root: &Path,
    args: &[String],
    extra_env: &[(String, String)],
    input: Option<Vec<u8>>,
    deadline: Instant,
) -> Result<Vec<u8>, Error> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err("Checkpoint operation exceeded its time limit.".into());
    }
    run_git_limited(
        root,
        args,
        extra_env,
        input,
        remaining.min(Duration::from_secs(2)),
        MAX_GIT_OUTPUT,
    )
}

/// The ignore file the user's own settings name. The checkpoint commands do not read those
/// settings, so without this a file ignored that way would be saved and removed like any other.
fn user_excludes(root: &Path) -> Option<String> {
    static FOUND: LazyLock<Mutex<HashMap<PathBuf, Option<String>>>> = LazyLock::new(Default::default);
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    found
        .entry(root.to_owned())
        .or_insert_with(|| {
            let output = Command::new("git")
                .args(["config", "--path", "--get", "core.excludesFile"])
                .current_dir(root)
                .env_remove("GIT_DIR")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())?;
            let path = String::from_utf8(output.stdout).ok()?;
            Some(path.trim_end_matches(['\r', '\n']).to_owned()).filter(|path| !path.is_empty())
        })
        .clone()
}

/// Git in `root`, kept from the user's settings, hooks and environment.
fn git_command(root: &Path, args: &[String]) -> Command {
    let mut command = Command::new("git");
    command.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "-c",
        if cfg!(windows) {
            "core.hooksPath=NUL"
        } else {
            "core.hooksPath=/dev/null"
        },
    ]);
    if let Some(dir) = private_dir(root) {
        let none = if cfg!(windows) { "NUL" } else { "/dev/null" };
        command.arg("--git-dir").arg(dir).arg("--work-tree").arg(root);
        // Git reads the user's ignore and attribute files even without their config.
        for key in ["core.excludesFile", "core.attributesFile"] {
            command.arg("-c").arg(format!("{key}={none}"));
        }
    } else if let Some(excludes) = user_excludes(root) {
        command.arg("-c").arg(format!("core.excludesFile={excludes}"));
    }
    command
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat");
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_EXEC_PATH",
        "GIT_TRACE",
        "GIT_TRACE_SETUP",
        "GIT_TRACE2",
        "GIT_TRACE2_EVENT",
        "GIT_TRACE2_PERF",
        "GIT_AUTHOR_DATE",
        "GIT_COMMITTER_DATE",
    ] {
        command.env_remove(name);
    }
    command
}

fn run_git_limited(
    root: &Path,
    args: &[String],
    extra_env: &[(String, String)],
    input: Option<Vec<u8>>,
    timeout: Duration,
    output_limit: usize,
) -> Result<Vec<u8>, Error> {
    let mut command = git_command(root, args);
    for (key, value) in extra_env {
        command.env(key, value);
    }
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let mut stdout = child.stdout.take().ok_or("Could not read Git output")?;
    let mut stderr = child.stderr.take().ok_or("Could not read Git errors")?;
    let out_thread = thread::spawn(move || read_bounded(&mut stdout, output_limit));
    let err_thread = thread::spawn(move || read_bounded(&mut stderr, 64 * 1024));
    let input_thread = input.and_then(|bytes| {
        child.stdin.take().map(|mut stdin| {
            thread::spawn(move || stdin.write_all(&bytes).map_err(|error| error.to_string()))
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(writer) = input_thread {
                    let _ = writer.join();
                }
                let _ = out_thread.join();
                let _ = err_thread.join();
                return Err(error.into());
            }
        };
        if let Some(status) = status {
            let writer_result =
                input_thread.map(|writer| writer.join().map_err(|_| "Git input writer failed"));
            let output_result = out_thread.join().map_err(|_| "Git output reader failed");
            let error_result = err_thread.join().map_err(|_| "Git error reader failed");
            let output = output_result??;
            let error = error_result??;
            if !status.success() {
                return Err(format!(
                    "Git checkpoint command failed: {}",
                    String::from_utf8_lossy(&error).trim()
                )
                .into());
            }
            if let Some(writer_result) = writer_result {
                writer_result?.map_err(|error| -> Error { error.into() })?;
            }
            return Ok(output);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(writer) = input_thread {
                let _ = writer.join();
            }
            let _ = out_thread.join();
            let _ = err_thread.join();
            return Err("Git checkpoint command timed out.".into());
        }
        thread::sleep(Duration::from_millis(1));
    }
}
fn read_bounded(reader: &mut impl Read, max: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader.read(&mut buf).map_err(|error| error.to_string())?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max {
            return Err("Git checkpoint output exceeded its limit.".into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        process::Command,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);
    const GO: Watch<'static> = &|_, _, _| true;

    fn find(root: &Path, session: &str, seq: u32) -> Checkpoint {
        let of = if seq >= BEFORE_LAST_UNDO { recoveries } else { list };
        of(root, session).unwrap().into_iter().find(|item| item.seq == seq).unwrap()
    }
    fn preview(root: &Path, session: &str, seq: u32, watch: Watch) -> Result<Option<RestorePreview>, Error> {
        super::preview(root, &find(root, session, seq), watch)
    }
    fn restore(root: &Path, session: &str, seq: u32, tree: &str, only: Option<&str>, watch: Watch) -> Result<RestoreResult, Error> {
        super::restore(root, session, &find(root, session, seq), tree, only, watch)
    }

    fn temp_repo() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "typo-checkpoints-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let init = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&path)
            .status()
            .unwrap();
        assert!(init.success());
        Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "add",
                "-A",
            ])
            .current_dir(&path)
            .status()
            .unwrap();
        fs::write(path.join(".gitignore"), "ignored.txt\n").unwrap();
        fs::write(path.join("tracked.txt"), "base\n").unwrap();
        Command::new("git")
            .args(["add", ".gitignore", "tracked.txt"])
            .current_dir(&path)
            .status()
            .unwrap();
        let commit = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "base",
            ])
            .current_dir(&path)
            .status()
            .unwrap();
        assert!(commit.success());
        path
    }

    fn git_text(root: &Path, args: &[&str]) -> Result<String, Error> {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
        run_git(root, &args, &[], None, Duration::from_secs(2))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    #[test]
    fn captures_and_restores_real_working_files_with_recovery_snapshot() {
        let root = temp_repo();
        fs::write(root.join("tracked.txt"), "first turn\n").unwrap();
        fs::write(root.join("new.txt"), "new in first turn\n").unwrap();
        let checkpoint = capture(&root, "session-1", 1).unwrap().unwrap();
        assert!(checkpoint.tree_sha.len() >= 40);
        fs::write(root.join("tracked.txt"), "later change\n").unwrap();
        fs::write(root.join("later.txt"), "later addition\n").unwrap();
        let preview = preview(&root, "session-1", 1, GO).unwrap().unwrap();
        let restored = restore(&root, "session-1", 1, &preview.current_tree_sha, None, GO).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("tracked.txt")).unwrap(),
            "first turn\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("new.txt")).unwrap(),
            "new in first turn\n"
        );
        assert!(!root.join("later.txt").exists());
        let recovery = restored.pre_undo_ref;
        assert_eq!(
            git_text(&root, &["show", &format!("{recovery}:tracked.txt")]).unwrap(),
            "later change\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_changes_after_preview_and_keeps_ignored_files_and_credentials_out() {
        let root = temp_repo();
        fs::write(root.join("tracked.txt"), "turn\n").unwrap();
        fs::write(root.join("ignored.txt"), "ignored secret\n").unwrap();
        fs::create_dir_all(root.join(".typo/agent")).unwrap();
        fs::write(root.join(".typo/agent/credentials.json"), "private\n").unwrap();
        fs::create_dir_all(root.join(".free-pi/agent")).unwrap();
        fs::write(root.join(".free-pi/agent/auth.json"), "private\n").unwrap();
        for dir in [".typo/timp", ".timp"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("wallet.db"), "private\n").unwrap();
        }
        fs::write(root.join(".env"), "PRIVATE_VALUE=not-for-checkpoints\n").unwrap();
        fs::write(root.join("private.pem"), "private key data\n").unwrap();
        fs::create_dir_all(root.join("vault")).unwrap();
        fs::write(root.join("vault/secrets.json"), "private\n").unwrap();
        let cp = capture(&root, "session-2", 1).unwrap().unwrap();
        let listing = git_text(&root, &["ls-tree", "-r", "--name-only", &cp.commit_sha]).unwrap();
        assert!(!listing.contains("ignored.txt"));
        assert!(!listing.contains("credentials.json"));
        assert!(!listing.contains("auth.json"));
        assert!(!listing.contains("wallet.db"));
        assert!(!listing.contains(".env"));
        assert!(!listing.contains("private.pem"));
        assert!(!listing.contains("vault/"));
        // Nothing to write or remove, but the files undo cannot cover are named.
        let unchanged = preview(&root, "session-2", 1, GO).unwrap().unwrap().summary;
        assert!(!unchanged.contains("Restore:") && !unchanged.contains("Remove:"), "{unchanged}");
        assert!(unchanged.contains(".typo/agent/credentials.json"), "{unchanged}");
        fs::write(root.join("tracked.txt"), "second turn\n").unwrap();
        let confirmation = preview(&root, "session-2", 1, GO).unwrap().unwrap();
        fs::write(root.join("tracked.txt"), "changed after confirmation\n").unwrap();
        assert!(restore(&root, "session-2", 1, &confirmation.current_tree_sha, None, GO).is_err());
        assert_eq!(
            fs::read_to_string(root.join("ignored.txt")).unwrap(),
            "ignored secret\n"
        );
        assert_eq!(
            fs::read_to_string(root.join(".typo/agent/credentials.json")).unwrap(),
            "private\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_in_a_files_place_goes_only_when_it_is_empty_and_never_stops_the_rest() {
        let root = temp_repo();
        fs::write(root.join("mod.py"), "module\n").unwrap();
        fs::write(root.join("data"), "data\n").unwrap();
        capture(&root, "package", 1).unwrap().unwrap();
        for name in ["mod.py", "data"] {
            fs::remove_file(root.join(name)).unwrap();
            fs::create_dir(root.join(name)).unwrap();
        }
        fs::create_dir(root.join("mod.py/__pycache__")).unwrap();
        fs::write(root.join("mod.py/__init__.py"), "package\n").unwrap();
        fs::write(root.join("data/ignored.txt"), "kept\n").unwrap();
        fs::write(root.join("tracked.txt"), "later\n").unwrap();
        let preview = preview(&root, "package", 1, GO).unwrap().unwrap();
        assert!(preview.summary.contains("in the way (move it, then /undo again): data"), "{}", preview.summary);
        restore(&root, "package", 1, &preview.current_tree_sha, None, GO).unwrap();
        assert_eq!(fs::read_to_string(root.join("mod.py")).unwrap(), "module\n");
        assert_eq!(fs::read_to_string(root.join("tracked.txt")).unwrap(), "base\n");
        assert_eq!(fs::read_to_string(root.join("data/ignored.txt")).unwrap(), "kept\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_backslash_name_or_a_looping_link_is_left_out_and_the_rest_is_saved() {
        let root = temp_repo();
        fs::write(root.join("odd\\name.txt"), "odd\n").unwrap();
        std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
        capture(&root, "odd", 1).unwrap().unwrap();
        std::os::unix::fs::symlink("later", root.join("later")).unwrap();
        fs::write(root.join("tracked.txt"), "later\n").unwrap();
        let preview = preview(&root, "odd", 1, GO).unwrap().unwrap();
        for name in ["odd\\name.txt", "loop", "later"] {
            assert!(preview.summary.contains(name), "{}", preview.summary);
        }
        restore(&root, "odd", 1, &preview.current_tree_sha, None, GO).unwrap();
        assert_eq!(fs::read_to_string(root.join("tracked.txt")).unwrap(), "base\n");
        assert!(root.join("later").is_symlink() && root.join("odd\\name.txt").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_removed_private_file_comes_back_private() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_repo();
        let private = root.join("private.txt");
        fs::write(&private, "mine\n").unwrap();
        fs::set_permissions(&private, fs::Permissions::from_mode(0o600)).unwrap();
        capture(&root, "private", 1).unwrap().unwrap();
        fs::remove_file(&private).unwrap();
        let preview = preview(&root, "private", 1, GO).unwrap().unwrap();
        restore(&root, "private", 1, &preview.current_tree_sha, None, GO).unwrap();
        assert_eq!(fs::metadata(&private).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_capture_when_a_local_clean_filter_is_configured() {
        let root = temp_repo();
        fs::write(root.join(".gitattributes"), "*.txt filter=guard\n").unwrap();
        fs::write(root.join("tracked.txt"), "changed\n").unwrap();
        let configured = Command::new("git")
            .args([
                "config",
                "--local",
                "filter.guard.clean",
                "cat > marker; cat",
            ])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(configured.success());
        assert!(capture(&root, "filter-session", 1).is_err());
        assert!(!root.join("marker").exists());
        assert!(list(&root, "filter-session").unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_capture_during_a_real_merge_conflict() {
        let root = temp_repo();
        let branch = Command::new("git")
            .args(["switch", "-c", "checkpoint-conflict-side"])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(branch.success());
        fs::write(root.join("tracked.txt"), "side change\n").unwrap();
        let side_commit = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qam",
                "side",
            ])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(side_commit.success());
        let main_branch = Command::new("git")
            .args(["switch", "-"])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(main_branch.success());
        fs::write(root.join("tracked.txt"), "main change\n").unwrap();
        let main_commit = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qam",
                "main",
            ])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(main_commit.success());
        let merge = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "merge", "checkpoint-conflict-side"])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(!merge.success());
        assert!(capture(&root, "conflict-session", 1).is_err());
        assert!(list(&root, "conflict-session").unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn does_not_snapshot_paths_outside_the_repository_through_symlinks() {
        use std::os::unix::fs::symlink;
        let root = temp_repo();
        let outside = root
            .parent()
            .unwrap()
            .join(format!("typo-checkpoint-outside-{}", std::process::id()));
        fs::write(&outside, "must not be read or copied\n").unwrap();
        symlink(&outside, root.join("linked.txt")).unwrap();
        let cp = capture(&root, "session-3", 1).unwrap().unwrap();
        let listing = git_text(&root, &["ls-tree", "-r", "--name-only", &cp.commit_sha]).unwrap();
        assert!(!listing.contains("linked.txt"));
        fs::remove_file(root.join("linked.txt")).unwrap();
        fs::remove_file(outside).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_damaged_checkpoint_leaves_the_others_usable() {
        let root = temp_repo();
        let first = capture(&root, "damaged", 1).unwrap().unwrap();
        fs::write(root.join("tracked.txt"), "second\n").unwrap();
        capture(&root, "damaged", 2).unwrap().unwrap();
        let object = root.join(".git/objects").join(&first.commit_sha[..2]).join(&first.commit_sha[2..]);
        fs::remove_file(&object).unwrap();
        fs::write(&object, "").unwrap();
        let left: Vec<u32> = list(&root, "damaged").unwrap().iter().map(|c| c.seq).collect();
        assert_eq!(left, [2]);
        fs::write(root.join("tracked.txt"), "third\n").unwrap();
        assert_eq!(save(&root, "damaged", None, now()).unwrap().unwrap().seq, 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn session_ids_that_clean_up_alike_do_not_share_checkpoints() {
        let root = temp_repo();
        capture(&root, "v1.2", 1).unwrap().unwrap();
        assert!(list(&root, "v12").unwrap().is_empty());
        assert_eq!(list(&root, "v1.2").unwrap().len(), 1);
        let long = "a-session-id.".repeat(5);
        for seq in [1, 2] {
            fs::write(root.join("long.txt"), seq.to_string()).unwrap();
            assert_eq!(save(&root, &long, None, now()).unwrap().unwrap().seq, seq);
        }
        assert_eq!(list(&root, &long).unwrap().len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_name_that_is_not_utf8_is_named_in_the_error() {
        use std::os::unix::ffi::OsStrExt;
        let root = temp_repo();
        fs::write(root.join(std::ffi::OsStr::from_bytes(b"bad\xffname")), "x").unwrap();
        let error = capture(&root, "bytes", 1).unwrap_err().to_string();
        assert!(error.contains("bad") && error.contains("Rename"), "{error}");
        fs::remove_dir_all(root).unwrap();
    }

    fn commit_all(root: &Path) {
        git_text(root, &["add", "-A"]).unwrap();
        git_text(
            root,
            &["-c", "user.name=T", "-c", "user.email=t@example.invalid", "commit", "-qm", "more"],
        )
        .unwrap();
    }

    #[test]
    fn each_checkpoint_counts_the_files_its_restore_would_change() {
        let root = temp_repo();
        fs::write(root.join("a.txt"), "one").unwrap();
        capture(&root, "s", 1).unwrap();
        fs::write(root.join("a.txt"), "two").unwrap();
        capture(&root, "s", 2).unwrap();
        fs::write(root.join("b.txt"), "new").unwrap();
        let entries = list(&root, "s").unwrap();
        assert_eq!(change_counts(&root, &entries, GO).unwrap(), [Some(2), Some(1)]);
        let listed = preview(&root, "s", 1, GO).unwrap().unwrap();
        assert_eq!(listed.files.len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    fn undo_to(root: &Path, session: &str, seq: u32) -> Result<(String, RestoreResult), Error> {
        let preview = preview(root, session, seq, GO)?.ok_or("nothing to undo")?;
        let result = restore(root, session, seq, &preview.current_tree_sha, None, GO)?;
        Ok((preview.summary, result))
    }

    fn read(root: &Path, name: &str) -> String {
        fs::read_to_string(root.join(name)).unwrap()
    }

    #[test]
    fn undo_restores_code_that_only_mentions_a_token() {
        let root = temp_repo();
        fs::write(root.join("lexer.rs"), "fn lex() {}\n").unwrap();
        commit_all(&root);
        fs::write(root.join("tracked.txt"), "before turn\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("lexer.rs"), "let token = self.next_token();\n").unwrap();
        fs::write(root.join("tracked.txt"), "after turn\n").unwrap();
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "lexer.rs"), "fn lex() {}\n");
        assert_eq!(read(&root, "tracked.txt"), "before turn\n");
        fs::remove_dir_all(root).unwrap();
    }

    const SECRET_LINE: &str = "password = \"hunter2hunter2hunter2\"\n";

    #[test]
    fn undo_leaves_and_names_files_it_could_not_save() {
        let root = temp_repo();
        fs::write(root.join("config.py"), "a = 1\n").unwrap();
        commit_all(&root);
        fs::write(root.join("config.py"), SECRET_LINE).unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("config.py"), "password = None\n").unwrap();
        fs::write(root.join("tracked.txt"), "after turn\n").unwrap();
        let (summary, _) = undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "config.py"), "password = None\n");
        assert_eq!(read(&root, "tracked.txt"), "base\n");
        assert!(summary.contains("config.py"), "{summary}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn undo_keeps_a_file_the_turn_only_unignored() {
        let root = temp_repo();
        fs::write(root.join("ignored.txt"), "mine\n").unwrap();
        fs::write(root.join("tracked.txt"), "before\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join(".gitignore"), "").unwrap();
        fs::write(root.join("tracked.txt"), "after\n").unwrap();
        let (summary, _) = undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "ignored.txt"), "mine\n");
        assert_eq!(read(&root, ".gitignore"), "ignored.txt\n");
        assert_eq!(read(&root, "tracked.txt"), "before\n");
        assert!(summary.contains("ignored.txt"), "{summary}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn undo_removes_nothing_for_a_checkpoint_without_a_file_record() {
        let root = temp_repo();
        fs::write(root.join("tracked.txt"), "before\n").unwrap();
        let cp = capture(&root, "s", 1).unwrap().unwrap();
        let old = git_text(
            &root,
            &["-c", "user.name=T", "-c", "user.email=t@example.invalid", "commit-tree", &cp.tree_sha, "-m", "old"],
        )
        .unwrap();
        update_ref(&root, &cp.reference, old.trim()).unwrap();
        fs::write(root.join("tracked.txt"), "after\n").unwrap();
        fs::write(root.join("unknown.txt"), "maybe mine\n").unwrap();
        let (summary, _) = undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "tracked.txt"), "before\n");
        assert_eq!(read(&root, "unknown.txt"), "maybe mine\n");
        assert!(summary.contains("unknown.txt"), "{summary}");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn undo_names_the_files_and_can_itself_be_undone() {
        let root = temp_repo();
        fs::write(root.join("notes.txt"), "base\n").unwrap();
        commit_all(&root);
        capture(&root, "s", 1).unwrap().unwrap();
        assert!(recoveries(&root, "s").unwrap().is_empty());
        fs::write(root.join("notes.txt"), "written by hand\n").unwrap();
        fs::write(root.join("new.txt"), "new\n").unwrap();
        let summary = preview(&root, "s", 1, GO).unwrap().unwrap().summary;
        assert!(summary.contains("Restore: notes.txt") && summary.contains("Remove: new.txt"), "{summary}");
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "notes.txt"), "base\n");
        undo_to(&root, "s", BEFORE_LAST_UNDO).unwrap();
        assert_eq!(read(&root, "notes.txt"), "written by hand\n");
        assert_eq!(read(&root, "new.txt"), "new\n");
        // One file alone: the other keeps what it has.
        let preview = preview(&root, "s", 1, GO).unwrap().unwrap();
        assert_eq!(preview.files, ["notes.txt", "new.txt"]);
        restore(&root, "s", 1, &preview.current_tree_sha, Some("new.txt"), GO).unwrap();
        assert!(!root.join("new.txt").exists());
        assert_eq!(read(&root, "notes.txt"), "written by hand\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_undo_changes_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_repo();
        fs::create_dir(root.join("z")).unwrap();
        fs::write(root.join("z/locked.txt"), "base\n").unwrap();
        commit_all(&root);
        fs::write(root.join("a.txt"), "before\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("a.txt"), "after\n").unwrap();
        fs::write(root.join("new.txt"), "turn\n").unwrap();
        fs::write(root.join("z/locked.txt"), "after\n").unwrap();
        fs::set_permissions(root.join("z"), fs::Permissions::from_mode(0o555)).unwrap();
        let error = undo_to(&root, "s", 1).err().unwrap().to_string();
        assert!(error.starts_with("Undo changed nothing. z/locked.txt: "), "{error}");
        fs::set_permissions(root.join("z"), fs::Permissions::from_mode(0o755)).unwrap();
        // Nothing was undone, so there is nothing for `/undo back` to bring back.
        assert!(recoveries(&root, "s").unwrap().is_empty());
        assert_eq!(read(&root, "a.txt"), "after\n");
        assert_eq!(read(&root, "new.txt"), "turn\n");
        assert_eq!(read(&root, "z/locked.txt"), "after\n");
        fs::remove_dir_all(root).unwrap();
    }

    /// A turn's changes to a few hundred files, with folders a restore clears away.
    #[cfg(unix)]
    fn large_turn(root: &Path) -> BTreeMap<PathBuf, (u32, Option<Vec<u8>>)> {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir(root.join("many")).unwrap();
        fs::create_dir(root.join("z")).unwrap();
        fs::write(root.join("place"), "a file\n").unwrap();
        fs::write(root.join("z/last.txt"), "before\n").unwrap();
        for n in 0..600 {
            fs::write(root.join(format!("many/{n}.txt")), format!("before {n}\n")).unwrap();
        }
        capture(root, "large", 1).unwrap().unwrap();
        for n in 0..600 {
            fs::write(root.join(format!("many/{n}.txt")), format!("after {n}\n")).unwrap();
        }
        // More than a pipe holds.
        fs::write(root.join("many/7.txt"), "after\n".repeat(200_000)).unwrap();
        fs::remove_file(root.join("many/8.txt")).unwrap();
        fs::write(root.join("z/last.txt"), "after\n").unwrap();
        fs::remove_file(root.join("place")).unwrap();
        fs::create_dir_all(root.join("place/empty")).unwrap();
        fs::create_dir(root.join("added")).unwrap();
        fs::write(root.join("added/new.txt"), "new\n").unwrap();
        fs::set_permissions(root.join("added"), fs::Permissions::from_mode(0o700)).unwrap();
        everything(root)
    }

    /// What is not the same in two answers of `everything`, and how.
    #[cfg(unix)]
    fn differing(before: &BTreeMap<PathBuf, (u32, Option<Vec<u8>>)>, after: &BTreeMap<PathBuf, (u32, Option<Vec<u8>>)>) -> Vec<String> {
        let paths: BTreeSet<_> = before.keys().chain(after.keys()).collect();
        paths.into_iter()
            .filter_map(|path| {
                let how = match (before.get(path), after.get(path)) {
                    (Some(_), None) => "missing".to_owned(),
                    (None, _) => "extra".to_owned(),
                    (Some((_, was)), Some((_, now))) if was != now => "other content".to_owned(),
                    (Some((was, _)), Some((now, _))) if was != now => format!("mode {was:o} is now {now:o}"),
                    _ => return None,
                };
                Some(format!("{}: {how}", path.display()))
            })
            .collect()
    }

    #[cfg(unix)]
    fn everything(root: &Path) -> BTreeMap<PathBuf, (u32, Option<Vec<u8>>)> {
        let mut found = BTreeMap::new();
        let mut folders = vec![root.to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap().flatten().filter(|entry| entry.file_name() != ".git") {
                let path = entry.path();
                let folder = path.is_dir();
                found.insert(path.clone(), (file_mode(&path).unwrap(), (!folder).then(|| fs::read(&path).unwrap())));
                if folder {
                    folders.push(path);
                }
            }
        }
        found
    }

    #[cfg(unix)]
    #[test]
    fn a_large_undo_ends_complete_or_with_everything_as_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_repo();
        let before = large_turn(&root);
        let listed = preview(&root, "large", 1, GO).unwrap().unwrap();
        assert!(listed.removals.contains("added/new.txt") && !listed.removals.contains("many/8.txt"));
        let undo = |watch: Watch| restore(&root, "large", 1, &listed.current_tree_sha, None, watch).map(|_| ()).map_err(|e| e.to_string());
        // Stopped before the first change, and at every kind of place among them.
        for (what, at) in [("Reading", 5), ("Checking", 5), (RESTORING, 0), (RESTORING, 1), (RESTORING, 300), (RESTORING, 602)] {
            let stopped = undo(&|now, done, _| (now, done) != (what, at));
            assert_eq!(stopped, Err(STOPPED.to_owned()), "{what} {at}");
            assert!(everything(&root) == before, "{what} {at}");
        }
        // One of the last files cannot be written.
        // The mode put back is the one the folder had: it follows the umask.
        let mode = fs::metadata(root.join("z")).unwrap().permissions();
        fs::set_permissions(root.join("z"), fs::Permissions::from_mode(0o555)).unwrap();
        let error = undo(GO).unwrap_err();
        fs::set_permissions(root.join("z"), mode).unwrap();
        assert!(error.starts_with("Undo changed nothing. z/last.txt: "), "{error}");
        assert!(everything(&root) == before);
        assert!(recoveries(&root, "large").unwrap().is_empty());
        undo(GO).unwrap();
        assert_eq!(read(&root, "many/599.txt"), "before 599\n");
        assert_eq!((read(&root, "many/7.txt"), read(&root, "many/8.txt")), ("before 7\n".into(), "before 8\n".into()));
        assert_eq!(read(&root, "place"), "a file\n");
        assert!(!root.join("added").exists());
        undo_to(&root, "large", BEFORE_LAST_UNDO).unwrap();
        assert_eq!(read(&root, "many/7.txt").len(), 1_200_000);
        fs::remove_dir_all(root).unwrap();
    }

    /// The undo runs in a child process, killed at different moments.
    #[cfg(unix)]
    #[test]
    fn a_killed_undo_is_told_and_taken_back_whole() {
        const CHILD: &str = "TYPO_TEST_KILLED_UNDO";
        if let Ok(asked) = std::env::var(CHILD) {
            let [root, session, seq, at] = asked.split('|').collect::<Vec<_>>()[..] else { panic!("{asked}") };
            let (root, seq, at) = (Path::new(root), seq.parse().unwrap(), at.parse::<usize>().unwrap());
            let listed = preview(root, session, seq, GO).unwrap().unwrap();
            let _ = restore(root, session, seq, &listed.current_tree_sha, None, &|what, done, _| {
                if (what, done) == (RESTORING, at) {
                    fs::write(root.join("reached"), "").unwrap();
                    thread::sleep(Duration::from_secs(60));
                }
                true
            });
            return;
        }
        let kill = |root: &Path, session: &str, seq: u32, at: usize| {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "freepi::checkpoints::tests::a_killed_undo_is_told_and_taken_back_whole"])
                .env(CHILD, format!("{}|{session}|{seq}|{at}", root.display()))
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            while !root.join("reached").exists() {
                assert!(child.try_wait().unwrap().is_none(), "the undo ended before {at}");
                thread::sleep(Duration::from_millis(5));
            }
            // While it lives, nothing was cut off, and no second undo may begin.
            assert!(!cut_off(root));
            child.kill().unwrap();
            child.wait().unwrap();
            fs::remove_file(root.join("reached")).unwrap();
        };
        let root = temp_repo();
        fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        large_turn(&root);
        // Undoing this makes a file of the turn an ignored one.
        fs::write(root.join(".gitignore"), "").unwrap();
        fs::write(root.join("many/note.log"), "after\n").unwrap();
        let mode = |name: &str, mode| fs::set_permissions(root.join(name), std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        mode("added/new.txt", 0o664);
        mode("z/last.txt", 0o764);
        mode("place/empty", 0o711);
        let before = everything(&root);
        for at in [0, 1, 2, 300, 603, 604] {
            kill(&root, "large", 1, at);
            let log = fs::read_to_string(root.join(".git").join(UNDO_LOG)).unwrap();
            let token = json::parse(log.lines().last().unwrap()).unwrap()["token"].as_str().unwrap().to_owned();
            let [ours, other] = [token, new_token().unwrap()].map(|token| root.join("many").join(temp_name(&token, 7)));
            fs::write(&ours, "half").unwrap();
            fs::write(&other, "another's").unwrap();
            // Moved aside: one is saved, the other an edit nobody else has.
            let [saved, edit] = ["8.old.tmp", "9.old.tmp"].map(|end| ours.with_file_name(ours.file_name().unwrap().to_str().unwrap().replace("7.tmp", end)));
            fs::write(&saved, "after 5\n").unwrap();
            fs::write(&edit, "only here").unwrap();
            // A preview puts it into Git, but no checkpoint holds it.
            run_git(&root, &["hash-object".into(), "-w".into(), edit.to_string_lossy().into_owned()], &[], None, Duration::from_secs(5)).unwrap();
            assert!(cut_off(&root), "{at}");
            assert!(!ours.exists() && !saved.exists() && other.exists() && edit.exists());
            fs::remove_file(other).unwrap();
            fs::remove_file(edit).unwrap();
            // Taking it back is killed too: that still leads to the files before the first undo.
            if at == 300 {
                kill(&root, "large", BEFORE_LAST_UNDO, 100);
                assert!(cut_off(&root));
            }
            // From a session that made no undo.
            if at > 0 {
                assert!(undo_to(&root, "another", BEFORE_LAST_UNDO).unwrap().1.missing.is_empty());
            } else {
                assert!(preview(&root, "another", BEFORE_LAST_UNDO, GO).unwrap().is_none());
            }
            assert_eq!(differing(&before, &everything(&root)), [""; 0], "{at}");
            assert!(!cut_off(&root), "{at}");
        }

        // One file from another checkpoint does not settle an undo that was cut off.
        let half = capture(&root, "half", 1).unwrap().unwrap();
        kill(&root, "large", 1, 0);
        fs::write(root.join("many/1.txt"), "mine\n").unwrap();
        let shown = super::preview(&root, &half, GO).unwrap().unwrap();
        let result = super::restore(&root, "half", &half, &shown.current_tree_sha, Some("many/1.txt"), GO).unwrap();
        assert!(!result.settled && cut_off(&root));
        keep_files(&root, &find(&root, "another", BEFORE_LAST_UNDO).reference).unwrap();

        // What cannot be put back is named, and stays to be put back.
        kill(&root, "large", 1, 2);
        fs::create_dir_all(root.join("added/new.txt")).unwrap();
        fs::write(root.join("added/new.txt/mine"), "").unwrap();
        fs::write(root.join(".git/info/exclude"), "mine\n").unwrap();
        let confirmed = find(&root, "another", BEFORE_LAST_UNDO);
        assert_eq!(undo_to(&root, "another", BEFORE_LAST_UNDO).unwrap().1.missing, ["added/new.txt"]);
        assert!(cut_off(&root));
        fs::remove_dir_all(root.join("added/new.txt")).unwrap();
        // The answer goes with what was shown, also when another Typo settles it meanwhile.
        let shown = super::preview(&root, &confirmed, GO).unwrap().unwrap();
        keep_files(&root, &confirmed.reference).unwrap();
        assert!(!cut_off(&root) && find(&root, "another", BEFORE_LAST_UNDO).reference != confirmed.reference);
        super::restore(&root, "another", &shown.checkpoint, &shown.current_tree_sha, None, GO).unwrap();
        assert_eq!(read(&root, "added/new.txt"), "new\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_file_edited_while_an_undo_runs_keeps_the_edit() {
        let root = temp_repo();
        let mut before = large_turn(&root);
        let tree = preview(&root, "large", 1, GO).unwrap().unwrap().current_tree_sha;
        let error = restore(&root, "large", 1, &tree, None, &|what, done, _| {
            if (what, done) == (RESTORING, 601) {
                // Written again, removed and made by the undo so far.
                fs::write(root.join("many/1.txt"), "edit\n").unwrap();
                fs::create_dir_all(root.join("added")).unwrap();
                fs::write(root.join("added/new.txt"), "edit\n").unwrap();
                fs::write(root.join("many/8.txt"), "edit\n").unwrap();
            }
            (what, done) != (RESTORING, 602)
        }).err().unwrap().to_string();
        assert!(error.starts_with("Undo stopped. Every other file is as it was."), "{error}");
        assert!(error.contains("left alone: added/new.txt, many/1.txt, many/8.txt."), "{error}");
        for name in ["many/1.txt", "added/new.txt", "many/8.txt"] {
            assert_eq!(read(&root, name), "edit\n");
            before.remove(&root.join(name));
        }
        let mut after = everything(&root);
        after.retain(|path, _| before.contains_key(path));
        assert_eq!(differing(&before, &after), [""; 0]);
        assert!(!cut_off(&root));
        undo_to(&root, "large", BEFORE_LAST_UNDO).unwrap();
        assert_eq!((read(&root, "many/1.txt"), read(&root, "added/new.txt")), ("after 1\n".into(), "new\n".into()));
        assert!(!root.join("many/8.txt").exists());

        // Edited after the check and before the change itself.
        fs::write(root.join("many/2.txt"), "late\n").unwrap();
        let was = read_tree_files_from_tree(&root, &tree).unwrap();
        let mut blobs = Blobs { root: &root, running: None, token: new_token().unwrap(), stuck: Vec::new() };
        let write = |blobs: &mut Blobs| write_project_file(&root, "many/2.txt", &was["many/3.txt"], None, was.get("many/2.txt"), blobs);
        assert!(!write(&mut blobs).unwrap());
        assert!(!swap(&root, "many/2.txt", was.get("many/2.txt"), None, &mut blobs).unwrap());
        assert_eq!(read(&root, "many/2.txt"), "late\n");
        assert!(is_listed(&root.join("many/2.txt")) && !is_listed(&root.join("many/2.TXT")));
        assert!(fs::read_dir(root.join("many")).unwrap().flatten().all(|file| !file.file_name().to_string_lossy().contains("restore")));
        drop(blobs);
        fs::remove_dir_all(root).unwrap();
    }

    /// The lines of an older Typo name no `to`, and a line can be damaged.
    #[test]
    fn a_log_line_that_does_not_say_what_could_change_settles_nothing_by_itself() {
        let root = temp_repo();
        fs::write(root.join("other.txt"), "one\n").unwrap();
        let target = capture(&root, "s", 1).unwrap().unwrap();
        let before = format!("{PREFIX}/s/pre-undo-1-00000001");
        create_ref(&root, &before, &target.commit_sha).unwrap();
        let log = root.join(".git").join(UNDO_LOG);
        for line in [json::object! {before: before.as_str()}.dump(), format!("{{\"before\":\"{before}\",\"to\":"), "damaged".into()] {
            fs::write(root.join("tracked.txt"), "changed\n").unwrap();
            fs::write(root.join("other.txt"), "changed\n").unwrap();
            fs::write(&log, format!("\n{line}\n")).unwrap();
            let shown = preview(&root, "s", 1, GO).unwrap().unwrap();
            let one = restore(&root, "s", 1, &shown.current_tree_sha, Some("tracked.txt"), GO).unwrap();
            assert_eq!((one.settled, one.missing), (false, vec!["other.txt".to_owned()]), "{line}");
            assert_eq!(fs::read_to_string(&log).unwrap(), format!("\n{line}\n"));
            let shown = preview(&root, "s", 1, GO).unwrap().unwrap();
            assert!(restore(&root, "s", 1, &shown.current_tree_sha, None, GO).unwrap().settled, "{line}");
            assert_eq!(fs::read_to_string(&log).unwrap(), "");
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// As when another program has a file open that the undo moved aside.
    #[cfg(any(unix, windows))]
    #[test]
    fn a_copy_that_cannot_be_removed_is_noted_and_removed_later() {
        let root = temp_repo();
        fs::create_dir(root.join("held")).unwrap();
        let [ours, edited] = [1, 2].map(|n| format!("held/{}", temp_name(&new_token().unwrap(), n).replace(".tmp", ASIDE)));
        fs::write(root.join(&ours), "was\n").unwrap();
        fs::write(root.join(&edited), "was\n").unwrap();
        let oid = oid_of(&root, &root.join(&ours)).unwrap();
        #[cfg(unix)]
        let allow = |on: bool| {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root.join("held"), fs::Permissions::from_mode(if on { 0o755 } else { 0o555 })).unwrap();
        };
        #[cfg(unix)]
        allow(false);
        #[cfg(windows)]
        let held = [&ours, &edited].map(|name| {
            use std::os::windows::fs::OpenOptionsExt;
            OpenOptions::new().read(true).share_mode(3).open(root.join(name)).unwrap()
        });
        let stuck = [&ours, &edited].map(|name| json::object! {left: name.as_str(), oid: oid.as_str()}.dump());
        let log = undo_log(&root, true).unwrap().unwrap();
        assert_eq!(end_undo(&root, &log, None, stuck.to_vec()).unwrap(), [ours.clone(), edited.clone()]);
        drop(log);
        // It is not an undo that was cut off, nor a file of the user's.
        assert!(!cut_off(&root) && root.join(&ours).exists());
        let saved = capture(&root, "s", 1).unwrap().unwrap();
        assert!(!read_tree_files_from_tree(&root, &saved.tree_sha).unwrap().keys().any(|path| is_temp(path)));
        #[cfg(unix)]
        allow(true);
        #[cfg(windows)]
        drop(held);
        // The other program saved an edit into this one.
        fs::write(root.join(&edited), "edit\n").unwrap();
        assert!(!cut_off(&root));
        assert!(!root.join(&ours).exists() && read(&root, &edited) == "edit\n");
        assert_eq!(fs::metadata(root.join(".git").join(UNDO_LOG)).unwrap().len(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn without_locks_on_its_disk_a_project_is_locked_elsewhere() {
        let root = plain_folder();
        let held = lock_elsewhere(&root).unwrap().unwrap();
        assert!(lock_elsewhere(&root).unwrap().is_none());
        drop(held);
        // A program that another test starts just now holds the lock too, until it runs.
        let started = Instant::now();
        while lock_elsewhere(&root).unwrap().is_none() {
            assert!(started.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(20));
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// Another process that undoes in the same second must not take the place of the files that an
    /// undo that was cut off started from.
    #[test]
    fn a_recovery_point_is_never_overwritten() {
        let root = temp_repo();
        let first = capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("new.txt"), "x").unwrap();
        let second = capture(&root, "s", 2).unwrap().unwrap();
        assert_ne!(first.commit_sha, second.commit_sha);
        let place = format!("{PREFIX}/s/pre-undo-1-00000002");
        create_ref(&root, &place, &first.commit_sha).unwrap();
        assert!(create_ref(&root, &place, &second.commit_sha).is_err());
        assert_eq!(recoveries(&root, "s").unwrap()[0].commit_sha, first.commit_sha);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_are_joined_as_git_writes_them() {
        assert_eq!((inside("", "a").as_str(), inside("src/x", "a").as_str()), ("a", "src/x/a"));
        assert!(safe_relative(&inside("src/x", "a")) && !safe_relative("src\\a"));
    }

    #[test]
    fn empty_files_are_checkpointed_and_restored() {
        let root = temp_repo();
        fs::write(root.join("__init__.py"), "").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("__init__.py"), "x = 1\n").unwrap();
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "__init__.py"), "");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn undo_turns_a_directory_back_into_the_file_it_was() {
        let root = temp_repo();
        fs::write(root.join("config"), "one\n").unwrap();
        commit_all(&root);
        fs::write(root.join("tracked.txt"), "before\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::remove_file(root.join("config")).unwrap();
        fs::create_dir_all(root.join("config/sub")).unwrap();
        fs::write(root.join("config/sub/a.toml"), "two\n").unwrap();
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "config"), "one\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn undo_turns_a_file_back_into_the_directory_it_was() {
        let root = temp_repo();
        fs::create_dir_all(root.join("config/sub")).unwrap();
        fs::write(root.join("config/sub/a.toml"), "one\n").unwrap();
        commit_all(&root);
        fs::write(root.join("tracked.txt"), "before\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::remove_dir_all(root.join("config")).unwrap();
        fs::write(root.join("config"), "two\n").unwrap();
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "config/sub/a.toml"), "one\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn undo_keeps_private_file_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_repo();
        fs::write(root.join("private.txt"), "before\n").unwrap();
        fs::set_permissions(root.join("private.txt"), fs::Permissions::from_mode(0o600)).unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("private.txt"), "after\n").unwrap();
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "private.txt"), "before\n");
        let mode = fs::metadata(root.join("private.txt")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn old_checkpoints_and_recovery_points_make_room_for_new_ones() {
        let root = temp_repo();
        for seq in 1..=31 {
            fs::write(root.join("tracked.txt"), format!("turn {seq}\n")).unwrap();
            capture(&root, "s", seq).unwrap().unwrap();
        }
        let saved = list(&root, "s").unwrap();
        assert_eq!(saved.len(), 30);
        assert_eq!(saved.first().unwrap().seq, 2);
        assert_eq!(saved.last().unwrap().seq, 31);
        for n in 0..MAX_PER_SESSION {
            let old = format!("{PREFIX}/s/pre-undo-1-{n:08x}");
            update_ref(&root, &old, &saved[0].commit_sha).unwrap();
        }
        fs::write(root.join("tracked.txt"), "edit\n").unwrap();
        undo_to(&root, "s", 31).unwrap();
        let refs = git_text(&root, &["for-each-ref", "--format=%(refname)", PREFIX]).unwrap();
        assert_eq!(refs.lines().filter(|r| r.contains("/pre-undo-")).count(), 30);
        assert!(!refs.contains("pre-undo-1-00000000"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_undo_stays_reachable_after_the_next_one() {
        let root = temp_repo();
        let file = |text: &str| fs::write(root.join("tracked.txt"), text).unwrap();
        file("one\n");
        capture(&root, "s", 1).unwrap().unwrap();
        file("two\n");
        capture(&root, "s", 2).unwrap().unwrap();
        file("latest\n");
        undo_to(&root, "s", 2).unwrap();
        undo_to(&root, "s", 1).unwrap();
        // One back is what the second undo replaced, two back what the first one did.
        undo_to(&root, "s", BEFORE_LAST_UNDO + 1).unwrap();
        assert_eq!(read(&root, "tracked.txt"), "latest\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn many_changed_files_and_odd_names_are_saved_together() {
        let root = temp_repo();
        let names: Vec<String> = (0..40)
            .map(|n| format!("f{n}.txt"))
            .chain(["new\nline.txt".into(), "\"quoted\".txt".into(), "cr.txt\r".into()])
            .collect();
        for name in &names {
            fs::write(root.join(name), format!("{name}\r\nbefore\r\n")).unwrap();
        }
        capture(&root, "s", 1).unwrap().unwrap();
        for name in &names {
            fs::write(root.join(name), "after\n").unwrap();
        }
        undo_to(&root, "s", 1).unwrap();
        for name in &names {
            assert_eq!(read(&root, name), format!("{name}\r\nbefore\r\n"));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_too_large_is_not_retried_until_it_shrinks() {
        let root = temp_repo();
        let big = fs::File::create(root.join("big.bin")).unwrap();
        big.set_len(MAX_FILE_BYTES + 1).unwrap();
        let first = capture(&root, "s", 1).unwrap_err().to_string();
        // A content filter would be reported by any real attempt.
        git_text(&root, &["config", "filter.x.clean", "cat"]).unwrap();
        assert_eq!(capture(&root, "s", 1).unwrap_err().to_string(), first);
        big.set_len(1).unwrap();
        let second = capture(&root, "s", 1).unwrap_err().to_string();
        assert!(second.contains("content filter"), "{second}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn too_many_files_are_not_retried_until_something_changes() {
        let root = temp_repo();
        for n in 0..=MAX_FILES {
            fs::write(root.join(format!("f{n}")), "").unwrap();
        }
        let first = capture(&root, "s", 1).unwrap_err().to_string();
        git_text(&root, &["config", "filter.x.clean", "cat"]).unwrap();
        assert_eq!(capture(&root, "s", 1).unwrap_err().to_string(), first);
        git_text(
            &root,
            &["-c", "user.name=T", "-c", "user.email=t@example.invalid", "commit", "--allow-empty", "-qm", "next"],
        )
        .unwrap();
        let second = capture(&root, "s", 1).unwrap_err().to_string();
        assert!(second.contains("content filter"), "{second}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_slow_snapshot_is_retried_once_then_only_after_a_change() {
        let root = temp_repo();
        fs::write(root.join("a"), "a").unwrap();
        let message = "Checkpoint operation exceeded its time limit.".to_owned();
        let first = Blocked::new(&root, message.clone(), 1);
        assert!(first.strikes < first.allowed);
        let second = Blocked::new(&root, message, 2);
        assert!(second.strikes >= second.allowed && second.still_holds(&root));
        fs::remove_file(root.join("a")).unwrap();
        assert!(!second.still_holds(&root));
        fs::remove_dir_all(root).unwrap();
    }

    fn plain_folder() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "typo-plain-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        path.canonicalize().unwrap()
    }

    #[test]
    fn a_folder_without_git_is_saved_privately_and_restored() {
        let root = plain_folder();
        fs::write(root.join("one.txt"), "one\n").unwrap();
        fs::write(root.join(".env"), "KEY=before\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        fs::write(root.join("one.txt"), "two\n").unwrap();
        fs::write(root.join("added.txt"), "new\n").unwrap();
        fs::write(root.join(".env"), "KEY=after\n").unwrap();
        let said = preview(&root, "s", 1, GO).unwrap().unwrap().summary;
        assert!(said.contains("Not covered by undo, left as they are: .env"), "{said}");
        let (_, result) = undo_to(&root, "s", 1).unwrap();
        assert_eq!(result.written, ["one.txt"]);
        assert_eq!(result.removed, ["added.txt"]);
        assert_eq!(read(&root, "one.txt"), "one\n");
        assert_eq!(read(&root, ".env"), "KEY=after\n");
        assert!(!root.join("added.txt").exists());
        undo_to(&root, "s", BEFORE_LAST_UNDO).unwrap();
        assert_eq!(read(&root, "one.txt"), "two\n");
        assert_eq!(read(&root, "added.txt"), "new\n");
        assert!(!root.join(".git").exists());
        let store = private_dir(&root).unwrap();
        #[cfg(unix)]
        {
            assert_eq!(file_mode(&store), Some(0o700));
            let mut left = vec![store.parent().unwrap().to_owned()];
            while let Some(path) = left.pop() {
                assert_eq!(file_mode(&path).unwrap() & 0o077, 0, "{}", path.display());
                if path.is_dir() {
                    left.extend(fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
                }
            }
        }
        // The secret never entered the store.
        let all = git_text(&root, &["cat-file", "--batch-all-objects", "--batch"]).unwrap();
        assert!(!all.contains("KEY=before") && !all.contains("KEY=after"), "{all}");
        // `git init` in the middle of a session: what was saved can still be undone.
        assert!(Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap().success());
        fs::write(root.join("one.txt"), "three\n").unwrap();
        capture(&root, "s", 2).unwrap().unwrap();
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "one.txt"), "one\n");
        assert!(root.join(".git/HEAD").exists());
        // From the next start the project's own repository takes over.
        PRIVATE.lock().unwrap().remove(&root);
        assert!(list(&root, "s").unwrap().is_empty());
        assert!(private_dir(&root).is_none());
        capture(&root, "s", 1).unwrap().unwrap();
        fs::remove_dir_all(store).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_without_git_names_nested_projects_and_heavy_folders() {
        let root = plain_folder();
        for dir in ["sub", "node_modules"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("x.txt"), "before\n").unwrap();
        }
        assert!(Command::new("git").args(["init", "-q"]).current_dir(root.join("sub")).status().unwrap().success());
        fs::write(root.join("a.txt"), "a\n").unwrap();
        capture(&root, "s", 1).unwrap().unwrap();
        for name in ["a.txt", "sub/x.txt", "node_modules/x.txt"] {
            fs::write(root.join(name), "after\n").unwrap();
        }
        let said = preview(&root, "s", 1, GO).unwrap().unwrap().summary;
        assert!(said.contains("left as they are: node_modules/, sub/"), "{said}");
        undo_to(&root, "s", 1).unwrap();
        assert_eq!(read(&root, "a.txt"), "a\n");
        assert_eq!(read(&root, "sub/x.txt"), "after\n");
        assert_eq!(read(&root, "node_modules/x.txt"), "after\n");
        fs::remove_dir_all(private_dir(&root).unwrap()).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn month_old_private_copies_are_dropped() {
        let root = plain_folder();
        fs::write(root.join("a"), "a").unwrap();
        let first = capture(&root, "old", 1).unwrap().unwrap();
        let env = [("GIT_COMMITTER_DATE", "@1000000000 +0000"), ("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()));
        let args = ["commit-tree", &first.tree_sha, "-m", "old"].map(str::to_owned);
        let old = run_git(&root, &args, &env, None, Duration::from_secs(2)).unwrap();
        update_ref(&root, &first.reference, String::from_utf8_lossy(&old).trim()).unwrap();
        capture(&root, "new", 1).unwrap().unwrap();
        assert!(list(&root, "old").unwrap().is_empty());
        assert_eq!(list(&root, "new").unwrap().len(), 1);
        fs::remove_dir_all(private_dir(&root).unwrap()).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_home_folder_is_never_saved() {
        let home = crate::path_input::home_dir().unwrap();
        for folder in [home.as_path(), Path::new("/")] {
            if folder.ancestors().any(|dir| dir.join(".git").exists()) {
                continue;
            }
            assert!(unavailable(folder).unwrap().contains("home folder"));
            assert!(capture(folder, "s", 1).unwrap_err().to_string().contains("home folder"));
        }
    }

    #[test]
    fn undo_puts_back_the_exact_bytes_of_files_git_converts() {
        let root = temp_repo();
        git_text(&root, &["config", "core.autocrlf", "true"]).unwrap();
        fs::write(root.join(".gitattributes"), "*.lf eol=crlf\n*.id ident\n*.u16 working-tree-encoding=UTF-16LE\n").unwrap();
        let files: [(&str, &[u8]); 4] = [
            ("win.txt", b"a\r\nb\r\n"),
            ("attr.lf", b"a\r\nb\r\n"),
            ("v.id", b"$Id$\r\n"),
            ("wide.u16", b"a\0\n\0"),
        ];
        for (name, bytes) in files {
            fs::write(root.join(name), bytes).unwrap();
        }
        commit_all(&root);
        // Check them out again, so the disk holds what Git would write.
        for (name, _) in files {
            fs::remove_file(root.join(name)).unwrap();
        }
        git_text(&root, &["checkout", "-q", "--", "."]).unwrap();
        let before: Vec<_> = files.iter().map(|(name, _)| fs::read(root.join(name)).unwrap()).collect();
        assert!(before[0].contains(&b'\r') && before[2].starts_with(b"$Id: "));
        capture(&root, "bytes", 1).unwrap().unwrap();
        for (name, _) in files {
            fs::write(root.join(name), "changed\n").unwrap();
        }
        undo_to(&root, "bytes", 1).unwrap();
        for ((name, _), bytes) in files.iter().zip(before) {
            assert_eq!(fs::read(root.join(name)).unwrap(), bytes, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_is_left_out_and_named() {
        use std::os::unix::fs::PermissionsExt;
        for root in [temp_repo(), plain_folder()] {
            fs::write(root.join("locked.txt"), "no\n").unwrap();
            fs::set_permissions(root.join("locked.txt"), fs::Permissions::from_mode(0)).unwrap();
            fs::write(root.join("open.txt"), "one\n").unwrap();
            capture(&root, "locked", 1).unwrap().unwrap();
            fs::write(root.join("open.txt"), "two\n").unwrap();
            let (summary, _) = undo_to(&root, "locked", 1).unwrap();
            assert!(summary.contains("Not covered by undo, left as they are: locked.txt"), "{summary}");
            assert_eq!(read(&root, "open.txt"), "one\n");
            assert!(root.join("locked.txt").exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_became_a_link_is_left_alone_and_named() {
        for root in [temp_repo(), plain_folder()] {
            let outside = plain_folder();
            fs::create_dir(root.join("dir")).unwrap();
            fs::write(root.join("dir/a.txt"), "inside\n").unwrap();
            fs::write(root.join("other.txt"), "one\n").unwrap();
            fs::write(outside.join("a.txt"), "outside\n").unwrap();
            capture(&root, "link", 1).unwrap().unwrap();
            fs::remove_dir_all(root.join("dir")).unwrap();
            std::os::unix::fs::symlink(&outside, root.join("dir")).unwrap();
            fs::write(root.join("other.txt"), "two\n").unwrap();
            let (summary, _) = undo_to(&root, "link", 1).unwrap();
            assert!(summary.contains("Not covered by undo, left as they are: dir/"), "{summary}");
            assert_eq!(read(&root, "other.txt"), "one\n");
            assert_eq!(read(&outside, "a.txt"), "outside\n");
            assert!(root.join("dir").is_symlink());
        }
    }

    #[test]
    fn converted_files_there_is_no_time_to_read_are_named_and_read_later() {
        let root = temp_repo().canonicalize().unwrap();
        git_text(&root, &["config", "core.autocrlf", "true"]).unwrap();
        fs::write(root.join("win.txt"), "a\r\n").unwrap();
        commit_all(&root);
        let minute = Duration::from_secs(60);
        let skipped = |time| snapshot_reading(&root, minute, time, &BTreeSet::new(), false, GO).unwrap().record.skipped;
        assert!(skipped(Duration::ZERO).contains("win.txt"));
        assert!(skipped(minute).is_empty());
        // Saved once, it is not read again, so no time is needed.
        assert!(skipped(Duration::ZERO).is_empty());
    }

    fn git_ok(root: &Path, args: &[&str]) {
        let identity = ["-c", "user.name=Test", "-c", "user.email=test@example.invalid"];
        let status = Command::new("git").args(identity).args(args).current_dir(root).status().unwrap();
        assert!(status.success(), "{args:?}");
    }

    #[test]
    fn a_stale_ref_lock_does_not_stop_later_checkpoints() {
        let root = temp_repo();
        capture(&root, "locked", 1).unwrap().unwrap();
        fs::write(root.join(".git").join(PREFIX).join("locked/0002.lock"), "").unwrap();
        fs::write(root.join("tracked.txt"), "second\n").unwrap();
        assert_eq!(save(&root, "locked", None, now()).unwrap().unwrap().seq, 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn checkpoints_go_on_when_every_saved_one_is_damaged() {
        let root = temp_repo();
        let first = capture(&root, "ruined", 1).unwrap().unwrap();
        fs::write(root.join("tracked.txt"), "second\n").unwrap();
        let second = capture(&root, "ruined", 2).unwrap().unwrap();
        for sha in [first.commit_sha, second.commit_sha] {
            let object = root.join(".git/objects").join(&sha[..2]).join(&sha[2..]);
            fs::remove_file(&object).unwrap();
            fs::write(&object, "").unwrap();
        }
        assert!(list(&root, "ruined").unwrap().is_empty());
        // The same files in the same second would be the damaged commit itself.
        fs::write(root.join("tracked.txt"), "third\n").unwrap();
        assert_eq!(save(&root, "ruined", None, now()).unwrap().unwrap().seq, 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_executable_bit_git_ignores_does_not_stop_undo() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_repo();
        git_ok(&root, &["config", "core.filemode", "false"]);
        fs::set_permissions(root.join("tracked.txt"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(root.join("tracked.txt"), "edited\n").unwrap();
        capture(&root, "mode", 1).unwrap().unwrap();
        fs::write(root.join("tracked.txt"), "base\n").unwrap();
        undo_to(&root, "mode", 1).unwrap();
        assert_eq!(read(&root, "tracked.txt"), "edited\n");
        assert_eq!(fs::metadata(root.join("tracked.txt")).unwrap().permissions().mode() & 0o111, 0o111);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn putting_files_back_goes_on_past_one_that_fails() {
        let root = temp_repo();
        fs::write(root.join("a.txt"), "a\n").unwrap();
        fs::write(root.join("b.txt"), "b\n").unwrap();
        fs::write(root.join("c.txt"), "c\n").unwrap();
        let checkpoint = capture(&root, "back", 1).unwrap().unwrap();
        let mut plan = Plan {
            expected: read_tree_files_from_tree(&root, &checkpoint.tree_sha).unwrap(),
            writes: BTreeMap::new(),
            removals: Vec::new(),
            not_covered: BTreeSet::new(),
            blocked: BTreeSet::new(),
            modes: BTreeMap::new(),
        };
        for name in ["a.txt", "b.txt", "c.txt"] {
            fs::remove_file(root.join(name)).unwrap();
        }
        // Something now stands where one of them goes.
        fs::create_dir_all(root.join("b.txt/full")).unwrap();
        // One cannot be read any more.
        plan.expected.insert("d.txt".into(), TreeFile { oid: "0".repeat(40), executable: false });
        let touched = ["a.txt", "b.txt", "d.txt", "c.txt"].map(str::to_owned);
        let mut blobs = Blobs { root: &root, running: None, token: new_token().unwrap(), stuck: Vec::new() };
        assert!(roll_back(&root, &plan, &BTreeMap::new(), &Folders::new(), &touched, &mut blobs, GO).is_err());
        drop(blobs);
        assert!(root.join("b.txt/full").is_dir());
        assert_eq!((read(&root, "a.txt"), read(&root, "c.txt")), ("a\n".into(), "c\n".into()));
        fs::remove_dir_all(root).unwrap();
    }

    /// The global ignore file is found through `HOME`, so the body runs in a child test process.
    #[cfg(unix)]
    #[test]
    fn a_globally_ignored_file_is_left_alone() {
        const CHILD: &str = "TYPO_TEST_EXCLUDES_DIR";
        let Some(root) = std::env::var_os(CHILD).map(PathBuf::from) else {
            let root = temp_repo();
            let home = root.with_extension("home");
            fs::create_dir_all(&home).unwrap();
            fs::write(home.join("ignore"), "*.local\n").unwrap();
            fs::write(home.join(".gitconfig"), "[core]\n\texcludesFile = ~/ignore\n").unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "freepi::checkpoints::tests::a_globally_ignored_file_is_left_alone"])
                .env(CHILD, &root)
                .env("HOME", &home)
                .env_remove("XDG_CONFIG_HOME")
                .env_remove("GIT_CONFIG_GLOBAL")
                .status()
                .unwrap();
            fs::remove_dir_all(root).unwrap();
            fs::remove_dir_all(home).unwrap();
            assert!(status.success());
            return;
        };
        capture(&root, "ignore", 1).unwrap().unwrap();
        fs::write(root.join("notes.local"), "mine\n").unwrap();
        fs::write(root.join("tracked.txt"), "later\n").unwrap();
        undo_to(&root, "ignore", 1).unwrap();
        assert_eq!(read(&root, "notes.local"), "mine\n");
    }

    #[cfg(unix)]
    #[test]
    fn undo_back_removes_a_file_restored_where_a_tracked_link_was() {
        let root = temp_repo();
        std::os::unix::fs::symlink("tracked.txt", root.join("link")).unwrap();
        commit_all(&root);
        fs::remove_file(root.join("link")).unwrap();
        fs::write(root.join("link"), "a file now\n").unwrap();
        capture(&root, "link", 1).unwrap().unwrap();
        fs::remove_file(root.join("link")).unwrap();
        undo_to(&root, "link", 1).unwrap();
        assert!(root.join("link").is_file());
        undo_to(&root, "link", BEFORE_LAST_UNDO).unwrap();
        assert!(fs::symlink_metadata(root.join("link")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn undo_back_removes_a_restored_file_that_is_ignored() {
        let root = temp_repo();
        fs::write(root.join(".gitignore"), "*.cfg\n").unwrap();
        fs::write(root.join("app.cfg"), "settings\n").unwrap();
        git_ok(&root, &["add", "-f", ".gitignore", "app.cfg"]);
        git_ok(&root, &["commit", "-qm", "cfg"]);
        capture(&root, "ignored", 1).unwrap().unwrap();
        git_ok(&root, &["rm", "-q", "app.cfg"]);
        git_ok(&root, &["commit", "-qm", "gone"]);
        undo_to(&root, "ignored", 1).unwrap();
        assert!(root.join("app.cfg").exists());
        undo_to(&root, "ignored", BEFORE_LAST_UNDO).unwrap();
        assert!(!root.join("app.cfg").exists());
        undo_to(&root, "ignored", BEFORE_LAST_UNDO).unwrap();
        assert_eq!(read(&root, "app.cfg"), "settings\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_the_undone_ignore_rule_uncovers_is_named() {
        let root = temp_repo();
        capture(&root, "uncover", 1).unwrap().unwrap();
        fs::write(root.join("local.cfg"), "new\n").unwrap();
        fs::write(root.join(".gitignore"), "ignored.txt\nlocal.cfg\n").unwrap();
        let listed = preview(&root, "uncover", 1, GO).unwrap().unwrap().summary;
        assert!(listed.contains("local.cfg"), "{listed}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restoring_one_file_clears_the_folder_that_took_its_place() {
        let root = temp_repo();
        fs::write(root.join("d"), "file\n").unwrap();
        capture(&root, "one", 1).unwrap().unwrap();
        fs::remove_file(root.join("d")).unwrap();
        fs::create_dir(root.join("d")).unwrap();
        fs::write(root.join("d/x"), "inside\n").unwrap();
        fs::write(root.join("tracked.txt"), "later\n").unwrap();
        let listed = preview(&root, "one", 1, GO).unwrap().unwrap();
        restore(&root, "one", 1, &listed.current_tree_sha, Some("d"), GO).unwrap();
        assert_eq!(read(&root, "d"), "file\n");
        assert_eq!(read(&root, "tracked.txt"), "later\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_ignored_file_under_a_tracked_file_path_is_left_alone() {
        let root = temp_repo();
        fs::write(root.join("sub"), "a file\n").unwrap();
        commit_all(&root);
        fs::remove_file(root.join("sub")).unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/h"), "old\n").unwrap();
        capture(&root, "under", 1).unwrap().unwrap();
        fs::write(root.join(".gitignore"), "sub/\n").unwrap();
        fs::write(root.join("sub/h"), "new\n").unwrap();
        undo_to(&root, "under", 1).unwrap();
        assert_eq!(read(&root, "sub/h"), "new\n");
        assert_eq!(read(&root, ".gitignore"), "ignored.txt\n");
        fs::remove_dir_all(root).unwrap();
    }
}
