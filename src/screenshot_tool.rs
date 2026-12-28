//! `capture_screenshot`: local visual verification tool.
//!
//! Captures a loopback dev URL (via installed Chrome/Chromium/Brave/Edge
//! headless), desktop screen (macOS `screencapture` / Linux `grim` or `scrot` /
//! Windows PowerShell), or previews an existing project image (`mode: "file"`)
//! into `<cwd>/.freepi/screenshots/` and renders it inline with
//! [`crate::image_card`]. Never sends anything over the network or accesses
//! non-loopback URLs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use json::{JsonValue as Value, object};

use crate::image_card::{is_ssh_session, validate_local_image};

pub const SCREENSHOT_TOOL_NAME: &str = "capture_screenshot";
const SCREENSHOTS_REL_DIR: &str = ".freepi/screenshots";
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(20);

/// OpenAI function-calling schema for `capture_screenshot`.
pub fn definition() -> Value {
    object! {
        type: "function",
        function: {
            name: SCREENSHOT_TOOL_NAME,
            description: "Capture a local screenshot (a localhost URL, desktop screen, or an existing project image) into .freepi/screenshots/ and show it inline to the user. Returns the saved file path.",
            parameters: {
                type: "object",
                properties: {
                    mode: {
                        type: "string",
                        enum: ["url", "screen", "file"],
                        description: "Capture source: 'url' (localhost only), 'screen' (local OS desktop), or 'file' (existing project image)"
                    },
                    url: {
                        type: "string",
                        description: "Required for mode 'url': http://localhost:... or http://127.0.0.1:..."
                    },
                    path: {
                        type: "string",
                        description: "Required for mode 'file': image path inside the project"
                    },
                    viewport: {
                        type: "string",
                        enum: ["desktop", "mobile"],
                        description: "Viewport for mode 'url' (default desktop 1440x900; mobile 390x844)"
                    },
                    name: {
                        type: "string",
                        description: "Optional filename label (e.g. login-page)"
                    }
                },
                required: ["mode"]
            }
        }
    }
}

/// Strictly allows only loopback HTTP/HTTPS URLs so `capture_screenshot` can
/// never act as an SSRF proxy.
pub fn validate_loopback_url(raw: &str) -> Result<String, &'static str> {
    let parsed = url::Url::parse(raw).map_err(|_| "Invalid URL.")?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http:// or https:// localhost URLs are allowed.");
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URL credentials are not allowed.");
    }
    let host = parsed
        .host_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let is_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1");
    if !is_loopback {
        return Err("capture_screenshot only captures localhost / 127.0.0.1 / ::1 URLs.");
    }
    Ok(parsed.to_string())
}

fn slugify(raw: Option<&str>) -> String {
    let s = raw.unwrap_or("shot").to_ascii_lowercase();
    let mut out = String::new();
    let mut last_dash = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "shot".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn random_hex6() -> String {
    let mut bytes = [0_u8; 3];
    let _ = getrandom::getrandom(&mut bytes);
    format!("{:02x}{:02x}{:02x}", bytes[0], bytes[1], bytes[2])
}

fn find_chrome_binary() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ];
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ];
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let candidates: &[&str] = &[
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

/// Create `<cwd>/.freepi/screenshots` only if neither `.freepi` nor
/// `.freepi/screenshots` is a symlink, and verify `canonicalize` stays inside `cwd`.
fn ensure_safe_screenshots_dir(cwd: &Path) -> Result<PathBuf, &'static str> {
    let freepi_dir = cwd.join(".freepi");
    let out_dir = freepi_dir.join("screenshots");
    for d in [&freepi_dir, &out_dir] {
        match fs::symlink_metadata(d) {
            Ok(meta) if meta.file_type().is_symlink() => return Err("symlink_not_allowed"),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("unreadable"),
        }
    }
    fs::create_dir_all(&out_dir).map_err(|_| "mkdir_failed")?;
    for d in [&freepi_dir, &out_dir] {
        let meta = fs::symlink_metadata(d).map_err(|_| "unreadable")?;
        if meta.file_type().is_symlink() {
            return Err("symlink_not_allowed");
        }
    }
    let real_root = fs::canonicalize(cwd).map_err(|_| "unreadable")?;
    let real_out = fs::canonicalize(&out_dir).map_err(|_| "unreadable")?;
    if real_out != real_root.join(".freepi").join("screenshots") {
        return Err("outside_allowed_roots");
    }
    Ok(real_out)
}

fn run_with_timeout(program: &Path, args: &[String], timeout: Duration) -> Result<(), ()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return if status.success() { Ok(()) } else { Err(()) },
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => return Err(()),
        }
    }
}

fn done(text: String, path: &str) -> Value {
    object! {
        content: [object! { "type": "text", text: text.as_str() }],
        details: { ok: true, path: path }
    }
}

fn fail(text: impl Into<String>) -> Value {
    let t = text.into();
    object! {
        content: [object! { "type": "text", text: t.as_str() }],
        details: { ok: false }
    }
}

/// Execute `capture_screenshot` and return a full tool-result JSON object
/// (`{ content, details }`).
pub fn execute(args: &Value, cwd: &Path) -> Value {
    let mode = args["mode"].as_str().unwrap_or("");
    let name_arg = args["name"].as_str();

    if mode == "file" {
        let Some(path) = args["path"].as_str().filter(|s| !s.is_empty()) else {
            return fail("mode 'file' requires a path inside the project.");
        };
        let extra = crate::image_paste::allowed_roots_with_paste_cache(cwd);
        return match validate_local_image(cwd, path, &extra) {
            Ok(check) => done(
                format!(
                    "Showing project image {path} ({}, {} bytes). Call look_at_image on this path to inspect it.",
                    check.mime.as_str(),
                    check.data.len()
                ),
                path,
            ),
            Err(err) => fail(format!("Could not load image at {path} ({}).", err.as_str())),
        };
    }

    let file_name = format!("{}-{}.png", slugify(name_arg.or(Some(mode))), random_hex6());
    let rel = format!("{SCREENSHOTS_REL_DIR}/{file_name}");

    if mode == "url" {
        let Some(raw_url) = args["url"].as_str().filter(|s| !s.is_empty()) else {
            return fail("mode 'url' requires a localhost URL.");
        };
        let url = match validate_loopback_url(raw_url) {
            Ok(u) => u,
            Err(reason) => return fail(reason),
        };
        let Some(chrome) = find_chrome_binary() else {
            return fail("No local Chrome/Chromium binary found for headless capture. Save a screenshot manually and use mode 'file' or look_at_image.");
        };
        let safe_dir = match ensure_safe_screenshots_dir(cwd) {
            Ok(d) => d,
            Err(reason) => return fail(format!("Refused to write screenshot ({reason}).")),
        };
        let abs_out = safe_dir.join(&file_name);
        let (w, h) = match args["viewport"].as_str() {
            Some("mobile") => (390, 844),
            _ => (1440, 900),
        };
        let cli_args = vec![
            "--headless=new".to_owned(),
            "--disable-gpu".to_owned(),
            "--hide-scrollbars".to_owned(),
            "--no-first-run".to_owned(),
            format!("--window-size={w},{h}"),
            format!("--screenshot={}", abs_out.display()),
            url.clone(),
        ];
        if run_with_timeout(&chrome, &cli_args, CAPTURE_TIMEOUT).is_err() {
            return fail(format!(
                "Failed to capture {url}. Confirm the local server is running and reachable."
            ));
        }
        return match validate_local_image(cwd, &rel, &[]) {
            Ok(_) => done(
                format!("Captured {url} ({w}x{h}) to {rel}. Call look_at_image on {rel} to inspect it."),
                &rel,
            ),
            Err(err) => fail(format!(
                "Headless browser did not produce a valid PNG ({}).",
                err.as_str()
            )),
        };
    }

    if mode == "screen" {
        if is_ssh_session() {
            return fail("Screen capture is disabled over SSH sessions.");
        }
        let safe_dir = match ensure_safe_screenshots_dir(cwd) {
            Ok(d) => d,
            Err(reason) => return fail(format!("Refused to write screenshot ({reason}).")),
        };
        let abs_out = safe_dir.join(&file_name);
        let abs_str = abs_out.to_string_lossy().into_owned();
        let captured = capture_desktop_screen(&abs_str);
        if captured.is_err() {
            return fail("Screen capture failed (check OS screen-recording permissions or installed capture tool).");
        }
        return match validate_local_image(cwd, &rel, &[]) {
            Ok(_) => done(
                format!("Captured screen to {rel}. Call look_at_image on {rel} to inspect it."),
                &rel,
            ),
            Err(err) => fail(format!(
                "Screen capture did not produce a valid PNG ({}).",
                err.as_str()
            )),
        };
    }

    fail("mode must be 'url', 'screen', or 'file'.")
}

fn capture_desktop_screen(abs_out: &str) -> Result<(), ()> {
    #[cfg(target_os = "macos")]
    {
        run_with_timeout(
            Path::new("screencapture"),
            &["-x".to_owned(), abs_out.to_owned()],
            CAPTURE_TIMEOUT,
        )
    }
    #[cfg(target_os = "linux")]
    {
        run_with_timeout(Path::new("grim"), &[abs_out.to_owned()], CAPTURE_TIMEOUT).or_else(|_| {
            run_with_timeout(Path::new("scrot"), &[abs_out.to_owned()], CAPTURE_TIMEOUT)
        })
    }
    #[cfg(target_os = "windows")]
    {
        use base64::Engine as _;
        let out_b64 = base64::engine::general_purpose::STANDARD.encode(abs_out.as_bytes());
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \
             $bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height; \
             $g=[System.Drawing.Graphics]::FromImage($bmp); \
             $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); \
             $p=[System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{out_b64}')); \
             $bmp.Save($p,[System.Drawing.Imaging.ImageFormat]::Png)"
        );
        run_with_timeout(
            Path::new("powershell"),
            &["-NoProfile".to_owned(), "-Command".to_owned(), ps],
            CAPTURE_TIMEOUT,
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = abs_out;
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_validator_blocks_ssrf_and_credentials() {
        assert!(validate_loopback_url("http://localhost:3000/app").is_ok());
        assert!(validate_loopback_url("http://127.0.0.1:8080").is_ok());
        assert!(validate_loopback_url("http://[::1]:5173/").is_ok());
        assert!(validate_loopback_url("https://example.com").is_err());
        assert!(validate_loopback_url("file:///etc/passwd").is_err());
        assert!(validate_loopback_url("http://user:pass@localhost:3000").is_err());
    }

    #[test]
    fn file_mode_validates_project_image() {
        let dir = std::env::temp_dir().join(format!("typo-shot-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let img = image_codec::RgbaImage::from_pixel(8, 8, image_codec::Rgba([10, 20, 30, 255]));
        let png = crate::image::encode_png(&img).unwrap();
        fs::write(dir.join("ui.png"), png).unwrap();

        let ok = execute(&object! { mode: "file", path: "ui.png" }, &dir);
        assert_eq!(ok["details"]["ok"], true);
        assert_eq!(ok["details"]["path"], "ui.png");

        let bad = execute(&object! { mode: "file", path: "../secret.png" }, &dir);
        assert_eq!(bad["details"]["ok"], false);
        let _ = fs::remove_dir_all(&dir);
    }
}
