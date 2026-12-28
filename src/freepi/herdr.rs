//! Best-effort Herdr pane lifecycle reporting for an explicitly injected pane.

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const REPORT_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_VERSION_OUTPUT: usize = 256;
const HERDR_RESUME_MIN_VERSION: Version = Version {
    major: 0,
    minor: 9,
    patch: 2,
};
const SOURCE: &str = "typo";
const AGENT: &str = "typo";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaneState {
    Idle,
    Working,
    Blocked,
}

impl PaneState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Clone, Copy)]
enum Event {
    Busy,
    Blocked,
    Unblocked,
    Settled,
}

#[derive(Default, Clone, Copy)]
struct Machine {
    run_active: bool,
    blocked_depth: usize,
}

impl Machine {
    fn apply(&mut self, event: Event) {
        match event {
            Event::Busy => self.run_active = true,
            Event::Blocked => self.blocked_depth = self.blocked_depth.saturating_add(1),
            Event::Unblocked => self.blocked_depth = self.blocked_depth.saturating_sub(1),
            Event::Settled => self.run_active = false,
        }
    }

    fn visible(&self) -> PaneState {
        if self.blocked_depth != 0 {
            PaneState::Blocked
        } else if self.run_active {
            PaneState::Working
        } else {
            PaneState::Idle
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

fn parse_version(text: &str) -> Option<Version> {
    let bytes = text.as_bytes();
    for start in 0..bytes.len() {
        if !bytes[start].is_ascii_digit()
            || (start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.'))
        {
            continue;
        }
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if bytes.get(end) != Some(&b'.') {
            continue;
        }
        let major = std::str::from_utf8(&bytes[start..end]).ok()?.parse().ok()?;
        let minor_start = end + 1;
        end = minor_start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == minor_start || bytes.get(end) != Some(&b'.') {
            continue;
        }
        let minor = std::str::from_utf8(&bytes[minor_start..end])
            .ok()?
            .parse()
            .ok()?;
        let patch_start = end + 1;
        end = patch_start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == patch_start {
            continue;
        }
        let patch = std::str::from_utf8(&bytes[patch_start..end])
            .ok()?
            .parse()
            .ok()?;
        return Some(Version {
            major,
            minor,
            patch,
        });
    }
    None
}

fn supports_resume(version: Option<&Version>) -> bool {
    let Some(version) = version else {
        return false;
    };
    (version.major, version.minor, version.patch)
        >= (
            HERDR_RESUME_MIN_VERSION.major,
            HERDR_RESUME_MIN_VERSION.minor,
            HERDR_RESUME_MIN_VERSION.patch,
        )
}

fn safe_pane_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
}

fn safe_session_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn is_off_value(value: &str) -> bool {
    value == "0" || value.eq_ignore_ascii_case("false") || value.eq_ignore_ascii_case("off")
}

fn report_args(
    pane_id: &str,
    state: PaneState,
    seq: u64,
    session_id: Option<&str>,
    resume_supported: bool,
) -> Vec<String> {
    let mut args = vec![
        "pane".into(),
        "report-agent".into(),
        pane_id.into(),
        "--source".into(),
        SOURCE.into(),
        "--agent".into(),
        AGENT.into(),
        "--state".into(),
        state.as_str().into(),
        "--seq".into(),
        seq.to_string(),
    ];
    if state == PaneState::Blocked {
        args.extend(["--message".into(), "waiting for a decision".into()]);
    }
    if resume_supported && let Some(session_id) = session_id.filter(|id| safe_session_id(id)) {
        args.extend([
            "--agent-session-id".into(),
            session_id.into(),
            "--".into(),
            "typo".into(),
            "--session".into(),
            session_id.into(),
        ]);
    }
    args
}

fn release_args(pane_id: &str, seq: u64) -> Vec<String> {
    vec![
        "pane".into(),
        "release-agent".into(),
        pane_id.into(),
        "--source".into(),
        SOURCE.into(),
        "--agent".into(),
        AGENT.into(),
        "--seq".into(),
        seq.to_string(),
    ]
}

struct Pane {
    id: String,
    bin: PathBuf,
}

fn detect() -> Option<Pane> {
    if env::var("HERDR_ENV").ok().as_deref() != Some("1")
        || env::var("FREEPI_HERDR")
            .ok()
            .is_some_and(|value| is_off_value(&value))
    {
        return None;
    }
    let id = env::var("HERDR_PANE_ID").ok()?;
    let bin = env::var_os("HERDR_BIN_PATH")?;
    let bin_path = PathBuf::from(bin);
    if !safe_pane_id(&id) || !bin_path.is_absolute() {
        return None;
    }
    Some(Pane { id, bin: bin_path })
}

#[derive(Clone, PartialEq, Eq)]
struct SessionRef {
    id: String,
    path: PathBuf,
}

fn session_ref(session: Option<&crate::session::Session>) -> Option<SessionRef> {
    let session = session?;
    if session.header["type"] != "session" {
        return None;
    }
    let id = session.header["id"].as_str()?;
    if !safe_session_id(id) {
        return None;
    }
    if session.path.as_os_str().is_empty() || !session.path.is_absolute() {
        return None;
    }
    Some(SessionRef {
        id: id.to_owned(),
        path: session.path.clone(),
    })
}

fn persisted_session_id(session: Option<&SessionRef>) -> Option<&str> {
    let session = session?;
    let metadata = std::fs::symlink_metadata(&session.path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() == 0 {
        return None;
    }
    Some(&session.id)
}

#[derive(Default)]
struct Pending {
    machine: Machine,
    session: Option<SessionRef>,
    seq: u64,
    report_pending: bool,
    resume_supported: bool,
    shutdown: bool,
}

struct Shared {
    pending: Mutex<Pending>,
    wake: Condvar,
}

/// Nonblocking, best-effort reporter. The worker performs bounded CLI calls
/// outside the interactive event loop and coalesces updates to the latest state.
pub(crate) struct Reporter {
    shared: Arc<Shared>,
}

impl Reporter {
    /// Start only when Herdr injected a pane id and absolute CLI path.
    pub(crate) fn start(session: Option<&crate::session::Session>) -> Option<Self> {
        let pane = detect()?;
        let shared = Arc::new(Shared {
            pending: Mutex::new(Pending {
                machine: Machine::default(),
                session: session_ref(session),
                seq: epoch_millis().max(1),
                report_pending: true,
                resume_supported: false,
                shutdown: false,
            }),
            wake: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        if thread::Builder::new()
            .name("typo-herdr".into())
            .spawn(move || worker(pane, worker_shared))
            .is_err()
        {
            return None;
        }
        Some(Self { shared })
    }

    fn update(&self, event: Event) {
        let Ok(mut pending) = self.shared.pending.lock() else {
            return;
        };
        if pending.shutdown {
            return;
        }
        let before = pending.machine;
        pending.machine.apply(event);
        if before.run_active != pending.machine.run_active
            || before.blocked_depth != pending.machine.blocked_depth
        {
            schedule_report(&mut pending);
            self.shared.wake.notify_one();
        }
    }

    pub(crate) fn busy(&self) {
        self.update(Event::Busy);
    }

    pub(crate) fn blocked(&self) {
        self.update(Event::Blocked);
    }

    pub(crate) fn unblocked(&self) {
        self.update(Event::Unblocked);
    }

    pub(crate) fn settled(&self) {
        self.update(Event::Settled);
    }

    /// Switch to another persisted Typo session, or clear the restore target.
    pub(crate) fn switch(&self, session: Option<&crate::session::Session>) {
        let Some(mut pending) = self.shared.pending.lock().ok() else {
            return;
        };
        if pending.shutdown {
            return;
        }
        let session = session_ref(session);
        if pending.session != session {
            pending.session = session;
            schedule_report(&mut pending);
            self.shared.wake.notify_one();
        }
    }

    /// Request a final best-effort release without blocking the caller.
    pub(crate) fn shutdown(&self) {
        if let Ok(mut pending) = self.shared.pending.lock() {
            if !pending.shutdown {
                pending.shutdown = true;
                pending.report_pending = false;
                pending.seq = pending.seq.saturating_add(1);
                self.shared.wake.notify_one();
            }
        }
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn schedule_report(pending: &mut Pending) {
    pending.seq = pending.seq.saturating_add(1);
    pending.report_pending = true;
}

fn epoch_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

fn worker(pane: Pane, shared: Arc<Shared>) {
    let mut version_checked = false;
    loop {
        let snapshot = {
            let Ok(mut pending) = shared.pending.lock() else {
                return;
            };
            while !pending.report_pending && !pending.shutdown {
                let Ok(next) = shared.wake.wait(pending) else {
                    return;
                };
                pending = next;
            }
            if pending.shutdown {
                Some((true, pending.seq, Machine::default(), None, false))
            } else {
                pending.report_pending = false;
                Some((
                    false,
                    pending.seq,
                    Machine {
                        run_active: pending.machine.run_active,
                        blocked_depth: pending.machine.blocked_depth,
                    },
                    pending.session.clone(),
                    pending.resume_supported,
                ))
            }
        };
        let Some((shutdown, seq, machine, session, resume_supported)) = snapshot else {
            return;
        };
        if shutdown {
            let _ = run_cli(&pane.bin, &release_args(&pane.id, seq));
            return;
        }
        let _ = run_cli(
            &pane.bin,
            &report_args(
                &pane.id,
                machine.visible(),
                seq,
                persisted_session_id(session.as_ref()),
                resume_supported,
            ),
        );
        let supported = if version_checked {
            false
        } else {
            version_checked = true;
            read_version(&pane.bin)
                .as_deref()
                .and_then(parse_version)
                .as_ref()
                .is_some_and(|version| supports_resume(Some(version)))
        };
        if let Ok(mut pending) = shared.pending.lock() {
            if !pending.shutdown && supported && !pending.resume_supported {
                pending.resume_supported = true;
                schedule_report(&mut pending);
            }
            if pending.report_pending {
                shared.wake.notify_one();
            }
        }
    }
}

fn child_command(bin: &Path, args: &[String], capture_stdout: bool) -> Command {
    let mut command = Command::new(bin);
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(if capture_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null());
    for key in [
        "PATH",
        "HOME",
        "USERPROFILE",
        "SystemRoot",
        "TMPDIR",
        "TEMP",
        "TMP",
        "XDG_CONFIG_HOME",
        "APPDATA",
        "LANG",
        "LC_ALL",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    crate::harness::process::configure_isolated_process_group(&mut command);
    command
}

fn run_cli(bin: &Path, args: &[String]) -> bool {
    let Ok(mut child) = child_command(bin, args, false).spawn() else {
        return false;
    };
    wait_child(&mut child).is_some_and(|status| status.success())
}

fn read_version(bin: &Path) -> Option<String> {
    let args = vec!["--version".to_owned()];
    let mut child = child_command(bin, &args, true).spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = thread::spawn(move || read_limited(stdout, MAX_VERSION_OUTPUT));
    let status = wait_child(&mut child);
    let (output, overflow) = reader.join().ok()??;
    if !status.is_some_and(|status| status.success()) || overflow {
        return None;
    }
    String::from_utf8(output)
        .ok()
        .map(|value| value.trim().to_owned())
}

fn read_limited(mut reader: impl std::io::Read, limit: usize) -> Option<(Vec<u8>, bool)> {
    let mut output = Vec::new();
    let mut overflow = false;
    let mut buffer = [0u8; 1024];
    loop {
        let read = reader.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..read.min(remaining)]);
        overflow |= read > remaining;
    }
    Some((output, overflow))
}

fn wait_child(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + REPORT_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) | Err(_) => {
                crate::harness::process::terminate_process_group(
                    child.id(),
                    Duration::from_millis(100),
                );
                let _ = child.kill();
                return child.wait().ok();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_requires_herdr_zero_nine_two() {
        assert!(!supports_resume(parse_version("herdr 0.9.1").as_ref()));
        assert!(supports_resume(parse_version("herdr 0.9.2").as_ref()));
        assert!(supports_resume(parse_version("herdr 1.0.0").as_ref()));
        assert!(!supports_resume(
            parse_version("Herdr development build").as_ref()
        ));
    }

    #[test]
    fn blocked_state_overrides_working_and_nested_prompts() {
        let mut state = Machine::default();
        state.apply(Event::Busy);
        assert_eq!(state.visible(), PaneState::Working);
        state.apply(Event::Blocked);
        state.apply(Event::Blocked);
        state.apply(Event::Unblocked);
        assert_eq!(state.visible(), PaneState::Blocked);
        state.apply(Event::Unblocked);
        assert_eq!(state.visible(), PaneState::Working);
        state.apply(Event::Settled);
        assert_eq!(state.visible(), PaneState::Idle);
    }

    #[test]
    fn reports_use_typo_identity_and_only_safe_persisted_session_values() {
        let args = report_args("workspace:1", PaneState::Blocked, 42, Some("abc-123"), true);
        assert_eq!(
            args,
            [
                "pane",
                "report-agent",
                "workspace:1",
                "--source",
                "typo",
                "--agent",
                "typo",
                "--state",
                "blocked",
                "--seq",
                "42",
                "--message",
                "waiting for a decision",
                "--agent-session-id",
                "abc-123",
                "--",
                "typo",
                "--session",
                "abc-123",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
        );
        let unsafe_session = report_args(
            "workspace:1",
            PaneState::Idle,
            43,
            Some("token=private"),
            true,
        );
        assert!(!unsafe_session.iter().any(|arg| arg.contains("private")));
        let old_herdr = report_args(
            "workspace:1",
            PaneState::Working,
            44,
            Some("abc-123"),
            false,
        );
        assert!(
            !old_herdr
                .iter()
                .any(|arg| arg == "--" || arg == "--session")
        );
    }
}
