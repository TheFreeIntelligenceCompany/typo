//! `typo secret` end to end through the real binary, with a private config directory.
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn typo(folder: &std::path::Path, args: &[&str], input: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(args)
        .env("TYPO_AGENT_DIR", folder.join("agent"))
        .env("HOME", folder)
        .env("TYPO_OFFLINE", "1")
        .env_remove("DEMO_SECRET_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(input) = input {
        // A command that rejects its arguments can exit before reading; callers check its output.
        if let Err(error) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
        }
    } else {
        drop(child.stdin.take());
    }
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("typo-secret-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn values_go_in_by_stdin_and_never_come_back_out_in_listings() {
    let dir = scratch("list");
    let stored = typo(&dir, &["secret", "set", "DOCS_TOKEN", "--stdin"], Some("tok-abc-123\n"));
    assert!(stored.status.success(), "{}", text(&stored.stderr));
    let message = text(&stored.stdout);
    assert!(message.contains("Stored DOCS_TOKEN (11 characters)"), "{message}");
    assert!(!message.contains("tok-abc-123"));

    let listing = typo(&dir, &["secret", "list"], None);
    let listing = text(&listing.stdout);
    assert!(listing.contains("DOCS_TOKEN  11 characters"), "{listing}");
    assert!(!listing.contains("tok-abc-123"));
    let json = text(&typo(&dir, &["secret", "list", "--json"], None).stdout);
    assert!(json.contains("\"name\":\"DOCS_TOKEN\"") && !json.contains("tok-abc-123"), "{json}");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("agent/secrets.json")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn get_prints_to_a_pipe_and_missing_or_invalid_names_fail() {
    let dir = scratch("get");
    typo(&dir, &["secret", "set", "API_KEY", "--stdin"], Some("value with spaces\n\nsecond line"));
    let got = typo(&dir, &["secret", "get", "API_KEY"], None);
    assert_eq!(text(&got.stdout), "value with spaces\n\nsecond line");
    assert!(!typo(&dir, &["secret", "get", "NOPE"], None).status.success());
    let bad = typo(&dir, &["secret", "set", "1bad", "--stdin"], Some("x"));
    assert!(!bad.status.success());
    assert!(text(&bad.stderr).contains("letters, digits and underscores"));
    let empty = typo(&dir, &["secret", "set", "EMPTY", "--stdin"], Some("\n"));
    assert!(!empty.status.success());
    let removed = typo(&dir, &["secret", "rm", "API_KEY"], None);
    assert!(removed.status.success());
    assert!(!typo(&dir, &["secret", "rm", "API_KEY"], None).status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn run_puts_secrets_in_the_environment_and_passes_the_exit_code_through() {
    let dir = scratch("run");
    typo(&dir, &["secret", "set", "GITHUB_TOKEN", "--stdin"], Some("ghp_secret\n"));
    let ran = typo(&dir, &["secret", "run", "GITHUB_TOKEN", "--", "sh", "-c", "printf %s \"$GITHUB_TOKEN\""], None);
    assert_eq!(text(&ran.stdout), "ghp_secret");
    let renamed = typo(&dir, &["secret", "run", "GH_TOKEN=GITHUB_TOKEN", "--", "sh", "-c", "printf %s \"$GH_TOKEN\""], None);
    assert_eq!(text(&renamed.stdout), "ghp_secret");
    let failed = typo(&dir, &["secret", "run", "GITHUB_TOKEN", "--", "sh", "-c", "exit 7"], None);
    assert_eq!(failed.status.code(), Some(7));
    let missing = typo(&dir, &["secret", "run", "ABSENT", "--", "true"], None);
    assert!(!missing.status.success());
    assert!(text(&missing.stderr).contains("No secret named ABSENT"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_values_fall_back_to_the_vault_when_the_environment_lacks_them() {
    let dir = scratch("fallback");
    std::fs::create_dir_all(dir.join("agent")).unwrap();
    std::fs::write(
        dir.join("agent/models.json"),
        r#"{"providers":{"demo":{"baseUrl":"http://127.0.0.1:9/v1","api":"openai-completions","apiKey":"$DEMO_SECRET_KEY","models":[{"id":"m","contextWindow":8000,"maxTokens":1000}]}}}"#,
    )
    .unwrap();
    let before = typo(&dir, &["auth", "print-api-key", "--provider", "demo"], None);
    assert!(!before.status.success());
    typo(&dir, &["secret", "set", "DEMO_SECRET_KEY", "--stdin"], Some("from-the-vault\n"));
    let after = typo(&dir, &["auth", "print-api-key", "--provider", "demo"], None);
    assert_eq!(text(&after.stdout).trim(), "from-the-vault", "{}", text(&after.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_guide_lists_topics_and_rejects_unknown_ones() {
    let dir = scratch("guide");
    let index = typo(&dir, &["guide"], None);
    assert!(text(&index.stdout).contains("typo guide <topic>"));
    let secrets = text(&typo(&dir, &["guide", "secrets"], None).stdout);
    assert!(secrets.contains("typo secret set") && secrets.contains("never ask the user"), "{secrets}");
    let unknown = typo(&dir, &["guide", "nope"], None);
    assert!(!unknown.status.success());
    assert!(text(&unknown.stderr).contains("Topics:"));
    let _ = std::fs::remove_dir_all(&dir);
}
