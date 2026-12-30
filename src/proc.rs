//! Running a shell command with a deadline, shared by hooks and the status line.
//!
//! Output goes to unlinked temporary files, not pipes. A command that starts a background process
//! (a `SessionStart` hook that launches a server, say) leaves that process holding its output;
//! with a pipe the reader would wait for it forever, with a file there is nothing to wait for.
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    process::{Command, Stdio},
    sync::{Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

/// `sh -c` (`cmd /C` on Windows), in its own process group so a timeout can stop all of it.
pub(crate) fn shell(command: &str) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command]);
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        cmd
    }
}

pub(crate) struct Captured {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// The command wrote more to standard output than `stdout` holds.
    pub truncated: bool,
}

/// A private (0600), unpredictably named file, as for shell output logs.
fn scratch() -> std::io::Result<fs::File> {
    let (path, file) = crate::shell::output_file("proc")?;
    // Unlinked at once where the platform allows it; the open handle keeps working.
    let _ = fs::remove_file(&path);
    Ok(file)
}

fn read_back(mut file: fs::File, limit: usize) -> String {
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(0)).is_ok() {
        let _ = file.take(limit as u64).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Kill the command's whole process group and reap it.
pub(crate) fn kill_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, kill_process_group};
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    }
    #[cfg(windows)]
    kill_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// Windows has no process group to signal: stop `pid` and everything it started.
#[cfg(windows)]
pub(crate) fn kill_tree(pid: u32) {
    let system = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let _ = Command::new(system.join("System32/taskkill.exe"))
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The commands `capture` is waiting for, each the leader of its own process group.
static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn running() -> MutexGuard<'static, Vec<u32>> {
    RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Start `command` and list it under the same lock, so that leaving Typo cannot miss it.
pub(crate) fn spawn_listed(command: &mut Command) -> std::io::Result<std::process::Child> {
    let mut pids = running();
    let child = command.spawn()?;
    pids.push(child.id());
    Ok(child)
}

/// `try_wait` for a listed child, unlisting it as it is reaped: a PID that is listed is
/// still this command's, so a group that is killed on exit is never another's.
pub(crate) fn try_reap(child: &mut std::process::Child) -> std::io::Result<Option<std::process::ExitStatus>> {
    let mut pids = running();
    let status = child.try_wait();
    if !matches!(status, Ok(None)) {
        pids.retain(|&listed| listed != child.id());
    }
    status
}

/// `wait` for a listed child that was killed, unlisting it as it is reaped.
pub(crate) fn reap(child: &mut std::process::Child) -> std::io::Result<std::process::ExitStatus> {
    let mut pids = running();
    let status = child.wait();
    pids.retain(|&listed| listed != child.id());
    status
}

#[cfg(test)]
pub(crate) fn is_listed(id: u32) -> bool {
    running().contains(&id)
}

/// List or unlist a long-running program that leads its own process group, so that leaving
/// Typo ends it too.
pub(crate) fn listed(id: u32, on: bool) {
    let mut pids = running();
    pids.retain(|&listed| listed != id);
    if on {
        pids.push(id);
    }
}

/// Kill the process group of every command still being waited for, which would otherwise
/// outlive this process.
#[cfg(unix)]
pub(crate) fn end_running() {
    end(&running(), rustix::process::Signal::KILL);
}

/// Ask those commands to end, so that they can clean up after themselves.
#[cfg(unix)]
pub(crate) fn ask_running_to_end() {
    end(&running(), rustix::process::Signal::TERM);
}

/// `end_running` for a forced exit: the list stays locked, so nothing else starts or is
/// reaped before the exit.
#[cfg(unix)]
pub(crate) fn kill_running() {
    let pids = running();
    end(&pids, rustix::process::Signal::KILL);
    std::mem::forget(pids);
}

#[cfg(unix)]
fn end(pids: &[u32], signal: rustix::process::Signal) {
    for &id in pids {
        if let Some(group) = i32::try_from(id).ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(group, signal);
        }
    }
}

/// Run `cmd` with `stdin`, at most `timeout`, keeping the first `limit` bytes of each output.
/// A command that runs out of time is killed and reported as an error.
pub(crate) fn capture(cmd: Command, stdin: &str, timeout: Duration, limit: usize) -> Result<Captured, String> {
    capture_cancellable(cmd, stdin, timeout, limit, None)
}

/// `capture`, also killing the command when `cancel` is aborted.
pub(crate) fn capture_cancellable(
    cmd: Command,
    stdin: &str,
    timeout: Duration,
    limit: usize,
    cancel: Option<&crate::provider::Cancellation>,
) -> Result<Captured, String> {
    capture_until(cmd, stdin, timeout, limit, || cancel.is_some_and(crate::provider::Cancellation::aborted))
}

/// `capture`, also killing the command's whole process group when `stop` says so. The output
/// goes to files, so nothing the command leaves behind can hold a reader open.
pub(crate) fn capture_until(
    mut cmd: Command,
    stdin: &str,
    timeout: Duration,
    limit: usize,
    stop: impl Fn() -> bool,
) -> Result<Captured, String> {
    let (out, err) = (scratch().map_err(|e| format!("no scratch file: {e}"))?, scratch().map_err(|e| format!("no scratch file: {e}"))?);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::from(out.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(err.try_clone().map_err(|e| e.to_string())?));
    let mut child = {
        // Listed under the same lock, so a forced exit cannot miss it.
        let mut pids = running();
        let child = cmd.spawn().map_err(|e| format!("could not start: {e}"))?;
        pids.push(child.id());
        child
    };
    let id = child.id();
    if let Some(mut pipe) = child.stdin.take() {
        let data = stdin.to_owned();
        // A command that never reads its input must not stall the caller.
        thread::spawn(move || {
            let _ = pipe.write_all(data.as_bytes());
        });
    }
    // A timeout too large to add to the clock simply never fires.
    let deadline = Instant::now().checked_add(timeout);
    let status = loop {
        // Held while reaping: a PID that is listed is still this command's.
        let mut pids = running();
        let failed = match child.try_wait() {
            Ok(Some(status)) => {
                pids.retain(|&listed| listed != id);
                break status;
            }
            Ok(None) if stop() => "was cancelled".to_owned(),
            Ok(None) if deadline.is_some_and(|d| Instant::now() >= d) => format!("timed out after {}s", timeout.as_secs_f64()),
            Ok(None) => {
                drop(pids);
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(error) => {
                pids.retain(|&listed| listed != id);
                return Err(format!("could not wait: {error}"));
            }
        };
        kill_group(&mut child);
        pids.retain(|&listed| listed != id);
        return Err(failed);
    };
    let truncated = out.metadata().is_ok_and(|meta| meta.len() > limit as u64);
    Ok(Captured { code: status.code(), stdout: read_back(out, limit), stderr: read_back(err, limit), truncated })
}

/// A user-supplied number of seconds as a timeout: positive, and no more than a day.
pub(crate) fn timeout_from_seconds(seconds: f64) -> Option<Duration> {
    (seconds.is_finite() && seconds > 0.0).then(|| Duration::from_secs_f64(seconds.min(86_400.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn output_and_exit_code_come_back_and_input_goes_in() {
        let got = capture(shell("cat; echo err >&2; exit 3"), "hello", Duration::from_secs(5), 1000).unwrap();
        assert_eq!((got.code, got.stdout.as_str(), got.stderr.trim()), (Some(3), "hello", "err"));
    }

    #[cfg(unix)]
    #[test]
    fn a_background_process_holding_the_output_does_not_hold_the_caller() {
        let started = Instant::now();
        let got = capture(shell("sleep 33 & echo $!"), "", Duration::from_secs(10), 1000).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5), "must not wait for the background sleep");
        // The background process is left running, as a launching hook intends; stop only that one.
        let pid = got.stdout.trim();
        assert!(pid.parse::<u32>().is_ok(), "{pid:?}");
        let _ = Command::new("kill").arg(pid).status();
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_overruns_is_killed_and_so_is_everything_it_started() {
        let started = Instant::now();
        let error = capture(shell("sleep 30"), "", Duration::from_millis(300), 1000).err().unwrap();
        assert!(error.contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[cfg(windows)]
    #[test]
    fn a_command_that_overruns_takes_its_grandchildren_with_it() {
        let dir = std::env::temp_dir().join(format!("typo-proc-tree-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut command = shell("start /b cmd /c ping -n 5 127.0.0.1 ^>nul ^&^& echo x^>marker & ping -n 30 127.0.0.1 >nul");
        command.current_dir(&dir);
        let error = capture(command, "", Duration::from_secs(1), 1000).err().unwrap();
        assert!(error.contains("timed out"), "{error}");
        thread::sleep(Duration::from_secs(6));
        let survived = dir.join("marker").exists();
        let _ = fs::remove_dir_all(&dir);
        assert!(!survived);
    }

    #[cfg(unix)]
    #[test]
    fn a_stopped_command_takes_its_descendants_with_it_even_holding_the_output() {
        // As `claude auth status` might: a descendant keeps the output open and outlives it.
        let dir = std::env::temp_dir().join(format!("typo-proc-stop-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("marker");
        let script = format!("(sleep 2; echo x > '{}') & sleep 30", marker.display());
        let started = Instant::now();
        let error = capture_until(shell(&script), "", Duration::from_secs(20), 1000, || started.elapsed() > Duration::from_millis(300)).err().unwrap();
        assert!(error.contains("cancelled") && started.elapsed() < Duration::from_secs(2), "{error}");
        thread::sleep(Duration::from_secs(3));
        let survived = marker.exists();
        let _ = fs::remove_dir_all(&dir);
        assert!(!survived, "the descendant was ended with it");
    }

    #[cfg(unix)]
    #[test]
    fn output_is_capped() {
        let got = capture(shell("yes x | head -c 100000"), "", Duration::from_secs(5), 100).unwrap();
        assert_eq!(got.stdout.len(), 100);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_scratch_files_are_private_and_not_guessable() {
        let script = "stat -L -c %a /proc/self/fd/1 /proc/self/fd/2; readlink /proc/self/fd/1";
        let got = capture(shell(script), "", Duration::from_secs(5), 1000).unwrap();
        let lines: Vec<&str> = got.stdout.lines().collect();
        assert_eq!(&lines[..2], ["600", "600"], "{}", got.stdout);
        let guessable = format!(".typo-proc-{}-", std::process::id());
        assert!(!lines[2].contains(&guessable), "{}", lines[2]);
    }

    #[test]
    fn user_timeouts_are_clamped_not_panics() {
        assert_eq!(timeout_from_seconds(1e30), Some(Duration::from_secs(86_400)));
        assert_eq!(timeout_from_seconds(0.5), Some(Duration::from_millis(500)));
        assert_eq!(timeout_from_seconds(-1.0), None);
        assert_eq!(timeout_from_seconds(f64::NAN), None);
    }
}
