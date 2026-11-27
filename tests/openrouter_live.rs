//! Explicitly opt in to a billed provider request.
use json::JsonValue;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

#[test]
#[ignore = "requires network access and OPENROUTER_API_KEY"]
fn real_openrouter_text_completion() {
    let key = std::env::var("OPENROUTER_API_KEY").expect("OPENROUTER_API_KEY is required");
    assert!(!key.is_empty(), "OPENROUTER_API_KEY must be nonempty");
    let sandbox = std::env::temp_dir().join(format!("pi-port-live-{}", std::process::id()));
    std::fs::create_dir(&sandbox).unwrap();
    let model = std::env::var("PI_PORT_LIVE_MODEL").unwrap_or_else(|_| "openai/gpt-4o-mini".into());
    let output = Command::new(env!("CARGO_BIN_EXE_pi-port"))
        .current_dir(&sandbox)
        .env("PI_CODING_AGENT_DIR", sandbox.join("agent"))
        .args([
            "-p",
            "--no-session",
            "--no-tools",
            "--no-context-files",
            "--provider",
            "openrouter",
            "--model",
            &model,
            "Reply with exactly the word PONG.",
        ])
        .stdin(Stdio::null())
        .output();
    std::fs::remove_dir_all(sandbox).unwrap();
    let output = output.unwrap();
    assert!(
        output.status.success(),
        "provider request failed ({})",
        output.status
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "PONG");
}

#[test]
#[ignore = "requires network access and OPENROUTER_API_KEY"]
fn real_openrouter_streams_a_tool_round_trip_and_resumes() {
    struct Workspace(PathBuf);
    impl Drop for Workspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    assert!(
        std::env::var("OPENROUTER_API_KEY").is_ok_and(|key| !key.is_empty()),
        "OPENROUTER_API_KEY is required"
    );
    let path = std::env::temp_dir().join(format!("pi-port-live-tool-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let workspace = Workspace(path);
    let marker = "lumen-68453";
    fs::write(workspace.0.join("marker.txt"), marker).unwrap();
    let model = std::env::var("PI_PORT_LIVE_MODEL").unwrap_or_else(|_| "openai/gpt-4o-mini".into());
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_pi-port"))
            .current_dir(&workspace.0)
            .env("PI_CODING_AGENT_DIR", workspace.0.join("agent"))
            .env("PI_CODING_AGENT_SESSION_DIR", workspace.0.join("sessions"))
            .args([
                "--mode",
                "json",
                "--offline",
                "--no-extensions",
                "--no-skills",
                "--no-context-files",
                "--provider",
                "openrouter",
                "--model",
                &model,
            ])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "provider request failed ({})",
            output.status
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect::<Vec<_>>()
    };
    let check_reply = |events: &[JsonValue]| {
        let end = events
            .iter()
            .rfind(|event| event["type"] == "agent_end")
            .unwrap();
        let assistant = end["messages"].members().last().unwrap();
        assert_eq!(assistant["stopReason"], "stop");
        let reply: String = assistant["content"]
            .members()
            .filter_map(|block| block["text"].as_str())
            .collect();
        assert_eq!(reply.trim(), marker);
    };

    let first = run(&["Use the read tool to read marker.txt. Reply with only the contents."]);
    assert!(first.iter().any(|event| event["type"] == "message_update"));
    assert!(
        first.iter().any(|event| {
            event["type"] == "tool_execution_start" && event["toolName"] == "read"
        })
    );
    check_reply(&first);
    let resumed = run(&[
        "--continue",
        "From our conversation, repeat the exact marker again. No tools.",
    ]);
    assert_eq!(first[0]["id"], resumed[0]["id"]);
    assert!(
        !resumed
            .iter()
            .any(|event| event["type"] == "tool_execution_start")
    );
    check_reply(&resumed);
}
