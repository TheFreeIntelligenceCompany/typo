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
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_OUTPUT_LINES: usize = 2000;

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
    pid: u32,
    status: ShellStatus,
    started_at: Instant,
    finished_at: Option<Instant>,
    lines: VecDeque<String>,
    total_lines: usize,
}

impl ShellInner {
    fn push_line(&mut self, line: String) {
        let cleaned = strip_control(&line);
        if self.lines.len() >= MAX_OUTPUT_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(cleaned);
        self.total_lines = self.total_lines.saturating_add(1);
    }

    fn snapshot(&self) -> ShellSnapshot {
        ShellSnapshot {
            id: self.id.clone(),
            label: self.label.clone(),
            command: self.command.clone(),
            cwd: self.cwd.clone(),
            status: self.status.clone(),
            started_at: self.started_at,
            finished_at: self.finished_at,
            output_lines: self.lines.iter().cloned().collect(),
            total_lines: self.total_lines,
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
        "Background shell".to_owned()
    } else {
        out
    }
}

fn strip_control(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            } else if matches!(chars.peek(), Some(']')) {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && matches!(chars.peek(), Some('\\')) {
                        chars.next();
                        break;
                    }
                }
            }
            continue;
        }
        if ch == '\r' {
            continue;
        }
        if (ch as u32) < 0x20 && ch != '\t' {
            continue;
        }
        out.push(ch);
    }
    out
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
        let script = shell.prefixed(command);
        let mut cmd = if powershell {
            let mut c = Command::new("pwsh");
            c.args(["-NoLogo", "-NoProfile", "-Command", script.as_ref()]);
            c
        } else {
            let prog = shell
                .shell_path()
                .filter(|s| !s.is_empty())
                .unwrap_or(if cfg!(windows) { "bash" } else { "/bin/sh" });
            let mut c = Command::new(prog);
            c.args(["-c", script.as_ref()]);
            c
        };

        cmd.current_dir(&shell.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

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

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn background shell: {e}"))?;
        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let id_num = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("sh-{id_num}");
        let resolved_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| default_label(command));

        let inner = Arc::new(Mutex::new(ShellInner {
            id: id.clone(),
            label: resolved_label,
            command: command.to_owned(),
            cwd: shell.cwd.clone(),
            pid,
            status: ShellStatus::Running,
            started_at: Instant::now(),
            finished_at: None,
            lines: VecDeque::new(),
            total_lines: 0,
        }));
        let child_arc = Arc::new(Mutex::new(Some(child)));

        let snap = inner.lock().unwrap().snapshot();

        if let Some(out) = stdout {
            let inner_clone = Arc::clone(&inner);
            let _ = std::thread::Builder::new()
                .name(format!("bg-shell-out-{id_num}"))
                .spawn(move || {
                    let reader = BufReader::new(out);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Ok(mut st) = inner_clone.lock() {
                            st.push_line(line);
                        }
                    }
                });
        }
        if let Some(err) = stderr {
            let inner_clone = Arc::clone(&inner);
            let _ = std::thread::Builder::new()
                .name(format!("bg-shell-err-{id_num}"))
                .spawn(move || {
                    let reader = BufReader::new(err);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Ok(mut st) = inner_clone.lock() {
                            st.push_line(line);
                        }
                    }
                });
        }

        // Waiter thread polls child exit without holding the child lock continuously,
        // so `stop()` can terminate the process group immediately.
        let waiter_inner = Arc::clone(&inner);
        let waiter_child = Arc::clone(&child_arc);
        let _ = std::thread::Builder::new()
            .name(format!("bg-shell-wait-{id_num}"))
            .spawn(move || {
                loop {
                    let done = {
                        let Ok(mut guard) = waiter_child.lock() else {
                            break;
                        };
                        match guard.as_mut() {
                            Some(child) => match child.try_wait() {
                                Ok(Some(status)) => {
                                    *guard = None;
                                    Some(Ok(status.code().unwrap_or(-1)))
                                }
                                Ok(None) => None,
                                Err(e) => {
                                    *guard = None;
                                    Some(Err(e.to_string()))
                                }
                            },
                            None => break,
                        }
                    };
                    if let Some(res) = done {
                        if let Ok(mut st) = waiter_inner.lock() {
                            if st.status.is_running() {
                                st.status = match res {
                                    Ok(code) => ShellStatus::Exited(code),
                                    Err(e) => ShellStatus::Failed(e),
                                };
                            }
                            st.finished_at.get_or_insert_with(Instant::now);
                        }
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            });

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
        let pid = {
            let mut st = inner.lock().map_err(|_| "Shell state poisoned")?;
            if !st.status.is_running() {
                return Ok(false);
            }
            st.status = ShellStatus::Stopped;
            st.finished_at = Some(Instant::now());
            st.pid
        };

        #[cfg(unix)]
        if let Some(pgid) = rustix::process::Pid::from_raw(pid as i32) {
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::TERM);
            std::thread::sleep(Duration::from_millis(50));
            let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
        }

        if let Ok(mut guard) = child_arc.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(true)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_runtime_formats_seconds_minutes_and_hours() {
        assert_eq!(format_runtime(Duration::from_secs(10)), "10s");
        assert_eq!(format_runtime(Duration::from_secs(441)), "7m 21s");
        assert_eq!(format_runtime(Duration::from_secs(3840)), "1h 04m");
    }

    #[test]
    fn strip_control_removes_ansi_csi_and_cr() {
        assert_eq!(strip_control("\x1b[32mhello\x1b[0m\r"), "hello");
    }
}
