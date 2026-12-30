//! Background shell process manager (`tokio`-free, `unsafe`-free).
//!
//! Spawns long-running shell commands in their own process group, streams
//! stdout/stderr into a bounded line ring buffer on background OS threads,
//! tracks live runtime & exit status, and reaps process groups cleanly on stop.

use crate::Error;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_OUTPUT_LINES: usize = 2000;
/// The most kept of one line; what comes before its last bytes is counted and dropped.
const MAX_LINE_BYTES: usize = 16 * 1024;
/// The most kept of one shell's output, oldest lines first to go.
const MAX_BUFFER_BYTES: usize = 1024 * 1024;
/// The most output one `status` or `wait` result carries, as for `bash`.
const MAX_RETURN_BYTES: usize = 50 * 1024;

/// Lifecycle state of a background shell task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellStatus {
    Running,
    Exited(i32),
    Stopped,
    Failed(String),
}

impl ShellStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Running => "running".to_owned(),
            Self::Exited(0) => "done (exit 0)".to_owned(),
            Self::Exited(code) => format!("exited ({code})"),
            Self::Stopped => "stopped".to_owned(),
            Self::Failed(err) => format!("failed ({err})"),
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

/// Point-in-time snapshot of a background shell for TUI rendering and tools.
#[derive(Debug, Clone)]
pub struct ShellSnapshot {
    pub id: String,
    pub label: String,
    pub command: String,
    pub cwd: PathBuf,
    pub status: ShellStatus,
    pub started_at: Instant,
    pub finished_at: Option<Instant>,
    pub output_lines: Vec<String>,
    pub total_lines: usize,
}

impl ShellSnapshot {
    pub fn elapsed(&self) -> Duration {
        self.finished_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.started_at)
    }
}

struct ShellInner {
    id: String,
    label: String,
    command: String,
    cwd: PathBuf,
    status: ShellStatus,
    started_at: Instant,
    finished_at: Option<Instant>,
    lines: VecDeque<String>,
    /// Bytes held in `lines`.
    held_bytes: usize,
    total_lines: usize,
    /// The line being written, not yet ended.
    partial: String,
    /// The idle prompt has said it ended.
    announced: bool,
}

impl ShellInner {
    fn push_line(&mut self, line: String) {
        // ponytail: one unfinished line for stdout and stderr; one each if they ever mix badly.
        self.partial.clear();
        let cleaned = clean_line(&line);
        self.held_bytes += cleaned.len();
        self.lines.push_back(cleaned);
        while self.lines.len() > MAX_OUTPUT_LINES || self.held_bytes > MAX_BUFFER_BYTES {
            let Some(oldest) = self.lines.pop_front() else { break };
            self.held_bytes -= oldest.len();
        }
        self.total_lines = self.total_lines.saturating_add(1);
    }

    fn snapshot(&self) -> ShellSnapshot {
        let partial = (!self.partial.is_empty()).then(|| self.partial.clone());
        let total_lines = self.total_lines.saturating_add(usize::from(partial.is_some()));
        ShellSnapshot {
            id: self.id.clone(),
            label: self.label.clone(),
            command: self.command.clone(),
            cwd: self.cwd.clone(),
            status: self.status.clone(),
            started_at: self.started_at,
            finished_at: self.finished_at,
            output_lines: self.lines.iter().cloned().chain(partial).collect(),
            total_lines,
        }
    }
}

struct ShellEntry {
    inner: Arc<Mutex<ShellInner>>,
    child: Arc<Mutex<Option<Child>>>,
}

/// Process-wide registry of background shell tasks.
pub struct BackgroundShellManager {
    next_id: AtomicU64,
    entries: Mutex<Vec<ShellEntry>>,
}

static MANAGER: OnceLock<BackgroundShellManager> = OnceLock::new();

pub fn manager() -> &'static BackgroundShellManager {
    MANAGER.get_or_init(|| BackgroundShellManager {
        next_id: AtomicU64::new(1),
        entries: Mutex::new(Vec::new()),
    })
}

/// Format an elapsed duration cleanly (`10s`, `7m 21s`, `1h 04m`).
pub fn format_runtime(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

/// `sh-1` is the id; people read `background command 1`.
pub(crate) fn number(id: &str) -> &str {
    id.strip_prefix("sh-").unwrap_or(id)
}

fn default_label(command: &str) -> String {
    let first_line = command.lines().next().unwrap_or(command).trim();
    let mut out = String::new();
    for ch in first_line.chars().take(48) {
        out.push(ch);
    }
    if first_line.chars().count() > 48 {
        out.push('…');
    }
    if out.is_empty() {
        "Background command".to_owned()
    } else {
        out
    }
}

fn strip_control(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        // A sequence starts with ESC and a byte, or with the single C1 form of the pair.
        let introducer = match ch {
            // DCS, SOS, PM and APC carry a string, as OSC does.
            '\x1b' => match chars.next_if(|c| matches!(c, '[' | ']' | 'P' | 'X' | '^' | '_')) {
                Some('[') => Some('['),
                Some(_) => Some(']'),
                None => {
                    // A short sequence such as `ESC =` or `ESC ( B`.
                    while chars.next_if(|c| (' '..='/').contains(c)).is_some() {}
                    chars.next_if(|c| ('0'..='~').contains(c));
                    None
                }
            },
            '\u{9b}' => Some('['),
            '\u{90}' | '\u{98}' | '\u{9d}'..='\u{9f}' => Some(']'),
            _ => None,
        };
        match introducer {
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(_) => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || c == '\u{9c}' {
                        break;
                    }
                    if c == '\x1b' && matches!(chars.peek(), Some('\\')) {
                        chars.next();
                        break;
                    }
                }
            }
            None if ch == '\t' || !ch.is_control() => out.push(ch),
            None => {}
        }
    }
    out
}

/// A line of output as a terminal would show it, without its control codes.
fn clean_line(line: &str) -> String {
    strip_control(crate::shell::fold_cr(line).trim_end_matches('\r'))
}

/// Split the pipe into lines, holding at most about two `MAX_LINE_BYTES` of one.
///
/// Bytes, not `BufRead::lines()`: stopping at the first byte that is not UTF-8 would
/// close the pipe and kill the command with SIGPIPE at its next write.
fn read_lines(pipe: impl std::io::Read, mut push: impl FnMut(String), mut unfinished: impl FnMut(&[u8])) {
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::new();
    let mut cut = 0;
    loop {
        let chunk = match reader.fill_buf() {
            Ok(chunk) if !chunk.is_empty() => chunk,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            _ => break,
        };
        let newline = chunk.iter().position(|&byte| byte == b'\n');
        let end = newline.unwrap_or(chunk.len());
        line.extend_from_slice(&chunk[..end]);
        reader.consume(newline.map_or(end, |at| at + 1));
        if line.len() > 2 * MAX_LINE_BYTES {
            cut += line.len() - MAX_LINE_BYTES;
            line.drain(..line.len() - MAX_LINE_BYTES);
        }
        if newline.is_some() {
            push(take_line(&mut line, &mut cut));
        } else {
            unfinished(&line[line.len().saturating_sub(MAX_LINE_BYTES)..]);
        }
    }
    if !line.is_empty() {
        push(take_line(&mut line, &mut cut));
    }
}

/// The last `MAX_LINE_BYTES` of a line as text, noting how much came before.
fn take_line(line: &mut Vec<u8>, cut: &mut usize) -> String {
    let mut start = line.len().saturating_sub(MAX_LINE_BYTES);
    // Do not begin inside a UTF-8 character.
    let limit = (start + 3).min(line.len());
    while (start > 0 || *cut > 0) && start < limit && line[start] & 0xc0 == 0x80 {
        start += 1;
    }
    let text = String::from_utf8_lossy(&line[start..]);
    let dropped = *cut + start;
    let text = if dropped == 0 { text.into_owned() } else { format!("[… {dropped} bytes cut] {text}") };
    line.clear();
    *cut = 0;
    text
}

fn spawn_output_reader<R: std::io::Read + Send + 'static>(
    pipe: R,
    inner: Arc<Mutex<ShellInner>>,
    active_readers: Arc<AtomicUsize>,
    name: String,
) {
    active_readers.fetch_add(1, Ordering::AcqRel);
    let reader_count = Arc::clone(&active_readers);
    if std::thread::Builder::new()
        .name(name)
        .spawn(move || {
            read_lines(
                pipe,
                |line| {
                    if let Ok(mut st) = inner.lock() {
                        st.push_line(line);
                    }
                },
                |line| {
                    if let Ok(mut st) = inner.lock() {
                        st.partial = clean_line(&String::from_utf8_lossy(line));
                    }
                },
            );
            reader_count.fetch_sub(1, Ordering::AcqRel);
        })
        .is_err()
    {
        active_readers.fetch_sub(1, Ordering::AcqRel);
    }
}

fn wait_for_output_readers(active_readers: &AtomicUsize) {
    // Closed child pipes normally drain immediately. A short bound prevents a
    // detached descendant that inherited stdout/stderr from holding the job open.
    let deadline = Instant::now() + Duration::from_millis(300);
    while active_readers.load(Ordering::Acquire) != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn finish_shell(inner: &Arc<Mutex<ShellInner>>, status: ShellStatus, cue: crate::sound::Cue) {
    let mut should_play = false;
    if let Ok(mut st) = inner.lock() {
        if st.status.is_running() {
            st.status = status;
            should_play = true;
        }
        st.finished_at.get_or_insert_with(Instant::now);
    }
    if should_play {
        crate::sound::play(cue);
    }
}

fn terminate_process_group(pid: u32) {
    if pid <= 1 || pid > i32::MAX as u32 {
        return;
    }
    #[cfg(unix)]
    if let Some(pgid) = rustix::process::Pid::from_raw(pid as i32) {
        let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::TERM);
        std::thread::sleep(Duration::from_millis(50));
        let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn take_child(child: &Arc<Mutex<Option<Child>>>) -> Option<Child> {
    child
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
}

fn terminate_owned_child(mut child: Child) {
    // The caller owns the unreaped handle, so this PID cannot have been
    // reaped and reused by a competing stop/wait path before group signalling.
    terminate_process_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

impl BackgroundShellManager {
    /// Spawn a command in the background and return its initial snapshot.
    pub fn spawn(
        &self,
        powershell: bool,
        shell: &crate::shell::Settings,
        command: &str,
        label: Option<&str>,
    ) -> Result<ShellSnapshot, Error> {
        self.spawn_with_timeout(powershell, shell, command, label, None)
    }

    /// Spawn a command with an optional per-job timeout in seconds.
    pub fn spawn_with_timeout(
        &self,
        powershell: bool,
        shell: &crate::shell::Settings,
        command: &str,
        label: Option<&str>,
        timeout: Option<f64>,
    ) -> Result<ShellSnapshot, Error> {
        const MAX_TIMEOUT_MS: f64 = 2_147_483_647.0;
        let timeout = match timeout {
            None => None,
            Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
                let millis = seconds * 1000.0;
                if millis > MAX_TIMEOUT_MS {
                    return Err("Invalid timeout: maximum is 2147483.647 seconds".into());
                }
                Some(Duration::from_millis(millis.ceil().max(1.0) as u64))
            }
            Some(_) => {
                return Err("Invalid timeout: must be a finite number of seconds".into());
            }
        };
        // The same shell, environment and PATH as a foreground command.
        let script = shell.prefixed(command);
        let mut cmd = if powershell {
            let mut c = crate::process_env::command("pwsh");
            c.args(["-NoLogo", "-NoProfile", "-Command", script.as_ref()]);
            c
        } else {
            let mut c = crate::process_env::command(shell.executable()?);
            c.args(["-c", script.as_ref()]);
            c
        };

        if !shell.cwd.as_os_str().is_empty() {
            if !shell.cwd.exists() {
                return Err(format!(
                    "Working directory does not exist: {}\nCannot execute {} commands.",
                    shell.cwd.display(),
                    if powershell { "PowerShell" } else { "bash" }
                )
                .into());
            }
            cmd.current_dir(&shell.cwd);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        // As for a command in the foreground: nobody can type in the editor.
        cmd.env("GIT_EDITOR", "true");
        for (k, v) in &shell.session_env {
            match v {
                Some(val) => {
                    cmd.env(k, val);
                }
                None => {
                    cmd.env_remove(k);
                }
            }
        }
        crate::shell::scrub_internal_shell_env(&mut cmd);
        cmd.env("PATH", crate::shell::tool_path()?);

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn background shell: {e}"))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let id_num = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("sh-{id_num}");
        let resolved_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| default_label(command));
        // The model wrote it, and it is printed.
        let resolved_label = strip_control(&resolved_label);

        let inner = Arc::new(Mutex::new(ShellInner {
            id: id.clone(),
            label: resolved_label,
            command: command.to_owned(),
            cwd: shell.cwd.clone(),
            status: ShellStatus::Running,
            started_at: Instant::now(),
            finished_at: None,
            lines: VecDeque::new(),
            held_bytes: 0,
            total_lines: 0,
            partial: String::new(),
            announced: false,
        }));
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let active_readers = Arc::new(AtomicUsize::new(0));

        let snap = inner.lock().unwrap().snapshot();

        if let Some(out) = stdout {
            spawn_output_reader(
                out,
                Arc::clone(&inner),
                Arc::clone(&active_readers),
                format!("bg-shell-out-{id_num}"),
            );
        }
        if let Some(err) = stderr {
            spawn_output_reader(
                err,
                Arc::clone(&inner),
                Arc::clone(&active_readers),
                format!("bg-shell-err-{id_num}"),
            );
        }

        // Waiter thread polls child exit without holding the child lock continuously,
        // so `stop()` can terminate the process group immediately.
        let waiter_inner = Arc::clone(&inner);
        let waiter_child = Arc::clone(&child_arc);
        let waiter_readers = Arc::clone(&active_readers);
        let waiter_timeout = timeout;
        let waiter_result = std::thread::Builder::new()
            .name(format!("bg-shell-wait-{id_num}"))
            .spawn(move || {
                loop {
                    let done = {
                        let mut guard = waiter_child
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        let Some(child) = guard.as_mut() else { break };
                        // While something still holds the output of a shell that has
                        // exited, leave it unreaped: its PID stays reserved, so `stop`
                        // can still kill the whole group. (Linux and macOS; elsewhere
                        // the check itself reaps and the job ends with its shell.)
                        let held = cfg!(any(target_os = "linux", target_os = "macos"))
                            && waiter_readers.load(Ordering::Acquire) != 0;
                        match crate::shell::shell_exited(child) {
                            Ok(exited) if !exited || held => None,
                            exited => {
                                let status = exited.and_then(|_| child.wait());
                                *guard = None;
                                Some(status.map(|s| crate::shell::shell_exit_code(s) as i32).map_err(|e| e.to_string()))
                            }
                        }
                    };
                    if let Some(res) = done {
                        wait_for_output_readers(&waiter_readers);
                        let (status, cue) = match res {
                            Ok(0) => (ShellStatus::Exited(0), crate::sound::Cue::Release),
                            Ok(code) => (ShellStatus::Exited(code), crate::sound::Cue::Error),
                            Err(e) => (ShellStatus::Failed(e), crate::sound::Cue::Error),
                        };
                        finish_shell(&waiter_inner, status, cue);
                        break;
                    }
                    let timed_out = waiter_timeout.is_some_and(|timeout| {
                        waiter_inner.lock().is_ok_and(|st| {
                            st.status.is_running() && st.started_at.elapsed() >= timeout
                        })
                    });
                    let wants_terminal = waiter_child
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .as_ref()
                        .is_some_and(crate::shell::wants_terminal);
                    if timed_out || wants_terminal {
                        let Some(child) = take_child(&waiter_child) else {
                            break;
                        };
                        terminate_owned_child(child);
                        wait_for_output_readers(&waiter_readers);
                        finish_shell(
                            &waiter_inner,
                            ShellStatus::Failed(match waiter_timeout {
                                Some(timeout) if !wants_terminal => format!("timed out after {:.3}s", timeout.as_secs_f64()),
                                _ => crate::shell::WANTED_TERMINAL.to_owned(),
                            }),
                            crate::sound::Cue::Error,
                        );
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            });
        if let Err(error) = waiter_result {
            if let Some(child) = take_child(&child_arc) {
                terminate_owned_child(child);
            }
            wait_for_output_readers(&active_readers);
            finish_shell(
                &inner,
                ShellStatus::Failed(format!("could not start shell waiter: {error}")),
                crate::sound::Cue::Error,
            );
        }

        if let Ok(mut entries) = self.entries.lock() {
            entries.push(ShellEntry {
                inner,
                child: child_arc,
            });
        }

        Ok(snap)
    }

    /// Return snapshots of all background shells (newest first).
    pub fn list(&self) -> Vec<ShellSnapshot> {
        let Ok(entries) = self.entries.lock() else {
            return Vec::new();
        };
        entries
            .iter()
            .rev()
            .filter_map(|e| e.inner.lock().ok().map(|st| st.snapshot()))
            .collect()
    }

    /// Count currently running background shells.
    pub fn running_count(&self) -> usize {
        let Ok(entries) = self.entries.lock() else {
            return 0;
        };
        entries
            .iter()
            .filter(|e| e.inner.lock().is_ok_and(|st| st.status.is_running()))
            .count()
    }

    /// Look up one background shell by ID.
    pub fn get(&self, id: &str) -> Option<ShellSnapshot> {
        let entries = self.entries.lock().ok()?;
        entries.iter().find_map(|e| {
            let st = e.inner.lock().ok()?;
            (st.id == id).then(|| st.snapshot())
        })
    }

    /// Drop finished (non-running) shells from the registry and return their ids.
    /// Running jobs keep their entries — no process is signalled and nothing
    /// on disk is touched; this only prunes the in-memory list (Freepi
    /// `BgShellManager.clearFinished`).
    pub fn clear_finished(&self) -> Vec<String> {
        let Ok(mut entries) = self.entries.lock() else {
            return Vec::new();
        };
        let mut removed = Vec::new();
        entries.retain(|e| match e.inner.lock() {
            Ok(st) if st.status.is_running() => true,
            Ok(st) => {
                removed.push(st.id.clone());
                false
            }
            // Cannot read the state: keep the entry rather than risk orphaning
            // a still-live process.
            Err(_) => true,
        });
        removed
    }

    /// Stop a running background shell by ID, terminating its entire process group.
    pub fn stop(&self, id: &str) -> Result<bool, Error> {
        let target = {
            let entries = self.entries.lock().map_err(|_| "Shell registry poisoned")?;
            entries
                .iter()
                .find(|e| e.inner.lock().is_ok_and(|st| st.id == id))
                .map(|e| (Arc::clone(&e.inner), Arc::clone(&e.child)))
        };
        let Some((inner, child_arc)) = target else {
            return Ok(false);
        };
        let Some(mut child) = take_child(&child_arc) else {
            return Ok(false);
        };
        let should_stop = {
            let mut st = match inner.lock() {
                Ok(st) => st,
                Err(_) => {
                    terminate_owned_child(child);
                    return Err("Shell state poisoned".into());
                }
            };
            if !st.status.is_running() {
                false
            } else {
                st.status = ShellStatus::Stopped;
                st.finished_at = Some(Instant::now());
                true
            }
        };
        if !should_stop {
            let _ = child.wait();
            return Ok(false);
        }
        terminate_owned_child(child);
        Ok(true)
    }

    /// Once per shell that ended on its own: what to tell a user at the prompt.
    pub(crate) fn take_finished_notice(&self) -> Option<String> {
        let entries = self.entries.lock().ok()?;
        for entry in entries.iter() {
            let Ok(mut shell) = entry.inner.lock() else {
                continue;
            };
            // `finished_at` is set once the output readers are done.
            if shell.announced || shell.status.is_running() || shell.finished_at.is_none() {
                continue;
            }
            shell.announced = true;
            // The user stopped it; there is nothing to announce.
            if shell.status == ShellStatus::Stopped {
                continue;
            }
            let last = shell.lines.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty());
            let last = last.map_or_else(|| " · no output".to_owned(), |l| format!(" · {l}"));
            return Some(format!(
                "Background command {} ({}) finished: {}{last}",
                number(&shell.id),
                shell.label,
                shell.status.label()
            ));
        }
        None
    }

    /// `stop_all` for a run that is ending with nobody at a screen: says which commands
    /// it stopped, on stderr. A closed stderr is ignored.
    pub(crate) fn stop_all_reporting(&self) {
        use std::io::Write as _;
        let running: Vec<_> = self.list().into_iter().filter(|s| s.status.is_running()).collect();
        self.stop_all();
        for shell in running.iter().rev() {
            let _ = writeln!(
                std::io::stderr(),
                "Stopped background command {} ({}) because typo is exiting.",
                number(&shell.id),
                shell.label
            );
        }
    }

    /// Stop all running background shells (called on shutdown).
    pub fn stop_all(&self) {
        let ids: Vec<String> = self
            .list()
            .into_iter()
            .filter(|s| s.status.is_running())
            .map(|s| s.id)
            .collect();
        for id in ids {
            let _ = self.stop(&id);
        }
    }
}

pub(crate) const TOOL_NAME: &str = "background_shell";

pub(crate) fn tool_definition() -> json::JsonValue {
    json::object! {
        "type": "function",
        "function": {
            "name": TOOL_NAME,
            "description": "Run a long-running shell command in the background without blocking (e.g. builds, test suites, dev servers), or inspect, wait for, and stop running background shells. The user sees live progress in the footer and `/shells`.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["start", "list", "status", "wait", "stop"],
                        "description": "`start`: launch `command` in background and return immediately; `list`: list all background shells; `status`: show status and recent output tail for `id`; `wait`: wait up to `timeout_secs` for `id` to finish; `stop`: terminate `id`."
                    },
                    "command": {
                        "type": "string",
                        "description": "Shell command to run (required when `action` is `start`)."
                    },
                    "label": {
                        "type": "string",
                        "description": "Short human-readable label shown in the footer and `/shells` (optional for `start`)."
                    },
                    "id": {
                        "type": "string",
                        "description": "Background shell ID returned by `start`, e.g. `sh-1` (required for `status`, `wait`, `stop`)."
                    },
                    "tail_lines": {
                        "type": "integer",
                        "description": "Number of recent output lines to return for `status` or `wait` (default: 40, max: 200)."
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "description": "Max seconds to wait when `action` is `wait` (default: 60, max: 600)."
                    }
                },
                "required": ["action"]
            }
        }
    }
}

fn format_snapshot_detail(snap: &ShellSnapshot, tail_lines: usize) -> String {
    let cap = tail_lines.clamp(1, 200);
    let runtime = format_runtime(snap.elapsed());
    let start = snap.output_lines.len().saturating_sub(cap);
    let mut tail = if snap.output_lines.is_empty() {
        "(no output yet)".to_owned()
    } else {
        snap.output_lines[start..].join("\n")
    };
    let mut shown = snap.output_lines.len().saturating_sub(start);
    if tail.len() > MAX_RETURN_BYTES {
        let mut from = tail.len() - MAX_RETURN_BYTES;
        while !tail.is_char_boundary(from) {
            from += 1;
        }
        // Start at a whole line unless the last line alone is too long.
        if let Some(newline) = tail[from..].find('\n') {
            from += newline + 1;
        }
        tail.drain(..from);
        shown = tail.split('\n').count();
        tail.insert_str(0, "[Output cut to the last 50.0KB]\n");
    }
    format!(
        "Shell {} ({}) — status: {} · elapsed: {} · total lines: {}\nCommand: {}\n\nLast {} line(s):\n{}",
        snap.id,
        snap.label,
        snap.status.label(),
        runtime,
        snap.total_lines,
        snap.command,
        shown,
        tail
    )
}

pub(crate) fn execute_tool(
    args: &json::JsonValue,
    shell: &crate::shell::Settings,
    cancel: &crate::provider::Cancellation,
) -> Result<json::JsonValue, Error> {
    let action = args["action"]
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    let mgr = manager();

    match action.as_str() {
        "start" => {
            let command = args["command"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("background_shell(action: \"start\") requires a non-empty `command`")?;
            let use_powershell = cfg!(windows);
            let snap = mgr.spawn(use_powershell, shell, command, args["label"].as_str())?;
            let msg = format!(
                "Started background command {} ({}) — status: running. The user can inspect it with /shells.\n(Note for the assistant only, do not repeat it: carry on with other work; this tool's status, wait and stop actions take id {}.)",
                snap.id, snap.label, snap.id
            );
            Ok(json::object! {
                isError: false,
                content: [{ "type": "text", text: msg.as_str() }],
                details: { shellId: snap.id.as_str(), label: snap.label.as_str(), status: "running" }
            })
        }
        "list" => {
            let items = mgr.list();
            let text = if items.is_empty() {
                "No background commands have been started in this session.".to_owned()
            } else {
                let mut out = format!("Background commands ({}):\n", items.len());
                for s in &items {
                    out.push_str(&format!(
                        "- {} [{}] {} ({}) · {} lines — {}\n",
                        s.id,
                        s.status.label(),
                        s.label,
                        format_runtime(s.elapsed()),
                        s.total_lines,
                        s.command
                    ));
                }
                out
            };
            Ok(json::object! {
                isError: false,
                content: [{ "type": "text", text: text.as_str() }],
                details: { count: items.len() }
            })
        }
        "status" => {
            let id = args["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("background_shell(action: \"status\") requires `id`")?;
            let tail_lines = args["tail_lines"].as_usize().unwrap_or(40);
            let snap = mgr
                .get(id)
                .ok_or_else(|| format!("Background command `{id}` not found."))?;
            let text = format_snapshot_detail(&snap, tail_lines);
            Ok(json::object! {
                isError: false,
                content: [{ "type": "text", text: text.as_str() }],
                details: { shellId: snap.id.as_str(), status: snap.status.label() }
            })
        }
        "wait" => {
            let id = args["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("background_shell(action: \"wait\") requires `id`")?;
            let tail_lines = args["tail_lines"].as_usize().unwrap_or(60);
            let timeout_secs = args["timeout_secs"].as_u64().unwrap_or(60).clamp(1, 600);
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            loop {
                let snap = mgr
                    .get(id)
                    .ok_or_else(|| format!("Background command `{id}` not found."))?;
                if !snap.status.is_running() || Instant::now() >= deadline || cancel.aborted() {
                    let note = if snap.status.is_running() && cancel.aborted() {
                        "\n(Wait cancelled — shell is still running in the background.)"
                    } else if snap.status.is_running() {
                        "\n(Wait timed out — shell is still running in the background.)"
                    } else {
                        ""
                    };
                    let text = format!("{}{note}", format_snapshot_detail(&snap, tail_lines));
                    return Ok(json::object! {
                        isError: false,
                        content: [{ "type": "text", text: text.as_str() }],
                        details: { shellId: snap.id.as_str(), status: snap.status.label() }
                    });
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        "stop" => {
            let id = args["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("background_shell(action: \"stop\") requires `id`")?;
            let stopped = mgr.stop(id)?;
            let text = if stopped {
                format!("Stopped background command {id}.")
            } else {
                format!("Background command {id} was not running.")
            };
            Ok(json::object! {
                isError: false,
                content: [{ "type": "text", text: text.as_str() }],
                details: { shellId: id, stopped: stopped }
            })
        }
        other => Err(format!(
            "Unknown background_shell action `{other}` (expected start, list, status, wait, or stop)"
        )
        .into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_working_directory_is_named() {
        let manager = BackgroundShellManager { next_id: AtomicU64::new(1), entries: Mutex::new(Vec::new()) };
        let gone = std::env::temp_dir().join("typo-no-such-folder");
        let shell = crate::shell::test_settings(gone.clone(), None, None, Vec::new());
        let error = manager.spawn(false, &shell, "true", None).err().unwrap().to_string();
        assert!(error.contains(&*gone.to_string_lossy()), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_killed_by_a_signal_reports_it() {
        let manager = BackgroundShellManager { next_id: AtomicU64::new(1), entries: Mutex::new(Vec::new()) };
        let shell = crate::shell::test_settings(std::env::current_dir().unwrap(), None, None, Vec::new());
        let id = manager.spawn(false, &shell, "kill -9 $$", None).unwrap().id;
        let deadline = Instant::now() + Duration::from_secs(10);
        while manager.get(&id).unwrap().status.is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(manager.get(&id).unwrap().status, ShellStatus::Exited(137)));
    }

    #[test]
    fn strip_control_removes_short_and_string_sequences() {
        assert_eq!(strip_control("a\x1b(Bb\x1b[mc \x1b=d \x1b7e \x1bPq#data\x1b\\f"), "abc d e f");
    }

    #[test]
    fn an_unfinished_progress_line_is_visible() {
        let mut seen = String::new();
        read_lines(&b"\rgot 10%\rgot 50%"[..], |_| {}, |line| seen = clean_line(&String::from_utf8_lossy(line)));
        assert_eq!(seen, "got 50%");
    }

    #[test]
    fn a_long_line_is_cut_between_characters() {
        // Lengths around the cut, so the front of the line is dropped at every offset.
        for count in [13333, 10923, 16000, 20000] {
            let text = "€".repeat(count) + "\n";
            let mut lines = Vec::new();
            read_lines(text.as_bytes(), |line| lines.push(line), |_| {});
            assert!(lines.len() == 1 && !lines[0].contains('\u{fffd}'), "{count}: {:.60}", lines[0]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn timeout_reaps_only_its_process_and_keeps_final_output() {
        let manager = BackgroundShellManager {
            next_id: AtomicU64::new(1),
            entries: Mutex::new(Vec::new()),
        };
        let shell =
            crate::shell::test_settings(std::env::current_dir().unwrap(), None, None, Vec::new());
        let timed = manager
            .spawn_with_timeout(
                false,
                &shell,
                "printf 'timeout-marker\\n'; sleep 5",
                Some("timeout target"),
                Some(0.12),
            )
            .unwrap();
        let sibling = manager
            .spawn(false, &shell, "sleep 5", Some("unrelated job"))
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let timed_snapshot = loop {
            let snapshot = manager.get(&timed.id).unwrap();
            if !snapshot.status.is_running() || Instant::now() >= deadline {
                break snapshot;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let sibling_snapshot = manager.get(&sibling.id).unwrap();
        manager.stop_all();

        assert!(matches!(
            timed_snapshot.status,
            ShellStatus::Failed(ref reason) if reason.contains("timed out")
        ));
        assert!(
            timed_snapshot
                .output_lines
                .iter()
                .any(|line| line == "timeout-marker")
        );
        assert!(sibling_snapshot.status.is_running());
    }

    #[cfg(unix)]
    #[test]
    fn background_shell_hides_internal_env_from_real_shell_processes() {
        let manager = BackgroundShellManager {
            next_id: AtomicU64::new(1),
            entries: Mutex::new(Vec::new()),
        };
        let shell = crate::shell::internal_env_test_settings();
        let started = manager
            .spawn(
                false,
                &shell,
                crate::shell::INTERNAL_ENV_PROBE_SCRIPT,
                Some("environment isolation regression"),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        let snapshot = loop {
            let snapshot = manager.get(&started.id).unwrap();
            if !snapshot.status.is_running() || Instant::now() >= deadline {
                break snapshot;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        if snapshot.status.is_running() {
            let _ = manager.stop(&started.id);
        }
        assert!(
            matches!(snapshot.status, ShellStatus::Exited(0)),
            "background shell did not exit cleanly"
        );
        assert_eq!(snapshot.output_lines, ["ordinary=visible"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_finished_shell_is_announced_once_with_its_last_line() {
        let mgr = BackgroundShellManager {
            next_id: AtomicU64::new(1),
            entries: Mutex::new(Vec::new()),
        };
        assert_eq!(mgr.take_finished_notice(), None);
        let shell =
            crate::shell::test_settings(std::env::current_dir().unwrap(), None, None, Vec::new());
        mgr.spawn(false, &shell, "echo one; echo two; exit 3", Some("job"))
            .unwrap();
        let notice = loop {
            if let Some(notice) = mgr.take_finished_notice() {
                break notice;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(notice, "Background command 1 (job) finished: exited (3) · two");
        assert_eq!(mgr.take_finished_notice(), None);
    }

    #[cfg(unix)]
    fn private_manager() -> BackgroundShellManager {
        BackgroundShellManager { next_id: AtomicU64::new(1), entries: Mutex::new(Vec::new()) }
    }

    #[cfg(unix)]
    fn finished(manager: &BackgroundShellManager, id: &str) -> ShellSnapshot {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let snapshot = manager.get(id).unwrap();
            if !snapshot.status.is_running() || Instant::now() >= deadline {
                return snapshot;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    fn here() -> crate::shell::Settings {
        crate::shell::test_settings(std::env::current_dir().unwrap(), None, None, Vec::new())
    }

    #[cfg(unix)]
    #[test]
    fn output_that_is_not_utf8_does_not_end_the_reader_or_the_command() {
        let manager = private_manager();
        let script = "printf 'first\\n\\377\\376 bytes\\n'; sleep 0.3; echo second; sleep 0.1; echo last";
        let started = manager.spawn(false, &here(), script, None).unwrap();
        let snapshot = finished(&manager, &started.id);
        assert_eq!(snapshot.status, ShellStatus::Exited(0), "{:?}", snapshot.output_lines);
        assert_eq!(snapshot.output_lines, ["first", "\u{fffd}\u{fffd} bytes", "second", "last"]);
    }

    #[cfg(unix)]
    #[test]
    fn huge_lines_and_huge_output_are_capped_in_memory_and_in_tool_results() {
        let manager = private_manager();
        // One line of 5 MB without a newline, then 200 lines of 20 KB each.
        let script = "head -c 5000000 /dev/zero | tr '\\0' x; echo END; \
                      i=0; while [ $i -lt 200 ]; do head -c 20000 /dev/zero | tr '\\0' y; echo; i=$((i+1)); done; echo done";
        let started = manager.spawn(false, &here(), script, None).unwrap();
        let snapshot = finished(&manager, &started.id);
        assert_eq!(snapshot.status, ShellStatus::Exited(0));
        let longest = snapshot.output_lines.iter().map(String::len).max().unwrap();
        assert!(longest <= 17 * 1024, "a line of {longest} bytes was kept");
        let held: usize = snapshot.output_lines.iter().map(String::len).sum();
        assert!(held <= 1024 * 1024, "{held} bytes were kept");
        assert_eq!(snapshot.output_lines.last().unwrap(), "done");
        assert_eq!(snapshot.total_lines, 202);

        let text = format_snapshot_detail(&snapshot, 200);
        assert!(text.len() < 52 * 1024, "{} bytes returned", text.len());
        assert!(text.contains("[Output cut to the last 50.0KB]"), "{}", &text[..400]);
        assert!(text.ends_with("y\ndone"));

        let one = manager.spawn(false, &here(), "head -c 100000 /dev/zero | tr '\\0' x; echo END", None).unwrap();
        let line = finished(&manager, &one.id).output_lines.remove(0);
        assert!(line.starts_with("[… ") && line.contains(" bytes cut] x") && line.ends_with("xEND"), "{}", &line[..60]);
    }

    #[cfg(unix)]
    #[test]
    fn a_background_command_runs_in_the_same_shell_and_environment_as_a_foreground_one() {
        let manager = private_manager();
        let script = "printf '%s\\n' \"$0\" \"$AI_AGENT\" \"$PATH\"";
        let settings = here();
        let foreground = crate::shell::run(&settings, script, None, &Default::default(), |_| {}).unwrap();
        let started = manager.spawn(false, &settings, script, None).unwrap();
        let snapshot = finished(&manager, &started.id);
        assert_eq!(snapshot.output_lines, foreground["output"].as_str().unwrap().lines().collect::<Vec<_>>());

        // A configured shell is used, and a missing one is named.
        let custom = crate::shell::test_settings(std::env::current_dir().unwrap(), Some("/custom/bash".into()), None, Vec::new());
        let error = manager.spawn(false, &custom, "true", None).unwrap_err();
        assert_eq!(error.to_string(), "Custom shell path not found: /custom/bash");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_shell_that_exits_leaving_children_stays_running_and_can_be_stopped() {
        let alive = |pid: &str| {
            let state = std::process::Command::new("ps").args(["-p", pid, "-o", "stat="]).output().unwrap();
            let state = String::from_utf8_lossy(&state.stdout);
            !state.trim().is_empty() && !state.trim().starts_with('Z')
        };
        let manager = private_manager();
        for stop_all in [false, true] {
            let started = manager.spawn(false, &here(), "sleep 47 & echo $!", None).unwrap();
            // Well past the shell's own exit.
            std::thread::sleep(Duration::from_millis(800));
            let snapshot = manager.get(&started.id).unwrap();
            let pid = snapshot.output_lines[0].clone();
            let running = snapshot.status.is_running();
            if stop_all {
                manager.stop_all();
            } else {
                let _ = manager.stop(&started.id);
            }
            let deadline = Instant::now() + Duration::from_secs(3);
            while alive(&pid) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            let survived = alive(&pid);
            if survived {
                let _ = std::process::Command::new("kill").arg(&pid).status();
            }
            assert!(running, "{:?} while its child still holds the output", snapshot.status);
            assert!(!survived, "the child outlived the stop");
            assert_eq!(manager.get(&started.id).unwrap().status, ShellStatus::Stopped);
        }

        // Once the children close the output, the shell's own exit status is reported.
        let started = manager.spawn(false, &here(), "(sleep 0.6; echo late) & exit 3", None).unwrap();
        std::thread::sleep(Duration::from_millis(450));
        assert!(manager.get(&started.id).unwrap().status.is_running());
        let snapshot = finished(&manager, &started.id);
        assert_eq!(snapshot.status, ShellStatus::Exited(3));
        assert_eq!(snapshot.output_lines, ["late"]);
    }

    #[test]
    fn format_runtime_formats_seconds_minutes_and_hours() {
        assert_eq!(format_runtime(Duration::from_secs(10)), "10s");
        assert_eq!(format_runtime(Duration::from_secs(441)), "7m 21s");
        assert_eq!(format_runtime(Duration::from_secs(3840)), "1h 04m");
    }

    #[test]
    fn strip_control_removes_eight_bit_sequences_too() {
        assert_eq!(
            strip_control("a\u{9d}0;title\u{9c}b\u{9b}2Jc\u{90}dcs\x07d\u{85}e\x7f\tf"),
            "abcde\tf"
        );
    }

    #[test]
    fn strip_control_removes_ansi_csi_and_cr() {
        assert_eq!(strip_control("\x1b[32mhello\x1b[0m\r"), "hello");
    }
}
