//! Local media crosses a trust boundary when it is displayed, opened, or uploaded.
//! Validate the opened file, keep clipboard exceptions per process, and create
//! generated outputs exclusively under the working directory.
use crate::Error;
use sha2::{Digest, Sha256};
#[cfg(any(test, not(unix)))]
use std::fs;
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

/// No tool, provider or agent credentials are needed by decoders and viewers.
pub(crate) fn command(name: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut cmd = crate::process_env::command(name);
    cmd.env_clear();
    for key in [
        "PATH",
        "HOME",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "SystemRoot",
        "WINDIR",
        "LOCALAPPDATA",
        "APPDATA",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "PULSE_SERVER",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd
}

pub(crate) fn remote() -> bool {
    ["SSH_TTY", "SSH_CONNECTION", "SSH_CLIENT"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
}

pub(crate) const IMAGE_LIMIT: u64 = 10 * 1024 * 1024;
const PASTED_IMAGE_LIMIT: usize = 5 * 1024 * 1024;

struct PastedImage {
    id: u64,
    path: PathBuf,
    digest: [u8; 32],
    identity: File,
}

static PASTES: Mutex<VecDeque<PastedImage>> = Mutex::new(VecDeque::new());
static NEXT_PASTE_ID: AtomicU64 = AtomicU64::new(1);

/// Allow exactly the bytes pasted in this process, never the entire temp directory.
fn remember_paste(path: &Path, data: &[u8]) -> Result<u64, Error> {
    if data.is_empty() || data.len() > PASTED_IMAGE_LIMIT || crate::image::mime(data).is_none() {
        return Err("Clipboard image must be a supported image under 5 MiB.".into());
    }
    let real = path.canonicalize()?;
    if real != path
        || real
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|name| name != "pasted-images")
        || real
            .file_name()
            .and_then(|name| name.to_str())
            .is_none_or(|name| !name.starts_with("paste-"))
    {
        return Err("Cannot register a changed clipboard image path.".into());
    }
    let identity = open_owned_paste(&real)?;
    // File::try_clone shares the underlying file offset. Read a separate
    // handle so the identity handle remains at its initial position.
    let bytes = read(open_owned_paste(&real)?, PASTED_IMAGE_LIMIT as u64)?;
    if bytes != data || !crate::permissions::same_open_file(&identity, &real) {
        return Err("Clipboard image changed while it was being saved.".into());
    }
    let id = NEXT_PASTE_ID.fetch_add(1, Ordering::Relaxed);
    let record = PastedImage {
        id,
        path: real,
        digest: Sha256::digest(data).into(),
        identity,
    };
    let evicted = {
        let mut pastes = PASTES
            .lock()
            .map_err(|_| "Clipboard image registry is unavailable.")?;
        let evicted = if pastes.len() >= 128 {
            pastes.pop_front()
        } else {
            None
        };
        pastes.push_back(record);
        evicted
    };
    if let Some(evicted) = evicted {
        remove_owned_paste(&evicted);
    }
    Ok(id)
}

fn open_owned_paste(path: &Path) -> Result<File, Error> {
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )?)
    };
    #[cfg(not(unix))]
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.len() == 0
        || meta.len() > PASTED_IMAGE_LIMIT as u64
        || !crate::permissions::same_open_file(&file, path)
    {
        return Err("Cannot register a changed clipboard image.".into());
    }
    Ok(file)
}

pub(crate) fn pasted_image_id_for_path(path: &Path) -> Option<u64> {
    let real = path.canonicalize().ok()?;
    if real != path {
        return None;
    }
    PASTES
        .lock()
        .ok()?
        .iter()
        .find(|paste| {
            paste.path == real && crate::permissions::same_open_file(&paste.identity, &real)
        })
        .map(|paste| paste.id)
}

pub(crate) fn pasted_image_path(id: u64) -> Option<PathBuf> {
    PASTES
        .lock()
        .ok()?
        .iter()
        .find(|paste| {
            paste.id == id && crate::permissions::same_open_file(&paste.identity, &paste.path)
        })
        .map(|paste| paste.path.clone())
}

fn remove_owned_paste(paste: &PastedImage) {
    if !crate::permissions::same_open_file(&paste.identity, &paste.path) {
        return;
    }
    let Ok(file) = open_owned_paste(&paste.path) else {
        return;
    };
    let Ok(bytes) = read(file, PASTED_IMAGE_LIMIT as u64) else {
        return;
    };
    if Sha256::digest(&bytes)[..] == paste.digest {
        let _ = std::fs::remove_file(&paste.path);
    }
}

#[cfg(test)]
fn clear_paste(id: u64) {
    let paste = PASTES.lock().ok().and_then(|mut pastes| {
        let index = pastes.iter().position(|paste| paste.id == id)?;
        pastes.remove(index)
    });
    if let Some(paste) = paste {
        remove_owned_paste(&paste);
    }
}

/// Remove clipboard images created by this process when a Freepi session ends.
pub(crate) fn clear_pastes() {
    let pastes = PASTES
        .lock()
        .map(|mut pastes| pastes.drain(..).collect::<Vec<_>>())
        .unwrap_or_default();
    for paste in pastes {
        remove_owned_paste(&paste);
    }
}

pub(crate) fn save_pasted_image(bytes: &[u8], ext: &str) -> Result<String, Error> {
    let root = crate::resources::agent_dir()?;
    let path = write_paste_in(&root, bytes, ext)?;
    if let Err(error) = remember_paste(&path, bytes) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path.to_string_lossy().into_owned())
}

fn write_paste_in(root: &Path, bytes: &[u8], ext: &str) -> Result<PathBuf, Error> {
    if bytes.is_empty()
        || bytes.len() > PASTED_IMAGE_LIMIT
        || crate::image::mime(bytes).is_none()
        || !matches!(ext, "png" | "jpg" | "webp" | "gif")
    {
        return Err("Clipboard image must be a supported image under 5 MiB.".into());
    }
    let mut random = [0u8; 16];
    getrandom::getrandom(&mut random).map_err(|_| "Could not choose a unique filename.")?;
    let name = format!("paste-{}.{}", hex(&random), ext);
    #[cfg(unix)]
    if !root.exists() {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root)?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let path = root.join("pasted-images").join(&name);
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, fchmod, mkdirat, open, openat};
        let directory_flags =
            OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY;
        let root_fd = open(&root, directory_flags, Mode::empty())?;
        if let Err(error) = mkdirat(&root_fd, "pasted-images", Mode::RWXU)
            && error != rustix::io::Errno::EXIST
        {
            return Err(error.into());
        }
        let dir = openat(&root_fd, "pasted-images", directory_flags, Mode::empty())?;
        fchmod(&dir, Mode::RWXU)?;
        let mut file = File::from(openat(
            &dir,
            name.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::RUSR | Mode::WUSR,
        )?);
        fchmod(&file, Mode::RUSR | Mode::WUSR)?;
        if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(error.into());
        }
    }
    #[cfg(not(unix))]
    {
        if let Err(error) = std::fs::create_dir(&path.parent().unwrap())
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let folder = path.parent().unwrap();
        if folder.canonicalize()? != folder
            || std::fs::symlink_metadata(folder)?.file_type().is_symlink()
        {
            return Err("Cannot write clipboard images through a directory link.".into());
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(error.into());
        }
    }
    Ok(path)
}

#[cfg(test)]
pub(crate) fn write_paste_for_test(root: &Path, bytes: &[u8]) -> Result<(PathBuf, u64), Error> {
    let path = write_paste_in(root, bytes, "png")?;
    let id = remember_paste(&path, bytes)?;
    Ok((path, id))
}

#[cfg(test)]
pub(crate) fn clear_paste_for_test(id: u64) {
    clear_paste(id);
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(DIGITS[(byte >> 4) as usize] as char);
        result.push(DIGITS[(byte & 15) as usize] as char);
    }
    result
}

pub(crate) fn open(cwd: &Path, path: &str, limit: u64) -> Result<(PathBuf, File), Error> {
    let path = crate::tools::resolve_path(cwd, path)?;
    let root = cwd.canonicalize()?;
    if !path.starts_with(cwd) && !path.starts_with(&root) {
        return Err("Media must be inside the project folder.".into());
    }
    let real = path.canonicalize()?;
    if !real.starts_with(&root) {
        return Err("Media must be inside the project folder.".into());
    }
    let file = checked_open(&real, limit)?;
    Ok((real, file))
}

fn checked_open(real: &Path, limit: u64) -> Result<File, Error> {
    if !real.is_file() {
        return Err("Choose a regular media file.".into());
    }
    let args = json::object! { path: real.to_string_lossy().as_ref() };
    if let Some(reason) = crate::freepi::guard::check_tool_call("read", &args)
        .or_else(|| crate::permissions::credential_violation("read", &args))
    {
        return Err(reason.into());
    }
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(open(
            real,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )?)
    };
    #[cfg(not(unix))]
    let file = File::open(real)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return Err(format!(
            "Expected a nonempty file of at most {} MiB.",
            limit / 1048576
        )
        .into());
    }
    if real.canonicalize()? != real
        || !crate::permissions::same_open_file(&file, real)
        || crate::permissions::is_credential_handle(
            &file,
            crate::resources::agent_dir().ok().as_deref(),
        )
    {
        return Err("Cannot open a protected or changed file.".into());
    }
    Ok(file)
}

pub(crate) fn read(file: File, limit: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > limit {
        return Err("The media file changed size while being read.".into());
    }
    Ok(bytes)
}

pub(crate) fn open_image(
    cwd: &Path,
    path: &str,
    limit: u64,
) -> Result<(PathBuf, Vec<u8>, &'static str), Error> {
    let paste = if Path::new(path).is_absolute() {
        let real = Path::new(path).canonicalize()?;
        PASTES.lock().ok().and_then(|list| {
            list.iter()
                .find(|paste| {
                    paste.path == real && crate::permissions::same_open_file(&paste.identity, &real)
                })
                .map(|paste| (paste.path.clone(), paste.digest))
        })
    } else {
        None
    };
    let (real, bytes) = if let Some((real, digest)) = paste {
        let bytes = read(checked_open(&real, limit)?, limit)?;
        if Sha256::digest(&bytes)[..] != digest {
            return Err("The pasted image changed. Paste it again.".into());
        }
        (real, bytes)
    } else {
        let (real, file) = open(cwd, path, limit)?;
        (real, read(file, limit)?)
    };
    let mime =
        crate::image::mime(&bytes).ok_or("Unsupported image. Use PNG, JPEG, WebP, GIF or BMP.")?;
    Ok((real, bytes, mime))
}

fn slug(hint: &str) -> String {
    let mut slug = String::new();
    for word in hint
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word[..word.len().min(40 - slug.len())].to_ascii_lowercase());
        if slug.len() >= 40 {
            break;
        }
    }
    if slug.is_empty() {
        "media".to_owned()
    } else {
        slug.trim_end_matches('-').to_owned()
    }
}

/// Where [`save`] puts a file, for the permission rules too.
pub(crate) fn saved_path(dir: &str, hint: &str, ext: &str, [a, b, c]: [u8; 3]) -> String {
    format!("{dir}/{}-{a:02x}{b:02x}{c:02x}.{ext}", slug(hint))
}

pub(crate) fn save(
    cwd: &Path,
    dir: &str,
    hint: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<String, Error> {
    if bytes.is_empty()
        || dir.is_empty()
        || !Path::new(dir)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        || ext.is_empty()
        || !ext.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err("Invalid media destination or empty file.".into());
    }
    let mut random = [0u8; 3];
    getrandom::getrandom(&mut random).map_err(|_| "Could not choose a unique filename.")?;
    let saved = saved_path(dir, hint, ext, random);
    let name = &saved[dir.len() + 1..];
    let root = cwd.canonicalize()?;
    #[cfg(unix)]
    {
        use rustix::fs::{AtFlags, Mode, OFlags, mkdirat, openat, unlinkat};
        let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY;
        let mut folder = rustix::fs::open(&root, flags, Mode::empty())?;
        for part in Path::new(dir).components() {
            if let Err(error) = mkdirat(&folder, part.as_os_str(), Mode::RWXU)
                && error != rustix::io::Errno::EXIST
            {
                return Err(error.into());
            }
            folder = openat(&folder, part.as_os_str(), flags, Mode::empty())?;
        }
        let flags =
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut output = File::from(openat(
            &folder,
            name,
            flags,
            Mode::RUSR | Mode::WUSR,
        )?);
        if let Err(error) = output.write_all(bytes) {
            let _ = unlinkat(&folder, name, AtFlags::empty());
            return Err(error.into());
        }
    }
    #[cfg(not(unix))]
    {
        let mut folder = root.clone();
        for part in Path::new(dir).components() {
            folder.push(part);
            if let Err(error) = fs::create_dir(&folder)
                && error.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(error.into());
            }
            if folder.canonicalize()? != folder || fs::symlink_metadata(&folder)?.is_symlink() {
                return Err("Cannot write media through a directory link.".into());
            }
        }
        let file = folder.join(name);
        let mut output = File::create_new(&file)?;
        if let Err(error) = output.write_all(bytes) {
            drop(output);
            let _ = fs::remove_file(file);
            return Err(error.into());
        }
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ICON: &[u8] = include_bytes!("../docs/brand/icon-512.png");

    #[test]
    fn unique_private_outputs_and_scoped_reads() {
        let root = std::env::temp_dir().join(format!("typo-file-{}", crate::freepi::new_uuid()));
        fs::create_dir(&root).unwrap();
        let a = save(&root, "images", "../Light & shade", "png", ICON).unwrap();
        let b = save(&root, "images", "../Light & shade", "png", ICON).unwrap();
        assert!(a.starts_with("images/light-shade-"));
        assert_ne!(a, b);
        assert_eq!(open_image(&root, &a, IMAGE_LIMIT).unwrap().1, ICON);
        assert!(open(&root, &a, 10).is_err());
        assert!(open(&root.join("images"), "../../", IMAGE_LIMIT).is_err());
        assert!(save(&root, "../escape", "x", "png", ICON).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            assert_eq!(
                fs::metadata(root.join(&a)).unwrap().permissions().mode() & 0o077,
                0
            );
            symlink(root.join("images"), root.join("alias")).unwrap();
            assert!(save(&root, "alias", "z", "png", ICON).is_err());
            fs::create_dir(root.join("project")).unwrap();
            symlink(root.join(&a), root.join("project/hidden.png")).unwrap();
            assert!(open_image(&root.join("project"), "hidden.png", IMAGE_LIMIT).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pasted_images_are_private_allowlisted_and_only_owned_bytes_are_cleaned() {
        let root = std::env::temp_dir().join(format!("typo-paste-{}", crate::freepi::new_uuid()));
        fs::create_dir(&root).unwrap();
        let (path, id) = write_paste_for_test(&root, ICON).unwrap();
        let (_, bytes, mime) = open_image(&root, &path.to_string_lossy(), IMAGE_LIMIT).unwrap();
        assert_eq!(bytes, ICON);
        assert_eq!(mime, "image/png");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(path.parent().unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        clear_paste(id);
        assert!(!path.exists());

        let (changed, changed_id) = write_paste_for_test(&root, ICON).unwrap();
        fs::write(&changed, b"replacement bytes").unwrap();
        clear_paste(changed_id);
        assert_eq!(fs::read(&changed).unwrap(), b"replacement bytes");
        fs::remove_dir_all(root).unwrap();
    }
}
