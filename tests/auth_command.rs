use json::{JsonValue as Value, object};
use std::{fs, path::PathBuf, process::Command};

struct Profile(PathBuf);
impl Profile {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pi-auth-cli-{}-{label}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn run(&self, args: &[&str], code: i32) -> (String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .arg("auth")
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", self.0.join("agent"))
            .env("PATH", &self.0)
            .output()
            .unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {stderr}");
        (
            String::from_utf8(out.stdout).unwrap().trim().to_owned(),
            stderr,
        )
    }
    fn write(&self, name: &str, contents: &str) {
        let dir = self.0.join("agent");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), contents).unwrap();
    }
    fn check(&self, args: &[&str], code: i32) -> Value {
        let mut params = vec!["check", "--json"];
        params.extend_from_slice(args);
        json::parse(&self.run(&params, code).0).unwrap()
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn check_is_read_only_and_distinguishes_invalid_missing_and_unknown() {
    let p = Profile::new("check");
    assert_eq!(
        p.check(&["--provider", "openai", "--no-refresh"], 1),
        object! {status:"not_ready",provider:"openai",reason:"credentials_not_configured"}
    );
    assert!(!p.0.join("agent").exists());
    assert_eq!(
        p.check(&["--provider", "absent"], 1)["reason"],
        "provider_not_found"
    );
    p.write("auth.json", "{invalid");
    assert_eq!(
        p.check(&["--provider", "openai"], 2),
        object! {status:"invalid",provider:"openai",reason:"invalid_state"}
    );
    assert_eq!(
        p.run(&["print-api-key", "--provider", "openai"], 1),
        (
            String::new(),
            "Error: Failed to resolve credential\n".into()
        )
    );
    p.write(
        "auth.json",
        r#"{"openai":{"type":"api_key","key":"$ABSENT"}}"#,
    );
    assert_eq!(
        p.check(&["--provider", "openai"], 1)["reason"],
        "credentials_not_configured"
    );
    let (stdout, stderr) = p.run(&["check", "--provider", "openai", "--credentails"], 1);
    assert!(
        stdout.is_empty()
            && stderr.starts_with("Unknown option --credentails")
            && stderr.contains("typo --help")
    );
    p.write("models.json", "{invalid");
    assert_eq!(
        p.check(&["--provider", "openai"], 2),
        object! {status:"invalid",provider:"openai",reason:"invalid_state"}
    );
}

#[test]
fn model_only_credential_printing_requires_a_stored_provider() {
    let p = Profile::new("stored-model-selection");
    p.write(
        "models.json",
        r#"{"providers":{"fixture":{"apiKey":"configured-fixture","api":"openai-completions",
        "baseUrl":"https://fixture.invalid","models":[{"id":"fixture-model"}]}}}"#,
    );
    let (stdout, stderr) = p.run(&["print-api-key", "--model", "fixture-model"], 1);
    assert!(stdout.is_empty());
    assert!(stderr.contains("Model \"fixture-model\" not found"));
    assert_eq!(
        p.run(&["print-api-key", "--provider", "fixture"], 0).0,
        "configured-fixture"
    );
    p.write(
        "auth.json",
        r#"{"fixture":{"type":"api_key","key":"stored-fixture"}}"#,
    );
    assert_eq!(
        p.run(&["print-api-key", "--model", "fixture-model"], 0).0,
        "stored-fixture"
    );
}

#[test]
fn check_and_print_resolve_models_and_explicit_credential_types() {
    let p = Profile::new("print");
    p.write("auth.json",r#"{"openai":{"type":"api_key","key":"${TEST_KEY}","env":{"TEST_KEY":"local-fixture"}},"openai-codex":{"type":"oauth","access":"cached-fixture","expires":0,"refresh":"fixture"}}"#);
    assert_eq!(
        p.check(&["--model", "openai/gpt-5.5"], 0),
        object! {status:"ready",provider:"openai",authType:"api_key"}
    );
    assert_eq!(
        p.check(
            &[
                "--credentials",
                "--no-refresh",
                "--provider",
                "openai-codex"
            ],
            0
        ),
        object! {status:"ready",provider:"openai-codex",authType:"oauth",credentials:"cached-fixture"}
    );
    assert_eq!(
        p.run(&["print-api-key", "--model", "openai/gpt-5.5"], 0).0,
        "local-fixture"
    );
    assert!(
        p.run(&["print-api-key", "--provider", "openai-codex"], 1)
            .0
            .is_empty()
    );
    assert!(
        p.run(&["print-bearer-token", "--provider", "openai"], 1)
            .1
            .contains("not configured with an OAuth bearer token")
    );
    assert!(
        p.run(
            &[
                "print-bearer-token",
                "--provider",
                "openai",
                "--min-expiry",
                "30days"
            ],
            1
        )
        .1
        .contains("duration")
    );
    p.write("auth.json",r#"{"openai-codex":{"type":"oauth","access":"unexpired","refresh":"fixture","expires":9999999999999}}"#);
    assert_eq!(
        p.run(
            &[
                "print-bearer-token",
                "--provider",
                "openai-codex",
                "--min-expiry",
                "30m"
            ],
            0
        )
        .0,
        "unexpired"
    );
}

#[test]
#[cfg(unix)]
fn bearer_minimum_validity_refreshes_and_persists_rotated_credentials() {
    use base64::Engine;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};
    let p = Profile::new("expiry");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    p.write("auth.json",&object!{"openai-codex":{type:"oauth",access:"existing",refresh:"old-refresh",expires:now+600_000}}.dump());
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"account"}}"#);
    let token = format!("fixture.{claims}.sig");
    let script = p.0.join("curl");
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
request=$(/bin/cat)
case "$request" in *refresh_token=old-refresh*) ;; *) exit 1;; esac
printf '%s\n200' '{{"access_token":"{token}","refresh_token":"updated-refresh","expires_in":7200}}'
"#
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        p.run(
            &[
                "print-bearer-token",
                "--provider",
                "openai-codex",
                "--min-expiry",
                "30s"
            ],
            0
        )
        .0,
        "existing"
    );
    assert_eq!(
        p.run(&["print-bearer-token", "--provider", "openai-codex"], 0)
            .0,
        token
    );
    let records = json::parse(&fs::read_to_string(p.0.join("agent/auth.json")).unwrap()).unwrap();
    assert_eq!(records["openai-codex"]["refresh"], "updated-refresh");
    assert_eq!(records["openai-codex"]["access"], token.as_str());

    // JavaScript saturates this duration to Infinity, which requests a refresh
    // even for a far-future token rather than rejecting the argument.
    assert_eq!(
        p.run(
            &[
                "print-bearer-token",
                "--provider",
                "openai-codex",
                "--min-expiry",
                "999999999999999999999h"
            ],
            1
        ),
        (
            String::new(),
            "Error: Failed to resolve credential\n".into()
        )
    );
}

#[test]
fn startup_consolidates_legacy_credentials_and_keeps_existing_auth() {
    let p = Profile::new("legacy");
    p.write(
        "oauth.json",
        "\u{feff}{\"shared\":{\"access\":\"fixture-oauth\"}}",
    );
    p.write(
        "settings.json",
        r#"{"apiKeys":{"shared":"ignored","openai":"fixture-key","invalid":false},"theme":"dark"}"#,
    );
    let startup = || {
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--help", "--offline"])
            .env("PI_CODING_AGENT_DIR", p.0.join("agent"))
            .current_dir(&p.0)
            .output()
            .unwrap();
        assert!(output.status.success());
        for stream in [output.stdout, output.stderr] {
            assert!(!String::from_utf8_lossy(&stream).contains("fixture-key"));
        }
    };
    startup();
    let agent = p.0.join("agent");
    let original = fs::read_to_string(agent.join("auth.json")).unwrap();
    assert_eq!(
        json::parse(&original).unwrap(),
        object! {shared:{type:"oauth",access:"fixture-oauth"},openai:{type:"api_key",key:"fixture-key"}}
    );
    assert!(!agent.join("oauth.json").exists());
    assert!(agent.join("oauth.json.migrated").is_file());
    assert_eq!(
        json::parse(&fs::read_to_string(agent.join("settings.json")).unwrap()).unwrap(),
        object! {theme:"dark"}
    );

    p.write("oauth.json", r#"{"openai":{"access":"new source"}}"#);
    startup();
    assert_eq!(
        fs::read_to_string(agent.join("auth.json")).unwrap(),
        original
    );
    assert!(agent.join("oauth.json").is_file());
}

#[test]
fn startup_initializes_private_empty_auth_storage() {
    let p = Profile::new("initialize");
    let agent = p.0.join("agent");
    let path = agent.join("auth.json");
    let invalid_session = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--offline", "--mode", "rpc", "--session", "missing-session"])
        .env("PI_CODING_AGENT_DIR", &agent)
        .current_dir(&p.0)
        .output()
        .unwrap();
    assert!(!invalid_session.status.success());
    assert!(!path.exists());

    for args in [["--version", "--offline"], ["--help", "--offline"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .env("PI_CODING_AGENT_DIR", &agent)
            .current_dir(&p.0)
            .output()
            .unwrap();
        assert!(output.status.success());
        if args[0] == "--version" {
            assert!(!path.exists());
        }
    }
    assert_eq!(fs::read(&path).unwrap(), b"{}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn no_refresh_returns_stored_command_references_verbatim() {
    let p = Profile::new("command-reference");
    let auth = r#"{"openai":{"type":"api_key","key":"!echo fixture-command"}}"#;
    p.write("auth.json", auth);
    assert_eq!(
        p.check(
            &["--provider", "openai", "--credentials", "--no-refresh"],
            0
        ),
        object! {status:"ready", provider:"openai", authType:"api_key", credentials:"!echo fixture-command"}
    );
    assert_eq!(
        fs::read_to_string(p.0.join("agent/auth.json")).unwrap(),
        auth
    );
}

#[test]
fn no_refresh_validates_every_stored_credential_record() {
    let p = Profile::new("invalid-records");
    for invalid in [
        r#"{"type":"api_key","key":42}"#,
        r#"{"type":"api_key","env":{"SCOPE":true}}"#,
        r#"{"type":"oauth","access":"fixture"}"#,
        r#"{"type":"unused"}"#,
        "null",
        "{}",
    ] {
        p.write(
            "auth.json",
            &format!(r#"{{"openai":{{"type":"api_key","key":"fixture"}},"other":{invalid}}}"#),
        );
        assert_eq!(
            p.check(&["--provider", "openai", "--no-refresh"], 2),
            object! {status:"invalid",provider:"openai",reason:"invalid_state"}
        );
    }
}

#[test]
fn refresh_checks_match_legacy_partial_credential_records() {
    let p = Profile::new("partial-records");
    p.write("auth.json", r#"{"openai":{"type":"api_key","key":42}}"#);
    assert_eq!(
        p.check(&["--provider", "openai", "--credentials"], 2),
        object! {status:"invalid",provider:"openai",reason:"invalid_state"}
    );
    p.write(
        "auth.json",
        r#"{"openai":{"type":"oauth","access":"fixture"}}"#,
    );
    assert_eq!(
        p.check(&["--provider", "openai", "--credentials"], 0),
        object! {status:"ready",provider:"openai",authType:"oauth",credentials:"fixture"}
    );
}

#[test]
fn refresh_checks_handle_partial_oauth_expiry_values_like_pi() {
    let p = Profile::new("partial-expiry");
    for (expiry, code, status) in [
        ("null", 2, "invalid"),
        (r#""bad""#, 0, "ready"),
        (r#""""#, 2, "invalid"),
        (r#""9999999999999""#, 0, "ready"),
        ("[]", 2, "invalid"),
        ("{}", 0, "ready"),
        ("true", 2, "invalid"),
        ("9999999999999", 0, "ready"),
        ("[[]]", 2, "invalid"),
        ("[[null]]", 2, "invalid"),
        (r#""0x10000000000""#, 2, "invalid"),
        ("[[9999999999999]]", 0, "ready"),
    ] {
        p.write(
            "auth.json",
            &format!(r#"{{"openai":{{"type":"oauth","access":"fixture","expires":{expiry}}}}}"#),
        );
        assert_eq!(
            p.check(&["--provider", "openai", "--credentials"], code)["status"],
            status
        );
    }
}

#[test]
fn a_retired_claude_sign_in_does_not_turn_the_api_key_into_a_bearer_token() {
    let p = Profile::new("retired");
    p.write(
        "auth.json",
        r#"{"anthropic":{"type":"oauth","access":"sk-ant-oat01-old","expires":0}}"#,
    );
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .arg("auth")
            .args(args)
            .env_clear()
            .env("HOME", &p.0)
            .env("PI_CODING_AGENT_DIR", p.0.join("agent"))
            .env("PATH", &p.0)
            .env("ANTHROPIC_API_KEY", "ambient-placeholder")
            .output()
            .unwrap()
    };
    let bearer = run(&["print-bearer-token", "--provider", "anthropic"]);
    assert_eq!(bearer.status.code(), Some(1));
    assert!(bearer.stdout.is_empty());
    let key = run(&["print-api-key", "--provider", "anthropic"]);
    assert_eq!(key.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&key.stdout).trim(), "ambient-placeholder");
}
