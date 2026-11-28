//! Run a clipboard helper with the same bounds as Pi's `clipboard-command.ts`.
//!
//! `None` means the command did not start, failed, timed out, or exceeded the
//! output cap. An empty vector is a successful command with no output.

use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MAX_OUTPUT_BYTES: usize = 50 * 1024 * 1024;

pub(crate) fn run(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Keep a clipboard helper from opening a console window.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take((MAX_OUTPUT_BYTES + 1) as u64)
            .read_to_end(&mut bytes);
        let _ = send.send(
            result
                .ok()
                .filter(|len| *len <= MAX_OUTPUT_BYTES)
                .map(|_| bytes),
        );
    });
    let deadline = Instant::now() + timeout;
    if let Ok(Some(bytes)) = receive.recv_timeout(timeout) {
        // A helper can close stdout before it exits.
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.success().then_some(bytes),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                _ => break,
            }
        }
    }
    // Descendants can hold the pipe open after the direct helper exits.
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, kill_process_group};
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn inherited_stdout_respects_the_deadline() {
        let start = Instant::now();
        assert!(
            run(
                "sh",
                &["-c", "sleep 10 & exit 0"],
                Duration::from_millis(100)
            )
            .is_none()
        );
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
