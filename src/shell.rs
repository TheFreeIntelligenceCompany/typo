mod output_pipe;

use crate::Error;
use json::{JsonValue as Value, object};
use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_BYTES: usize = 50 * 1024;
const MAX_LINES: usize = 2000;
pub(crate) fn output_file(kind: &str) -> io::Result<(PathBuf, File)> {
    let mut bytes = [0; 12];
    getrandom::getrandom(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let path = std::env::temp_dir().join(format!(
        "typo-{kind}-{}.log",
        bytes.map(|b| format!("{b:02x}")).concat()
    ));
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok((path.clone(), options.open(path)?))
}
#[derive(Default)]
enum AnsiState {
    #[default]
    Text,
    Start,
    Charset(char),
    Csi,
    Osc,
    OscEscape,
}

impl AnsiState {
    fn text_char(out: &mut String, c: char) -> Self {
        match c {
            '\x1b' => Self::Start,
            '\u{009b}' => Self::Csi,
            '\t' | '\n' | '\r' => {
                out.push(c);
                Self::Text
            }
            '\0'..='\x1f' | '\u{fff9}'..='\u{fffb}' => Self::Text,
            _ => {
                out.push(c);
                Self::Text
            }
        }
    }

    fn strip(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for c in input.chars() {
            *self = match (&*self, c) {
                (Self::Text, c) => Self::text_char(&mut out, c),
                (Self::Start, '[') => Self::Csi,
                (Self::Start, ']') => Self::Osc,
                (Self::Start, c @ ('(' | ')')) => Self::Charset(c),
                (
                    Self::Start | Self::Charset(_),
                    '0'..='9'
                    | 'A'..='P'
                    | 'R'..='T'
                    | 'Z'
                    | 'c'
                    | 'f'..='n'
                    | 'q'..='u'
                    | 'y'
                    | '='
                    | '>'
                    | '<'
                    | '~',
                ) => Self::Text,
                (Self::Start, c) => Self::text_char(&mut out, c),
                (Self::Charset(prefix), c) => {
                    out.push(*prefix);
                    Self::text_char(&mut out, c)
                }
                (Self::Csi, '@'..='~') => Self::Text,
                (Self::Csi, _) => Self::Csi,
                (Self::Osc | Self::OscEscape, '\x07' | '\u{009c}') | (Self::OscEscape, '\\') => {
                    Self::Text
                }
                // A title or link never spans lines. An unfinished one must not take the rest.
                (Self::Osc | Self::OscEscape, '\n') => Self::text_char(&mut out, '\n'),
                (Self::Osc | Self::OscEscape, '\x1b') => Self::OscEscape,
                (Self::Osc | Self::OscEscape, _) => Self::Osc,
            }
        }
        out
    }
}

/// Command output as a terminal leaves it: after a carriage return the line starts again.
/// A return that ends the text stays, for the next piece to act on.
pub(crate) fn fold_cr(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\r') {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, end) = line.strip_suffix('\n').map_or((line, ""), |body| (body, "\n"));
        let kept = body.trim_end_matches('\r');
        out.push_str(kept.rsplit('\r').next().unwrap_or(kept));
        if end.is_empty() && kept.len() < body.len() {
            out.push('\r');
        }
        out.push_str(end);
    }
    out.into()
}

pub(crate) fn capture(
    pipe: &mut impl Read,
    tool_name: Option<&'static str>,
    callback: impl FnMut(&str),
) -> io::Result<Value> {
    capture_with_snapshots(pipe, tool_name, callback, None)
}

fn capture_with_snapshots(
    pipe: &mut impl Read,
    tool_name: Option<&'static str>,
    mut callback: impl FnMut(&str),
    snapshots: Option<std::sync::mpsc::SyncSender<Value>>,
) -> io::Result<Value> {
    let tool = tool_name.is_some();
    let mut buffer = [0; 8192];
    // For a user command `tail` ends with the last whole line and `line` is the one still being
    // written: a carriage return starts it again without costing the lines before it.
    let mut tail = Vec::new();
    let mut line = Vec::new();
    let mut returned = false;
    let mut carry = Vec::new();
    let mut escapes = AnsiState::default();
    // The full-output log is a convenience: failing to create or write it (no space,
    // no temporary directory) drops the log, never the command or its output.
    let mut log: Option<(PathBuf, File)> = None;
    let mut log_failed = false;
    let mut newlines = 0;
    let mut total_bytes = 0;
    let mut raw_bytes = 0;
    let mut prefix = Vec::new();
    let mut last_line_bytes = 0;
    let mut ended_with_newline = false;
    let mut initial = true;
    loop {
        let len = pipe.read(&mut buffer)?;
        raw_bytes += len;
        carry.extend_from_slice(&buffer[..len]);
        let mut decoded = String::new();
        let mut remaining = carry.as_slice();
        while !remaining.is_empty() {
            match std::str::from_utf8(remaining) {
                Ok(value) => {
                    decoded.push_str(value);
                    remaining = &[];
                }
                Err(e) => {
                    let (valid, invalid) = remaining.split_at(e.valid_up_to());
                    decoded.push_str(std::str::from_utf8(valid).unwrap());
                    if let Some(skip) = e.error_len() {
                        decoded.push(char::REPLACEMENT_CHARACTER);
                        remaining = &invalid[skip..];
                    } else if len == 0 {
                        // The model tool flushes its decoder at EOF. User Bash only decodes chunks.
                        if tool {
                            decoded.push(char::REPLACEMENT_CHARACTER);
                        }
                        remaining = &[];
                    } else {
                        remaining = invalid;
                        break;
                    }
                }
            }
        }
        let consumed = carry.len() - remaining.len();
        carry.drain(..consumed);
        if initial && !decoded.is_empty() {
            initial = false;
            if decoded.starts_with('\u{feff}') {
                decoded.drain(..3);
            }
        }
        let text = if tool {
            decoded
        } else {
            escapes.strip(&decoded)
        };
        let logged = if tool { &buffer[..len] } else { text.as_bytes() };
        if log.is_none() && !log_failed {
            prefix.extend_from_slice(logged);
        }
        log_failed |= !append(&mut log, logged);
        if !text.is_empty() || (!tool && len > 0) {
            callback(&text);
        }
        if !tool {
            for piece in text.split_inclusive(['\r', '\n']) {
                let body = piece.trim_end_matches(['\r', '\n']);
                if returned && !body.is_empty() {
                    total_bytes -= last_line_bytes;
                    last_line_bytes = 0;
                    line.clear();
                }
                line.extend_from_slice(body.as_bytes());
                keep_tail(&mut line);
                total_bytes += body.len();
                last_line_bytes += body.len();
                returned = piece.ends_with('\r') || returned && body.is_empty();
                if piece.ends_with('\n') {
                    line.push(b'\n');
                    tail.append(&mut line);
                    keep_tail(&mut tail);
                    total_bytes += 1;
                    newlines += 1;
                    last_line_bytes = 0;
                    returned = false;
                }
            }
            ended_with_newline = newlines > 0 && last_line_bytes == 0;
        } else if !text.is_empty() {
            total_bytes += text.len();
            newlines += text.bytes().filter(|&b| b == b'\n').count();
            // A final newline ends the last line; it does not start an empty one.
            let body = text.strip_suffix('\n').unwrap_or(&text);
            last_line_bytes = body.rsplit_once('\n').map_or_else(
                || if ended_with_newline { body.len() } else { last_line_bytes + body.len() },
                |(_, s)| s.len(),
            );
            ended_with_newline = text.ends_with('\n');
        }
        let lines = newlines + usize::from(!ended_with_newline);
        // User shell commands spill by raw size, but truncate only the sanitized output.
        if log.is_none()
            && !log_failed
            && (total_bytes > MAX_BYTES || lines > MAX_LINES || (!tool && raw_bytes > MAX_BYTES))
        {
            log = output_file(tool_name.unwrap_or("bash")).ok();
            log_failed = !append(&mut log, &prefix) || log.is_none();
            prefix = Vec::new();
        }
        if tool {
            tail.extend_from_slice(text.as_bytes());
            keep_tail(&mut tail);
        }
        if !text.is_empty()
            && let Some(sender) = &snapshots
        {
            let _ = sender.send(capture_snapshot(
                &[tail.as_slice(), &line].concat(),
                total_bytes,
                newlines,
                ended_with_newline,
                last_line_bytes,
                log.as_ref().map(|(path, _)| path.as_path()),
                tool,
            ));
        }
        if len == 0 {
            break;
        }
    }
    tail.append(&mut line);
    Ok(capture_snapshot(
        &tail,
        total_bytes,
        newlines,
        ended_with_newline,
        last_line_bytes,
        log.as_ref().map(|(path, _)| path.as_path()),
        tool,
    ))
}

/// Keep what the result can show, the byte before it and an optional trailing newline.
fn keep_tail(text: &mut Vec<u8>) {
    if text.len() > MAX_BYTES + 2 {
        text.drain(..text.len() - MAX_BYTES - 2);
    }
}

/// Add to the full-output log, if there is one. False, and no log any more, when
/// the write fails: a log that misses output must not be offered as the full one.
fn append(log: &mut Option<(PathBuf, File)>, bytes: &[u8]) -> bool {
    let Some((path, file)) = log else { return true };
    if file.write_all(bytes).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(path);
    *log = None;
    false
}

fn capture_snapshot(
    tail: &[u8],
    total_bytes: usize,
    newlines: usize,
    ended_with_newline: bool,
    last_line_bytes: usize,
    log: Option<&Path>,
    tool: bool,
) -> Value {
    let truncated =
        total_bytes > MAX_BYTES || newlines + usize::from(!ended_with_newline) > MAX_LINES;
    let mut partial = false;
    let mut start = 0;
    let mut tail = tail;
    if truncated {
        if tail.last() == Some(&b'\n') {
            tail = &tail[..tail.len() - 1];
        }
        start = tail.len().saturating_sub(MAX_BYTES);
        if start > 0 && tail[start - 1] != b'\n' {
            if let Some(pos) = tail[start..].iter().position(|&b| b == b'\n') {
                start += pos + 1;
            } else {
                partial = true;
                while start < tail.len() && tail[start] & 0xc0 == 0x80 {
                    start += 1;
                }
            }
        }
        if let Some((cut, _)) = tail
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, b)| **b == b'\n')
            .nth(MAX_LINES - 1)
        {
            start = start.max(cut + 1);
        }
    }
    let mut result =
        object! {output:String::from_utf8_lossy(&tail[start..]).as_ref(),truncated:truncated};
    if let Some(path) = log {
        result["fullOutputPath"] = path.to_string_lossy().as_ref().into();
    }
    if tool && truncated {
        let content = result["output"].as_str().unwrap_or_default();
        let total_lines = newlines + usize::from(!ended_with_newline);
        let output_lines = content.bytes().filter(|&b| b == b'\n').count() + 1;
        result["truncation"] = object! {content:content,truncated:true,truncatedBy:if output_lines==MAX_LINES || (output_lines==total_lines && !partial) {"lines"} else {"bytes"},totalLines:total_lines,totalBytes:total_bytes,outputLines:output_lines,outputBytes:content.len(),lastLinePartial:partial,firstLineExceedsLimit:false,maxLines:MAX_LINES,maxBytes:MAX_BYTES};
        result["lastLineBytes"] = last_line_bytes.into();
    }
    result
}
/// How long a model's own bash or PowerShell call may run when it names no timeout and
/// `shellToolTimeoutSeconds` is unset. Generous enough for an ordinary install or build, short
/// enough that a command which never returns does not take the whole session with it.
pub(crate) const DEFAULT_TOOL_TIMEOUT_SECONDS: f64 = 600.0;

#[derive(Clone, Default)]
pub struct Settings {
    pub cwd: PathBuf,
    shell: Option<String>,
    prefix: Option<String>,
    tool_timeout: Option<f64>,
    pub(crate) shared_session: bool,
    /// Deny rules that `grep` applies to each file it finds.
    pub(crate) deny: Vec<crate::permissions::PermissionRule>,
    /// Ask rules: `grep` leaves out the files they cover unless the call itself was asked about.
    pub(crate) ask: Vec<crate::permissions::PermissionRule>,
    pub session_env: Vec<(&'static str, Option<String>)>,
}

#[cfg(test)]
pub(crate) fn test_settings(
    cwd: PathBuf,
    shell: Option<String>,
    prefix: Option<String>,
    session_env: Vec<(String, Option<String>)>,
) -> Settings {
    Settings {
        cwd,
        shell,
        prefix,
        tool_timeout: None,
        shared_session: false,
        deny: Vec::new(),
        ask: Vec::new(),
        session_env: session_env
            .into_iter()
            .map(|(key, value)| {
                let key: &'static str = Box::leak(key.into_boxed_str());
                (key, value)
            })
            .collect(),
    }
}

#[cfg(test)]
pub(crate) fn internal_env_test_settings() -> Settings {
    Settings {
        cwd: std::env::current_dir()
            .expect("current directory must be available for shell tests"),
        shell: Some("/bin/bash".into()),
        session_env: vec![
            ("TYPO_BUS_SOCKET", Some("synthetic-socket".into())),
            ("TYPO_BUS_TOKEN", Some("synthetic-bus-token".into())),
            ("TYPO_SUBAGENT_API_KEY", Some("synthetic-provider-key".into())),
            ("TYPO_SUBAGENT_DETACHED", Some("1".into())),
            (
                "TYPO_SUBAGENT_RESULT_FILE",
                Some("synthetic-result-path".into()),
            ),
            ("TYPO_TEST_ORDINARY", Some("visible".into())),
        ],
        ..Settings::default()
    }
}

#[cfg(test)]
pub(crate) const INTERNAL_ENV_PROBE_SCRIPT: &str = r#"
    test -z "${TYPO_BUS_SOCKET+x}${TYPO_BUS_TOKEN+x}${TYPO_SUBAGENT_API_KEY+x}${TYPO_SUBAGENT_DETACHED+x}${TYPO_SUBAGENT_RESULT_FILE+x}" &&
        printf 'ordinary=%s\n' "$TYPO_TEST_ORDINARY"
"#;

impl Settings {
    pub fn shell_path(&self) -> Option<&str> {
        self.shell.as_deref()
    }
    pub fn prefixed<'a>(&self, script: &'a str) -> std::borrow::Cow<'a, str> {
        match &self.prefix {
            Some(prefix) => std::borrow::Cow::Owned(format!("{prefix}\n{script}")),
            None => std::borrow::Cow::Borrowed(script),
        }
    }
    pub fn load(resources: &crate::resources::Resources) -> Self {
        let shell = resources
            .setting("shellPath")
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let prefix = resources
            .setting("shellCommandPrefix")
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Self {
            shell,
            prefix,
            // Unbounded by default lost whole sessions to one blocked call: on terminal-bench 2.1
            // three runs ended on a command that never returned (`service postfix start`, a chess
            // engine waiting on stdin, a runaway query) after a median call of 6.7s. A timeout
            // returns the output so far, so the model can retry with its own longer `timeout` or
            // `background: true`; losing one call beats losing the session.
            tool_timeout: resources
                .setting("shellToolTimeoutSeconds")
                .as_f64()
                .or(Some(DEFAULT_TOOL_TIMEOUT_SECONDS)),
            shared_session: false,
        deny: Vec::new(),
        ask: Vec::new(),
            cwd: resources.cwd.clone(),
            session_env: Vec::new(),
        }
    }

    pub(crate) fn executable(&self) -> Result<PathBuf, Error> {
        if let Some(shell) = &self.shell {
            let shell = crate::path_input::normalize(shell)?;
            if !shell.exists() {
                return Err(format!("Custom shell path not found: {}", shell.display()).into());
            }
            return Ok(shell);
        }
        #[cfg(unix)]
        {
            if Path::new("/bin/bash").exists() {
                return Ok("/bin/bash".into());
            }
            let mut query = crate::process_env::command("which");
            query.arg("bash");
            Ok(first_shell_lookup_result(query).unwrap_or_else(|| "sh".into()))
        }
        #[cfg(windows)]
        {
            let paths = git_bash_candidates(
                std::env::var_os("ProgramFiles"),
                std::env::var_os("ProgramFiles(x86)"),
            );
            if let Some(shell) = paths.iter().find(|path| path.exists()) {
                return Ok(shell.clone());
            }
            if let Some(shell) = find_windows_executable("bash.exe") {
                return Ok(shell);
            }
            let searched = paths
                .iter()
                .map(|path| format!("  {}", path.display()))
                .collect::<Vec<_>>()
                .join("\n");
            Err(format!("No bash shell found. Options:\n  1. Install Git for Windows: https://git-scm.com/download/win\n  2. Add your bash to PATH (Cygwin, MSYS2, etc.)\n  3. Set shellPath in settings.json\n\nSearched Git Bash in:\n{searched}").into())
        }
        #[cfg(not(any(unix, windows)))]
        Ok("bash".into())
    }
}

#[cfg(any(windows, test))]
fn git_bash_candidates(
    program_files: Option<std::ffi::OsString>,
    program_files_x86: Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    [program_files, program_files_x86]
        .into_iter()
        .flatten()
        .filter(|directory| !directory.is_empty())
        .map(|directory| PathBuf::from(directory).join(r"Git\bin\bash.exe"))
        .collect()
}

#[cfg(windows)]
fn find_windows_executable(executable: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut query = crate::process_env::command("where.exe");
    // where.exe looks in its current folder first: a cloned repository must not
    // supply the shell, so look from System32.
    let system = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    query
        .arg(executable)
        .current_dir(system.join("System32"))
        .creation_flags(CREATE_NO_WINDOW);
    let path = first_shell_lookup_result(query)?;
    path.exists().then_some(path)
}

#[cfg(any(unix, windows))]
fn first_shell_lookup_result(query: Command) -> Option<PathBuf> {
    let stdout =
        crate::connection::bounded_command(query, std::time::Duration::from_secs(5)).ok()?;
    stdout.lines().next().map(PathBuf::from)
}

#[cfg(any(windows, test))]
fn is_legacy_wsl_bash(path: &Path) -> bool {
    let path = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let Some((drive, path)) = path.split_once(':') else {
        return false;
    };
    drive.len() == 1
        && drive.as_bytes()[0].is_ascii_alphabetic()
        && matches!(
            path,
            "/windows/system32/bash.exe" | "/windows/sysnative/bash.exe"
        )
}

fn find_powershell() -> Result<PathBuf, Error> {
    #[cfg(windows)]
    return ["pwsh.exe", "powershell.exe"]
        .into_iter()
        .find_map(find_windows_executable)
        .ok_or_else(|| "No PowerShell executable found. Install PowerShell or add powershell.exe/pwsh.exe to PATH.".into());
    #[cfg(not(windows))]
    Err("The powershell tool is only available on Windows.".into())
}

fn powershell_command(executable: &Path, script: &str) -> Command {
    let mut cmd = crate::process_env::command(executable);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
    ])
    .arg(format!(
        "try {{ [Console]::OutputEncoding=[System.Text.Encoding]::UTF8 }} catch {{}}\n{script}"
    ));
    cmd
}

pub fn run(
    settings: &Settings,
    script: &str,
    timeout: Option<f64>,
    cancel: &crate::provider::Cancellation,
    on_chunk: impl FnMut(&str) + Send + 'static,
) -> Result<Value, Error> {
    run_command(settings, script, timeout, cancel, on_chunk, None, None)
}

/// Test-only entry point for the local BashOperations surface.  It uses the
/// same raw-output capture path as the model-facing bash tool, so session
/// environment overrides and exit codes match local operations.
#[cfg(test)]
pub(crate) fn run_local(
    settings: &Settings,
    script: &str,
    timeout: Option<f64>,
    cancel: &crate::provider::Cancellation,
    on_chunk: impl FnMut(&str) + Send + 'static,
) -> Result<Value, Error> {
    run_command(
        settings,
        script,
        timeout,
        cancel,
        on_chunk,
        Some("bash"),
        None,
    )
}

// Windows keeps the process ID reserved through the child's open handle.
// On Linux and macOS, leave the child waitable until the reader finishes.
const KEEP_EXITED_SHELL_ID: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

pub(crate) fn shell_exited(child: &mut std::process::Child) -> io::Result<bool> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        match waitid(WaitId::Pid(Pid::from_child(child)), options) {
            // macOS also reports a child that is only stopped; waiting for that one never ends.
            Ok(status) => Ok(status.is_some_and(|status| !status.stopped())),
            Err(rustix::io::Errno::INTR) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    child.try_wait().map(|status| status.is_some())
}

pub(crate) const WANTED_TERMINAL: &str = "The command was stopped because it asked for input in the terminal, which only you can give. Run it in another terminal, or use an option that does not ask.";

const WANTED_SCREEN: &str = "The command was stopped because it opened a full-screen program (an editor or viewer), which cannot be used here. For git commit, give the message with -m \"...\". Otherwise run it in another terminal.";

/// Passes command output through and notes whether it has switched the terminal to the other
/// screen, as full-screen programs (vim, nano, a pager) do. Editors in their own window do not.
struct ScreenWatch<R> {
    inner: R,
    open: std::sync::Arc<std::sync::atomic::AtomicBool>,
    seen: Vec<u8>,
}

impl<R: Read> Read for ScreenWatch<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let len = self.inner.read(buffer)?;
        self.seen.extend_from_slice(&buffer[..len]);
        // The last switch counts: a program that left the screen again is not waiting.
        if let Some(last) = self
            .seen
            .windows(8)
            .rfind(|w| w.starts_with(b"\x1b[?1049") && matches!(w[7], b'h' | b'l'))
        {
            self.open.store(last[7] == b'h', std::sync::atomic::Ordering::Relaxed);
        }
        // A switch may be split between two reads.
        self.seen.drain(..self.seen.len().saturating_sub(7));
        Ok(len)
    }
}

/// Whether the system paused the command because it read a password or an answer straight from
/// the terminal. It would wait for ever: the terminal is Typo's.
pub(crate) fn wants_terminal(child: &std::process::Child) -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, waitid};
        let options = WaitIdOptions::STOPPED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        waitid(WaitId::Pid(Pid::from_child(child)), options)
            .ok()
            .flatten()
            .and_then(|status| status.stopping_signal())
            .is_some_and(|signal| [Signal::TTIN, Signal::TTOU].iter().any(|s| s.as_raw() == signal))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = child;
        false
    }
}

pub(crate) fn shell_exit_code(status: std::process::ExitStatus) -> i64 {
    if let Some(code) = status.code() {
        #[cfg(windows)]
        let code = code as u32;
        return i64::from(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return i64::from(128 + signal);
        }
    }
    1
}

/// Remove Typo credentials and detached state from ordinary shell children.
pub(crate) fn scrub_internal_shell_env(cmd: &mut Command) {
    scrub_internal_env(cmd);
    // These spend the TIMP wallet or read its answers.
    for key in ["TIMP_BUYER_PRIVATE_KEY", "TIMP_READER_PRIVATE_KEY", "TIMP_PROXY_TOKEN", "TIMP_API_KEY"] {
        cmd.env_remove(key);
    }
}

/// Remove what Typo passes only between its own processes.
pub(crate) fn scrub_internal_env(cmd: &mut Command) {
    cmd.env_remove(crate::bus::ENV_BUS_SOCKET)
        .env_remove(crate::bus::ENV_BUS_TOKEN)
        .env_remove(crate::subagent::ENV_SUBAGENT_API_KEY)
        .env_remove(crate::subagent::ask::ENV_SUBAGENT_ASK)
        .env_remove(crate::subagent::ENV_SUBAGENT_ALLOW_EDITS)
        .env_remove("TYPO_SUBAGENT_DETACHED")
        .env_remove("TYPO_SUBAGENT_CONVERSATIONS")
        .env_remove("TYPO_SUBAGENT_RESULT_FILE");
}

fn prepend_agent_bin(bin_dir: &Path, inherited: &OsStr) -> Option<OsString> {
    let separator = if cfg!(windows) { ";" } else { ":" };
    if inherited
        .as_encoded_bytes()
        .split(|&byte| byte == separator.as_bytes()[0])
        .any(|entry| entry == bin_dir.as_os_str().as_encoded_bytes())
    {
        return None;
    }
    let mut path = bin_dir.as_os_str().to_os_string();
    if !inherited.is_empty() {
        path.push(separator);
        path.push(inherited);
    }
    Some(path)
}

/// `PATH` for tool commands, foreground and background alike.
pub(crate) fn tool_path() -> Result<OsString, Error> {
    let bin_dir = crate::resources::agent_dir()?.join("bin");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let mut path = prepend_agent_bin(&bin_dir, &inherited).unwrap_or(inherited);
    // Built-in prompts (/dream, the typo skill) tell the model to run `typo …`;
    // put this binary's folder last so that works when typo isn't installed on
    // PATH, without shadowing anything the user's PATH already provides.
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        let mut parts: Vec<std::path::PathBuf> = std::env::split_paths(&path).collect();
        if !parts.contains(&exe_dir) {
            parts.push(exe_dir);
            if let Ok(joined) = std::env::join_paths(parts) {
                path = joined;
            }
        }
    }
    Ok(path)
}

fn run_command(
    settings: &Settings,
    script: &str,
    timeout: Option<f64>,
    cancel: &crate::provider::Cancellation,
    on_chunk: impl FnMut(&str) + Send + 'static,
    tool_name: Option<&'static str>,
    snapshots: Option<std::sync::mpsc::SyncSender<Value>>,
) -> Result<Value, Error> {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    const MAX_TIMEOUT_MS: f64 = 2_147_483_647.0;
    let timeout = if let Some(seconds) = timeout {
        if !seconds.is_finite() || seconds <= 0.0 {
            return Err("Invalid timeout: must be a finite number of seconds".into());
        }
        let milliseconds = seconds * 1000.0;
        if milliseconds > MAX_TIMEOUT_MS {
            return Err(format!(
                "Invalid timeout: maximum is {} seconds",
                MAX_TIMEOUT_MS / 1000.0
            )
            .into());
        }
        Some((seconds, Duration::from_millis(milliseconds.max(1.0) as u64)))
    } else {
        None
    };
    if cancel.aborted() {
        return Ok(object! {output:"",cancelled:true,truncated:false});
    }
    let tool = tool_name.is_some();
    let powershell = tool_name == Some("powershell");
    #[cfg(windows)]
    let mut stdin_script = None;
    let mut cmd = if powershell {
        let executable = find_powershell()?;
        let mut cmd = powershell_command(&executable, script);
        cmd.stdin(Stdio::null());
        cmd
    } else {
        let executable = settings.executable()?;
        #[cfg(windows)]
        let program = if executable.is_relative()
            && executable
                .as_os_str()
                .as_encoded_bytes()
                .iter()
                .any(|byte| matches!(byte, b'/' | b'\\'))
        {
            // Windows resolves the executable before creating the child in its workspace.
            settings.cwd.join(&executable)
        } else {
            executable.clone()
        };
        #[cfg(windows)]
        let mut cmd = crate::process_env::command(&program);
        #[cfg(not(windows))]
        let mut cmd = crate::process_env::command(&executable);
        let script = settings.prefixed(script);
        #[cfg(windows)]
        if is_legacy_wsl_bash(&executable) {
            cmd.arg("-s").stdin(Stdio::piped());
            stdin_script = Some(script.as_ref().to_owned());
        }
        #[cfg(windows)]
        let use_argv = stdin_script.is_none();
        #[cfg(not(windows))]
        let use_argv = true;
        if use_argv {
            cmd.arg("-c").arg(script.as_ref()).stdin(Stdio::null());
        }
        cmd
    };
    if tool {
        // Nobody can type in an editor that git opens for the model: keep the prepared text instead.
        cmd.env("GIT_EDITOR", "true");
        for (key, value) in &settings.session_env {
            if let Some(value) = value {
                cmd.env(key, value);
            } else {
                cmd.env_remove(key);
            }
        }
    }
    scrub_internal_shell_env(&mut cmd);
    if !settings.cwd.as_os_str().is_empty() {
        if !settings.cwd.exists() {
            let shell = if powershell { "PowerShell" } else { "bash" };
            return Err(format!(
                "Working directory does not exist: {}\nCannot execute {shell} commands.",
                settings.cwd.display()
            )
            .into());
        }
        cmd.current_dir(&settings.cwd);
    }
    cmd.env("PATH", tool_path()?);
    let (pipe, writer) = io::pipe()?;
    let drain = output_pipe::OutputDrain::default();
    let pipe = drain.reader(pipe)?;
    cmd.stdout(writer.try_clone()?).stderr(writer);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(any(unix, windows))]
    let mut bash_input = if tool {
        None
    } else {
        crate::terminal::BashInput::active()?
    };
    if cancel.aborted() {
        return Ok(object! {output:"",cancelled:true,truncated:false});
    }
    #[cfg(windows)]
    let (mut child, job) = windows_shell_job::spawn(cmd)?;
    #[cfg(not(windows))]
    let mut child = {
        let child = cmd.spawn()?;
        drop(cmd);
        child
    };
    let full_screen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut pipe = ScreenWatch { inner: pipe, open: full_screen.clone(), seen: Vec::new() };
    let mut full_screen_since = None;
    let reader =
        thread::spawn(move || capture_with_snapshots(&mut pipe, tool_name, on_chunk, snapshots));
    #[cfg(windows)]
    if let Some(script) = stdin_script
        && let Some(mut stdin) = child.stdin.take()
    {
        thread::spawn(move || {
            let _ = stdin.write_all(script.as_bytes());
        });
    }
    let start = Instant::now();
    let mut exited = false;
    let (status, stopped) = loop {
        if !exited && shell_exited(&mut child)? {
            drain.exited();
            exited = true;
        }
        // Once the shell and its output finish, queued keys belong to the editor.
        if exited && reader.is_finished() && !cancel.aborted() {
            break (child.wait()?, None);
        }
        #[cfg(any(unix, windows))]
        let editor_interrupt = if let Some(input) = &mut bash_input {
            let previously_aborted = cancel.aborted();
            match input.poll(cancel) {
                Ok(interrupted) => interrupted && !previously_aborted,
                Err(_) => {
                    cancel.abort();
                    false
                }
            }
        } else {
            false
        };
        #[cfg(not(any(unix, windows)))]
        let editor_interrupt = false;
        let cancelled = cancel.aborted();
        // An interactive interrupt can arrive while polling a shell that has just exited.
        if editor_interrupt && !exited && shell_exited(&mut child)? {
            drain.exited();
            exited = true;
        }
        if exited && reader.is_finished() && (!cancelled || editor_interrupt) {
            break (child.wait()?, None);
        }
        let remaining =
            timeout.map(|(seconds, duration)| (seconds, duration.saturating_sub(start.elapsed())));
        // Only a program still running counts: printing a recording of one ends at once.
        full_screen_since = (!tool && !exited && full_screen.load(std::sync::atomic::Ordering::Relaxed))
            .then(|| full_screen_since.unwrap_or_else(Instant::now));
        let stopped = if cancelled {
            Some("Command aborted".into())
        } else if let Some((seconds, _)) = remaining.filter(|(_, wait)| wait.is_zero()) {
            Some(format!("Command timed out after {seconds} seconds"))
        } else if !exited && wants_terminal(&child) {
            Some(WANTED_TERMINAL.into())
        } else if full_screen_since.is_some_and(|since: Instant| since.elapsed() >= Duration::from_secs(1)) {
            // Asked to end first: git then removes its lock, and the next git command works.
            #[cfg(unix)]
            {
                let group = rustix::process::Pid::from_child(&child);
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
                let asked = Instant::now();
                while asked.elapsed() < Duration::from_millis(500) && !shell_exited(&mut child)? {
                    thread::sleep(Duration::from_millis(10));
                }
            }
            Some(WANTED_SCREEN.into())
        } else {
            None
        };
        if stopped.is_some() {
            if exited && !KEEP_EXITED_SHELL_ID {
                drain.stop();
                break (child.wait()?, stopped);
            }
            #[cfg(unix)]
            {
                let group = rustix::process::Pid::from_child(&child);
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
            }
            #[cfg(windows)]
            {
                // Git Bash may launch a native process outside the job object.
                // Walk the live shell tree before terminating its root. The job
                // still covers descendants when the shell has already exited.
                if !exited || job.is_none() {
                    crate::proc::kill_tree(child.id());
                }
                if let Some(job) = &job {
                    let _ = job.terminate();
                }
            }
            let _ = child.kill();
            let status = child.wait()?;
            drain.stop();
            break (status, stopped);
        }
        let poll_interval = Duration::from_millis(10);
        thread::sleep(remaining.map_or(poll_interval, |(_, wait)| wait.min(poll_interval)));
    };
    let mut result = reader.join().map_err(|_| "Shell output reader failed")??;
    let cancelled = cancel.aborted();
    result["cancelled"] = cancelled.into();
    if !cancelled {
        result["exitCode"] = shell_exit_code(status).into();
    }
    if let Some(reason) = stopped
        && !cancelled
    {
        let output = if tool {
            display_tool_output(&result, "")
        } else {
            result["output"].to_string()
        };
        return Err(format!("{output}\n\n{reason}").trim().to_owned().into());
    }
    Ok(result)
}

fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes as f64 / 1048576.0)
    }
}

fn display_tool_output(result: &Value, empty: &str) -> String {
    let mut text = result["output"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(empty)
        .to_owned();
    let t = &result["truncation"];
    if let Some(end) = t["totalLines"].as_usize() {
        let path = result["fullOutputPath"]
            .as_str()
            .map_or_else(String::new, |path| format!(". Full output: {path}"));
        if t["lastLinePartial"] == true {
            text.push_str(&format!(
                "\n\n[Showing last {} of line {end} (line is {}){path}]",
                size(t["outputBytes"].as_usize().unwrap()),
                size(result["lastLineBytes"].as_usize().unwrap())
            ));
        } else {
            let start = end + 1 - t["outputLines"].as_usize().unwrap();
            let limit = if t["truncatedBy"] == "bytes" {
                " (50.0KB limit)"
            } else {
                ""
            };
            text.push_str(&format!(
                "\n\n[Showing lines {start}-{end} of {end}{limit}{path}]"
            ));
        }
    }
    text
}

fn require_exit_code(result: &Value, text: &str) -> Result<i64, Error> {
    result["exitCode"]
        .as_i64()
        .ok_or_else(|| format!("{text}\n\nCommand terminated without an exit code").into())
}

fn decode_bytes(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).into_owned()
}

fn structured_output(result: &Value) -> Result<Value, Error> {
    const LIMIT: usize = 1024 * 1024;
    let Some(path) = result["fullOutputPath"].as_str() else {
        // Truncated with no path: the log could not be written.
        return Ok(object! {output:result["output"].clone(),truncated:result["truncated"].clone()});
    };
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len <= LIMIT as u64 {
        let mut bytes = Vec::with_capacity(len as usize);
        file.read_to_end(&mut bytes)?;
        return Ok(object! {output:decode_bytes(&bytes),truncated:false});
    }
    let mut head = vec![0; LIMIT / 2];
    file.read_exact(&mut head)?;
    // A streaming decoder holds back a partial UTF-8 character at the cut.
    let mut boundary = head.len();
    let mut at = boundary - 1;
    while at > 0 && head[at] & 0xc0 == 0x80 && boundary - at < 4 {
        at -= 1;
    }
    if std::str::from_utf8(&head[at..]).is_err_and(|e| e.error_len().is_none()) {
        boundary = at;
    }
    let mut tail = vec![0; LIMIT / 2];
    file.seek(SeekFrom::End(-(tail.len() as i64)))?;
    file.read_exact(&mut tail)?;
    let start = tail
        .iter()
        .position(|b| b & 0xc0 != 0x80)
        .unwrap_or(tail.len());
    let text = format!(
        "{}\n\n[... {} bytes omitted ...]\n\n{}",
        decode_bytes(&head[..boundary]),
        len - LIMIT as u64,
        decode_bytes(&tail[start..])
    );
    Ok(object! {output:text,truncated:true,full_output_path:path})
}

pub fn tool(
    powershell: bool,
    settings: &Settings,
    script: &str,
    timeout: Option<f64>,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    tool_with_output_updates(powershell, settings, script, timeout, cancel, |_| {})
}

pub(crate) fn tool_with_output_updates(
    powershell: bool,
    settings: &Settings,
    script: &str,
    timeout: Option<f64>,
    cancel: &crate::provider::Cancellation,
    update: impl FnMut(Value) + Send + 'static,
) -> Result<Value, Error> {
    // A timeout or abort error carries the command's output to the model, past the redaction
    // that successful results get.
    run_tool(powershell, settings, script, timeout, cancel, update).map_err(|error| {
        match crate::secret_command::redact(&error.to_string()) {
            Some(redacted) => redacted.into(),
            None => error,
        }
    })
}

fn run_tool(
    powershell: bool,
    settings: &Settings,
    script: &str,
    timeout: Option<f64>,
    cancel: &crate::provider::Cancellation,
    mut update: impl FnMut(Value) + Send + 'static,
) -> Result<Value, Error> {
    let started = std::time::Instant::now();
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Value>(16);
    let reporter = std::thread::spawn(move || {
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::{Duration, Instant};
        const THROTTLE: Duration = Duration::from_millis(100);
        let mut snapshot = Value::Null;
        let mut last_update: Option<Instant> = None;
        let mut dirty = false;
        loop {
            let wait = if dirty {
                last_update.map_or(Duration::ZERO, |last| {
                    THROTTLE.saturating_sub(last.elapsed())
                })
            } else {
                Duration::from_secs(3600)
            };
            let received = receiver.recv_timeout(wait);
            match &received {
                Ok(value) => {
                    snapshot = value.clone();
                    dirty = true;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {}
            }
            if dirty
                && (last_update.is_none_or(|last| last.elapsed() >= THROTTLE)
                    || matches!(received, Err(RecvTimeoutError::Disconnected)))
            {
                let mut details = Value::new_object();
                if snapshot["truncation"].is_object() {
                    details["truncation"] = snapshot["truncation"].clone();
                }
                if snapshot["fullOutputPath"].is_string() {
                    details["fullOutputPath"] = snapshot["fullOutputPath"].clone();
                }
                update(
                    object! {content:[{"type":"text",text:snapshot["output"].clone()}],details:details},
                );
                last_update = Some(Instant::now());
                dirty = false;
            }
            if matches!(received, Err(RecvTimeoutError::Disconnected)) {
                break;
            }
        }
    });
    let result = run_command(
        settings,
        script,
        timeout.or(settings.tool_timeout),
        cancel,
        |_| {},
        Some(if powershell { "powershell" } else { "bash" }),
        Some(sender),
    );
    let _ = reporter.join();
    let mut result = result?;
    if result["cancelled"] == true {
        return Err(
            format!("{}\n\nCommand aborted", display_tool_output(&result, ""))
                .trim()
                .to_owned()
                .into(),
        );
    }
    // The command may have removed its own log, as `rm /tmp/*.log` does. Its output is still held.
    if result["fullOutputPath"].as_str().is_some_and(|path| !std::path::Path::new(path).is_file()) {
        result.remove("fullOutputPath");
    }
    let mut text = display_tool_output(&result, "(no output)");
    let code = require_exit_code(&result, &text)?;
    let seconds = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    let mut structured = structured_output(&result)?;
    structured["exit_code"] = code.into();
    structured["wall_time_seconds"] = seconds.into();
    if code != 0 {
        text.push_str(&format!("\n\nCommand exited with code {code}"));
    }
    let mut response = object! {content:json::array![object!{"type":"text",text:text.as_str()}],structuredContent:structured};
    if code != 0 {
        response["isError"] = true.into();
    }
    if result["truncation"].is_object() {
        response["details"] = object! {truncation:result["truncation"].clone()};
        if result.has_key("fullOutputPath") {
            response["details"]["fullOutputPath"] = result["fullOutputPath"].clone();
        }
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_command_that_removes_its_own_log_keeps_its_output() {
        // The log's name is not known to the script, so it removes it from a folder of its own.
        const CHILD: &str = "TYPO_TEST_LOG_REMOVED";
        if std::env::var_os(CHILD).is_some() {
            let script = "seq 1 100000; sleep 1; rm -f \"$TMPDIR\"/typo-bash-*.log; echo KEEP";
            let result = tool(false, &Settings::default(), script, None, &Default::default()).unwrap();
            assert_eq!(result["structuredContent"]["exit_code"], 0);
            assert!(result["content"][0]["text"].as_str().unwrap().contains("KEEP"));
            assert!(!result["details"].has_key("fullOutputPath"));
            println!("removed log checked");
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-log-removed-{}", crate::session::uuid().unwrap()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture", "shell::tests::a_command_that_removes_its_own_log_keeps_its_output"])
            .env(CHILD, "1")
            .env("TMPDIR", &dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("removed log checked"), "{said}{}", String::from_utf8_lossy(&out.stderr));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unfinished_osc_sequence_takes_only_its_line() {
        let text = "one\n\x1b]broken\ntwo\n\x1b]0;t\x07three\n";
        let whole = AnsiState::default().strip(text);
        let mut state = AnsiState::default();
        let split: String = text.chars().map(|c| state.strip(&c.to_string())).collect();
        assert_eq!(whole, "one\n\ntwo\nthree\n");
        assert_eq!(split, whole);
    }

    #[test]
    fn tool_shells_do_not_inherit_the_timp_wallet_secrets() {
        let mut cmd = Command::new("env");
        super::scrub_internal_shell_env(&mut cmd);
        for key in ["TIMP_BUYER_PRIVATE_KEY", "TIMP_READER_PRIVATE_KEY", "TIMP_PROXY_TOKEN", "TIMP_API_KEY"] {
            assert!(cmd.get_envs().any(|(name, value)| name == key && value.is_none()), "{key}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_full_output_log_that_cannot_be_written_does_not_cost_the_command_or_its_output() {
        const CHILD: &str = "TYPO_TEST_LOG_FAILURE";
        if std::env::var_os(CHILD).is_some() {
            let cancel = crate::provider::Cancellation::default();
            let done = std::env::current_dir().unwrap().join("done");
            let script = format!("seq 1 40000; sleep 0.3; seq 40001 40100; touch {}", done.display());
            let result = tool(false, &Settings::default(), &script, None, &cancel).unwrap();
            assert!(done.exists(), "the command was not allowed to finish");
            std::fs::remove_file(done).unwrap();
            let text = result["content"][0]["text"].as_str().unwrap();
            assert!(text.ends_with("40100\n\n[Showing lines 38101-40100 of 40100]"), "{}", &text[text.len() - 200..]);
            assert!(!result["details"].has_key("fullOutputPath"), "{}", result["details"].dump());
            assert_eq!(result["details"]["truncation"]["totalLines"], 40100);
            assert_eq!(result["structuredContent"]["truncated"], true);
            let user = run(&Settings::default(), "seq 1 40000", None, &cancel, |_| {}).unwrap();
            assert_eq!((user["exitCode"].as_i64(), user.has_key("fullOutputPath")), (Some(0), false));
            println!("log failure checked");
            return;
        }
        // Real failures in a child of this test binary: no temporary directory to create the
        // log in, and a file size limit that fails the writes to it.
        let dir = std::env::temp_dir().join(format!("typo-log-failure-{}", crate::session::uuid().unwrap()));
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        for (setup, tmp) in [(":", dir.join("missing")), ("trap '' XFSZ; ulimit -f 64", logs.clone())] {
            let out = std::process::Command::new("sh")
                .args(["-c", &format!("{setup}; exec \"$0\" --exact --nocapture \"$1\"")])
                .arg(std::env::current_exe().unwrap())
                .arg("shell::tests::a_full_output_log_that_cannot_be_written_does_not_cost_the_command_or_its_output")
                .current_dir(&dir)
                .env(CHILD, "1")
                .env("TMPDIR", &tmp)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("log failure checked"), "{setup}: {said}{}", String::from_utf8_lossy(&out.stderr));
        }
        assert_eq!(std::fs::read_dir(&logs).unwrap().count(), 0, "a partial log was left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shell_path_preserves_empty_entries_when_prepending_agent_bin() {
        let bin = Path::new("agent-bin");
        let separator = if cfg!(windows) { ";" } else { ":" };
        let inherited = format!("{separator}first{separator}{separator}second{separator}");
        let expected = format!("agent-bin{separator}{inherited}");
        assert_eq!(
            prepend_agent_bin(bin, OsStr::new(&inherited)),
            Some(expected.as_str().into())
        );
        assert_eq!(
            prepend_agent_bin(bin, OsStr::new("")),
            Some("agent-bin".into())
        );
        assert_eq!(prepend_agent_bin(bin, OsStr::new(&expected)), None);
    }

    #[test]
    fn cancelled_shell_calls_skip_setup() {
        let settings = Settings {
            shell: Some("file://host/%2f".into()),
            ..Settings::default()
        };
        let cancel = crate::provider::Cancellation::default();
        cancel.abort();

        let result = run(&settings, "exit 0", None, &cancel, |_| {
            panic!("cancelled shell returned output")
        })
        .unwrap();
        assert_eq!(result, object! {output:"",cancelled:true,truncated:false});
        for powershell in [false, true] {
            let error = tool(powershell, &settings, "exit 0", None, &cancel).unwrap_err();
            assert_eq!(error.to_string(), "Command aborted");
        }
    }

    #[test]
    fn bash_reports_a_missing_working_directory() {
        let settings = Settings {
            cwd: std::env::temp_dir().join(format!(
                "pi-missing-shell-dir-{}-{}",
                std::process::id(),
                crate::session::millis()
            )),
            shell: Some(
                std::env::current_exe()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned(),
            ),
            ..Settings::default()
        };
        let error = run(
            &settings,
            "exit 0",
            None,
            &crate::provider::Cancellation::default(),
            |_| {},
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "Working directory does not exist: {}\nCannot execute bash commands.",
                settings.cwd.display()
            )
        );
        // The model tool shares the same check (upstream tools.test.ts:
        // "should throw error when cwd does not exist").
        let error = tool(
            false,
            &settings,
            "exit 0",
            None,
            &crate::provider::Cancellation::default(),
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "Working directory does not exist: {}\nCannot execute bash commands.",
                settings.cwd.display()
            )
        );
    }

    #[test]
    #[cfg(unix)]
    /// What a password prompt does to a command: the system pauses it. It must not hang Typo.
    fn a_paused_command_still_ends() {
        for (signal, said) in [("TTIN", "asked for input in the terminal"), ("STOP", "timed out after 1 seconds")] {
            let error = tool(
                false,
                &Settings::default(),
                &format!("echo before; kill -{signal} $$; echo after"),
                Some(1.0),
                &crate::provider::Cancellation::default(),
            )
            .unwrap_err()
            .to_string();
            assert!(error.contains("before") && error.contains(said) && !error.contains("after\n"), "{error}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn tool_timeout_reports_partial_output() {
        // Upstream tools.test.ts: "should respect timeout".
        let settings = Settings::default();
        let started = std::time::Instant::now();
        let error = tool(
            false,
            &settings,
            "printf ready; sleep 5",
            Some(0.1),
            &crate::provider::Cancellation::default(),
        )
        .unwrap_err();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "timed-out shell tree was not killed: {error}"
        );
        assert_eq!(
            error.to_string(),
            "ready\n\nCommand timed out after 0.1 seconds"
        );
    }

    #[test]
    #[cfg(unix)]
    fn shell_tool_timeout_falls_back_to_settings_only_for_model_calls() {
        let settings = Settings {
            tool_timeout: Some(0.1),
            ..Settings::default()
        };
        let cancel = crate::provider::Cancellation::default();
        let error = tool(false, &settings, "sleep 3", None, &cancel).unwrap_err();
        assert!(error.to_string().contains("timed out after 0.1 seconds"));
        let command = "sleep 0.2; printf done";
        let result = tool(false, &settings, command, Some(3.0), &cancel).unwrap();
        assert_eq!(result["content"][0]["text"], "done");
        assert_eq!(
            run(&settings, command, None, &cancel, |_| {}).unwrap()["output"],
            "done"
        );
    }

    /// terminal-bench 2.1 (2026-12-27): with no bound, three runs ended on a command that never
    /// returned and lost the whole session, against a median call of 6.7 seconds.
    #[test]
    fn a_model_shell_call_is_bounded_even_when_no_timeout_is_configured() {
        let root = std::env::temp_dir().join(format!(
            "typo-shell-timeout-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        let (agent, cwd) = (root.join("agent"), root.join("project"));
        std::fs::create_dir_all(&agent).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();

        let resources = crate::resources::Resources::load_in(&cwd, &agent, &root, None).unwrap();
        // The literal, not the constant: comparing the constant to itself would pass for any value.
        assert_eq!(Settings::load(&resources).tool_timeout, Some(600.0));
        assert_eq!(DEFAULT_TOOL_TIMEOUT_SECONDS, 600.0);

        std::fs::write(agent.join("settings.json"), r#"{"shellToolTimeoutSeconds":5}"#).unwrap();
        let configured = crate::resources::Resources::load_in(&cwd, &agent, &root, None).unwrap();
        assert_eq!(Settings::load(&configured).tool_timeout, Some(5.0));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn shell_tool_hides_internal_env_from_real_shell_processes() {
        let result = run_local(
            &internal_env_test_settings(),
            INTERNAL_ENV_PROBE_SCRIPT,
            None,
            &crate::provider::Cancellation::default(),
            |_| {},
        )
        .unwrap();
        assert!(
            result["output"] == "ordinary=visible\n",
            "shell did not hide internal variables or preserve the ordinary session variable"
        );
    }

    #[test]
    #[cfg(unix)]
    fn cancelled_shell_kills_its_process_group_and_held_child() {
        // Interrupting a user shell must remove the shell *and* the children it
        // started, and must not let a held child run its side effect later.
        use rustix::fs::{Mode, OFlags, open};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let root = std::env::temp_dir().join(format!(
            "pi-shell-group-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let fifo = root.join("hold");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let leaked = root.join("leaked");
        let script = format!(
            "exec 2>/dev/null; printf '%s' $$ > {}/parent.pid; \
             ( read -r release < {}; [ \"$release\" = release ] && touch {} ) & \
             printf '%s' $! > {}/child.pid; wait",
            root.display(),
            fifo.display(),
            leaked.display(),
            root.display()
        );
        let settings = Settings {
            cwd: root.clone(),
            ..Settings::default()
        };
        let cancel = crate::provider::Cancellation::default();
        let worker_cancel = cancel.clone();
        let (sent, received) = mpsc::channel();
        std::thread::spawn(move || {
            let result = run(&settings, &script, None, &worker_cancel, |_| {})
                .map_err(|error| error.to_string());
            let _ = sent.send(result);
        });
        let child_pid = wait_for_pid(&root.join("child.pid"));
        let parent_pid = wait_for_pid(&root.join("parent.pid"));
        let ours = format!("pi-shell-group-{}-", std::process::id());
        assert!(
            command_line(child_pid).contains(&ours),
            "child pid identity"
        );
        assert!(
            command_line(parent_pid).contains(&ours),
            "parent pid identity"
        );
        cancel.abort();
        let result = received
            .recv_timeout(Duration::from_secs(10))
            .expect("cancelled shell did not return")
            .expect("cancelled shell failed");
        assert_eq!(result["cancelled"], true, "{result}");
        assert!(result["exitCode"].is_null(), "{result}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while (shell_alive(child_pid) || shell_alive(parent_pid)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!shell_alive(child_pid), "held child survived cancellation");
        assert!(!shell_alive(parent_pid), "shell survived cancellation");
        // A surviving child would still hold the read end; release it so a
        // missed kill shows up as the sentinel instead of passing silently.
        if let Ok(fd) = open(&fifo, OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty()) {
            let _ = rustix::io::write(&fd, b"release\n");
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(!leaked.exists(), "cancel left the child's side effect");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(unix)]
    fn successful_shell_leaves_background_jobs_running() {
        // Upstream keeps a successful command's background jobs alive; only the
        // shell that started them exits.
        use std::time::{Duration, Instant};

        let root = std::env::temp_dir().join(format!(
            "pi-shell-job-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let sleeper = root.join(format!("pi-sleeper-{}", crate::session::millis()));
        std::os::unix::fs::symlink("/bin/sleep", &sleeper).unwrap();
        let script = format!(
            "{} 30 & printf '%s' $! > {}/job.pid; exit 0",
            sleeper.display(),
            root.display()
        );
        let settings = Settings {
            cwd: root.clone(),
            ..Settings::default()
        };
        let started = Instant::now();
        let result = run(
            &settings,
            &script,
            None,
            &crate::provider::Cancellation::default(),
            |_| {},
        )
        .unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "successful shell waited for its background job"
        );
        assert_eq!(result["cancelled"], false, "{result}");
        assert_eq!(result["exitCode"], 0, "{result}");
        let job = wait_for_pid(&root.join("job.pid"));
        assert!(
            command_line(job).contains(&sleeper.to_string_lossy().as_ref()),
            "job pid identity: {}",
            command_line(job)
        );
        assert!(
            shell_alive(job),
            "successful command killed its background job"
        );
        kill_pid(job);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    fn wait_for_pid(path: &Path) -> u32 {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Ok(text) = std::fs::read_to_string(path)
                && let Ok(pid) = text.trim().parse()
            {
                return pid;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "pid file never appeared"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    fn command_line(pid: u32) -> String {
        let output = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "command="])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[cfg(unix)]
    fn shell_alive(pid: u32) -> bool {
        let output = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "stat="])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&output.stdout);
        let state = state.trim();
        !state.is_empty() && !state.starts_with('Z')
    }

    #[cfg(unix)]
    fn kill_pid(pid: u32) {
        let _ = rustix::process::kill_process(
            rustix::process::Pid::from_raw(pid as i32).unwrap(),
            rustix::process::Signal::KILL,
        );
    }

    #[test]
    #[cfg(unix)]
    fn tool_truncated_timeout_and_abort_keep_the_full_output_footer() {
        // Upstream tools.test.ts: "should include full output path for
        // truncated timeout and abort errors".
        let settings = Settings::default();
        let chatty = "seq 1 3000; sleep 5";
        let timeout_error = tool(
            false,
            &settings,
            chatty,
            Some(0.5),
            &crate::provider::Cancellation::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            timeout_error.contains("Command timed out after 0.5 seconds"),
            "{timeout_error}"
        );

        let cancel = crate::provider::Cancellation::default();
        let aborting = cancel.clone();
        let abort_thread = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            aborting.abort();
        });
        let abort_error = tool(false, &settings, chatty, None, &cancel)
            .unwrap_err()
            .to_string();
        abort_thread.join().unwrap();
        assert!(abort_error.contains("Command aborted"), "{abort_error}");

        for message in [&timeout_error, &abort_error] {
            assert!(message.contains("[Showing lines "), "{message}");
            let path = message
                .split("Full output: ")
                .nth(1)
                .and_then(|rest| rest.split(']').next())
                .expect("full output path in truncation footer");
            let full = std::fs::read_to_string(path).unwrap();
            assert!(full.contains("1\n2\n3"), "{path}");
            assert!(full.contains("2998\n2999\n3000"), "{path}");
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn upstream_bash_missing_exit_code_is_rejected() {
        // Upstream tools.test.ts: "should handle null exit code".
        let result = object! {output:"partial\n",truncated:false};
        let text = display_tool_output(&result, "(no output)");
        let error = require_exit_code(&result, &text).unwrap_err().to_string();
        assert!(error.starts_with("partial"), "{error}");
        assert!(
            error.ends_with("Command terminated without an exit code"),
            "{error}"
        );
        assert!(error.contains("\n\nCommand terminated"), "{error}");
    }

    #[test]
    #[cfg(unix)]
    fn upstream_bash_custom_shell_path_resolution() {
        // Upstream tools.test.ts: "should pass shellPath through to bash
        // operations" and the missing-path diagnostic from local operations.
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "pi-custom-shell-{}",
            crate::session::uuid().unwrap()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let shell = dir.join("custom-shell");
        std::fs::write(&shell, "#!/bin/sh\nprintf 'custom:%s\\n' \"$*\"\n").unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700)).unwrap();
        let settings = test_settings(
            dir.clone(),
            Some(shell.to_string_lossy().into_owned()),
            None,
            vec![],
        );
        let result = run(
            &settings,
            "echo test",
            None,
            &crate::provider::Cancellation::default(),
            |_| {},
        )
        .unwrap();
        assert_eq!(result["exitCode"], 0);
        assert_eq!(result["output"], "custom:-c echo test\n");

        let missing = test_settings(dir.clone(), Some("/custom/bash".into()), None, vec![]);
        for error in [
            run(
                &missing,
                "echo test",
                None,
                &crate::provider::Cancellation::default(),
                |_| {},
            )
            .unwrap_err(),
            tool(
                false,
                &missing,
                "echo test",
                None,
                &crate::provider::Cancellation::default(),
            )
            .unwrap_err(),
        ] {
            assert_eq!(
                error.to_string(),
                "Custom shell path not found: /custom/bash"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn upstream_bash_process_spawn_failure_is_reported() {
        // Upstream tools.test.ts: "should surface process spawn errors".
        // The upstream mock forces ENOENT through getShellConfig; Rust's real
        // spawn reports the same OS failure when the shebang interpreter is
        // missing.
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "pi-spawn-failure-{}",
            crate::session::uuid().unwrap()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let shell = dir.join("broken-shell");
        std::fs::write(&shell, "#!/nonexistent/pi-shell-interpreter\nexit 0\n").unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700)).unwrap();
        let settings = test_settings(
            dir.clone(),
            Some(shell.to_string_lossy().into_owned()),
            None,
            vec![],
        );
        let error = tool(
            false,
            &settings,
            "echo test",
            None,
            &crate::provider::Cancellation::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("No such file or directory") || error.contains("ENOENT"),
            "{error}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn upstream_bash_coalesces_streaming_updates() {
        // Upstream tools.test.ts: "should coalesce streaming updates".
        use std::sync::{Arc, Mutex};
        let settings = Settings::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let updates = Arc::clone(&seen);
        let result = tool_with_output_updates(
            false,
            &settings,
            "seq 0 4999 | sed 's/^/line /'",
            None,
            &crate::provider::Cancellation::default(),
            move |update| updates.lock().unwrap().push(update),
        )
        .unwrap();
        let updates = seen.lock().unwrap();
        assert!(!updates.is_empty(), "no streaming update was delivered");
        assert!(
            updates.len() < 25,
            "5000 output lines should be coalesced into a few updates, got {}",
            updates.len()
        );
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("line 4999"), "{text}");
    }

    #[test]
    #[cfg(unix)]
    fn upstream_bash_trailing_newline_is_not_an_extra_line() {
        // Upstream tools.test.ts: "should handle line truncation with trailing
        // newline".
        let settings = Settings::default();
        let result = tool(
            false,
            &settings,
            "seq 1 4000",
            None,
            &crate::provider::Cancellation::default(),
        )
        .unwrap();
        let truncation = &result["details"]["truncation"];
        assert_eq!(truncation["totalLines"], 4000);
        assert_eq!(truncation["outputLines"], 2000);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("2001"), "{text}");
        assert!(text.contains("4000"), "{text}");
        assert!(!text.contains("4001"), "{text}");
        let path = result["details"]["fullOutputPath"].as_str().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn upstream_bash_tool_decodes_split_utf8_chunks() {
        // Upstream tools.test.ts: "should handle UTF-8 decoding across chunks".
        let euro = "€\n".as_bytes();
        let mut data = Vec::new();
        data.extend_from_slice(&euro[..1]);
        data.extend_from_slice(&euro[1..]);
        let result = capture(&mut Fragmented(&data), Some("bash"), |_| {}).unwrap();
        assert_eq!(result["output"], "€\n");
        assert_eq!(result["truncated"], false);
    }

    #[test]
    fn shell_tools_reject_invalid_timeouts_before_launch() {
        let settings = Settings::default();
        let cancel = crate::provider::Cancellation::default();
        for powershell in [false, true] {
            for (timeout, message) in [
                (0.0, "Invalid timeout: must be a finite number of seconds"),
                (-1.0, "Invalid timeout: must be a finite number of seconds"),
                (
                    f64::INFINITY,
                    "Invalid timeout: must be a finite number of seconds",
                ),
                (
                    f64::NAN,
                    "Invalid timeout: must be a finite number of seconds",
                ),
                (
                    2_147_483.648,
                    "Invalid timeout: maximum is 2147483.647 seconds",
                ),
            ] {
                let error =
                    tool(powershell, &settings, "exit 0", Some(timeout), &cancel).unwrap_err();
                assert_eq!(error.to_string(), message);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_exit_codes_keep_all_32_bits() {
        use std::os::windows::process::ExitStatusExt;
        use std::process::ExitStatus;
        for code in [0, 7, 0x8000_0000, 0xc000_013a, u32::MAX] {
            assert_eq!(shell_exit_code(ExitStatus::from_raw(code)), i64::from(code));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_job_can_cancel_after_shell_exit_and_keeps_background_jobs_on_success() {
        use std::{
            fs,
            sync::mpsc,
            thread,
            time::{Duration, Instant},
        };
        const ROLE: &str = "PI_PORT_TEST_WINDOWS_JOB_ROLE";
        let fixture = |role| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "shell::tests::windows_job_can_cancel_after_shell_exit_and_keeps_background_jobs_on_success",
                    "--nocapture",
                ])
                .env(ROLE, role);
            command
        };
        if let Ok(role) = std::env::var(ROLE) {
            if role == "shell" {
                // The fixture must exit while its background child is still running.
                let _ = fixture("background").spawn().unwrap();
            } else {
                let until = Instant::now() + Duration::from_secs(10);
                while !Path::new("release").exists() && Instant::now() < until {
                    thread::sleep(Duration::from_millis(10));
                }
                println!("background finished");
            }
            return;
        }

        for cancel in [false, true] {
            let dir = std::env::temp_dir().join(format!(
                "pi-windows-job-{}",
                crate::session::uuid().unwrap()
            ));
            fs::create_dir(&dir).unwrap();
            let mut command = fixture("shell");
            command.current_dir(&dir).stdout(Stdio::piped());
            let (mut child, job) = windows_shell_job::spawn(command).unwrap();
            let mut stdout = child.stdout.take().unwrap();
            let (send, received) = mpsc::channel();
            thread::spawn(move || {
                let mut text = String::new();
                let _ = send.send(stdout.read_to_string(&mut text).map(|_| text));
            });
            assert!(child.wait().unwrap().success());
            let job = job.expect("the test requires Windows job objects");
            if cancel {
                job.terminate().unwrap();
            }
            drop(job);
            if !cancel {
                fs::write(dir.join("release"), []).unwrap();
            }
            let result = received.recv_timeout(Duration::from_secs(5));
            fs::remove_dir_all(dir).unwrap();
            let output = result.unwrap().unwrap();
            assert_eq!(output.contains("background finished"), !cancel, "{output}");
        }
    }

    struct Fragmented<'a>(&'a [u8]);
    impl Read for Fragmented<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.0.read(&mut out[..1])
        }
    }

    #[test]
    #[cfg(windows)]
    fn powershell_discovery_uses_windows_lookup_order() {
        const CHECK: &str = "PI_TEST_POWERSHELL_DISCOVERY_CHILD";
        if let Some(dir) = std::env::var_os(CHECK) {
            let dir = PathBuf::from(dir);
            // `dir` is the current folder and holds a pwsh.exe that must not win.
            let fallback = dir.join("bin").join("pwsh.exe");
            assert_eq!(find_powershell().unwrap().canonicalize().unwrap(), fallback.canonicalize().unwrap());
            return;
        }

        let dir = std::env::temp_dir().join(format!(
            "pi-powershell-discovery-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        std::fs::create_dir(&dir).unwrap();
        let bin = dir.join("bin");
        std::fs::create_dir(&bin).unwrap();
        for path in [dir.join("pwsh.exe"), bin.join("pwsh.exe"), bin.join("powershell.exe")] {
            std::fs::write(path, []).unwrap();
        }
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let output = crate::process_env::command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "shell::tests::powershell_discovery_uses_windows_lookup_order",
            ])
            .current_dir(&dir)
            .env("PATH", std::env::join_paths([bin, system]).unwrap())
            .env(CHECK, &dir)
            .output()
            .unwrap();
        // Wine can hold a directory handle briefly after the lookup process exits.
        let _ = std::fs::remove_dir_all(dir);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    #[cfg(unix)]
    fn powershell_command_transport() {
        let executable = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/powershell-argv.sh");
        let script = "Write-Output 'two words'\nWrite-Output $env:PI_MODEL";
        let out = powershell_command(&executable, script).output().unwrap();
        assert!(out.status.success());
        let args = std::str::from_utf8(&out.stdout)
            .unwrap()
            .split_terminator('\0')
            .collect::<Vec<_>>();
        assert_eq!(
            &args[..5],
            [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command"
            ]
        );
        assert_eq!(
            args[5..],
            [format!(
                "try {{ [Console]::OutputEncoding=[System.Text.Encoding]::UTF8 }} catch {{}}\n{script}"
            )]
        );
    }

    #[test]
    fn tool_output_keeps_ansi_and_carriage_returns_while_user_output_strips_them() {
        // The bash tool accumulates raw decoded output; only user bash
        // (executeBash) strips ANSI sequences and carriage returns.
        let data = b"\x1b[31mred\x1b[0m\r\nplain\r\n";
        let tool = capture(&mut Fragmented(data), Some("bash"), |_| {}).unwrap();
        assert_eq!(tool["output"], "\x1b[31mred\x1b[0m\r\nplain\r\n");
        let user = capture(&mut Fragmented(data), None, |_| {}).unwrap();
        assert_eq!(user["output"], "red\nplain\n");
    }

    #[test]
    fn progress_updates_show_only_the_last_one() {
        let data = b"\rdownloading 10%\rdownloading 50%\ndone\r\n100%\r";
        let user = capture(&mut Fragmented(data), None, |_| {}).unwrap();
        assert_eq!(user["output"], "downloading 50%\ndone\n100%");
    }

    #[test]
    fn rewritten_progress_costs_no_earlier_output() {
        // More rewritten text than a result holds, and one rewritten line longer than that.
        let mut data = "first\r\n".to_owned();
        (1..=6000).for_each(|n| data.push_str(&format!("\rdownloading {n}")));
        data.push_str(&format!("\n{}\rshort\ndone\r\n", "x".repeat(MAX_BYTES * 2)));
        // One byte a read splits every `\r\n`.
        for pipe in [&mut Fragmented(data.as_bytes()) as &mut dyn Read, &mut data.as_bytes()] {
            let result = capture(&mut { pipe }, None, |_| {}).unwrap();
            assert_eq!(result["output"], "first\ndownloading 6000\nshort\ndone\n");
            assert_eq!(result["truncated"], false);
            let path = result["fullOutputPath"].as_str().unwrap();
            assert_eq!(std::fs::read_to_string(path).unwrap(), data);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_full_screen_program_in_a_user_command_is_stopped() {
        let settings = Settings { cwd: std::env::temp_dir(), ..Default::default() };
        // Printing the switch and ending is fine; staying on that screen is not.
        let shown = run(&settings, "printf '\\033[?1049h'", Some(20.0), &Default::default(), |_| {});
        assert!(shown.is_ok(), "{shown:?}");
        let stayed = run(&settings, "printf '\\033[?1049h'; sleep 60", Some(20.0), &Default::default(), |_| {});
        assert!(stayed.unwrap_err().to_string().contains("full-screen program"));
    }

    #[test]
    fn decodes_character_and_escape_sequences_across_reads() {
        let data = b"\xff\x1b[31m\xe2\x82\xac\x1b[0m\0\r\t\x1b]0;hidden\x1b\\ok\xf0\x9f";
        let mut streamed = String::new();
        let result = capture(&mut Fragmented(data), None, |s| streamed.push_str(s)).unwrap();
        assert_eq!(streamed, "�€\r\tok");
        // What follows a carriage return replaces the line.
        assert_eq!(result["output"], "\tok");
        assert_eq!(result["truncated"], false);
    }

    #[test]
    fn strips_split_character_set_escapes_without_losing_plain_text() {
        let bytes = b"before\x1b(B\x1b[mnormal\x1b(0|line\x1b)Bafter\x1bX";
        let mut streamed = String::new();
        let result = capture(&mut Fragmented(bytes), None, |text| streamed.push_str(text)).unwrap();
        assert_eq!(streamed, "beforenormal|lineafterX");
        assert_eq!(result["output"].as_str(), Some(streamed.as_str()));
    }

    #[test]
    fn shell_output_strips_split_initial_bom_and_only_tools_flush_incomplete_utf8() {
        let bytes = b"\xef\xbb\xbfhello\xef\xbb\xbfworld\xe2\x82";
        for (tool, expected) in [
            (None, "hello\u{feff}world"),
            (Some("bash"), "hello\u{feff}world�"),
        ] {
            let mut streamed = String::new();
            let result =
                capture(&mut Fragmented(bytes), tool, |text| streamed.push_str(text)).unwrap();
            assert_eq!(streamed, expected);
            assert_eq!(result["output"], expected);
        }
    }

    #[test]
    fn line_limit_ignores_final_newline_and_spools_complete_output() {
        let exact = "a\n".repeat(MAX_LINES);
        let result = capture(&mut exact.as_bytes(), None, |_| {}).unwrap();
        assert_eq!(result["output"], exact.as_str());
        assert_eq!(result["truncated"], false);
        let overflow = format!("discard\n{exact}");
        let result = capture(&mut overflow.as_bytes(), None, |_| {}).unwrap();
        assert_eq!(result["output"], exact.trim_end());
        let path = result["fullOutputPath"].as_str().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), overflow);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn streamed_snapshots_share_final_truncation_and_output_file() {
        let input = "entry\n".repeat(MAX_LINES + 100);
        let (sender, receiver) = std::sync::mpsc::sync_channel(16);
        let result =
            capture_with_snapshots(&mut input.as_bytes(), Some("bash"), |_| {}, Some(sender))
                .unwrap();
        let snapshots: Vec<_> = receiver.into_iter().collect();
        let last = snapshots.last().unwrap();
        assert_eq!(last["truncation"], result["truncation"]);
        assert_eq!(last["output"], result["output"]);
        assert_eq!(last["fullOutputPath"], result["fullOutputPath"]);
        let path = result["fullOutputPath"].as_str().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), input);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn tool_snapshot_separates_display_and_structured_output_limits() {
        let long = "€".repeat(400_000);
        let result = capture(&mut long.as_bytes(), Some("bash"), |_| {}).unwrap();
        let path = result["fullOutputPath"].as_str().unwrap();
        let structured = structured_output(&result).unwrap();
        assert_eq!(structured["truncated"], true);
        assert_eq!(structured["full_output_path"], path);
        let text = structured["output"].as_str().unwrap();
        assert!(!text.contains(char::REPLACEMENT_CHARACTER));
        assert!(text.contains("[... 151424 bytes omitted ...]"));
        let truncation = &result["truncation"];
        assert_eq!(truncation["lastLinePartial"], true);
        assert_eq!(truncation["totalBytes"], 1_200_000);
        assert_eq!(truncation["outputBytes"], 51_198);
        assert_eq!(truncation["outputLines"], 1);
        assert!(
            display_tool_output(&result, "")
                .contains("[Showing last 50.0KB of line 1 (line is 1.1MB). Full output:")
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_long_last_line_keeps_its_length_when_it_ends_with_a_newline() {
        let long = "x".repeat(60_000);
        for input in [format!("{long}\n"), format!("short\n{long}\n")] {
            let result = capture(&mut input.as_bytes(), Some("bash"), |_| {}).unwrap();
            assert!(display_tool_output(&result, "").contains("(line is 58.6KB)"));
            std::fs::remove_file(result["fullOutputPath"].as_str().unwrap()).unwrap();
        }
    }

    #[test]
    fn tool_spools_original_bytes_across_lossy_decoding() {
        let mut raw = b"\x1b[31mred\x1b[0m\n".to_vec();
        raw.extend(vec![0xff; MAX_BYTES]);
        let result = capture(&mut raw.as_slice(), Some("bash"), |_| {}).unwrap();
        let path = result["fullOutputPath"].as_str().unwrap();
        assert_eq!(std::fs::read(path).unwrap(), raw);
        let structured = structured_output(&result).unwrap();
        assert_eq!(structured["output"], String::from_utf8_lossy(&raw).as_ref());
        assert_eq!(structured["truncated"], false);
        assert!(!structured.has_key("full_output_path"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn byte_limit_prefers_whole_lines_and_respects_utf8_boundaries() {
        let long = "€".repeat(MAX_BYTES / 3 + 20);
        for (input, expected) in [
            (format!("{long}\nend\n"), "end".to_owned()),
            (format!("{long}\n"), "€".repeat(MAX_BYTES / 3)),
        ] {
            let result = capture(&mut input.as_bytes(), None, |_| {}).unwrap();
            assert_eq!(result["output"], expected.as_str());
            std::fs::remove_file(result["fullOutputPath"].as_str().unwrap()).unwrap();
        }
    }

    #[test]
    fn git_bash_candidates_follow_upstream_search_order() {
        // Upstream getShellConfig searches ProgramFiles then ProgramFiles(x86),
        // skipping unset or empty values, before falling back to PATH.
        assert_eq!(
            git_bash_candidates(
                Some(r"C:\Program Files".into()),
                Some(r"C:\Program Files (x86)".into())
            ),
            vec![
                PathBuf::from(r"C:\Program Files").join(r"Git\bin\bash.exe"),
                PathBuf::from(r"C:\Program Files (x86)").join(r"Git\bin\bash.exe"),
            ]
        );
        assert_eq!(
            git_bash_candidates(None, Some(r"D:\PF86".into())),
            vec![PathBuf::from(r"D:\PF86").join(r"Git\bin\bash.exe")]
        );
        assert!(git_bash_candidates(Some("".into()), None).is_empty());
        assert!(git_bash_candidates(None, None).is_empty());
    }

    #[test]
    fn only_legacy_wsl_launchers_receive_shell_commands_on_stdin() {
        for path in [
            r"C:\Windows\System32\bash.exe",
            "d:/WINDOWS/Sysnative/Bash.EXE",
        ] {
            assert!(is_legacy_wsl_bash(Path::new(path)), "{path}");
        }
        for path in [
            r"C:\Program Files\Git\bin\bash.exe",
            r"\\server\Windows\System32\bash.exe",
            r"C:\custom\Windows\System32\bash.exe",
            r"C:\Windows\System32\bash.cmd",
        ] {
            assert!(!is_legacy_wsl_bash(Path::new(path)), "{path}");
        }
    }
}
