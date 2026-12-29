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

/// Every configuration file git reads for this repository, where Typo can know it.
fn config_files(repo: &Repo) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".config")));
    let mut files = vec![repo.common_dir.join("config"), repo.git_dir.join("config.worktree")];
    files.extend(home.map(|h| h.join(".gitconfig")));
    files.extend(xdg.map(|x| x.join("git/config")));
    // A git installed under another prefix reads `<prefix>/etc/gitconfig`.
    for dir in std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default() {
        if dir.join("git").is_file()
            && let Some(prefix) = dir.parent()
        {
            files.push(prefix.join("etc/gitconfig"));
        }
    }
    for system in [
        "/etc/gitconfig",
        "/usr/local/etc/gitconfig",
        "/opt/homebrew/etc/gitconfig",
        "/Library/Developer/CommandLineTools/usr/share/git-core/gitconfig",
        "/Applications/Xcode.app/Contents/Developer/usr/share/git-core/gitconfig",
    ] {
        files.push(PathBuf::from(system));
    }
    files
}

/// Why `git commit` or `git switch` could run a hook, or `None` when none can run: the
/// hooks folder git uses holds nothing executable but `.sample` files. A folder moved by
/// `core.hooksPath`, or a configuration that includes others, cannot be followed safely.
/// Hooks every git command may run: refreshing the index, or moving a ref.
pub(crate) const EVERY_COMMAND_HOOKS: &[&str] = &["post-index-change", "reference-transaction"];

/// The hooks folders `core.hooksPath` names in the repository's settings, as git resolves
/// them (relative to the work tree).
fn named_hooks_folders(repo: &Repo) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for file in config_files(repo) {
        let Ok(bytes) = std::fs::read(&file) else { continue };
        for line in String::from_utf8_lossy(&bytes).lines() {
            let line = line.trim();
            let Some((key, value)) = line.split_once('=') else { continue };
            if key.trim().eq_ignore_ascii_case("hookspath") {
                let value = value.trim().trim_matches('"');
                found.push(repo.top.join(value));
            }
        }
    }
    found
}

/// Why changing `path` could plant a hook: it is inside a hooks folder git would use.
pub(crate) fn hooks_folder_problem(path: &Path) -> Option<String> {
    let start = path.ancestors().find(|p| p.is_dir())?;
    let repo = find(start).ok()?;
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let target = real(start).join(path.strip_prefix(start).ok()?);
    let inside = std::iter::once(repo.common_dir.join("hooks"))
        .chain(named_hooks_folders(&repo))
        .any(|folder| path.starts_with(&folder) || target.starts_with(real(&folder)));
    inside.then(|| "It changes the folder git runs hooks from.".to_owned())
}

/// `only`: just these hooks matter (`None`: any hook).
pub(crate) fn hooks_problem(repo: &Repo, only: Option<&[&str]>) -> Option<String> {
    for file in config_files(repo) {
        let text = match std::fs::read(&file) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).to_ascii_lowercase(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Some("Git's settings could not be read.".into()),
        };
        if text.contains("hookspath") || text.contains("[include") {
            return Some("Git's hooks folder cannot be found for certain.".into());
        }
    }
    let hooks = repo.common_dir.join("hooks");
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
