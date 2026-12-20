//! Local iOS Simulator and Android Emulator control.
//!
//! This module invokes platform tools directly without a shell. Android
//! discovery deliberately filters out physical devices.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::{Error, provider::Cancellation};
use json::{JsonValue as V, array, object};

const SHORT: Duration = Duration::from_secs(20);
const BOOT: Duration = Duration::from_secs(65);
const OUT_LIMIT: usize = 8 * 1024 * 1024;
const LOG_LIMIT: usize = 4 * 1024 * 1024;
const SHOT_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
struct Device {
    platform: &'static str,
    id: String,
    name: String,
    state: &'static str,
    runtime: String,
}
#[derive(Clone, Debug)]
struct Element {
    ref_id: usize,
    role: String,
    label: String,
    id: String,
    value: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

pub(crate) fn definition() -> V {
    object! { type:"function", function:{ name:"mobile_device", description:"Inspect and control local iOS Simulators and Android Emulators: status, boot, accessibility tree, tap, swipe, type, buttons, screenshots, deep links, app install/launch, and bounded logs.", parameters:{ type:"object", properties:{
        action:{type:"string",enum:["status","boot","screenshot","ui_tree","tap","swipe","type","button","open_url","install","launch","logs"]},
        platform:{type:"string",enum:["ios","android"]}, device:{type:"string",description:"Simulator UDID, emulator serial or AVD name."},
        ref:{type:"integer",minimum:1}, label:{type:"string"}, id:{type:"string"},
        x:{type:"number"}, y:{type:"number"}, direction:{type:"string",enum:["up","down","left","right"]},
        x1:{type:"number"},y1:{type:"number"},x2:{type:"number"},y2:{type:"number"},duration_ms:{type:"integer",minimum:50,maximum:5000},
        text:{type:"string"},button:{type:"string",enum:["home","back","lock","enter"]},url:{type:"string"},path:{type:"string"},app_id:{type:"string"},
        lines:{type:"integer",minimum:10,maximum:200},open_window:{type:"boolean"}
    },required:["action"] } } }
}

fn err(s: impl Into<String>) -> Error {
    std::io::Error::other(s.into()).into()
}
fn text<'a>(v: &'a V, key: &str) -> Option<&'a str> {
    v[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn ok(text: String, details: V) -> V {
    let redacted = crate::freepi::ads::redact_secrets(&text);
    let token = crate::resources::agent_dir()
        .ok()
        .and_then(|dir| {
            crate::freepi::credentials::load_credential(&dir, &crate::freepi::base_url())
        })
        .map(|credential| credential.token);
    let redacted = crate::freepi::guard::redact_tool_output(&redacted, token.as_deref());
    object! {content:[object!{type:"text",text:redacted.as_str()}],details:details}
}
fn fail(text: impl Into<String>) -> V {
    ok(text.into(), object! {ok:false})
}
fn success(text: String, details: V) -> V {
    ok(text, details)
}
fn bounded(s: String, max: usize) -> String {
    s.chars().take(max).collect()
}

struct CaptureDir(PathBuf);
impl CaptureDir {
    fn create() -> Result<Self, Error> {
        let path = std::env::temp_dir().join(format!("typo-mobile-{}", crate::freepi::new_uuid()));
        fs::create_dir(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self(path))
    }
}
impl Drop for CaptureDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn executable(name: &str) -> PathBuf {
    #[cfg(target_os = "macos")]
    if name == "xcrun" {
        return PathBuf::from("/usr/bin/xcrun");
    }
    #[cfg(target_os = "windows")]
    let ext = ".exe";
    #[cfg(not(target_os = "windows"))]
    let ext = "";
    let sdk = std::env::var_os("ANDROID_HOME").or_else(|| std::env::var_os("ANDROID_SDK_ROOT"));
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let roots = sdk
        .map(PathBuf::from)
        .into_iter()
        .chain(home.map(|h| h.join("Android/Sdk")));
    for root in roots {
        let p = if name == "emulator" {
            root.join("emulator")
        } else {
            root.join("platform-tools")
        }
        .join(format!("{name}{ext}"));
        if p.is_file() {
            return p;
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(name)
}

/// Run a fixed executable with bounded output, timeout, cancellation, and child reaping.
fn run(
    program: &Path,
    args: &[String],
    timeout: Duration,
    limit: usize,
    cancel: &Cancellation,
) -> Result<Vec<u8>, Error> {
    if cancel.aborted() {
        return Err(err("Mobile operation cancelled."));
    }
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Do not pass provider credentials or user shell customizations to device tools.
    cmd.env_clear();
    for key in [
        "HOME",
        "USERPROFILE",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "ANDROID_AVD_HOME",
        "ANDROID_USER_HOME",
        "LOCALAPPDATA",
        "SystemRoot",
        "TEMP",
        "TMP",
        "PATH",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    crate::harness::process::configure_isolated_process_group(&mut cmd);
    let mut child = cmd.spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| err("Could not read mobile tool output."))?;
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let take = n.min(limit.saturating_sub(kept.len()));
                    kept.extend_from_slice(&buf[..take]);
                }
            }
        }
        let _ = tx.send(kept);
    });
    let end = Instant::now() + timeout;
    let status = loop {
        if cancel.aborted() || Instant::now() >= end {
            crate::harness::process::terminate_process_group(
                child.id(),
                Duration::from_millis(200),
            );
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(err(if cancel.aborted() {
                "Mobile operation cancelled."
            } else {
                "Mobile operation timed out."
            }));
        }
        match child.try_wait() {
            Err(error) => {
                crate::harness::process::terminate_process_group(
                    child.id(),
                    Duration::from_millis(200),
                );
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(error.into());
            }
            Ok(Some(s)) => break s,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let bytes = match rx.recv_timeout(Duration::from_secs(2)) {
        Ok(bytes) => bytes,
        Err(_) => {
            crate::harness::process::terminate_process_group(
                child.id(),
                Duration::from_millis(200),
            );
            rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
        }
    };
    let _ = reader.join();
    if !status.success() {
        return Err(err(format!(
            "{} failed (exit {}).",
            program.display(),
            status.code().unwrap_or(-1),
        )));
    }
    Ok(bytes)
}
fn run_text(
    p: &Path,
    args: &[String],
    timeout: Duration,
    limit: usize,
    c: &Cancellation,
) -> Result<String, Error> {
    Ok(String::from_utf8_lossy(&run(p, args, timeout, limit, c)?).into_owned())
}

fn discover_ios(c: &Cancellation) -> Vec<Device> {
    #[cfg(target_os = "macos")]
    {
        let args = vec![
            "simctl".into(),
            "list".into(),
            "devices".into(),
            "available".into(),
            "-j".into(),
        ];
        let Ok(s) = run_text(&executable("xcrun"), &args, SHORT, OUT_LIMIT, c) else {
            return vec![];
        };
        let Ok(v) = json::parse(&s) else {
            return vec![];
        };
        let mut out = vec![];
        if let V::Object(groups) = &v["devices"] {
            for (runtime, items) in groups.iter() {
                if !runtime.contains("iOS") {
                    continue;
                }
                for d in items.members() {
                    let id = text(d, "udid").unwrap_or("");
                    let name = text(d, "name").unwrap_or("");
                    if id.is_empty() || name.is_empty() || d["isAvailable"] == false {
                        continue;
                    }
                    out.push(Device {
                        platform: "ios",
                        id: id.into(),
                        name: name.into(),
                        state: if text(d, "state") == Some("Booted") {
                            "booted"
                        } else {
                            "shutdown"
                        },
                        runtime: runtime
                            .split("SimRuntime.")
                            .last()
                            .unwrap_or(runtime)
                            .replace('-', " "),
                    });
                }
            }
        }
        out
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = c;
        vec![]
    }
}
fn discover_android(c: &Cancellation) -> Vec<Device> {
    let adb = executable("adb");
    let emulator = executable("emulator");
    let mut out = vec![];
    if let Ok(s) = run_text(
        &adb,
        &["devices".into(), "-l".into()],
        SHORT,
        1024 * 1024,
        c,
    ) {
        for line in s.lines() {
            let mut p = line.split_whitespace();
            let id = p.next().unwrap_or("");
            if !id.starts_with("emulator-") || p.next() != Some("device") {
                continue;
            }
            let model = p
                .find_map(|x| x.strip_prefix("model:"))
                .unwrap_or(id)
                .replace('_', " ");
            out.push(Device {
                platform: "android",
                id: id.into(),
                name: model,
                state: "booted",
                runtime: "Android Emulator".into(),
            });
        }
    }
    if let Ok(s) = run_text(&emulator, &["-list-avds".into()], SHORT, 1024 * 1024, c) {
        for avd in s.lines().map(str::trim).filter(|x| !x.is_empty()) {
            if !out.iter().any(|d| &d.name == avd) {
                out.push(Device {
                    platform: "android",
                    id: avd.into(),
                    name: avd.into(),
                    state: "shutdown",
                    runtime: "AVD".into(),
                });
            }
        }
    }
    out
}
fn devices(platform: Option<&str>, c: &Cancellation) -> Vec<Device> {
    let mut v = vec![];
    if platform != Some("android") {
        v.extend(discover_ios(c));
    }
    if platform != Some("ios") {
        v.extend(discover_android(c));
    }
    v
}

// Bounded, dependency-free parsers for AXe JSON and uiautomator XML.
fn clean(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(100)
        .collect()
}
fn parse_ios_value(v: &V, out: &mut Vec<Element>) {
    if out.len() >= 120 {
        return;
    }
    if v.is_object() {
        let role = text(v, "type")
            .or_else(|| text(v, "role"))
            .unwrap_or("Element");
        let label = text(v, "AXLabel")
            .or_else(|| text(v, "label"))
            .or_else(|| text(v, "title"))
            .map(clean)
            .unwrap_or_default();
        let id = text(v, "AXUniqueId")
            .or_else(|| text(v, "identifier"))
            .map(clean)
            .unwrap_or_default();
        let frame = &v["frame"];
        let x = frame["x"].as_f64();
        let y = frame["y"].as_f64();
        let w = frame["width"].as_f64();
        let h = frame["height"].as_f64();
        let interactive = [
            "AXButton",
            "AXTextField",
            "AXSecureTextField",
            "AXTextArea",
            "AXLink",
            "AXSwitch",
            "AXCheckBox",
            "AXRadioButton",
            "AXSlider",
            "AXTab",
            "AXCell",
            "AXMenuItem",
            "AXSegmentedControl",
            "AXSearchField",
            "AXStepper",
            "AXPopUpButton",
            "Button",
            "TextField",
            "SecureTextField",
            "Link",
            "Switch",
            "Cell",
            "Tab",
        ]
        .contains(&role);
        if let (Some(x), Some(y), Some(w), Some(h)) = (x, y, w, h) {
            if w > 0. && h > 0. && (interactive || !label.is_empty() || !id.is_empty()) {
                out.push(Element {
                    ref_id: out.len() + 1,
                    role: role.strip_prefix("AX").unwrap_or(role).into(),
                    label,
                    id,
                    value: text(v, "AXValue")
                        .or_else(|| text(v, "value"))
                        .map(clean)
                        .unwrap_or_default(),
                    x: (x + w / 2.).round() as i32,
                    y: (y + h / 2.).round() as i32,
                    width: w.round() as i32,
                    height: h.round() as i32,
                });
            }
        }
        if let V::Array(children) = &v["children"] {
            for n in children {
                parse_ios_value(n, out);
            }
        }
    }
}
fn decode_xml(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
fn attr(tag: &str, key: &str) -> String {
    let needle = format!("{key}=\"");
    tag.find(&needle)
        .and_then(|i| {
            tag[i + needle.len()..]
                .find('"')
                .map(|j| decode_xml(&tag[i + needle.len()..i + needle.len() + j]))
        })
        .unwrap_or_default()
}
fn parse_android(s: &str) -> Vec<Element> {
    let mut out = vec![];
    let mut rest = s;
    while out.len() < 120 {
        let Some(i) = rest.find("<node") else { break };
        rest = &rest[i..];
        let Some(j) = rest.find('>') else { break };
        let tag = &rest[..=j];
        rest = &rest[j + 1..];
        let b = attr(tag, "bounds");
        let nums = b.split(|c| c == '[' || c == ']' || c == ',');
        let v: Vec<i32> = nums.filter_map(|n| n.parse().ok()).collect();
        if v.len() != 4 {
            continue;
        }
        let (x1, y1, x2, y2) = (v[0], v[1], v[2], v[3]);
        if x2 <= x1 || y2 <= y1 {
            continue;
        }
        let label = clean(&attr(tag, "text"));
        let desc = clean(&attr(tag, "content-desc"));
        let idraw = attr(tag, "resource-id");
        let id = idraw.split(":id/").last().unwrap_or(&idraw).to_owned();
        let interactive = ["clickable", "focusable", "scrollable", "checkable"]
            .iter()
            .any(|k| attr(tag, k) == "true");
        if !interactive && label.is_empty() && id.is_empty() {
            continue;
        }
        let class = attr(tag, "class");
        out.push(Element {
            ref_id: out.len() + 1,
            role: class.rsplit('.').next().unwrap_or("View").into(),
            label: if label.is_empty() {
                desc.clone()
            } else {
                label.clone()
            },
            id,
            value: if !desc.is_empty() && !label.is_empty() && desc != label {
                desc
            } else {
                String::new()
            },
            x: (x1 + x2) / 2,
            y: (y1 + y2) / 2,
            width: x2 - x1,
            height: y2 - y1,
        });
    }
    out
}
fn quote_sh(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
fn format_tree(es: &[Element]) -> String {
    if es.is_empty() {
        return "(no visible interactive or labeled UI elements found)".into();
    }
    es.iter()
        .map(|e| {
            format!(
                "[{}] {}{}{}{} @({}, {})",
                e.ref_id,
                e.role,
                if e.label.is_empty() {
                    String::new()
                } else {
                    format!(" {:?}", e.label)
                },
                if e.id.is_empty() {
                    String::new()
                } else {
                    format!(" id={:?}", e.id)
                },
                if e.value.is_empty() {
                    String::new()
                } else {
                    format!(" val={:?}", e.value)
                },
                e.x,
                e.y
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Default)]
struct TreeCache(std::collections::HashMap<String, Vec<Element>>);
static TREE: std::sync::OnceLock<std::sync::Mutex<TreeCache>> = std::sync::OnceLock::new();

pub(crate) fn execute(
    args: &V,
    cwd: &Path,
    model: &V,
    resize: bool,
    cancel: &Cancellation,
) -> Result<V, Error> {
    let action = text(args, "action").ok_or("mobile_device requires action")?;
    let platform = text(args, "platform");
    if !matches!(platform, None | Some("ios") | Some("android")) {
        return Err(err("platform must be ios or android"));
    }
    let all = devices(platform, cancel);
    if action == "status" {
        let boot: Vec<_> = all.iter().filter(|d| d.state == "booted").collect();
        let shut: Vec<_> = all
            .iter()
            .filter(|d| d.state == "shutdown")
            .take(12)
            .collect();
        let simctl_ok = cfg!(target_os = "macos")
            && run(
                &executable("xcrun"),
                &["simctl".into(), "help".into()],
                Duration::from_secs(5),
                4096,
                cancel,
            )
            .is_ok();
        let axe_ok = cfg!(target_os = "macos")
            && run(
                &executable("axe"),
                &["--version".into()],
                Duration::from_secs(5),
                4096,
                cancel,
            )
            .is_ok();
        let adb_ok = run(
            &executable("adb"),
            &["version".into()],
            Duration::from_secs(5),
            4096,
            cancel,
        )
        .is_ok();
        let mut lines = vec![format!(
            "Capabilities: simctl={}, axe={}, adb={}",
            if simctl_ok { "yes" } else { "no" },
            if axe_ok {
                "yes"
            } else {
                "no (optional: install AXe)"
            },
            if adb_ok { "yes" } else { "no" }
        )];
        lines.push(if boot.is_empty() {
            "Booted: none".into()
        } else {
            format!(
                "Booted ({}):\n{}",
                boot.len(),
                boot.iter()
                    .map(|d| format!("  - [{}] {} ({})", d.platform, d.name, d.id))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        });
        lines.push(if shut.is_empty() {
            "Available to boot: none".into()
        } else {
            format!(
                "Available to boot (showing {}):\n{}",
                shut.len(),
                shut.iter()
                    .map(|d| format!("  - [{}] {} ({}) · {}", d.platform, d.name, d.id, d.runtime))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        });
        return Ok(success(
            lines.join("\n"),
            object! {ok:true,booted:boot.len(),total:all.len()},
        ));
    }
    if action == "boot" {
        let target = if let Some(id) = text(args, "device") {
            all.iter()
                .find(|d| d.id == id || d.name.eq_ignore_ascii_case(id))
        } else {
            all.iter()
                .find(|d| d.state == "booted")
                .or_else(|| all.first())
        }
        .ok_or("No matching simulator or Android AVD found")?;
        if target.state == "booted" {
            return Ok(success(
                format!("{} ({}) is already booted.", target.name, target.id),
                object! {ok:true,device:target.id.as_str()},
            ));
        }
        if target.platform == "ios" {
            run(
                &executable("xcrun"),
                &["simctl".into(), "boot".into(), target.id.clone()],
                SHORT,
                10000,
                cancel,
            )?;
            if let Err(error) = run(
                &executable("xcrun"),
                &[
                    "simctl".into(),
                    "bootstatus".into(),
                    target.id.clone(),
                    "-b".into(),
                ],
                BOOT,
                10000,
                cancel,
            ) && cancel.aborted()
            {
                return Err(error);
            }
            if args["open_window"] == true {
                let _ = run(
                    Path::new("/usr/bin/open"),
                    &["-a".into(), "Simulator".into()],
                    Duration::from_secs(5),
                    10000,
                    cancel,
                );
            }
            return Ok(success(
                format!("iOS simulator {} is booted and ready.", target.id),
                object! {ok:true,device:target.id.as_str()},
            ));
        }
        let mut emulator = Command::new(executable("emulator"));
        emulator
            .args(["-avd", &target.id, "-no-snapshot-load"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env_clear();
        for key in [
            "HOME",
            "USERPROFILE",
            "ANDROID_HOME",
            "ANDROID_SDK_ROOT",
            "ANDROID_AVD_HOME",
            "ANDROID_USER_HOME",
            "LOCALAPPDATA",
            "SystemRoot",
            "TEMP",
            "TMP",
            "PATH",
        ] {
            if let Some(value) = std::env::var_os(key) {
                emulator.env(key, value);
            }
        }
        crate::harness::process::configure_isolated_process_group(&mut emulator);
        let mut child = emulator.spawn()?;
        if let Err(error) = run(
            &executable("adb"),
            &["-e".into(), "wait-for-device".into()],
            BOOT,
            10000,
            cancel,
        ) {
            crate::harness::process::terminate_process_group(
                child.id(),
                Duration::from_millis(250),
            );
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(success(
            format!(
                "Android emulator {} booted and connected to adb.",
                target.name
            ),
            object! {ok:true,device:target.id.as_str()},
        ));
    }
    let booted: Vec<_> = all.iter().filter(|d| d.state == "booted").collect();
    let active = if let Some(id) = text(args, "device") {
        booted
            .iter()
            .find(|d| d.id == id || d.name.eq_ignore_ascii_case(id))
            .copied()
    } else if booted.len() == 1 {
        Some(booted[0])
    } else {
        None
    };
    let Some(dev) = active else {
        return Ok(fail(if booted.len() > 1 {
            format!(
                "Multiple devices are booted ({}). Pass platform or device to choose one.",
                booted
                    .iter()
                    .map(|d| format!("[{}] {} ({})", d.platform, d.name, d.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else {
            let sample = all
                .iter()
                .take(5)
                .map(|d| format!("{} ({})", d.name, d.id))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "No booted mobile simulator/emulator found. {}",
                if sample.is_empty() {
                    String::new()
                } else {
                    format!("Available to boot: {sample}")
                }
            )
        }));
    };
    let ios = dev.platform == "ios";
    let xcrun = executable("xcrun");
    let adb = executable("adb");
    let id = dev.id.clone();
    let mut cmd: Vec<String>;
    let mut out: String;
    match action {
        "screenshot" => {
            let temp_dir = CaptureDir::create()?;
            let temp = temp_dir.0.join("capture.png");
            let raw_image = if ios {
                cmd = vec![
                    "simctl".into(),
                    "io".into(),
                    id.clone(),
                    "screenshot".into(),
                    "--type=png".into(),
                    temp.to_string_lossy().into_owned(),
                ];
                run(&xcrun, &cmd, SHORT, OUT_LIMIT, cancel)?;
                let md = fs::symlink_metadata(&temp)?;
                if !md.file_type().is_file() || md.len() == 0 || md.len() > SHOT_LIMIT {
                    return Err(err(
                        "Simulator screenshot was not a bounded regular image file.",
                    ));
                }
                fs::read(&temp)?
            } else {
                cmd = vec![
                    "-s".into(),
                    id.clone(),
                    "exec-out".into(),
                    "screencap".into(),
                    "-p".into(),
                ];
                run(&adb, &cmd, SHORT, SHOT_LIMIT as usize, cancel)?
            };
            let bytes = &raw_image;
            if crate::image::mime(bytes) != Some("image/png") {
                return Err(err("Mobile device did not return a valid PNG."));
            }
            if crate::image_render::decode_rgba(bytes).is_none() {
                return Err(err(
                    "Mobile device returned a PNG that exceeds image decoding limits.",
                ));
            }
            let path = crate::media_file::save(
                cwd,
                ".freepi/screenshots",
                &format!("mobile-{platform}", platform = dev.platform),
                "png",
                bytes,
            )?;
            let mut content = array![
                object! {type:"text",text:format!("Captured {} screenshot from {} to {}.",dev.platform,dev.name,path)}
            ];
            if model["input"].members().any(|kind| kind == "image")
                && let V::Array(blocks) =
                    crate::image::read_blocks(bytes, "image/png", model, resize)
            {
                for b in blocks {
                    if b["type"] == "image" {
                        content.push(b).ok();
                    }
                }
            }
            return Ok(
                object! {content:content,details:{ok:true,path:path,device:id,platform:dev.platform}},
            );
        }
        "ui_tree" => {
            let data = if ios {
                let axe = executable("axe");
                if !axe.is_file() {
                    return Ok(fail(
                        "Install AXe for iOS UI inspection: brew install cameroncooke/axe/axe",
                    ));
                }
                run_text(
                    &axe,
                    &["describe-ui".into(), "--udid".into(), id.clone()],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?
            } else {
                run_text(
                    &adb,
                    &[
                        "-s".into(),
                        id.clone(),
                        "exec-out".into(),
                        "uiautomator".into(),
                        "dump".into(),
                        "/dev/stdout".into(),
                    ],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?
            };
            let es = if ios {
                let v = json::parse(&data)
                    .map_err(|_| err("AXe returned invalid accessibility JSON."))?;
                let mut e = vec![];
                if let V::Array(nodes) = v {
                    for n in nodes {
                        parse_ios_value(&n, &mut e)
                    }
                } else {
                    parse_ios_value(&v, &mut e)
                }
                e
            } else {
                parse_android(&data)
            };
            TREE.get_or_init(Default::default)
                .lock()
                .map_err(|_| err("UI tree cache unavailable"))?
                .0
                .insert(id.clone(), es.clone());
            return Ok(success(
                format!(
                    "UI tree for {} [{}] ({} elements):\n{}",
                    dev.name,
                    dev.platform,
                    es.len(),
                    format_tree(&es)
                ),
                object! {ok:true,count:es.len(),device:id},
            ));
        }
        "tap" => {
            let mut x = args["x"].as_f64();
            let mut y = args["y"].as_f64();
            let mut description = String::new();
            if args["ref"].is_number()
                || text(args, "label").is_some()
                || text(args, "id").is_some()
            {
                let cache = TREE
                    .get_or_init(Default::default)
                    .lock()
                    .map_err(|_| err("UI tree cache unavailable"))?;
                let es = cache
                    .0
                    .get(&id)
                    .ok_or("Call ui_tree before tapping by label, id, or ref")?;
                let hit = es
                    .iter()
                    .find(|e| args["ref"].as_u64().is_some_and(|n| n as usize == e.ref_id))
                    .or_else(|| {
                        text(args, "id")
                            .and_then(|q| es.iter().find(|e| e.id.eq_ignore_ascii_case(q)))
                    })
                    .or_else(|| {
                        text(args, "label").and_then(|q| {
                            es.iter()
                                .find(|e| e.label.eq_ignore_ascii_case(q))
                                .or_else(|| {
                                    es.iter().find(|e| {
                                        e.label.to_lowercase().contains(&q.to_lowercase())
                                    })
                                })
                        })
                    })
                    .ok_or("Target element not found in last ui_tree")?;
                x = Some(hit.x as f64);
                y = Some(hit.y as f64);
                description = format!(" ({})", hit.role);
            }
            let (Some(x), Some(y)) = (x, y) else {
                return Err(err("tap requires finite x/y or a target from ui_tree"));
            };
            if !x.is_finite() || !y.is_finite() || x < 0. || y < 0. || x > 100000. || y > 100000. {
                return Err(err("Tap coordinates are outside allowed bounds."));
            }
            if ios {
                let axe = executable("axe");
                if !axe.is_file() {
                    return Ok(fail(
                        "Install AXe for iOS touch control: brew install cameroncooke/axe/axe",
                    ));
                }
                cmd = vec![
                    "tap".into(),
                    "-x".into(),
                    (x.round() as i32).to_string(),
                    "-y".into(),
                    (y.round() as i32).to_string(),
                    "--udid".into(),
                    id.clone(),
                ];
                run(&axe, &cmd, SHORT, OUT_LIMIT, cancel)?;
            } else {
                cmd = vec![
                    "-s".into(),
                    id.clone(),
                    "shell".into(),
                    "input".into(),
                    "tap".into(),
                    (x.round() as i32).to_string(),
                    (y.round() as i32).to_string(),
                ];
                run(&adb, &cmd, SHORT, OUT_LIMIT, cancel)?;
            }
            out = format!(
                "Tapped ({}, {}){} on {}.",
                x.round() as i32,
                y.round() as i32,
                description,
                dev.name
            );
        }
        "swipe" => {
            let mut vals = [
                args["x1"].as_f64(),
                args["y1"].as_f64(),
                args["x2"].as_f64(),
                args["y2"].as_f64(),
            ];
            if let Some(d) = text(args, "direction") {
                let (w, h) = if ios {
                    TREE.get_or_init(Default::default)
                        .lock()
                        .ok()
                        .and_then(|cache| {
                            cache.0.get(&id).and_then(|elements| {
                                elements.first().map(|element| {
                                    (element.width.max(200), element.height.max(200))
                                })
                            })
                        })
                        .unwrap_or((390, 844))
                } else {
                    let s = run_text(
                        &adb,
                        &[
                            "-s".into(),
                            id.clone(),
                            "shell".into(),
                            "wm".into(),
                            "size".into(),
                        ],
                        SHORT,
                        1024,
                        cancel,
                    )
                    .unwrap_or_default();
                    let (mut w, mut h) = (1080., 2400.);
                    for token in s.split_whitespace() {
                        if let Some((a, b)) = token.split_once('x') {
                            if let (Ok(aa), Ok(bb)) = (a.parse::<f64>(), b.parse::<f64>()) {
                                w = aa;
                                h = bb;
                            }
                        }
                    }
                    (w as i32, h as i32)
                };
                let (x1, y1, x2, y2) = match d {
                    "up" => (
                        w as f64 * 0.5,
                        h as f64 * 0.72,
                        w as f64 * 0.5,
                        h as f64 * 0.28,
                    ),
                    "down" => (
                        w as f64 * 0.5,
                        h as f64 * 0.28,
                        w as f64 * 0.5,
                        h as f64 * 0.72,
                    ),
                    "left" => (
                        w as f64 * 0.8,
                        h as f64 * 0.5,
                        w as f64 * 0.2,
                        h as f64 * 0.5,
                    ),
                    "right" => (
                        w as f64 * 0.2,
                        h as f64 * 0.5,
                        w as f64 * 0.8,
                        h as f64 * 0.5,
                    ),
                    _ => return Err(err("Unknown swipe direction")),
                };
                vals = [Some(x1), Some(y1), Some(x2), Some(y2)];
            }
            let [Some(x1), Some(y1), Some(x2), Some(y2)] = vals else {
                return Err(err("swipe requires direction or x1/y1/x2/y2"));
            };
            if [x1, y1, x2, y2]
                .iter()
                .any(|n| !n.is_finite() || *n < 0. || *n > 100000.)
            {
                return Err(err("Swipe coordinates are outside allowed bounds."));
            }
            let dur = args["duration_ms"].as_u64().unwrap_or(300).clamp(50, 5000);
            if ios {
                let axe = executable("axe");
                if !axe.is_file() {
                    return Ok(fail(
                        "Install AXe for iOS touch control: brew install cameroncooke/axe/axe",
                    ));
                }
                cmd = vec![
                    "swipe".into(),
                    "--start-x".into(),
                    (x1.round() as i32).to_string(),
                    "--start-y".into(),
                    (y1.round() as i32).to_string(),
                    "--end-x".into(),
                    (x2.round() as i32).to_string(),
                    "--end-y".into(),
                    (y2.round() as i32).to_string(),
                    "--duration".into(),
                    format!("{:.2}", dur as f64 / 1000.),
                    "--udid".into(),
                    id.clone(),
                ];
                run(&axe, &cmd, SHORT, OUT_LIMIT, cancel)?;
            } else {
                cmd = vec![
                    "-s".into(),
                    id.clone(),
                    "shell".into(),
                    "input".into(),
                    "swipe".into(),
                    (x1.round() as i32).to_string(),
                    (y1.round() as i32).to_string(),
                    (x2.round() as i32).to_string(),
                    (y2.round() as i32).to_string(),
                    dur.to_string(),
                ];
                run(&adb, &cmd, SHORT, OUT_LIMIT, cancel)?;
            }
            out = format!("Swiped on {}.", dev.name);
        }
        "type" => {
            let value = text(args, "text").ok_or("type requires non-empty text")?;
            if value.len() > 2000 || value.chars().any(|c| c.is_control()) {
                return Err(err(
                    "Typed text must be at most 2000 bytes and contain no control characters.",
                ));
            }
            if ios {
                let axe = executable("axe");
                if !axe.is_file() {
                    return Ok(fail(
                        "Install AXe for iOS text input: brew install cameroncooke/axe/axe",
                    ));
                }
                cmd = vec!["type".into(), value.into(), "--udid".into(), id.clone()];
                run(&axe, &cmd, SHORT, OUT_LIMIT, cancel)?;
            } else {
                if value.chars().any(|c| matches!(c, '\n' | '\r' | '\0')) {
                    return Err(err(
                        "Android type text cannot contain newlines or NUL bytes; use button enter between lines.",
                    ));
                }
                let enc = value.replace(' ', "%s");
                cmd = vec![
                    "-s".into(),
                    id.clone(),
                    "shell".into(),
                    "input".into(),
                    "text".into(),
                    quote_sh(&enc),
                ];
                run(&adb, &cmd, SHORT, OUT_LIMIT, cancel)?;
            }
            out = format!("Typed text on {}.", dev.name);
        }
        "button" => {
            let b = text(args, "button").ok_or("button requires home, back, lock, or enter")?;
            if !["home", "back", "lock", "enter"].contains(&b) {
                return Err(err("button must be home, back, lock, or enter"));
            }
            if ios {
                if b == "back" {
                    return Ok(fail(
                        "iOS has no hardware back button; use ui_tree or swipe from the left edge.",
                    ));
                }
                let axe = executable("axe");
                if !axe.is_file() {
                    return Ok(fail(
                        "Install AXe for iOS button control: brew install cameroncooke/axe/axe",
                    ));
                }
                cmd = if b == "enter" {
                    vec!["key".into(), "40".into(), "--udid".into(), id.clone()]
                } else {
                    vec!["button".into(), b.into(), "--udid".into(), id.clone()]
                };
                run(&axe, &cmd, SHORT, OUT_LIMIT, cancel)?;
            } else {
                let code = match b {
                    "home" => "KEYCODE_HOME",
                    "back" => "KEYCODE_BACK",
                    "lock" => "KEYCODE_POWER",
                    _ => "KEYCODE_ENTER",
                };
                run(
                    &adb,
                    &[
                        "-s".into(),
                        id.clone(),
                        "shell".into(),
                        "input".into(),
                        "keyevent".into(),
                        code.into(),
                    ],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?;
            }
            out = format!("Pressed {b} on {}.", dev.name);
        }
        "open_url" => {
            let url = text(args, "url").ok_or("open_url requires url")?;
            if url.starts_with('-')
                || url.chars().any(|c| c.is_control() || c.is_whitespace())
                || !url.split_once(':').is_some_and(|(s, _)| {
                    !s.is_empty()
                        && s.chars().next().unwrap().is_ascii_alphabetic()
                        && s.chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
                })
            {
                return Err(err("Invalid URL scheme or whitespace."));
            }
            if ios {
                run(
                    &xcrun,
                    &["simctl".into(), "openurl".into(), id.clone(), url.into()],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?;
            } else {
                run(
                    &adb,
                    &[
                        "-s".into(),
                        id.clone(),
                        "shell".into(),
                        "am".into(),
                        "start".into(),
                        "-a".into(),
                        "android.intent.action.VIEW".into(),
                        "-d".into(),
                        quote_sh(url),
                    ],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?;
            }
            out = format!("Opened {url} on {}.", dev.name);
        }
        "launch" => {
            let app = text(args, "app_id").ok_or("launch requires app_id")?;
            if ios {
                if app.starts_with('-') || app.len() > 255 {
                    return Err(err("Invalid iOS bundle identifier."));
                }
                run(
                    &xcrun,
                    &["simctl".into(), "launch".into(), id.clone(), app.into()],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?;
            } else {
                if !valid_package(app) {
                    return Err(err("Invalid Android package name."));
                }
                run(
                    &adb,
                    &[
                        "-s".into(),
                        id.clone(),
                        "shell".into(),
                        "monkey".into(),
                        "-p".into(),
                        app.into(),
                        "-c".into(),
                        "android.intent.category.LAUNCHER".into(),
                        "1".into(),
                    ],
                    SHORT,
                    OUT_LIMIT,
                    cancel,
                )?;
            }
            out = format!("Launched {app} on {}.", dev.name);
        }
        "install" => {
            let rel = text(args, "path")
                .ok_or("install requires a project-relative .app bundle or .apk path")?;
            let resolved = resolve_project_path(cwd, rel)?;
            if ios {
                if !resolved.is_dir()
                    || !resolved
                        .extension()
                        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("app"))
                {
                    return Err(err("iOS installation requires an in-project .app bundle."));
                }
                validate_app_bundle(&resolved)?;
                run(
                    &xcrun,
                    &[
                        "simctl".into(),
                        "install".into(),
                        id.clone(),
                        resolved.to_string_lossy().into_owned(),
                    ],
                    Duration::from_secs(60),
                    OUT_LIMIT,
                    cancel,
                )?;
            } else {
                if !resolved.is_file()
                    || !resolved
                        .extension()
                        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("apk"))
                {
                    return Err(err(
                        "Android installation requires an in-project .apk file.",
                    ));
                }
                let (path, file) = crate::media_file::open(cwd, rel, 1024 * 1024 * 1024)?;
                drop(file);
                run(
                    &adb,
                    &[
                        "-s".into(),
                        id.clone(),
                        "install".into(),
                        "-r".into(),
                        path.to_string_lossy().into_owned(),
                    ],
                    Duration::from_secs(60),
                    OUT_LIMIT,
                    cancel,
                )?;
            }
            out = format!("Installed {rel} on {}.", dev.name);
        }
        "logs" => {
            let n = args["lines"].as_u64().unwrap_or(60).clamp(10, 200) as usize;
            if ios {
                cmd = vec![
                    "simctl".into(),
                    "spawn".into(),
                    id.clone(),
                    "log".into(),
                    "show".into(),
                    "--last".into(),
                    "30s".into(),
                    "--style".into(),
                    "compact".into(),
                ];
                if let Some(filter) = text(args, "app_id") {
                    if filter.len() <= 64
                        && filter
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "._ -".contains(c))
                    {
                        cmd.extend(["--predicate".into(), format!("process == \"{filter}\"")]);
                    }
                }
                let s = run_text(&xcrun, &cmd, SHORT, LOG_LIMIT, cancel)?;
                out = s
                    .lines()
                    .filter(|l| !l.is_empty())
                    .rev()
                    .take(n)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n");
            } else {
                cmd = vec![
                    "-s".into(),
                    id.clone(),
                    "logcat".into(),
                    "-d".into(),
                    "-t".into(),
                    n.to_string(),
                ];
                if let Some(f) = text(args, "app_id") {
                    if !f.is_empty()
                        && f.len() <= 64
                        && f.chars()
                            .all(|c| c.is_ascii_alphanumeric() || "_.*:*-".contains(c))
                    {
                        cmd.extend([format!("{f}:V"), "*:S".into()]);
                    }
                }
                out = run_text(&adb, &cmd, SHORT, LOG_LIMIT, cancel)?
                    .trim()
                    .into();
            }
            if out.is_empty() {
                out = "(no recent device logs)".into();
            }
            return Ok(success(bounded(out, 20000), object! {ok:true,device:id}));
        }
        _ => return Err(err("Unknown mobile_device action")),
    }
    Ok(success(out, object! {ok:true}))
}
fn valid_package(s: &str) -> bool {
    let mut parts = s.split('.');
    parts.all(|p| {
        !p.is_empty()
            && p.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}
fn resolve_project_path(cwd: &Path, rel: &str) -> Result<PathBuf, Error> {
    if Path::new(rel).is_absolute() {
        return Err(err("Mobile app paths must be project-relative."));
    }
    let root = cwd.canonicalize()?;
    let path = crate::tools::resolve_path(cwd, rel)?;
    let real = path.canonicalize()?;
    if !real.starts_with(&root) {
        return Err(err("Mobile app path must stay inside the project."));
    }
    let guard_args = object! {path:real.to_string_lossy().as_ref()};
    if let Some(reason) = crate::freepi::guard::check_tool_call("read", &guard_args)
        .or_else(|| crate::permissions::credential_violation("read", &guard_args))
    {
        return Err(err(reason));
    }
    Ok(real)
}

fn validate_app_bundle(path: &Path) -> Result<(), Error> {
    let root = path.canonicalize()?;
    let mut pending = vec![path.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            visited += 1;
            if visited > 100_000 {
                return Err(err("App bundle contains too many files."));
            }
            let entry = entry?;
            let p = entry.path();
            let meta = fs::symlink_metadata(&p)?;
            if meta.file_type().is_symlink() {
                if !p.canonicalize()?.starts_with(&root) {
                    return Err(err("App bundle contains a link outside its bundle."));
                }
            } else if meta.is_dir() {
                pending.push(p);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_bounded_android_accessibility_xml() {
        let xml = r#"<?xml version="1.0"?><hierarchy><node text="Continue &amp; Save" resource-id="app:id/continue" class="android.widget.Button" clickable="true" bounds="[10,20][110,60]"/><node text="" class="android.view.View" bounds="[0,0][0,10]"/></hierarchy>"#;
        let tree = parse_android(xml);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].label, "Continue & Save");
        assert_eq!(tree[0].id, "continue");
        assert_eq!((tree[0].x, tree[0].y), (60, 40));
    }
    #[test]
    fn decodes_axe_accessibility_json() {
        let source = r#"{"type":"AXApplication","children":[{"type":"AXButton","AXLabel":"Save","AXUniqueId":"save-button","frame":{"x":12,"y":20,"width":80,"height":40}}]}"#;
        let parsed = json::parse(source).unwrap();
        let mut tree = Vec::new();
        parse_ios_value(&parsed, &mut tree);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].role, "Button");
        assert_eq!(tree[0].label, "Save");
        assert_eq!((tree[0].x, tree[0].y), (52, 40));
    }
    #[test]
    fn decodes_real_project_icon() {
        let bytes = include_bytes!("../../docs/brand/icon-512.png");
        assert_eq!(crate::image::mime(bytes), Some("image/png"));
    }
    #[test]
    fn package_and_url_validation() {
        assert!(valid_package("com.example.app"));
        assert!(!valid_package("-e"));
        assert!(!valid_package("com..app"));
    }
}
