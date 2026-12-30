//! Zero-`unsafe` process-group management, RAII `0600` temp files, secret-env
//! scrubbing, and bounded CLI probing for external official harnesses.

use crate::Error;
use crate::bus::{ENV_BUS_SOCKET, ENV_BUS_TOKEN};
use crate::subagent::{
    Cancellation,
    ENV_SUBAGENT_API_KEY, ENV_SUBAGENT_CUSTOM_API, ENV_SUBAGENT_CUSTOM_BASE_URL,
    ENV_SUBAGENT_CUSTOM_MODEL, ENV_SUBAGENT_CUSTOM_PROVIDER,
};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// RAII guard for a `0600` temporary file (e.g. Claude's `--mcp-config`) under
/// `bus::runtime_root()`. Automatically unlinked on normal exit, error, or panic.
pub struct PrivateTempFile {
    path: PathBuf,
}

impl PrivateTempFile {
    pub fn create(prefix: &str, ext: &str, contents: &[u8]) -> Result<Self, Error> {
        #[cfg(unix)]
        let dir = crate::bus::runtime_root()?;
        #[cfg(not(unix))]
        let dir = std::env::temp_dir();
        let now = crate::session::millis();
        let pid = std::process::id();
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{prefix}-{pid}-{now}-{seq}.{ext}"));
        let tmp = dir.join(format!(".{prefix}-{pid}-{now}-{seq}.tmp"));
        fs::write(&tmp, contents)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&tmp, &path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PrivateTempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Remove Typo's private inherited API keys / custom-endpoint env vars before
/// spawning a third-party official harness so Typo credentials never leak.
pub fn scrub_typo_secrets(cmd: &mut Command) {
    cmd.env_remove(ENV_SUBAGENT_API_KEY)
        .env_remove(ENV_SUBAGENT_CUSTOM_BASE_URL)
        .env_remove(ENV_SUBAGENT_CUSTOM_PROVIDER)
        .env_remove(ENV_SUBAGENT_CUSTOM_MODEL)
        .env_remove(ENV_SUBAGENT_CUSTOM_API);
}

/// Attach `typo mcp bus-bridge` environment variables to a command without
/// placing any secret token into CLI argv.
pub(crate) fn apply_bus_bridge_env(cmd: &mut Command, ctx: &super::HarnessLaunchContext) {
    cmd.env(ENV_BUS_SOCKET, &ctx.bus_socket)
        .env(ENV_BUS_TOKEN, &ctx.bus_token)
        .env("TYPO_SUBAGENT_ID", &ctx.spec.id)
        .env("TYPO_SUBAGENT_HANDLE", &ctx.spec.handle)
        .env("TYPO_SUBAGENT_ROLE", &ctx.spec.role)
        .env("TYPO_SUBAGENT_DEPTH", ctx.spec.depth.to_string())
        .env("TYPO_SESSION_ID", &ctx.session_id)
        .env("TYPO_HARNESS_NAME", &ctx.harness_id)
        .env("TYPO_SUBAGENT_MODEL", &ctx.spec.model);
}

/// Isolate the spawned harness in its own Unix process group (`pgid == pid`)
/// so aborting or timing out reaps the harness, its `typo mcp bus-bridge`, and
/// any nested shell/tool children with zero orphans.
pub fn configure_isolated_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Gracefully terminate an entire Unix process group (`SIGTERM` -> wait -> `SIGKILL`).
#[cfg(unix)]
pub fn terminate_process_group(pid: u32, grace: Duration) {
    let Ok(raw) = i32::try_from(pid) else {
        return;
    };
    let Some(pgid) = rustix::process::Pid::from_raw(raw) else {
        return;
    };
    let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::TERM);
    let _ = rustix::process::kill_process(pgid, rustix::process::Signal::TERM);
    // The group, not the leader: the leader may exit and be reaped while others ignore TERM.
    let alive = || rustix::process::test_kill_process_group(pgid).is_ok() || crate::bus::pid_alive(pid);
    let asked = Instant::now();
    while alive() && (asked.elapsed() < grace || crate::oauth_http::still_renewing(pid, asked)) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if alive() {
        let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL);
        let _ = rustix::process::kill_process(pgid, rustix::process::Signal::KILL);
    }
}

#[cfg(windows)]
pub fn terminate_process_group(pid: u32, _grace: Duration) {
    // Ending it here gives it no time to finish anything.
    crate::oauth_http::let_renew(pid);
    crate::proc::kill_tree(pid);
}

/// Reap a child process, escalating to process-group termination if it lingers.
/// Returns how the child ended by itself, or `None` when it had to be stopped.
pub fn reap_harness_child(child: &mut Child, pid: u32) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + Duration::from_millis(600);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() >= deadline => {
                terminate_process_group(pid, Duration::from_millis(300));
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => return child.wait().ok(),
        }
    }
}

/// The error for a harness that ended without saying that its answer was complete.
pub(crate) fn unfinished(name: &str, status: Option<std::process::ExitStatus>, errors: &str, partial: &str) -> String {
    let status = status.map_or_else(|| "Typo had to stop it".to_owned(), |status| status.to_string());
    let mut message = format!(
        "{name} ended before finishing its answer ({status}). Run the task again, or check the program with `typo harnesses check`."
    );
    if !errors.is_empty() {
        message.push_str(&format!("\nIts error output: {errors}"));
    }
    let skipped = partial.chars().count().saturating_sub(2000);
    if !partial.is_empty() {
        message.push_str("\nText so far: ");
        message.extend(partial.chars().skip(skipped));
    }
    message
}

/// How much of a harness's error output is kept, from the end.
const ERROR_TAIL: usize = 8192;

/// Reads a harness's error output to the last byte on its own thread, so that the harness never
/// writes into a closed or full pipe, and keeps the end of it. The bytes need not be UTF-8.
pub(crate) struct ErrorOutput {
    tail: Arc<std::sync::Mutex<Vec<u8>>>,
}

impl ErrorOutput {
    pub(crate) fn drain(pipe: Option<std::process::ChildStderr>) -> (Self, Option<std::thread::JoinHandle<()>>) {
        let tail = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = tail.clone();
        let thread = pipe.map(|mut pipe| {
            std::thread::spawn(move || {
                let mut chunk = [0; 4096];
                loop {
                    let n = match pipe.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    let mut tail = kept.lock().unwrap();
                    tail.extend_from_slice(&chunk[..n]);
                    let over = tail.len().saturating_sub(ERROR_TAIL);
                    tail.drain(..over);
                }
            })
        });
        (Self { tail }, thread)
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.tail.lock().unwrap()).trim().to_owned()
    }
}

/// The longest output line read from a harness. A longer one is skipped.
const LINE_LIMIT: u64 = 32 * 1024 * 1024;

/// The next line a harness wrote, whatever its bytes are. False when its output has ended.
pub(crate) fn next_line(reader: &mut impl BufRead, line: &mut String) -> std::io::Result<bool> {
    let mut bytes = Vec::new();
    if reader.by_ref().take(LINE_LIMIT).read_until(b'\n', &mut bytes)? == 0 {
        return Ok(false);
    }
    line.clear();
    if bytes.len() as u64 == LINE_LIMIT && bytes.last() != Some(&b'\n') {
        reader.skip_until(b'\n')?;
    } else {
        line.push_str(&String::from_utf8_lossy(&bytes));
    }
    Ok(true)
}

/// A harness's output pipe that stops being read once the harness has been stopped. A process
/// that left the harness's process group survives that and can hold the pipe open for ever.
pub(crate) struct Output<R> {
    pipe: R,
    stopped: Arc<AtomicBool>,
}

impl<R> Output<R> {
    pub(crate) fn new(pipe: R, stopped: Arc<AtomicBool>) -> Self {
        Self { pipe, stopped }
    }
}

#[cfg(unix)]
impl<R: Read + std::os::fd::AsFd> Read for Output<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let pause = Timespec { tv_sec: 0, tv_nsec: 50_000_000 };
        loop {
            if self.stopped.load(Ordering::Relaxed) {
                return Ok(0);
            }
            match poll(&mut [PollFd::new(&self.pipe, PollFlags::IN)], Some(&pause)) {
                Ok(0) | Err(rustix::io::Errno::INTR) => {}
                Ok(_) => return self.pipe.read(buf),
                Err(error) => return Err(error.into()),
            }
        }
    }
}

#[cfg(not(unix))]
impl<R: Read> Read for Output<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.pipe.read(buf)
    }
}

/// Give the reader of a stopped harness a moment to take what is left, then end its output.
pub(crate) fn stop_reading(done: &AtomicBool, stopped: &AtomicBool) {
    let grace = Instant::now() + Duration::from_millis(500);
    while !done.load(Ordering::Relaxed) && Instant::now() < grace {
        std::thread::sleep(Duration::from_millis(20));
    }
    stopped.store(true, Ordering::Relaxed);
}

/// Stops a harness that is cancelled or out of time while the caller reads its output.
pub(crate) struct Watchdog {
    done: Arc<AtomicBool>,
    timed_out: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watchdog {
    pub(crate) fn start(pid: u32, cancel: &Cancellation, timeout: Duration) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let timed_out = Arc::new(AtomicBool::new(false));
        let (wd_done, wd_timed_out, wd_cancel) = (done.clone(), timed_out.clone(), cancel.clone());
        let stopped = Arc::new(AtomicBool::new(false));
        let wd_stopped = stopped.clone();
        let deadline = Instant::now() + timeout;
        let thread = std::thread::Builder::new()
            .name(format!("typo-harness-wd-{pid}"))
            .spawn(move || {
                let mut lingering = Lingering::default();
                while !wd_done.load(Ordering::Relaxed) {
                    if lingering.stop(pid) {
                        break;
                    }
                    let expired = Instant::now() >= deadline;
                    if wd_cancel.aborted() || expired {
                        if expired {
                            wd_timed_out.store(true, Ordering::Relaxed);
                        }
                        terminate_process_group(pid, Duration::from_millis(1200));
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                stop_reading(&wd_done, &wd_stopped);
            })
            .ok();
        Self { done, timed_out, stopped, thread }
    }

    /// The harness's output, which ends once the harness has been stopped.
    pub(crate) fn output<R>(&self, pipe: R) -> Output<R> {
        Output::new(pipe, self.stopped.clone())
    }

    /// Call once the output has ended and before reaping. True when the time ran out.
    pub(crate) fn finish(&mut self) -> bool {
        self.done.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.timed_out.load(Ordering::Relaxed)
    }
}

/// Notices a harness that has exited while something it started still holds its output open: the
/// read would otherwise last as long as that process does.
#[derive(Default)]
pub(crate) struct Lingering(Option<Instant>);

impl Lingering {
    /// Kill what is left of the group a moment after its leader exits. True once done.
    pub(crate) fn stop(&mut self, pid: u32) -> bool {
        #[cfg(unix)]
        {
            use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
            let Some(leader) = i32::try_from(pid).ok().and_then(Pid::from_raw) else { return false };
            // NOWAIT leaves the exit status for the caller to reap.
            let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
            if matches!(waitid(WaitId::Pid(leader), options), Ok(Some(_))) && self.0.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1) {
                kill_leftovers(pid);
                return true;
            }
        }
        let _ = pid;
        false
    }
}

fn kill_leftovers(pid: u32) {
    #[cfg(unix)]
    if let Some(group) = i32::try_from(pid).ok().and_then(rustix::process::Pid::from_raw) {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = pid;
}

/// Reap a harness whose output has ended, stop whatever it left behind, and let its error reader
/// finish. A process that left the group can still hold the pipe, so the wait is bounded.
pub(crate) fn finish_harness_child(child: &mut Child, pid: u32, stderr: Option<std::thread::JoinHandle<()>>) -> Option<std::process::ExitStatus> {
    let status = reap_harness_child(child, pid);
    kill_leftovers(pid);
    if let Some(thread) = stderr {
        let deadline = Instant::now() + Duration::from_millis(500);
        while !thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
    status
}

/// Write the task to the harness and close its input, from its own thread: a harness that is slow
/// to read a large task must not hold up its own timeout and cancel.
pub(crate) fn feed_stdin(mut stdin: std::process::ChildStdin, text: String) {
    std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.flush();
    });
}

/// Output of a bounded short CLI probe command (e.g. `<bin> --version` or `auth status`).
#[derive(Clone, Debug)]
pub struct ProbeCommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

impl ProbeCommandOutput {
    pub fn success(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

/// Run a short probe command with a strict timeout so hanging binaries or
/// interactive auth prompts never stall `/provider` or `typo harnesses check`.
pub fn run_bounded_probe(
    command: &str,
    args: &[String],
    timeout: Duration,
) -> Result<ProbeCommandOutput, String> {
    let mut cmd = Command::new(command);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_isolated_process_group(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn `{command}`: {e}"))?;
    let pid = child.id();

    let stopped = Arc::new(AtomicBool::new(false));
    let stdout_pipe = child.stdout.take().map(|pipe| Output::new(pipe, stopped.clone()));
    let stderr_pipe = child.stderr.take().map(|pipe| Output::new(pipe, stopped.clone()));
    let out_thread = stdout_pipe.map(|p| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = p.take(64 * 1024).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let err_thread = stderr_pipe.map(|p| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = p.take(64 * 1024).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if Instant::now() >= deadline => {
                timed_out = true;
                terminate_process_group(pid, Duration::from_millis(200));
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => break None,
        }
    };

    // Whatever the command left running still holds its output open.
    kill_leftovers(pid);
    let grace = Instant::now() + Duration::from_millis(500);
    while [&out_thread, &err_thread].into_iter().flatten().any(|t| !t.is_finished()) && Instant::now() < grace {
        std::thread::sleep(Duration::from_millis(10));
    }
    stopped.store(true, Ordering::Relaxed);

    let stdout = out_thread
        .and_then(|h| h.join().ok())
        .unwrap_or_default()
        .trim()
        .to_owned();
    let stderr = err_thread
        .and_then(|h| h.join().ok())
        .unwrap_or_default()
        .trim()
        .to_owned();

    Ok(ProbeCommandOutput {
        exit_code,
        stdout,
        stderr,
        timed_out,
    })
}

/// These use real shells standing in for nothing: the subject is process groups and pipes.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    fn shell(script: &str) -> Child {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        configure_isolated_process_group(&mut cmd);
        cmd.spawn().unwrap()
    }

    fn gone(pid: i32) -> bool {
        let pid = rustix::process::Pid::from_raw(pid).unwrap();
        (0..200).any(|_| {
            // A killed process whose new parent has not collected it yet is gone too.
            let dead = std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero()))
                .is_ok_and(|stat| stat.contains(") Z "));
            dead || rustix::process::test_kill_process(pid).is_err() || {
                std::thread::sleep(Duration::from_millis(10));
                false
            }
        })
    }

    #[test]
    fn a_grandchild_that_ignores_term_is_killed_even_after_the_leader_is_reaped() {
        let mut child = shell("(trap '' TERM; exec sleep 30) >/dev/null 2>&1 & echo $!; wait");
        let pid = child.id();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let reaper = std::thread::spawn(move || child.wait());
        terminate_process_group(pid, Duration::from_millis(300));
        reaper.join().unwrap().unwrap();
        assert!(gone(line.trim().parse().unwrap()));
    }

    #[test]
    fn a_process_left_holding_the_output_neither_hangs_the_run_nor_times_it_out() {
        for script in ["sleep 30 & echo done", "sleep 30 >/dev/null & echo done"] {
            let mut child = shell(script);
            let pid = child.id();
            let started = Instant::now();
            let mut watchdog = Watchdog::start(pid, &Cancellation::default(), Duration::from_secs(8));
            let mut stderr = child.stderr.take().unwrap();
            let errors = std::thread::spawn(move || {
                let _ = stderr.read_to_end(&mut Vec::new());
            });
            let mut output = String::new();
            child.stdout.take().unwrap().read_to_string(&mut output).unwrap();
            let timed_out = watchdog.finish();
            finish_harness_child(&mut child, pid, Some(errors));
            assert_eq!(output, "done\n", "{script}");
            assert!(!timed_out && started.elapsed() < Duration::from_secs(5), "{script}: {:?}", started.elapsed());
        }
    }

    #[test]
    fn a_probe_does_not_wait_for_what_the_command_left_running() {
        for script in ["sleep 9 & echo v1.0", "setsid sleep 9 & echo v1.0"] {
            let started = Instant::now();
            let args = ["-c".to_owned(), script.to_owned()];
            let out = run_bounded_probe("sh", &args, Duration::from_millis(2500)).unwrap();
            assert_eq!(out.stdout, "v1.0", "{script}");
            assert!(out.success() && started.elapsed() < Duration::from_secs(5), "{script}: {:?}", started.elapsed());
        }
    }

    #[test]
    fn handing_a_large_task_to_a_harness_that_does_not_read_does_not_block() {
        let mut child = shell("sleep 30");
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let started = Instant::now();
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            terminate_process_group(pid, Duration::from_millis(100));
        });
        feed_stdin(stdin, "x".repeat(1 << 20));
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        killer.join().unwrap();
        let _ = child.wait();
    }
}
