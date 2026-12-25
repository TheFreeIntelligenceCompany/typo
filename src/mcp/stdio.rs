use crate::Error;
use json::JsonValue as Value;
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Stdio},
    sync::mpsc::{Receiver, Sender, channel, sync_channel},
    thread,
    time::{Duration, Instant},
};

pub(super) struct StdioTransport {
    child: Child,
    /// Lines for the thread that writes to the server's stdin; `None` once closed.
    input: Option<Sender<String>>,
    pub(super) messages: Receiver<io::Result<(Instant, String)>>,

    stderr: Receiver<Vec<u8>>,
    closed: bool,
}

fn expand_home(value: &str) -> String {
    let rest = value
        .strip_prefix("~/")
        .or_else(|| (cfg!(windows) && value.starts_with("~\\")).then(|| &value[2..]))
        .or_else(|| (value == "~").then_some(""));
    rest.and_then(|path| {
        crate::path_input::home_dir().map(|home| {
            if path.is_empty() {
                home.to_string_lossy().into_owned()
            } else {
                home.join(path).to_string_lossy().into_owned()
            }
        })
    })
    .unwrap_or_else(|| value.into())
}

const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

fn read_frame(
    reader: &mut impl BufRead,
    buffer: &mut Vec<u8>,
    limit: usize,
) -> io::Result<Option<String>> {
    loop {
        buffer.clear();
        if reader
            .by_ref()
            .take(limit as u64 + 1)
            .read_until(b'\n', buffer)?
            == 0
        {
            return Ok(None);
        }
        if buffer.last() != Some(&b'\n') {
            let message = if buffer.len() > limit {
                format!("MCP stdio message exceeds {limit} bytes")
            } else {
                "MCP stdio server closed with an incomplete JSON-RPC message".into()
            };
            return Err(io::Error::new(io::ErrorKind::InvalidData, message));
        }
        buffer.pop();
        let line = String::from_utf8_lossy(buffer);
        if !line.trim().is_empty() {
            return Ok(Some(line.into_owned()));
        }
    }
}

impl StdioTransport {
    pub fn start(config: &Value, workspace: &std::path::Path) -> Result<Self, Error> {
        let program = config["command"].as_str().ok_or("Missing stdio command")?;
        let mut cmd = crate::process_env::command(expand_home(program));
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        for arg in config["args"].members() {
            cmd.arg(expand_home(arg.as_str().ok_or("Invalid stdio argument")?));
        }
        let dir = config["cwd"].as_str().map_or_else(
            || workspace.to_owned(),
            |cwd| workspace.join(expand_home(cwd)),
        );
        cmd.current_dir(&dir);
        // Typo's bus token and subagent key are not for MCP servers; `env` below still wins.
        crate::shell::scrub_internal_env(&mut cmd);
        for (key, v) in config["env"].entries() {
            cmd.env(
                key,
                crate::connection::resolve_value(
                    v.as_str().ok_or("Invalid stdio environment")?,
                    &Value::Null,
                    false,
                )?,
            );
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| -> Error {
                // A missing folder reports the same error kind as a missing program.
                match error.kind() {
                    io::ErrorKind::NotFound if !dir.is_dir() => {
                        format!("could not start: the folder {} does not exist.", dir.display()).into()
                    }
                    io::ErrorKind::NotFound => {
                        format!("could not start: \"{program}\" not found. Install it or give its full path.").into()
                    }
                    _ => error.into(),
                }
            })?;
        let mut stderr = child.stderr.take().expect("piped stderr");
        let (send_stderr, stderr_tail) = sync_channel(1);
        thread::spawn(move || {
            const MAX_BYTES: usize = 64 * 1024;
            let mut tail = VecDeque::new();
            let mut chunk = [0; 8192];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        tail.drain(..(tail.len() + n).saturating_sub(MAX_BYTES));
                        tail.extend(&chunk[..n]);
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = send_stderr.send(Vec::from(tail));
        });
        let stdout = child.stdout.take().expect("piped stdout");
        let (send, messages) = sync_channel(16);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buffer = Vec::new();
            loop {
                match read_frame(&mut reader, &mut buffer, MAX_MESSAGE_BYTES) {
                    Ok(Some(line)) => {
                        if send.send(Ok((Instant::now(), line))).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        let _ = send.send(Err(e));
                        break;
                    }
                }
            }
        });
        // A server that stops reading fills the pipe. Writing on a thread of its own keeps the
        // caller's time limit and cancel in force, and closing kills the server, which frees it.
        let mut stdin = child.stdin.take().expect("piped stdin");
        let (input, lines) = channel::<String>();
        thread::spawn(move || {
            for line in lines {
                if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input: Some(input),
            messages,

            stderr: stderr_tail,
            closed: false,
        })
    }

    pub(super) fn has_exited(&mut self) -> bool {
        self.child.try_wait().is_ok_and(|status| status.is_some())
    }

    pub(super) fn setup_error(&mut self, error: Error) -> Error {
        self.close();
        let bytes = self
            .stderr
            .recv_timeout(Duration::from_millis(100))
            .unwrap_or_default();
        let log = String::from_utf8_lossy(&bytes);
        let log = log.trim();
        let start = log.char_indices().rev().nth(1999).map_or(0, |(pos, _)| pos);
        if log.is_empty() {
            error
        } else {
            format!("{error}\n{}", &log[start..]).into()
        }
    }
    /// What a call says when the server stops under it, with the last thing it wrote to stderr.
    pub(super) fn closed_error(&self, server: &str) -> Error {
        let bytes = self
            .stderr
            .recv_timeout(Duration::from_millis(100))
            .unwrap_or_default();
        let log = String::from_utf8_lossy(&bytes);
        let mut said = format!("MCP connection closed: server \"{server}\" stopped");
        if let Some(line) = log.trim().lines().last() {
            let start = line.char_indices().rev().nth(499).map_or(0, |(pos, _)| pos);
            said.push_str(&format!(": {}", &line[start..]));
        }
        said.into()
    }
    pub(super) fn send(&mut self, msg: Value) -> Result<(), Error> {
        let line = format!("{}\n", msg.dump());
        self.input.as_ref().and_then(|input| input.send(line).ok()).ok_or("MCP server closed stdin")?;
        Ok(())
    }
}

fn wait_for_exit(child: &mut Child, grace: Duration) -> bool {
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => return false,
        }
    }
}

impl StdioTransport {
    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        // The writer closes stdin once it has written what it was given.
        self.input = None;
        let exited = wait_for_exit(&mut self.child, Duration::from_millis(500));
        #[cfg(unix)]
        {
            use rustix::process::{Signal, kill_process_group};
            let group = rustix::process::Pid::from_child(&self.child);
            let _ = kill_process_group(group, Signal::TERM);
            // A helper may ignore SIGTERM after the server is gone, so the whole group is waited
            // for and then killed. An empty group costs no time.
            let grace = Duration::from_millis(if exited { 500 } else { 2000 });
            let deadline = Instant::now() + grace;
            loop {
                let _ = self.child.try_wait();
                if rustix::process::test_kill_process_group(group).is_err() {
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = kill_process_group(group, Signal::KILL);
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        if !exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn a_server_that_stops_reading_does_not_block_the_sender() {
        let config = json::object! {command:"sleep",args:["8"]};
        let mut transport = StdioTransport::start(&config, &std::env::temp_dir()).unwrap();
        let started = Instant::now();
        transport.send(json::object! {params:"x".repeat(4 * 1024 * 1024)}).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }
    #[cfg(unix)]
    #[test]
    fn closing_kills_a_helper_that_ignores_sigterm() {
        let helper = "trap '' TERM; echo $$; exec sleep 30 >/dev/null 2>&1";
        let config = json::object! {command:"sh",args:["-c",format!("sh -c \"{}\" & read x", helper.replace('$', "\\$"))]};
        let transport = StdioTransport::start(&config, &std::env::temp_dir()).unwrap();
        let line = transport.messages.recv_timeout(Duration::from_secs(30)).unwrap().unwrap().1;
        let pid: u32 = line.trim().parse().unwrap();
        drop(transport);
        let running = || {
            std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .is_ok_and(|out| {
                    let stat = String::from_utf8_lossy(&out.stdout);
                    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
                })
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while running() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!running(), "helper {pid} is still running");
    }
    #[cfg(unix)]
    #[test]
    fn a_server_that_stops_is_named_with_its_last_stderr_line() {
        let config = json::object! {command:"sh",args:["-c","echo first >&2; echo last words >&2"]};
        let transport = StdioTransport::start(&config, &std::env::temp_dir()).unwrap();
        assert!(transport.messages.recv_timeout(Duration::from_secs(30)).is_err());
        assert_eq!(
            transport.closed_error("files").to_string(),
            "MCP connection closed: server \"files\" stopped: last words"
        );
    }
    #[cfg(unix)]
    #[test]
    fn a_server_does_not_inherit_the_bus_token_or_the_subagent_key() {
        // The variables are set on a copy of this test, not on this process.
        if std::env::var_os("TYPO_TEST_MCP_ENV").is_some() {
            let config = json::object! {
                command:"sh",
                args:["-c","echo \"${TYPO_BUS_TOKEN-none} ${TYPO_SUBAGENT_API_KEY-none} $KEPT\""],
                env:{KEPT:"configured"}
            };
            let transport = StdioTransport::start(&config, &std::env::temp_dir()).unwrap();
            let line = transport.messages.recv_timeout(Duration::from_secs(30)).unwrap();
            assert_eq!(line.unwrap().1, "none none configured");
            return;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "mcp::stdio::tests::a_server_does_not_inherit_the_bus_token_or_the_subagent_key",
            ])
            .env("TYPO_TEST_MCP_ENV", "1")
            .env("TYPO_BUS_TOKEN", "synthetic-bus-token")
            .env("TYPO_SUBAGENT_API_KEY", "synthetic-provider-key")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}");
    }

    #[test]
    fn stdio_framing_enforces_limit_before_allocating_whole_line() {
        let mut input = io::Cursor::new(b"\r\n    \nABCD\nXYZ\r\n");
        let mut buf = Vec::new();
        assert_eq!(
            read_frame(&mut input, &mut buf, 4).unwrap().as_deref(),
            Some("ABCD")
        );
        assert_eq!(
            read_frame(&mut input, &mut buf, 4).unwrap().as_deref(),
            Some("XYZ\r")
        );
        assert!(read_frame(&mut input, &mut buf, 4).unwrap().is_none());
        let mut too_long = io::Cursor::new(b"123456789\n");
        assert!(
            read_frame(&mut too_long, &mut buf, 4)
                .unwrap_err()
                .to_string()
                .contains("exceeds 4 bytes")
        );
        assert_eq!(too_long.position(), 5);
        assert!(
            read_frame(&mut io::Cursor::new(b"abc"), &mut buf, 4)
                .unwrap_err()
                .to_string()
                .contains("incomplete")
        );
    }
}
