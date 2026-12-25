//! FreePi scoped access to the official Agent Drive CLI.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use json::{JsonValue as V, object};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::ffi::OsString;
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

const MAX_BYTES: u64 = 100 * 1024 * 1024;
const STATE_MAX: u64 = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(300);
const TOOL_TEXT_MAX: usize = 64 * 1024;
const TOOLS: &[(&str, &str, &str)] = &[
    (
        "agent_drive_save",
        "Save a project file to the user's encrypted Agent Drive.",
        r#"{"type":"object","properties":{"local_path":{"type":"string","description":"Project-relative file path."},"remote_path":{"type":"string","description":"Absolute Agent Drive path; defaults to /<project>/<local_path>."},"allow_secret":{"type":"boolean","description":"Allow a secret-named file only when the user explicitly requested it."}},"required":["local_path"],"additionalProperties":false}"#,
    ),
    (
        "agent_drive_get",
        "Download an Agent Drive file into the project folder.",
        r#"{"type":"object","properties":{"remote_path":{"type":"string"},"local_path":{"type":"string","description":"Project-relative destination."},"overwrite":{"type":"boolean"}},"required":["remote_path","local_path"],"additionalProperties":false}"#,
    ),
    (
        "agent_drive_list",
        "List files in the user's Agent Drive.",
        r#"{"type":"object","properties":{"prefix":{"type":"string"}},"additionalProperties":false}"#,
    ),
];
fn error(s: impl Into<String>) -> crate::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s.into()).into()
}

pub(crate) fn definitions() -> Vec<V> {
    TOOLS
        .iter()
        .map(|(name, description, schema)| {
            object! {
                "type": "function",
                "function": {
                    "name": *name,
                    "description": *description,
                    "parameters": json::parse(schema).unwrap_or(V::Null)
                }
            }
        })
        .collect()
}

#[derive(Clone)]
struct State {
    user: String,
    freepi_origin: String,
    drive: String,
    api: String,
    api_key: String,
    key: String,
}
fn account(jwt: &str) -> Result<String, crate::Error> {
    if crate::freepi::credentials::token_kind(jwt) != crate::freepi::credentials::TokenKind::User {
        return Err(error("Sign in to FreePi to use Agent Drive."));
    }
    let v = crate::freepi::credentials::decode_jwt_payload(jwt)
        .ok_or_else(|| error("Sign in to FreePi to use Agent Drive."))?;
    v["sub"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| error("Sign in to FreePi to use Agent Drive."))
}
fn state_identity(user: &str, origin: &str) -> String {
    let mut identity = Vec::with_capacity(user.len() + origin.len() + 1);
    identity.extend_from_slice(user.as_bytes());
    identity.push(0);
    identity.extend_from_slice(origin.as_bytes());
    format!("{:x}", Sha256::digest(identity))
}

fn state_path(user: &str, base: &str) -> Result<PathBuf, crate::Error> {
    let dir = crate::resources::agent_dir()?;
    let origin =
        crate::freepi::normalize_origin(base).ok_or_else(|| error("FreePi API URL is invalid."))?;
    let identity = state_identity(user, &origin);
    Ok(dir.join(format!("agent-drive-{}.json", &identity[..16])))
}

fn safe_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn valid_drive_api(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

fn key_is_valid(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn open_nofollow(path: &Path) -> Result<fs::File, crate::Error> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open};
        Ok(fs::File::from(open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )?))
    }
    #[cfg(not(unix))]
    {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(error("Refusing to open a linked or non-file path."));
        }
        Ok(fs::File::open(path)?)
    }
}

fn read_bounded(path: &Path, limit: u64, message: &str) -> Result<Vec<u8>, crate::Error> {
    let file = open_nofollow(path).map_err(|_| error(message))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(error(message));
    }
    use io::Read;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(error(message));
    }
    Ok(bytes)
}

fn tool_result(text: &str, ok: bool) -> V {
    let shortened = bounded_text(text);
    object! {
        content: [{ "type": "text", text: shortened.as_str() }],
        details: { ok: ok }
    }
}

fn bounded_text(text: &str) -> String {
    if text.len() <= TOOL_TEXT_MAX {
        return text.to_owned();
    }
    const MARKER: &str = "\n[Output truncated.]";
    let mut end = TOOL_TEXT_MAX - MARKER.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{MARKER}", &text[..end])
}

/// `/drive ls`: one file per line from the CLI's JSON. Output that is not that JSON is shown as it came.
fn listing_text(output: &[u8], prefix: bool) -> String {
    let raw = String::from_utf8_lossy(output);
    let Some(listing) = json::parse(&raw).ok().filter(|v| v["items"].is_array()) else {
        return bounded_text(&raw);
    };
    let clean = |v: &V| crate::interactive::strip_ansi_and_controls(v.as_str().unwrap_or(""), false);
    let lines: Vec<String> = listing["items"]
        .members()
        .map(|item| (clean(&item["path"]), clean(&item["description"])))
        // The key check is Typo's own file, not one of the user's.
        .filter(|(path, _)| !path.is_empty() && !path.starts_with("/.freepi/"))
        .map(|(path, about)| if about.is_empty() { path } else { format!("{path}  {about}") })
        .collect();
    let mut text = match (lines.is_empty(), prefix) {
        (false, _) => bounded_text(&lines.join("\n")),
        (true, true) => "No files match that prefix. Run /drive ls to list them all.".into(),
        (true, false) => "No files yet. Ask Typo to save a file to Agent Drive.".into(),
    };
    if listing["nextCursor"].is_string() {
        text.push_str("\nMore files exist. Narrow the list with /drive ls <prefix>.");
    }
    text
}

fn local_relative_path(raw: &str) -> Result<PathBuf, crate::Error> {
    if raw.is_empty()
        || raw.len() > 1024
        || raw.contains('\\')
        || raw.starts_with('~')
        || raw.chars().any(char::is_control)
        || raw
            .split('/')
            .any(|segment| segment.is_empty() || matches!(segment, "." | ".."))
    {
        return Err(error(
            "Use a project-relative path without control characters.",
        ));
    }
    let path = Path::new(raw);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path
            .components()
            .filter_map(|part| part.as_os_str().to_str())
            .any(|part| part.eq_ignore_ascii_case(".git"))
    {
        return Err(error(
            "Use a project-relative path without `.` or `..` segments.",
        ));
    }
    Ok(path.to_path_buf())
}

fn hard_secret_name(path: &str) -> bool {
    let name = Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "auth.json"
            | "secrets.json"
            | ".npmrc"
            | ".netrc"
            | ".pgpass"
            | ".pypirc"
            | "byo-credentials.json"
    ) || name.contains("credential")
        || name.starts_with("agent-drive-")
        || name.starts_with("id_")
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

fn hard_secret_path(path: &Path) -> bool {
    let name = path.to_string_lossy();
    hard_secret_name(&name)
        || crate::resources::agent_dir()
            .ok()
            .and_then(|dir| dir.canonicalize().ok().or(Some(dir)))
            .is_some_and(|dir| path.starts_with(dir))
        || crate::permissions::is_credential_file(
            path,
            crate::resources::agent_dir().ok().as_deref(),
        )
        || is_drive_state_path(path)
}

fn upload_path_guard(
    lexical: &str,
    resolved: &Path,
    allow_secret: bool,
) -> Result<(), crate::Error> {
    let resolved_name = resolved.to_string_lossy();
    if hard_secret_path(resolved) || hard_secret_name(lexical) || hard_secret_name(&resolved_name) {
        return Err(error(
            "Agent Drive cannot upload account credentials or encryption keys.",
        ));
    }
    if (secret(lexical) || secret(&resolved_name)) && !allow_secret {
        return Err(error(
            "This file name looks like a secret; only save it when the user explicitly requested it.",
        ));
    }
    Ok(())
}

fn is_drive_state_path(path: &Path) -> bool {
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        return false;
    }
    #[cfg(any(unix, windows))]
    {
        let Ok(file) = open_nofollow(path) else {
            return false;
        };
        let Ok(dir) = crate::resources::agent_dir() else {
            return false;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("agent-drive-") || !name.ends_with(".json") {
                return false;
            }
            let candidate = entry.path();
            if !fs::symlink_metadata(&candidate)
                .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
            {
                return false;
            }
            let Ok(other) = open_nofollow(&candidate) else {
                return false;
            };
            crate::permissions::same_open_file(&file, &candidate)
                && crate::permissions::same_open_file(&other, path)
        })
    }
}

fn write_project_file(
    root: &Path,
    relative: &Path,
    bytes: &[u8],
    overwrite: bool,
) -> Result<PathBuf, crate::Error> {
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        || relative.as_os_str().is_empty()
    {
        return Err(error("Use a project-relative destination path."));
    }
    let root = root.canonicalize()?;
    let parent = relative.parent().unwrap_or_else(|| Path::new(""));
    #[cfg(unix)]
    {
        use rustix::fs::{
            AtFlags, Mode, OFlags, linkat, mkdirat, open, openat, renameat, unlinkat,
        };
        let filename = relative
            .file_name()
            .ok_or_else(|| error("Invalid destination file name."))?;
        let directory_flags =
            OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY;
        let mut folder = open(&root, directory_flags, Mode::empty())?;
        for part in parent.components() {
            let Component::Normal(name) = part else {
                return Err(error("Use a project-relative destination path."));
            };
            folder = match openat(&folder, name, directory_flags, Mode::empty()) {
                Ok(next) => next,
                Err(rustix::io::Errno::NOENT) => {
                    if let Err(error) = mkdirat(&folder, name, Mode::RWXU)
                        && error != rustix::io::Errno::EXIST
                    {
                        return Err(error.into());
                    }
                    openat(&folder, name, directory_flags, Mode::empty())?
                }
                Err(error) => return Err(error.into()),
            };
        }
        if overwrite {
            match openat(
                &folder,
                filename,
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
                Mode::empty(),
            ) {
                Ok(existing) => {
                    let existing = fs::File::from(existing);
                    if !existing.metadata()?.is_file() {
                        return Err(error("Destination exists and is not a regular file."));
                    }
                }
                Err(rustix::io::Errno::NOENT) => {}
                Err(_) => return Err(error("Destination is unsafe or cannot be opened.")),
            }
        }
        let mut random = [0u8; 12];
        getrandom::getrandom(&mut random)
            .map_err(|_| error("Could not choose a safe download filename."))?;
        let tmp_name = OsString::from(format!(
            ".typo-drive-{}.tmp",
            URL_SAFE_NO_PAD.encode(random)
        ));
        let mut temp = fs::File::from(openat(
            &folder,
            &tmp_name,
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::RUSR | Mode::WUSR,
        )?);
        use io::Write;
        if let Err(error) = temp.write_all(bytes).and_then(|()| temp.sync_all()) {
            drop(temp);
            let _ = unlinkat(&folder, &tmp_name, AtFlags::empty());
            return Err(error.into());
        }
        drop(temp);
        let result = if overwrite {
            // A rename replaces a directory entry and never follows a destination symlink.
            renameat(&folder, &tmp_name, &folder, filename)
        } else {
            linkat(&folder, &tmp_name, &folder, filename, AtFlags::empty())
        };
        if let Err(err) = result {
            let _ = unlinkat(&folder, &tmp_name, AtFlags::empty());
            if !overwrite && err == rustix::io::Errno::EXIST {
                return Err(error("Destination exists; pass overwrite: true."));
            }
            return Err(err.into());
        }
        let _ = unlinkat(&folder, &tmp_name, AtFlags::empty());
        return Ok(root.join(relative));
    }
    #[cfg(not(unix))]
    {
        let target = root.join(relative);
        let mut parent_path = root.clone();
        for component in parent.components() {
            let Component::Normal(part) = component else {
                return Err(error("Use a project-relative destination path."));
            };
            parent_path.push(part);
            if !parent_path.exists() {
                fs::create_dir(&parent_path)?;
            }
            if fs::symlink_metadata(&parent_path)?.file_type().is_symlink()
                || !parent_path.is_dir()
                || !parent_path.canonicalize()?.starts_with(&root)
            {
                return Err(error("Destination folder escapes the project."));
            }
        }
        if let Ok(metadata) = fs::symlink_metadata(&target) {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(error("Destination exists and is not a regular file."));
            }
            if !overwrite {
                return Err(error("Destination exists; pass overwrite: true."));
            }
        }
        let mut random = [0u8; 12];
        getrandom::getrandom(&mut random)
            .map_err(|_| error("Could not choose a safe download filename."))?;
        let tmp = parent_path.join(format!(
            ".typo-drive-{}.tmp",
            URL_SAFE_NO_PAD.encode(random)
        ));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        let result = (|| {
            use io::Write;
            let mut file = options.open(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            if overwrite {
                fs::rename(&tmp, &target)?;
            } else {
                fs::hard_link(&tmp, &target)?;
                fs::remove_file(&tmp)?;
            }
            Ok::<_, io::Error>(())
        })();
        let _ = fs::remove_file(&tmp);
        result?;
        Ok(target)
    }
}

fn validate_project_destination(
    root: &Path,
    relative: &Path,
    overwrite: bool,
) -> Result<(), crate::Error> {
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        || relative.as_os_str().is_empty()
    {
        return Err(error("Use a project-relative destination path."));
    }
    let root = root.canonicalize()?;
    let target = root.join(relative);
    let mut nearest = target
        .parent()
        .ok_or_else(|| error("Invalid destination."))?;
    while !nearest.exists() {
        nearest = nearest
            .parent()
            .ok_or_else(|| error("Invalid destination."))?;
    }
    if !nearest.is_dir() || !nearest.canonicalize()?.starts_with(&root) {
        return Err(error("Destination folder escapes the project."));
    }
    match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(error("Destination exists and is not a regular file."));
            }
            if !overwrite {
                return Err(error("Destination exists; pass overwrite: true."));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    if hard_secret_path(&target) {
        return Err(error(
            "Agent Drive cannot write over account credentials or encryption keys.",
        ));
    }
    Ok(())
}
fn read_state(path: &Path) -> Result<Option<State>, crate::Error> {
    let md = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !md.is_file() || md.file_type().is_symlink() || md.len() > STATE_MAX {
        return Err(error("Agent Drive local state is unsafe or damaged."));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if md.permissions().mode() & 0o077 != 0 {
            return Err(error("Agent Drive local state permissions are too broad."));
        }
    }
    let v = json::parse(std::str::from_utf8(&read_bounded(
        path,
        STATE_MAX,
        "Agent Drive local state is unsafe or damaged.",
    )?)?)?;
    let s = State {
        user: v["user"].as_str().unwrap_or("").into(),
        freepi_origin: v["freepi_origin"].as_str().unwrap_or("").into(),
        drive: v["drive"].as_str().unwrap_or("").into(),
        api: v["api"].as_str().unwrap_or("").into(),
        api_key: v["api_key"].as_str().unwrap_or("").into(),
        key: v["key"].as_str().unwrap_or("").into(),
    };
    if s.user.is_empty()
        || !safe_identifier(&s.drive)
        || s.freepi_origin.is_empty()
        || s.api_key.is_empty()
        || s.api_key.len() > 4096
        || s.api_key.chars().any(char::is_control)
        || !key_is_valid(&s.key)
        || !valid_drive_api(&s.api)
    {
        return Err(error("Agent Drive local state is damaged."));
    }
    Ok(Some(s))
}
fn save_state(path: &Path, s: &State) -> Result<(), crate::Error> {
    let parent = path
        .parent()
        .ok_or_else(|| error("Invalid Agent Drive state location."))?;
    fs::create_dir_all(parent)?;
    let mut rnd = [0u8; 12];
    getrandom::getrandom(&mut rnd).map_err(|_| error("Could not secure Agent Drive state."))?;
    let tmp = parent.join(format!(".drive-{}.tmp", URL_SAFE_NO_PAD.encode(rnd)));
    let body = object! {
        user: s.user.as_str(),
        freepi_origin: s.freepi_origin.as_str(),
        drive: s.drive.as_str(),
        api: s.api.as_str(),
        api_key: s.api_key.as_str(),
        key: s.key.as_str()
    }
    .dump();
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| {
        use std::io::Write;
        let mut f = opts.open(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
        fs::hard_link(&tmp, path)?;
        Ok::<_, io::Error>(())
    })();
    let _ = fs::remove_file(tmp);
    result?;
    Ok(())
}
fn bundle(s: &State) -> String {
    let mut v = object! {v:1,apiUrl:s.api.as_str(),apiKey:s.api_key.as_str(),driveKeys:{},driveKeyOrigins:{}};
    v["driveKeys"][s.drive.as_str()] = V::String(s.key.clone());
    v["driveKeyOrigins"][s.drive.as_str()] = V::String(
        url::Url::parse(&s.api)
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default(),
    );
    format!("adcred1.{}", URL_SAFE_NO_PAD.encode(v.dump()))
}
fn get_state(base: &str, jwt: &str) -> Result<(PathBuf, State), crate::Error> {
    let user = account(jwt)?;
    let origin =
        crate::freepi::normalize_origin(base).ok_or_else(|| error("FreePi API URL is invalid."))?;
    let path = state_path(&user, base)?;
    let s = read_state(&path)?
        .ok_or_else(|| error("Agent Drive is not set up. Run /drive setup first."))?;
    if s.user != user || s.freepi_origin != origin {
        return Err(error(
            "This Agent Drive belongs to a different FreePi account or API.",
        ));
    }
    Ok((path, s))
}
fn executable() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|p| p.join("agent-drive"))
        .find(|p| p.is_file())
}

struct ConfigGuard {
    dir: PathBuf,
    path: PathBuf,
}

impl Drop for ConfigGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn isolated_config(s: &State) -> Result<ConfigGuard, crate::Error> {
    let dir = crate::resources::agent_dir()?;
    fs::create_dir_all(&dir)?;
    let identity = state_identity(&s.user, &s.freepi_origin);
    let mut rnd = [0u8; 12];
    getrandom::getrandom(&mut rnd)
        .map_err(|_| error("Could not isolate Agent Drive CLI state."))?;
    let temp_dir = dir.join(format!(
        ".agent-drive-cli-{}-{}",
        &identity[..12],
        URL_SAFE_NO_PAD.encode(rnd)
    ));
    #[cfg(unix)]
    let directory = {
        use std::os::unix::fs::DirBuilderExt;
        let mut directory = fs::DirBuilder::new();
        directory.mode(0o700);
        directory
    };
    #[cfg(not(unix))]
    let directory = fs::DirBuilder::new();
    directory.create(&temp_dir)?;
    let path = temp_dir.join("config.json");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use io::Write;
    let result = (|| {
        let mut file = options.open(&path)?;
        file.write_all(b"{}\n")?;
        file.sync_all()?;
        Ok::<_, io::Error>(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(error.into());
    }
    Ok(ConfigGuard {
        dir: temp_dir,
        path,
    })
}

fn cli(
    args: &[String],
    cwd: &Path,
    s: &State,
    cancel: &crate::provider::Cancellation,
    input: Option<Vec<u8>>,
) -> Result<Vec<u8>, crate::Error> {
    if cancel.aborted() {
        return Err(error("Agent Drive command cancelled."));
    }
    let bin = executable().ok_or_else(|| {
        error("Agent Drive CLI is missing. Install @dennisonbertram/agent-drive 0.7.1 and run /drive setup.")
    })?;
    let config = isolated_config(s)?;
    let mut c = crate::media_file::command(bin);
    c.args(args)
        .current_dir(cwd)
        .env("AGENT_DRIVE_CREDENTIALS", bundle(s))
        .env("AGENT_DRIVE_CONFIG", &config.path)
        .env("AGENT_DRIVE_API_URL", &s.api)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn()?;
    let mut out = child
        .stdout
        .take()
        .ok_or_else(|| error("Agent Drive CLI output unavailable."))?;
    let output = std::sync::Arc::new(std::sync::Mutex::new((Vec::new(), false)));
    let copy = output.clone();
    let reader = thread::spawn(move || -> io::Result<()> {
        use std::io::Read;
        let mut b = [0; 8192];
        loop {
            let n = out.read(&mut b)?;
            if n == 0 {
                break;
            }
            let mut state = copy.lock().unwrap();
            if state.0.len() + n > MAX_BYTES as usize {
                state.1 = true;
            } else if !state.1 {
                state.0.extend_from_slice(&b[..n]);
            }
        }
        Ok(())
    });
    let writer = input.map(|bytes| {
        let mut stdin = child.stdin.take();
        thread::spawn(move || {
            let Some(mut stdin) = stdin.take() else {
                return Ok::<(), io::Error>(());
            };
            use io::Write;
            stdin.write_all(&bytes)
        })
    });
    let start = Instant::now();
    loop {
        if cancel.aborted() || start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            return Err(error("Agent Drive command cancelled or timed out."));
        }
        let exceeded = output.lock().unwrap().1;
        if exceeded {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            return Err(error("Agent Drive response exceeded 100 MB."));
        }
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                if let Some(writer) = writer {
                    let _ = writer.join();
                }
                return Err(error.into());
            }
        };
        if let Some(st) = status {
            if !st.success() {
                let _ = reader.join();
                if let Some(writer) = writer {
                    let _ = writer.join();
                }
                return Err(error(
                    "Agent Drive command failed. Check the installed CLI and account status.",
                ));
            }
            let reader_failed = !matches!(reader.join(), Ok(Ok(())));
            if let Some(writer) = writer {
                writer
                    .join()
                    .map_err(|_| error("Agent Drive upload input failed."))?
                    .map_err(|_| error("Agent Drive upload input could not be written."))?;
            }
            let (bytes, exceeded) = {
                let state = output.lock().unwrap();
                (state.0.clone(), state.1)
            };
            return finish_cli_output(bytes, exceeded, reader_failed);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn finish_cli_output(
    bytes: Vec<u8>,
    exceeded: bool,
    reader_failed: bool,
) -> Result<Vec<u8>, crate::Error> {
    if exceeded || bytes.len() as u64 > MAX_BYTES {
        return Err(error("Agent Drive response exceeded 100 MB."));
    }
    if reader_failed {
        return Err(error("Agent Drive response could not be read."));
    }
    Ok(bytes)
}

fn remote(p: &str) -> Result<String, crate::Error> {
    let trimmed = p.trim();
    let p = format!("/{}", trimmed.trim_start_matches('/'));
    if p == "/"
        || p.len() > 2048
        || p.contains('\\')
        || p.chars().any(char::is_control)
        || p.split('/')
            .skip(1)
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(error("Invalid Agent Drive path."));
    }
    if p.split('/').any(|x| x.eq_ignore_ascii_case(".freepi")) {
        return Err(error("/.freepi/ is reserved for FreePi."));
    }
    Ok(p)
}
fn import_backup(
    path: &Path,
    user: &str,
    base: &str,
    jwt: &str,
    cwd: &Path,
    cancel: &crate::provider::Cancellation,
) -> Result<String, crate::Error> {
    if hard_secret_path(path) {
        return Err(error(
            "Recovery file cannot be read from the credential store.",
        ));
    }
    let content = String::from_utf8(read_bounded(
        path,
        64 * 1024,
        "Recovery file is unsafe or larger than 64 KB.",
    )?)
    .map_err(|_| error("Recovery file is not valid UTF-8."))?;
    let raw = content
        .trim()
        .strip_prefix("adcred1.")
        .ok_or_else(|| error("That is not an Agent Drive recovery file."))?;
    let decoded = URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| error("That is not an Agent Drive recovery file."))?;
    let b = json::parse(std::str::from_utf8(&decoded)?)?;
    if b["v"] != 1 {
        return Err(error("Unsupported Agent Drive recovery file."));
    }
    let endpoint = format!("{}/me/agent-drive", base.trim_end_matches('/'));
    let response = crate::freepi::http::send_cancellable(
        &crate::freepi::http::HttpRequest {
            method: "POST",
            url: &endpoint,
            bearer: Some(jwt),
            headers: &[],
            body: None,
            timeout_secs: 30,
            follow_redirects: false,
        },
        || cancel.aborted(),
    )?;
    if !(200..300).contains(&response.status) {
        return Err(error(
            "Could not check the signed-in FreePi Agent Drive account.",
        ));
    }
    let acc = response.json();
    let drive = acc["drive_id"]
        .as_str()
        .ok_or_else(|| error("FreePi returned an invalid Agent Drive response."))?;
    let api = acc["api_url"]
        .as_str()
        .ok_or_else(|| error("FreePi returned an invalid Agent Drive response."))?
        .to_string();
    let api_key = acc["api_key"]
        .as_str()
        .ok_or_else(|| error("FreePi returned an invalid Agent Drive response."))?
        .to_string();
    let bundle_api = b["apiUrl"]
        .as_str()
        .ok_or_else(|| error("Recovery file does not identify its Agent Drive API."))?;
    let key_origin = b["driveKeyOrigins"][drive]
        .as_str()
        .ok_or_else(|| error("Recovery file does not identify its drive key origin."))?;
    let api_origin = crate::freepi::normalize_origin(&api)
        .ok_or_else(|| error("FreePi returned an unsafe Agent Drive URL."))?;
    if crate::freepi::normalize_origin(bundle_api).as_deref() != Some(api_origin.as_str())
        || crate::freepi::normalize_origin(key_origin).as_deref() != Some(api_origin.as_str())
        || !valid_drive_api(&api)
        || !safe_identifier(drive)
        || api_key.is_empty()
        || api_key.len() > 4096
        || api_key.chars().any(char::is_control)
    {
        return Err(error(
            "Recovery file belongs to a different Agent Drive API. Nothing was changed.",
        ));
    }
    let key = b["driveKeys"][drive]
        .as_str()
        .ok_or_else(|| error("That recovery file belongs to a different Agent Drive."))?
        .to_string();
    if !key_is_valid(&key) {
        return Err(error("Recovery file contains an invalid drive key."));
    }
    let s = State {
        user: user.into(),
        freepi_origin: crate::freepi::normalize_origin(base)
            .ok_or_else(|| error("FreePi API URL is invalid."))?,
        drive: drive.into(),
        api,
        api_key,
        key,
    };
    let verify = vec![
        "get".into(),
        "/.freepi/key-check".into(),
        "--output".into(),
        "-".into(),
        "--drive".into(),
        s.drive.clone(),
        "--api".into(),
        s.api.clone(),
    ];
    cli(&verify, cwd, &s, cancel, None).map_err(|_| {
        error("Recovery key did not verify against this Agent Drive. Nothing was changed.")
    })?;
    let slot = state_path(user, base)?;
    if read_state(&slot)?.is_some() {
        return Err(error(
            "A local Agent Drive key already exists. Back it up before replacing it.",
        ));
    }
    save_state(&slot, &s)?;
    Ok("Agent Drive recovery key imported for this FreePi account.".into())
}
fn secret(p: &str) -> bool {
    let b = Path::new(p)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    b == ".env"
        || b.starts_with(".env.")
        || b.ends_with(".pem")
        || b.ends_with(".key")
        || b.starts_with("id_")
        || b.contains("credentials")
        || [".npmrc", ".netrc", ".pgpass", "agent-drive.json"].contains(&b.as_str())
}

pub(crate) fn execute(
    name: &str,
    args: &V,
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<V, crate::Error> {
    let (_path, s) = get_state(base, jwt)?;
    let mut cmd = match name {
        "agent_drive_list" => {
            let mut a = vec![
                "ls".to_string(),
                "--drive".into(),
                s.drive.clone(),
                "--limit".into(),
                "100".into(),
            ];
            if let Some(p) = args["prefix"].as_str() {
                a.extend(["--prefix".into(), remote(p)?]);
            }
            a
        }
        "agent_drive_save" => {
            let raw = args["local_path"]
                .as_str()
                .ok_or_else(|| error("local_path is required."))?;
            let rel = local_relative_path(raw)?;
            let root = cwd.canonicalize()?;
            let (path, file) = crate::media_file::open(cwd, raw, MAX_BYTES)?;
            upload_path_guard(raw, &path, args["allow_secret"] == true)?;
            if !path.starts_with(&root) {
                return Err(error("Agent Drive only saves project files."));
            }
            let bytes = crate::media_file::read(file, MAX_BYTES)?;
            let dst = args["remote_path"]
                .as_str()
                .map(remote)
                .transpose()?
                .unwrap_or_else(|| {
                    format!(
                        "/{}/{}",
                        root.file_name().unwrap_or_default().to_string_lossy(),
                        rel.to_string_lossy()
                    )
                });
            let dst = remote(&dst)?;
            let a = vec![
                "put".into(),
                "-".into(),
                dst.clone(),
                "--size".into(),
                bytes.len().to_string(),
                "--drive".into(),
                s.drive.clone(),
                "--overwrite".into(),
                "--api".into(),
                s.api.clone(),
            ];
            cli(&a, cwd, &s, cancel, Some(bytes))?;
            let text = format!("Saved {} to Agent Drive as {}.", rel.display(), dst);
            return Ok(object! {
                content: [{ "type": "text", text: text.as_str() }],
                details: { ok: true, local_path: raw, remote_path: dst }
            });
        }
        "agent_drive_get" => {
            let src = remote(
                args["remote_path"]
                    .as_str()
                    .ok_or_else(|| error("remote_path is required."))?,
            )?;
            let raw = args["local_path"]
                .as_str()
                .ok_or_else(|| error("local_path is required."))?;
            let rel = local_relative_path(raw)?;
            let root = cwd.canonicalize()?;
            if hard_secret_name(raw) {
                return Err(error(
                    "Agent Drive cannot write over account credentials or encryption keys.",
                ));
            }
            let overwrite = args["overwrite"] == true;
            validate_project_destination(&root, &rel, overwrite)?;
            let a = vec![
                "get".into(),
                src.clone(),
                "--output".into(),
                "-".into(),
                "--drive".into(),
                s.drive.clone(),
                "--api".into(),
                s.api.clone(),
            ];
            // Retain the normalized destination as local metadata; never give the CLI
            // a project path to write directly.
            let output = cli(&a, cwd, &s, cancel, None)?;
            let path = write_project_file(&root, &rel, &output, overwrite)?;
            let display = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy();
            return Ok(object! {
                content: [{ "type": "text", text: format!("Downloaded {} to {}.", src, display) }],
                details: { ok: true, path: display.as_ref(), remote_path: src }
            });
        }
        _ => return Err(error("Unknown Agent Drive tool.")),
    };
    cmd.extend(["--api".into(), s.api.clone()]);
    let output = cli(&cmd, cwd, &s, cancel, None)?;
    let text = String::from_utf8_lossy(&output);
    Ok(tool_result(text.trim(), true))
}

pub(crate) fn command(
    arg: &str,
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<String, crate::Error> {
    let sub = arg
        .split_whitespace()
        .next()
        .unwrap_or("status")
        .to_ascii_lowercase();
    let user = account(jwt)?;
    let path = state_path(&user, base)?;
    let freepi_origin =
        crate::freepi::normalize_origin(base).ok_or_else(|| error("FreePi API URL is invalid."))?;
    if sub == "setup" {
        if let Some(existing) = read_state(&path)? {
            if existing.user != user || existing.freepi_origin != freepi_origin {
                return Err(error(
                    "This Agent Drive belongs to a different FreePi account or API.",
                ));
            }
            return Ok("Agent Drive is already set up on this FreePi account.".into());
        }
        let url = format!("{}/me/agent-drive", base.trim_end_matches('/'));
        let response = crate::freepi::http::send_cancellable(
            &crate::freepi::http::HttpRequest {
                method: "POST",
                url: &url,
                bearer: Some(jwt),
                headers: &[],
                body: None,
                timeout_secs: 30,
                follow_redirects: false,
            },
            || cancel.aborted(),
        )?;
        let v = response.json();
        if response.status != 200 && response.status != 201 {
            return Err(error("FreePi could not set up Agent Drive."));
        }
        let api = v["api_url"]
            .as_str()
            .ok_or_else(|| error("FreePi returned an invalid Agent Drive response."))?
            .to_string();
        let api_key = v["api_key"]
            .as_str()
            .ok_or_else(|| error("FreePi returned an invalid Agent Drive response."))?
            .to_string();
        let drive = v["drive_id"]
            .as_str()
            .ok_or_else(|| error("FreePi returned an invalid Agent Drive response."))?
            .to_string();
        if !valid_drive_api(&api)
            || !safe_identifier(&drive)
            || api_key.is_empty()
            || api_key.len() > 4096
            || api_key.chars().any(char::is_control)
        {
            return Err(error("FreePi returned an unsafe Agent Drive URL."));
        }
        let mut key = [0u8; 32];
        getrandom::getrandom(&mut key)
            .map_err(|_| error("Could not generate a private drive key."))?;
        let s = State {
            user,
            freepi_origin,
            drive,
            api,
            api_key,
            key: URL_SAFE_NO_PAD.encode(key),
        };
        let list = cli(
            &[
                "ls".into(),
                "--drive".into(),
                s.drive.clone(),
                "--limit".into(),
                "1".into(),
                "--api".into(),
                s.api.clone(),
            ],
            cwd,
            &s,
            cancel,
            None,
        )?;
        let listing = json::parse(std::str::from_utf8(&list)?)?;
        if listing["items"].members().next().is_some() {
            return Err(error(
                "This Agent Drive already contains files. Import its recovery key with /drive import <file>.",
            ));
        }
        save_state(&path, &s)?;
        // The marker is created by the official CLI, encrypted with the local drive key.
        let marker = b"FreePi Agent Drive key check; do not delete.\n";
        let names = vec![
            "put".into(),
            "-".into(),
            "/.freepi/key-check".into(),
            "--size".into(),
            marker.len().to_string(),
            "--drive".into(),
            s.drive.clone(),
            "--api".into(),
            s.api.clone(),
        ];
        if let Err(e) = cli(&names, cwd, &s, cancel, Some(marker.to_vec())) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        return Ok(
            "Agent Drive is set up. Use /drive backup <file> to save a recovery key.".into(),
        );
    }
    if sub == "import" {
        let f = arg
            .split_once(char::is_whitespace)
            .map(|(_, x)| x.trim())
            .unwrap_or("");
        if f.is_empty() {
            return Err(error("Usage: /drive import <recovery-file>"));
        }
        if f.contains("adcred1.") || f.contains("AGENT_DRIVE_CREDENTIALS") {
            return Err(error("Pass the recovery file path, not its contents."));
        }
        let input = crate::path_input::normalize(f)?;
        let input = crate::path_input::resolve(cwd, &input)?;
        return import_backup(&input, &user, base, jwt, cwd, cancel);
    }
    let Some(s) = read_state(&path)? else {
        return Ok("Agent Drive is not set up. Use /drive setup.".into());
    };
    if s.user != user || s.freepi_origin != freepi_origin {
        return Err(error(
            "This Agent Drive belongs to a different FreePi account or API.",
        ));
    }
    match sub.as_str() {
        "help" => Ok("/drive [status|ls [prefix]|backup <file>|import <file>|setup|delete|help]".into()),
        "status" | "" => Ok(
            "Agent Drive is set up. List your files with /drive ls, or back up its key with /drive backup <file>.".into(),
        ),
        "ls" | "list" => {
            let rest = arg
                .split_once(char::is_whitespace)
                .map(|(_, value)| value.trim())
                .unwrap_or("");
            let mut command = vec![
                "ls".into(),
                "--drive".into(),
                s.drive.clone(),
                "--limit".into(),
                "100".into(),
                "--api".into(),
                s.api.clone(),
            ];
            if !rest.is_empty() {
                command.extend(["--prefix".into(), remote(rest)?]);
            }
            let output = cli(&command, cwd, &s, cancel, None)?;
            Ok(listing_text(&output, !rest.is_empty()))
        }
        "backup" => {
            let dest = arg
                .split_once(char::is_whitespace)
                .map(|(_, value)| value.trim())
                .unwrap_or("");
            if dest.is_empty() {
                return Err(error("Usage: /drive backup <file>"));
            }
            let home = crate::path_input::home_dir()
                .ok_or_else(|| error("Could not resolve the user's home folder."))?;
            let destination = backup_path(&home, cwd, dest)?;
            let body = bundle(&s) + "\n";
            write_private_new(&destination, body.as_bytes())?;
            Ok(format!(
                "Agent Drive recovery file written to {}. Keep it somewhere safe.",
                destination.display()
            ))
        }
        "delete" => Ok("To delete Agent Drive, sign in at agentdrive.xyz and remove this drive there. Nothing was deleted.".into()),
        _ => Err(error("Use /drive help for Agent Drive commands.")),
    }
}

fn backup_path(home: &Path, cwd: &Path, raw: &str) -> Result<PathBuf, crate::Error> {
    if raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err(error("Invalid recovery file path."));
    }
    let home = home.canonicalize()?;
    let cwd = cwd.canonicalize()?;
    let expanded = if raw == "~" {
        return Err(error(
            "Choose a recovery file name inside your home folder.",
        ));
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        let path = Path::new(raw);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path)
        }
    };
    let file_name = expanded
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| error("Choose a recovery file name inside your home folder."))?;
    let parent = expanded
        .parent()
        .ok_or_else(|| error("Invalid recovery file destination."))?
        .canonicalize()?;
    if !parent.starts_with(&home)
        || parent.starts_with(&cwd)
        || parent
            .ancestors()
            .take_while(|ancestor| ancestor.starts_with(&home))
            .any(|ancestor| ancestor.join(".git").exists())
    {
        return Err(error(
            "Recovery files must go to an existing folder in your home directory, outside the project and Git repositories.",
        ));
    }
    let target = parent.join(file_name);
    if hard_secret_path(&target) || hard_secret_name(&target.to_string_lossy()) {
        return Err(error(
            "Recovery files cannot be saved in the credential store or with a credential file name.",
        ));
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(error("Recovery file already exists; choose a new path."));
    }
    Ok(target)
}

fn write_private_new(path: &Path, bytes: &[u8]) -> Result<(), crate::Error> {
    let parent = path
        .parent()
        .ok_or_else(|| error("Invalid recovery file destination."))?;
    let mut random = [0u8; 12];
    getrandom::getrandom(&mut random)
        .map_err(|_| error("Could not create a private recovery file."))?;
    let temp = parent.join(format!(
        ".drive-backup-{}.tmp",
        URL_SAFE_NO_PAD.encode(random)
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        use io::Write;
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::hard_link(&temp, path)?;
        Ok::<_, io::Error>(())
    })();
    let _ = fs::remove_file(&temp);
    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn upload_secret_policy_checks_lexical_and_resolved_names_without_allowlisting_credentials() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!(
            "typo-drive-secret-link-{}",
            crate::freepi::new_uuid()
        ));
        fs::create_dir_all(&root).unwrap();
        let secret_target = root.join(".env.production");
        let public_link = root.join("report.txt");
        fs::write(&secret_target, b"placeholder, not a credential").unwrap();
        symlink(&secret_target, &public_link).unwrap();
        let resolved = public_link.canonicalize().unwrap();

        let target_requires_choice = upload_path_guard("report.txt", &resolved, false).is_err();
        let lexical_requires_choice =
            upload_path_guard(".env.local", &root.join("report.md"), false).is_err();
        let explicit_choice_allows_soft_name =
            upload_path_guard("report.txt", &resolved, true).is_ok();
        let hard_name_cannot_be_allowed =
            upload_path_guard("report.txt", &root.join("credentials.json"), true).is_err();
        let hard_lexical_name_cannot_be_allowed =
            upload_path_guard("id_ed25519", &root.join("report.md"), true).is_err();
        let _ = fs::remove_dir_all(root);

        assert!(
            target_requires_choice,
            "resolved .env names need explicit choice"
        );
        assert!(
            lexical_requires_choice,
            "lexical .env names need explicit choice"
        );
        assert!(explicit_choice_allows_soft_name);
        assert!(hard_name_cannot_be_allowed);
        assert!(hard_lexical_name_cannot_be_allowed);
    }

    #[test]
    fn cli_output_finalization_rejects_late_overflow_and_reader_errors() {
        assert!(finish_cli_output(Vec::new(), true, false).is_err());
        assert!(finish_cli_output(Vec::new(), false, true).is_err());
    }

    #[test]
    fn drive_ls_lists_one_path_per_line_without_ids() {
        let text = listing_text(
            br#"{"items":[{"fileId":"f-1","path":"/.freepi/key-check"},{"fileId":"f-2","path":"/a\u001b[2Jb.md","description":"notes","ciphertextSize":9}],"nextCursor":"c-1"}"#,
            false,
        );
        assert_eq!(text, "/ab.md  notes\nMore files exist. Narrow the list with /drive ls <prefix>.");
        assert!(listing_text(br#"{"items":[],"nextCursor":null}"#, false).starts_with("No files yet."));
        assert_eq!(listing_text(b"not json", false), "not json");
    }

    #[test]
    fn remote_path_rejects_traversal_and_reserved_directory() {
        assert!(remote("project/report.txt").is_ok());
        assert!(remote("../outside").is_err());
        assert!(remote("/folder/../outside").is_err());
        assert!(remote("/.FREEPI/key-check").is_err());
        assert!(remote("folder\\private.txt").is_err());
    }

    #[test]
    fn secret_names_match_sensitive_files() {
        assert!(secret(".env.production"));
        assert!(secret("id_ed25519"));
        assert!(secret("service-credentials.json"));
        assert!(!secret("report.md"));
    }

    #[test]
    fn hard_credentials_are_never_allowlisted_by_allow_secret() {
        for name in [
            "auth.json",
            "credentials.json",
            "secrets.json",
            "service-credentials.json",
            ".npmrc",
            "byo-credentials.json",
            "agent-drive-123abc.json",
            "agent-drive-cli-123abc.json",
            "id_ed25519",
            "account-key.pem",
        ] {
            assert!(hard_secret_name(name), "{name}");
        }
        assert!(!hard_secret_name(".env.local"));
        assert!(!hard_secret_name("report.md"));
    }

    #[test]
    fn local_paths_must_be_relative_and_canonical() {
        assert!(local_relative_path("notes/report.md").is_ok());
        for invalid in [
            "",
            ".",
            "../secret",
            "a/../secret",
            "/tmp/file",
            "~/file",
            "a\\..\\secret",
        ] {
            assert!(local_relative_path(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn tool_results_use_openai_text_content_blocks() {
        let result = tool_result("saved", true);
        assert_eq!(result["content"].len(), 1);
        assert_eq!(result["content"][0]["type"], "text");
        assert_eq!(result["content"][0]["text"], "saved");
    }

    #[test]
    fn tool_output_is_bounded_in_bytes() {
        let text = "界".repeat(TOOL_TEXT_MAX);
        let bounded = bounded_text(&text);
        assert!(bounded.len() <= TOOL_TEXT_MAX);
        assert!(bounded.ends_with("[Output truncated.]"));
    }

    #[test]
    fn local_state_identity_includes_subject_and_freepi_origin() {
        let first = state_identity("user-1", "https://api.example");
        assert_eq!(first, state_identity("user-1", "https://api.example"));
        assert_ne!(first, state_identity("user-2", "https://api.example"));
        assert_ne!(first, state_identity("user-1", "https://other.example"));
    }

    #[cfg(unix)]
    #[test]
    fn local_download_write_is_atomic_project_scoped_and_no_replace_by_default() {
        use std::os::unix::fs::symlink;
        let root =
            std::env::temp_dir().join(format!("typo-drive-write-{}", crate::session::millis()));
        let outside =
            std::env::temp_dir().join(format!("typo-drive-outside-{}", crate::session::millis()));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        write_project_file(&root, Path::new("nested/report.bin"), b"first", false).unwrap();
        assert_eq!(fs::read(root.join("nested/report.bin")).unwrap(), b"first");
        assert!(
            write_project_file(&root, Path::new("nested/report.bin"), b"second", false).is_err()
        );
        write_project_file(&root, Path::new("nested/report.bin"), b"second", true).unwrap();
        assert_eq!(fs::read(root.join("nested/report.bin")).unwrap(), b"second");
        symlink(&outside, root.join("linked")).unwrap();
        assert!(write_project_file(&root, Path::new("linked/escape"), b"no", true).is_err());
        assert!(!outside.join("escape").exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn recovery_path_stays_private_and_outside_project_git() {
        let root =
            std::env::temp_dir().join(format!("typo-drive-home-{}", crate::freepi::new_uuid()));
        let project = root.join("project");
        let repo = root.join("repo");
        let outside =
            std::env::temp_dir().join(format!("typo-drive-outside-{}", crate::freepi::new_uuid()));
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        assert_eq!(
            backup_path(&root, &project, "~/drive-backup.json").unwrap(),
            root.canonicalize().unwrap().join("drive-backup.json")
        );
        assert!(backup_path(&root, &project, "~/project/drive-backup.json").is_err());
        assert!(backup_path(&root, &repo, "~/repo/drive-backup.json").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&outside, root.join("linked")).unwrap();
            assert!(backup_path(&root, &project, "~/linked/drive-backup.json").is_err());
        }
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside);
    }
}
