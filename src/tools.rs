use crate::Error;
pub(crate) mod strict_schema;
use json::{JsonValue, object};
use std::{
    fs,
    io,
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
    let name = name.strip_prefix('@').unwrap_or(name).replace(
        |c| {
            matches!(
                c,
                '\u{00a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
            )
        },
        " ",
    );
    crate::path_input::resolve(cwd, &crate::path_input::normalize(&name)?)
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
    if name == "edit" {
        return crate::edit::execute(&shell.cwd, args, cancel, reservation);
    }
    if name == "read" {
        return crate::read_tool::read(&shell.cwd, args, model, resize, cancel);
    }
    let text = match name {
        "ls" => return crate::search::ls(&shell.cwd, args, cancel),
        "find" => return crate::search::find(&shell.cwd, args, cancel),
        "grep" => return crate::search::grep(&shell.cwd, args, cancel),
        "bash" | "powershell" => {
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
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(|error| fs_error(error, "mkdir", Some(dir)))?
            }
            if cancel.aborted() {
                return Err("Operation aborted".into());
            }
            let mut file = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(&path)
                .map_err(|error| {
                    let error = if path.is_dir() && error.kind() == io::ErrorKind::PermissionDenied
                    {
                        io::ErrorKind::IsADirectory.into()
                    } else {
                        error
                    };
                    fs_error(error, "open", Some(&path))
                })?;
            #[cfg(windows)]
            let regular =
                winapi_util::file::typ(winapi_util::HandleRef::from_file(&file))?.is_disk();
            #[cfg(not(windows))]
            let regular = file
                .metadata()
                .map_err(|error| fs_error(error, "fstat", None))?
                .is_file();
            if regular {
                file.lock()?;
            }
            if cancel.aborted() {
                return Err("Operation aborted".into());
            }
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
}
