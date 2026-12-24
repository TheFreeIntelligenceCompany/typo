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
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MARKER_FILE: &str = "managed-install.json";
const GITHUB_RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/download");
const LATEST_RELEASE: &str =
    "https://api.github.com/repos/TheFreeIntelligenceCompany/typo/releases/latest";
const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 512 * 1024 * 1024;
/// The download always lands on this fixed name inside the private staging
/// directory. The archive URL (and any redirect or query it carries) must never
/// choose a local path name.
const STAGED_ARCHIVE: &str = "archive";
const USER_AGENT: &str = concat!("typo/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub(crate) struct ManagedInstall {
    root: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveKind {
    TarGz,
    Tgz,
    Tar,
    Zip,
}

#[derive(Debug)]
struct Artifact {
    archive_url: String,
    kind: ArchiveKind,
    sha256: String,
    binary: PathBuf,
    strip_components: u32,
    size_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReleaseReference {
    version: String,
    tag: Option<String>,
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
        if !fs::symlink_metadata(&staging)?.is_dir() {
            return Err("Managed staging must be a directory within the install root".into());
        }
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

/// Detect a running Rust managed installation. Detection intentionally requires
/// the executable as well as the package directory to live under the same
/// `releases` tree. This prevents an inherited `PI_MANAGED_INSTALL_ROOT` (for
/// example from an upstream Pi process) from redirecting a Cargo installation.
pub(crate) fn detect(executable: &Path) -> Result<Option<ManagedInstall>, Error> {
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
    );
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

/// Release staging left by an interrupted managed update. A live updater
/// owns its staging until it releases the shared directory lock.
pub(crate) fn cleanup_on_startup() {
    if env::var_os("PI_MANAGED_INSTALL_ROOT").is_none() {
        return;
    }
    let Ok(executable) = env::current_exe() else {
        return;
    };
    if let Ok(Some(install)) = detect(&executable)
        && let Ok(_lock) = crate::resources::lock_managed_update(&install.root)
    {
        cleanup_staging(&install.root);
    }
}

pub(super) fn run(install: ManagedInstall, force: bool) -> Result<(), Error> {
    if force {
        return Err(
            "Managed pi installations do not support --force; rerun the installer to repair this installation."
                .into(),
        );
    }
    let name = env!("CARGO_CRATE_NAME");
    let current = env!("CARGO_PKG_VERSION");
    match update_managed(&install)? {
        Some(latest) => println!("Updated {name} from {current} to {latest}"),
        None => println!("{name} is already up to date (v{current})"),
    }
    Ok(())
}

/// Install the latest release into a managed root and make it current. Returns the new
/// version, or `None` when this one is already the latest. Prints nothing.
pub(crate) fn update_managed(install: &ManagedInstall) -> Result<Option<String>, Error> {
    let current = env!("CARGO_PKG_VERSION");
    let release = latest_release()?;
    let latest = release.version;
    if !is_newer(&latest, current)? {
        return Ok(None);
    }

    let lock = crate::resources::lock_managed_update(&install.root)?;
    cleanup_staging(&install.root);

    let releases = install.root.join("releases");
    // `latest` is newer than the running release, so it is not the one in use.
    lock.ensure_owned()?;
    discard_broken_release(&releases, &latest)?;
    if reusable_release(&releases, &latest)?.is_some() {
        lock.ensure_owned()?;
        activate(&install.root, &latest)?;
        return Ok(Some(latest));
    }
    let release_dir = releases.join(&latest);

    let stage = Stage::create(&install.root)?;
    let artifact = fetch_artifact(&latest, release.tag.as_deref())?;
    let archive = stage.directory.join(STAGED_ARCHIVE);
    download_archive(&artifact, &archive)?;
    extract_archive(
        &archive,
        &stage.payload,
        artifact.kind,
        artifact.strip_components,
    )?;
    reject_symlinks(&stage.payload)?;

    let binary = stage.payload.join(&artifact.binary);
    if !binary.is_file() {
        return Err(format!(
            "Managed typo release {latest} does not contain {}.",
            artifact.binary.display()
        )
        .into());
    }
    verify_binary(&binary, &latest)?;

    lock.ensure_owned()?;
    fs::rename(&stage.payload, &release_dir)
        .map_err(|error| format!("Could not activate managed typo release {latest}: {error}"))?;
    lock.ensure_owned()?;
    if let Err(error) = activate(&install.root, &latest) {
        // The new release never became active. Remove it so a retry starts from
        // the previous immutable release instead of adopting a partial update.
        let _ = fs::remove_dir_all(&release_dir);
        return Err(error);
    }
    Ok(Some(latest))
}

/// Replace a plain copy of the executable (not managed, not from a package manager) with the
/// verified release `latest`. The new file is written beside the old one and renamed over it,
/// so running processes keep the old program until they restart or `/reload`.
#[cfg(unix)]
pub(crate) fn update_standalone(executable: &Path, latest: &str) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    let requested = parse_release_reference(latest)?;
    let release = latest_release()?;
    if requested.version != release.version {
        return Err(format!(
            "The latest release changed from {} to {} while updating; retry the update.",
            requested.version, release.version
        )
        .into());
    }
    let latest = release.version;
    let parent = executable
        .parent()
        .ok_or("The typo executable has no directory")?;
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    sweep_standalone_staging(parent, Duration::from_secs(3600));
    let directory = parent.join(format!(".typo-update-{}-{seed}", std::process::id()));
    fs::create_dir(&directory)
        .map_err(|error| format!("Cannot update in {}: {error}", parent.display()))?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(directory.clone());
    let payload = directory.join("payload");
    fs::create_dir(&payload)?;
    let artifact = fetch_artifact(&latest, release.tag.as_deref())?;
    let archive = directory.join(STAGED_ARCHIVE);
    download_archive(&artifact, &archive)?;
    extract_archive(&archive, &payload, artifact.kind, artifact.strip_components)?;
    reject_symlinks(&payload)?;
    let binary = payload.join(&artifact.binary);
    if !binary.is_file() {
        return Err(format!("typo release {latest} does not contain {}.", artifact.binary.display()).into());
    }
    verify_binary(&binary, &latest)?;
    let staged = directory.join("typo");
    fs::copy(&binary, &staged)?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
    fs::rename(&staged, executable)
        .map_err(|error| format!("Could not replace {}: {error}", executable.display()))?;
    Ok(())
}

/// Decide whether `<releases>/<version>` may be reused. Only a real directory
/// holding a non-symlinked executable qualifies: adopting a symlink here would
/// activate a payload that was never downloaded and verified by this updater.
fn reusable_release(releases: &Path, version: &str) -> Result<Option<PathBuf>, Error> {
    let release_dir = releases.join(version);
    match fs::symlink_metadata(&release_dir) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(format!(
                    "Refusing to reuse managed release {version}: {} is a symlink",
                    release_dir.display()
                )
                .into());
            }
            if !metadata.is_dir() {
                return Err(format!(
                    "Refusing to reuse managed release {version}: {} is not a directory",
                    release_dir.display()
                )
                .into());
            }
            verify_release(&release_dir, version)?;
            Ok(Some(release_dir))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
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

pub(crate) fn latest_version() -> Result<String, Error> {
    latest_release().map(|release| release.version)
}

fn latest_release() -> Result<ReleaseReference, Error> {
    let url = env::var("PI_LATEST_VERSION_URL")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| LATEST_RELEASE.to_owned());
    latest_release_from(&url)
}

/// The host of `url` alone, so a message never repeats a path, query or userinfo it may carry.
fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "the update server".to_owned())
}

fn latest_release_from(url: &str) -> Result<ReleaseReference, Error> {
    let mut last_error = None;
    for attempt in 0..3 {
        match fetch_limited(url, MAX_MANIFEST_BYTES, "application/json") {
            Ok(body) => return parse_latest(&body, &host_of(url)),
            Err(error) => {
                last_error = Some(error);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    Err(format!(
        "Could not reach the update server ({}): {}",
        host_of(url),
        last_error.unwrap_or_else(|| "unknown error".into())
    )
    .into())
}

/// The version in a latest-release answer. A body without one usually comes from something in
/// the way (a proxy, a captive portal, a rate limit), so the message says what answered instead.
fn parse_latest(body: &[u8], host: &str) -> Result<ReleaseReference, Error> {
    let unusable = |detail: &str| format!("The update server ({host}) did not send a release version{detail}. It may be blocked or offline.");
    let payload = std::str::from_utf8(body)
        .ok()
        .and_then(|body| json::parse(body).ok())
        .ok_or_else(|| unusable(""))?;
    let Some(reference) = payload["tag_name"]
        .as_str()
        .or_else(|| payload["version"].as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        let detail = payload["message"].as_str().map(|m| format!(" (it said: {})", m.chars().take(200).collect::<String>())).unwrap_or_default();
        return Err(unusable(&detail).into());
    };
    parse_release_reference(reference)
        .map_err(|error| format!("Invalid managed release version {reference:?}: {error}").into())
}

fn parse_release_reference(reference: &str) -> Result<ReleaseReference, Error> {
    let reference = reference.trim();
    let (version, tag) = if let Some(version) = reference.strip_prefix("freepi-v") {
        (version, Some(reference.to_owned()))
    } else if let Some(version) = reference.strip_prefix('v') {
        (version, Some(reference.to_owned()))
    } else {
        (reference, None)
    };
    Version::parse(version)
        .map_err(|error| format!("Invalid managed release version {reference:?}: {error}"))?;
    Ok(ReleaseReference {
        version: version.to_owned(),
        tag,
    })
}

pub(crate) fn is_newer(latest: &str, current: &str) -> Result<bool, Error> {
    let latest = Version::parse(latest)
        .map_err(|error| format!("Invalid managed release version {latest:?}: {error}"))?;
    let current = Version::parse(current)?;
    Ok(latest > current)
}

/// An exact release tag is honored. A bare version prefers legacy `v<version>`
/// because same-version builds may differ, then tries `freepi-v<version>` if absent.
/// A custom installer base retains its established `<base>/<version>` layout.
fn release_bases(
    version: &str,
    api_base: Option<&str>,
    release_tag: Option<&str>,
) -> Result<Vec<String>, Error> {
    Version::parse(version)
        .map_err(|error| format!("Invalid managed release version {version:?}: {error}"))?;
    let segments = if api_base.is_some() {
        vec![version.to_owned()]
    } else if let Some(tag) = release_tag {
        let parsed = parse_release_reference(tag)?;
        if parsed.version != version || parsed.tag.as_deref() != Some(tag) {
            return Err("Managed release tag does not match its semantic version".into());
        }
        vec![tag.to_owned()]
    } else {
        vec![format!("v{version}"), format!("freepi-v{version}")]
    };
    let release_url = url::Url::parse(api_base.unwrap_or(GITHUB_RELEASES))
        .map_err(|error| format!("Invalid managed installer API base: {error}"))?;
    let mut bases = Vec::with_capacity(segments.len());
    for segment in segments {
        let mut base = release_url.clone();
        base.path_segments_mut()
            .map_err(|_| "Invalid managed installer API base")?
            .pop_if_empty()
            .push(&segment);
        bases.push(base.as_str().trim_end_matches('/').to_string());
    }
    Ok(bases)
}

fn fetch_artifact(version: &str, release_tag: Option<&str>) -> Result<Artifact, Error> {
    let api_base = env::var("PI_INSTALLER_API_BASE")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty());
    let target = env!("PI_PORT_TARGET");
    let release_bases = release_bases(version, api_base.as_deref(), release_tag)?;
    let mut errors = Vec::new();
    for release_base in release_bases {
        let urls = [
            format!("{release_base}/manifest.json"),
            format!("{release_base}/typo-{version}-{target}.manifest.json"),
        ];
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
    }
    Err(format!(
        "No Rust-managed typo release manifest is available for {version} ({target}): {}",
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
        && kind != "typo-managed-release"
    {
        return Err(format!("Unsupported managed release manifest kind {kind:?}").into());
    }
    if aggregate {
        if let Some(product) = manifest["product"].as_str()
            && product != "typo"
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
        return parse_artifact(artifact, version, target, release_base);
    }

    if let Some(found) = manifest["target"].as_str()
        && found != target
    {
        return Err(
            format!("Managed release manifest is for target {found}, expected {target}").into(),
        );
    }
    parse_artifact(manifest, version, target, release_base)
}

fn parse_artifact(
    artifact: &JsonValue,
    version: &str,
    target: &str,
    release_base: &str,
) -> Result<Artifact, Error> {
    if let Some(found) = artifact["version"].as_str()
        && found != version
    {
        return Err(
            format!("Managed release artifact is for version {found}, expected {version}").into(),
        );
    }
    if let Some(found) = artifact["target"].as_str()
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

    let default_binary = expected_binary(target);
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

    let kind = archive_kind(archive)
        .ok_or("Managed release archive must be .tar.gz, .tgz, .tar, or .zip in the manifest")?;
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
        kind,
        sha256: sha256.to_ascii_lowercase(),
        binary: binary_path,
        strip_components,
        size_bytes,
    })
}

/// The extraction format follows the manifest's archive name, never the local
/// staging file and never a redirect target. Absolute archive URLs are reduced
/// to their final path segment, which must still end in a supported suffix.
fn archive_kind(archive: &str) -> Option<ArchiveKind> {
    let name = match url::Url::parse(archive) {
        Ok(url) if matches!(url.scheme(), "http" | "https" | "file") => url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .unwrap_or_default()
            .to_owned(),
        _ => archive.to_owned(),
    };
    let name = name.to_ascii_lowercase();
    // `.tar.gz` must be checked before `.gz`-adjacent suffixes.
    if name.ends_with(".tar.gz") {
        Some(ArchiveKind::TarGz)
    } else if name.ends_with(".tgz") {
        Some(ArchiveKind::Tgz)
    } else if name.ends_with(".zip") {
        Some(ArchiveKind::Zip)
    } else if name.ends_with(".tar") {
        Some(ArchiveKind::Tar)
    } else {
        None
    }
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

fn expected_binary(target: &str) -> &'static str {
    if target.split('-').any(|component| component == "windows") {
        "bin/typo.exe"
    } else {
        "bin/typo"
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

fn archive_command(url: &str, destination: &Path) -> Command {
    let mut command = fetch_command(MAX_ARCHIVE_BYTES, "application/octet-stream");
    // A release is far larger than a manifest: allow slow links, but give up on
    // a stalled one. curl takes the last value of a repeated option.
    command.args([
        "--max-time",
        "900",
        "--speed-limit",
        "1024",
        "--speed-time",
        "30",
    ]);
    command.arg("--output").arg(destination).arg("--").arg(url);
    command
}

/// Remove what an interrupted standalone update left beside the program. The age
/// limit protects a concurrent update.
#[cfg(unix)]
fn sweep_standalone_staging(parent: &Path, older_than: Duration) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let numbered = name
            .to_str()
            .and_then(|name| name.strip_prefix(".typo-update-"))
            .and_then(|rest| rest.split_once('-'))
            .is_some_and(|(pid, seed)| {
                [pid, seed]
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            });
        let stale = entry.metadata().is_ok_and(|metadata| {
            metadata.is_dir()
                && metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age >= older_than)
        });
        if numbered && stale {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Remove a release that is not current and fails verification, so that the
/// download can replace it.
fn discard_broken_release(releases: &Path, version: &str) -> Result<(), Error> {
    let release_dir = releases.join(version);
    let real_directory = fs::symlink_metadata(&release_dir).is_ok_and(|m| m.is_dir());
    // Symlinks are left for `reusable_release` to refuse.
    if real_directory
        && reject_symlinks(&release_dir).is_ok()
        && verify_release(&release_dir, version).is_err()
    {
        fs::remove_dir_all(&release_dir)?;
    }
    Ok(())
}

fn download_archive(artifact: &Artifact, destination: &Path) -> Result<(), Error> {
    let output = archive_command(&artifact.archive_url, destination).output()?;
    check_fetch(&output)?;
    let mut file = fs::File::open(destination)?;
    let size = file.metadata()?.len();
    if size > MAX_ARCHIVE_BYTES as u64 {
        return Err(format!("Managed release archive exceeds {MAX_ARCHIVE_BYTES} bytes").into());
    }
    if let Some(expected) = artifact.size_bytes
        && size != expected
    {
        return Err(format!(
            "Managed release archive size mismatch for {}: expected {expected}, got {size}",
            artifact.archive_url
        )
        .into());
    }
    let mut digest = Sha256::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        digest.update(&chunk[..count]);
    }
    let actual = format!("{:x}", digest.finalize());
    if actual != artifact.sha256 {
        return Err(format!(
            "Managed release archive checksum mismatch for {}: expected {}, got {actual}",
            artifact.archive_url, artifact.sha256
        )
        .into());
    }
    Ok(())
}

fn extract_archive(
    archive: &Path,
    destination: &Path,
    kind: ArchiveKind,
    strip_components: u32,
) -> Result<(), Error> {
    // The system's own tar, not the first one on PATH, and without options from the environment.
    let tar = ["/usr/bin/tar", "/bin/tar"].into_iter().find(|path| cfg!(unix) && Path::new(path).is_file());
    let mut command = crate::process_env::command(tar.unwrap_or("tar"));
    command.env_remove("TAR_OPTIONS").env_remove("BSDTAR_OPTIONS");
    command.arg("-C").arg(destination);
    if strip_components > 0 {
        command
            .arg("--strip-components")
            .arg(strip_components.to_string());
    }
    match kind {
        ArchiveKind::Zip | ArchiveKind::Tar => {
            command.arg("-xf");
        }
        ArchiveKind::TarGz | ArchiveKind::Tgz => {
            command.arg("-xzf");
        }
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
        } else if !kind.is_file() {
            return Err(format!(
                "Unsupported managed archive entry at {}",
                entry.path().display()
            )
            .into());
        }
    }
    Ok(())
}

fn verify_release(release: &Path, version: &str) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(release)
        .map_err(|error| format!("Could not inspect managed release {version}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "Refusing to reuse managed release {version}: {} is not a real directory",
            release.display()
        )
        .into());
    }
    let binary = release.join(expected_binary(env!("PI_PORT_TARGET")));
    let binary_metadata = match fs::symlink_metadata(&binary) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "Managed typo release {version} is missing {}",
                binary.display()
            )
            .into());
        }
        Err(error) => return Err(error.into()),
    };
    if binary_metadata.file_type().is_symlink() {
        return Err(format!(
            "Refusing to reuse managed release {version}: {} is a symlink",
            binary.display()
        )
        .into());
    }
    if !binary_metadata.is_file() {
        return Err(format!(
            "Managed typo release {version} is missing {}",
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
            format!("Managed typo release {version} failed its executable check: {error}")
        })?;
    let actual = output.trim();
    if actual != version {
        return Err(format!(
            "Managed typo smoke test returned version {actual}; expected {version}."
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
    if let Err(error) = fs::rename(&temporary, &current) {
        let _ = fs::remove_file(&temporary);
        return Err(
            format!("Could not activate managed typo release {version}: {error}").into(),
        );
    }
    Ok(())
}

fn cleanup_staging(root: &Path) {
    let staging = root.join("staging");
    if !fs::symlink_metadata(&staging).is_ok_and(|m| m.is_dir()) {
        return;
    }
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

fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

fn canonical_or_absolute(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| absolute(path.to_path_buf()))
}

fn fetch_limited(url: &str, limit: usize, accept: &str) -> Result<Vec<u8>, String> {
    let output = fetch_command(limit, accept)
        .arg("--")
        .arg(url)
        .output()
        .map_err(|error| format!("Could not run curl: {error}"))?;
    check_fetch(&output)?;
    if output.stdout.len() > limit {
        return Err(format!("Response exceeds the {limit}-byte limit"));
    }
    Ok(output.stdout)
}

fn fetch_command(limit: usize, accept: &str) -> Command {
    let mut command = crate::process_env::command("curl");
    command
        .args([
            "--fail",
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
        .arg(USER_AGENT);
    command
}

fn check_fetch(output: &std::process::Output) -> Result<(), String> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        return Err(if stderr.is_empty() {
            format!("curl exited with {}", output.status)
        } else {
            stderr.to_owned()
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn manifest(value: &str) -> JsonValue {
        json::parse(value).unwrap()
    }

    #[test]
    fn a_download_that_differs_from_the_manifest_is_refused() {
        let root = std::env::temp_dir().join(format!("typo-download-check-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("release.tar.gz");
        fs::write(&source, "abc").unwrap();
        let destination = root.join("download");
        let mut artifact = Artifact {
            archive_url: url::Url::from_file_path(&source).unwrap().to_string(),
            kind: ArchiveKind::Tar,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned(),
            binary: PathBuf::from("bin/typo"),
            strip_components: 1,
            size_bytes: Some(3),
        };
        download_archive(&artifact, &destination).unwrap();

        artifact.size_bytes = Some(4);
        let error = download_archive(&artifact, &destination).unwrap_err();
        assert!(error.to_string().contains("size mismatch"), "{error}");

        artifact.size_bytes = None;
        artifact.sha256 = "0".repeat(64);
        let error = download_archive(&artifact, &destination).unwrap_err();
        assert!(error.to_string().contains("checksum mismatch"), "{error}");
        let _ = fs::remove_dir_all(&root);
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
            safe_relative_path("bin/typo"),
            Some(PathBuf::from("bin/typo"))
        );
        assert!(safe_relative_path("../typo").is_none());
        assert!(safe_relative_path("/bin/typo").is_none());
        assert!(safe_relative_path("").is_none());
    }

    #[test]
    fn parses_the_distribution_manifest_shape() {
        let artifact = parse_manifest(
            &manifest(
                r#"{
                    "name":"typo-0.1.0-aarch64-apple-darwin",
                    "version":"0.1.0",
                    "target":"aarch64-apple-darwin",
                    "binary":"bin/typo",
                    "archive":"typo-0.1.0-aarch64-apple-darwin.tar.gz",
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
            "https://example.test/releases/0.1.0/typo-0.1.0-aarch64-apple-darwin.tar.gz"
        );
        assert_eq!(artifact.binary, PathBuf::from("bin/typo"));
        assert_eq!(artifact.size_bytes, Some(12));
    }

    #[test]
    fn rejects_a_javascript_release_as_a_rust_artifact() {
        let error = parse_manifest(
            &manifest(
                r#"{
                    "version":"0.1.0",
                    "target":"aarch64-apple-darwin",
                    "archive":"typo-0.1.0-aarch64-apple-darwin.tar.gz",
                    "sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "binary":"node_modules/.bin/pi"
                }"#,
            ),
            "0.1.0",
            "aarch64-apple-darwin",
            "https://example.test/releases/0.1.0",
        )
        .unwrap_err();
        assert!(error.to_string().contains("binary must be bin/typo"));
    }

    #[test]
    fn archive_kind_follows_the_manifest_archive_name() {
        assert_eq!(
            archive_kind("typo-1.2.3-aarch64-apple-darwin.tar.gz"),
            Some(ArchiveKind::TarGz)
        );
        assert_eq!(
            archive_kind("typo-1.2.3-aarch64-apple-darwin.tgz"),
            Some(ArchiveKind::Tgz)
        );
        assert_eq!(
            archive_kind("typo-1.2.3-x86_64-pc-windows-msvc.zip"),
            Some(ArchiveKind::Zip)
        );
        assert_eq!(
            archive_kind("typo-1.2.3-x86_64-unknown-linux-gnu.tar"),
            Some(ArchiveKind::Tar)
        );
        assert_eq!(
            archive_kind("https://example.test/objects/real-payload.TGZ"),
            Some(ArchiveKind::Tgz)
        );
        assert_eq!(archive_kind("https://example.test/objects/abc123"), None);
        assert_eq!(archive_kind("typo-1.2.3.payload"), None);
    }

    #[test]
    fn staged_archive_name_is_fixed_and_plain() {
        assert_eq!(STAGED_ARCHIVE, "archive");
        assert_eq!(
            safe_relative_path(STAGED_ARCHIVE),
            Some(PathBuf::from("archive"))
        );
    }

    #[test]
    fn release_urls_select_the_project_and_preserve_custom_layouts() {
        assert_eq!(
            release_bases("1.2.3", None, None).unwrap(),
            [
                "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v1.2.3",
                "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/freepi-v1.2.3",
            ]
        );
        assert_eq!(
            release_bases("1.2.3", Some("https://example.test/artifacts/"), Some("freepi-v1.2.3")).unwrap(),
            ["https://example.test/artifacts/1.2.3"]
        );
        assert_eq!(
            release_bases("1.2.3", None, Some("freepi-v1.2.3")).unwrap(),
            ["https://github.com/TheFreeIntelligenceCompany/typo/releases/download/freepi-v1.2.3"]
        );
        assert_eq!(
            release_bases("1.2.3", None, Some("v1.2.3")).unwrap(),
            ["https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v1.2.3"]
        );
    }

    #[test]
    fn latest_release_tag_supports_legacy_and_freepi_prefixes() {
        assert_eq!(
            parse_latest(br#"{"tag_name":"v1.2.3"}"#, "api.github.com").unwrap(),
            ReleaseReference { version: "1.2.3".into(), tag: Some("v1.2.3".into()) }
        );
        assert_eq!(
            parse_latest(br#"{"tag_name":"freepi-v1.2.3"}"#, "api.github.com").unwrap(),
            ReleaseReference { version: "1.2.3".into(), tag: Some("freepi-v1.2.3".into()) }
        );
        assert_eq!(
            parse_latest(br#"{"version":"freepi-v1.2.3"}"#, "api.github.com").unwrap(),
            ReleaseReference { version: "1.2.3".into(), tag: Some("freepi-v1.2.3".into()) }
        );
        assert_eq!(
            parse_latest(br#"{"tag_name":"v1.2.3","version":"1.2.3"}"#, "api.github.com").unwrap(),
            ReleaseReference { version: "1.2.3".into(), tag: Some("v1.2.3".into()) }
        );
        assert_eq!(
            parse_latest(br#"{"version":"1.2.3"}"#, "api.github.com").unwrap(),
            ReleaseReference { version: "1.2.3".into(), tag: None }
        );
        assert!(parse_latest(br#"{"tag_name":"freepi-vlatest"}"#, "api.github.com").is_err());
    }

    #[test]
    fn an_unreachable_or_unhelpful_update_server_is_named_without_credentials() {
        // Port 1 on loopback refuses the connection: real curl, no network needed.
        let error = latest_release_from("http://user:pw@127.0.0.1:1/latest?token=t").unwrap_err().to_string();
        assert!(error.starts_with("Could not reach the update server (127.0.0.1): curl: ("), "{error}");
        assert!(!error.contains("pw") && !error.contains("token=t"), "{error}");
        let error = parse_latest(br#"{"message":"API rate limit exceeded"}"#, "api.github.com").unwrap_err().to_string();
        assert!(error.contains("api.github.com") && error.contains("API rate limit exceeded") && !error.contains("has no version"), "{error}");
        assert!(parse_latest(b"<html>sign in</html>", "h").unwrap_err().to_string().contains("did not send a release version"));
        assert_eq!(parse_latest(br#"{"tag_name":"v1.2.3"}"#, "h").unwrap().version, "1.2.3");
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
            "typo-managed-lock-{}-{}",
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
        crate::resources::open_lock_dir(&lock)
            .unwrap()
            .set_modified(stale)
            .unwrap();
        let guard = crate::resources::lock_managed_update(&root).unwrap();
        assert!(lock.is_dir());
        drop(guard);
        assert!(!lock.exists());

        fs::create_dir(&lock).unwrap();
        let error = crate::resources::lock_managed_update(&root).err().unwrap();
        assert!(error.to_string().contains("Another managed Pi update"));
        fs::remove_dir_all(&lock).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn release_reuse_refuses_symlinked_releases_and_executables() {
        use std::os::unix::fs::symlink;

        let root = env::temp_dir().join(format!(
            "typo-managed-reuse-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let releases = root.join("releases");
        fs::create_dir_all(&releases).unwrap();

        let payload = root.join("outside");
        fs::create_dir_all(payload.join("bin")).unwrap();
        let binary = payload.join("bin/typo");
        fs::write(&binary, "#!/bin/sh\nprintf '%s\\n' 1.2.4\n").unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();

        symlink(&payload, releases.join("1.2.3")).unwrap();
        let error = reusable_release(&releases, "1.2.3").unwrap_err();
        assert!(error.to_string().contains("is a symlink"), "{error}");

        fs::remove_file(releases.join("1.2.3")).unwrap();
        let release = releases.join("1.2.4");
        fs::create_dir_all(release.join("bin")).unwrap();
        symlink(&binary, release.join("bin/typo")).unwrap();
        let error = reusable_release(&releases, "1.2.4").unwrap_err();
        assert!(error.to_string().contains("is a symlink"), "{error}");

        fs::remove_file(release.join("bin/typo")).unwrap();
        fs::copy(&binary, release.join("bin/typo")).unwrap();
        assert_eq!(
            reusable_release(&releases, "1.2.4").unwrap(),
            Some(release.clone())
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_archive_download_is_not_cut_off_after_thirty_seconds() {
        let command = archive_command("https://example.invalid/a.tar.gz", Path::new("/tmp/a"));
        let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        // curl takes the last value of a repeated option.
        let last = |flag: &str| {
            args.iter()
                .rposition(|a| a == flag)
                .map(|at| args[at + 1].clone())
        };
        assert_eq!(last("--max-time").as_deref(), Some("900"));
        assert!(last("--speed-limit").is_some() && last("--speed-time").is_some());
        assert_eq!(args.last().unwrap(), "https://example.invalid/a.tar.gz");
    }

    #[cfg(unix)]
    #[test]
    fn leftover_update_staging_is_removed() {
        let dir = std::env::temp_dir().join(format!("typo-staging-sweep-{}", std::process::id()));
        for name in [".typo-update-1-2", ".typo-update-notes", "keep"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        sweep_standalone_staging(&dir, Duration::from_secs(3600));
        assert!(dir.join(".typo-update-1-2").exists(), "a running update keeps its files");
        sweep_standalone_staging(&dir, Duration::ZERO);
        assert!(!dir.join(".typo-update-1-2").exists());
        assert!(dir.join(".typo-update-notes").exists() && dir.join("keep").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_release_that_is_not_current_is_downloaded_again() {
        let dir = std::env::temp_dir().join(format!("typo-broken-release-{}", std::process::id()));
        let releases = dir.join("releases");
        fs::create_dir_all(releases.join("9.9.9/bin")).unwrap();
        discard_broken_release(&releases, "9.9.9").unwrap();
        assert!(!releases.join("9.9.9").exists());
        // Symlinks are still refused rather than removed.
        fs::create_dir_all(dir.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), releases.join("9.9.8")).unwrap();
        discard_broken_release(&releases, "9.9.8").unwrap();
        assert!(releases.join("9.9.8").exists() && dir.join("elsewhere").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
