//! `typo dream` through the real binary, with a private config directory.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("typo-dream-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn typo(folder: &Path, args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(args)
        .current_dir(folder)
        .env("TYPO_AGENT_DIR", folder.join("agent"))
        .env("HOME", folder)
        .env("TYPO_OFFLINE", "1")
        .env_remove("TYPO_SESSION_DIR")
        .env_remove("PI_CODING_AGENT_SESSION_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A recorded session with one failed command and, after it, a correction.
fn record(sessions: &Path, started: &str, at: &str, error: &str, correction: &str) {
    std::fs::create_dir_all(sessions).unwrap();
    let message = |body: json::JsonValue| json::object! { "type": "message", "timestamp": at, "message": body }.dump();
    let lines = [
        json::object! { "type": "session", "timestamp": started }.dump(),
        message(json::object! { role: "user", content: "run it" }),
        message(json::object! { role: "assistant", content: [{ "type": "toolCall", id: "c", name: "bash", arguments: { command: "make" } }] }),
        message(json::object! { role: "toolResult", toolCallId: "c", toolName: "bash", isError: true, content: [{ "type": "text", text: error }] }),
        message(json::object! { role: "user", content: correction }),
    ];
    std::fs::write(sessions.join("one.jsonl"), lines.join("\n")).unwrap();
}

const NOW: &str = "2099-01-01T00:00:00.000Z";

#[test]
fn vault_values_are_hidden_even_where_the_digest_masks_or_clips_them() {
    let dir = scratch("secrets");
    let secret = "sk-abcd1234efgh5678ijkl";
    typo(&dir, &["secret", "set", "DEMO_KEY", "--stdin"], secret);
    let long = format!("no, {} {secret}", "x".repeat(125));
    record(&dir.join("s"), NOW, NOW, &format!("bad key {secret}"), &long);
    let digest = typo(&dir, &["dream", "--since", "all", "--dir", "s"], "");
    assert!(digest.contains("bad key [secret DEMO_KEY]"), "{digest}");
    assert!(!digest.contains("sk-abcd"), "{digest}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terminal_escapes_recorded_in_a_session_are_not_replayed() {
    let dir = scratch("escapes");
    record(&dir.join("s"), NOW, NOW, "bad \u{1b}]0;title\u{7}thing", "no, \u{1b}[2Jstop");
    let digest = typo(&dir, &["dream", "--since", "all", "--dir", "s"], "");
    assert!(digest.chars().all(|c| c == '\n' || !c.is_control()), "{digest:?}");
    assert!(digest.contains("thing"), "{digest}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_session_started_long_ago_still_counts_for_what_happened_in_the_window() {
    let dir = scratch("resumed");
    record(&dir.join("s"), "2020-01-01T00:00:00.000Z", NOW, "recent failure", "no, not that");
    let digest = typo(&dir, &["dream", "--dir", "s"], "");
    assert!(digest.contains("1 sessions") && digest.contains("recent failure"), "{digest}");
    record(&dir.join("s"), "2020-01-01T00:00:00.000Z", "2020-01-01T00:00:01.000Z", "old failure", "no");
    let digest = typo(&dir, &["dream", "--dir", "s"], "");
    assert!(digest.starts_with("No sessions found"), "{digest}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_session_folder_from_settings_is_the_one_read() {
    let dir = scratch("settings");
    record(&dir.join("elsewhere"), NOW, NOW, "from the configured folder", "no");
    std::fs::create_dir_all(dir.join("agent")).unwrap();
    let settings = json::object! { sessionDir: dir.join("elsewhere").to_string_lossy().as_ref() };
    std::fs::write(dir.join("agent/settings.json"), settings.dump()).unwrap();
    for command in ["dream", "journal"] {
        let out = typo(&dir, &[command, "--since", "all"], "");
        assert!(!out.contains("No sessions found") && !out.contains("No session activity"), "{command}: {out}");
    }
    assert!(typo(&dir, &["dream", "--since", "all"], "").contains("from the configured folder"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_named_journal_model_that_cannot_be_used_is_an_error_not_a_local_summary() {
    let dir = scratch("model");
    record(&dir.join("s"), NOW, NOW, "failure", "no");
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["journal", "--since", "all", "--dir", "s", "--model", "nope/nothing"])
        .current_dir(&dir)
        .env("TYPO_AGENT_DIR", dir.join("agent"))
        .env("HOME", &dir)
        .env("TYPO_OFFLINE", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{text}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("nope/nothing"), "{output:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
