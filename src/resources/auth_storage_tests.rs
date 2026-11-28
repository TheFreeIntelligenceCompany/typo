use super::*;
use json::object;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pi-port-auth-storage-{}-{label}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn auth_path(dir: &Path) -> PathBuf {
    dir.join("auth.json")
}

fn write_auth_json(dir: &Path, data: Value) {
    fs::write(auth_path(dir), data.dump()).unwrap();
}

fn read_auth_json(dir: &Path) -> Value {
    auth_config(dir).unwrap()
}

fn api_key(key: &str) -> Value {
    object! {type:"api_key",key:key}
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn upstream_reads_and_resolves_stored_api_key_credentials() {
    const CHILD_FLAG: &str = "PI_TEST_AUTH_STORAGE_RESOLVE_CHILD";
    if std::env::var_os(CHILD_FLAG).is_some() {
        let auth = read_auth_json(&agent_dir().unwrap());
        let record = &auth["anthropic"];
        assert_eq!(record["type"], "api_key");
        let resolved =
            crate::connection::resolve_value(record["key"].as_str().unwrap(), &record["env"], true)
                .unwrap();
        assert_eq!(resolved, "environment-key");
        return;
    }
    let dir = temp_dir("read-api-key");
    write_auth_json(
        &dir,
        object! {anthropic: {type:"api_key",key:"$TEST_AUTH_STORAGE_KEY"}},
    );
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "resources::auth_storage_tests::upstream_reads_and_resolves_stored_api_key_credentials",
        ])
        .env(CHILD_FLAG, "1")
        .env("PI_CODING_AGENT_DIR", &dir)
        .env("TEST_AUTH_STORAGE_KEY", "environment-key")
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn upstream_resolves_command_backed_api_key_credentials() {
    #[cfg(unix)]
    let command = "!printf 'command-key'";
    #[cfg(not(unix))]
    let command = "!echo command-key";
    let dir = temp_dir("command-api-key");
    write_auth_json(&dir, object! {anthropic: {type:"api_key",key:command}});
    let auth = read_auth_json(&dir);
    let record = &auth["anthropic"];
    let key = record["key"].as_str().unwrap();
    assert_eq!(
        crate::connection::resolve_value(key, &record["env"], true).unwrap(),
        "command-key"
    );
    // The production credential-command cache returns the same result.
    assert_eq!(
        crate::connection::resolve_value(key, &record["env"], true).unwrap(),
        "command-key"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_returns_oauth_credentials_unchanged() {
    let credential = object! {
        type:"oauth",access:"access-token",refresh:"refresh-token",expires:1234567890
    };
    let dir = temp_dir("oauth-unchanged");
    write_auth_json(&dir, object! {anthropic: credential.clone()});
    let before = fs::read(auth_path(&dir)).unwrap();
    assert_eq!(read_auth_json(&dir)["anthropic"], credential);
    assert_eq!(fs::read(auth_path(&dir)).unwrap(), before);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_credential_scoped_env_takes_precedence_and_remains_inspectable() {
    let dir = temp_dir("scoped-env");
    write_auth_json(
        &dir,
        object! {anthropic: {
            type:"api_key",key:"$SCOPED_KEY",
            env:{SCOPED_KEY:"scoped-value",REGION:"test-region"}
        }},
    );
    let auth = read_auth_json(&dir);
    let record = &auth["anthropic"];
    let key = record["key"].as_str().unwrap();
    assert_eq!(
        crate::connection::resolve_value(key, &record["env"], true).unwrap(),
        "scoped-value"
    );
    assert_eq!(record["env"]["SCOPED_KEY"].as_str(), Some("scoped-value"));
    assert_eq!(record["env"]["REGION"].as_str(), Some("test-region"));
    let _ = fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn upstream_creates_new_auth_files_with_owner_only_permissions() {
    let dir = temp_dir("create-mode");
    let auth = auth_path(&dir);
    assert!(!auth.exists());
    update_json_if(
        &dir,
        "auth.json",
        || Ok(Value::new_object()),
        |_| Ok(!auth.exists()),
    )
    .unwrap();
    assert!(auth.exists());
    assert_eq!(mode(&auth), 0o600);
    let _ = fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn upstream_preserves_mode_of_existing_auth_file() {
    let dir = temp_dir("preserve-mode");
    let auth = auth_path(&dir);
    write_auth_json(&dir, object! {anthropic: api_key("old")});
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&auth, fs::Permissions::from_mode(0o660)).unwrap();

    update_json(&dir, "auth.json", |doc| {
        doc["anthropic"] = api_key("new");
        Ok(())
    })
    .unwrap();

    assert_eq!(
        read_auth_json(&dir)["anthropic"]["key"].as_str(),
        Some("new")
    );
    assert_eq!(mode(&auth), 0o660);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_modify_persists_credential_while_preserving_external_edits() {
    let dir = temp_dir("external-edits");
    write_auth_json(&dir, object! {anthropic: api_key("old")});
    write_auth_json(
        &dir,
        object! {anthropic: api_key("old"),openai: api_key("external")},
    );

    update_json(&dir, "auth.json", |doc| {
        doc["anthropic"] = api_key("new");
        Ok(())
    })
    .unwrap();

    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("new"),openai: api_key("external")}
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_modify_with_undefined_leaves_current_credential_unchanged() {
    let dir = temp_dir("undefined-modify");
    let auth = auth_path(&dir);
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let before = fs::read(&auth).unwrap();

    let current =
        update_json_if(&dir, "auth.json", || auth_config(&dir), |_doc| Ok(false)).unwrap();

    assert_eq!(current["anthropic"]["key"].as_str(), Some("stored"));
    assert_eq!(
        read_auth_json(&dir)["anthropic"]["key"].as_str(),
        Some("stored")
    );
    assert_eq!(fs::read(&auth).unwrap(), before);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_serializes_concurrent_modifications() {
    let dir = temp_dir("concurrent-modify");
    write_auth_json(&dir, Value::new_object());
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for (provider, key) in [("anthropic", "anthropic-key"), ("openai", "openai-key")] {
        let dir = dir.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            update_json(&dir, "auth.json", |doc| {
                doc[provider] = api_key(key);
                Ok(())
            })
            .unwrap();
        }));
    }
    barrier.wait();
    for handle in handles {
        handle.join().unwrap();
    }

    assert_eq!(
        read_auth_json(&dir),
        object! {
            anthropic: api_key("anthropic-key"),openai: api_key("openai-key")
        }
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_delete_removes_one_credential_while_preserving_others() {
    let dir = temp_dir("delete-one");
    write_auth_json(
        &dir,
        object! {
            anthropic: api_key("anthropic-key"),
            openai: api_key("openai-key"),
            google: api_key("external-key")
        },
    );

    update_json(&dir, "auth.json", |doc| {
        doc.remove("anthropic");
        Ok(())
    })
    .unwrap();

    let auth = read_auth_json(&dir);
    assert!(auth["anthropic"].is_null());
    assert_eq!(auth["openai"]["key"].as_str(), Some("openai-key"));
    assert_eq!(auth["google"]["key"].as_str(), Some("external-key"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_does_not_write_after_lock_failure_and_recovers_on_retry() {
    let dir = temp_dir("lock-failure");
    let auth = auth_path(&dir);
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let before = fs::read(&auth).unwrap();
    let lock = auth.with_extension("json.lock");
    fs::create_dir(&lock).unwrap();

    assert!(
        update_json(&dir, "auth.json", |doc| {
            doc["openai"] = api_key("new");
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs::read(&auth).unwrap(), before);

    fs::remove_dir(&lock).unwrap();
    update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    })
    .unwrap();
    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_retries_a_briefly_contended_file_lock() {
    let dir = temp_dir("contended-lock");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let lock_path = auth_path(&dir).with_extension("json.lock");
    let held = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .unwrap();
    held.lock().unwrap();

    let (tx, rx) = mpsc::channel();
    let worker_dir = dir.clone();
    let worker = thread::spawn(move || {
        let result = update_json(&worker_dir, "auth.json", |doc| {
            doc["openai"] = api_key("new");
            Ok(())
        })
        .map_err(|error| error.to_string());
        tx.send(result).unwrap();
    });

    assert!(
        rx.recv_timeout(Duration::from_millis(80)).is_err(),
        "the writer must wait for the held lock"
    );
    drop(held);
    rx.recv_timeout(Duration::from_secs(2))
        .expect("the writer resumes after the lock is released")
        .unwrap();
    worker.join().unwrap();

    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_does_not_overwrite_malformed_auth_files() {
    let dir = temp_dir("malformed");
    let auth = auth_path(&dir);
    fs::write(&auth, "{invalid-json").unwrap();

    let result = update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    });

    assert!(result.is_err());
    assert_eq!(fs::read(&auth).unwrap(), b"{invalid-json");
    let _ = fs::remove_dir_all(dir);
}
