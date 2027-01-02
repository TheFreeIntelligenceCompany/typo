//! Subtle interactive audio cues derived from `cuelume` (MIT License) via `vercel-labs/fx`.
//!
//! - Defaults to `on` on macOS (played non-blockingly via `/usr/bin/afplay` from
//!   lazily materialized CAF files in `$TMPDIR`) and `off` on other platforms.
//! - Silent in non-interactive modes (`-p`, RPC, JSON, scripts) and under `CI`.
//! - Three levels: `off`, `on` (startup, turn end, error, cancel, attention),
//!   and `max` (adds subtle interaction cues: click, toggle, release).

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Minimum time between any two primary cues so rapid events never overlap or spam.
const MIN_CUE_INTERVAL: Duration = Duration::from_secs(3);
/// Minimum time before repeating the exact same primary cue.
const MIN_SAME_CUE_INTERVAL: Duration = Duration::from_secs(8);
/// Minimum time between subtle `max`-level interaction micro-cues.
const MIN_MAX_CUE_INTERVAL: Duration = Duration::from_millis(250);

#[cfg(target_os = "macos")]
const MACOS_PLAYER_PATH: &str = "/usr/bin/afplay";

/// Interface sound level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SoundLevel {
    Off = 0,
    On = 1,
    Max = 2,
}

impl SoundLevel {
    /// Default level for the current platform: `On` on macOS, `Off` elsewhere.
    pub const fn default_for_platform() -> Self {
        if cfg!(target_os = "macos") {
            Self::On
        } else {
            Self::Off
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Max => "max",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "none" => Some(Self::Off),
            "on" | "true" | "1" => Some(Self::On),
            "max" | "all" => Some(Self::Max),
            _ => None,
        }
    }

    pub fn from_setting(value: &json::JsonValue) -> Self {
        if let Some(s) = value.as_str()
            && let Some(parsed) = Self::parse(s)
        {
            return parsed;
        }
        if let Some(b) = value.as_bool() {
            return if b { Self::On } else { Self::Off };
        }
        Self::default_for_platform()
    }

    fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::On,
            2 => Self::Max,
            _ => Self::Off,
        }
    }
}

/// Named interface sound cues embedded in the binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Cue {
    Bloom = 0,
    Success = 1,
    Error = 2,
    Press = 3,
    Click = 4,
    Release = 5,
    Toggle = 6,
}

impl Cue {
    pub const COUNT: usize = 7;

    pub const fn name(self) -> &'static str {
        match self {
            Self::Bloom => "bloom",
            Self::Success => "success",
            Self::Error => "error",
            Self::Press => "press",
            Self::Click => "click",
            Self::Release => "release",
            Self::Toggle => "toggle",
        }
    }

    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Bloom => include_bytes!("../assets/sounds/bloom.caf"),
            Self::Success => include_bytes!("../assets/sounds/success.caf"),
            Self::Error => include_bytes!("../assets/sounds/error.caf"),
            Self::Press => include_bytes!("../assets/sounds/press.caf"),
            Self::Click => include_bytes!("../assets/sounds/click.caf"),
            Self::Release => include_bytes!("../assets/sounds/release.caf"),
            Self::Toggle => include_bytes!("../assets/sounds/toggle.caf"),
        }
    }
}

static INTERACTIVE: AtomicBool = AtomicBool::new(false);
static LEVEL: AtomicU8 = AtomicU8::new(SoundLevel::default_for_platform() as u8);
static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static MATERIALIZED: OnceLock<Mutex<[Option<PathBuf>; Cue::COUNT]>> = OnceLock::new();
static RATE_LIMITER: OnceLock<Mutex<SoundRateLimiter>> = OnceLock::new();

#[derive(Default)]
struct SoundRateLimiter {
    last_primary: Option<Instant>,
    last_per_cue: [Option<Instant>; Cue::COUNT],
    last_max: Option<Instant>,
}

impl SoundRateLimiter {
    fn allow(&mut self, cue: Cue, is_max_only: bool, now: Instant) -> bool {
        if is_max_only {
            if self
                .last_max
                .is_some_and(|prev| now.duration_since(prev) < MIN_MAX_CUE_INTERVAL)
            {
                return false;
            }
            self.last_max = Some(now);
            return true;
        }
        if self
            .last_primary
            .is_some_and(|prev| now.duration_since(prev) < MIN_CUE_INTERVAL)
        {
            return false;
        }
        let idx = cue as usize;
        if self.last_per_cue[idx]
            .is_some_and(|prev| now.duration_since(prev) < MIN_SAME_CUE_INTERVAL)
        {
            return false;
        }
        self.last_primary = Some(now);
        self.last_per_cue[idx] = Some(now);
        true
    }
}

fn allow_cue(cue: Cue, is_max_only: bool) -> bool {
    let limiter = RATE_LIMITER.get_or_init(|| Mutex::new(SoundRateLimiter::default()));
    limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .allow(cue, is_max_only, Instant::now())
}

/// Enable or disable interactive audio playback for this process.
/// Non-interactive commands (`-p`, RPC, JSON, scripts) leave this `false`.
pub fn set_interactive(active: bool) {
    INTERACTIVE.store(active, Ordering::Release);
}

/// Set the active sound level (synced with `settings.json` `"sound"`).
pub fn set_level(level: SoundLevel) {
    LEVEL.store(level as u8, Ordering::Release);
}

/// Read the effective sound level, respecting `TYPO_SOUND` if set.
pub fn level() -> SoundLevel {
    if let Ok(env_val) = std::env::var("TYPO_SOUND")
        && let Some(parsed) = SoundLevel::parse(&env_val)
    {
        return parsed;
    }
    SoundLevel::from_u8(LEVEL.load(Ordering::Acquire))
}

/// Sync the runtime sound level from `settings.json`.
pub fn sync_from_settings(settings: &json::JsonValue) {
    set_level(SoundLevel::from_setting(&settings["sound"]));
}

fn should_play(require_max: bool) -> bool {
    if !INTERACTIVE.load(Ordering::Acquire) {
        return false;
    }
    if std::env::var_os("CI").is_some() {
        return false;
    }
    match level() {
        SoundLevel::Off => false,
        SoundLevel::On => !require_max,
        SoundLevel::Max => true,
    }
}

/// Play a standard cue (`on` or `max` level).
pub fn play(cue: Cue) {
    if !should_play(false) || !allow_cue(cue, false) {
        return;
    }
    play_now(cue, false);
}

/// Play an extra interaction cue (`max` level only).
pub fn play_max(cue: Cue) {
    if !should_play(true) || !allow_cue(cue, true) {
        return;
    }
    play_now(cue, true);
}

/// Play an attention cue (emits terminal BEL on stderr so multiplexers can mark
/// the pane, and plays the chime on macOS).
pub fn play_attention(cue: Cue) {
    if !should_play(false) || !allow_cue(cue, false) {
        return;
    }
    emit_bell();
    #[cfg(target_os = "macos")]
    {
        play_macos_async(cue, false);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cue;
    }
}

/// Preview a cue immediately (used when toggling `/sound on` or `/sound max`),
/// even if called before `level()` is updated, provided the session is interactive.
pub fn preview(cue: Cue) {
    if !INTERACTIVE.load(Ordering::Acquire) || std::env::var_os("CI").is_some() {
        return;
    }
    play_now(cue, false);
}

fn play_now(cue: Cue, is_max_only: bool) {
    #[cfg(target_os = "macos")]
    {
        let _ = is_max_only;
        play_macos_async(cue, false);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cue;
        // On non-macOS platforms, only emit a terminal bell for primary cues
        // when the user explicitly opted into sounds; stay quiet on micro-cues.
        if !is_max_only {
            emit_bell();
        }
    }
}

fn emit_bell() {
    let mut stderr = std::io::stderr();
    let _ = stderr.write_all(b"\x07");
    let _ = stderr.flush();
}

#[cfg(target_os = "macos")]
fn play_macos_async(cue: Cue, bell_on_failure: bool) {
    let _ = std::thread::Builder::new()
        .name("typo-sound".into())
        .spawn(move || {
            let Some(path) = ensure_materialized(cue) else {
                if bell_on_failure {
                    emit_bell();
                }
                return;
            };
            let spawn = std::process::Command::new(MACOS_PLAYER_PATH)
                .arg(&path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            match spawn {
                Ok(mut child) => {
                    let _ = child.wait();
                }
                Err(_) => {
                    if bell_on_failure {
                        emit_bell();
                    }
                }
            }
        });
}

fn ensure_materialized(cue: Cue) -> Option<PathBuf> {
    let cache = MATERIALIZED.get_or_init(|| Mutex::new(std::array::from_fn(|_| None)));
    let mut guard = cache.lock().ok()?;
    let idx = cue as usize;
    if let Some(ref existing) = guard[idx]
        && file_matches(existing, cue.bytes())
    {
        return Some(existing.clone());
    }
    let dir = std::env::temp_dir();
    let target = dir.join(format!("typo-{}.caf", cue.name()));
    if !file_matches(&target, cue.bytes()) {
        write_atomic(&target, cue.bytes()).ok()?;
    }
    guard[idx] = Some(target.clone());
    Some(target)
}

/// Returns `true` only if `path` is a regular file (never a symlink) whose
/// exact bytes match `expected`.
pub(crate) fn file_matches(path: &Path, expected: &[u8]) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.file_type().is_file() || meta.len() != expected.len() as u64 {
        return false;
    }
    fs::read(path).is_ok_and(|bytes| bytes == expected)
}

/// Atomically writes `bytes` to `target` without following any symlink at `target`.
pub(crate) fn write_atomic(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("typo-sound.caf");
    let tmp = parent.join(format!(".{file_name}.{pid}.{seq}.tmp"));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    if let Err(err) = file.write_all(bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    drop(file);
    if let Err(err) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_cues_are_valid_caf_files() {
        let all = [
            Cue::Bloom,
            Cue::Success,
            Cue::Error,
            Cue::Press,
            Cue::Click,
            Cue::Release,
            Cue::Toggle,
        ];
        for cue in all {
            let bytes = cue.bytes();
            assert!(bytes.len() > 16, "cue {} unexpectedly empty", cue.name());
            assert_eq!(
                &bytes[..4],
                b"caff",
                "cue {} missing CAF magic header",
                cue.name()
            );
        }
    }

    #[test]
    fn parse_sound_levels() {
        assert_eq!(SoundLevel::parse("off"), Some(SoundLevel::Off));
        assert_eq!(SoundLevel::parse("OFF"), Some(SoundLevel::Off));
        assert_eq!(SoundLevel::parse("on"), Some(SoundLevel::On));
        assert_eq!(SoundLevel::parse("max"), Some(SoundLevel::Max));
        assert_eq!(SoundLevel::parse("loud"), None);
    }

    #[test]
    fn write_atomic_replaces_symlink_without_modifying_target() {
        let dir = std::env::temp_dir().join(format!("typo-sound-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        let cue = dir.join("cue.caf");
        fs::write(&victim, b"original").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&victim, &cue).unwrap();
            assert!(!file_matches(&cue, b"original"));
            write_atomic(&cue, b"replacement").unwrap();
            assert_eq!(fs::read(&victim).unwrap(), b"original");
            assert!(file_matches(&cue, b"replacement"));
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rate_limiter_suppresses_bursts_and_allows_after_cooldown() {
        let mut limiter = SoundRateLimiter::default();
        let t0 = Instant::now();
        assert!(limiter.allow(Cue::Success, false, t0));
        // Immediate burst of same or different primary cue is suppressed.
        assert!(!limiter.allow(Cue::Success, false, t0 + Duration::from_secs(1)));
        assert!(!limiter.allow(Cue::Error, false, t0 + Duration::from_secs(2)));
        // Different primary cue allowed after MIN_CUE_INTERVAL (3s).
        assert!(limiter.allow(Cue::Error, false, t0 + Duration::from_secs(3)));
        // Same cue (Success) still blocked until MIN_SAME_CUE_INTERVAL (8s).
        assert!(!limiter.allow(Cue::Success, false, t0 + Duration::from_secs(7)));
        assert!(limiter.allow(Cue::Success, false, t0 + Duration::from_secs(8)));
        // Max-level micro-cues debounce at 250ms independently.
        assert!(limiter.allow(Cue::Click, true, t0));
        assert!(!limiter.allow(Cue::Click, true, t0 + Duration::from_millis(100)));
        assert!(limiter.allow(Cue::Click, true, t0 + Duration::from_millis(300)));
    }
}
