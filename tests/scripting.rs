//! What a script relies on, through the real binary and real processes. Nothing here
//! calls a model: RPC and MCP run the real tools directly, and an extension command
//! takes a `-p` run through startup without a request.
#![cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const EXTENSION: &str = r#"export default pi => pi.registerCommand("noop", {handler: () => {}});"#;

struct Home(PathBuf);
impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-scripting-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".typo/agent")).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        std::fs::write(dir.join("noop.mjs"), EXTENSION).unwrap();
        Self(dir)
    }
    fn work(&self) -> PathBuf {
        self.0.join("work")
    }
    fn typo(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("TYPO_OFFLINE", "1")
            .env("TYPO_SKIP_ONBOARDING", "1")
            // Typo wants a key before it starts; no request is ever made with it.
            .env("OPENAI_API_KEY", "unused")
            .current_dir(self.work())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }
    fn run(&self, args: &[&str]) -> Output {
        self.typo(args).output().unwrap()
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(60), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The pid a command wrote, once it has.
fn pid(file: &Path) -> String {
    let mut pid = String::new();
    wait_until("a pid file", || {
        pid = std::fs::read_to_string(file).unwrap_or_default().trim().to_owned();
        !pid.is_empty()
    });
    pid
}

fn assert_gone(pid: &str) {
    wait_until(&format!("process {pid} to end"), || {
        !Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
    });
}

fn signal(child: &Child, name: &str) {
    assert!(Command::new("kill").args([name, &child.id().to_string()]).status().unwrap().success());
}

fn code_after(mut child: Child) -> Option<i32> {
    wait_until("typo to exit", || child.try_wait().unwrap().is_some());
    child.wait().unwrap().code()
}

fn mcp_bash(child: &mut Child, command: &str) {
    let request = json::object! {jsonrpc:"2.0",id:1,method:"tools/call",
        params:{name:"bash",arguments:{command:command}}};
    writeln!(child.stdin.as_mut().unwrap(), "{}", request.dump()).unwrap();
}

#[test]
fn mcp_serve_stops_the_running_command_when_stdin_closes() {
    let home = Home::new("mcp-eof");
    let mut child = home.typo(&["mcp", "serve"]).stdin(Stdio::piped()).spawn().unwrap();
    mcp_bash(&mut child, "echo $$ > fg.pid; exec sleep 60");
    let foreground = pid(&home.work().join("fg.pid"));
    drop(child.stdin.take());
    assert_eq!(code_after(child), Some(0));
    assert_gone(&foreground);
}

#[test]
fn a_signalled_mcp_serve_stops_the_running_command() {
    for (name, expected) in [("-TERM", 143), ("-INT", 130), ("-HUP", 129)] {
        let home = Home::new(&format!("mcp{name}"));
        let mut child = home.typo(&["mcp", "serve"]).stdin(Stdio::piped()).spawn().unwrap();
        mcp_bash(&mut child, "echo $$ > fg.pid; exec sleep 60");
        let foreground = pid(&home.work().join("fg.pid"));
        signal(&child, name);
        assert_eq!(code_after(child), Some(expected));
        assert_gone(&foreground);
    }
}

#[test]
fn an_interrupted_rpc_server_stops_the_running_command() {
    let home = Home::new("rpc-int");
    let mut child = home.typo(&["--mode", "rpc"]).stdin(Stdio::piped()).spawn().unwrap();
    let request = json::object! {type:"bash",command:"echo $$ > fg.pid; exec sleep 60"};
    writeln!(child.stdin.as_mut().unwrap(), "{}", request.dump()).unwrap();
    let foreground = pid(&home.work().join("fg.pid"));
    signal(&child, "-INT");
    assert_eq!(code_after(child), Some(130));
    assert_gone(&foreground);
}

#[test]
fn a_quit_signal_to_rpc_stops_the_running_command() {
    let home = Home::new("rpc-quit");
    let mut child = home.typo(&["--mode", "rpc"]).stdin(Stdio::piped()).spawn().unwrap();
    let request = json::object! {type:"bash",command:"echo $$ > fg.pid; exec sleep 60"};
    writeln!(child.stdin.as_mut().unwrap(), "{}", request.dump()).unwrap();
    let foreground = pid(&home.work().join("fg.pid"));
    signal(&child, "-QUIT");
    assert_eq!(code_after(child), Some(131));
    assert_gone(&foreground);
}

#[test]
fn unknown_tool_names_are_named_on_stderr_and_known_ones_are_not() {
    let home = Home::new("tools");
    let noop = home.0.join("noop.mjs");
    let noop = noop.to_str().unwrap();
    let output = home.run(&["-e", noop, "-p", "/noop", "-xt", "bsh,web_search,mcp__docs__search"]);
    let stderr = text(&output.stderr);
    assert!(stderr.contains("Warning: --exclude-tools names no tool: bsh\n"), "{stderr}");
    assert!(output.status.success() && output.stdout.is_empty(), "{stderr}");
    let known = home.run(&["-e", noop, "-p", "/noop", "-t", "bash,read,subagent,classify,scheduled_job"]);
    assert!(!text(&known.stderr).contains("names no tool"), "{}", text(&known.stderr));
}

#[test]
fn a_cron_job_cannot_be_named_all_or_hold_control_characters() {
    let home = Home::new("cron-names");
    for name in ["all", "ALL", "red\u{1b}[31m"] {
        let added = home.run(&["cron", "add", "1h", "hello", "--name", name]);
        assert!(!added.status.success(), "{name:?}: {}", text(&added.stdout));
    }
    assert!(home.run(&["cron", "add", "1h", "All"]).status.success());
    assert!(home.run(&["cron", "add", "1h", "keep me"]).status.success());
    let removed = home.run(&["cron", "rm", "All job"]);
    assert!(text(&removed.stdout).contains("Removed 1 job: "), "{}{}", text(&removed.stdout), text(&removed.stderr));
    let many = home.run(&["cron", "next", "100000000"]);
    assert!(!many.status.success() && text(&many.stderr).contains("at most 1000"), "{}", text(&many.stderr));
}

#[test]
fn a_reader_that_has_gone_ends_a_command_quietly() {
    let home = Home::new("closed-pipe");
    for args in [&["guide"][..], &["cron", "list"], &["secret", "list"], &["--help"], &["cron", "--help"]] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = home.typo(args).stdout(writer).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{args:?}: {}", text(&output.stderr));
        assert!(!text(&output.stderr).contains("panicked"), "{args:?}: {}", text(&output.stderr));
    }
}

#[test]
fn a_piped_prompt_is_not_read_as_the_answer_to_the_fork_question() {
    let home = Home::new("fork-question");
    let sessions = home.0.join("sessions");
    let elsewhere = sessions.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let header = json::object! {"type":"session",version:3,id:"abc123",cwd:"/somewhere/else",
        timestamp:"2026-01-01T00:00:00.000Z"};
    std::fs::write(elsewhere.join("abc123.jsonl"), format!("{}\n", header.dump())).unwrap();
    // The default layout, one folder per project, under this agent folder.
    let default = home.0.join(".typo/agent/sessions/--somewhere-else--");
    std::fs::create_dir_all(&default).unwrap();
    std::fs::copy(elsewhere.join("abc123.jsonl"), default.join("abc123.jsonl")).unwrap();
    for mode in ["text", "json"] {
        let mut child = home.typo(&["--mode", mode, "-p", "--session", "abc123"]).stdin(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"yes\n").unwrap();
        let output = child.wait_with_output().unwrap();
        let stderr = text(&output.stderr);
        assert!(!output.status.success(), "{stderr}");
        assert!(stderr.contains("--fork abc123"), "{stderr}");
        assert!(output.stdout.is_empty(), "{}", text(&output.stdout));
    }
}

#[test]
fn script_mistakes_get_a_message_that_says_what_to_do() {
    let home = Home::new("messages");
    let equals = home.run(&["-p", "hello", "--model=gpt", "--provider=openai"]);
    let stderr = text(&equals.stderr);
    assert!(!equals.status.success() && stderr.contains("write --model followed by a space"), "{stderr}");
    assert!(stderr.contains("write --provider followed by a space"), "{stderr}");
    assert!(!stderr.contains("Unknown option"), "{stderr}");

    std::fs::write(home.0.join(".typo/agent/auth.json"), r#"{"openai":{"type":"api_key","key":"   "}}"#).unwrap();
    let check = home.run(&["auth", "check", "--provider", "openai", "--json"]);
    assert!(text(&check.stdout).contains("not_ready"), "{}", text(&check.stdout));

    let gone = home.0.join("gone");
    std::fs::create_dir(&gone).unwrap();
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "rmdir \"$PWD\" && exec \"$0\" -p hello", env!("CARGO_BIN_EXE_typo")])
        .env_clear()
        .env("HOME", &home.0)
        .current_dir(&gone);
    let output = command.output().unwrap();
    assert!(text(&output.stderr).contains("The current folder no longer exists"), "{}", text(&output.stderr));
}

#[test]
fn a_session_that_cannot_be_written_is_named_by_path() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new("read-only");
    let locked = home.0.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    let output = home.run(&["-p", "hello", "--session-dir", locked.join("in").to_str().unwrap()]);
    let stderr = text(&output.stderr);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!output.status.success() && stderr.contains(locked.to_str().unwrap()), "{stderr}");
}

#[test]
fn a_signal_while_stdin_is_still_open_stops_the_mcp_servers() {
    for (name, expected) in [("-TERM", 143), ("-INT", 130)] {
        let home = Home::new(&format!("open-stdin{name}"));
        // A server that never answers and ignores its closed stdin.
        let server = json::object! {mcpServers:{stuck:{command:"/bin/sh",args:["-c","echo $$ > mcp.pid; exec sleep 60"]}}};
        std::fs::write(home.0.join(".typo/agent/mcp.json"), server.dump()).unwrap();
        let child = home.typo(&["-p"]).stdin(Stdio::piped()).spawn().unwrap();
        let server = pid(&home.work().join("mcp.pid"));
        std::thread::sleep(Duration::from_secs(1));
        signal(&child, name);
        assert_eq!(code_after(child), Some(expected));
        assert_gone(&server);
    }
}

#[test]
fn a_signal_while_an_attached_pipe_is_silent_ends_the_run() {
    let home = Home::new("silent-attachment");
    assert!(Command::new("mkfifo").arg(home.work().join("pipe")).status().unwrap().success());
    let child = home.typo(&["-p", "@pipe", "hi"]).spawn().unwrap();
    // Opening the pipe waits until Typo reads it; nothing is ever written.
    let _pipe = std::fs::OpenOptions::new().write(true).open(home.work().join("pipe")).unwrap();
    signal(&child, "-TERM");
    assert_eq!(code_after(child), Some(143));
}

#[test]
fn broken_rules_and_mcp_config_are_said_at_start() {
    let home = Home::new("start-problems");
    let agent = home.0.join(".typo/agent");
    std::fs::write(agent.join("permissions.json"), r#"{"deny":["#).unwrap();
    std::fs::write(agent.join("mcp.json"), r#"{"mcpServers":{},}"#).unwrap();
    let noop = home.0.join("noop.mjs");
    for mode in [&["-p"][..], &["--mode", "json"][..]] {
        let output = home.run(&[&["-e", noop.to_str().unwrap()][..], mode, &["/noop"][..]].concat());
        let stderr = text(&output.stderr);
        assert!(stderr.contains("permissions.json could not be read") && stderr.contains("every tool is refused"), "{stderr}");
        assert!(stderr.contains("config error: ") && stderr.contains("mcp.json"), "{stderr}");
    }
}

#[test]
fn a_bad_session_folder_or_trust_list_is_named() {
    let home = Home::new("bad-places");
    let output = home.run(&["-p", "hi", "--session-dir", "/dev/null"]);
    let stderr = text(&output.stderr);
    assert!(!output.status.success() && stderr.contains("--session-dir: /dev/null is not a folder"), "{stderr}");
    let trust = home.0.join(".typo/agent/trust.json");
    std::fs::create_dir_all(home.work().join(".pi")).unwrap();
    std::fs::write(home.work().join(".pi/settings.json"), "{}").unwrap();
    for bytes in [&b"[]"[..], &b"{\"a\":\"\xff\"}"[..]] {
        std::fs::write(&trust, bytes).unwrap();
        let output = home.run(&["-p", "hi"]);
        let stderr = text(&output.stderr);
        assert!(!output.status.success() && stderr.contains(trust.to_str().unwrap()), "{stderr}");
    }
}

#[test]
fn files_that_are_not_sessions_or_workflows_never_hang() {
    let home = Home::new("odd-files");
    let pipe = home.work().join("pipe.jsonl");
    let workflows = home.0.join(".typo/agent/workflows");
    std::fs::create_dir_all(&workflows).unwrap();
    for path in [&pipe, &workflows.join("stuck.json")] {
        assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
    }
    std::os::unix::fs::symlink("/dev/zero", workflows.join("endless.json")).unwrap();
    for flag in ["--session", "--fork"] {
        let mut child = home.typo(&["-p", "hello", flag, "./pipe.jsonl"]).spawn().unwrap();
        wait_until("typo to refuse a pipe", || child.try_wait().unwrap().is_some());
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success() && text(&output.stderr).contains("Not a session file"), "{}", text(&output.stderr));
    }
    let child = home.typo(&["workflow", "list"]).spawn().unwrap();
    assert_eq!(code_after(child), Some(0));
}

#[test]
fn a_session_with_a_byte_order_mark_opens_and_a_looping_one_is_named() {
    let home = Home::new("session-files");
    let work = home.work().canonicalize().unwrap();
    let header = json::object! {"type":"session",version:3,id:"bom",cwd:work.to_str().unwrap()};
    std::fs::write(work.join("bom.jsonl"), format!("\u{feff}{}\n", header.dump())).unwrap();
    let noop = home.0.join("noop.mjs");
    let opened = home.run(&["-e", noop.to_str().unwrap(), "-p", "/noop", "--session", "./bom.jsonl"]);
    assert!(opened.status.success(), "{}", text(&opened.stderr));
    let entry = r#"{"type":"message","id":"a","parentId":"a","message":{"role":"user","content":"x"}}"#;
    std::fs::write(work.join("loop.jsonl"), format!("{}\n{entry}\n", header.dump())).unwrap();
    let looped = home.run(&["-p", "hello", "--session", "./loop.jsonl"]);
    let stderr = text(&looped.stderr);
    assert!(!looped.status.success() && stderr.contains("loop.jsonl") && stderr.contains("/new"), "{stderr}");
}

/// A workflow file's control codes are not sent to the terminal.
#[test]
fn workflow_listing_prints_no_control_codes() {
    let home = std::env::temp_dir().join(format!("typo-wf-esc-{}", std::process::id()));
    let folder = home.join(".pi/workflows");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("x.json"),
        r#"{"name":"x","description":"a\u001b]0;T\u0007\u001b[2Jb","steps":[{"id":"a","prompt":"p\u001b[?1049h"}]}"#,
    )
    .unwrap();
    for args in [vec!["workflow", "list"], vec!["workflow", "show", "x"]] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(&args)
            .current_dir(&home)
            .env_clear()
            .env("HOME", &home)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("x"), "{out:?}");
        assert!(!text.contains('\x1b') && !text.contains('\x07'), "{text:?}");
    }
    let _ = std::fs::remove_dir_all(&home);
}
