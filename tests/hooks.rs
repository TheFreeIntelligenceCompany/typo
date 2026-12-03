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
