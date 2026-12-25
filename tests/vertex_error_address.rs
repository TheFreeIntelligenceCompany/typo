//! An unreachable Vertex is named by the address asked, not the catalog's template.

#[test]
fn an_unreachable_vertex_names_the_host_that_was_asked() {
    let home = std::env::temp_dir().join(format!("typo-vertex-address-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".pi/agent")).unwrap();
    std::fs::write(home.join(".pi/agent/settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    // Nothing listens on port 1, so no request leaves this computer.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--provider", "google-vertex", "--model", "gemini-2.5-flash", "--no-session", "-p", "hi"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", &home)
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("GOOGLE_CLOUD_API_KEY", "test-123")
        .current_dir(&home)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    std::fs::remove_dir_all(home).unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("(aiplatform.googleapis.com)"), "{error}");
}
