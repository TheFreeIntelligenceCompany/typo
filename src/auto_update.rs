//! Automatic updates. At most twice a day an interactive Typo asks GitHub for the latest release.
//! Where Typo owns the installation (the install script's layout, or a plain copy of the
//! program) it installs the verified release in the background, and in npm's global folder it has
//! npm do so; a running session switches with `/reload`. For Homebrew and Cargo it only says how
//! to upgrade.
use crate::Error;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::Duration,
};

/// How often to ask GitHub for the latest release.
const CHECK_INTERVAL_MS: u64 = 12 * 60 * 60 * 1000;

static NOTICE: Mutex<Option<String>> = Mutex::new(None);
static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Never check.
    Off,
    /// Check, and say when a newer release exists.
    Notify,
    /// Check, and install the release where Typo owns the installation.
    Install,
}

impl Mode {
    /// `TYPO_AUTO_UPDATE` wins over the `autoUpdate` setting (`"off"`, `"notify"`, `"install"`
    /// or a boolean). The default is `install`.
    pub fn resolve(setting: Option<&str>) -> Self {
        Self::choose(std::env::var("TYPO_AUTO_UPDATE").ok().as_deref(), setting)
    }

    /// A blank variable counts as unset.
    fn choose(env: Option<&str>, setting: Option<&str>) -> Self {
        let value = env.filter(|v| !v.trim().is_empty()).or(setting);
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            None | Some("" | "install" | "on" | "true" | "1" | "yes" | "auto") => Self::Install,
            Some("off" | "false" | "0" | "no" | "never" | "disabled" | "disable" | "none") => Self::Off,
            // Anything else, a typo included, never installs: replacing the program is the one
            // thing a misspelled "off" must not do.
            Some(_) => Self::Notify,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The install script's `releases/<version>` layout.
    Managed,
    /// A plain copy of the program, for example in `~/.local/bin`.
    Standalone,
    Homebrew,
    Npm,
    Cargo,
    /// A Cargo build output: never replaced.
    Development,
}

pub(crate) fn classify(executable: &Path, managed: bool) -> Kind {
    if managed {
        return Kind::Managed;
    }
    let parts: Vec<String> = executable
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let has = |name: &str| parts.iter().any(|p| p == name);
    let pair = |a: &str, b: &str| parts.windows(2).any(|w| w[0] == a && w[1] == b);
    // `cargo install` leaves a receipt in its root, wherever `--root` put it.
    let cargo_receipt = executable
        .parent()
        .and_then(Path::parent)
        .is_some_and(|root| root.join(".crates2.json").is_file());
    if crate::hot_reload::is_development_build(executable) {
        Kind::Development
    } else if has("Cellar") || has("linuxbrew") || has("homebrew") {
        Kind::Homebrew
    } else if has("node_modules") {
        Kind::Npm
    } else if cargo_receipt || pair(".cargo", "bin") {
        Kind::Cargo
    } else {
        Kind::Standalone
    }
}

/// What to tell the user when Typo does not update the program itself.
fn upgrade_command(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Homebrew => Some("brew upgrade free-typo-code"),
        Kind::Npm => Some(if cfg!(unix) { "/update" } else { "npm i -g free-typo-code@latest" }),
        Kind::Cargo => Some("cargo install --locked --force free-typo-code"),
        Kind::Managed | Kind::Standalone => Some("typo update --self"),
        Kind::Development => None,
    }
}

/// True once the background check is running, so the idle prompt knows to watch for its result.
pub fn active() -> bool {
    ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn notice_pending() -> bool {
    NOTICE.lock().is_ok_and(|notice| notice.is_some())
}

/// A message for the interactive screen, once.
pub fn take_notice() -> Option<String> {
    NOTICE.lock().ok()?.take()
}

fn notify(message: String) {
    if let Ok(mut notice) = NOTICE.lock() {
        *notice = Some(message);
    }
}

fn state_path() -> Result<PathBuf, Error> {
    Ok(crate::resources::agent_dir()?.join("update-state.json"))
}

fn read_state(path: &Path) -> (u64, String) {
    let state = fs::read_to_string(path)
        .ok()
        .and_then(|text| json::parse(&text).ok());
    match state {
        Some(state) => (
            state["checkedAt"].as_u64().unwrap_or(0),
            state["latest"].as_str().unwrap_or("").to_owned(),
        ),
        None => (0, String::new()),
    }
}

fn write_state(path: &Path, checked_at: u64, latest: &str) {
    let text = json::object! { checkedAt: checked_at, latest: latest }.pretty(2);
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    if fs::write(&temporary, text).is_ok() && fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
    }
}

/// Start the check on a background thread. It never blocks the terminal and never panics the
/// session: every failure (offline, rate limited, read-only folder) is ignored until next time.
pub fn start(mode: Mode) {
    if mode == Mode::Off || crate::process_env::offline_enabled() {
        return;
    }
    ACTIVE.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = thread::Builder::new().name("typo-update".into()).spawn(move || {
        // Let the screen and the first prompt come up before using the network.
        thread::sleep(Duration::from_secs(3));
        let _ = check_once(mode);
    });
}

fn check_once(mode: Mode) -> Result<(), Error> {
    let state_file = state_path()?;
    if let Some(directory) = state_file.parent() {
        fs::create_dir_all(directory)?;
    }
    // Many sessions starting together (a fleet) must not all hit the network or all update.
    let directory = state_file.parent().ok_or("No agent directory")?;
    let Some(_lock) = crate::fsutil::lock(&directory.join(".update.lock"), false)? else {
        return Ok(());
    };
    let current = env!("CARGO_PKG_VERSION");
    let now = crate::session::millis();
    let (checked_at, cached) = read_state(&state_file);
    let due = now.saturating_sub(checked_at) >= CHECK_INTERVAL_MS || cached.is_empty();
    let latest = if due {
        let latest = crate::packages::latest_version()?;
        write_state(&state_file, now, &latest);
        latest
    } else {
        cached
    };
    if !crate::packages::is_newer(&latest, current).unwrap_or(false) {
        return Ok(());
    }
    let executable = std::env::current_exe()?.canonicalize()?;
    let managed = crate::packages::detect_managed(&executable).ok().flatten();
    let kind = classify(&executable, managed.is_some());
    match (mode, kind) {
        (_, Kind::Development) => {}
        // Only the check that found it installs it, so a failure is retried at the next interval.
        (Mode::Install, Kind::Managed) if due => {
            if let Some(install) = managed {
                crate::packages::update_managed(&install)?;
            }
        }
        #[cfg(unix)]
        (Mode::Install, Kind::Standalone) if due => {
            crate::packages::update_standalone(&executable, &latest)?;
        }
        (Mode::Install, Kind::Managed | Kind::Standalone) => {}
        #[cfg(unix)]
        (Mode::Install, Kind::Npm) if due && crate::packages::update_npm(&executable, &latest).is_ok() => {}
        _ => {
            if let Some(command) = upgrade_command(kind) {
                notify(format!("↻ typo {latest} is available (you have {current}) · {command}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_are_told_apart_by_where_they_live() {
        let kind = |path: &str, managed| classify(Path::new(path), managed);
        assert_eq!(kind("/home/me/.local/share/typo/releases/0.1.2/bin/typo", true), Kind::Managed);
        assert_eq!(kind("/home/me/.local/bin/typo", false), Kind::Standalone);
        assert_eq!(kind("/opt/homebrew/Cellar/typo-code/0.1.2/bin/typo", false), Kind::Homebrew);
        assert_eq!(kind("/usr/lib/node_modules/typo-code/native/bin/typo", false), Kind::Npm);
        assert_eq!(kind("/home/me/.cargo/bin/typo", false), Kind::Cargo);
        assert_eq!(kind("/work/typo/target/debug/typo", false), Kind::Development);
        assert_eq!(kind("/work/typo/target/release/typo", false), Kind::Development);
    }

    #[test]
    fn a_cargo_install_root_is_recognised_by_its_receipt() {
        let root = std::env::temp_dir().join(format!("typo-cargo-root-{}", std::process::id()));
        fs::create_dir_all(root.join("bin")).unwrap();
        let exe = root.join("bin/typo");
        assert_eq!(classify(&exe, false), Kind::Standalone);
        fs::write(root.join(".crates2.json"), "{}").unwrap();
        assert_eq!(classify(&exe, false), Kind::Cargo);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn package_managers_are_never_updated_behind_their_back() {
        assert_eq!(upgrade_command(Kind::Homebrew), Some("brew upgrade free-typo-code"));
        assert_eq!(upgrade_command(Kind::Npm), Some(if cfg!(unix) { "/update" } else { "npm i -g free-typo-code@latest" }));
        assert_eq!(upgrade_command(Kind::Development), None);
    }

    #[test]
    fn the_setting_and_environment_choose_the_mode() {
        // The environment is process-wide, so its value is passed in.
        assert_eq!(Mode::choose(Some("off"), Some("install")), Mode::Off);
        assert_eq!(Mode::choose(Some("install"), Some("off")), Mode::Install);
        assert_eq!(Mode::choose(Some(""), Some("off")), Mode::Off);
        assert_eq!(Mode::choose(None, None), Mode::Install);
        assert_eq!(Mode::choose(None, Some("off")), Mode::Off);
        assert_eq!(Mode::choose(None, Some("false")), Mode::Off);
        assert_eq!(Mode::choose(None, Some("notify")), Mode::Notify);
        assert_eq!(Mode::choose(None, Some("disabled")), Mode::Off);
        assert_eq!(Mode::choose(None, Some("of")), Mode::Notify, "a misspelling must not install");
        assert_eq!(Mode::choose(None, Some("install")), Mode::Install);
    }

    #[test]
    fn state_survives_a_round_trip_and_garbage_is_ignored() {
        let dir = std::env::temp_dir().join(format!("typo-update-state-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("update-state.json");
        assert_eq!(read_state(&file), (0, String::new()));
        write_state(&file, 42, "0.9.0");
        assert_eq!(read_state(&file), (42, "0.9.0".to_owned()));
        fs::write(&file, "not json").unwrap();
        assert_eq!(read_state(&file), (0, String::new()));
        let _ = fs::remove_dir_all(&dir);
    }
}
