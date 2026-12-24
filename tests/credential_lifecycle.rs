//! Credential precedence, ownership and OAuth expiry behaviour.
//!
//! Every case mirrors a direct comparison against the reference `pi` binary.
//! Profiles use a throwaway `HOME` so no real credential store is read.

use json::{JsonValue as Value, object};
use std::{fs, path::PathBuf, process::Command};

struct Profile(PathBuf);
impl Profile {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "pi-credential-lifecycle-{}-{label}",
            std::process::id()
        ));
        fs::create_dir_all(dir.join("agent")).unwrap();
        Self(dir)
    }
    fn agent(&self) -> PathBuf {
        self.0.join("agent")
    }
    fn write(&self, name: &str, contents: &str) {
        fs::write(self.agent().join(name), contents).unwrap();
    }
    fn run_with(&self, args: &[&str], env: &[(&str, &str)], code: i32) -> (String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", self.agent())
            .env("PATH", &self.0);
        for (key, value) in env {
            command.env(key, value);
        }
        let out = command.output().unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {stderr}");
        (String::from_utf8(out.stdout).unwrap().trim().to_owned(), stderr)
    }
    fn run(&self, args: &[&str], code: i32) -> (String, String) {
        self.run_with(args, &[], code)
    }
    fn check(&self, args: &[&str], code: i32) -> Value {
        self.check_with(args, &[], code)
    }
    fn check_with(&self, args: &[&str], env: &[(&str, &str)], code: i32) -> Value {
        let mut params = vec!["auth", "check", "--json"];
        params.extend_from_slice(args);
        json::parse(&self.run_with(&params, env, code).0).unwrap()
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const ENV_KEY: &str = "env-fallback-key";

#[test]
fn empty_auth_file_is_an_empty_store_for_refresh_but_invalid_when_read_only() {
    let p = Profile::new("empty-file");
    p.write("auth.json", "");
    assert_eq!(
        p.run(&["auth", "print-api-key", "--provider", "openai"], 1),
        (
            String::new(),
            "Error: No usable API key is configured\n".into()
        )
    );
    assert_eq!(
        p.check(&["--provider", "openai"], 1),
        object! {status:"not_ready",provider:"openai",reason:"credentials_not_configured"}
    );
    assert_eq!(
        p.check(&["--provider", "openai", "--no-refresh"], 2),
        object! {status:"invalid",provider:"openai",reason:"invalid_state"}
    );
    assert_eq!(
        p.run_with(
            &["auth", "print-api-key", "--provider", "openai"],
            &[("OPENAI_API_KEY", ENV_KEY)],
            0
        )
        .0,
        ENV_KEY
    );
}

#[test]
fn stored_records_own_the_provider_before_ambient_credentials() {
    let p = Profile::new("ownership");
    for record in ["5", r#""x""#, "[]", "{}", "true"] {
        p.write("auth.json", &format!(r#"{{"openai":{record}}}"#));
        assert_eq!(
            p.run_with(
                &["auth", "print-api-key", "--provider", "openai"],
                &[("OPENAI_API_KEY", ENV_KEY)],
                1
            ),
            (
                String::new(),
                "Error: No usable API key is configured\n".into()
            ),
            "{record}"
        );
        assert_eq!(
            p.check(&["--provider", "openai"], 1),
            object! {status:"not_ready",provider:"openai",reason:"credentials_not_configured"},
            "{record}"
        );
        assert_eq!(
            p.check(&["--provider", "openai", "--credentials"], 1)["reason"],
            "credentials_not_configured",
            "{record}"
        );
        assert_eq!(
            p.check(&["--provider", "openai", "--no-refresh"], 2)["reason"],
            "invalid_state",
            "{record}"
        );
    }

    // A `null` record still participates in the credential list, so `print`
    // fails while `check` (which never lists) treats it as absent.
    p.write("auth.json", r#"{"openai":null}"#);
    assert_eq!(
        p.run_with(
            &["auth", "print-api-key", "--provider", "openai"],
            &[("OPENAI_API_KEY", ENV_KEY)],
            1
        ),
        (
            String::new(),
            "Error: Failed to resolve credential\n".into()
        )
    );
    assert_eq!(
        p.check_with(
            &["--provider", "openai", "--credentials"],
            &[("OPENAI_API_KEY", ENV_KEY)],
            0
        ),
        object! {status:"ready",provider:"openai",authType:"api_key",credentials:ENV_KEY}
    );
    assert_eq!(
        p.check(&["--provider", "openai", "--no-refresh"], 2)["reason"],
        "invalid_state"
    );
}

#[test]
fn stored_api_keys_fall_back_to_ambient_credentials_only() {
    let p = Profile::new("api-key-fallback");
    for key in [r#""""#, r#""${MISSING}""#, r#""$MISSING""#] {
        p.write(
            "auth.json",
            &format!(r#"{{"openai":{{"type":"api_key","key":{key}}}}}"#),
        );
        assert_eq!(
            p.run_with(
                &["auth", "print-api-key", "--provider", "openai"],
                &[("OPENAI_API_KEY", ENV_KEY)],
                0
            )
            .0,
            ENV_KEY,
            "{key}"
        );
    }
    // Without an ambient key a stored-but-unresolvable key is not replaced by
    // a `models.json` `apiKey`.
    p.write("models.json", r#"{"providers":{"openai":{"apiKey":"configured"}}}"#);
    assert_eq!(
        p.run(&["auth", "print-api-key", "--provider", "openai"], 1),
        (
            String::new(),
            "Error: No usable API key is configured\n".into()
        )
    );
    assert_eq!(
        p.check(&["--provider", "openai"], 1),
        object! {status:"not_ready",provider:"openai",reason:"credentials_not_configured"}
    );
}

#[test]
fn credential_env_values_are_stringified_and_ambient_ignores_them() {
    let p = Profile::new("credential-env");
    p.write("models.json", r#"{"providers":{"radius":{"apiKey":"config-key"}}}"#);
    for (raw, expected) in [
        ("5", "5"),
        ("true", "true"),
        ("{}", "[object Object]"),
        ("[]", ENV_KEY),
        ("null", ENV_KEY),
        (r#""""#, ENV_KEY),
        (r#""scoped""#, "scoped"),
        (r#""$OTHER""#, "$OTHER"),
        ("1e21", "1e+21"),
        ("1e-7", "1e-7"),
        ("12345678901234567890", "12345678901234567000"),
    ] {
        p.write(
            "auth.json",
            &format!(r#"{{"radius":{{"type":"api_key","key":"$SCOPED","env":{{"SCOPED":{raw}}}}}}}"#),
        );
        assert_eq!(
            p.run_with(
                &["auth", "print-api-key", "--provider", "radius"],
                &[("RADIUS_API_KEY", ENV_KEY)],
                0
            )
            .0,
            expected,
            "{raw}"
        );
        assert_eq!(
            p.check_with(
                &["--provider", "radius", "--credentials"],
                &[("RADIUS_API_KEY", ENV_KEY)],
                0
            )["credentials"],
            expected,
            "{raw}"
        );
    }
    // The stored credential's `env` map cannot supply the ambient fallback.
    for raw in ["5", "true", "{}", "[]", "null", r#""""#, r#""scoped""#] {
        p.write(
            "auth.json",
            &format!(
                r#"{{"radius":{{"type":"api_key","key":"$MISSING","env":{{"RADIUS_API_KEY":{raw}}}}}}}"#
            ),
        );
        assert_eq!(
            p.run_with(
                &["auth", "print-api-key", "--provider", "radius"],
                &[("RADIUS_API_KEY", ENV_KEY)],
                0
            )
            .0,
            ENV_KEY,
            "{raw}"
        );
        assert_eq!(
            p.check_with(
                &["--provider", "radius", "--credentials"],
                &[("RADIUS_API_KEY", ENV_KEY)],
                0,
            )["credentials"],
            ENV_KEY,
            "{raw}"
        );
    }
}

#[test]
fn oauth_access_values_are_truthiness_checked_and_stringified() {
    let p = Profile::new("oauth-access");
    for record in [
        r#"{"type":"oauth","refresh":"r"}"#,
        r#"{"type":"oauth","access":null,"refresh":"r"}"#,
        r#"{"type":"oauth","access":"","refresh":"r"}"#,
        r#"{"type":"oauth","access":0,"refresh":"r"}"#,
        r#"{"type":"oauth","access":false,"refresh":"r"}"#,
    ] {
        p.write("auth.json", &format!(r#"{{"openai-codex":{record}}}"#));
        assert_eq!(
            p.run(
                &["auth", "print-bearer-token", "--provider", "openai-codex"],
                1
            ),
            (
                String::new(),
                "Error: No usable OAuth bearer token is configured\n".into()
            ),
            "{record}"
        );
        assert!(
            p.run(&["auth", "print-api-key", "--provider", "openai-codex"], 1)
                .1
                .contains("configured with OAuth, not an API key"),
            "{record}"
        );
        assert_eq!(
            p.check(&["--provider", "openai-codex"], 0),
            object! {status:"ready",provider:"openai-codex",authType:"oauth"},
            "{record}"
        );
        assert_eq!(
            p.check(&["--provider", "openai-codex", "--credentials"], 1),
            object! {status:"not_ready",provider:"openai-codex",reason:"credential_not_available"},
            "{record}"
        );
    }

    // Number formatting follows JavaScript, including its exponent thresholds.
    for (access, printed, json) in [
        ("1e21", "1e+21", "1e+21"),
        ("1e-7", "1e-7", "1e-7"),
        (
            "12345678901234567890",
            "12345678901234567000",
            "12345678901234567000",
        ),
        ("1.5", "1.5", "1.5"),
    ] {
        p.write(
            "auth.json",
            &format!(r#"{{"openai-codex":{{"type":"oauth","access":{access},"refresh":"r"}}}}"#),
        );
        assert_eq!(
            p.run(
                &["auth", "print-bearer-token", "--provider", "openai-codex"],
                0
            )
            .0,
            printed,
            "{access}"
        );
        assert_eq!(
            p.run(
                &[
                    "auth",
                    "check",
                    "--json",
                    "--provider",
                    "openai-codex",
                    "--credentials",
                ],
                0
            )
            .0,
            format!(
                r#"{{"status":"ready","provider":"openai-codex","authType":"oauth","credentials":{json}}}"#
            ),
            "{access}"
        );
    }

    // `check --credentials` echoes the raw stored value; `print` stringifies it.
    for (access, printed, credentials) in [
        (r#""cached""#, "cached", r#"{"type":"oauth","access":"cached","refresh":"r"}"#.to_owned()),
        ("5", "5", r#"{"type":"oauth","access":5,"refresh":"r"}"#.to_owned()),
        ("true", "true", r#"{"type":"oauth","access":true,"refresh":"r"}"#.to_owned()),
        ("[]", "", r#"{"type":"oauth","access":[],"refresh":"r"}"#.to_owned()),
        (
            "{}",
            "[object Object]",
            r#"{"type":"oauth","access":{},"refresh":"r"}"#.to_owned(),
        ),
    ] {
        p.write(
            "auth.json",
            &format!(r#"{{"openai-codex":{credentials}}}"#),
        );
        assert_eq!(
            p.run(
                &["auth", "print-bearer-token", "--provider", "openai-codex"],
                0
            )
            .0,
            printed,
            "{access}"
        );
        let check = p.check(&["--provider", "openai-codex", "--credentials"], 0);
        assert_eq!(
            check,
            json::parse(&format!(
                r#"{{"status":"ready","provider":"openai-codex","authType":"oauth","credentials":{access}}}"#
            ))
            .unwrap(),
            "{access}"
        );
    }
}

#[test]
fn oauth_expiry_uses_javascript_number_coercion() {
    let p = Profile::new("oauth-expiry");
    // Missing/NaN expiries are due only when JavaScript's `Number()` says so.
    for expiry in [
        None,
        Some(r#""abc""#),
        Some(r#""""#),
        Some(r#""-inf""#),
        Some(r#""Infinity""#),
        Some(r#""-Infinity""#),
    ] {
        let record = match expiry {
            Some(expiry) => {
                format!(r#"{{"type":"oauth","access":"cached","refresh":"r","expires":{expiry}}}"#)
            }
            None => r#"{"type":"oauth","access":"cached","refresh":"r"}"#.to_owned(),
        };
        p.write("auth.json", &format!(r#"{{"openai-codex":{record}}}"#));
        let args = ["auth", "print-bearer-token", "--provider", "openai-codex"];
        if matches!(expiry, Some(r#""""# | r#""-Infinity""#)) {
            // `Number("") === 0`, so this record is expired and refresh fails.
            assert_eq!(
                p.run(&args, 1),
                (
                    String::new(),
                    "Error: Failed to resolve credential\n".into()
                ),
                "{expiry:?}"
            );
        } else {
            assert_eq!(p.run(&args, 0).0, "cached", "{expiry:?}");
        }
    }
    for expiry in ["null", "false", r#""0""#, "[]"] {
        p.write(
            "auth.json",
            &format!(
                r#"{{"openai-codex":{{"type":"oauth","access":"cached","refresh":"r","expires":{expiry}}}}}"#
            ),
        );
        assert_eq!(
            p.run(
                &["auth", "print-bearer-token", "--provider", "openai-codex"],
                1
            ),
            (
                String::new(),
                "Error: Failed to resolve credential\n".into()
            ),
            "{expiry}"
        );
        assert_eq!(
            p.check(&["--provider", "openai-codex"], 2),
            object! {status:"invalid",provider:"openai-codex",reason:"invalid_state"},
            "{expiry}"
        );
    }
}

#[test]
#[cfg(unix)]
fn refresh_that_returns_a_token_below_minimum_validity_is_rejected() {
    use base64::Engine;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};
    let p = Profile::new("min-validity");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    p.write(
        "auth.json",
        &object! {"openai-codex":{
            type:"oauth",access:"old",refresh:"old-refresh",expires:now+600_000
        }}
        .dump(),
    );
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
printf '%s\n200' '{{"access_token":"{token}","refresh_token":"rotated","expires_in":10}}'
"#
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    // A sub-default window does not force a refresh when the stored token is
    // still comfortably valid.
    assert_eq!(
        p.run(
            &[
                "auth",
                "print-bearer-token",
                "--provider",
                "openai-codex",
                "--min-expiry",
                "1s"
            ],
            0
        )
        .0,
        "old"
    );
    // The CLI reports resolution failures generically, exactly like Pi.
    assert_eq!(
        p.run(
            &[
                "auth",
                "print-bearer-token",
                "--provider",
                "openai-codex",
                "--min-expiry",
                "30m"
            ],
            1
        ),
        (
            String::new(),
            "Error: Failed to resolve credential\n".into()
        )
    );
    // Rotated credentials are persisted even though the caller rejected them.
    let records = json::parse(&fs::read_to_string(p.agent().join("auth.json")).unwrap()).unwrap();
    assert_eq!(records["openai-codex"]["access"], token.as_str());
    assert_eq!(records["openai-codex"]["refresh"], "rotated");
}

#[test]
fn legacy_migration_spreads_strings_and_arrays_like_javascript() {
    let startup = |p: &Profile| {
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--help", "--offline"])
            .env_clear()
            .env("HOME", &p.0)
            .env("PI_CODING_AGENT_DIR", p.agent())
            .env("PATH", &p.0)
            .output()
            .unwrap();
        assert!(output.status.success());
    };
    let migrate = |oauth: &str, api_keys: &str| {
        let p = Profile::new("legacy-shapes");
        p.write("oauth.json", oauth);
        p.write(
            "settings.json",
            &format!(r#"{{"apiKeys":{api_keys},"theme":"dark"}}"#),
        );
        startup(&p);
        let auth =
            json::parse(&fs::read_to_string(p.agent().join("auth.json")).unwrap()).unwrap();
        let migrated = fs::read_to_string(p.agent().join("oauth.json.migrated")).ok();
        (auth, migrated)
    };

    assert_eq!(
        migrate(r#""abc""#, r#"{"openai":"fixture-key"}"#),
        (
            object! {
                "0":{type:"oauth","0":"a"},
                "1":{type:"oauth","0":"b"},
                "2":{type:"oauth","0":"c"},
                openai:{type:"api_key",key:"fixture-key"}
            },
            Some(r#""abc""#.into())
        )
    );
    // A spread of an array contributes its indices; an explicit `type` in the
    // spread wins because it comes after the default.
    assert_eq!(
        migrate(r#"["x", {"access":"a1", "type":"ignored"}]"#, "{}"),
        (
            object! {
                "0":{type:"oauth","0":"x"},
                "1":{type:"ignored",access:"a1"}
            },
            Some(r#"["x", {"access":"a1", "type":"ignored"}]"#.into())
        )
    );
    // Primitive records spread to nothing but still rename the legacy file.
    for raw in ["5", "true", r#""""#] {
        assert_eq!(migrate(raw, "{}"), (object! {}, Some(raw.into())), "{raw}");
    }
    // `Object.entries(null)` throws before the rename.
    assert_eq!(migrate("null", "{}"), (object! {}, None));
}

#[test]
fn a_key_that_is_a_variable_name_without_its_dollar_is_pointed_out() {
    let p = Profile::new("forgotten-dollar");
    let config = |key: &str| {
        p.write("models.json", &object! {providers:{acme:{baseUrl:"http://127.0.0.1:1/v1",api:"openai-completions",apiKey:key,models:[{id:"m"}]}}}.dump());
    };
    config("ACME_API_KEY");
    let found = p.check(&["--provider", "acme"], 0);
    assert_eq!(found["status"], "ready");
    assert_eq!(found["warning"], "The API key looks like a variable name. Did you mean $ACME_API_KEY?");
    // Any name that is set counts; a key that is no name is never repeated.
    config("ACME_LOGIN");
    assert!(p.check(&["--provider", "acme"], 0)["warning"].is_null());
    assert!(p.check_with(&["--provider", "acme"], &[("ACME_LOGIN", "x")], 0)["warning"].is_string());
    for key in ["$ACME_API_KEY", "sk-real_KEY", "none"] {
        config(key);
        assert!(p.check_with(&["--provider", "acme"], &[("ACME_API_KEY", "x")], 0)["warning"].is_null(), "{key}");
    }
}
