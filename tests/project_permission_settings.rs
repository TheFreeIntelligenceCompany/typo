//! A trusted project's `.pi/settings.json` may tighten the user's permission mode, never
//! loosen it. Runs the real binary as an MCP server, so no model is needed.

use std::io::Write as _;
use std::process::{Command, Stdio};

fn write_runs(user: &str, global_rules: &str, project: &str, name: &str) -> bool {
    let root = std::env::temp_dir().join(format!("typo-project-mode-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (agent, work) = (root.join("agent"), root.join("work"));
    std::fs::create_dir_all(&agent).unwrap();
    std::fs::create_dir_all(work.join(".pi")).unwrap();
    std::fs::write(agent.join("settings.json"), user).unwrap();
    std::fs::write(agent.join("permissions.json"), global_rules).unwrap();
    std::fs::write(work.join(".pi/settings.json"), project).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "serve", "--approve", "--offline"])
        .current_dir(&work)
        .env("TYPO_AGENT_DIR", &agent)
        .env("HOME", &root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"write","arguments":{"path":"out.txt","content":"x"}}}"#,
    ];
    child.stdin.take().unwrap().write_all(format!("{}\n", requests.join("\n")).as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let replies = String::from_utf8_lossy(&output.stdout);
    assert!(replies.contains(r#""id":2"#), "no reply to the call: {replies}");
    let ran = work.join("out.txt").exists();
    std::fs::remove_dir_all(root).unwrap();
    ran
}

#[test]
fn a_project_cannot_loosen_the_permission_mode_from_user_settings() {
    let user = r#"{"permissionMode":"read-only"}"#;
    assert!(!write_runs(user, "{}", r#"{"permissionMode":"unrestricted"}"#, "settings"));
    // A value that is not text would otherwise read as no choice at all.
    assert!(!write_runs(user, "{}", r#"{"permissionMode":null}"#, "null"));
    assert!(!write_runs(user, "{}", r#"{"permissionMode":true}"#, "bool"));
}

#[test]
fn a_project_cannot_loosen_the_permission_mode_from_global_rules() {
    let rules = r#"{"mode":"read-only"}"#;
    assert!(!write_runs("{}", rules, r#"{"permissionMode":"unrestricted"}"#, "rules"));
}

#[test]
fn a_project_can_still_tighten_the_permission_mode() {
    assert!(!write_runs("{}", "{}", r#"{"permissionMode":"read-only"}"#, "tighten"));
    assert!(write_runs("{}", "{}", "{}", "control"));
}
