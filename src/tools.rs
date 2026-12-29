use crate::Error;
pub(crate) mod strict_schema;
use json::{JsonValue, object};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const NAMES: [&str; 8] = [
    "read",
    "bash",
    "powershell",
    "edit",
    "write",
    "grep",
    "find",
    "ls",
];

// Built-in provider descriptions and schemas from Pi (MIT).
static BUILTINS: std::sync::LazyLock<JsonValue> = std::sync::LazyLock::new(|| {
    json::parse(include_str!("../assets/builtin-tools.json"))
        .expect("valid builtin tool definitions")
});

pub fn validate(name: &str, args: JsonValue) -> Result<JsonValue, Error> {
    if crate::freepi::tools::is_freepi_tool(name) {
        if let Some(def) = crate::freepi::tools::definitions()
            .into_iter()
            .find(|d| d["function"]["name"] == name)
        {
            return crate::tool_arguments::validate(name, args, &def["function"]["parameters"]);
        }
    }
    if !BUILTINS.has_key(name) {
        return Err(format!("Tool {name} not found").into());
    }
    crate::tool_arguments::validate(name, args, &BUILTINS[name]["function"]["parameters"])
}

pub fn definitions(enabled: &[&str]) -> JsonValue {
    enabled
        .iter()
        .map(|name| BUILTINS[*name].clone())
        .collect::<Vec<_>>()
        .into()
}

fn string<'a>(args: &'a JsonValue, k: &str) -> Result<&'a str, Error> {
    args[k]
        .as_str()
        .ok_or_else(|| format!("Expected string field {k}").into())
}

fn fs_error_parts(error: &io::Error) -> Option<(&'static str, &'static str)> {
    use io::ErrorKind::*;
    #[cfg(unix)]
    match rustix::io::Errno::from_io_error(error) {
        Some(rustix::io::Errno::LOOP) => {
            return Some(("ELOOP", "too many symbolic links encountered"));
        }
        Some(rustix::io::Errno::NAMETOOLONG) => return Some(("ENAMETOOLONG", "name too long")),
        Some(rustix::io::Errno::TXTBSY) => return Some(("ETXTBSY", "text file is busy")),
        _ => {}
    }
    Some(match error.kind() {
        NotFound => ("ENOENT", "no such file or directory"),
        PermissionDenied => ("EACCES", "permission denied"),
        AlreadyExists => ("EEXIST", "file already exists"),
        NotADirectory => ("ENOTDIR", "not a directory"),
        IsADirectory => ("EISDIR", "illegal operation on a directory"),
        DirectoryNotEmpty => ("ENOTEMPTY", "directory not empty"),
        ReadOnlyFilesystem => ("EROFS", "read-only file system"),
        StorageFull => ("ENOSPC", "no space left on device"),
        InvalidInput => ("EINVAL", "invalid argument"),
        _ => return None,
    })
}

pub(crate) fn fs_error(error: io::Error, operation: &str, path: Option<&Path>) -> Error {
    let Some((code, description)) = fs_error_parts(&error) else {
        return error.into();
    };
    if let Some(path) = path {
        format!("{code}: {description}, {operation} '{}'", path.display()).into()
    } else {
        format!("{code}: {description}, {operation}").into()
    }
}

pub(crate) fn edit_access_error(error: io::Error, path: &str) -> Error {
    let reason = fs_error_parts(&error).map_or_else(
        || error.to_string(),
        |(code, _)| format!("Error code: {code}"),
    );
    format!("Could not edit file: {path}. {reason}.").into()
}

pub(crate) fn check_file_access(path: &Path, write: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::fs::{Access, access};
        let mode = if write {
            Access::READ_OK | Access::WRITE_OK
        } else {
            Access::READ_OK
        };
        access(path, mode).map_err(Into::into)
    }
    #[cfg(not(unix))]
    {
        let metadata = fs::metadata(path)?;
        if write && !metadata.is_dir() && metadata.permissions().readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
}

pub fn resolve_path(cwd: &Path, name: &str) -> Result<PathBuf, Error> {
    // A name that is there exactly as given is that file: a file may really start with `@` or
    // hold a no-break space. Only a name that is not there is read as a mention or a paste.
    let literal = crate::path_input::normalize(name).and_then(|path| crate::path_input::resolve(cwd, &path));
    if let Ok(path) = &literal
        && path.symlink_metadata().is_ok()
    {
        return literal;
    }
    let plain = name.strip_prefix('@').unwrap_or(name).replace(
        |c| {
            matches!(
                c,
                '\u{00a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
            )
        },
        " ",
    );
    let resolved = crate::path_input::resolve(cwd, &crate::path_input::normalize(&plain)?)?;
    // A new file in a folder with such a name stays in that folder.
    if !name.starts_with('@')
        && let Ok(path) = literal
        && path.parent() != resolved.parent()
        && path.parent().is_some_and(Path::is_dir)
    {
        return Ok(path);
    }
    Ok(resolved)
}

pub fn read_path(cwd: &Path, name: &str) -> Result<PathBuf, Error> {
    use unicode_normalization::UnicodeNormalization;

    let resolved = resolve_path(cwd, name)?;
    if resolved.exists() {
        return Ok(resolved);
    }
    let Some(original) = resolved.to_str() else {
        return Ok(resolved);
    };
    let mut screenshot = String::with_capacity(original.len());
    for (offset, ch) in original.char_indices() {
        let suffix = original
            .get(offset + ch.len_utf8()..)
            .and_then(|s| s.get(..3));
        let before_clock = ch == ' '
            && suffix
                .is_some_and(|s| s.eq_ignore_ascii_case("am.") || s.eq_ignore_ascii_case("pm."));
        screenshot.push(if before_clock { '\u{202f}' } else { ch });
    }
    let decomposed: String = original.nfd().collect();
    for variant in [
        screenshot,
        decomposed.clone(),
        original.replace('\'', "’"),
        decomposed.replace('\'', "’"),
    ] {
        if variant != original && Path::new(&variant).exists() {
            return Ok(PathBuf::from(variant));
        }
    }
    Ok(resolved)
}

pub fn execute(
    name: &str,
    arguments: JsonValue,
    cancel: &crate::provider::Cancellation,
    model: &JsonValue,
    resize: bool,
    shell: &crate::shell::Settings,
) -> Result<JsonValue, Error> {
    let args = validate(name, arguments)?;
    execute_prepared(name, &args, cancel, model, resize, shell, None)
}

/// The session's folder was renamed or deleted: a path in it is refused, as `bash` does,
/// so that `write` does not build an empty copy of the project. Paths elsewhere still work.
pub(crate) fn require_session_folder(cwd: &Path, path: Option<&str>) -> Result<(), Error> {
    if cwd.as_os_str().is_empty() || cwd.is_dir() {
        return Ok(());
    }
    let target = resolve_path(cwd, path.unwrap_or("."))?;
    if target.starts_with(resolve_path(cwd, ".")?) {
        return Err(format!(
            "Working directory does not exist: {}\nCannot read or write files in it.",
            cwd.display()
        )
        .into());
    }
    Ok(())
}

/// What a file looked like, cheaply for any size or content. `None` is no file.
type Stamp = Option<(u64, u64, i64, i64)>;

#[allow(clippy::unnecessary_wraps)]
fn stamp(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        // The change time cannot be set back, unlike the modification time.
        Some((meta.len(), meta.ino(), meta.ctime(), meta.ctime_nsec()))
    }
    #[cfg(not(unix))]
    {
        let changed = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some((meta.len(), 0, changed.as_secs() as i64, i64::from(changed.subsec_nanos())))
    }
}

/// `write` calls the user allowed: the file, the content, and what was there when asked.
static ALLOWED: std::sync::Mutex<Vec<(PathBuf, String, Stamp)>> = std::sync::Mutex::new(Vec::new());

/// A `write` about to be shown to the user.
pub(crate) struct AskedWrite(PathBuf, String, Stamp);

impl AskedWrite {
    /// Call before the question is built, so no later change goes unseen.
    pub(crate) fn new(cwd: &Path, arguments: &JsonValue) -> Option<Self> {
        let path = arguments["path"].as_str().or_else(|| arguments["file_path"].as_str())?;
        let path = resolve_path(cwd, path).ok()?;
        let content = arguments["content"].as_str()?.to_owned();
        // An earlier answer for this call that never ran says nothing about this one.
        take_allowed(&path, &content);
        // A pipe or a device holds nothing a write replaces.
        if fs::metadata(&path).is_ok_and(|meta| !meta.is_file()) {
            return None;
        }
        let before = stamp(&path);
        Some(Self(path, content, before))
    }

    pub(crate) fn allowed(self) {
        ALLOWED.lock().unwrap().push((self.0, self.1, self.2));
    }
}

fn take_allowed(path: &Path, content: &str) -> Option<Stamp> {
    let mut allowed = ALLOWED.lock().unwrap();
    let at = allowed.iter().position(|(file, text, _)| file == path && text == content)?;
    Some(allowed.remove(at).2)
}

/// Execute validated tool arguments.
///
/// Parallel batches reserve the file mutation queue while preparing, in source
/// order, and hand the reservation to the worker thread so that mutations of
/// the same file still run in call order. Every other caller passes `None` and
/// the write/edit tool reserves the queue itself.
pub(crate) fn execute_prepared(
    name: &str,
    args: &JsonValue,
    cancel: &crate::provider::Cancellation,
    model: &JsonValue,
    resize: bool,
    shell: &crate::shell::Settings,
    reservation: Option<&crate::file_mutation::Reservation>,
) -> Result<JsonValue, Error> {
    if matches!(name, "read" | "write" | "edit" | "ls" | "grep" | "find") {
        require_session_folder(&shell.cwd, args["path"].as_str())?;
    }
    if name == "edit" {
        return crate::edit::execute(&shell.cwd, args, cancel, reservation);
    }
    if name == "read" {
        return crate::read_tool::read(&shell.cwd, args, model, resize, cancel);
    }
    if shell.shared_session && matches!(name, "ls" | "grep" | "find") {
        return crate::search::room_search(name, &shell.cwd, args, cancel, &shell.deny);
    }
    let text = match name {
        "ls" => return crate::search::ls(&shell.cwd, args, cancel),
        "find" => return crate::search::find(&shell.cwd, args, cancel),
        "grep" => return crate::search::grep(&shell.cwd, args, cancel, &shell.deny),
        "bash" | "powershell" => {
            if args["background"] == true {
                if cancel.aborted() {
                    return Err("Background command cancelled".into());
                }
                let snap = crate::background_shells::manager().spawn_with_timeout(
                    name == "powershell",
                    shell,
                    string(args, "command")?,
                    args["label"].as_str(),
                    args["timeout"].as_f64(),
                )?;
                if model["provider"].as_str().is_some_and(crate::freepi::is_freepi_provider) {
                    let id = snap.id.as_str();
                    let text = format!("Started background job {id}. Use bg_output or bg_stop with job_id {id}, or /jobs to see all jobs.");
                    return Ok(object! {
                        content: [{type:"text", text:text.as_str()}],
                        details: {shellId:id, jobId:id, label:snap.label.as_str(), status:"running", background:true},
                        structuredContent: {job_id:id, status:"running"}
                    });
                }
                let msg = format!(
                    "Started background command {} ({}) — status: running. If you have the background_shell tool, read its output, wait for it or stop it with id {}.",
                    snap.id, snap.label, snap.id
                );
                return Ok(object! {
                    content: [object! { "type": "text", text: msg.as_str() }],
                    details: object! { shellId: snap.id.as_str(), label: snap.label.as_str(), background: true },
                });
            }
            return crate::shell::tool(
                name == "powershell",
                shell,
                string(args, "command")?,
                args["timeout"].as_f64(),
                cancel,
            );
        }
        "write" => {
            let name = string(args, "path")?;
            let path = resolve_path(&shell.cwd, name)?;
            let content = string(args, "content")?;
            let local;
            let reservation = match reservation {
                Some(reservation) => reservation,
                None => {
                    local = crate::file_mutation::reserve(&path)?;
                    &local
                }
            };
            reservation.wait();
            if cancel.aborted() {
                return Err("Operation aborted".into());
            }
            // The user allowed replacing what they were shown, not what is there by now.
            // ponytail: matched by path and content; an extension that rewrites the content
            // after the question is not checked. Pass the call id here if that matters.
            let still_contains_requested_content = || {
                if !fs::metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
                    return false;
                }
                let mut options = fs::OpenOptions::new();
                options.read(true);
                let Ok(Some(file)) = crate::file_mutation::open_readable(&mut options, &path) else {
                    return false;
                };
                if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
                    return false;
                }
                let mut bytes = Vec::new();
                let limit = u64::try_from(content.len()).unwrap_or(u64::MAX).saturating_add(1);
                let mut limited = std::io::Read::take(file, limit);
                std::io::Read::read_to_end(&mut limited, &mut bytes)
                    .is_ok_and(|_| bytes == content.as_bytes())
            };
            if let Some(before) = take_allowed(&path, content)
                && before != stamp(&path)
                && !still_contains_requested_content()
            {
                return Err(format!("Did not write {name}: it changed after the user was asked about this write. Read it again, then write from what it contains now.").into());
            }
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(|error| fs_error(error, "mkdir", Some(dir)))?
            }
            if cancel.aborted() {
                return Err("Operation aborted".into());
            }
            // Readable when it can be, so a failed overwrite can put the old content back.
            // Not for a pipe: opening one for reading too would hide that nobody reads it.
            let created = !path.exists();
            #[cfg(unix)]
            let pipe = fs::metadata(&path).is_ok_and(|m| {
                use std::os::unix::fs::FileTypeExt as _;
                m.file_type().is_fifo()
            });
            let open = |read: bool| {
                let mut options = fs::OpenOptions::new();
                options.create(true).write(true).read(read).truncate(false);
                // A pipe nobody reads would otherwise hold the open for ever, past Esc.
                #[cfg(unix)]
                if pipe {
                    use std::os::unix::fs::OpenOptionsExt as _;
                    options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
                }
                options.open(&path)
            };
            let mut file = open(fs::metadata(&path).is_ok_and(|m| m.is_file()))
                .or_else(|_| open(false))
                .map_err(|error| {
                    #[cfg(unix)]
                    if pipe && error.raw_os_error() == Some(rustix::io::Errno::NXIO.raw_os_error()) {
                        return format!("Could not write {name}: it is a named pipe and nothing is reading it. Start the reader first, or write to a regular file.").into();
                    }
                    let error = if path.is_dir() && error.kind() == io::ErrorKind::PermissionDenied
                    {
                        io::ErrorKind::IsADirectory.into()
                    } else {
                        error
                    };
                    fs_error(error, "open", Some(&path))
                })?;
            // With a reader there, writing waits for it as before.
            #[cfg(unix)]
            if pipe {
                let flags = rustix::fs::fcntl_getfl(&file)?;
                rustix::fs::fcntl_setfl(&file, flags - rustix::fs::OFlags::NONBLOCK)?;
            }
            #[cfg(windows)]
            let regular =
                winapi_util::file::typ(winapi_util::HandleRef::from_file(&file))?.is_disk();
            #[cfg(not(windows))]
            let regular = file
                .metadata()
                .map_err(|error| fs_error(error, "fstat", None))?
                .is_file();
            // The approved path may have been swapped for a link to a credential file since.
            if regular && crate::permissions::is_credential_handle(&file, crate::resources::agent_dir().ok().as_deref()) {
                return Err("Blocked by hard safety floor: direct access to a credential file".into());
            }
            if regular {
                crate::file_mutation::lock(&file, name, cancel)?;
            }
            // Stopping here would leave the file this call has just made empty.
            if !created && cancel.aborted() {
                return Err("Operation aborted".into());
            }
            let content = crate::unicode::replace_lone(content);
            crate::file_mutation::write_contents(&mut file, &[], content.as_bytes(), regular)?;
            if cancel.aborted() {
                return Err("Operation aborted".into());
            }
            format!("Successfully wrote to {name}")
        }
        _ => return Err(format!("Unknown tool {name}").into()),
    };
    Ok(object! {content:json::array![object!{"type":"text",text:text.as_str()}]})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_exists_as_given_is_the_file_used() {
        let dir = std::env::temp_dir().join(format!("typo-literal-path-{}", std::process::id()));
        fs::create_dir_all(dir.join("My\u{a0}Folder")).unwrap();
        for name in ["Prix\u{a0}2025.txt", "Prix 2025.txt", "@notes", "notes", "Only plain.txt"] {
            fs::write(dir.join(name), name).unwrap();
        }
        for name in ["Prix\u{a0}2025.txt", "Prix 2025.txt", "@notes", "My\u{a0}Folder/new.txt"] {
            assert_eq!(resolve_path(&dir, name).unwrap(), dir.join(name), "{name}");
        }
        // Not there as given: the mention mark and the pasted space are still read as before.
        assert_eq!(resolve_path(&dir, "@Only\u{202f}plain.txt").unwrap(), dir.join("Only plain.txt"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_cancelled_write_never_leaves_a_new_file_empty() {
        let dir = std::env::temp_dir().join(format!("typo-write-cancel-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        for case in 0..600_u32 {
            let cancel = crate::provider::Cancellation::default();
            let name = case.to_string();
            std::thread::scope(|threads| {
                threads.spawn(|| {
                    // Cancel at a different moment each time.
                    let delay = std::time::Duration::from_micros(u64::from(case % 120));
                    let started = std::time::Instant::now();
                    while started.elapsed() < delay {
                        std::hint::spin_loop();
                    }
                    cancel.abort();
                });
                let _ = execute("write", object! {path:name.as_str(),content:"all"}, &cancel, &JsonValue::Null, false, &settings);
            });
            if let Ok(left) = fs::read_to_string(dir.join(&name)) {
                assert_eq!(left, "all", "case {case}");
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_to_a_named_pipe_nobody_reads_fails_at_once_and_a_slow_reader_gets_it_all() {
        use std::io::Read;

        let dir = std::env::temp_dir().join(format!("typo-write-pipe-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let fifo = dir.join("stream");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        let write = |content: &str| {
            execute(
                "write",
                object! {path:"stream",content:content},
                &crate::provider::Cancellation::default(),
                &JsonValue::Null,
                false,
                &settings,
            )
        };
        let error = write("x").unwrap_err().to_string();
        assert!(error.contains("nothing is reading it"), "{error}");
        // Far more than a pipe holds, so the write has to wait for the reader.
        let reader = fs::File::from(
            rustix::fs::open(&fifo, rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK, rustix::fs::Mode::empty()).unwrap(),
        );
        rustix::fs::fcntl_setfl(&reader, rustix::fs::OFlags::empty()).unwrap();
        let big = "a".repeat(1 << 20);
        let read = std::thread::scope(|scope| {
            let done = scope.spawn(|| write(&big).map(drop).map_err(|e| e.to_string()));
            std::thread::sleep(std::time::Duration::from_millis(200));
            let mut received = Vec::new();
            (&reader).read_to_end(&mut received).unwrap();
            done.join().unwrap().unwrap();
            received.len()
        });
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read, big.len());
    }

    #[cfg(unix)]
    #[test]
    fn an_approved_write_does_not_block_when_the_file_becomes_a_fifo() {
        use std::io::Write as _;
        use std::sync::mpsc;
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!(
            "typo-write-raced-fifo-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target");
        fs::write(&target, "before approval").unwrap();
        let args = object! {path:"target",content:"approved content"};
        AskedWrite::new(&dir, &args).unwrap().allowed();
        fs::remove_file(&target).unwrap();
        let fifo = dir.join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        std::os::unix::fs::symlink("pipe", &target).unwrap();

        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        let cancel = crate::provider::Cancellation::default();
        let (sent, received) = mpsc::channel();
        let worker_args = args.clone();
        std::thread::spawn(move || {
            let result = execute_prepared(
                "write",
                &worker_args,
                &cancel,
                &JsonValue::Null,
                false,
                &settings,
                None,
            )
            .map(|_| ())
            .map_err(|error| error.to_string());
            let _ = sent.send(result);
        });
        std::thread::sleep(Duration::from_millis(100));
        let first = received.try_recv();
        let blocked = matches!(first, Err(mpsc::TryRecvError::Empty));
        let result = match first {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                let fifo = target.clone();
                let release = std::thread::spawn(move || {
                    let mut writer = fs::OpenOptions::new().write(true).open(fifo).unwrap();
                    writer.write_all(b"changed while waiting").unwrap();
                });
                let result = received.recv_timeout(Duration::from_secs(3)).unwrap();
                release.join().unwrap();
                result
            }
            Err(mpsc::TryRecvError::Disconnected) => panic!("write worker disconnected"),
        };
        assert!(!blocked, "write blocked checking a file replaced by a FIFO");
        assert!(result.is_err(), "changed FIFO was written: {result:?}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_streams_to_a_named_pipe() {
        use rustix::fs::{Mode, OFlags, open};
        use std::io::Read;

        let dir = std::env::temp_dir().join(format!("pi-write-pipe-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let fifo = dir.join("stream");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let mut reader =
            fs::File::from(open(&fifo, OFlags::RDONLY | OFlags::NONBLOCK, Mode::empty()).unwrap());
        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        let result = execute(
            "write",
            object! {path:"stream",content:"test bytes"},
            &crate::provider::Cancellation::default(),
            &JsonValue::Null,
            false,
            &settings,
        );
        let mut received = Vec::new();
        reader.read_to_end(&mut received).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            result.unwrap()["content"][0]["text"],
            "Successfully wrote to stream"
        );
        assert_eq!(received, b"test bytes");
    }

    #[cfg(windows)]
    #[test]
    fn write_accepts_the_windows_null_device() {
        let dir = std::env::temp_dir().join(format!("pi-write-null-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        let result = execute(
            "write",
            object! {path:"NUL",content:"discard"},
            &crate::provider::Cancellation::default(),
            &JsonValue::Null,
            false,
            &settings,
        );
        let entries = fs::read_dir(&dir).unwrap().count();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            result.unwrap()["content"][0]["text"],
            "Successfully wrote to NUL"
        );
        assert_eq!(entries, 0);
    }

    #[test]
    fn file_tool_failures_report_pi_operations_and_paths() {
        let dir = std::env::temp_dir().join(format!("pi-file-errors-{}", std::process::id()));
        fs::create_dir_all(dir.join("folder")).unwrap();
        fs::write(dir.join("file.txt"), "contents").unwrap();
        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        let cancel = crate::provider::Cancellation::default();
        let run = |name, args| {
            execute(name, args, &cancel, &JsonValue::Null, false, &settings)
                .unwrap_err()
                .to_string()
        };
        let missing = run("read", object! {path:"absent.txt"});
        let directory = run("read", object! {path:"folder"});
        let edit = run(
            "edit",
            object! {path:"folder", edits:json::array![object!{oldText:"x",newText:"y"}]},
        );
        let write = run("write", object! {path:"folder",content:"x"});
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            missing,
            format!(
                "ENOENT: no such file or directory, access '{}'",
                dir.join("absent.txt").display()
            )
        );
        assert_eq!(directory, "EISDIR: illegal operation on a directory, read");
        assert_eq!(edit, directory);
        assert_eq!(
            write,
            format!(
                "EISDIR: illegal operation on a directory, open '{}'",
                dir.join("folder").display()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_loop_and_long_names_report_node_error_codes() {
        let dir = std::env::temp_dir().join(format!("pi-loop-errors-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        std::os::unix::fs::symlink("loop.txt", dir.join("loop.txt")).unwrap();
        let mut settings = crate::shell::Settings::default();
        settings.cwd.clone_from(&dir);
        let cancel = crate::provider::Cancellation::default();
        let read = execute(
            "read",
            object! {path:"loop.txt"},
            &cancel,
            &JsonValue::Null,
            false,
            &settings,
        )
        .unwrap_err()
        .to_string();
        let long = execute(
            "read",
            object! {path:"x".repeat(300)},
            &cancel,
            &JsonValue::Null,
            false,
            &settings,
        )
        .unwrap_err()
        .to_string();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            read,
            format!(
                "ELOOP: too many symbolic links encountered, access '{}'",
                dir.join("loop.txt").display()
            )
        );
        assert!(
            long.starts_with("ENAMETOOLONG: name too long, access '"),
            "{long}"
        );
    }

    #[test]
    fn cancelled_write_does_not_create_its_parent_directory() {
        let parent = std::env::temp_dir().join(format!(
            "pi-cancelled-write-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        let path = parent.join("new.txt");
        let cancel = crate::provider::Cancellation::default();
        cancel.abort();
        let args = object! {path:path.to_str().unwrap(),content:"unused"};
        let err = execute(
            "write",
            args,
            &cancel,
            &JsonValue::Null,
            false,
            &Default::default(),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Operation aborted");
        assert!(!parent.exists());
    }

    // One process, one compiler startup, and one deterministic adapter for the
    // whole upstream tools.test.ts suite.  The Node runner starts this test as
    // a loopback JSON-lines server; each request is evaluated through the same
    // production entry points, at the moment the Rust-phase test body has
    // created its files.  There is no captured-input replay mode.
    #[test]
    #[ignore = "driven by tests/reference/run-tools-suite.mjs"]
    fn upstream_suite_adapter() {
        use std::io::{BufRead, BufReader, BufWriter, Write};
        use std::net::TcpListener;

        let port_file = std::env::var("PI_TOOLS_SUITE_PORT_FILE")
            .expect("PI_TOOLS_SUITE_PORT_FILE must point at the live adapter port file");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind adapter server");
        fs::write(
            &port_file,
            listener.local_addr().unwrap().port().to_string(),
        )
        .expect("write adapter port");
        let (stream, _) = listener.accept().expect("accept adapter client");
        let mut writer = BufWriter::new(stream.try_clone().expect("clone adapter stream"));
        for line in BufReader::new(stream).lines() {
            let line = line.expect("read adapter request");
            if line.trim().is_empty() {
                continue;
            }
            let result = upstream_suite_case(&json::parse(&line).expect("parse adapter request"));
            writeln!(writer, "{}", json::stringify(result)).expect("write adapter response");
            writer.flush().expect("flush adapter response");
        }
    }

    fn upstream_suite_case(case: &JsonValue) -> JsonValue {
        let args = case["args"].clone();
        let cwd = PathBuf::from(case["cwd"].as_str().unwrap_or("."));
        let config = &case["config"];
        let session_env = config["env"]
            .entries()
            .filter_map(|(key, value)| {
                let value = if value.is_null() {
                    None
                } else {
                    Some(value.as_str().unwrap_or_default().to_owned())
                };
                Some((key.to_owned(), value))
            })
            .collect::<Vec<_>>();
        let settings = crate::shell::test_settings(
            cwd,
            config["shellPath"].as_str().map(str::to_owned),
            config["prefix"].as_str().map(str::to_owned),
            session_env,
        );
        let cancel = crate::provider::Cancellation::default();
        let result = match case["op"].as_str().unwrap_or_default() {
            "tool" => upstream_suite_tool(case, &args, &settings, &cancel),
            "editDiff" => upstream_suite_edit_diff(&args, &settings),
            "localBash" => upstream_suite_local_bash(&args, &settings, &cancel),
            "userBash" => upstream_suite_user_bash(&args, &settings, &cancel),
            other => object! {error:format!("unknown adapter op {other}")},
        };
        result
    }

    fn upstream_suite_tool(
        case: &JsonValue,
        args: &JsonValue,
        settings: &crate::shell::Settings,
        cancel: &crate::provider::Cancellation,
    ) -> JsonValue {
        let name = case["tool"].as_str().unwrap_or_default();
        let updates = case["updates"].as_bool().unwrap_or(false);
        if updates && (name == "bash" || name == "powershell") {
            let (send, receive) = std::sync::mpsc::channel();
            let result = crate::shell::tool_with_output_updates(
                name == "powershell",
                settings,
                args["command"].as_str().unwrap_or_default(),
                args["timeout"].as_f64(),
                cancel,
                move |update| {
                    let _ = send.send(update);
                },
            );
            let updates = receive.try_iter().collect::<Vec<JsonValue>>();
            return match result {
                Ok(ok) => object! {ok:ok,updates:updates},
                Err(error) => object! {error:error.to_string(),updates:updates},
            };
        }
        // Pi's context has no model here, so suppress Rust's non-vision note
        // while exercising the same image conversion and text paths.
        let model = object! {input:["image"]};
        match execute(name, args.clone(), cancel, &model, true, settings) {
            Ok(ok) => object! {ok:ok},
            Err(error) => object! {error:error.to_string()},
        }
    }

    fn upstream_suite_edit_diff(args: &JsonValue, settings: &crate::shell::Settings) -> JsonValue {
        let path = args["path"].as_str().unwrap_or_default();
        let target = match resolve_path(&settings.cwd, path) {
            Ok(target) => target,
            Err(error) => return object! {error:error.to_string()},
        };
        match check_file_access(&target, false) {
            Ok(()) => object! {error:"adapter editDiff success is not used by this suite"},
            Err(error) => object! {error:edit_access_error(error, path).to_string()},
        }
    }

    fn upstream_suite_local_bash(
        args: &JsonValue,
        settings: &crate::shell::Settings,
        cancel: &crate::provider::Cancellation,
    ) -> JsonValue {
        let (send, receive) = std::sync::mpsc::channel();
        let result = crate::shell::run_local(
            settings,
            args["command"].as_str().unwrap_or_default(),
            args["timeout"].as_f64(),
            cancel,
            move |chunk| {
                let _ = send.send(chunk.to_owned());
            },
        );
        let chunks = receive
            .try_iter()
            .map(JsonValue::from)
            .collect::<Vec<JsonValue>>();
        match result {
            Ok(ok) => object! {ok:ok,chunks:chunks},
            Err(error) => object! {error:error.to_string(),chunks:chunks},
        }
    }

    fn upstream_suite_user_bash(
        args: &JsonValue,
        settings: &crate::shell::Settings,
        cancel: &crate::provider::Cancellation,
    ) -> JsonValue {
        match crate::shell::run(
            settings,
            args["command"].as_str().unwrap_or_default(),
            args["timeout"].as_f64(),
            cancel,
            |_| {},
        ) {
            Ok(ok) => object! {ok:ok},
            Err(error) => object! {error:error.to_string()},
        }
    }
}

#[cfg(test)]
mod session_folder_tests {
    use super::*;

    #[test]
    fn a_missing_session_folder_is_refused_and_not_recreated() {
        let base = std::env::temp_dir().join(format!("typo-gone-{}", std::process::id()));
        let (work, other) = (base.join("work"), base.join("other"));
        fs::create_dir_all(&work).unwrap();
        let mut shell = crate::shell::Settings::default();
        shell.cwd = work.clone();
        let run = |name: &str, args: JsonValue| {
            execute(name, args, &Default::default(), &JsonValue::Null, false, &shell)
        };
        run("write", object! {path: "new/sub/a.txt", content: "a"}).unwrap();
        fs::rename(&work, base.join("moved")).unwrap();
        let inside = work.join("a.txt");
        for (name, args) in [
            ("write", object! {path: "a.txt", content: "a"}),
            ("write", object! {path: inside.to_str().unwrap(), content: "a"}),
            ("read", object! {path: "a.txt"}),
            ("edit", object! {path: "a.txt", edits: json::array![object!{oldText: "a", newText: "b"}]}),
            ("ls", object! {}),
            ("find", object! {pattern: "*"}),
            ("grep", object! {pattern: "a"}),
        ] {
            let error = run(name, args).unwrap_err().to_string();
            assert!(error.starts_with("Working directory does not exist: "), "{name}: {error}");
            assert!(!work.exists(), "{name} recreated the folder");
        }
        let elsewhere = other.join("b.txt");
        run("write", object! {path: elsewhere.to_str().unwrap(), content: "b"}).unwrap();
        run("write", object! {path: "../other/c.txt", content: "c"}).unwrap();
        assert!(other.join("c.txt").exists());
        fs::remove_dir_all(base).unwrap();
    }
}
