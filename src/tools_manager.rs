//! Managed `fd`/`rg` binaries for the filesystem search tools.
//!
//! Ported from Pi 1.0.0 `packages/coding-agent/src/utils/tools-manager.ts`.
//! Pi resolves a tool from the agent directory's `bin/` first, then the search
//! path, and otherwise downloads the release asset for the current platform.
//! Downloads are retried twice, install into `bin/`, and never touch the
//! user's global tools.
use crate::Error;
use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const NETWORK_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// Pi's `fetchWithRetry` makes the initial request plus two retries.
const MAX_RETRIES: u32 = 2;
const RETRYABLE_STATUS: [u16; 7] = [408, 425, 429, 500, 502, 503, 504];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Fd,
    Rg,
}

impl Tool {
    /// Tool name as the extension host spells it (`"rg"` or `"fd"`).
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "rg" => Some(Self::Rg),
            "fd" => Some(Self::Fd),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fd => "fd",
            Self::Rg => "ripgrep",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Fd => "fd",
            Self::Rg => "rg",
        }
    }

    /// System command names Pi tries before downloading. `fdfind` is the
    /// Debian/Ubuntu package name.
    fn system_names(self) -> &'static [&'static str] {
        match self {
            Self::Fd => &["fd", "fdfind"],
            Self::Rg => &["rg"],
        }
    }

    fn repo(self) -> &'static str {
        match self {
            Self::Fd => "sharkdp/fd",
            Self::Rg => "BurntSushi/ripgrep",
        }
    }

    fn tag_prefix(self) -> &'static str {
        match self {
            Self::Fd => "v",
            Self::Rg => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ToolStatus {
    pub warning: bool,
    pub message: String,
}

impl ToolStatus {
    fn info(message: impl Into<String>) -> Self {
        Self {
            warning: false,
            message: message.into(),
        }
    }

    fn warning(message: impl Into<String>) -> Self {
        Self {
            warning: true,
            message: message.into(),
        }
    }
}

fn platform_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else {
        env::consts::OS
    }
}

fn architecture_key() -> &'static str {
    // Pi maps any architecture other than arm64 to x86_64.
    if std::env::consts::ARCH == "aarch64" {
        "aarch64"
    } else {
        "x86_64"
    }
}

/// Release asset name for the platform, exactly as Pi builds it.
pub(crate) fn asset_name(
    tool: Tool,
    version: &str,
    platform: &str,
    architecture: &str,
) -> Option<String> {
    let arch = if architecture == "arm64" || architecture == "aarch64" {
        "aarch64"
    } else {
        "x86_64"
    };
    let (target, extension) = match platform {
        "darwin" => ("apple-darwin", "tar.gz"),
        "linux" => ("unknown-linux-musl", "tar.gz"),
        "win32" => ("pc-windows-msvc", "zip"),
        _ => return None,
    };
    Some(match tool {
        Tool::Fd => format!("fd-v{version}-{arch}-{target}.{extension}"),
        Tool::Rg => format!("ripgrep-{version}-{arch}-{target}.{extension}"),
    })
}

fn bin_dir() -> Result<PathBuf, Error> {
    Ok(crate::resources::agent_dir()?.join("bin"))
}

fn binary_file_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn command_exists(path: &Path) -> bool {
    // Pi treats a spawn result without an error as present, regardless of the
    // exit status. Running `--version` also rejects non-executable files.
    Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn find_tool(
    tool: Tool,
    bin_dir: Option<&Path>,
    search_path: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    if let Some(dir) = bin_dir {
        let local = dir.join(binary_file_name(tool.binary()));
        if local.is_file() {
            return Some(local);
        }
    }
    let search_path = search_path?;
    for name in tool.system_names() {
        let file = binary_file_name(name);
        for dir in env::split_paths(search_path) {
            if dir.as_os_str().is_empty() {
                continue;
            }
            let candidate = dir.join(&file);
            if candidate.is_file() && command_exists(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Resolve a tool, downloading and installing it when missing.
///
/// Status messages go to `on_status`; without a callback the operation is
/// silent, matching grep/find's lazy use. Returns `None` when the tool is
/// unavailable (offline, unsupported platform or failed download).
pub(crate) fn ensure(tool: Tool, on_status: impl FnMut(ToolStatus)) -> Option<PathBuf> {
    let search_path = env::var_os("PATH");
    let Ok(dir) = bin_dir() else {
        return find_tool(tool, None, search_path.as_deref());
    };
    ensure_with(
        tool,
        &dir,
        "https://github.com",
        crate::process_env::offline_enabled(),
        search_path.as_deref(),
        on_status,
    )
}

fn ensure_with(
    tool: Tool,
    bin_dir: &Path,
    base_url: &str,
    offline: bool,
    search_path: Option<&std::ffi::OsStr>,
    mut on_status: impl FnMut(ToolStatus),
) -> Option<PathBuf> {
    if let Some(existing) = find_tool(tool, Some(bin_dir), search_path) {
        return Some(existing);
    }
    if offline {
        on_status(ToolStatus::warning(format!(
            "{} not found. Offline mode enabled, skipping download.",
            tool.name()
        )));
        return None;
    }
    #[cfg(target_os = "android")]
    {
        let package = match tool {
            Tool::Fd => "fd",
            Tool::Rg => "ripgrep",
        };
        on_status(ToolStatus::warning(format!(
            "{} not found. Install with: pkg install {package}",
            tool.name()
        )));
        return None;
    }

    on_status(ToolStatus::info(format!(
        "{} not found. Downloading...",
        tool.name()
    )));

    // fd and rg are installed concurrently at interactive startup. Serialize
    // each tool so a repeated call cannot download it twice; distinct tools
    // still proceed in parallel.
    static FD: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    static RG: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    let lock = match tool {
        Tool::Fd => &FD,
        Tool::Rg => &RG,
    };
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    // Another thread may have installed it while this one waited.
    if let Some(existing) = find_tool(tool, Some(bin_dir), search_path) {
        return Some(existing);
    }
    match install(tool, bin_dir, base_url) {
        Ok(installed) => {
            on_status(ToolStatus::info(format!(
                "{} installed to {}",
                tool.name(),
                installed.display()
            )));
            Some(installed)
        }
        Err(error) => {
            on_status(ToolStatus::warning(format!(
                "Failed to download {}: {error}",
                tool.name()
            )));
            None
        }
    }
}

/// Install both managed tools at interactive startup, if they are missing.
pub(crate) fn ensure_interactive() {
    // In the background: a slow or missing network must not hold up the prompt, and
    // progress text would be printed over it. A search that needs a tool still being
    // installed waits for it in `ensure`, and reports a failed download itself.
    for tool in [Tool::Fd, Tool::Rg] {
        std::thread::spawn(move || ensure(tool, &|_| {}));
    }
}

fn version_for(tool: Tool, base_url: &str) -> Result<String, Error> {
    // fd is pinned on darwin/x64, so the reference skips the network there.
    if tool == Tool::Fd && platform_key() == "darwin" && std::env::consts::ARCH == "x86_64" {
        return Ok("10.3.0".to_owned());
    }
    latest_version(tool, base_url)
}

fn install(tool: Tool, bin_dir: &Path, base_url: &str) -> Result<PathBuf, Error> {
    let version = version_for(tool, base_url)?;
    let asset =
        asset_name(tool, &version, platform_key(), architecture_key()).ok_or_else(|| {
            format!(
                "Unsupported platform: {}/{}",
                platform_key(),
                architecture_key()
            )
        })?;
    fs::create_dir_all(bin_dir)?;

    let url = format!(
        "{}/{}/releases/download/{}{}/{}",
        base_url,
        tool.repo(),
        tool.tag_prefix(),
        version,
        asset
    );
    let unique = unique_suffix();
    let suffix = if asset.ends_with(".zip") {
        "zip"
    } else {
        "tar.gz"
    };
    let archive = bin_dir.join(format!(".{}-download-{unique}.{suffix}", tool.binary()));
    let extract_dir = bin_dir.join(format!(".{}-extract-{unique}", tool.binary()));
    let _cleanup = Cleanup {
        archive: Some(archive.clone()),
        directory: Some(extract_dir.clone()),
    };

    download_file(&url, &archive)?;
    if let Some(expected_sha256) = fetch_release_asset_sha256(tool, &version, &asset, base_url)
        .map_err(|error| format!("Could not check the {asset} checksum: {error}"))?
    {
        verify_archive_sha256(&archive, &expected_sha256)?;
    }
    fs::create_dir_all(&extract_dir)?;
    extract_archive(&archive, &extract_dir, &asset)?;

    let binary_name = binary_file_name(tool.binary());
    let extracted = find_binary(&extract_dir, &binary_name).ok_or_else(|| {
        format!(
            "Binary not found in archive: expected {binary_name} under {}",
            extract_dir.display()
        )
    })?;
    let destination = bin_dir.join(&binary_name);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&extracted, fs::Permissions::from_mode(0o755))?;
    }
    if let Err(error) = fs::rename(&extracted, &destination) {
        // Windows may have the winner of a concurrent install open for execution.
        if !cfg!(windows) || !destination.is_file() || !command_exists(&destination) {
            return Err(error.into());
        }
    }
    Ok(destination)
}

struct Cleanup {
    archive: Option<PathBuf>,
    directory: Option<PathBuf>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(archive) = self.archive.take() {
            let _ = fs::remove_file(archive);
        }
        if let Some(directory) = self.directory.take() {
            let _ = fs::remove_dir_all(directory);
        }
    }
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    format!(
        "{}_{nanos}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn find_binary(root: &Path, binary_name: &str) -> Option<PathBuf> {
    // Archives either place the binary at the root or under a versioned
    // directory. The recursive search handles both plus unusual layouts.
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        let entries = fs::read_dir(&directory).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_file() && entry.file_name() == binary_name {
                return Some(path);
            }
            if file_type.is_dir() {
                directories.push(path);
            }
        }
    }
    None
}

fn extract_archive(archive: &Path, directory: &Path, asset: &str) -> Result<(), Error> {
    let root = env::var_os("SystemRoot").or_else(|| env::var_os("WINDIR"));
    let system_tar = root
        .map(|dir| PathBuf::from(dir).join("System32/tar.exe"))
        .filter(|path| cfg!(windows) && path.is_file());
    let tar = system_tar.or_else(|| system_executable("tar", &["/usr/bin/tar", "/bin/tar"]));
    let zipped = asset.ends_with(".zip");
    let tar_error = match tar {
        Some(tar) => {
            let mut command = Command::new(tar);
            command
                .arg(if zipped { "xf" } else { "xzf" })
                .arg(archive)
                .arg("-C")
                .arg(directory);
            match run_extraction(&mut command) {
                Ok(()) => return Ok(()),
                Err(error) => error.to_string(),
            }
        }
        None => "tar: not found".to_owned(),
    };
    if zipped && cfg!(windows) {
        let mut command = Command::new("powershell.exe");
        command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command",
            "$ErrorActionPreference = 'Stop'; Expand-Archive -LiteralPath $env:PI_ARCHIVE -DestinationPath $env:PI_EXTRACT_DIR -Force"])
            .env("PI_ARCHIVE", archive)
            .env("PI_EXTRACT_DIR", directory);
        return run_extraction(&mut command)
            .map_err(|error| format!("Failed to extract {asset}: {tar_error}; {error}").into());
    }
    Err(format!("Failed to extract {asset}: {tar_error}").into())
}

fn run_extraction(command: &mut Command) -> Result<(), Error> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = if !output.stderr.is_empty() {
        String::from_utf8_lossy(&output.stderr).trim().to_owned()
    } else if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    } else {
        format!("exit status {}", output.status)
    };
    Err(format!("{program}: {detail}").into())
}

fn system_executable(name: &str, absolute: &[&str]) -> Option<PathBuf> {
    let file = binary_file_name(name);
    if let Some(search_path) = env::var_os("PATH") {
        for directory in env::split_paths(&search_path) {
            if directory.as_os_str().is_empty() {
                continue;
            }
            let candidate = directory.join(&file);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    absolute
        .iter()
        .map(PathBuf::from)
        .find(|candidate| candidate.is_file())
}

fn curl_executable() -> Option<PathBuf> {
    system_executable("curl", &["/usr/bin/curl", "/bin/curl"]).or_else(|| {
        let root = env::var_os("SystemRoot").or_else(|| env::var_os("WINDIR"))?;
        let candidate = PathBuf::from(root).join("System32/curl.exe");
        candidate.is_file().then_some(candidate)
    })
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn remaining_seconds(deadline: Instant) -> Option<String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return None;
    }
    Some(format!("{:.3}", remaining.as_secs_f64().max(0.05)))
}

fn retryable(status: u16) -> bool {
    RETRYABLE_STATUS.contains(&status)
}

fn curl_base(curl: &Path) -> Command {
    let mut command = crate::process_env::command(curl);
    command.args(["--disable", "--silent", "--show-error", "--globoff"]);
    command
}

fn request_headers(url: &str, deadline: Instant) -> Result<(u16, Option<String>), String> {
    let curl = curl_executable().ok_or_else(|| "curl is not available".to_owned())?;
    let seconds = remaining_seconds(deadline).ok_or_else(|| "request timed out".to_owned())?;
    let mut command = curl_base(&curl);
    command.args([
        "--suppress-connect-headers",
        "--no-buffer",
        "--dump-header",
        "-",
        "--output",
        null_device(),
        "--max-time",
        &seconds,
        "--header",
        "User-Agent: pi-coding-agent",
        "--url",
        url,
    ]);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("curl: {error}"))?;
    let mut status = None;
    let mut location = None;
    let mut complete = false;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let Ok(line) = line else { break };
        if line.starts_with("HTTP/") {
            status = line
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok());
            location = None;
        } else if line.is_empty() && status.is_some_and(|s| s >= 200) {
            // Pi cancels the response body as soon as the redirect headers arrive.
            complete = true;
            break;
        } else if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("location") {
                location = Some(value.trim().to_owned());
            }
        }
    }
    if complete {
        let _ = child.kill();
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl: {error}"))?;
    if let Some(status) = status.filter(|_| complete) {
        return Ok((status, location));
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    Err(if detail.trim().is_empty() {
        "Missing HTTP response headers".to_string()
    } else {
        detail.trim().to_string()
    })
}

fn latest_version(tool: Tool, base_url: &str) -> Result<String, Error> {
    let url = format!("{}/{}/releases/latest", base_url, tool.repo());
    let deadline = Instant::now() + NETWORK_TIMEOUT;
    let mut attempt = 0;
    let (status, location) = loop {
        match request_headers(&url, deadline) {
            Ok((status, _)) if retryable(status) && attempt < MAX_RETRIES => {
                attempt += 1;
                continue;
            }
            Ok(result) => break result,
            Err(_) if attempt < MAX_RETRIES && Instant::now() < deadline => {
                attempt += 1;
                continue;
            }
            Err(error) => {
                return Err(
                    format!("Failed to resolve latest {} release: {error}", tool.repo()).into(),
                );
            }
        }
    };
    let location = if (300..400).contains(&status) {
        location
    } else {
        None
    };
    let Some(location) = location else {
        return Err(format!(
            "Failed to resolve latest {} release: HTTP {status} without redirect",
            tool.repo()
        )
        .into());
    };
    tag_from_location(&location).ok_or_else(|| {
        format!(
            "Failed to resolve latest {} release: unexpected redirect to {location}",
            tool.repo()
        )
        .into()
    })
}

fn tag_from_location(location: &str) -> Option<String> {
    if !location.contains("/releases/tag/") {
        return None;
    }
    let tag = location
        .split(['?', '#'])
        .next()
        .unwrap_or(location)
        .split('/')
        .next_back()?;
    if tag.is_empty() {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(tag)
        .decode_utf8()
        .ok()?;
    Some(decoded.strip_prefix('v').unwrap_or(&decoded).to_owned())
}

fn download_file(url: &str, destination: &Path) -> Result<(), Error> {
    let curl = curl_executable().ok_or("curl is not available")?;
    let deadline = Instant::now() + DOWNLOAD_TIMEOUT;
    let mut attempt = 0;
    loop {
        let seconds = remaining_seconds(deadline).ok_or("Download timed out")?;
        let mut command = curl_base(&curl);
        command.args([
            "--location",
            "--max-time",
            &seconds,
            "--output",
            &destination.to_string_lossy(),
            "--write-out",
            "%{http_code}",
            "--url",
            url,
        ]);
        let outcome = command.output().map_err(|error| format!("curl: {error}"));
        let (error, can_retry) = match outcome {
            Ok(output) if output.status.success() => {
                match String::from_utf8_lossy(&output.stdout)
                    .trim()
                    .parse::<u16>()
                {
                    Ok(status) if (200..300).contains(&status) => return Ok(()),
                    Ok(status) => (
                        format!("Download failed with HTTP {status}: {url}"),
                        retryable(status),
                    ),
                    Err(_) => ("Missing HTTP status".to_owned(), false),
                }
            }
            Ok(output) => {
                let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                let message = if detail.is_empty() {
                    format!("curl exited with {}", output.status)
                } else {
                    detail
                };
                (message, true)
            }
            Err(error) => (error, true),
        };
        if can_retry && attempt < MAX_RETRIES && Instant::now() < deadline {
            attempt += 1;
            continue;
        }
        let _ = fs::remove_file(destination);
        return Err(error.into());
    }
}

fn parse_release_asset_sha256(release_json: &str, asset_name: &str) -> Option<String> {
    let parsed = json::parse(release_json).ok()?;
    for asset in parsed["assets"].members() {
        if asset["name"].as_str() == Some(asset_name) {
            if let Some(digest) = asset["digest"].as_str() {
                if let Some(hex) = digest
                    .strip_prefix("sha256:")
                    .or_else(|| digest.strip_prefix("SHA256:"))
                {
                    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Some(hex.to_ascii_lowercase());
                    }
                }
            }
        }
    }
    None
}

fn fetch_release_asset_sha256(
    tool: Tool,
    version: &str,
    asset: &str,
    base_url: &str,
) -> Result<Option<String>, String> {
    // Mirrors publish no checksum API.
    if base_url.trim_end_matches('/') != "https://github.com" {
        return Ok(None);
    }
    let url = format!(
        "https://api.github.com/repos/{}/releases/tags/{}{}",
        tool.repo(),
        tool.tag_prefix(),
        version
    );
    release_digest(&url, asset)
}

/// The SHA-256 that the release at `url` lists for `asset`. A lookup that fails
/// is an error, so an unverified download is never installed by accident.
fn release_digest(url: &str, asset: &str) -> Result<Option<String>, String> {
    let curl = curl_executable().ok_or_else(|| "curl is not available".to_owned())?;
    let mut command = curl_base(&curl);
    command.args([
        "--fail",
        "--location",
        "--max-time",
        "10",
        "--header",
        "Accept: application/vnd.github+json",
        "--header",
        "User-Agent: typo-harness",
        "--url",
        url,
    ]);
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Could not run curl: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(parse_release_asset_sha256(&String::from_utf8_lossy(&output.stdout), asset))
}

fn verify_archive_sha256(archive: &Path, expected_hex: &str) -> Result<(), Error> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(archive)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = std::io::Read::read(&mut file, &mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != expected_hex.to_ascii_lowercase() {
        return Err(format!(
            "Downloaded archive failed SHA-256 verification (expected {expected_hex}, got {actual})"
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[cfg(unix)]
    use std::{
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    #[test]
    fn asset_names_match_pi_for_every_supported_platform() {
        assert_eq!(
            asset_name(Tool::Fd, "10.4.2", "darwin", "arm64").as_deref(),
            Some("fd-v10.4.2-aarch64-apple-darwin.tar.gz")
        );
        assert_eq!(
            asset_name(Tool::Fd, "10.4.2", "darwin", "x64").as_deref(),
            Some("fd-v10.4.2-x86_64-apple-darwin.tar.gz")
        );
        assert_eq!(
            asset_name(Tool::Fd, "10.4.2", "linux", "arm64").as_deref(),
            Some("fd-v10.4.2-aarch64-unknown-linux-musl.tar.gz")
        );
        assert_eq!(
            asset_name(Tool::Fd, "10.4.2", "win32", "x64").as_deref(),
            Some("fd-v10.4.2-x86_64-pc-windows-msvc.zip")
        );
        assert_eq!(
            asset_name(Tool::Rg, "15.2.0", "darwin", "arm64").as_deref(),
            Some("ripgrep-15.2.0-aarch64-apple-darwin.tar.gz")
        );
        assert_eq!(
            asset_name(Tool::Rg, "15.2.0", "linux", "x64").as_deref(),
            Some("ripgrep-15.2.0-x86_64-unknown-linux-musl.tar.gz")
        );
        assert_eq!(
            asset_name(Tool::Rg, "15.2.0", "win32", "arm64").as_deref(),
            Some("ripgrep-15.2.0-aarch64-pc-windows-msvc.zip")
        );
        assert_eq!(asset_name(Tool::Rg, "15.2.0", "freebsd", "x64"), None);
    }

    #[test]
    fn release_tags_strip_a_v_prefix_and_query() {
        assert_eq!(
            tag_from_location("https://github.com/sharkdp/fd/releases/tag/v10.4.2").as_deref(),
            Some("10.4.2")
        );
        assert_eq!(
            tag_from_location("/BurntSushi/ripgrep/releases/tag/15.2.0?x=1").as_deref(),
            Some("15.2.0")
        );
        assert_eq!(tag_from_location("https://github.com/sharkdp/fd"), None);
    }

    #[test]
    fn only_408_425_429_and_5xx_are_retried() {
        assert!(retryable(503) && retryable(429) && retryable(425) && retryable(408));
        assert!(!retryable(404) && !retryable(400) && !retryable(501));
        assert_eq!(
            null_device(),
            if cfg!(windows) { "NUL" } else { "/dev/null" }
        );
    }

    #[cfg(unix)]
    struct FixtureServer {
        base: String,
        latest_requests: Arc<AtomicUsize>,
        download_requests: Arc<AtomicUsize>,
        failed_downloads: Arc<AtomicUsize>,
    }

    #[cfg(unix)]
    fn archive_for(asset: &str, binary: &str, script: &str) -> Vec<u8> {
        let dir = std::env::temp_dir().join(format!("pi-tools-archive-{}", unique_suffix()));
        let stem = asset.trim_end_matches(".tar.gz");
        let contents = dir.join(stem);
        fs::create_dir_all(&contents).unwrap();
        let file = contents.join(binary);
        fs::write(&file, script).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let archive = dir.join(asset);
        let status = Command::new("tar")
            .args(["czf"])
            .arg(&archive)
            .arg("-C")
            .arg(&dir)
            .arg(stem)
            .status()
            .unwrap();
        assert!(status.success());
        let bytes = fs::read(&archive).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        bytes
    }

    #[cfg(unix)]
    fn start_server(failure_status: u16, fail_first: usize) -> FixtureServer {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let latest_requests = Arc::new(AtomicUsize::new(0));
        let download_requests = Arc::new(AtomicUsize::new(0));
        let failed_downloads = Arc::new(AtomicUsize::new(0));
        let fd_asset = asset_name(
            Tool::Fd,
            if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
                "10.3.0"
            } else {
                "9.9.9"
            },
            platform_key(),
            architecture_key(),
        )
        .unwrap();
        let rg_asset = asset_name(Tool::Rg, "9.9.9", platform_key(), architecture_key()).unwrap();
        let archives = vec![
            (
                rg_asset.clone(),
                archive_for(&rg_asset, "rg", "#!/bin/sh\nexit 0\n"),
            ),
            (
                fd_asset.clone(),
                archive_for(&fd_asset, "fd", "#!/bin/sh\nexit 0\n"),
            ),
        ];
        let server_base = base.clone();
        let state = (
            latest_requests.clone(),
            download_requests.clone(),
            failed_downloads.clone(),
        );
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (latest, downloads, failed) = &state;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                let _ = reader.read_line(&mut request);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0
                        || line == "\r\n"
                        || line == "\n"
                    {
                        break;
                    }
                }
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                let (status, headers, body) = if path.ends_with("/releases/latest") {
                    latest.fetch_add(1, Ordering::SeqCst);
                    (
                        302,
                        format!("Location: {server_base}/sharkdp/fd/releases/tag/v9.9.9\r\n"),
                        Vec::new(),
                    )
                } else if path.contains("/releases/download/") {
                    let number = downloads.fetch_add(1, Ordering::SeqCst);
                    if number < fail_first {
                        failed.fetch_add(1, Ordering::SeqCst);
                        (failure_status, String::new(), Vec::new())
                    } else {
                        let payload = archives
                            .iter()
                            .find(|(needle, _)| path.contains(needle))
                            .map(|(_, bytes)| bytes.clone())
                            .unwrap_or_default();
                        (200, String::new(), payload)
                    }
                } else {
                    (404, String::new(), Vec::new())
                };
                let response = format!(
                    "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        FixtureServer {
            base,
            latest_requests,
            download_requests,
            failed_downloads,
        }
    }

    #[cfg(unix)]
    fn temporary_bin(prefix: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("{prefix}-{}", unique_suffix()));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_ensure_downloads_once_and_installs_the_binary() {
        let server = start_server(503, 0);
        let directory = temporary_bin("pi-tools-concurrent");
        let results = thread::scope(|scope| {
            let first = scope
                .spawn(|| ensure_with(Tool::Fd, &directory, &server.base, false, None, |_| {}));
            let second = scope
                .spawn(|| ensure_with(Tool::Fd, &directory, &server.base, false, None, |_| {}));
            (first.join().unwrap(), second.join().unwrap())
        });
        assert!(results.0.is_some(), "first ensure failed");
        assert!(results.1.is_some(), "second ensure failed");
        assert_eq!(results.0, results.1);
        assert_eq!(server.download_requests.load(Ordering::SeqCst), 1);
        assert_eq!(
            server.latest_requests.load(Ordering::SeqCst),
            usize::from(!cfg!(all(target_os = "macos", target_arch = "x86_64")))
        );
        assert!(directory.join(binary_file_name("fd")).is_file());
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn download_retries_twice_before_succeeding() {
        let server = start_server(503, 2);
        let directory = temporary_bin("pi-tools-retry");
        let mut statuses = Vec::new();
        let installed = ensure_with(Tool::Fd, &directory, &server.base, false, None, |status| {
            statuses.push(status)
        });
        assert!(installed.is_some(), "retry did not install fd");
        assert_eq!(server.download_requests.load(Ordering::SeqCst), 3);
        assert_eq!(server.failed_downloads.load(Ordering::SeqCst), 2);
        assert!(statuses[0].message.ends_with("not found. Downloading..."));
        assert!(statuses[1].message.contains("installed to"));
        assert!(!statuses[1].warning);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn permanent_download_failure_reports_and_leaves_no_binary() {
        let server = start_server(404, usize::MAX);
        let directory = temporary_bin("pi-tools-fail");
        let mut statuses = Vec::new();
        let installed = ensure_with(Tool::Fd, &directory, &server.base, false, None, |status| {
            statuses.push(status)
        });
        assert!(installed.is_none());
        assert!(!directory.join(binary_file_name("fd")).exists());
        assert!(statuses[0].message.ends_with("not found. Downloading..."));
        assert!(statuses[1].warning);
        assert!(
            statuses[1]
                .message
                .starts_with("Failed to download fd: Download failed with HTTP 404:")
        );
        assert_eq!(server.download_requests.load(Ordering::SeqCst), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn offline_mode_warns_without_network() {
        let server = start_server(503, 0);
        let directory = temporary_bin("pi-tools-offline");
        let mut statuses = Vec::new();
        let installed = ensure_with(Tool::Rg, &directory, &server.base, true, None, |status| {
            statuses.push(status)
        });
        assert!(installed.is_none());
        assert_eq!(
            statuses,
            vec![ToolStatus::warning(
                "ripgrep not found. Offline mode enabled, skipping download."
            )]
        );
        assert_eq!(server.latest_requests.load(Ordering::SeqCst), 0);
        assert_eq!(server.download_requests.load(Ordering::SeqCst), 0);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn agent_bin_wins_over_path() {
        let directory = temporary_bin("pi-tools-bin");
        let bin = directory.join("bin");
        let path_dir = directory.join("path");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&path_dir).unwrap();
        let local = bin.join(binary_file_name("rg"));
        fs::write(&local, "#!/bin/sh\nexit 0\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&local, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let search = path_dir.join(binary_file_name("rg"));
        fs::write(&search, "#!/bin/sh\nexit 0\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&search, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Exercises the agent-bin half of find_tool; PATH precedence is
        // covered end to end by tests/tools_manager.rs.
        let search_path = std::ffi::OsString::from(&path_dir);
        assert_eq!(
            find_tool(Tool::Rg, Some(&bin), Some(&search_path)),
            Some(local)
        );
        assert_eq!(find_tool(Tool::Rg, None, Some(&search_path)), Some(search));
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn release_asset_sha256_parsing_and_verification() {
        let dir = temporary_bin("pi-tools-sha256");
        let archive = dir.join("sample.tar.gz");
        fs::write(&archive, b"fixture-archive-bytes").unwrap();
        let expected = {
            use sha2::{Digest, Sha256};
            Sha256::digest(b"fixture-archive-bytes")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        let release_json = format!(
            r#"{{"assets":[{{"name":"other.tar.gz","digest":"sha256:{}"}},{{"name":"sample.tar.gz","digest":"sha256:{expected}"}}]}}"#,
            "0".repeat(64)
        );
        assert_eq!(
            parse_release_asset_sha256(&release_json, "sample.tar.gz").as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(parse_release_asset_sha256(&release_json, "missing.tar.gz"), None);
        assert!(verify_archive_sha256(&archive, &expected).is_ok());
        assert!(verify_archive_sha256(&archive, &"f".repeat(64)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_checksum_lookup_is_an_error_not_a_missing_checksum() {
        let dir = std::env::temp_dir().join(format!("typo-digest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let listing = dir.join("release.json");
        std::fs::write(&listing, r#"{"assets":[{"name":"other.tar.gz"}]}"#).unwrap();
        let url = |path: &std::path::Path| format!("file://{}", path.display());
        assert_eq!(super::release_digest(&url(&listing), "rg.tar.gz"), Ok(None));
        assert!(super::release_digest(&url(&dir.join("absent")), "rg.tar.gz").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
