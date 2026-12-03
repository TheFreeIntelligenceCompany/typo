//! A customizable status line: a command whose output is shown under the built-in footer.
//!
//! Configure it in settings.json, in the same shape Claude Code uses:
//!
//! ```json
//! { "statusLine": { "type": "command", "command": "~/bin/statusline.sh", "refreshInterval": 30 } }
//! ```
//!
//! The command gets one JSON object on standard input (session, model, directory, git branch,
//! token totals, cost, context use) and prints up to three lines, ANSI colors allowed. It runs in
//! the background whenever that object changes, and every `refreshInterval` seconds if set, so it
//! never slows the prompt.
use json::{JsonValue as Value, object};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAX_LINES: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(3);
/// A burst of events (a streaming reply updates totals constantly) runs the command at most this often.
const MIN_GAP: Duration = Duration::from_millis(300);

#[derive(Default)]
struct State {
    lines: Vec<String>,
    last_input: String,
    last_run: Option<Instant>,
    busy: bool,
}

pub(crate) struct StatusLine {
    command: String,
    refresh: Option<Duration>,
    state: Mutex<State>,
}

impl std::fmt::Debug for StatusLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatusLine").field("command", &self.command).finish()
    }
}

impl StatusLine {
    /// `"statusLine": "cmd"` or `{ "type": "command", "command": "cmd", "refreshInterval": 30 }`.
    pub(crate) fn from_settings(setting: &Value) -> Option<Arc<Self>> {
        let (command, refresh) = if let Some(command) = setting.as_str() {
            (command, None)
        } else if setting.is_object() && setting["type"].as_str().is_none_or(|t| t == "command") {
            (setting["command"].as_str()?, setting["refreshInterval"].as_f64().filter(|s| *s >= 1.0).map(Duration::from_secs_f64))
        } else {
            return None;
        };
        let command = command.trim();
        (!command.is_empty()).then(|| Arc::new(Self { command: command.to_owned(), refresh, state: Mutex::new(State::default()) }))
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.state.lock().map(|s| s.lines.clone()).unwrap_or_default()
    }

    /// Run the command in the background if `input` changed or a refresh is due.
    pub(crate) fn update(self: &Arc<Self>, input: &Value, cwd: &Path) {
        let text = input.dump();
        let Ok(mut state) = self.state.lock() else { return };
        let changed = state.last_input != text;
        let due = self.refresh.is_some_and(|every| state.last_run.is_none_or(|at| at.elapsed() >= every));
        let spaced = state.last_run.is_none_or(|at| at.elapsed() >= MIN_GAP);
        if state.busy || !(changed || due) || !spaced {
            return;
        }
        state.busy = true;
        state.last_input = text.clone();
        state.last_run = Some(Instant::now());
        drop(state);
        let me = Arc::clone(self);
        let cwd = cwd.to_path_buf();
        let _ = thread::Builder::new().name("typo-statusline".into()).spawn(move || {
            let lines = run(&me.command, &text, &cwd);
            if let Ok(mut state) = me.state.lock() {
                if let Some(lines) = lines {
                    state.lines = lines;
                }
                state.busy = false;
                state.last_run = Some(Instant::now());
            }
        });
    }
}

fn shell(command: &str) -> Command {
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
        cmd
    }
}

/// `None` keeps the previous lines: a command that fails or times out should not blank the line.
fn run(command: &str, input: &str, cwd: &Path) -> Option<Vec<String>> {
    let mut cmd = shell(command);
    cmd.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().ok()?;
    if let Some(mut pipe) = child.stdin.take() {
        let data = input.to_owned();
        thread::spawn(move || {
            let _ = pipe.write_all(data.as_bytes());
        });
    }
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = (&mut stdout).take(64 * 1024).read_to_end(&mut bytes);
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() >= deadline => {
                #[cfg(unix)]
                {
                    use rustix::process::{Pid, Signal, kill_process_group};
                    let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
        }
    }
    Some(clean(&reader.join().ok()?))
}

/// The first few non-empty lines, with every control sequence except colors removed.
fn clean(output: &str) -> Vec<String> {
    output
        .lines()
        .map(colors_only)
        .map(|line| line.trim_end().to_owned())
        .filter(|line| !line.trim().is_empty())
        .take(MAX_LINES)
        .collect()
}

/// Keep text and color (SGR) sequences; drop every other escape sequence and control character,
/// so a status line cannot retitle the window, move the cursor or write to the clipboard.
fn colors_only(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            if c == '\t' || !c.is_control() {
                out.push(c);
            }
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                let mut body = String::new();
                let mut end = None;
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        end = Some(next);
                        break;
                    }
                    body.push(next);
                }
                if end == Some('m') && body.chars().all(|b| b.is_ascii_digit() || b == ';' || b == ':') {
                    out.push_str(&format!("\x1b[{body}m"));
                }
            }
            Some(']' | 'P' | '_' | '^' | 'X') => {
                // A string sequence runs to BEL or ESC \.
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\x07' || (next == '\x1b' && chars.peek() == Some(&'\\')) {
                        if next == '\x1b' {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            _ => {
                chars.next();
            }
        }
    }
    out
}

/// What the command receives on standard input.
pub(crate) struct Info<'a> {
    pub session_id: &'a str,
    pub transcript_path: Option<PathBuf>,
    pub cwd: &'a Path,
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub branch: Option<&'a str>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
    pub context_percent: Option<f64>,
    pub context_window: u64,
    pub permission_mode: &'a str,
}

impl Info<'_> {
    pub(crate) fn to_json(&self) -> Value {
        let mut value = object! {
            session_id: self.session_id,
            cwd: self.cwd.to_string_lossy().as_ref(),
            version: env!("CARGO_PKG_VERSION"),
            model: { id: self.model.unwrap_or(""), provider: self.provider.unwrap_or(""), display_name: self.model.unwrap_or("") },
            workspace: { current_dir: self.cwd.to_string_lossy().as_ref(), project_dir: crate::hooks::project_dir(self.cwd).to_string_lossy().as_ref() },
            git: { branch: self.branch },
            tokens: { input: self.input_tokens, output: self.output_tokens, cache_read: self.cache_read_tokens, cache_write: self.cache_write_tokens },
            cost: { total_cost_usd: (self.cost_usd * 1e6).round() / 1e6 },
            context: { window: self.context_window, used_percentage: self.context_percent },
            permission_mode: self.permission_mode,
        };
        if let Some(path) = &self.transcript_path {
            value["transcript_path"] = path.to_string_lossy().as_ref().into();
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_or_a_command_object_configures_it_and_nothing_else_does() {
        let parse = |text: &str| StatusLine::from_settings(&json::parse(text).unwrap());
        assert!(parse(r#""echo hi""#).is_some());
        assert!(parse(r#"{"type":"command","command":"echo hi","refreshInterval":30}"#).is_some());
        assert!(parse(r#"{"command":"echo hi"}"#).is_some());
        assert!(parse(r#"{"type":"command","command":"   "}"#).is_none());
        assert!(parse(r#"{"type":"script","command":"x"}"#).is_none());
        assert!(parse("null").is_none() && parse("5").is_none());
    }

    #[test]
    fn output_is_trimmed_to_three_lines_with_only_colors_kept() {
        let lines = clean("\x1b[32mgreen\x1b[0m   \n\nsecond\x1b]0;title\x07\nthird\x1b[2J\x1b[31;1mred\nfourth\n");
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], "\x1b[32mgreen\x1b[0m");
        assert_eq!(lines[1], "second");
        assert_eq!(lines[2], "third\x1b[31;1mred", "cursor and clear sequences are dropped, colors kept");
    }

    #[cfg(unix)]
    #[test]
    fn the_command_gets_the_json_and_a_failing_or_slow_one_keeps_the_old_lines() {
        let dir = std::env::temp_dir();
        let got = run(r#"cat | tr -d '\n' | sed 's/.*"session_id":"\([^"]*\)".*/id=\1/'"#, r#"{"session_id":"abc"}"#, &dir).unwrap();
        assert_eq!(got, ["id=abc"]);
        assert!(run("exit 3", "{}", &dir).is_none(), "a failing command must not blank the line");
        let started = Instant::now();
        assert!(run("sleep 30", "{}", &dir).is_none());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn updates_run_in_the_background_only_when_the_input_changed() {
        let status = StatusLine::from_settings(&json::parse(r#""echo \"ran $(date +%s%N)\"""#).unwrap()).unwrap();
        let dir = std::env::temp_dir();
        status.update(&object! { a: 1 }, &dir);
        for _ in 0..100 {
            if !status.lines().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let first = status.lines();
        assert_eq!(first.len(), 1, "{first:?}");
        thread::sleep(Duration::from_millis(400));
        status.update(&object! { a: 1 }, &dir);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(status.lines(), first, "same input: not run again");
        status.update(&object! { a: 2 }, &dir);
        for _ in 0..100 {
            if status.lines() != first {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("a changed input should run it again");
    }
}
