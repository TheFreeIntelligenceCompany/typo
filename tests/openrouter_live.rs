//! Explicitly opt in to a billed provider request.
use std::process::{Command, Stdio};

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
