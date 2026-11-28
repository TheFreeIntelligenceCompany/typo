//! Update Rust-owned releases installed by the managed installer.
//!
//! The public Pi installer owns a `releases-v1` layout. This module only
//! claims that layout when both the running executable and its package
//! directory are inside `<root>/releases` and the payload is a Rust release,
//! not a JavaScript `node_modules` tree. A Cargo installation keeps using the
//! Cargo self-update path in `self_update.rs`.

use crate::{Error, connection, package_docs, path_input};
use json::JsonValue;
use node_semver::Version;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MARKER_FILE: &str = "managed-install.json";
const DEFAULT_INSTALLER_API_BASE: &str = "https://pi.dev/api/installer/releases";
const DEFAULT_LATEST_VERSION_URL: &str = "https://pi.dev/api/latest-version";
const LOCK_STALE_AFTER: Duration = Duration::from_secs(10);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(4);
const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 512 * 1024 * 1024;
const USER_AGENT: &str = concat!("pi-port/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub(super) struct ManagedInstall {
    root: PathBuf,
}

#[derive(Debug)]
struct Artifact {
    archive_url: String,
    sha256: String,
    binary: PathBuf,
    strip_components: u32,
    size_bytes: Option<u64>,
}

#[derive(Debug)]
struct Stage {
    directory: PathBuf,
    payload: PathBuf,
}

impl Stage {
    fn create(root: &Path) -> Result<Self, Error> {
        let staging = root.join("staging");
        fs::create_dir_all(&staging)?;
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        for attempt in 0..100u32 {
            let directory = staging.join(format!("update-{}-{seed}-{attempt}", std::process::id()));
            match fs::create_dir(&directory) {
                Ok(()) => {
                    let payload = directory.join("payload");
                    fs::create_dir(&payload)?;
                    return Ok(Self { directory, payload });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err("Could not create a unique managed update staging directory".into())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[derive(Debug)]
struct ManagedLock {
    directory: PathBuf,
    stop: Arc<AtomicBool>,
}

impl ManagedLock {
    fn acquire(root: &Path) -> Result<Self, Error> {
        let directory = root.join("update.lock");
        loop {
            match fs::create_dir(&directory) {
                Ok(()) => break,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    match lock_is_stale(&directory)? {
                        Some(true) => remove_lock_path(&directory)?,
                        Some(false) => {
                            return Err("Another managed Pi update is already running.".into());
                        }
                        None => continue,
                    }
                }
                Err(error) => {
                    return Err(format!(
                        "Could not lock the managed pi-port installation: {error}"
                    )
                    .into());
                }
            }
        }

        let stop = Arc::new(AtomicBool::new(false));
        heartbeat(&directory);
        let thread_stop = Arc::clone(&stop);
        let thread_directory = directory.clone();
        thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                thread::sleep(HEARTBEAT_INTERVAL);
                if thread_stop.load(Ordering::Relaxed) {
                    break;
                }
                heartbeat(&thread_directory);
            }
        });
        Ok(Self { directory, stop })
    }
}

impl Drop for ManagedLock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// Detect a running Rust managed installation. Detection intentionally requires
/// the executable as well as the package directory to live under the same
/// `releases` tree. This prevents an inherited `PI_MANAGED_INSTALL_ROOT` (for
/// example from an upstream Pi process) from redirecting a Cargo installation.
pub(super) fn detect(executable: &Path) -> Result<Option<ManagedInstall>, Error> {
    let Some(root) = env::var_os("PI_MANAGED_INSTALL_ROOT").filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let root = absolute(path_input::normalize(&root.to_string_lossy())?);
    let releases = canonical_or_absolute(&root.join("releases"));
    let executable = canonical_or_absolute(executable);
    if !executable.starts_with(&releases) {
        return Ok(None);
    }

    let package_dir = package_docs::package_dir_from(
        env::var_os("PI_PACKAGE_DIR").map(PathBuf::from),
        &executable,
    )
    .unwrap_or_else(|| {
        executable
            .parent()
            .map_or_else(|| releases.clone(), Path::to_path_buf)
    });
    let package_dir = canonical_or_absolute(&package_dir);
    if !package_dir.starts_with(&releases) {
        return Ok(None);
    }
    // The upstream managed layout describes a JavaScript payload. A Rust
    // installer must never replace that payload (or be replaced by it).
    if executable
        .components()
        .any(|component| component.as_os_str() == "node_modules")
        || package_dir
            .components()
            .any(|component| component.as_os_str() == "node_modules")
    {
        return Ok(None);
    }

    let marker_path = root.join(MARKER_FILE);
    let text = fs::read_to_string(&marker_path).map_err(|error| {
        format!(
            "Invalid managed install marker at {}: {error}",
            marker_path.display()
        )
    })?;
    let marker = json::parse(&text).map_err(|error| {
        format!(
            "Invalid managed install marker at {}: {error}",
            marker_path.display()
        )
    })?;
    validate_marker(&marker).map_err(|reason| {
        format!(
            "Invalid managed install marker at {}: {reason}",
            marker_path.display()
        )
    })?;
    if !root.join("releases").is_dir() {
        return Err(format!(
            "Invalid managed install root at {}: missing releases directory",
            root.display()
        )
        .into());
    }

    Ok(Some(ManagedInstall { root }))
}

pub(super) fn run(install: ManagedInstall, force: bool) -> Result<(), Error> {
    if force {
        return Err(
            "Managed pi installations do not support --force; rerun the installer to repair this installation."
                .into(),
        );
    }

    let name = env!("CARGO_PKG_NAME");
    let current = env!("CARGO_PKG_VERSION");
    let latest = latest_version()?;
    if !is_newer(&latest, current)? {
        println!("{name} is already up to date (v{current})");
        return Ok(());
    }

    let _lock = ManagedLock::acquire(&install.root)?;
    cleanup_staging(&install.root);

    let releases = install.root.join("releases");
    let release_dir = releases.join(&latest);
    if release_dir.exists() {
        verify_release(&release_dir, &latest)?;
        activate(&install.root, &latest)?;
        println!("Updated {name} from {current} to {latest}");
        return Ok(());
    }

    let stage = Stage::create(&install.root)?;
    let artifact = fetch_artifact(&latest)?;
    let archive = stage
        .directory
        .join(archive_filename(&artifact.archive_url));
    download_archive(&artifact, &archive)?;
    extract_archive(&archive, &stage.payload, artifact.strip_components)?;
    reject_symlinks(&stage.payload)?;

    let binary = stage.payload.join(&artifact.binary);
    if !binary.is_file() {
        return Err(format!(
            "Managed pi-port release {latest} does not contain {}.",
            artifact.binary.display()
        )
        .into());
    }
    verify_binary(&binary, &latest)?;

    fs::rename(&stage.payload, &release_dir)
        .map_err(|error| format!("Could not activate managed pi-port release {latest}: {error}"))?;
    if let Err(error) = activate(&install.root, &latest) {
        // The new release never became active. Remove it so a retry starts from
        // the previous immutable release instead of adopting a partial update.
        let _ = fs::remove_dir_all(&release_dir);
        return Err(error);
    }

    println!("Updated {name} from {current} to {latest}");
    Ok(())
}

fn validate_marker(marker: &JsonValue) -> Result<(), String> {
    if marker["kind"].as_str() != Some("pi-managed-install") {
        return Err("expected kind \"pi-managed-install\"".into());
    }
    if marker["schemaVersion"].as_u32() != Some(1) {
        return Err("expected schemaVersion 1".into());
    }
    if marker["layout"].as_str() != Some("releases-v1") {
        return Err("expected layout \"releases-v1\"".into());
    }
    Ok(())
}

fn latest_version() -> Result<String, Error> {
    let url = env::var("PI_LATEST_VERSION_URL")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_LATEST_VERSION_URL.to_owned());
    let mut last_error = None;
    for attempt in 0..3 {
        match fetch_limited(&url, MAX_MANIFEST_BYTES, "application/json") {
            Ok(body) => {
                let body = std::str::from_utf8(&body)
                    .map_err(|_| "The latest pi-port version response is not UTF-8")?;
                let payload = json::parse(body)?;
                let version = payload["version"]
                    .as_str()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or("The latest pi-port version response has no version")?;
                Version::parse(version).map_err(|error| {
                    format!("Invalid managed release version {version:?}: {error}")
                })?;
                return Ok(version.to_owned());
            }
            Err(error) => {
                last_error = Some(error);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    Err(format!(
        "Could not determine the latest pi-port version: {}",
        last_error.unwrap_or_else(|| "unknown error".into())
    )
    .into())
}

fn is_newer(latest: &str, current: &str) -> Result<bool, Error> {
    let latest = Version::parse(latest)
        .map_err(|error| format!("Invalid managed release version {latest:?}: {error}"))?;
    let current = Version::parse(current)?;
    Ok(latest > current)
}

fn fetch_artifact(version: &str) -> Result<Artifact, Error> {
    let api_base = env::var("PI_INSTALLER_API_BASE")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_INSTALLER_API_BASE.to_owned());
    let mut release_url = url::Url::parse(&api_base)
        .map_err(|error| format!("Invalid managed installer API base: {error}"))?;
    release_url
        .path_segments_mut()
        .map_err(|_| "Invalid managed installer API base")?
        .pop_if_empty()
        .push(version);
    let release_base = release_url.as_str().trim_end_matches('/').to_owned();
    let target = env!("PI_PORT_TARGET");
    let urls = [
        format!("{release_base}/manifest.json"),
        format!("{release_base}/pi-port-{version}-{target}.manifest.json"),
    ];

    let mut errors = Vec::new();
    for url in urls {
        match fetch_limited(&url, MAX_MANIFEST_BYTES, "application/json") {
            Ok(body) => {
                let body = std::str::from_utf8(&body)
                    .map_err(|_| format!("Managed release manifest {url} is not UTF-8"))?;
                let manifest = json::parse(body)
                    .map_err(|error| format!("Invalid managed release manifest {url}: {error}"))?;
                return parse_manifest(&manifest, version, target, &release_base);
            }
            Err(error) => errors.push(format!("{url}: {error}")),
        }
    }
    Err(format!(
        "No Rust-managed pi-port release manifest is available for {version} ({target}): {}",
        errors.join("; ")
    )
    .into())
}

fn parse_manifest(
    manifest: &JsonValue,
    version: &str,
    target: &str,
    release_base: &str,
) -> Result<Artifact, Error> {
    if let Some(schema) = manifest["schemaVersion"].as_u32()
        && schema != 1
    {
        return Err(format!("Unsupported managed release manifest schemaVersion {schema}").into());
    }
    let aggregate = manifest["artifacts"].is_object();
    if aggregate
        && let Some(kind) = manifest["kind"].as_str()
        && kind != "pi-port-managed-release"
    {
        return Err(format!("Unsupported managed release manifest kind {kind:?}").into());
    }
    if aggregate {
        if let Some(product) = manifest["product"].as_str()
            && product != "pi-port"
        {
            return Err(format!("Managed release manifest is for product {product:?}").into());
        }
        if let Some(found) = manifest["version"].as_str()
            && found != version
        {
            return Err(format!(
                "Managed release manifest is for version {found}, expected {version}"
            )
            .into());
        }
        let artifact = &manifest["artifacts"][target];
        if !artifact.is_object() {
            return Err(format!(
                "Managed release {version} has no Rust artifact for target {target}"
            )
            .into());
        }
        return parse_artifact(artifact, version, Some(target), release_base);
    }

    if let Some(found) = manifest["target"].as_str()
        && found != target
    {
        return Err(
            format!("Managed release manifest is for target {found}, expected {target}").into(),
        );
    }
    parse_artifact(manifest, version, None, release_base)
}

fn parse_artifact(
    artifact: &JsonValue,
    version: &str,
    target: Option<&str>,
    release_base: &str,
) -> Result<Artifact, Error> {
    if let Some(found) = artifact["version"].as_str()
        && found != version
    {
        return Err(
            format!("Managed release artifact is for version {found}, expected {version}").into(),
        );
    }
    if let Some(target) = target
        && let Some(found) = artifact["target"].as_str()
        && found != target
    {
        return Err(
            format!("Managed release artifact is for target {found}, expected {target}").into(),
        );
    }

    let archive = artifact["archive"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or("Managed release manifest has no archive")?;
    let sha256 = artifact["sha256"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or("Managed release manifest has no sha256")?;
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Managed release manifest has an invalid sha256".into());
    }

    let default_binary = expected_binary();
    let binary = artifact["binary"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default_binary);
    let binary_path = safe_relative_path(binary)
        .ok_or_else(|| format!("Managed release manifest has unsafe binary path {binary:?}"))?;
    if binary_path != Path::new(default_binary) {
        return Err(format!(
            "Managed release binary must be {default_binary}, got {}",
            binary_path.display()
        )
        .into());
    }

    let archive_url = resolve_archive_url(release_base, archive)?;
    let strip_components = artifact["stripComponents"].as_u32().unwrap_or(1);
    if strip_components > 32 {
        return Err("Managed release stripComponents is too large".into());
    }
    let size_bytes = artifact["sizeBytes"]
        .as_u64()
        .or_else(|| artifact["size_bytes"].as_u64());
    Ok(Artifact {
        archive_url,
        sha256: sha256.to_ascii_lowercase(),
        binary: binary_path,
        strip_components,
        size_bytes,
    })
}

fn resolve_archive_url(release_base: &str, archive: &str) -> Result<String, Error> {
    if let Ok(url) = url::Url::parse(archive)
        && matches!(url.scheme(), "http" | "https" | "file")
    {
        return Ok(url.to_string());
    }
    if safe_relative_path(archive).is_none() {
        return Err(format!("Managed release manifest has unsafe archive path {archive:?}").into());
    }
    let base = url::Url::parse(&format!("{release_base}/"))?;
    Ok(base.join(archive)?.to_string())
}

fn expected_binary() -> &'static str {
    if cfg!(windows) {
        "bin/pi-port.exe"
    } else {
        "bin/pi-port"
    }
}

fn safe_relative_path(value: &str) -> Option<PathBuf> {
    let path = Path::new(value);
    if path.as_os_str().is_empty() || path.is_absolute() {
        return None;
    }
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!result.as_os_str().is_empty()).then_some(result)
}

fn download_archive(artifact: &Artifact, destination: &Path) -> Result<(), Error> {
    let body = fetch_limited(
        &artifact.archive_url,
        MAX_ARCHIVE_BYTES,
        "application/octet-stream",
    )?;
    if let Some(expected) = artifact.size_bytes
        && body.len() as u64 != expected
    {
        return Err(format!(
            "Managed release archive size mismatch for {}: expected {expected}, got {}",
            artifact.archive_url,
            body.len()
        )
        .into());
    }
    let digest = Sha256::digest(&body);
    let actual = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual != artifact.sha256 {
        return Err(format!(
            "Managed release archive checksum mismatch for {}: expected {}, got {actual}",
            artifact.archive_url, artifact.sha256
        )
        .into());
    }
    fs::write(destination, body)?;
    Ok(())
}

fn extract_archive(archive: &Path, destination: &Path, strip_components: u32) -> Result<(), Error> {
    let name = archive_name(archive);
    let mut command = crate::process_env::command("tar");
    command.arg("-C").arg(destination);
    if strip_components > 0 {
        command
            .arg("--strip-components")
            .arg(strip_components.to_string());
    }
    match name {
        Some(name) if name.ends_with(".zip") => {
            command.arg("-xf");
        }
        Some(name) if name.ends_with(".tar.gz") || name.ends_with(".tgz") => {
            command.arg("-xzf");
        }
        Some(name) if name.ends_with(".tar") => {
            command.arg("-xf");
        }
        _ => return Err("Managed release archive must be .tar.gz, .tgz, .tar, or .zip".into()),
    }
    let output = command
        .arg(archive)
        .output()
        .map_err(|error| format!("Could not run tar to extract the managed release: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Could not extract managed release archive {}: {}",
            archive.display(),
            stderr.trim()
        )
        .into());
    }
    Ok(())
}

fn archive_name(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

fn archive_filename(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(|mut segments| segments.next_back())
                .map(str::to_owned)
        })
        .filter(|name| safe_relative_path(name).is_some())
        .unwrap_or_else(|| "archive".to_owned())
}

fn reject_symlinks(path: &Path) -> Result<(), Error> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(format!(
                "Managed release archive contains a symlink at {}",
                entry.path().display()
            )
            .into());
        }
        if kind.is_dir() {
            reject_symlinks(&entry.path())?;
        }
    }
    Ok(())
}

fn verify_release(release: &Path, version: &str) -> Result<(), Error> {
    let binary = release.join(expected_binary());
    if !binary.is_file() {
        return Err(format!(
            "Managed pi-port release {version} is missing {}",
            binary.display()
        )
        .into());
    }
    verify_binary(&binary, version)
}

fn verify_binary(binary: &Path, version: &str) -> Result<(), Error> {
    let mut command = Command::new(binary);
    command.arg("--version");
    let output =
        connection::bounded_command(command, Duration::from_secs(15)).map_err(|error| {
            format!("Managed pi-port release {version} failed its executable check: {error}")
        })?;
    let actual = output.trim();
    if actual != version {
        return Err(format!(
            "Managed pi-port smoke test returned version {actual}; expected {version}."
        )
        .into());
    }
    Ok(())
}

fn activate(root: &Path, version: &str) -> Result<(), Error> {
    let current = root.join("current-version");
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let temporary = root.join(format!("current-version.tmp.{}-{seed}", std::process::id()));
    fs::write(&temporary, format!("{version}\n"))?;
    let rename = fs::rename(&temporary, &current);
    #[cfg(windows)]
    let rename = rename.or_else(|_| -> std::io::Result<()> {
        // Windows cannot atomically replace an existing destination with
        // std::fs::rename. Try the same call first, then fall back to removing
        // the old pointer only when the platform requires it.
        if current.exists() {
            fs::remove_file(&current)?;
        }
        fs::rename(&temporary, &current)
    });
    if let Err(error) = rename {
        let _ = fs::remove_file(&temporary);
        return Err(
            format!("Could not activate managed pi-port release {version}: {error}").into(),
        );
    }
    Ok(())
}

fn cleanup_staging(root: &Path) {
    let staging = root.join("staging");
    let Ok(entries) = fs::read_dir(staging) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with("update-"))
        {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn lock_is_stale(path: &Path) -> Result<Option<bool>, Error> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let modified = metadata.modified()?;
    Ok(Some(
        SystemTime::now()
            .duration_since(modified)
            .is_ok_and(|age| age >= LOCK_STALE_AFTER),
    ))
}

fn remove_lock_path(path: &Path) -> Result<(), Error> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn heartbeat(directory: &Path) {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let path = directory.join(format!("heartbeat-{seed}"));
    let _ = fs::write(path, b"");
}

fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

fn canonical_or_absolute(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| absolute(path.to_path_buf()))
}

fn fetch_limited(url: &str, limit: usize, accept: &str) -> Result<Vec<u8>, String> {
    let output = crate::process_env::command("curl")
        .args([
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "5",
            "--max-time",
            "30",
            "--max-filesize",
        ])
        .arg(limit.to_string())
        .arg("--header")
        .arg(format!("Accept: {accept}"))
        .arg("--user-agent")
        .arg(USER_AGENT)
        .arg(url)
        .output()
        .map_err(|error| format!("Could not run curl: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        return Err(if stderr.is_empty() {
            format!("curl exited with {}", output.status)
        } else {
            stderr.to_owned()
        });
    }
    if output.stdout.len() > limit {
        return Err(format!("Response exceeds the {limit}-byte limit"));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(value: &str) -> JsonValue {
        json::parse(value).unwrap()
    }

    #[test]
    fn marker_requires_the_releases_layout() {
        let valid =
            manifest(r#"{"kind":"pi-managed-install","schemaVersion":1,"layout":"releases-v1"}"#);
        assert!(validate_marker(&valid).is_ok());

        let wrong_kind = manifest(r#"{"kind":"other","schemaVersion":1,"layout":"releases-v1"}"#);
        assert!(validate_marker(&wrong_kind).is_err());

        let wrong_schema =
            manifest(r#"{"kind":"pi-managed-install","schemaVersion":2,"layout":"releases-v1"}"#);
        assert!(validate_marker(&wrong_schema).is_err());

        let wrong_layout =
            manifest(r#"{"kind":"pi-managed-install","schemaVersion":1,"layout":"other"}"#);
        assert!(validate_marker(&wrong_layout).is_err());
    }

    #[test]
    fn artifact_paths_cannot_escape_the_release() {
        assert_eq!(
            safe_relative_path("bin/pi-port"),
            Some(PathBuf::from("bin/pi-port"))
        );
        assert!(safe_relative_path("../pi-port").is_none());
        assert!(safe_relative_path("/bin/pi-port").is_none());
        assert!(safe_relative_path("").is_none());
    }

    #[test]
    fn parses_the_distribution_manifest_shape() {
        let artifact = parse_manifest(
            &manifest(
                r#"{
                    "name":"pi-port-0.1.0-aarch64-apple-darwin",
                    "version":"0.1.0",
                    "target":"aarch64-apple-darwin",
                    "binary":"bin/pi-port",
                    "archive":"pi-port-0.1.0-aarch64-apple-darwin.tar.gz",
                    "sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size_bytes":12
                }"#,
            ),
            "0.1.0",
            "aarch64-apple-darwin",
            "https://example.test/releases/0.1.0",
        )
        .unwrap();
        assert_eq!(
            artifact.archive_url,
            "https://example.test/releases/0.1.0/pi-port-0.1.0-aarch64-apple-darwin.tar.gz"
        );
        assert_eq!(artifact.binary, PathBuf::from("bin/pi-port"));
        assert_eq!(artifact.size_bytes, Some(12));
    }

    #[test]
    fn rejects_a_javascript_release_as_a_rust_artifact() {
        let error = parse_manifest(
            &manifest(
                r#"{
                    "version":"0.1.0",
                    "target":"aarch64-apple-darwin",
                    "archive":"pi-port-0.1.0-aarch64-apple-darwin.tar.gz",
                    "sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "binary":"node_modules/.bin/pi"
                }"#,
            ),
            "0.1.0",
            "aarch64-apple-darwin",
            "https://example.test/releases/0.1.0",
        )
        .unwrap_err();
        assert!(error.to_string().contains("binary must be bin/pi-port"));
    }

    #[test]
    fn compares_versions_before_updating() {
        assert!(is_newer("9.9.9", "0.1.0").unwrap());
        assert!(!is_newer("0.1.0", "0.1.0").unwrap());
        assert!(!is_newer("0.0.9", "0.1.0").unwrap());
        assert!(is_newer("not-a-version", "0.1.0").is_err());
    }

    #[test]
    fn stale_locks_are_recoverable_but_live_locks_are_not() {
        let root = env::temp_dir().join(format!(
            "pi-port-managed-lock-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let lock = root.join("update.lock");
        fs::create_dir(&lock).unwrap();
        let stale = SystemTime::now() - Duration::from_secs(20);
        fs::File::open(&lock)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(stale))
            .unwrap();
        let guard = ManagedLock::acquire(&root).unwrap();
        assert!(lock.is_dir());
        drop(guard);
        assert!(!lock.exists());

        fs::create_dir(&lock).unwrap();
        let error = ManagedLock::acquire(&root).unwrap_err();
        assert!(error.to_string().contains("Another managed Pi update"));
        fs::remove_dir_all(&lock).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }
}
