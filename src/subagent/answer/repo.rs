//! What git and cargo would use, found by reading files: no configured command runs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The repository the agent's folder belongs to.
pub(crate) struct Repo {
    /// The folder that holds the `.git` entry.
    pub top: PathBuf,
    /// The git folder of this work tree (its own index lives here).
    pub git_dir: PathBuf,
    /// The shared git folder (config, hooks, objects).
    pub common_dir: PathBuf,
}

/// Environment that tells git to use another repository, configuration or program.
fn redirected_by_environment() -> bool {
    std::env::vars_os().any(|(name, _)| {
        let name = name.to_string_lossy();
        name.starts_with("GIT_CONFIG")
            || matches!(
                name.as_ref(),
                "GIT_DIR" | "GIT_WORK_TREE" | "GIT_COMMON_DIR" | "GIT_INDEX_FILE" | "GIT_OBJECT_DIRECTORY"
                    | "GIT_ALTERNATE_OBJECT_DIRECTORIES" | "GIT_EXTERNAL_DIFF" | "GIT_EXEC_PATH" | "GIT_CEILING_DIRECTORIES"
                    | "GIT_DISCOVERY_ACROSS_FILESYSTEM"
            )
    })
}

/// Whether a folder itself looks like a repository without a work tree: git would use
/// the `config` beside these, wherever the folder is.
pub(crate) fn looks_bare(dir: &Path) -> bool {
    dir.join("HEAD").is_file() && dir.join("objects").is_dir() && dir.join("refs").is_dir()
}

/// The repository git would use in `root`, or why that is not certain. Every folder from
/// `root` up to the one with the `.git` entry must not look like a bare repository.
pub(crate) fn find(root: &Path) -> Result<Repo, String> {
    if redirected_by_environment() {
        return Err("Git is pointed elsewhere by the environment.".into());
    }
    for dir in root.ancestors() {
        if looks_bare(dir) {
            return Err("A folder here looks like a bare git repository, whose settings could run a command.".into());
        }
        let entry = dir.join(".git");
        let Ok(meta) = std::fs::symlink_metadata(&entry) else {
            // Git takes a folder with `HEAD` for a repository, whatever else is beside it
            // (`commondir` can point to the rest), and file systems may ignore case.
            let entries = std::fs::read_dir(dir).map_err(|_| "A folder here could not be read.".to_owned())?;
            if entries.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("HEAD")) {
                return Err("A folder here has a `HEAD` entry, which git could take for a repository.".into());
            }
            continue;
        };
        let git_dir = if meta.is_dir() {
            entry
        } else if meta.is_file() {
            let text = std::fs::read_to_string(&entry).map_err(|_| "The git folder could not be read.".to_owned())?;
            let target = text.trim().strip_prefix("gitdir:").ok_or("The git folder could not be read.")?.trim();
            dir.join(target)
        } else {
            return Err("The git folder is a link.".into());
        };
        if !git_dir.join("HEAD").is_file() {
            return Err("The git folder could not be read.".into());
        }
        let common_dir = match std::fs::read_to_string(git_dir.join("commondir")) {
            Ok(text) => git_dir.join(text.trim()),
            Err(_) => git_dir.clone(),
        };
        return Ok(Repo { top: dir.to_path_buf(), git_dir, common_dir });
    }
    Err("The folder is not inside a git repository.".into())
}

/// One of git's settings, as `git config --list --show-origin -z` gives it.
pub(crate) struct Setting {
    /// Where it was read: `file:<path>` (the path as git named it), or another source.
    pub origin: String,
    /// The key as git prints it: section and name in lower case.
    pub key: String,
    pub value: Option<String>,
}

/// How long git may take to list its settings, and how much it may print.
const SETTINGS_TIME: std::time::Duration = std::time::Duration::from_secs(2);
const SETTINGS_BYTES: u64 = 1 << 20;

/// Settings once read, or why they could not be.
type Read = Result<std::rc::Rc<Vec<Setting>>, String>;

thread_local! {
    /// The settings read for the question being judged, by git folder: git runs once per
    /// question, and nothing is kept for the next one.
    static QUESTION: std::cell::RefCell<Option<std::collections::HashMap<PathBuf, Read>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `judge` as one question: git's settings are read at most once per repository in it.
pub(crate) fn one_question<T>(judge: impl FnOnce() -> T) -> T {
    let started = QUESTION.with(|q| {
        let mut q = q.borrow_mut();
        q.is_none().then(|| *q = Some(Default::default())).is_some()
    });
    let result = judge();
    if started {
        QUESTION.with(|q| *q.borrow_mut() = None);
    }
    result
}

/// `git`, as the agent's own command would start it. Tests use a home of their own, so
/// the settings of the computer they run on do not count.
pub(crate) fn git_command() -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new("git");
    #[cfg(test)]
    {
        let home = std::env::temp_dir().join(format!("typo-answer-home-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        command.env("HOME", &home).env("XDG_CONFIG_HOME", home.join(".config")).env("GIT_CONFIG_NOSYSTEM", "1");
    }
    command
}

/// Git's settings for the repository, read by git itself in the agent's folder. Only
/// called after [`find`] accepted the repository: a planted one is never asked. Listing
/// settings runs no hook, fsmonitor or alias, and no pager when the output is not a
/// terminal (`--no-pager` as well).
pub(crate) fn settings(repo: &Repo, root: &Path) -> Read {
    let memo = QUESTION.with(|q| q.borrow().as_ref().and_then(|m| m.get(&repo.git_dir).cloned()));
    if let Some(found) = memo {
        return found;
    }
    let found = read_settings(root).map(std::rc::Rc::new);
    QUESTION.with(|q| {
        if let Some(m) = q.borrow_mut().as_mut() {
            m.insert(repo.git_dir.clone(), found.clone());
        }
    });
    found
}

fn read_settings(root: &Path) -> Result<Vec<Setting>, String> {
    use std::io::Read;
    let unreadable = || "Git's settings could not be read.".to_owned();
    let mut command = git_command();
    command
        .args(["--no-pager", "config", "--list", "--show-origin", "--includes", "-z"])
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|_| "Git could not be started to read its settings.".to_owned())?;
    let stdout = child.stdout.take().ok_or_else(unreadable)?;
    let reader = std::thread::Builder::new()
        .name("typo-git-settings".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = stdout.take(SETTINGS_BYTES + 1).read_to_end(&mut bytes);
            read.ok().filter(|_| bytes.len() as u64 <= SETTINGS_BYTES).map(|_| bytes)
        })
        .map_err(|_| unreadable())?;
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < SETTINGS_TIME => std::thread::sleep(std::time::Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader.join().ok().flatten();
    let Some(status) = status else { return Err("Git took too long to list its settings.".into()) };
    // Exit 1 with no output: there are no settings at all.
    let (true, Some(bytes)) = (status.success() || status.code() == Some(1), bytes) else { return Err(unreadable()) };
    let text = String::from_utf8(bytes).map_err(|_| unreadable())?;
    let mut fields: Vec<&str> = text.split('\0').collect();
    if fields.pop() != Some("") || !fields.len().is_multiple_of(2) {
        return Err(unreadable());
    }
    Ok(fields
        .chunks(2)
        .map(|pair| {
            let (key, value) = match pair[1].split_once('\n') {
                Some((key, value)) => (key, Some(value.to_owned())),
                None => (pair[1], None),
            };
            Setting { origin: pair[0].to_owned(), key: key.to_owned(), value }
        })
        .collect())
}

/// `path` with `.` and `..` taken away as text.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Whether `path` (that may not exist) lies in the work tree or the agent's folder, as
/// written or after the links of its existing part.
fn inside(path: &Path, repo: &Repo, root: &Path) -> bool {
    let named = lexical(path);
    let mut existing = named.as_path();
    let mut rest = Vec::new();
    let real = loop {
        if let Ok(real) = std::fs::canonicalize(existing) {
            break rest.iter().rev().fold(real, |p: PathBuf, n: &&std::ffi::OsStr| p.join(n));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                existing = parent;
            }
            _ => break named.clone(),
        }
    };
    [&named, &real].iter().any(|p| p.starts_with(&repo.top) || p.starts_with(root))
}

/// A path written in a setting: `~/` is the home folder; `~user/`, `%(prefix)/` and
/// `:(optional)` forms are not followed. Relative ones start at `base`.
fn setting_path(value: &str, base: &Path) -> Result<PathBuf, String> {
    let odd = || Err("A git setting names a path in a form Typo does not follow.".to_owned());
    let path = if let Some(rest) = value.strip_prefix("~/") {
        let Some(home) = std::env::var_os("HOME") else { return odd() };
        PathBuf::from(home).join(rest)
    } else if value.is_empty() || value.starts_with('~') || value.starts_with(":(") || value.contains("%(") {
        return odd();
    } else {
        PathBuf::from(value)
    };
    Ok(base.join(path))
}

fn last<'a>(settings: &'a [Setting], key: &str) -> Option<&'a Setting> {
    settings.iter().rev().find(|s| s.key == key)
}

/// Settings that name a program the allowed git commands may start: `add`, `diff` and
/// `status` run filters, `diff`, `log -p` and `show` run converters, `commit` may sign.
fn runs_program(key: &str) -> bool {
    matches!(key, "core.fsmonitor" | "diff.external" | "gpg.program")
        || (key.starts_with("filter.") && [".clean", ".smudge", ".process"].iter().any(|end| key.ends_with(end)))
        || (key.starts_with("diff.") && [".command", ".textconv"].iter().any(|end| key.ends_with(end)))
        || (key.starts_with("gpg.") && [".program", ".defaultkeycommand"].iter().any(|end| key.ends_with(end)))
}

/// Programs that run no code from the project, by a bare name or a path outside it.
/// Anything else could be a script the agent may edit, or start one.
fn known_program(value: &str, repo: &Repo, root: &Path) -> bool {
    let Some(program) = value.split_whitespace().next() else { return false };
    let path = Path::new(program);
    !value.contains([';', '|', '&', '$', '`', '\n', '<', '>', '(', ')'])
        && matches!(path.file_name().and_then(|n| n.to_str()), Some("git-lfs" | "gpg" | "gpg2" | "gpgsm" | "ssh-keygen" | "op-ssh-sign" | "difft"))
        && (path.as_os_str() == path.file_name().unwrap_or_default() || path.is_absolute() && !inside(path, repo, root))
}

/// Why git's settings make any git command unsafe here, or the hooks folder they give.
fn hooks_dir(repo: &Repo, root: &Path, settings: &[Setting]) -> Result<PathBuf, String> {
    if settings.iter().any(|s| s.key.starts_with("hook.")) {
        return Err("Git's settings define hooks.".into());
    }
    let own = [lexical(&repo.common_dir.join("config")), lexical(&repo.git_dir.join("config.worktree"))];
    for setting in settings {
        // Files are named as git named them: relative ones from the work tree's top,
        // where git moves before reading them.
        let Some(file) = setting.origin.strip_prefix("file:") else {
            return Err("A git setting comes from somewhere Typo does not check.".into());
        };
        let file = lexical(&repo.top.join(file));
        if !own.contains(&file) && inside(&file, repo, root) {
            return Err("Git reads settings from a file in the project.".into());
        }
        let include = setting.key == "include.path" || (setting.key.starts_with("includeif.") && setting.key.ends_with(".path"));
        if include {
            let base = file.parent().unwrap_or(root);
            let target = setting_path(setting.value.as_deref().unwrap_or(""), base)?;
            if inside(&target, repo, root) {
                return Err("Git's settings include a file in the project.".into());
            }
        }
    }
    for setting in settings.iter().filter(|s| runs_program(&s.key)) {
        let value = setting.value.as_deref().unwrap_or("");
        let boolean = matches!(value.to_ascii_lowercase().as_str(), "" | "true" | "false" | "yes" | "no" | "on" | "off" | "1" | "0");
        if !boolean && !known_program(value, repo, root) {
            return Err(format!("Git's setting {} runs a program Typo does not know.", setting.key));
        }
    }
    match last(settings, "core.hookspath").and_then(|s| s.value.as_deref()) {
        Some(folder) => setting_path(folder, &repo.top),
        None => Ok(repo.common_dir.join("hooks")),
    }
}

/// Hooks every git command may run: refreshing the index, or moving a ref.
pub(crate) const EVERY_COMMAND_HOOKS: &[&str] = &["post-index-change", "reference-transaction"];

/// Why changing `path` could plant a hook: it is inside a hooks folder git would use, or
/// git's settings cannot tell which one that is.
pub(crate) fn hooks_folder_problem(path: &Path) -> Option<String> {
    let start = path.ancestors().find(|p| p.is_dir())?;
    let repo = find(start).ok()?;
    let folder = match settings(&repo, start).and_then(|s| hooks_dir(&repo, start, &s)) {
        Ok(folder) => folder,
        Err(why) => return Some(why),
    };
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let target = real(start).join(path.strip_prefix(start).ok()?);
    let inside = [repo.common_dir.join("hooks"), folder]
        .iter()
        .any(|folder| path.starts_with(folder) || target.starts_with(real(folder)));
    inside.then(|| "It changes the folder git runs hooks from.".to_owned())
}

/// Why a git command could run a hook or a program from the project, after git's own
/// settings are read. `only`: just these hooks in the hooks folder matter (`None`: any).
pub(crate) fn hooks_problem(repo: &Repo, root: &Path, only: Option<&[&str]>) -> Option<String> {
    let hooks = match settings(repo, root).and_then(|s| hooks_dir(repo, root, &s)) {
        Ok(folder) => folder,
        Err(why) => return Some(why),
    };
    let entries = match std::fs::read_dir(&hooks) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some("Git's hooks folder could not be read.".into()),
    };
    for entry in entries {
        let Ok(entry) = entry else { return Some("Git's hooks folder could not be read.".into()) };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".sample") || only.is_some_and(|list| !list.contains(&name.as_str())) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(entry.path()) else {
            return Some("Git's hooks folder could not be read.".into());
        };
        #[cfg(unix)]
        let runs = meta.is_file() && std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
        #[cfg(not(unix))]
        let runs = meta.is_file();
        if runs {
            return Some("A git hook would run, and it may call the project's own files.".into());
        }
    }
    None
}

/// The paths git tracks in this work tree, read from its index (versions 2 to 4). `None`
/// when the index cannot be read for certain: a split index, another hash, a damaged file.
pub(crate) fn tracked(repo: &Repo) -> Option<HashSet<Vec<u8>>> {
    let config = std::fs::read(repo.common_dir.join("config")).ok().map(|b| String::from_utf8_lossy(&b).to_ascii_lowercase()).unwrap_or_default();
    let hash = if config.contains("sha256") { 32 } else { 20 };
    if config.contains("splitindex") {
        return None;
    }
    let data = std::fs::read(repo.git_dir.join("index")).ok()?;
    index_names(&data, hash)
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The names in a git index file.
pub(crate) fn index_names(data: &[u8], hash: usize) -> Option<HashSet<Vec<u8>>> {
    if data.get(..4)? != b"DIRC" {
        return None;
    }
    let version = be32(data, 4)?;
    if !(2..=4).contains(&version) {
        return None;
    }
    let count = be32(data, 8)? as usize;
    let mut names = HashSet::new();
    let mut previous: Vec<u8> = Vec::new();
    let mut at = 12;
    for _ in 0..count {
        let start = at;
        // ctime, mtime, dev, ino, mode, uid, gid, size: ten 32-bit fields, then the hash.
        let flags_at = start + 40 + hash;
        let flags = u16::from_be_bytes(data.get(flags_at..flags_at + 2)?.try_into().ok()?);
        let mut name_at = flags_at + 2;
        if version >= 3 && flags & 0x4000 != 0 {
            name_at += 2;
        }
        let name = if version == 4 {
            // The name drops `strip` bytes from the previous one and adds what follows.
            let mut byte = *data.get(name_at)?;
            let mut strip = u64::from(byte & 0x7f);
            name_at += 1;
            while byte & 0x80 != 0 {
                byte = *data.get(name_at)?;
                strip = ((strip + 1) << 7) | u64::from(byte & 0x7f);
                name_at += 1;
            }
            let keep = previous.len().checked_sub(usize::try_from(strip).ok()?)?;
            let end = name_at + data.get(name_at..)?.iter().position(|b| *b == 0)?;
            let mut name = previous[..keep].to_vec();
            name.extend_from_slice(&data[name_at..end]);
            at = end + 1;
            name
        } else {
            let end = name_at + data.get(name_at..)?.iter().position(|b| *b == 0)?;
            // Each entry is padded with one to eight NULs to a multiple of eight bytes.
            at = start + ((end - start + 8) & !7);
            data[name_at..end].to_vec()
        };
        previous.clone_from(&name);
        names.insert(name);
    }
    // Extensions follow: a 4-byte name, a 4-byte size, the data. A sparse index lists
    // whole folders and a split index keeps entries elsewhere: neither lists every file.
    let end = data.len().checked_sub(hash)?;
    while at < end {
        let signature = data.get(at..at + 4)?;
        if signature == b"sdir" || signature == b"link" {
            return None;
        }
        at = at.checked_add(8 + be32(data, at + 4)? as usize)?;
    }
    (at == end).then_some(names)
}

/// Why cargo would use a manifest that git does not track: every `Cargo.toml` from the
/// agent's folder up to the top of the repository must be tracked, and there must be one.
pub(crate) fn cargo_problem(root: &Path) -> Option<String> {
    let repo = match find(root) {
        Ok(repo) => repo,
        Err(why) => return Some(why),
    };
    let Some(tracked) = tracked(&repo) else {
        return Some("Typo could not read which files git tracks.".into());
    };
    let top = std::fs::canonicalize(&repo.top).ok()?;
    let mut found = false;
    for dir in root.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if std::fs::symlink_metadata(&manifest).is_ok() {
            found = true;
            let relative = manifest.strip_prefix(&top).ok().and_then(|p| p.to_str()).map(|p| p.replace('\\', "/"));
            if !relative.is_some_and(|p| tracked.contains(p.as_bytes())) || manifest.is_symlink() {
                return Some("Cargo would use a Cargo.toml that git does not track.".into());
            }
        }
        if dir == top {
            break;
        }
    }
    (!found).then(|| "There is no Cargo.toml here.".into())
}
