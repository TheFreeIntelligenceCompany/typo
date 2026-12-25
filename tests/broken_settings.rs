//! A settings file that cannot be read must not turn `read-only` or `ask` into
//! unrestricted. Runs the real binary as an MCP server, so no model is needed.

use std::io::Write as _;
use std::process::{Command, Stdio};

/// Whether a `write` call runs, and what stderr said.
fn write_runs(user: &str, project: &str, flags: &[&str], name: &str) -> (bool, String) {
    let root = std::env::temp_dir().join(format!("typo-broken-settings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (agent, work) = (root.join("agent"), root.join("work"));
    std::fs::create_dir_all(&agent).unwrap();
    std::fs::create_dir_all(work.join(".pi")).unwrap();
    std::fs::write(agent.join("settings.json"), user).unwrap();
    std::fs::write(work.join(".pi/settings.json"), project).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["mcp", "serve", "--approve", "--offline"])
        .args(flags)
        .current_dir(&work)
        .env("TYPO_AGENT_DIR", &agent)
        .env("HOME", &root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
    assert_eq!(std::fs::read_to_string(agent.join("settings.json")).unwrap(), user);
    std::fs::remove_dir_all(root).unwrap();
    (ran, String::from_utf8_lossy(&output.stderr).into_owned())
}

const SAID: &str = "Typo asks before every change until";

#[test]
fn an_unreadable_user_settings_file_asks_before_changes() {
    for (name, user) in [
        ("comma", r#"{"permissionMode":"read-only",}"#),
        ("bool", r#"{"permissionMode":true}"#),
        ("list", r#"{"permissionMode":["read-only"]}"#),
        ("array", r#"[{"permissionMode":"read-only"}]"#),
    ] {
        let (ran, stderr) = write_runs(user, "{}", &[], name);
        assert!(!ran, "{name}: {stderr}");
        assert_eq!(stderr.matches(SAID).count(), 1, "{name}: {stderr}");
        assert!(stderr.contains("settings.json"), "{name}: {stderr}");
    }
}

#[test]
fn a_broken_project_settings_file_does_not_loosen_the_mode() {
    for (name, project) in [("project-comma", "{\"permissionMode\":\"read-only\",}"), ("project-bool", r#"{"permissionMode":false}"#)] {
        let (ran, stderr) = write_runs("{}", project, &[], name);
        assert!(!ran && stderr.contains(SAID), "{name}: {stderr}");
    }
}

#[test]
fn a_broken_models_file_is_named_in_print_mode() {
    let root = std::env::temp_dir().join(format!("typo-broken-models-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let models = r#"{"providers":{"acme":{"baseUrl":"http://127.0.0.1:9/v1","api":"openai-completions","apiKey":"k","models":[{"id":"m1","contextWindow":"200000"}]}}}"#;
    std::fs::write(root.join("models.json"), models).unwrap();
    for flags in [&["--provider", "acme", "--model", "m1"][..], &[]] {
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--offline", "--no-session", "-p", "hi"])
            .args(flags)
            .current_dir(&root)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("TYPO_AGENT_DIR", &root)
            .env("HOME", &root)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("models.json error") && stderr.contains("contextWindow"), "{stderr}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn saving_a_settings_file_that_is_not_utf8_keeps_a_copy_as_it_was() {
    let root = std::env::temp_dir().join(format!("typo-latin1-settings-{}", std::process::id()));
    std::fs::create_dir_all(root.join("package/prompts")).unwrap();
    let before = b"{\"shellCommandPrefix\":\"caf\xe9\"}";
    std::fs::write(root.join("settings.json"), before).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["install", "./package"])
        .current_dir(&root)
        .env("TYPO_AGENT_DIR", &root)
        .env("PI_CODING_AGENT_DIR", &root)
        .env("HOME", &root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(std::fs::read(root.join("settings.json.bak")).unwrap(), before);
    assert!(std::fs::read_to_string(root.join("settings.json")).unwrap().contains("package"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_flag_or_a_good_file_is_unchanged() {
    let (ran, stderr) = write_runs("{broken", "{}", &["--permission-mode", "unrestricted"], "flag");
    assert!(ran && !stderr.contains(SAID), "{stderr}");
    for (name, user) in [("good", r#"{"permissionMode":"unrestricted"}"#), ("null", r#"{"permissionMode":null}"#), ("empty", "")] {
        let (ran, stderr) = write_runs(user, "{}", &[], name);
        assert!(ran && !stderr.contains(SAID), "{name}: {stderr}");
    }
}

/// Runs `typo --list-models` over one `models.json`, giving up after ten seconds.
fn list_models(name: &str, prepare: impl FnOnce(&std::path::Path)) -> std::process::Output {
    let root = std::env::temp_dir().join(format!("typo-list-models-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    prepare(&root.join("models.json"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--offline", "--list-models"])
        .current_dir(&root)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("TYPO_AGENT_DIR", &root)
        .env("HOME", &root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed().as_secs() >= 10 {
            child.kill().unwrap();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(root).unwrap();
    output
}

#[test]
fn a_model_id_with_control_characters_stays_on_its_row() {
    let output = list_models("control", |models| {
        let config = r#"{"providers":{"acme":{"baseUrl":"http://127.0.0.1:9/v1","api":"openai-completions","apiKey":"k","models":[{"id":"a\u001b]0;title\u0007\nfake-row"}]}}}"#;
        std::fs::write(models, config).unwrap();
    });
    let table = String::from_utf8_lossy(&output.stdout);
    assert!(!table.contains(['\u{1b}', '\u{7}']), "{table:?}");
    assert!(!table.lines().any(|line| line.starts_with("fake-row")), "{table:?}");
}

#[cfg(unix)]
#[test]
fn a_models_file_that_is_a_pipe_is_refused_not_waited_for() {
    let output = list_models("pipe", |models| {
        assert!(Command::new("mkfifo").arg(models).status().unwrap().success());
    });
    let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.code().is_some() && said.contains("not a regular file"), "{said}");
}
