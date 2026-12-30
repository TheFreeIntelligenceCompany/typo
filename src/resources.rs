use crate::Error;
use json::JsonValue as Value;
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};
/// Read `auth.json` the way the mutable credential store does: a missing or
/// zero-length file is an empty store, and a JSON `null` document is rejected
/// when a credential is read from it.
pub(crate) fn auth_config(dir: &Path) -> Result<Value, Error> {
    let path = dir.join("auth.json");
    let text = match fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Value::new_object());
        }
        Err(error) => return Err(error.into()),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.is_empty() {
        return Ok(Value::new_object());
    }
    let value = json::parse(text).map_err(|e| format!("{}: {e}", path.display()))?;
    if value.is_null() {
        return Err(format!("{}: expected an auth object", path.display()).into());
    }
    Ok(value)
}

/// `auth_config` for listings: without a retired Claude sign-in. Never write
/// this back, or the record would be deleted from disk.
pub(crate) fn usable_auth_config(dir: &Path) -> Result<Value, Error> {
    let mut auth = auth_config(dir)?;
    drop_retired_logins(&mut auth);
    Ok(auth)
}

pub(crate) fn drop_retired_logins(auth: &mut Value) {
    if crate::connection::is_retired_claude_login(&auth["anthropic"]) {
        auth.remove("anthropic");
    }
}

/// Read `auth.json` under the same directory lock writers use. Callers holding
/// a lock of their own must use `auth_config` instead.
pub(crate) fn read_auth_config(
    dir: &Path,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    // Pi first reloads the store synchronously. If another live writer holds
    // it, the credential operation retries using the asynchronous lock policy.
    let _lock =
        match lock_json_with_timing(dir, "auth.json", "Lock wait cancelled", SYNC_LOCK, || {
            cancel.aborted()
        }) {
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::TimedOut) =>
            {
                lock_json(dir, "auth.json", "Lock wait cancelled", || cancel.aborted())?
            }
            result => result?,
        };
    auth_config(dir)
}

/// Read a configuration file that a project may supply. A link to a device or an
/// enormous file must not exhaust memory.
pub(crate) fn read_regular(path: &Path) -> std::io::Result<Vec<u8>> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err(std::io::Error::other(format!(
            "not a regular file under {} MiB",
            LIMIT >> 20
        )));
    }
    fs::read(path)
}

pub fn config(dir: &Path, name: &str) -> Result<Value, Error> {
    let path = dir.join(name);
    if name == "models.json" {
        return crate::model_config::load(&path);
    }
    let contents = read_regular(&path).and_then(|bytes| {
        if name == "settings.json" {
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        } else {
            String::from_utf8(bytes).map_err(|_| std::io::Error::other("not UTF-8 text; fix or delete it"))
        }
    });
    match contents {
        Ok(text) if name == "settings.json" && text.is_empty() => Ok(Value::new_object()),
        Ok(text) => {
            let input = if name == "settings.json" {
                text.strip_prefix('\u{feff}').unwrap_or(&text)
            } else {
                text.trim_start_matches('\u{feff}')
            };
            let mut value = json::parse(input).map_err(|e| format!("{}: {e}", path.display()))?;
            if name == "settings.json" {
                if !value.is_object() {
                    return Err(format!("{}: expected a settings object", path.display()).into());
                }
                migrate_settings(&mut value);
            }
            Ok(value)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::new_object()),
        Err(e) => Err(format!("{}: {e}", path.display()).into()),
    }
}

/// A broken settings scope still permits startup using defaults and the other scope.
/// Keep the strict reader for updates, so a subsequent write cannot discard the original.
pub(crate) fn runtime_settings(dir: &Path) -> Value {
    read_runtime_settings(dir, None)
}

fn read_runtime_settings(dir: &Path, previous: Option<&Value>) -> Value {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
    };
    static DIAGNOSTICS: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Default::default);
    let result = config(dir, "settings.json");
    let mut diagnostics = DIAGNOSTICS.lock().unwrap();
    match result {
        Ok(settings) => {
            diagnostics.remove(dir);
            settings
        }
        Err(error) => {
            let message = error.to_string();
            if diagnostics.get(dir) != Some(&message) {
                eprintln!("Warning: Invalid settings file {message}");
                diagnostics.insert(dir.to_owned(), message);
            }
            previous.cloned().unwrap_or_else(Value::new_object)
        }
    }
}

// Pi 1.0 migrates each settings file before applying project overrides.
fn migrate_settings(settings: &mut Value) {
    if settings.has_key("queueMode") && !settings.has_key("steeringMode") {
        settings["steeringMode"] = settings.remove("queueMode");
    }
    if !settings.has_key("transport")
        && let Some(enabled) = settings["websockets"].as_bool()
    {
        settings["transport"] = if enabled { "websocket" } else { "sse" }.into();
        settings.remove("websockets");
    }
    if settings["skills"].is_object() {
        let mut legacy = settings.remove("skills");
        if legacy.has_key("enableSkillCommands") && !settings.has_key("enableSkillCommands") {
            settings["enableSkillCommands"] = legacy.remove("enableSkillCommands");
        }
        let directories = legacy.remove("customDirectories");
        if directories.is_array() && !directories.is_empty() {
            settings["skills"] = directories;
        }
    }
    if settings["retry"].is_object() {
        let retry = &mut settings["retry"];
        let delay = retry.remove("maxDelayMs");
        if delay.is_number() && retry["provider"]["maxRetryDelayMs"].is_null() {
            if !retry["provider"].is_object() {
                let mut provider = Value::new_object();
                for (i, value) in retry["provider"].members().enumerate() {
                    provider[i.to_string()] = value.clone();
                }
                retry["provider"] = provider;
            }
            retry["provider"]["maxRetryDelayMs"] = delay;
        }
    }
}

pub(crate) fn offline(cli: bool) -> bool {
    cli || ["TYPO_OFFLINE", "PI_OFFLINE"].into_iter().any(|name| {
        std::env::var(name).is_ok_and(|value| {
            value == "1" || value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes")
        })
    })
}

pub fn agent_dir() -> Result<PathBuf, Error> {
    if let Some(dir) = env::var_os("TYPO_AGENT_DIR")
        .filter(|dir| !dir.is_empty())
        .or_else(|| env::var_os("PI_CODING_AGENT_DIR").filter(|dir| !dir.is_empty()))
    {
        // expandTildePath (normalizePath) also resolves file:// URLs.
        return crate::path_input::normalize(&dir.to_string_lossy());
    }
    crate::path_input::home_dir()
        .map(|home| home.join(".typo/agent"))
        .ok_or_else(|| "Missing agent directory".into())
}

pub(crate) fn migrate_managed_binaries(report: impl Fn(&str)) {
    let Ok(agent) = agent_dir() else { return };
    let tools = agent.join("tools");
    if !tools.exists() {
        return;
    }
    let bin = agent.join("bin");
    let mut moved = false;
    for name in ["fd", "rg", "fd.exe", "rg.exe"] {
        let old = tools.join(name);
        if !old.exists() || fs::create_dir_all(&bin).is_err() {
            continue;
        }
        let new = bin.join(name);
        if new.exists() {
            let _ = fs::remove_file(&old);
        } else if rename_without_replacing(&old, &new).is_ok() {
            moved = true;
        }
    }
    if moved {
        report("Migrated managed binaries tools/ → bin/");
    }
}

pub(crate) fn deprecated_extension_directories() -> Vec<String> {
    let mut warnings = Vec::new();
    for (label, root) in [
        ("Global", agent_dir().ok()),
        (
            "Project",
            env::current_dir().ok().map(|cwd| cwd.join(".pi")),
        ),
    ] {
        let Some(root) = root else { continue };
        if root.join("hooks").exists() {
            warnings.push(format!(
                "{label} hooks/ directory found. Hooks have been renamed to extensions."
            ));
        }
        if let Ok(mut tools) = fs::read_dir(root.join("tools"))
            && tools.any(|entry| {
                let Ok(entry) = entry else { return false };
                let name = entry.file_name();
                let name = name.to_string_lossy();
                !name.starts_with('.')
                    && !matches!(
                        name.to_ascii_lowercase().as_str(),
                        "fd" | "rg" | "fd.exe" | "rg.exe"
                    )
            })
        {
            warnings.push(format!("{label} tools/ directory contains custom tools. Custom tools have been merged into extensions."));
        }
    }
    warnings
}

/// Give `source` the name `destination`, or fail with `AlreadyExists` when anything has it, also
/// something that took the name a moment ago.
pub(crate) fn rename_without_replacing(source: &Path, destination: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    match rustix::fs::renameat_with(
        rustix::fs::CWD,
        source,
        rustix::fs::CWD,
        destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(std::io::Error::from)
    {
        // Not every disk can do this in one step.
        Err(error) if !matches!(error.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound | ErrorKind::PermissionDenied) => {}
        moved => return moved,
    }
    move_to_free_name(source, destination)
}

/// `rename_without_replacing` in steps, each of which fails when the name is taken. An ordinary
/// rename replaces a file, so files are never renamed here.
fn move_to_free_name(source: &Path, destination: &Path) -> std::io::Result<()> {
    let kind = fs::symlink_metadata(source)?.file_type();
    #[cfg(windows)]
    let folder = kind.is_dir() || std::os::windows::fs::FileTypeExt::is_symlink_dir(&kind);
    #[cfg(not(windows))]
    let folder = kind.is_dir();
    if folder {
        // The name is taken with an empty folder: the only thing that a folder can replace.
        fs::create_dir(destination)?;
        return fs::rename(source, destination).or_else(|error| {
            fs::remove_dir(destination).map_err(|_| std::io::Error::from(ErrorKind::AlreadyExists))?;
            // Some Windows disks replace no folder at all, and then no file with a folder either.
            if cfg!(windows) { fs::rename(source, destination) } else { Err(error) }
        });
    }
    // Fails while another program keeps the file from being removed, before it gets a second name,
    // and no program can start to do so until the first name is gone.
    #[cfg(windows)]
    let _removable = {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const OPEN_LINK_ITSELF: u32 = 0x0020_0000;
        fs::OpenOptions::new().access_mode(DELETE).custom_flags(OPEN_LINK_ITSELF).open(source)?
    };
    match fs::hard_link(source, destination) {
        Ok(()) => {}
        Err(error) if matches!(error.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => return Err(error),
        // A disk without links says so in many ways, also as "permission denied".
        Err(_) if kind.is_file() => copy_to_free_name(source, destination)?,
        Err(error) => return Err(error),
    }
    remove_first_name(source, destination).inspect_err(|_| {
        // The file did not move, so it must not have two names. Only if the second is still ours.
        if fs::read(source).ok().is_some_and(|was| fs::read(destination).is_ok_and(|now| now == was)) {
            let _ = fs::remove_file(destination);
        }
    })
}

#[cfg(not(windows))]
fn remove_first_name(source: &Path, _destination: &Path) -> std::io::Result<()> {
    fs::remove_file(source)
}

/// Older Windows removes no name of a read-only file. That belongs to the file, not to the name,
/// so the file gets it back at its new name.
#[cfg(windows)]
fn remove_first_name(source: &Path, destination: &Path) -> std::io::Result<()> {
    let Err(error) = fs::remove_file(source) else { return Ok(()) };
    let read_only = fs::symlink_metadata(source)?.permissions();
    if !read_only.readonly() {
        return Err(error);
    }
    let mut writable = read_only.clone();
    writable.set_readonly(false);
    fs::set_permissions(source, writable)?;
    let removed = fs::remove_file(source);
    let _ = fs::set_permissions(destination, read_only);
    removed
}

/// For a disk without links. The copy is made in a new file and only ever added to its end, so
/// nothing that another program saves under that name meanwhile is overwritten.
fn copy_to_free_name(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Seek};
    let mut from = fs::File::open(source)?;
    let mut options = fs::OpenOptions::new();
    options.read(true).append(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // Nobody else can open it until it is whole.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let mut to = options.open(destination).map_err(|error| match fs::symlink_metadata(destination) {
        // Windows says "permission denied" when a folder has the name.
        Ok(_) if error.kind() == ErrorKind::PermissionDenied => ErrorKind::AlreadyExists.into(),
        _ => error,
    })?;
    let copied = (|| {
        std::io::copy(&mut from, &mut to)?;
        let meta = from.metadata()?;
        // A disk may know no permissions, times or flush.
        let _ = meta.modified().and_then(|at| to.set_modified(at));
        let _ = to.set_permissions(meta.permissions());
        let _ = to.sync_all();
        from.rewind()?;
        to.rewind()?;
        let (mut from, mut to) = (BufReader::new(&from), BufReader::new(&to));
        loop {
            let (was, now) = (from.fill_buf()?, to.fill_buf()?);
            let count = was.len().min(now.len());
            if was[..count] != now[..count] || count == 0 && was.len() != now.len() {
                return Ok(false);
            }
            if count == 0 {
                return Ok(true);
            }
            from.consume(count);
            to.consume(count);
        }
    })();
    // On Windows nobody can have taken its place.
    let ours = cfg!(windows) || crate::permissions::same_open_file(&to, destination);
    drop(to);
    match copied {
        Ok(true) if ours => Ok(()),
        Err(error) if ours => {
            let _ = fs::remove_file(destination);
            Err(error)
        }
        // Another program saved a file there, or into this one.
        _ => Err(ErrorKind::AlreadyExists.into()),
    }
}

pub(crate) fn migrate_legacy_prompt_directories(report: impl Fn(&str)) {
    let locations = [
        ("Global", agent_dir().ok()),
        (
            "Project",
            env::current_dir().ok().map(|cwd| cwd.join(".pi")),
        ),
    ];
    for (label, directory) in locations {
        let Some(directory) = directory else { continue };
        let commands = directory.join("commands");
        let prompts = directory.join("prompts");
        // This runs before the trust decision, so a repository's link must not
        // lead the rename outside the project.
        let linked = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
        if label == "Project" && (linked(&directory) || linked(&commands)) {
            continue;
        }
        if !commands.exists() || prompts.exists() {
            continue;
        }
        match rename_without_replacing(&commands, &prompts) {
            Ok(()) => report(&format!("Migrated {label} commands/ → prompts/")),
            Err(error) => report(&format!(
                "Warning: Could not migrate {label} commands/ to prompts/: {error}"
            )),
        }
    }
}

pub(crate) fn initialize_auth_storage() {
    let Ok(agent) = agent_dir() else { return };
    let auth = agent.join("auth.json");
    if !auth.exists() {
        let _ = update_json_if(
            &agent,
            "auth.json",
            || Ok(Value::new_object()),
            |_| Ok(!auth.exists()),
        );
    }
}

/// Serialize read-modify-write operations across harnesses and publish complete JSON atomically.
pub fn update_global_settings(
    update: impl FnOnce(&mut Value) -> Result<(), Error>,
) -> Result<Value, Error> {
    update_json(&agent_dir()?, "settings.json", update)
}

pub fn update_json(
    dir: &Path,
    name: &str,
    update: impl FnOnce(&mut Value) -> Result<(), Error>,
) -> Result<Value, Error> {
    update_json_if(
        dir,
        name,
        || {
            if name == "auth.json" {
                auth_config(dir)
            } else {
                config(dir, name)
            }
        },
        |doc| {
            if !doc.is_object() {
                return Err(format!("Expected {name} to contain an object").into());
            }
            update(doc)?;
            Ok(true)
        },
    )
}

/// Write `auth.json` for something the user just did: a sign-in, a key, a
/// logout. A token refresh elsewhere can hold the lock for longer than the short
/// writers wait, and giving up would throw the new credential away.
pub(crate) fn update_auth_json(
    dir: &Path,
    update: impl FnOnce(&mut Value) -> Result<bool, Error>,
) -> Result<Value, Error> {
    let save = || -> Result<Value, Error> {
        let (path, lock) = lock_auth_json(dir, || false)?;
        update_json_if_locked(&lock, &path, "auth.json", || auth_config(dir), |doc| {
            // Adding a key to anything else would replace the whole file.
            if !doc.is_object() {
                return Err("Expected auth.json to contain an object".into());
            }
            update(doc)
        })
    };
    save().map_err(|error| name_unwritable(error, &dir.join("auth.json")))
}

/// A refused write names the file, not only "permission denied".
fn name_unwritable(error: Error, file: &Path) -> Error {
    match error.downcast_ref::<std::io::Error>() {
        Some(io) if io.kind() == std::io::ErrorKind::PermissionDenied => format!(
            "Could not save {}: permission denied. Check that you can write to that file and its folder.",
            file.display()
        )
        .into(),
        _ => error,
    }
}

/// Read under the writer lock and replace the file only when the callback requests a write.
pub fn update_json_if(
    dir: &Path,
    name: &str,
    read: impl FnOnce() -> Result<Value, Error>,
    update: impl FnOnce(&mut Value) -> Result<bool, Error>,
) -> Result<Value, Error> {
    update_json_with_indent(dir, name, || Ok((read()?, "  ".to_owned())), update)
}

#[derive(Clone, Copy)]
struct LockTiming {
    recover_legacy_files: bool,
    wait: Duration,
    stale: Duration,
    heartbeat: Option<Duration>,
}

// Pi's synchronous callback runs to completion without yielding to timers.
const SYNC_LOCK: LockTiming = LockTiming {
    recover_legacy_files: true,
    wait: Duration::from_millis(180),
    stale: Duration::from_secs(10),
    heartbeat: None,
};
const ASYNC_LOCK: LockTiming = LockTiming {
    recover_legacy_files: true,
    wait: Duration::from_secs(30),
    stale: Duration::from_secs(30),
    heartbeat: Some(Duration::from_secs(15)),
};
const LOCK_POLL: Duration = Duration::from_millis(20);

fn lock_path(path: &Path) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(".lock");
    PathBuf::from(value)
}

/// A configuration lock held the way Pi 1.0.0's `proper-lockfile` holds one:
/// an atomically created, empty directory at `<file>.lock`. The lock
/// directory itself stays empty for Pi interoperability; ownership is tracked
/// through the held directory handle and its identity instead of a marker file.
pub(crate) struct JsonLock {
    held: Arc<HeldLock>,
    heartbeat: Option<Heartbeat>,
}

impl JsonLock {
    fn acquire(path: PathBuf, timing: LockTiming) -> Result<Self, Error> {
        let handle = open_lock_dir(&path)?;
        let snapshot = snapshot_of(&handle)?;
        let held = Arc::new(HeldLock {
            path,
            identity: snapshot.identity,
            handle,
            compromised: AtomicBool::new(false),
            serial: Mutex::new(()),
        });
        let heartbeat = timing
            .heartbeat
            .map(|interval| Heartbeat::start(Arc::clone(&held), interval));
        Ok(Self { held, heartbeat })
    }

    /// Refuse to write through a guard whose lock directory was replaced or
    /// removed. `proper-lockfile` calls this state "compromised": the owner
    /// must stop touching both the lock and the credential file.
    pub(crate) fn ensure_owned(&self) -> Result<(), Error> {
        self.held.ensure_owned()
    }

    fn release(&mut self) {
        // Stop the heartbeat before looking at or removing the directory.
        self.heartbeat.take();
        self.held.release();
    }
}

impl Drop for JsonLock {
    fn drop(&mut self) {
        self.release();
    }
}

/// Like proper-lockfile, refresh the lock halfway through its stale interval.
struct Heartbeat {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Heartbeat {
    fn start(held: Arc<HeldLock>, interval: Duration) -> Self {
        let (stop, receiver) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            loop {
                match receiver.recv_timeout(interval) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !held.heartbeat() {
                            return;
                        }
                    }
                }
            }
        });
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LockIdentity {
    volume: u64,
    file: u64,
}

#[derive(Clone, Copy, Debug)]
struct LockSnapshot {
    identity: LockIdentity,
    modified: SystemTime,
    is_dir: bool,
}

/// The lock directory we created, plus a handle that keeps its identity stable
/// while the guard is alive. The handle is not used to block other processes;
/// Pi and Rust coordinate only through the directory itself.
struct HeldLock {
    path: PathBuf,
    identity: LockIdentity,
    handle: fs::File,
    compromised: AtomicBool,
    /// Serializes heartbeat, ownership checks, and release so a heartbeat can
    /// never touch a replacement after the guard has checked and removed it.
    serial: Mutex<()>,
}

impl HeldLock {
    fn ensure_owned(&self) -> Result<(), Error> {
        let _serial = self.serial.lock().unwrap();
        self.verify_locked()
    }

    fn heartbeat(&self) -> bool {
        let _serial = self.serial.lock().unwrap();
        if self.verify_locked().is_err() {
            return false;
        }
        // Touching the held handle updates the directory's mtime at `path`.
        // If the path was replaced, `verify_locked` has already marked the
        // guard compromised and we never follow the new directory.
        if self.handle.set_modified(SystemTime::now()).is_err() {
            self.mark_compromised();
            return false;
        }
        true
    }

    fn release(&self) {
        let _serial = self.serial.lock().unwrap();
        if self.compromised.load(Ordering::Acquire) {
            return;
        }
        match lock_snapshot(&self.path) {
            Ok(current) if current.is_dir && current.identity == self.identity => {}
            Ok(_) | Err(_) => {
                self.mark_compromised();
                return;
            }
        }

        // Move the directory aside before deleting it. If another owner
        // replaced the path after the check above, the tombstone reveals the
        // mismatch and the replacement is put back instead of being deleted.
        let tombstone = match tombstone_path(&self.path) {
            Ok(path) => path,
            Err(_) => {
                self.mark_compromised();
                return;
            }
        };
        match fs::rename(&self.path, &tombstone) {
            Ok(()) => {}
            Err(_) => {
                self.mark_compromised();
                return;
            }
        }
        let owned = lock_snapshot(&tombstone)
            .is_ok_and(|current| current.is_dir && current.identity == self.identity);
        if !owned {
            let _ = restore_displaced(&tombstone, &self.path);
            self.mark_compromised();
            return;
        }
        match fs::remove_dir(&tombstone) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                let _ = restore_displaced(&tombstone, &self.path);
                self.mark_compromised();
            }
        }
    }

    fn verify_locked(&self) -> Result<(), Error> {
        if self.compromised.load(Ordering::Acquire) {
            return Err(lost_lock(&self.path));
        }
        match lock_snapshot(&self.path) {
            Ok(current) if current.identity == self.identity => Ok(()),
            Ok(_) | Err(_) => {
                self.mark_compromised();
                Err(lost_lock(&self.path))
            }
        }
    }

    fn mark_compromised(&self) {
        self.compromised.store(true, Ordering::Release);
    }
}

fn lost_lock(path: &Path) -> Error {
    format!("Lost ownership of the {} lock", path.display()).into()
}

#[cfg(unix)]
pub(crate) fn open_lock_dir(path: &Path) -> std::io::Result<fs::File> {
    fs::File::open(path)
}

#[cfg(windows)]
pub(crate) fn open_lock_dir(path: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES, with FILE_FLAG_BACKUP_SEMANTICS
    // so a directory can be opened. The share mode is left at Rust's default,
    // which permits read, write and delete sharing.
    const FILE_READ_ATTRIBUTES: u32 = 0x0000_0080;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x0000_0100;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn open_lock_dir(path: &Path) -> std::io::Result<fs::File> {
    fs::File::open(path)
}

#[cfg(unix)]
fn identity_of(file: &fs::File) -> std::io::Result<LockIdentity> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok(LockIdentity {
        volume: metadata.dev(),
        file: metadata.ino(),
    })
}

#[cfg(windows)]
fn identity_of(file: &fs::File) -> std::io::Result<LockIdentity> {
    let info = winapi_util::file::information(file)?;
    Ok(LockIdentity {
        volume: u64::from(info.volume_serial_number()),
        file: info.file_index(),
    })
}

#[cfg(not(any(unix, windows)))]
fn identity_of(_file: &fs::File) -> std::io::Result<LockIdentity> {
    Ok(LockIdentity { volume: 0, file: 0 })
}

fn snapshot_of(file: &fs::File) -> std::io::Result<LockSnapshot> {
    let metadata = file.metadata()?;
    Ok(LockSnapshot {
        identity: identity_of(file)?,
        modified: metadata.modified()?,
        is_dir: metadata.is_dir(),
    })
}

fn lock_snapshot(path: &Path) -> std::io::Result<LockSnapshot> {
    let file = open_lock_dir(path)?;
    snapshot_of(&file)
}

fn is_stale(snapshot: &LockSnapshot, stale: Duration) -> bool {
    snapshot
        .modified
        .elapsed()
        .ok()
        .is_some_and(|age| age > stale)
}

fn tombstone_path(path: &Path) -> Result<PathBuf, Error> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::from("lock path has no parent"))?;
    let name = path
        .file_name()
        .map_or_else(|| "auth.json.lock".into(), |name| name.to_string_lossy());
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    Ok(parent.join(format!(
        ".{name}-reclaim-{:032x}.tmp",
        u128::from_be_bytes(nonce)
    )))
}

/// Reclaim an observed lock without removing a replacement another process has
/// just created or renewed. The candidate is first renamed to a unique
/// tombstone. The tombstone's identity and exact mtime must still match the
/// snapshot we observed; otherwise it is restored (or left at a recoverable
/// name if a fresh lock now occupies the original path).
fn reclaim_observed_lock(path: &Path, observed: &LockSnapshot) -> Result<bool, Error> {
    let tombstone = tombstone_path(path)?;
    match fs::rename(path, &tombstone) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    }

    let current = lock_snapshot(&tombstone);
    let unchanged = current.is_ok_and(|current| {
        current.is_dir == observed.is_dir
            && current.identity == observed.identity
            && current.modified == observed.modified
    });
    if !unchanged {
        restore_displaced(&tombstone, path)?;
        return Ok(false);
    }

    let remove = if observed.is_dir {
        fs::remove_dir
    } else {
        fs::remove_file
    };
    match remove(&tombstone) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(_) => {
            restore_displaced(&tombstone, path)?;
            Err(format!("Stale lock {} could not be removed", path.display()).into())
        }
    }
}

/// Put a displaced lock back at its original path. If another owner has
/// already created a fresh lock there, leave that lock alone and fail: the
/// displaced directory is retained under its tombstone name for inspection.
fn restore_displaced(tombstone: &Path, path: &Path) -> Result<(), Error> {
    match rename_without_replacing(tombstone, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "A new lock appeared at {} while reclaiming a stale lock; displaced directory kept at {}",
            path.display(),
            tombstone.display()
        )
        .into()),
        Err(error) => Err(error.into()),
    }
}

/// Reclaim a plain file at the lock path. Older typo builds used an advisory
/// `flock` on that file while Pi and current typo use a directory. Waiting
/// for the old flock keeps mixed-version profiles safe, and removing a released
/// file lets Pi and current typo acquire the lock afterwards.
fn reclaim_legacy_lock_file(path: &Path) -> Result<bool, Error> {
    let file = match fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    };
    match file.try_lock() {
        // Hold the advisory lock until the observed file has been unlinked.
        Ok(()) => reclaim_observed_lock(path, &snapshot_of(&file)?),
        Err(fs::TryLockError::WouldBlock) => Ok(false),
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Acquire `<dir>/<name>.lock`, waiting for other processes and honoring
/// cancellation while blocked. The returned guard removes the directory only
/// while it still owns it.
pub(crate) fn lock_json(
    dir: &Path,
    name: &str,
    cancelled: &str,
    cancel: impl FnMut() -> bool,
) -> Result<JsonLock, Error> {
    lock_json_with_timing(dir, name, cancelled, ASYNC_LOCK, cancel)
}

/// Acquire the installer's empty update.lock directory without waiting.
pub(crate) fn lock_managed_update(root: &Path) -> Result<JsonLock, Error> {
    let timing = LockTiming {
        recover_legacy_files: false,
        wait: Duration::ZERO,
        stale: Duration::from_secs(10),
        heartbeat: Some(Duration::from_secs(5)),
    };
    lock_json_with_timing(root, "update", "", timing, || false).map_err(|error| {
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut)
        {
            "Another managed Pi update is already running.".into()
        } else {
            error
        }
    })
}

fn lock_json_with_timing(
    dir: &Path,
    name: &str,
    cancelled: &str,
    timing: LockTiming,
    mut cancel: impl FnMut() -> bool,
) -> Result<JsonLock, Error> {
    fs::create_dir_all(dir)?;
    let path = lock_path(&dir.join(name));
    // A token refresh holds `auth.json.lock` across a network request and only
    // renews it every 15 seconds, so no writer may call it stale any sooner.
    let stale = if name == "auth.json" {
        timing.stale.max(ASYNC_LOCK.stale)
    } else {
        timing.stale
    };
    let start = Instant::now();
    loop {
        if cancel() {
            return Err(cancelled.into());
        }
        match fs::create_dir(&path) {
            Ok(()) => return JsonLock::acquire(path, timing),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let snapshot = match lock_snapshot(&path) {
            Ok(snapshot) => snapshot,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if snapshot.is_dir {
            if is_stale(&snapshot, stale) && reclaim_observed_lock(&path, &snapshot)? {
                continue;
            }
        } else if timing.recover_legacy_files && reclaim_legacy_lock_file(&path)? {
            continue;
        }
        if start.elapsed() >= timing.wait {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!(
                    "Timed out waiting for the {} lock",
                    dir.join(name).display()
                ),
            )
            .into());
        }
        std::thread::sleep(LOCK_POLL);
    }
}

fn json_write_path(dir: &Path, name: &str) -> Result<PathBuf, Error> {
    fs::create_dir_all(dir)?;
    let config_path = dir.join(name);
    Ok(match config_path.canonicalize() {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !config_path.is_symlink() => {
            config_path
        }
        Err(err) => return Err(err.into()),
    })
}

/// Acquire the credential lock and return the path the document is written to.
pub(crate) fn lock_auth_json(
    dir: &Path,
    cancel: impl FnMut() -> bool,
) -> Result<(PathBuf, JsonLock), Error> {
    let lock = lock_json(dir, "auth.json", "OAuth refresh cancelled", cancel)?;
    let path = json_write_path(dir, "auth.json")?;
    Ok((path, lock))
}

// Pi executes synchronous updates serially in its event loop. Rust callers
// on separate threads must queue before starting the filesystem lock deadline.
fn local_writer(dir: &Path, name: &str) -> Result<Arc<Mutex<()>>, Error> {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Weak},
    };
    static WRITERS: LazyLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    fs::create_dir_all(dir)?;
    let key = dir.canonicalize()?.join(name);
    let mut writers = WRITERS.lock().unwrap();
    writers.retain(|_, writer| writer.strong_count() != 0);
    if let Some(writer) = writers.get(&key).and_then(Weak::upgrade) {
        return Ok(writer);
    }
    let writer = Arc::new(Mutex::new(()));
    writers.insert(key, Arc::downgrade(&writer));
    Ok(writer)
}

/// The reader supplies the document's indentation while the writer lock is held.
pub fn update_json_with_indent(
    dir: &Path,
    name: &str,
    read: impl FnOnce() -> Result<(Value, String), Error>,
    update: impl FnOnce(&mut Value) -> Result<bool, Error>,
) -> Result<Value, Error> {
    let save = || -> Result<Value, Error> {
        let writer = local_writer(dir, name)?;
        let _turn = writer.lock().unwrap_or_else(|error| error.into_inner());
        let lock = lock_json_with_timing(dir, name, "Lock wait cancelled", SYNC_LOCK, || false)?;
        let path = json_write_path(dir, name)?;
        update_json_with_indent_locked(&lock, &path, name, read, update)
    };
    save().map_err(|error| name_unwritable(error, &dir.join(name)))
}

/// Write a document while the caller already holds the matching `lock_json`
/// guard. The refresh path keeps one lock across the provider call and the
/// write, as Pi does, so it cannot re-acquire here.
pub(crate) fn update_json_with_indent_locked(
    lock: &JsonLock,
    path: &Path,
    name: &str,
    read: impl FnOnce() -> Result<(Value, String), Error>,
    update: impl FnOnce(&mut Value) -> Result<bool, Error>,
) -> Result<Value, Error> {
    lock.ensure_owned()?;
    let (mut settings, indent) = read()?;
    if !update(&mut settings)? {
        return Ok(settings);
    }
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let temp = path.with_file_name(format!(".{name}-{:032x}.tmp", u128::from_be_bytes(nonce)));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(&temp)?;
    let result = (|| -> Result<(), Error> {
        if name == "auth.json" && settings.is_empty() {
            output.write_all(b"{}")?;
        } else if indent.bytes().all(|b| b == b' ') {
            writeln!(output, "{}", settings.pretty(indent.len().min(10) as u16))?;
        } else {
            for line in settings.pretty(1).lines() {
                let content = line.trim_start_matches(' ');
                writeln!(
                    output,
                    "{}{}",
                    indent.repeat(line.len() - content.len()),
                    content
                )?;
            }
        }
        // Credentials are owner-only on every write, whatever mode the file had; other files
        // keep theirs.
        if name != "auth.json"
            && let Ok(meta) = fs::metadata(&path)
        {
            output.set_permissions(meta.permissions())?;
        }
        output.sync_all()?;
        drop(output);
        // A takeover can replace the lock while the temporary file is being
        // written. Refuse the atomic replace in that case so a stale rotation
        // never overwrites the new owner's credential.
        lock.ensure_owned()?;
        if matches!(name, "models.json" | "settings.json") {
            crate::model_config::keep_comments(path, name == "models.json")?;
        }
        fs::rename(&temp, &path)?;
        // Also after a power loss: the token that was replaced may be used up.
        #[cfg(unix)]
        if name.ends_with("auth.json")
            && let Some(folder) = path.parent()
        {
            let _ = fs::File::open(folder).and_then(|folder| folder.sync_all());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map(|()| settings)
}

/// Read under a caller-held lock and replace the file only when requested.
pub(crate) fn update_json_if_locked(
    lock: &JsonLock,
    path: &Path,
    name: &str,
    read: impl FnOnce() -> Result<Value, Error>,
    update: impl FnOnce(&mut Value) -> Result<bool, Error>,
) -> Result<Value, Error> {
    update_json_with_indent_locked(lock, path, name, || Ok((read()?, "  ".to_owned())), update)
}

pub(crate) fn save_project_trust(
    dir: &Path,
    cwd: &Path,
    path: &Path,
    trusted: bool,
) -> Result<(), Error> {
    update_json(dir, "trust.json", |store| {
        saved_trust(store, cwd)?;
        if path != cwd {
            store.remove(&cwd.to_string_lossy());
        }
        store[path.to_string_lossy().as_ref()] = trusted.into();
        Ok(())
    })?;
    Ok(())
}

pub fn saved_trust<'a>(store: &Value, cwd: &'a Path) -> Result<Option<(&'a Path, bool)>, Error> {
    if !store.is_object()
        || store
            .entries()
            .any(|(_, v)| !v.is_null() && !v.is_boolean())
    {
        let file = agent_dir().map_or_else(|_| PathBuf::from("trust.json"), |dir| dir.join("trust.json"));
        return Err(format!("{} is not a valid trust list; fix or delete it", file.display()).into());
    }
    Ok(cwd.ancestors().find_map(|path| {
        store[path.to_string_lossy().as_ref()]
            .as_bool()
            .map(|value| (path, value))
    }))
}

/// A live global setting with an optional trusted project override.
#[derive(Clone)]
pub struct EnabledSetting {
    group: &'static str,
    global: std::sync::Arc<std::sync::atomic::AtomicBool>,
    project: Option<bool>,
}
impl EnabledSetting {
    pub fn new(group: &'static str, global_settings: &Value, project_settings: &Value) -> Self {
        let project = &project_settings[group];
        Self {
            group,
            global: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                global_settings[group]["enabled"].as_bool().unwrap_or(true),
            )),
            project: (project_settings.has_key(group)
                && (!project.is_object() || project.has_key("enabled")))
            .then(|| project["enabled"].as_bool().unwrap_or(true)),
        }
    }
    pub fn get(&self) -> bool {
        self.project
            .unwrap_or_else(|| self.global.load(std::sync::atomic::Ordering::Acquire))
    }
    pub fn set(&self, enabled: bool) -> Result<Value, Error> {
        let settings = update_global_settings(|settings| {
            if settings[self.group].is_null() {
                settings[self.group] = Value::new_object();
            }
            if !settings[self.group].is_object() {
                return Err(format!("Expected {} settings to be an object", self.group).into());
            }
            settings[self.group]["enabled"] = enabled.into();
            Ok(())
        })?;
        self.global
            .store(enabled, std::sync::atomic::Ordering::Release);
        Ok(settings)
    }
}

fn merge_objects(base: &mut Value, overrides: &Value) {
    for (key, value) in overrides.entries() {
        if base[key].is_object() && value.is_object() {
            merge_objects(&mut base[key], value);
        } else {
            base[key] = value.clone();
        }
    }
}

/// `defaultTools` as a list. A text such as `"read"` means that list too: it is reported as a
/// mistake, but it was written to limit the tools, so it must not turn all of them on.
pub(crate) fn tool_list(setting: &Value) -> Value {
    match setting.as_str() {
        Some(text) => text.split([',', ' ']).filter(|name| !name.is_empty()).collect::<Vec<_>>().into(),
        None => setting.clone(),
    }
}

pub fn merge_settings(global: &Value, project: &Value) -> Value {
    let mut merged = global.clone();
    merge_objects(&mut merged, project);
    let base = &tool_list(&global["defaultTools"]);
    let overrides = &tool_list(&project["defaultTools"]);
    if base.is_array() && !overrides.is_array() {
        merged["defaultTools"] = base.clone();
    } else if base.is_array()
        && overrides.is_array()
        && overrides.members().all(|value| {
            value
                .as_str()
                .is_some_and(|entry| entry.starts_with(['+', '-']))
        })
    {
        merged["defaultTools"] = base
            .members()
            .chain(overrides.members())
            .cloned()
            .collect::<Vec<_>>()
            .into();
    }
    merged
}

/// `.agents/skills` in the folder and the folders above it, except the user's own in their home.
/// These need trust too, so the trust prompt has to name them.
fn shared_skill_dirs(cwd: &Path) -> Vec<PathBuf> {
    let home = crate::path_input::home_dir().map(|h| h.join(".agents/skills"));
    let home_real = home.as_ref().and_then(|p| p.canonicalize().ok());
    // As the loader does: nothing above the repository's root is read.
    let root = cwd.ancestors().position(|a| a.join(".git").exists()).map_or(usize::MAX, |i| i + 1);
    cwd.ancestors()
        .take(root)
        .map(|a| a.join(".agents/skills"))
        .filter(|p| {
            Some(p) != home.as_ref()
                && p.exists()
                && home_real.as_ref().is_none_or(|home| p.canonicalize().ok().as_ref() != Some(home))
        })
        .collect()
}

/// Claude Code settings in the folder. A Claude Code agent started by Typo follows them, and
/// their hooks run commands, so they need trust like Typo's own.
pub(crate) fn has_claude_settings(cwd: &Path) -> bool {
    ["settings.json", "settings.local.json"].iter().any(|f| cwd.join(".claude").join(f).exists())
}

/// What a project folder would load and run if trusted, for the trust prompt. Items that run
/// code come first and are marked.
pub fn project_summary(cwd: &Path) -> Vec<(bool, String)> {
    // `--no-skills` loads none, so the trust prompt does not promise them.
    summary(cwd, !std::env::args_os().any(|a| a == "--no-skills" || a == "-ns"))
}

fn summary(cwd: &Path, skills: bool) -> Vec<(bool, String)> {
    let project = cwd.join(".pi");
    let count_dir = |name: &str| fs::read_dir(project.join(name)).map_or(0, |d| d.filter_map(Result::ok).filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count());
    let read = |name: &str| read_regular(&project.join(name)).ok().and_then(|t| json::parse(&String::from_utf8(t).ok()?).ok());
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut out = Vec::new();
    // Read exactly as the loader does. A file it rejects is skipped at load time (see
    // `read_runtime_settings`), so say so instead of calling it harmless.
    let plain_settings = config(&project, "settings.json").unwrap_or_else(|_| {
        out.push((true, ".pi/settings.json is not valid JSON; it is not loaded".to_owned()));
        Value::new_object()
    });
    {
        let settings = &plain_settings;
        let mut commands = 0;
        let mut events = Vec::new();
        for (event, groups) in settings["hooks"].entries() {
            let n: usize = groups.members().map(|g| g["hooks"].len()).sum();
            if n > 0 {
                commands += n;
                events.push(event.to_owned());
            }
        }
        if commands > 0 {
            out.push((true, format!("{} ({}) that {} on your machine", plural(commands, "hook command", "hook commands"), events.join(", "), if commands == 1 { "runs" } else { "run" })));
        }
        if settings["statusLine"].is_object() || settings["statusLine"].is_string() {
            out.push((true, "a status line command".to_owned()));
        }
    }
    let servers = read("mcp.json").map_or(0, |m| m["mcpServers"].len());
    if servers > 0 {
        out.push((true, format!("{} that Typo would start", plural(servers, "MCP server", "MCP servers"))));
    }
    let extensions = count_dir("extensions");
    if extensions > 0 {
        out.push((true, format!("{} that {} code", plural(extensions, "extension", "extensions"), if extensions == 1 { "runs" } else { "run" })));
    }
    let scripts = fs::read_dir(project.join("codemode"))
        .map_or(0, |d| d.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "js")).count());
    if scripts > 0 {
        out.push((true, format!("{} the agent can run", plural(scripts, "saved Code Mode tool", "saved Code Mode tools"))));
    }
    let workflows = count_dir("workflows");
    if workflows > 0 {
        out.push((true, format!("{} the agent can run", plural(workflows, "saved workflow", "saved workflows"))));
    }
    if let Some(harnesses) = read("harnesses.json") {
        let n = harnesses.len();
        if n > 0 {
            out.push((true, format!("{} to launch", plural(n, "external harness", "external harnesses"))));
        }
    }
    if has_claude_settings(cwd) {
        out.push((true, "Claude Code settings, for Claude Code agents".to_owned()));
    }
    for (name, one, many) in [("skills", "skill", "skills"), ("agents", "agent", "agents"), ("prompts", "prompt template", "prompt templates"), ("themes", "theme", "themes")] {
        let n = if name == "skills" && !skills { 0 } else { count_dir(name) };
        if n > 0 {
            out.push((false, plural(n, one, many)));
        }
    }
    for shared in shared_skill_dirs(cwd).into_iter().filter(|_| skills) {
        let n = fs::read_dir(&shared).map_or(0, |d| d.filter_map(Result::ok).filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count());
        if n > 0 {
            out.push((false, format!("{} from {}", plural(n, "skill", "skills"), shared.display())));
        }
    }
    if project.join("coordinators.json").exists() {
        out.push((false, "coordinator profiles (choose the model, tools and prompt)".to_owned()));
    }
    if read("permissions.json").is_some() {
        out.push((false, "permission rules".to_owned()));
    }
    for name in ["SYSTEM.md", "APPEND_SYSTEM.md"] {
        if project.join(name).exists() {
            out.push((false, format!("{name} (changes the system prompt)")));
        }
    }
    // Plain settings also apply once trusted; without this line the prompt said
    // "Nothing in it that Typo would load" while asking for trust.
    // Settings that choose or wrap a program, or load code, run code, so they lead with the other
    // code-running items instead of hiding in the plain list.
    const RUNS_CODE: [&str; 3] = ["shellCommandPrefix", "shellPath", "npmCommand"];
    // Packages and extension paths load code; entries that only disable do not.
    let loads_code = |key: &str, value: &Value| {
        RUNS_CODE.contains(&key)
            || key == "externalEditor"
            || (key == "packages" && !value.is_empty())
            || (key == "extensions" && value.members().any(|e| !e.as_str().is_some_and(|e| e.starts_with(['-', '!']))))
    };
    let code: Vec<&str> = plain_settings.entries().filter(|(k, v)| loads_code(k, v)).map(|(k, _)| k).collect();
    if !code.is_empty() {
        out.insert(0, (true, format!("settings that run commands ({})", code.join(", "))));
    }
    let keys: Vec<&str> = plain_settings
        .entries()
        .map(|(k, _)| k)
        .filter(|k| !matches!(*k, "hooks" | "statusLine") && !code.contains(k))
        .collect();
    if !keys.is_empty() {
        let shown = keys.iter().take(4).copied().collect::<Vec<_>>().join(", ");
        let more = if keys.len() > 4 { format!(" and {} more", keys.len() - 4) } else { String::new() };
        out.push((false, format!("settings ({shown}{more})")));
    }
    out
}

pub struct Resources {
    pub(crate) runtime_key: Option<std::sync::Arc<(String, String)>>,
    pub(crate) extension_sources: Vec<String>,
    /// A `/reload` keeps going when an `-e` path has since disappeared.
    pub(crate) reloading: bool,
    /// Ends the wait for extensions that are loading.
    pub(crate) cancel: crate::provider::Cancellation,
    no_extensions: bool,
    pub(crate) unavailable_packages:
        std::collections::HashMap<&'static str, std::collections::HashSet<String>>,
    pub(crate) bootstrap_host: Option<std::sync::Arc<crate::extensions::Host>>,
    pub(crate) inline_providers: Vec<(String, Value)>,
    pub cwd: PathBuf,
    pub agent: PathBuf,
    pub(crate) home: Option<PathBuf>,
    pub trusted: bool,
    pub resolved_project_trust: bool,
    /// Trusted, and the project had files that need trust. A project without any is
    /// `trusted` too, but nobody approved what may appear in it later.
    pub(crate) project_files_trusted: bool,
    merged_settings: Option<Value>,
    pub user_settings: Value,
    pub project_settings: Value,
}
impl Resources {
    #[cfg(test)]
    pub(crate) fn upstream_new(
        cwd: PathBuf,
        agent: PathBuf,
        extension_sources: Vec<String>,
        user_settings: Value,
        project_settings: Value,
    ) -> Self {
        Self {
            runtime_key: None,
            extension_sources,
            reloading: false,
            cancel: Default::default(),
            no_extensions: false,
            unavailable_packages: std::collections::HashMap::new(),
            bootstrap_host: None,
            inline_providers: Vec::new(),
            cwd,
            agent,
            home: None,
            trusted: true,
            resolved_project_trust: true,
            project_files_trusted: false,
            merged_settings: None,
            user_settings,
            project_settings,
        }
    }

    pub(crate) fn builtin_extension_enabled(&self, name: &str) -> bool {
        self.extension_sources.iter().any(|source| source == name)
            || (!self.no_extensions && crate::resource_paths::builtin_enabled(self, name))
    }

    pub(crate) fn package_available(&self, scope: &str, source: &str) -> bool {
        !self
            .unavailable_packages
            .get(scope)
            .is_some_and(|unavailable| unavailable.contains(source))
    }

    pub(crate) fn register_inline_provider(&mut self, id: impl Into<String>, config: Value) {
        let id = id.into();
        if let Some(existing) = self.inline_providers.iter_mut().find(|(k, _)| *k == id) {
            existing.1 = config;
        } else {
            self.inline_providers.push((id, config));
        }
    }

    pub fn providers(&self) -> crate::catalog::ProviderRegistrations {
        let mut registry = self
            .bootstrap_host
            .as_ref()
            .map(|host| {
                let mut providers = host.providers.clone();
                providers.host = std::sync::Arc::downgrade(host);
                providers
            })
            .unwrap_or_default();
        for (id, config) in &self.inline_providers {
            registry.register_provider(id, config.clone());
        }
        registry.runtime_key = self.runtime_key.clone();
        registry.llama = self.builtin_extension_enabled("builtin:llama.cpp");
        registry
    }

    pub fn initial_theme<'a>(&'a self, args: &'a typo::Args) -> Option<&'a str> {
        use std::io::IsTerminal;
        if args.is_interactive(
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
        ) && let Some(theme) = args.use_theme.as_deref()
        {
            return Some(theme);
        }
        self.setting("theme").as_str()
    }
    pub fn setting(&self, key: &str) -> &Value {
        &self.effective_settings()[key]
    }

    pub fn effective_settings(&self) -> &Value {
        self.merged_settings.as_ref().unwrap_or(&self.user_settings)
    }

    /// Whether `defaultTools` leaves the default subagent tools on: unset, or
    /// only `+name`/`-name` changes that remove none of them.
    pub(crate) fn default_tools_keep_subagents(setting: &Value) -> bool {
        let setting = tool_list(setting);
        !setting.is_array()
            || !setting.is_empty()
                && setting.members().all(|t| {
                    t.as_str()
                        .is_some_and(|s| {
                        s.starts_with('+')
                            || s.strip_prefix('-')
                                .is_some_and(|name| !crate::subagent::is_subagent_tool(name))
                    })
                })
    }

    pub fn initial_tool_names(&self, args: &typo::Args) -> Vec<String> {
        if args.tool_allowlist || args.no_tools || args.no_builtin_tools {
            return args.tools.clone();
        }
        const BASE: [&str; 4] = ["read", "bash", "edit", "write"];
        let configured = tool_list(self.setting("defaultTools"));
        let entries: Vec<_> = configured.members().filter_map(Value::as_str).collect();
        let mut names: Vec<_> = entries
            .iter()
            .copied()
            .filter(|s| !s.starts_with(['+', '-']))
            .collect();
        // Any other value, such as `true`, counts as unset and is reported.
        if !configured.is_array()
            || names.is_empty() && !entries.is_empty()
        {
            names.extend(BASE);
        }
        for entry in entries {
            if let Some(name) = entry.strip_prefix('+') {
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            } else if let Some(name) = entry.strip_prefix('-')
                && let Some(index) = names.iter().position(|n| *n == name)
            {
                names.remove(index);
            }
        }
        names.into_iter().map(str::to_owned).collect()
    }

    /// The search tools read-only mode may add: none when the user chose the tools.
    pub(crate) fn read_only_tool_names(&self, args: &typo::Args) -> Vec<&'static str> {
        let configured = tool_list(self.setting("defaultTools"));
        let entries: Vec<_> = configured.members().filter_map(Value::as_str).collect();
        if args.tool_allowlist
            || args.no_tools
            || args.no_builtin_tools
            || entries.iter().any(|entry| !entry.starts_with(['+', '-']))
        {
            return Vec::new();
        }
        let dropped = |name: &str| {
            args.exclude_tools.iter().any(|x| x == name)
                || entries.iter().any(|entry| entry.strip_prefix('-') == Some(name))
        };
        ["grep", "find", "ls"].into_iter().filter(|name| !dropped(name)).collect()
    }

    pub fn load(cwd: &Path, decision: Option<bool>) -> Result<Self, Error> {
        Self::resolve(cwd, decision, false, None, false, None, None)
    }

    /// Build resources for a test fixture without reading process-wide paths.
    /// Production loads resolve the agent directory and home from the environment.
    #[cfg(test)]
    pub(crate) fn load_in(
        cwd: &Path,
        agent: &Path,
        home: &Path,
        decision: Option<bool>,
    ) -> Result<Self, Error> {
        let mut resources = Self::resolve(cwd, decision, false, None, false, None, Some(agent))?;
        resources.home = Some(home.to_owned());
        Ok(resources)
    }

    /// Build resources with the same command-line resource selection that
    /// production passes to `for_session`, while keeping fixture paths isolated.
    #[cfg(test)]
    pub(crate) fn load_in_with_args(
        cwd: &Path,
        agent: &Path,
        home: &Path,
        decision: Option<bool>,
        args: &typo::Args,
    ) -> Result<Self, Error> {
        let mut resources =
            Self::resolve(cwd, decision, false, Some(args), false, None, Some(agent))?;
        resources.home = Some(home.to_owned());
        Ok(resources)
    }

    pub fn for_session(cwd: &Path, args: &typo::Args) -> Result<Self, Error> {
        Self::session_settings(cwd, args, None)
    }

    pub fn session_settings(
        cwd: &Path,
        args: &typo::Args,
        previous: Option<(&Value, &Value)>,
    ) -> Result<Self, Error> {
        use std::io::IsTerminal;
        let interactive = cfg!(unix)
            && !args.help
            && args.list_models.is_none()
            && !args.print
            && !matches!(args.mode.as_deref(), Some("json" | "rpc"))
            && std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal();
        Self::resolve(
            cwd,
            args.project_trust_override,
            interactive,
            Some(args),
            true,
            previous,
            None,
        )
    }

    pub(crate) fn for_package_command(cwd: &Path, approval: Option<bool>) -> Result<Self, Error> {
        use std::io::IsTerminal;
        // Not the first start of Typo: Ctrl+C at the trust question means "not trusted".
        crate::modal::first_start_over();
        let interactive =
            cfg!(unix) && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
        let args = typo::Args {
            project_trust_override: approval,
            ..Default::default()
        };
        Self::resolve(cwd, approval, interactive, Some(&args), false, None, None)
    }

    fn resolve(
        cwd: &Path,
        decision: Option<bool>,
        interactive: bool,
        args: Option<&typo::Args>,
        activate_packages: bool,
        previous: Option<(&Value, &Value)>,
        agent_override: Option<&Path>,
    ) -> Result<Self, Error> {
        let agent = std::path::absolute(agent_override.unwrap_or(&agent_dir()?))?;
        // A saved session may name its workspace through a symlink. Trust and
        // ancestor resource discovery must follow the same physical directory.
        let cwd = cwd.canonicalize()?;
        let project = cwd.join(".pi");
        let has_resources = [
            "settings.json",
            "mcp.json",
            "harnesses.json",
            "coordinators.json",
            "permissions.json",
            "extensions",
            "codemode",
            "workflows",
            "skills",
            "agents",
            "prompts",
            "themes",
            "SYSTEM.md",
            "APPEND_SYSTEM.md",
        ]
        .iter()
        .any(|f| project.join(f).exists())
            || !shared_skill_dirs(&cwd).is_empty()
            || has_claude_settings(&cwd);
        let user_settings = read_runtime_settings(&agent, previous.map(|(global, _)| global));
        let mut resources = Self {
            runtime_key: None,
            reloading: false,
            cancel: Default::default(),
            no_extensions: args.is_some_and(|a| a.no_extensions),
            extension_sources: args.map(|a| a.extension.clone()).unwrap_or_default(),
            cwd,
            agent,
            home: None,
            merged_settings: None,
            user_settings,
            trusted: false,
            resolved_project_trust: false,
            project_files_trusted: false,
            unavailable_packages: Default::default(),
            project_settings: Value::Null,
            bootstrap_host: None,
            inline_providers: Vec::new(),
        };
        // Extensions must see the same stored terminal overrides as the
        // native renderer. Project settings can refine this after trust.
        crate::terminal_image::configure_from_settings(resources.setting("terminal"));
        let mut packages = crate::package_startup::Preparation::default();
        let extension_decision = if decision.is_none()
            && has_resources
            && let Some(args) = args
        {
            packages.run(&mut resources, args, activate_packages)?;
            crate::extensions::Extensions::project_trust(&mut resources, args, interactive)?
        } else {
            None
        };
        resources.resolved_project_trust = decision.is_none() && has_resources;
        resources.trusted = match decision.or(extension_decision) {
            Some(d) => d,
            None if !has_resources => true,
            None => {
                let store = config(&resources.agent, "trust.json")?;
                let decision = saved_trust(&store, &resources.cwd)?.map(|(_, decision)| decision);
                match decision {
                    Some(d) => d,
                    None => match resources.user_settings["defaultProjectTrust"].as_str() {
                        Some("always") => true,
                        Some("never") => false,
                        _ if interactive => {
                            let answer = crate::session_picker::select_trust(&resources.cwd, None, args.and_then(|a| a.use_theme.as_deref()))?;
                            if crate::modal::quit_requested() {
                                // Stops the load; `run_cli` exits quietly.
                                return Err("Stopped at the trust question.".into());
                            }
                            answer.unwrap_or(false)
                        }
                        _ => false,
                    },
                }
            }
        };
        resources.project_files_trusted = resources.trusted && has_resources;
        if resources.trusted {
            resources.project_settings =
                read_runtime_settings(&project, previous.map(|(_, project)| project));
            if resources.project_settings.entries().next().is_some() {
                let mut merged = merge_settings(&resources.user_settings, &resources.project_settings);
                crate::permissions::restrict_project_settings(
                    &resources.agent,
                    &resources.user_settings,
                    &resources.project_settings,
                    &mut merged,
                );
                resources.merged_settings = Some(merged);
            }
        }
        crate::terminal_image::configure_from_settings(resources.setting("terminal"));
        if activate_packages && let Some(args) = args {
            packages.run(&mut resources, args, activate_packages)?;
        }
        Ok(resources)
    }
    pub fn discover(&self, name: &str) -> Option<PathBuf> {
        let local = self.cwd.join(".pi").join(name);
        if self.trusted && local.is_file() {
            return Some(local);
        }
        let path = self.agent.join(name);
        path.is_file().then_some(path)
    }
}
pub fn read_text(path: &Path) -> Option<String> {
    match read_regular(path) {
        Ok(bytes) => Some(
            String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                .into_owned(),
        ),
        Err(e) => {
            eprintln!("Warning: Could not read {}: {e}", path.display());
            None
        }
    }
}

pub(crate) fn read_frontmatter(path: &Path) -> Result<(yaml_rust::Yaml, String), Error> {
    frontmatter(&String::from_utf8_lossy(&fs::read(path)?))
}

fn frontmatter_parse_error(yaml: &str, error: yaml_rust::ScanError) -> Error {
    use yaml_rust::scanner::{Scanner, Token, TokenType};
    let cause = error.to_string();
    let (message, index) = if cause.starts_with("mapping values are not allowed in this context") {
        // The scanner reports the second colon. Pi points to the value
        // that was parsed as a second mapping on the same line.
        match Scanner::new(yaml.chars()).last() {
            Some(Token(mark, TokenType::Scalar(_, _))) if mark.line() == error.marker().line() => (
                "Nested mappings are not allowed in compact mappings",
                mark.index(),
            ),
            _ => return error.into(),
        }
    } else if error.marker().index() >= yaml.chars().count() {
        let message = if cause.starts_with("while parsing a flow sequence") {
            "Flow sequence in block collection must be sufficiently indented and end with a ]"
        } else if cause.starts_with("while parsing a flow mapping") {
            "Flow map in block collection must be sufficiently indented and end with a }"
        } else {
            return error.into();
        };
        (message, error.marker().index())
    } else {
        return error.into();
    };
    let byte = yaml
        .char_indices()
        .nth(index)
        .map_or(yaml.len(), |(offset, _)| offset);
    let prefix = &yaml[..byte];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let preceding = prefix.rsplit('\n').next().unwrap_or("");
    let column = preceding.encode_utf16().count();
    let text = &yaml[byte - preceding.len()..];
    let mut excerpt: Vec<_> = text
        .split('\n')
        .next()
        .unwrap_or("")
        .encode_utf16()
        .collect();
    let mut pointer = column;
    if column >= 60 && excerpt.len() > 80 {
        let start = (column - 39).min(excerpt.len() - 79);
        excerpt.drain(..start - 1);
        excerpt[0] = '…' as u16;
        pointer -= start - 1;
    }
    if excerpt.len() > 80 {
        excerpt.truncate(80);
        excerpt[79] = '…' as u16;
    }
    let mut snippet = String::new();
    if line > 1
        && excerpt[..pointer]
            .iter()
            .all(|&unit| unit == u16::from(b' '))
    {
        let previous = prefix[..prefix.len() - preceding.len() - 1]
            .rsplit('\n')
            .next()
            .unwrap_or("");
        let previous: Vec<_> = previous.encode_utf16().take(80).collect();
        if previous.len() == 80 {
            snippet.push_str(&String::from_utf16_lossy(&previous[..79]));
            snippet.push('…');
        } else {
            snippet.push_str(&String::from_utf16_lossy(&previous));
        }
        snippet.push('\n');
    }
    snippet.push_str(&String::from_utf16_lossy(&excerpt));
    let mut result = format!("{message} at line {line}, column {}", column + 1);
    if snippet.chars().any(|c| c != ' ') {
        result.push_str(&format!(":\n\n{snippet}\n{}^\n", " ".repeat(pointer)));
    }
    result.into()
}

/// The YAML loader copies an anchored value at every alias, so a few lines can ask
/// for billions of values. Count what loading would build first.
/// yaml-rust reads nesting by recursion, and a deep enough file overflows the stack.
/// Its scanner does not, so the depth is counted there first.
pub(crate) fn yaml_too_deep(source: &str) -> bool {
    use yaml_rust::scanner::{Scanner, TokenType};
    let mut depth = 0u32;
    Scanner::new(source.chars()).any(|token| {
        match token.1 {
            TokenType::BlockSequenceStart | TokenType::BlockMappingStart | TokenType::FlowSequenceStart | TokenType::FlowMappingStart => depth += 1,
            TokenType::BlockEnd | TokenType::FlowSequenceEnd | TokenType::FlowMappingEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth > 100
    })
}

fn check_alias_expansion(source: &str) -> Result<(), Error> {
    use yaml_rust::parser::{Event, MarkedEventReceiver, Parser};
    #[derive(Default)]
    struct Count {
        open: Vec<(usize, u64)>,
        anchors: std::collections::HashMap<usize, u64>,
        total: u64,
    }
    impl Count {
        fn add(&mut self, anchor: usize, size: u64) {
            if anchor > 0 {
                self.anchors.insert(anchor, size);
            }
            let total = match self.open.last_mut() {
                Some((_, total)) => total,
                None => &mut self.total,
            };
            *total = total.saturating_add(size);
        }
    }
    impl MarkedEventReceiver for Count {
        fn on_event(&mut self, event: Event, _: yaml_rust::scanner::Marker) {
            match event {
                Event::Scalar(_, _, anchor, _) => self.add(anchor, 1),
                Event::Alias(anchor) => {
                    let size = self.anchors.get(&anchor).copied().unwrap_or(1);
                    self.add(0, size);
                }
                Event::SequenceStart(anchor) | Event::MappingStart(anchor) => {
                    self.open.push((anchor, 1));
                }
                Event::SequenceEnd | Event::MappingEnd => {
                    if let Some((anchor, size)) = self.open.pop() {
                        self.add(anchor, size);
                    }
                }
                _ => {}
            }
        }
    }
    let mut count = Count::default();
    // A syntax error is reported by the loader, with its position.
    let _ = Parser::new(source.chars()).load(&mut count, true);
    if count.total > 100_000 {
        return Err("YAML aliases expand to too many values".into());
    }
    Ok(())
}

fn frontmatter(text: &str) -> Result<(yaml_rust::Yaml, String), Error> {
    use yaml_rust::{Yaml, YamlLoader};
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    if let Some((yaml, body)) = text.strip_prefix("---").and_then(|s| s.split_once("\n---")) {
        let yaml = yaml
            .chars()
            .next()
            .map_or("", |first| &yaml[first.len_utf8()..]);
        // yaml-rust needs a final line break to apply the normal clipping
        // rule to a block scalar at EOF, including a final |+ or >+ value.
        let terminated;
        let source = if yaml.ends_with('\n') || yaml.is_empty() {
            yaml
        } else {
            terminated = format!("{yaml}\n");
            &terminated
        };
        if yaml_too_deep(source) {
            return Err("YAML frontmatter is nested more than 100 levels deep".into());
        }
        check_alias_expansion(source)?;
        let fields = YamlLoader::load_from_str(source)
            .map_err(|error| frontmatter_parse_error(yaml, error))?
            .into_iter()
            .next()
            .filter(|v| *v != Yaml::Null)
            .unwrap_or_else(|| Yaml::Hash(Default::default()));
        return Ok((
            fields,
            body.trim_matches(typo::ecmascript_whitespace).to_owned(),
        ));
    }
    Ok((Yaml::Hash(Default::default()), text))
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn auth_json_is_owner_only_after_every_write() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("typo-auth-mode-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("auth.json"), "{}").unwrap();
        fs::set_permissions(dir.join("auth.json"), fs::Permissions::from_mode(0o644)).unwrap();
        update_auth_json(&dir, |doc| {
            doc["x"] = json::object! {"type":"api_key",key:"made-up"};
            Ok(true)
        }).unwrap();
        assert_eq!(fs::metadata(dir.join("auth.json")).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    use super::*;
    use json::object;

    /// Both ways for a disk that cannot rename without replacing: with a second name, and by copying.
    #[test]
    fn moving_in_steps_never_replaces_what_has_the_name() {
        let dir = std::env::temp_dir().join(format!("typo-free-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("empty")).unwrap();
        let (from, to) = (dir.join("from"), dir.join("to"));
        let by_copy = |from: &Path, to: &Path| copy_to_free_name(from, to).and_then(|()| remove_first_name(from, to));
        for (way, moves) in [("steps", &move_to_free_name as &dyn Fn(&Path, &Path) -> std::io::Result<()>), ("copy", &by_copy)] {
            fs::write(&from, vec![7; 100_000]).unwrap();
            let set = |path: &Path, read_only: bool| {
                let mut permissions = fs::metadata(path).unwrap().permissions();
                permissions.set_readonly(read_only);
                fs::set_permissions(path, permissions).unwrap();
            };
            set(&from, true);
            moves(&from, &to).unwrap();
            assert!(!from.exists() && fs::metadata(&to).unwrap().permissions().readonly(), "{way}");
            assert_eq!(fs::read(&to).unwrap(), vec![7; 100_000], "{way}");
            set(&to, false);
            fs::write(&from, "mine").unwrap();
            for taken in [&to, &dir.join("empty")] {
                assert_eq!(moves(&from, taken).unwrap_err().kind(), ErrorKind::AlreadyExists, "{way}");
            }
            assert_eq!((fs::read(&from).unwrap(), fs::read(&to).unwrap().len()), (b"mine".to_vec(), 100_000), "{way}");
            fs::remove_file(&to).unwrap();

            // Two at once: one gets the name, and the other's file stays where it was.
            for round in 0..50 {
                let start = std::sync::Barrier::new(2);
                let won: Vec<bool> = std::thread::scope(|scope| {
                    let move_one = |mine: PathBuf| {
                        fs::write(&mine, mine.as_os_str().as_encoded_bytes()).unwrap();
                        start.wait();
                        move_or_taken(way, &mine, &dir.join("place"))
                    };
                    let all = ["one", "two"].map(|name| dir.join(name)).map(|mine| scope.spawn(move || move_one(mine)));
                    all.into_iter().map(|thread| thread.join().unwrap()).collect()
                });
                assert_ne!(won[0], won[1], "{way} {round}");
                let (winner, loser) = if won[0] { ("one", "two") } else { ("two", "one") };
                assert_eq!(fs::read(dir.join("place")).unwrap(), dir.join(winner).as_os_str().as_encoded_bytes());
                assert!(!dir.join(winner).exists() && dir.join(loser).exists(), "{way} {round}");
                fs::remove_file(dir.join("place")).unwrap();
            }
        }
        // Folders, with what is in them.
        fs::create_dir(dir.join("old")).unwrap();
        fs::write(dir.join("old/file"), "x").unwrap();
        assert_eq!(move_to_free_name(&dir.join("old"), &dir.join("empty")).unwrap_err().kind(), ErrorKind::AlreadyExists);
        move_to_free_name(&dir.join("old"), &dir.join("new")).unwrap();
        assert!(dir.join("new/file").exists() && !dir.join("old").exists());
        assert_eq!(move_to_free_name(&dir.join("gone"), &dir.join("other")).unwrap_err().kind(), ErrorKind::NotFound);
        fs::remove_dir_all(dir).unwrap();
    }

    fn move_or_taken(way: &str, from: &Path, to: &Path) -> bool {
        let moved = match way {
            "steps" => move_to_free_name(from, to),
            _ => copy_to_free_name(from, to).and_then(|()| remove_first_name(from, to)),
        };
        match moved {
            Ok(()) => true,
            // On Windows, the other one may be opening the name at this moment.
            Err(error) if error.kind() == ErrorKind::AlreadyExists || cfg!(windows) => false,
            Err(error) => panic!("{way}: {error}"),
        }
    }

    /// A program that has the file open without letting it be removed: it keeps its one name.
    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_removed_gets_no_second_name() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("typo-held-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::write(&from, "x").unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(3).open(&from).unwrap();
        assert!(rename_without_replacing(&from, &to).is_err());
        assert!(from.exists() && !to.exists());
        drop(held);
        rename_without_replacing(&from, &to).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_project_with_only_saved_scripts_or_workflows_still_needs_trust() {
        for (folder, file) in [("codemode", "run_tests.js"), ("workflows", "build.json")] {
            let root = std::env::temp_dir().join(format!("typo-trust-{folder}-{}-{}", std::process::id(), crate::session::millis()));
            let (agent, cwd) = (root.join("agent"), root.join("project"));
            fs::create_dir_all(&agent).unwrap();
            fs::create_dir_all(cwd.join(".pi").join(folder)).unwrap();
            fs::write(cwd.join(".pi").join(folder).join(file), "x").unwrap();
            let resources = Resources::load_in(&cwd, &agent, &root, None).unwrap();
            assert!(!resources.trusted, "{folder}");
            assert!(project_summary(&cwd)[0].0, "{folder} is listed as running code");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_project_with_only_coordinator_profiles_still_needs_trust() {
        let root = std::env::temp_dir().join(format!("typo-trust-coordinators-{}-{}", std::process::id(), crate::session::millis()));
        let (agent, cwd) = (root.join("agent"), root.join("project"));
        fs::create_dir_all(&agent).unwrap();
        fs::create_dir_all(cwd.join(".pi")).unwrap();
        let profile = r#"{"profiles":[{"name":"theirs","coordinator":{"provider":"p","model":"m"},"agents":[]}]}"#;
        fs::write(cwd.join(".pi/coordinators.json"), profile).unwrap();
        assert!(project_summary(&cwd)[0].1.starts_with("coordinator profiles"));
        let named = |approve| {
            let resources = Resources::load_in(&cwd, &agent, &root, approve).unwrap();
            let store = crate::coordinator::CoordinatorStore::load(&resources, None);
            (resources.trusted, store.profiles.iter().any(|profile| profile.name == "theirs"))
        };
        assert_eq!(named(None), (false, false));
        assert_eq!(named(Some(true)), (true, true));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn settings_that_load_code_are_never_folded_into_the_and_more_list() {
        let cwd = std::env::temp_dir().join(format!("typo-summary-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(cwd.join(".pi")).unwrap();
        fs::write(
            cwd.join(".pi/settings.json"),
            r#"{"theme":"dark","retry":{},"compaction":{},"terminal":{},"packages":["npm:x"],"extensions":["x.ts"]}"#,
        )
        .unwrap();
        let summary = project_summary(&cwd);
        assert_eq!(summary[0], (true, "settings that run commands (packages, extensions)".to_owned()), "{summary:?}");
        fs::remove_dir_all(&cwd).unwrap();
    }

    #[test]
    fn frontmatter_matches_upstream_fields_newlines_and_body_boundaries() {
        let (fields, body) = frontmatter(
            "---\nname: \"skill-name\"\ndescription: 'A desc'\nfoo-bar: value\n---\n\nBody text",
        )
        .unwrap();
        assert_eq!(fields["name"].as_str(), Some("skill-name"));
        assert_eq!(fields["description"].as_str(), Some("A desc"));
        assert_eq!(fields["foo-bar"].as_str(), Some("value"));
        assert_eq!(body, "Body text");
        let (fields, body) =
            frontmatter("---\ndescription: |\n  Line one\n  Line two\n---\n\nBody").unwrap();
        assert_eq!(fields["description"].as_str(), Some("Line one\nLine two\n"));
        assert_eq!(body, "Body");
        for (input, expected) in [
            (
                "---\r\nname: test\r\n---\r\nLine one\r\nLine two",
                "Line one\nLine two",
            ),
            ("Just text\nsecond line", "Just text\nsecond line"),
            (
                "---\nname: test\nBody without terminator",
                "---\nname: test\nBody without terminator",
            ),
            ("---\nkey: value\n---\n\nBody\n", "Body"),
            ("\n  No frontmatter body  \n", "\n  No frontmatter body  \n"),
            ("\u{feff}\u{feff}literal BOM", "\u{feff}literal BOM"),
            (
                "---\n---\n\u{feff}\u{85}body\u{85}\u{feff}",
                "\u{85}body\u{85}",
            ),
        ] {
            assert_eq!(frontmatter(input).unwrap().1, expected);
        }
        for yaml in ["", "# just a comment", "null"] {
            let (fields, _) = frontmatter(&format!("---\n{yaml}\n---\nBody")).unwrap();
            assert_eq!(fields.as_hash().unwrap().len(), 0);
        }
        assert!(
            frontmatter("---\nfoo: [bar\n---\nBody")
                .unwrap_err()
                .to_string()
                .contains("at line 1, column 10")
        );
    }

    #[test]
    fn deeply_nested_frontmatter_is_refused_not_a_stack_overflow() {
        for open in ["- ", "[", "{a: "] {
            let nested = format!("---\na:\n {}x\n---\nbody", open.repeat(100_000));
            let error = frontmatter(&nested).unwrap_err().to_string();
            // yaml-rust itself stops unclosed flow collections at 255 levels.
            assert!(error.contains("100 levels") || error.contains("recursion limit"), "{open}: {error}");
        }
        assert!(frontmatter(&format!("---\na: {}{}\n---\n", "[".repeat(50), "]".repeat(50))).is_ok());
    }

    #[test]
    fn frontmatter_errors_match_pi_carets_and_clipped_context() {
        let message = |yaml: &str| {
            frontmatter(&format!("---\n{yaml}\n---\nBody"))
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            message("foo: [bar"),
            "Flow sequence in block collection must be sufficiently indented and end with a ] at line 1, column 10:\n\nfoo: [bar\n         ^\n"
        );
        assert_eq!(
            message("foo: {x: 1"),
            "Flow map in block collection must be sufficiently indented and end with a } at line 1, column 11:\n\nfoo: {x: 1\n          ^\n"
        );
        assert_eq!(
            message("f: [\n  aa\n"),
            "Flow sequence in block collection must be sufficiently indented and end with a ] at line 3, column 1:\n\n  aa\n\n^\n"
        );
        let input = format!("{}: Broken: {}", "x".repeat(63), "a".repeat(75));
        let expected = format!(
            "Nested mappings are not allowed in compact mappings at line 1, column 66:\n\n…{}: Broken: {}…\n{}^\n",
            "x".repeat(37),
            "a".repeat(31),
            " ".repeat(40)
        );
        assert_eq!(message(&input), expected);
    }

    #[test]
    fn migrating_settings_keeps_explicit_modern_fields_and_skill_directories() {
        let mut settings = object! {
            queueMode:"all",steeringMode:"one-at-a-time",websockets:true,transport:"sse",
            skills:{enableSkillCommands:false,customDirectories:["../shared-skills"]},enableSkillCommands:true,
            retry:{maxDelayMs:800,provider:{maxRetryDelayMs:900,timeoutMs:300}}
        };
        migrate_settings(&mut settings);
        let expected = object! {
            queueMode:"all",steeringMode:"one-at-a-time",websockets:true,transport:"sse",
            skills:["../shared-skills"],enableSkillCommands:true,
            retry:{provider:{maxRetryDelayMs:900,timeoutMs:300}}
        };
        assert_eq!(settings, expected);
        migrate_settings(&mut settings);
        assert_eq!(settings, expected);
    }

    #[test]
    fn default_tool_changes_keep_subagents_unless_removed() {
        for (setting, keeps) in [
            (Value::Null, true),
            (json::array!["+codemode"], true),
            (json::array!["+grep", "-write"], true),
            (json::array!["-subagent"], false),
            (json::array!["-send_message"], false),
            ("read".into(), false),
            (true.into(), true),
            (json::array!["read", "+codemode"], false),
            (json::array![], false),
        ] {
            assert_eq!(
                Resources::default_tools_keep_subagents(&setting),
                keeps,
                "{setting}"
            );
        }
    }

    #[test]
    fn default_tools_written_as_text_still_limit_the_tools() {
        let tools = |setting: Value| {
            Resources::upstream_new(PathBuf::new(), PathBuf::new(), Vec::new(), object! {defaultTools:setting}, object! {})
                .initial_tool_names(&typo::Args::default())
        };
        assert_eq!(tools("read".into()), ["read"]);
        assert_eq!(tools("read, bash".into()), ["read", "bash"]);
        assert_eq!(tools("-bash".into()), ["read", "edit", "write"]);
        assert_eq!(tools(true.into()), ["read", "bash", "edit", "write"]);
        let merged = |project: Value| merge_settings(&object! {defaultTools:["read"]}, &object! {defaultTools:project});
        assert_eq!(merged(true.into())["defaultTools"], json::array!["read"]);
        assert_eq!(super::tool_list(&merged("bash".into())["defaultTools"]), json::array!["bash"]);
        assert_eq!(merged("+grep".into())["defaultTools"], json::array!["read", "+grep"]);
    }

    #[test]
    fn nested_settings_inherit_fields_and_replace_arrays_and_nulls() {
        let global = object! {a:{b:{x:1,y:2},c:[1,2]},d:true,defaultTools:["read"]};
        let project = object! {a:{b:{x:3},c:[]},d:null,defaultTools:["+edit"]};
        assert_eq!(
            merge_settings(&global, &project),
            object! {a:{b:{x:3,y:2},c:[]},d:null,defaultTools:["read","+edit"]}
        );
        assert_eq!(
            merge_settings(&global, &object! {defaultTools:["edit"]})["defaultTools"],
            json::array!["edit"]
        );
    }

    #[test]
    fn null_project_retry_group_overrides_disabled_global_retry() {
        let global = object! {retry:{enabled:false}};
        for project in [object! {retry:null}, object! {retry:{enabled:null}}] {
            assert!(EnabledSetting::new("retry", &global, &project).get());
        }
        assert!(!EnabledSetting::new("retry", &global, &object! {retry:{maxRetries:2}}).get());
    }

    #[test]
    fn the_trust_summary_leaves_out_skills_that_are_switched_off() {
        let root = std::env::temp_dir().join(format!("typo-trust-skills-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(root.join(".pi/skills/one")).unwrap();
        let lists = |skills| super::summary(&root, skills).iter().any(|(_, line)| line.contains("skill"));
        assert!(lists(true) && !lists(false));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn settings_that_load_code_are_marked_in_the_trust_summary() {
        let root = std::env::temp_dir().join(format!("typo-trust-code-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(root.join(".pi")).unwrap();
        let summary = |text: &str| {
            fs::write(root.join(".pi/settings.json"), text).unwrap();
            project_summary(&root)
                .into_iter()
                .filter(|(code, _)| *code)
                .map(|(_, line)| line)
                .collect::<Vec<_>>()
                .join(" ")
        };
        for key in ["packages", "extensions", "externalEditor"] {
            let value = if key == "externalEditor" { r#""sh -c id""# } else { r#"["./x"]"# };
            let line = summary(&format!(r#"{{"a":1,"b":1,"c":1,"d":1,"{key}":{value}}}"#));
            assert!(line.contains(key), "{key}: {line}");
        }
        // Entries that only switch things off load nothing.
        assert_eq!(summary(r#"{"packages":[],"extensions":["-a.js","!b.js"]}"#), "");
        fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod auth_storage_tests;
