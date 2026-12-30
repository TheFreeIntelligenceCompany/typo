//! Config hooks through the real binary. Nothing here needs a model: a prompt a hook blocks never
//! reaches one, and session hooks run around whatever else happens.
#![cfg(unix)]
use std::process::{Command, Output, Stdio};

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("typo-hooks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("agent")).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
    dir
}

fn script(dir: &std::path::Path, name: &str, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

fn run(dir: &std::path::Path, settings: &str, prompt: &str) -> Output {
    std::fs::write(dir.join("agent/settings.json"), settings).unwrap();
    Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["-p", prompt, "--no-session"])
        .current_dir(dir.join("work"))
        .env("TYPO_AGENT_DIR", dir.join("agent"))
        .env("HOME", dir)
        .env("TYPO_OFFLINE", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn a_blocked_prompt_never_reaches_a_model_and_the_reason_is_shown() {
    let dir = scratch("block");
    let hook = script(&dir, "block.sh", "cat >/dev/null; echo 'Not on Fridays.' >&2; exit 2");
    let out = run(
        &dir,
        &format!(r#"{{"hooks":{{"UserPromptSubmit":[{{"hooks":[{{"command":"{hook}"}}]}}]}}}}"#),
        "deploy now",
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Prompt blocked by a hook: Not on Fridays."), "{stderr}");
    assert!(!stderr.contains("API key") && !stderr.contains("No models"), "{stderr}");
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn session_hooks_see_the_event_and_the_prompt_hook_sees_the_prompt() {
    let dir = scratch("events");
    let log = dir.join("log.jsonl");
    let hook = script(&dir, "log.sh", &format!("cat >> {0}; echo >> {0}; exit 2", log.display()));
    let settings = format!(
        r#"{{"hooks":{{"SessionStart":[{{"hooks":[{{"command":"{hook}"}}]}}],
            "UserPromptSubmit":[{{"hooks":[{{"command":"{hook}"}}]}}],
            "SessionEnd":[{{"hooks":[{{"command":"{hook}"}}]}}]}}}}"#
    );
    run(&dir, &settings, "hello hooks");
    let events: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let value = json::parse(l).unwrap();
            assert!(value["session_id"].is_string() && value["cwd"].is_string(), "{l}");
            if value["hook_event_name"] == "UserPromptSubmit" {
                assert_eq!(value["prompt"], "hello hooks");
            }
            value["hook_event_name"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(events, ["SessionStart", "UserPromptSubmit", "SessionEnd"], "{events:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn project_hooks_run_only_in_a_trusted_project() {
    let dir = scratch("trust");
    let log = dir.join("project.log");
    let hook = script(&dir, "mark.sh", &format!("cat >/dev/null; echo ran >> {}; exit 2", log.display()));
    std::fs::create_dir_all(dir.join("work/.pi")).unwrap();
    std::fs::write(
        dir.join("work/.pi/settings.json"),
        format!(r#"{{"hooks":{{"UserPromptSubmit":[{{"hooks":[{{"command":"{hook}"}}]}}]}}}}"#),
    )
    .unwrap();
    // Untrusted (the default in a non-interactive run): the project's hooks are ignored.
    run(&dir, r#"{"defaultProjectTrust":"never"}"#, "hi");
    assert!(!log.exists(), "an untrusted project's hook must not run");
    run(&dir, r#"{"defaultProjectTrust":"always"}"#, "hi");
    assert!(log.exists(), "a trusted project's hook runs");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Start `typo -p` with a prompt hook (and a session-end hook) that records its PID and hangs.
fn hang(dir: &std::path::Path, event: &str) -> (std::process::Child, u32) {
    let pid = dir.join("hook.pid");
    // The command itself, so that `$$` is the leader of the hook's process group.
    let hang = format!("echo $$ > {0}.new; mv {0}.new {0}; sleep 40; true", pid.display());
    let ended = script(dir, "ended.sh", &format!("cat >/dev/null; echo ran > {}", dir.join("ended").display()));
    let mut hooks = json::object! {};
    if event != "SessionEnd" {
        hooks["SessionEnd"] = json::array![{hooks: [{command: ended.as_str()}]}];
    }
    hooks[event] = json::array![{hooks: [{command: hang.as_str()}]}];
    // A blocking prompt hook first, so that no model is ever needed.
    if event == "SessionEnd" {
        let block = script(dir, "block.sh", "cat >/dev/null; exit 2");
        hooks["UserPromptSubmit"] = json::array![{hooks: [{command: block.as_str()}]}];
    }
    std::fs::write(dir.join("agent/settings.json"), json::object! {hooks: hooks}.dump()).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["-p", "hello", "--no-session"])
        .current_dir(dir.join("work"))
        .env("TYPO_AGENT_DIR", dir.join("agent"))
        .env("HOME", dir)
        .env("TYPO_OFFLINE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(hook) = std::fs::read_to_string(&pid).ok().and_then(|text| text.trim().parse().ok()) {
            return (child, hook);
        }
        assert!(std::time::Instant::now() < deadline, "the hook never started");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn interrupt(child: &std::process::Child) {
    assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
}

fn exit_within(child: &mut std::process::Child, seconds: u64) -> Option<i32> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Whether the hook's process group still runs; stops it if so.
fn survived(hook: u32) -> bool {
    use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
    let group = Pid::from_raw(hook as i32).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while test_kill_process_group(group).is_ok() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let left = test_kill_process_group(group).is_ok();
    if left {
        let _ = kill_process_group(group, Signal::KILL);
    }
    left
}

#[test]
fn interrupting_stops_a_running_hook_and_session_end_hooks_still_run() {
    let dir = scratch("interrupt");
    let (mut child, hook) = hang(&dir, "UserPromptSubmit");
    interrupt(&child);
    let code = exit_within(&mut child, 15);
    assert!(!survived(hook), "the hook outlived Ctrl+C");
    assert_eq!(code, Some(130));
    assert!(dir.join("ended").exists(), "SessionEnd hooks run after an interrupt");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_interrupt_leaves_no_hook_behind() {
    let dir = scratch("twice");
    // The session-end hook is exempt from the first interrupt.
    let (mut child, hook) = hang(&dir, "SessionEnd");
    interrupt(&child);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none(), "one interrupt lets the session-end hook finish");
    interrupt(&child);
    let code = exit_within(&mut child, 15);
    assert!(!survived(hook), "the hook outlived typo");
    assert_eq!(code, Some(130));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hook_that_cannot_be_installed_is_reported_at_start() {
    let dir = scratch("warned");
    let out = run(&dir, r#"{"hooks":{"PreToolUse":[{"matcher":"(","hooks":[{"command":"exit 2"}]}],
        "UserPromptSubmit":[{"hooks":[{"command":"exit 2"}]}]}}"#, "hello");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Warning: hooks: user settings: PreToolUse: invalid matcher"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reload_names_a_settings_file_it_cannot_read() {
    const SCRIPT: &str = r##"
import os, pathlib, pty, re, select, subprocess, sys, tempfile, time
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    (root / "settings.json").write_text("{}")
    env = {"PATH": os.environ["PATH"], "HOME": temp, "TYPO_AGENT_DIR": temp, "TYPO_SKIP_ONBOARDING": "1", "PI_OFFLINE": "1", "TERM": "xterm-256color"}
    m, s = pty.openpty()
    p = subprocess.Popen([sys.argv[1], "--no-session"], stdin=s, stdout=s, stderr=s, env=env, cwd=temp, preexec_fn=os.setsid)
    os.close(s)
    buf = bytearray()
    def wait(needle):
        end = time.monotonic() + 20
        while needle not in re.sub(r"\x1b(\[[0-9;?<>=]*[A-Za-z]|\][^\x07\x1b]*(\x07|\x1b\\))", "", buf.decode("utf8", "replace")):
            assert time.monotonic() < end, buf[-3000:]
            if select.select([m], [], [], 0.05)[0]: buf.extend(os.read(m, 65536))
    try:
        wait("/help commands")
        (root / "settings.json").write_text('{"hooks":{')
        os.write(m, b"/reload\r")
        wait("settings.json error (kept the previous settings)")
    finally:
        p.kill(); p.wait(); os.close(m)
"##;
    let output = Command::new("python3").args(["-I", "-c", SCRIPT, env!("CARGO_BIN_EXE_typo")]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
