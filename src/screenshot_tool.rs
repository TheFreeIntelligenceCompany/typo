//! Local screenshot capture for loopback pages and the desktop.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use json::{JsonValue as Value, object};

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CAPTURE_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) fn definition() -> Value {
    object! {
        type: "function",
        function: {
            name: "capture_screenshot",
            description: "Capture a localhost page, desktop screen, or project image and return its saved path.",
            parameters: {
                type: "object",
                properties: {
                    mode: { type: "string", enum: ["url", "screen", "file"] },
                    url: { type: "string", description: "HTTP(S) URL on localhost or a loopback IP." },
                    path: { type: "string", description: "Existing project image path for file mode." },
                    viewport: { type: "string", enum: ["desktop", "mobile"] },
                    name: { type: "string", description: "Optional filename label." }
                },
                required: ["mode"]
            }
        }
    }
}

pub(crate) fn validate_loopback_url(raw: &str) -> Result<String, &'static str> {
    let url = url::Url::parse(raw).map_err(|_| "Invalid URL.")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only HTTP(S) loopback URLs are allowed.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URL credentials are not allowed.");
    }
    let host = url.host().ok_or("A loopback host is required.")?;
    let loopback = match host {
        url::Host::Domain(domain) => domain.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip == std::net::Ipv4Addr::LOCALHOST,
        url::Host::Ipv6(ip) => ip == std::net::Ipv6Addr::LOCALHOST,
    };
    if !loopback {
        return Err("capture_screenshot only captures localhost and loopback IP URLs.");
    }
    Ok(url.to_string())
}

fn random_hex() -> Result<String, crate::Error> {
    let mut bytes = [0_u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(""))
}

struct TempCapture(PathBuf);
impl TempCapture {
    fn new() -> Result<Self, crate::Error> {
        let path = std::env::temp_dir().join(format!(
            "typo-capture-{}-{}",
            std::process::id(),
            random_hex()?
        ));
        fs::create_dir(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self(path))
    }
}
impl Drop for TempCapture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn browser() -> Option<PathBuf> {
    // An explicit installation path also supports headless Chrome for Testing.
    if let Some(path) = std::env::var_os("TYPO_CHROME_PATH").map(PathBuf::from) {
        return (path.is_absolute() && path.is_file()).then_some(path);
    }
    #[cfg(target_os = "macos")]
    let paths = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ];
    #[cfg(target_os = "windows")]
    let paths = [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ];
    #[cfg(target_os = "linux")]
    let paths = [
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/microsoft-edge",
    ];
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let paths: [&str; 0] = [];
    paths.iter().map(PathBuf::from).find(|p| p.is_file())
}

fn run(program: &Path, args: &[String], timeout: Duration) -> Result<(), crate::Error> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.env_clear();
    // Desktop capture tools need display discovery; browser capture receives no
    // inherited credentials or browser profile settings.
    for key in ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    if let Some(home) = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--user-data-dir="))
    {
        command.env("HOME", home);
    }
    #[cfg(windows)]
    if let Some(value) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", value);
    }
    crate::harness::process::configure_isolated_process_group(&mut command);
    let mut child = command.spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("capture process failed".into()),
            Ok(None) if Instant::now() >= deadline => {
                crate::harness::process::terminate_process_group(
                    child.id(),
                    Duration::from_millis(200),
                );
                let _ = child.kill();
                let _ = child.wait();
                return Err("capture process timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                crate::harness::process::terminate_process_group(
                    child.id(),
                    Duration::from_millis(200),
                );
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        }
    }
}

fn validate_capture(path: &Path) -> Result<(Vec<u8>, &'static str), crate::Error> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() || metadata.len() == 0 || metadata.len() > MAX_CAPTURE_BYTES
    {
        return Err("capture output is not a bounded regular file".into());
    }
    let bytes = fs::read(path)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_CAPTURE_BYTES {
        return Err("capture output changed size while being read".into());
    }
    let mime = crate::image::mime(&bytes).ok_or("capture output is not a supported image")?;
    if crate::image_render::decode_rgba(&bytes).is_none() {
        return Err("capture output could not be decoded within image limits".into());
    }
    Ok((bytes, mime))
}

fn result(
    path: String,
    bytes: &[u8],
    mime: &str,
    model: &Value,
    resize: bool,
    summary: String,
) -> Value {
    let vision = model["input"].members().any(|input| input == "image");
    if vision {
        let blocks = crate::image::read_blocks(bytes, mime, model, resize);
        let mut content =
            json::array![object! {type:"text",text:format!("{summary}. Saved to {path}.")}];
        if let json::JsonValue::Array(blocks) = blocks {
            for block in blocks {
                if block["type"] == "image" {
                    let _ = content.push(block);
                }
            }
        }
        object! { content: content, details: { ok: true, path: path.as_str(), summary: summary.as_str() } }
    } else {
        object! { content: [object! {type:"text",text:format!("{summary}. Saved to {path}. Use look_at_image on {path} to inspect it.")}], details: { ok: true, path: path.as_str(), summary: summary.as_str() } }
    }
}

pub(crate) fn execute(
    args: &Value,
    cwd: &Path,
    model: &Value,
    resize: bool,
) -> Result<Value, crate::Error> {
    match args["mode"].as_str().unwrap_or("") {
        "file" => {
            let path = args["path"]
                .as_str()
                .filter(|p| !p.is_empty())
                .ok_or("mode 'file' requires a project image path")?;
            let (_resolved, bytes, mime) =
                crate::media_file::open_image(cwd, path, MAX_CAPTURE_BYTES)?;
            Ok(result(
                path.to_owned(),
                &bytes,
                mime,
                model,
                resize,
                "Loaded project image".into(),
            ))
        }
        "url" | "screen" => {
            let mode = args["mode"].as_str().unwrap_or_default();
            if mode == "screen" && crate::media_file::remote() {
                return Err("Screen capture is disabled over SSH sessions".into());
            }
            let temp = TempCapture::new()?;
            let output = temp.0.join("capture.png");
            let summary;
            if mode == "url" {
                let raw = args["url"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("mode 'url' requires a localhost URL")?;
                let url = validate_loopback_url(raw)?;
                let browser =
                    browser().ok_or("Install Chrome, Chromium or Edge, or set TYPO_CHROME_PATH to the browser executable.")?;
                let (w, h) = if args["viewport"].as_str() == Some("mobile") {
                    (390, 844)
                } else {
                    (1440, 900)
                };
                let profile = temp.0.join("profile");
                fs::create_dir(&profile)?;
                let cli = vec![
                    "--headless=new".into(),
                    "--disable-gpu".into(),
                    "--hide-scrollbars".into(),
                    "--no-first-run".into(),
                    "--disable-background-networking".into(),
                    format!("--user-data-dir={}", profile.display()),
                    format!("--window-size={w},{h}"),
                    format!("--screenshot={}", output.display()),
                    url.clone(),
                ];
                run(&browser, &cli, TIMEOUT)?;
                summary = format!("Captured {url} at {w}x{h}");
            } else {
                let program = desktop_capture_program()?;
                let cli = desktop_capture_args(&output)?;
                run(&program, &cli, TIMEOUT)?;
                summary = "Captured desktop screen".into();
            }
            let (bytes, mime) = validate_capture(&output)?;
            let rel = crate::media_file::save(
                cwd,
                ".freepi/screenshots",
                args["name"].as_str().unwrap_or(mode),
                "png",
                &bytes,
            )?;
            Ok(result(rel, &bytes, mime, model, resize, summary))
        }
        _ => Err("mode must be 'url', 'screen', or 'file'".into()),
    }
}

#[cfg(target_os = "macos")]
fn desktop_capture_program() -> Result<PathBuf, crate::Error> {
    Ok(PathBuf::from("/usr/sbin/screencapture"))
}
#[cfg(target_os = "macos")]
fn desktop_capture_args(path: &Path) -> Result<Vec<String>, crate::Error> {
    Ok(vec!["-x".into(), path.to_string_lossy().into_owned()])
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn desktop_capture_program() -> Result<PathBuf, crate::Error> {
    Err("Screen capture is not supported on this platform".into())
}
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn desktop_capture_args(_path: &Path) -> Result<Vec<String>, crate::Error> {
    Err("Screen capture is not supported on this platform".into())
}
#[cfg(target_os = "linux")]
fn desktop_capture_program() -> Result<PathBuf, crate::Error> {
    ["/usr/bin/grim", "/usr/bin/scrot"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .ok_or_else(|| "No grim or scrot capture utility found".into())
}
#[cfg(target_os = "linux")]
fn desktop_capture_args(path: &Path) -> Result<Vec<String>, crate::Error> {
    Ok(vec![path.to_string_lossy().into_owned()])
}
#[cfg(target_os = "windows")]
fn desktop_capture_program() -> Result<PathBuf, crate::Error> {
    Ok(PathBuf::from(
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
    ))
}
#[cfg(target_os = "windows")]
fn desktop_capture_args(path: &Path) -> Result<Vec<String>, crate::Error> {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD
        .encode(path.as_os_str().to_string_lossy().as_bytes());
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object System.Drawing.Bitmap $b.Width,$b.Height; $g=[System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $p=[System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{encoded}')); $i.Save($p,[System.Drawing.Imaging.ImageFormat]::Png)"
    );
    Ok(vec!["-NoProfile".into(), "-Command".into(), script])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_url_validator_rejects_non_loopback_and_credentials() {
        assert!(validate_loopback_url("http://localhost:3000/").is_ok());
        assert!(validate_loopback_url("http://127.0.0.1:3000/").is_ok());
        assert!(validate_loopback_url("http://[::1]:3000/").is_ok());
        assert!(validate_loopback_url("http://example.com/").is_err());
        assert!(validate_loopback_url("http://127.0.0.2/").is_err());
        assert!(validate_loopback_url("http://anything.localhost/").is_err());
        assert!(validate_loopback_url("http://user:secret@localhost/").is_err());
        assert!(validate_loopback_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn file_mode_loads_real_project_image_and_rejects_parent_escape() {
        let cwd = Path::new(env!("CARGO_MANIFEST_DIR"));
        let model = json::parse(r#"{"input":["image"]}"#).unwrap();
        let args = json::parse(r#"{"mode":"file","path":"site/assets/icon-512.png"}"#).unwrap();
        let loaded = execute(&args, cwd, &model, false).unwrap();
        assert_eq!(loaded["details"]["ok"], true);
        assert_eq!(loaded["details"]["path"], "site/assets/icon-512.png");
        assert!(loaded["content"].members().any(|b| b["type"] == "image"));

        // The same real image, reached from a sibling folder.
        let escape =
            json::parse(r#"{"mode":"file","path":"../site/assets/icon-512.png"}"#).unwrap();
        assert!(execute(&escape, &cwd.join("docs"), &model, false).is_err());
    }

    /// Opt in with an actual loopback site and an empty output directory.
    #[test]
    #[ignore = "requires a running localhost site and installed Chromium"]
    fn installed_browser_captures_a_real_page_at_both_viewports() {
        let cwd = PathBuf::from(std::env::var_os("TYPO_TEST_CAPTURE_DIR").unwrap());
        let url = std::env::var("TYPO_TEST_CAPTURE_URL").unwrap();
        let model = object! {input:["text","image"]};
        for (viewport, size) in [("desktop", (1440, 900)), ("mobile", (390, 844))] {
            let args = object! {mode:"url",url:url.as_str(),viewport:viewport,name:viewport};
            let result = execute(&args, &cwd, &model, false).unwrap();
            assert_eq!(result["details"]["ok"], true);
            let path = result["details"]["path"].as_str().unwrap();
            let bytes = fs::read(cwd.join(path)).unwrap();
            let image = crate::image_render::decode_rgba(&bytes).unwrap();
            assert_eq!(image.dimensions(), size);
            assert!(image.pixels().any(|pixel| pixel != image.get_pixel(0, 0)));
            assert!(result["content"].members().any(|b| b["type"] == "image"));
        }
    }
}
