//! Image clipboard reading and the `app.clipboard.pasteImage` insertion path.
//!
//! This follows Pi's `utils/clipboard-image.ts` fallback order. Platform
//! natives are reached through small helper commands so the crate can keep
//! `unsafe_code = "forbid"`: macOS uses JXA through `osascript`, Windows uses
//! PowerShell, and Linux uses `wl-paste`/`xclip` before an optional native
//! bridge. Errors from the native image helper abort the paste rather than
//! falling through to clipboard text, matching the upstream editor behavior.

use crate::events::EditorChange;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const SUPPORTED_IMAGE_MIME_TYPES: [&str; 4] =
    ["image/png", "image/jpeg", "image/webp", "image/gif"];
const LIST_TIMEOUT: Duration = Duration::from_millis(1000);
const COMMAND_TIMEOUT: Duration = Duration::from_millis(3000);
const TEXT_TIMEOUT: Duration = Duration::from_millis(5000);
const POWERSHELL_TIMEOUT: Duration = Duration::from_millis(5000);
const NATIVE_ERROR: &str = "Native clipboard operation failed";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClipboardImage {
    pub(crate) bytes: Vec<u8>,
    pub(crate) mime_type: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Host {
    Darwin,
    Windows,
    Linux,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClipboardEnv {
    pub(crate) host: Host,
    pub(crate) termux: bool,
    pub(crate) wayland: bool,
    pub(crate) display: bool,
    pub(crate) wsl: bool,
}

impl ClipboardEnv {
    pub(crate) fn detect() -> Self {
        let host = if cfg!(target_os = "macos") {
            Host::Darwin
        } else if cfg!(target_os = "windows") {
            Host::Windows
        } else {
            Host::Linux
        };
        let configured = |name: &str| env::var_os(name).is_some_and(|value| !value.is_empty());
        let wsl = configured("WSL_DISTRO_NAME")
            || configured("WSLENV")
            || (host == Host::Linux
                && fs::read_to_string("/proc/version").is_ok_and(|version| {
                    let release = version.to_ascii_lowercase();
                    release.contains("microsoft") || release.contains("wsl")
                }));
        Self {
            host,
            termux: configured("TERMUX_VERSION"),
            wayland: configured("WAYLAND_DISPLAY")
                || env::var("XDG_SESSION_TYPE").is_ok_and(|value| value == "wayland"),
            display: configured("DISPLAY"),
            wsl,
        }
    }
}

pub(crate) trait ClipboardBackend {
    fn native_available(&mut self) -> bool;
    fn native_image(&mut self) -> Result<Option<Vec<u8>>, String>;
    fn native_file_paths(&mut self) -> Result<Option<Vec<String>>, String>;
    fn native_text(&mut self) -> Option<String>;
    fn command(&mut self, program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>>;
}

struct SystemBackend;

impl ClipboardBackend for SystemBackend {
    fn native_available(&mut self) -> bool {
        #[cfg(target_os = "linux")]
        {
            return crate::clipboard_native_linux::available();
        }
        #[cfg(not(target_os = "linux"))]
        {
            cfg!(any(target_os = "macos", target_os = "windows"))
        }
    }

    fn native_image(&mut self) -> Result<Option<Vec<u8>>, String> {
        if cfg!(target_os = "macos") {
            return read_macos_image();
        }
        if cfg!(target_os = "windows") {
            return read_windows_image();
        }
        #[cfg(target_os = "linux")]
        {
            return crate::clipboard_native_linux::read_image();
        }
        #[cfg(not(target_os = "linux"))]
        Ok(None)
    }

    fn native_file_paths(&mut self) -> Result<Option<Vec<String>>, String> {
        if cfg!(target_os = "macos") {
            return read_macos_file_paths();
        }
        Ok(None)
    }

    fn native_text(&mut self) -> Option<String> {
        let bytes = if cfg!(target_os = "macos") {
            let script = r#"ObjC.import('AppKit');
const text = $.NSPasteboard.generalPasteboard.stringForType($.NSPasteboardTypeString);
JSON.stringify(ObjC.unwrap(text) ?? null)"#;
            return serde_json::from_slice(&macos_script_output(script)?).ok()?;
        } else if cfg!(target_os = "windows") {
            crate::clipboard_command::run(
                "powershell.exe",
                &[
                    "-NoProfile",
                    "-Command",
                    "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; [Console]::Write((Get-Clipboard -Raw))",
                ],
                TEXT_TIMEOUT,
            )?
        } else if cfg!(target_os = "linux") {
            #[cfg(target_os = "linux")]
            {
                return crate::clipboard_native_linux::read_text().ok().flatten();
            }
            #[cfg(not(target_os = "linux"))]
            {
                return None;
            }
        } else {
            return None;
        };
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn command(&mut self, program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
        crate::clipboard_command::run(program, args, timeout)
    }
}

fn macos_script_output(script: &str) -> Option<Vec<u8>> {
    crate::clipboard_command::run(
        "osascript",
        &["-l", "JavaScript", "-e", script],
        COMMAND_TIMEOUT,
    )
}

fn read_macos_image() -> Result<Option<Vec<u8>>, String> {
    let temp = env::temp_dir().join(format!(
        "pi-clipboard-native-{}.png",
        random_hex(12).map_err(|_| NATIVE_ERROR.to_owned())?
    ));
    let path = serde_json::Value::String(temp.to_string_lossy().into_owned());
    let script = format!(
        r#"ObjC.import('AppKit');
function run() {{
  const pb = $.NSPasteboard.generalPasteboard;
  let data = pb.dataForType('public.png');
  if (data.isNil()) {{
    const tiff = pb.dataForType('public.tiff');
    if (!tiff.isNil()) {{
      const rep = $.NSBitmapImageRep.imageRepWithData(tiff);
      if (!rep.isNil()) data = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({{}}));
      if (data.isNil()) return 'invalid';
    }}
  }}
  if (data.isNil()) return 'empty';
  if (!data.writeToFileAtomically({path}, true)) throw Error('Cannot write clipboard image');
  return 'ok';
}}"#
    );
    let result = macos_script_output(&script);
    let result = result
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| NATIVE_ERROR.to_owned())?;
    if result.trim() == "invalid" {
        return Err("Clipboard does not contain an image".into());
    }
    if result.trim() != "ok" {
        let _ = fs::remove_file(&temp);
        return Ok(None);
    }
    let bytes = fs::read(&temp).map_err(|_| NATIVE_ERROR.to_owned())?;
    let _ = fs::remove_file(&temp);
    Ok((!bytes.is_empty()).then_some(bytes))
}

fn read_macos_file_paths() -> Result<Option<Vec<String>>, String> {
    let script = r#"ObjC.import('AppKit');
function run() {
  const pb = $.NSPasteboard.generalPasteboard;
  const classes = $.NSArray.arrayWithObject($.NSURL.class);
  const options = $.NSDictionary.dictionaryWithObjectForKey($.NSNumber.numberWithBool(true), $.NSPasteboardURLReadingFileURLsOnlyKey);
  const urls = pb.readObjectsForClassesOptions(classes, options);
  const paths = [];
  for (let i = 0; i < urls.count; i++) paths.push(ObjC.unwrap(urls.objectAtIndex(i).path));
  return JSON.stringify(paths);
}"#;
    let bytes = macos_script_output(script).ok_or_else(|| NATIVE_ERROR.to_owned())?;
    let paths: Vec<String> = serde_json::from_slice(&bytes).map_err(|_| NATIVE_ERROR.to_owned())?;
    Ok((!paths.is_empty()).then_some(paths))
}

fn read_windows_image() -> Result<Option<Vec<u8>>, String> {
    let temp = env::temp_dir().join(format!(
        "pi-clipboard-native-{}.png",
        random_hex(12).map_err(|_| NATIVE_ERROR.to_owned())?
    ));
    let quoted = temp.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; \
         $img = [System.Windows.Forms.Clipboard]::GetImage(); \
         if ($img) {{ $img.Save('{quoted}', [System.Drawing.Imaging.ImageFormat]::Png); Write-Output 'ok' }} \
         else {{ Write-Output 'empty' }}"
    );
    let result = crate::clipboard_command::run(
        "powershell.exe",
        &["-NoProfile", "-Command", &script],
        POWERSHELL_TIMEOUT,
    )
    .and_then(|bytes| String::from_utf8(bytes).ok())
    .ok_or_else(|| NATIVE_ERROR.to_owned())?;
    if result.trim() != "ok" {
        let _ = fs::remove_file(&temp);
        return Ok(None);
    }
    let bytes = fs::read(&temp).map_err(|_| NATIVE_ERROR.to_owned())?;
    let _ = fs::remove_file(&temp);
    Ok((!bytes.is_empty()).then_some(bytes))
}

fn random_hex(length: usize) -> Result<String, ()> {
    let mut bytes = vec![0; length];
    getrandom::getrandom(&mut bytes).map_err(|_| ())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn random_uuid() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|error| error.to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    ))
}

fn base_mime_type(mime_type: &str) -> String {
    mime_type
        .split(';')
        .next()
        .unwrap_or(mime_type)
        .trim()
        .to_ascii_lowercase()
}

pub(crate) fn extension_for_image_mime_type(mime_type: &str) -> Option<&'static str> {
    match base_mime_type(mime_type).as_str() {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

fn select_preferred_image_mime_type(mime_types: &[&str]) -> Option<String> {
    let normalized: Vec<_> = mime_types
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|value| (value, base_mime_type(value)))
        .collect();
    for preferred in SUPPORTED_IMAGE_MIME_TYPES {
        if let Some((raw, _)) = normalized.iter().find(|(_, base)| base == preferred) {
            return Some((*raw).to_owned());
        }
    }
    normalized
        .iter()
        .find(|(_, base)| base.starts_with("image/"))
        .map(|(raw, _)| (*raw).to_owned())
}

fn is_supported_image_mime_type(mime_type: &str) -> bool {
    let base = base_mime_type(mime_type);
    SUPPORTED_IMAGE_MIME_TYPES.contains(&base.as_str())
}

fn convert_to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image_codec::load_from_memory(bytes).ok()?;
    crate::image::encode_png(&image.to_rgba8())
}

fn lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Found {
    Failed,
    Empty,
    Image(ClipboardImage),
}

fn read_wl_paste(backend: &mut impl ClipboardBackend) -> Found {
    let Some(list) = backend.command("wl-paste", &["--list-types"], LIST_TIMEOUT) else {
        return Found::Failed;
    };
    let types = lines(&list);
    let refs: Vec<_> = types.iter().map(String::as_str).collect();
    let Some(selected) = select_preferred_image_mime_type(&refs) else {
        return Found::Empty;
    };
    let Some(data) = backend.command(
        "wl-paste",
        &["--type", &selected, "--no-newline"],
        COMMAND_TIMEOUT,
    ) else {
        return Found::Failed;
    };
    if data.is_empty() {
        return Found::Empty;
    }
    Found::Image(ClipboardImage {
        bytes: data,
        mime_type: base_mime_type(&selected),
    })
}

fn read_xclip(backend: &mut impl ClipboardBackend) -> Found {
    let Some(targets) = backend.command(
        "xclip",
        &["-selection", "clipboard", "-t", "TARGETS", "-o"],
        LIST_TIMEOUT,
    ) else {
        return Found::Failed;
    };
    let types = lines(&targets);
    let refs: Vec<_> = types.iter().map(String::as_str).collect();
    let Some(preferred) = select_preferred_image_mime_type(&refs) else {
        return Found::Empty;
    };
    let Some(data) = backend.command(
        "xclip",
        &["-selection", "clipboard", "-t", &preferred, "-o"],
        COMMAND_TIMEOUT,
    ) else {
        return Found::Failed;
    };
    if data.is_empty() {
        return Found::Empty;
    }
    Found::Image(ClipboardImage {
        bytes: data,
        mime_type: base_mime_type(&preferred),
    })
}

fn read_powershell_image(backend: &mut impl ClipboardBackend) -> Found {
    let temp = env::temp_dir().join(format!(
        "pi-wsl-clip-{}.png",
        match random_uuid() {
            Ok(uuid) => uuid,
            Err(_) => return Found::Empty,
        }
    ));
    let Some(win_path) = backend.command("wslpath", &["-w", &temp.to_string_lossy()], LIST_TIMEOUT)
    else {
        return Found::Empty;
    };
    let win_path = String::from_utf8_lossy(&win_path).trim().to_owned();
    if win_path.is_empty() {
        return Found::Empty;
    }
    let quoted = win_path.replace('\'', "''");
    let script = [
        "Add-Type -AssemblyName System.Windows.Forms",
        "Add-Type -AssemblyName System.Drawing",
        &format!("$path = '{quoted}'"),
        "$img = [System.Windows.Forms.Clipboard]::GetImage()",
        "if ($img) { $img.Save($path, [System.Drawing.Imaging.ImageFormat]::Png); Write-Output 'ok' } else { Write-Output 'empty' }",
    ]
    .join("; ");
    let result = backend.command(
        "powershell.exe",
        &["-NoProfile", "-Command", &script],
        POWERSHELL_TIMEOUT,
    );
    let found = result
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|output| output.trim() == "ok")
        .and_then(|_| fs::read(&temp).ok())
        .filter(|bytes| !bytes.is_empty())
        .map(|bytes| {
            Found::Image(ClipboardImage {
                bytes,
                mime_type: "image/png".to_owned(),
            })
        })
        .unwrap_or(Found::Empty);
    let _ = fs::remove_file(temp);
    found
}

fn read_native_image(backend: &mut impl ClipboardBackend) -> Result<Found, String> {
    if !backend.native_available() {
        return Ok(Found::Empty);
    }
    match backend.native_image()? {
        None => Ok(Found::Empty),
        Some(bytes) if bytes.is_empty() => Ok(Found::Empty),
        Some(bytes) => {
            let mime_type = crate::image::mime(&bytes).unwrap_or("application/octet-stream");
            Ok(Found::Image(ClipboardImage {
                bytes,
                mime_type: mime_type.to_owned(),
            }))
        }
    }
}

pub(crate) fn read_clipboard_image_with(
    backend: &mut impl ClipboardBackend,
    environment: &ClipboardEnv,
) -> Result<Option<ClipboardImage>, String> {
    if environment.termux {
        return Ok(None);
    }
    let mut image = Found::Failed;
    if environment.host == Host::Linux {
        let wsl = environment.wsl;
        if environment.wayland || wsl {
            image = read_wl_paste(backend);
        }
        if image == Found::Failed {
            image = read_xclip(backend);
        }
        if wsl && !matches!(image, Found::Image(_)) {
            let windows = read_powershell_image(backend);
            if matches!(windows, Found::Image(_)) {
                image = windows;
            }
        }
        if image == Found::Failed {
            image = read_native_image(backend)?;
        }
    } else {
        image = read_native_image(backend)?;
    }
    let Found::Image(image) = image else {
        return Ok(None);
    };
    if is_supported_image_mime_type(&image.mime_type) {
        return Ok(Some(image));
    }
    Ok(convert_to_png(&image.bytes).map(|bytes| ClipboardImage {
        bytes,
        mime_type: "image/png".to_owned(),
    }))
}

fn read_native_file_paths(
    backend: &mut impl ClipboardBackend,
) -> Result<Option<Vec<String>>, String> {
    if !backend.native_available() {
        return Ok(None);
    }
    backend.native_file_paths()
}

fn read_clipboard_text_with(
    backend: &mut impl ClipboardBackend,
    environment: &ClipboardEnv,
) -> Option<String> {
    if environment.host == Host::Linux {
        let commands: Vec<(&str, &[&str])> = [
            environment
                .termux
                .then_some(("termux-clipboard-get", &[][..])),
            environment
                .wayland
                .then_some(("wl-paste", &["--no-newline", "--type", "text"][..])),
            environment
                .display
                .then_some(("xclip", &["-selection", "clipboard", "-out"][..])),
            environment
                .display
                .then_some(("xsel", &["--clipboard", "--output"][..])),
        ]
        .into_iter()
        .flatten()
        .collect();
        for (program, args) in commands {
            if let Some(bytes) = backend.command(program, args, TEXT_TIMEOUT) {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                return (!text.is_empty()).then_some(text);
            }
        }
    }
    let text = backend.native_text()?;
    (!text.is_empty()).then_some(text)
}

fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
}

fn quote_if_needed(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-./~:@".contains(character))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn write_clipboard_image(image: &ClipboardImage) -> Result<String, String> {
    use std::io::Write;
    let extension = extension_for_image_mime_type(&image.mime_type).unwrap_or("png");
    let name = format!("pi-clipboard-{}.{}", random_uuid()?, extension);
    let path: PathBuf = env::temp_dir().join(name);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|error| error.to_string())?;
    if let Err(error) = file.write_all(&image.bytes) {
        let _ = fs::remove_file(&path);
        return Err(error.to_string());
    }
    Ok(path.to_string_lossy().into_owned())
}

pub(crate) fn paste_changes_with(
    backend: &mut impl ClipboardBackend,
    environment: &ClipboardEnv,
    before: &str,
    after: &str,
) -> Result<Vec<EditorChange>, String> {
    if let Some(paths) = read_native_file_paths(backend)?.filter(|paths| !paths.is_empty()) {
        if paths.iter().any(|path| path.chars().any(char::is_control)) {
            return Err("Clipboard file path contains control characters".to_owned());
        }
        let bash_mode = format!("{before}{after}").trim_start().starts_with('!');
        let paths = if bash_mode {
            paths
                .iter()
                .map(|path| quote_if_needed(path))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            paths.join("\n")
        };
        let current_before = before.rsplit('\n').next().unwrap_or("");
        let current_after = after.split('\n').next().unwrap_or("");
        let leading = current_before
            .chars()
            .last()
            .is_some_and(|character| !character.is_whitespace())
            .then_some(" ")
            .unwrap_or("");
        let trailing = current_after
            .chars()
            .next()
            .is_some_and(|character| !character.is_whitespace())
            .then_some(" ")
            .unwrap_or("");
        let text = normalize_text(&format!("{leading}{paths}{trailing}"));
        return Ok((!text.is_empty())
            .then_some(EditorChange::Paste(text))
            .into_iter()
            .collect());
    }

    if let Some(image) = read_clipboard_image_with(backend, environment)? {
        let path = write_clipboard_image(&image)?;
        return Ok(vec![EditorChange::Paste(normalize_text(&path))]);
    }

    let Some(text) = read_clipboard_text_with(backend, environment) else {
        return Ok(Vec::new());
    };
    let text = normalize_text(&text);
    Ok((!text.is_empty())
        .then_some(EditorChange::Paste(text))
        .into_iter()
        .collect())
}

pub(crate) fn paste_changes(before: &str, after: &str) -> Result<Vec<EditorChange>, String> {
    let environment = ClipboardEnv::detect();
    paste_changes_session(&mut SystemBackend, &environment, before, after)
}

/// Interactive runtime paste that stores clipboard images in the session
/// [`crate::image_paste::ImagePasteStore`] as atomic `[Image #N]` chips
/// (while falling back to `paste_changes_with` for file paths and text).
fn paste_changes_session(
    backend: &mut impl ClipboardBackend,
    environment: &ClipboardEnv,
    before: &str,
    after: &str,
) -> Result<Vec<EditorChange>, String> {
    if let Some(paths) = read_native_file_paths(backend)?.filter(|paths| !paths.is_empty()) {
        let _ = paths;
        return paste_changes_with(backend, environment, before, after);
    }
    if let Some(image) = read_clipboard_image_with(backend, environment)? {
        if let Ok(record) = crate::image_paste::save_session_image(&image.bytes) {
            let leading = before
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .chars()
                .last()
                .is_some_and(|c| !c.is_whitespace())
                .then_some(" ")
                .unwrap_or("");
            let trailing = after
                .split('\n')
                .next()
                .unwrap_or("")
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace())
                .then_some(" ")
                .unwrap_or("");
            return Ok(vec![EditorChange::Paste(format!(
                "{leading}{}{trailing}",
                record.chip
            ))]);
        }
        let path = write_clipboard_image(&image)?;
        return Ok(vec![EditorChange::Paste(normalize_text(&path))]);
    }
    paste_changes_with(backend, environment, before, after)
}

#[cfg(test)]
mod upstream_tests;
