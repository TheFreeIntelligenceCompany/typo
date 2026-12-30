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
        "typo-auth-storage-{}-{label}-{}",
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
/// Unlike Pi, which keeps an existing mode, Typo writes credentials owner-only every time: a
/// file that holds several sign-ins must never stay readable by others.
fn auth_file_becomes_owner_only_whatever_its_mode() {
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
    assert_eq!(mode(&auth), 0o600);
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
    // A stale lock directory with an unexpected child cannot be reclaimed the
    // way an empty proper-lockfile directory can, so the write fails.
    let lock = lock_path(&auth);
    fs::create_dir(&lock).unwrap();
    fs::write(lock.join("unexpected"), b"x").unwrap();
    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();

    assert!(
        update_json(&dir, "auth.json", |doc| {
            doc["openai"] = api_key("new");
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs::read(&auth).unwrap(), before);

    fs::remove_dir_all(&lock).unwrap();
    update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    })
    .unwrap();
    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    assert!(!lock.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn upstream_retries_a_briefly_contended_directory_lock() {
    let dir = temp_dir("contended-lock");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let lock_path = lock_path(&auth_path(&dir));
    fs::create_dir(&lock_path).unwrap();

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
    fs::remove_dir(&lock_path).unwrap();
    rx.recv_timeout(Duration::from_secs(2))
        .expect("the writer resumes after the lock is released")
        .unwrap();
    worker.join().unwrap();

    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    assert!(!lock_path.exists());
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

fn lock_path(file: &Path) -> PathBuf {
    let mut value = file.as_os_str().to_owned();
    value.push(".lock");
    PathBuf::from(value)
}

#[test]
fn lock_directory_uses_pi_path_and_is_removed_after_write() {
    let dir = temp_dir("lock-cleanup");
    write_auth_json(&dir, object! {anthropic: api_key("old")});
    let lock = lock_path(&auth_path(&dir));
    assert!(!lock.exists());

    update_json(&dir, "auth.json", |doc| {
        doc["anthropic"] = api_key("new");
        Ok(())
    })
    .unwrap();

    assert_eq!(lock, dir.join("auth.json.lock"));
    assert!(!lock.exists(), "the lock directory must be removed");
    assert_eq!(
        read_auth_json(&dir)["anthropic"]["key"].as_str(),
        Some("new")
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn reclaims_a_stale_lock_directory_and_removes_it() {
    let dir = temp_dir("stale-lock");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let lock = lock_path(&auth_path(&dir));
    fs::create_dir(&lock).unwrap();
    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();

    update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    })
    .unwrap();

    assert!(!lock.exists());
    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn reclaims_a_legacy_advisory_lock_file() {
    let dir = temp_dir("legacy-lock-file");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let lock = lock_path(&auth_path(&dir));
    fs::write(&lock, b"").unwrap();

    update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    })
    .unwrap();

    assert!(!lock.exists());
    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn waits_for_a_legacy_advisory_lock_then_reclaims_it() {
    let dir = temp_dir("legacy-lock-held");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let lock = lock_path(&auth_path(&dir));
    let held = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock)
        .unwrap();
    held.lock().unwrap();

    let (tx, rx) = mpsc::channel();
    let worker_dir = dir.clone();
    let worker = thread::spawn(move || {
        // One try waits 180 ms, less than a busy machine may pause this test for.
        let result = loop {
            let tried = update_json(&worker_dir, "auth.json", |doc| {
                doc["openai"] = api_key("new");
                Ok(())
            })
            .map_err(|error| error.to_string());
            if !tried.as_ref().is_err_and(|error| error.starts_with("Timed out")) {
                break tried;
            }
        };
        tx.send(result).unwrap();
    });

    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "an older typo process still holds the advisory lock"
    );
    drop(held);
    rx.recv_timeout(Duration::from_secs(2))
        .expect("the writer resumes after the legacy lock is released")
        .unwrap();
    worker.join().unwrap();

    assert!(!lock.exists());
    assert_eq!(
        read_auth_json(&dir),
        object! {anthropic: api_key("stored"),openai: api_key("new")}
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cancelled_waiter_never_runs_its_mutation() {
    let dir = temp_dir("cancelled-waiter");
    let auth = auth_path(&dir);
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let before = fs::read(&auth).unwrap();
    let lock = lock_path(&auth);
    fs::create_dir(&lock).unwrap();

    let started = std::time::Instant::now();
    let result = lock_json(&dir, "auth.json", "OAuth refresh cancelled", || {
        started.elapsed() > Duration::from_millis(40)
    });

    assert_eq!(result.err().unwrap().to_string(), "OAuth refresh cancelled");
    // The waiter must not remove a lock it never acquired.
    assert!(lock.exists());
    assert_eq!(fs::read(&auth).unwrap(), before);

    fs::remove_dir(&lock).unwrap();
    thread::sleep(Duration::from_millis(80));
    assert_eq!(fs::read(&auth).unwrap(), before);
    assert!(!lock.exists());
    assert_eq!(
        read_auth_json(&dir)["anthropic"]["key"].as_str(),
        Some("stored")
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn synchronous_writer_times_out_like_pi_and_leaves_the_holder_alone() {
    let dir = temp_dir("sync-timeout");
    let auth = auth_path(&dir);
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let before = fs::read(&auth).unwrap();
    let lock = lock_path(&auth);
    fs::create_dir(&lock).unwrap();

    let started = std::time::Instant::now();
    let result = update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    });
    let elapsed = started.elapsed();

    assert!(result.is_err());
    assert!(
        elapsed >= Duration::from_millis(150) && elapsed < Duration::from_secs(2),
        "sync writes use Pi's bounded retry window, elapsed={elapsed:?}"
    );
    assert!(
        lock.exists(),
        "the waiter must not remove a lock it never acquired"
    );
    assert_eq!(fs::read(&auth).unwrap(), before);

    fs::remove_dir(&lock).unwrap();
    update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    })
    .unwrap();
    assert!(!lock.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn local_writers_do_not_exhaust_the_cross_process_retry_window() {
    let dir = temp_dir("local-writer");
    let (entered, holding) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    thread::scope(|scope| {
        let directory = &dir;
        scope.spawn(move || update_json(directory, "auth.json", |doc| {
            entered.send(()).unwrap();
            released.recv().unwrap();
            doc["first"] = true.into();
            Ok(())
        }).unwrap());
        holding.recv().unwrap();
        scope.spawn(move || {
            let result = update_json(directory, "auth.json", |doc| {
                doc["second"] = true.into();
                Ok(())
            });
            done.send(result.map_err(|error| error.to_string())).unwrap();
        });
        let early = finished.recv_timeout(Duration::from_millis(400));
        release.send(()).unwrap();
        assert!(matches!(early, Err(mpsc::RecvTimeoutError::Timeout)));
        assert_eq!(finished.recv().unwrap().unwrap(), object!{first:true, second:true});
    });
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn synchronous_lock_does_not_spawn_a_heartbeat() {
    let dir = temp_dir("sync-lock");
    let guard = lock_json_with_timing(&dir, "auth.json", "cancelled", SYNC_LOCK, || false).unwrap();
    assert!(guard.heartbeat.is_none());
    guard.ensure_owned().unwrap();
    drop(guard);
    assert!(!dir.join("auth.json.lock").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn held_lock_stays_empty_and_heartbeat_refreshes_its_mtime() {
    let dir = temp_dir("heartbeat");
    let lock = lock_path(&auth_path(&dir));
    fs::create_dir(&lock).unwrap();
    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();

    let guard = JsonLock::acquire(lock.clone(), ASYNC_LOCK).unwrap();
    assert_eq!(fs::read_dir(&lock).unwrap().count(), 0);
    assert!(guard.held.heartbeat());

    let age = fs::metadata(&lock)
        .unwrap()
        .modified()
        .unwrap()
        .elapsed()
        .unwrap();
    assert!(
        age < Duration::from_secs(5),
        "mtime was not refreshed: {age:?}"
    );
    drop(guard);
    assert!(!lock.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn drop_does_not_remove_a_replacement_lock() {
    let dir = temp_dir("drop-replacement");
    let lock = lock_path(&auth_path(&dir));
    fs::create_dir(&lock).unwrap();
    let guard = JsonLock::acquire(lock.clone(), ASYNC_LOCK).unwrap();

    fs::remove_dir(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let replacement = fs::metadata(&lock).unwrap();
    drop(guard);

    assert!(lock.is_dir(), "the replacement lock must survive");
    assert_eq!(
        fs::metadata(&lock).unwrap().modified().unwrap(),
        replacement.modified().unwrap()
    );
    fs::remove_dir(&lock).unwrap();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn ownership_loss_refuses_the_rotated_credential_write() {
    let dir = temp_dir("write-loss");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let before = fs::read(auth_path(&dir)).unwrap();
    let (path, guard) = lock_auth_json(&dir, || false).expect("acquire the credential lock");
    let lock = lock_path(&path);
    fs::remove_dir(&lock).unwrap();
    fs::create_dir(&lock).unwrap();

    let result = update_json_if_locked(
        &guard,
        &path,
        "auth.json",
        || Ok(read_auth_json(&dir)),
        |doc| {
            doc["openai"] = api_key("stale");
            Ok(true)
        },
    );

    assert!(result.is_err(), "a lost owner must not write");
    assert_eq!(fs::read(&path).unwrap(), before);
    drop(guard);
    assert!(
        lock.is_dir(),
        "a lost owner must not remove the replacement"
    );
    fs::remove_dir(&lock).unwrap();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn deleted_lock_refuses_write_and_is_not_recreated() {
    let dir = temp_dir("write-deleted");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let before = fs::read(auth_path(&dir)).unwrap();
    let (path, guard) = lock_auth_json(&dir, || false).expect("acquire the credential lock");
    let lock = lock_path(&path);
    fs::remove_dir(&lock).unwrap();

    let result = update_json_if_locked(
        &guard,
        &path,
        "auth.json",
        || Ok(read_auth_json(&dir)),
        |doc| {
            doc["openai"] = api_key("stale");
            Ok(true)
        },
    );

    assert!(result.is_err(), "a deleted owner must not write");
    assert_eq!(fs::read(&path).unwrap(), before);
    drop(guard);
    assert!(!lock.exists(), "a deleted owner must not recreate the lock");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn legacy_reclaim_preserves_a_replacement_file() {
    let dir = temp_dir("legacy-lock-replaced");
    let lock = dir.join("auth.json.lock");
    fs::write(&lock, b"legacy").unwrap();
    let old = fs::OpenOptions::new().read(true).write(true).open(&lock).unwrap();
    old.try_lock().unwrap();
    let observed = snapshot_of(&old).unwrap();
    fs::rename(&lock, dir.join("old")).unwrap();
    fs::write(&lock, b"replacement").unwrap();

    assert!(!reclaim_observed_lock(&lock, &observed).unwrap());
    assert_eq!(fs::read(&lock).unwrap(), b"replacement");
    drop(old);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_reclaim_restores_a_lock_touched_after_the_snapshot() {
    let dir = temp_dir("reclaim-touched");
    let lock = lock_path(&auth_path(&dir));
    fs::create_dir(&lock).unwrap();
    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    let snapshot = lock_snapshot(&lock).unwrap();

    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now())
        .unwrap();
    let before = fs::metadata(&lock).unwrap().modified().unwrap();
    assert!(!reclaim_observed_lock(&lock, &snapshot).unwrap());

    assert!(lock.is_dir());
    assert_eq!(fs::metadata(&lock).unwrap().modified().unwrap(), before);
    assert!(!fs::read_dir(&dir).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("-reclaim-")
    }));
    fs::remove_dir(&lock).unwrap();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn stale_reclaim_restores_a_non_empty_directory() {
    let dir = temp_dir("reclaim-nonempty");
    let lock = lock_path(&auth_path(&dir));
    fs::create_dir(&lock).unwrap();
    fs::write(lock.join("unexpected"), b"x").unwrap();
    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    let snapshot = lock_snapshot(&lock).unwrap();

    assert!(reclaim_observed_lock(&lock, &snapshot).is_err());
    assert!(lock.join("unexpected").is_file());
    fs::remove_dir_all(&lock).unwrap();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn restore_displaced_keeps_a_fresh_lock() {
    let dir = temp_dir("reclaim-fresh");
    let lock = lock_path(&auth_path(&dir));
    let tombstone = dir.join(".auth.json.lock-reclaim-fresh.tmp");
    fs::create_dir(&tombstone).unwrap();
    fs::write(tombstone.join("old"), b"x").unwrap();
    fs::create_dir(&lock).unwrap();

    let result = restore_displaced(&tombstone, &lock);

    assert!(result.is_err(), "restore must not replace a fresh lock");
    assert!(lock.is_dir());
    assert!(!lock.join("old").exists());
    assert!(tombstone.join("old").is_file());
    fs::remove_dir_all(&tombstone).unwrap();
    fs::remove_dir(&lock).unwrap();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn stale_reclaim_leaves_no_tombstones() {
    let dir = temp_dir("reclaim-clean");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let lock = lock_path(&auth_path(&dir));
    fs::create_dir(&lock).unwrap();
    open_lock_dir(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();

    update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    })
    .unwrap();

    assert!(!lock.exists());
    assert!(!fs::read_dir(&dir).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("-reclaim-")
    }));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_synchronous_writer_leaves_a_refresh_lock_between_heartbeats_alone() {
    let dir = temp_dir("between-heartbeats");
    write_auth_json(&dir, object! {anthropic: api_key("stored")});
    let (_, guard) = lock_auth_json(&dir, || false).unwrap();
    // The refresh holder renews its lock every 15 seconds, so at 11 seconds it is still live.
    guard
        .held
        .handle
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(11))
        .unwrap();

    let result = update_json(&dir, "auth.json", |doc| {
        doc["openai"] = api_key("new");
        Ok(())
    });

    assert!(result.is_err(), "the writer must not take a live lock");
    guard.ensure_owned().unwrap();
    drop(guard);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn saving_a_credential_leaves_an_auth_file_that_is_not_an_object_alone() {
    let dir = temp_dir("not-an-object");
    fs::write(auth_path(&dir), r#"[{"anthropic":{"type":"api_key","key":"stored"}}]"#).unwrap();
    let before = fs::read(auth_path(&dir)).unwrap();
    let result = update_auth_json(&dir, |doc| {
        doc["openai"] = api_key("new");
        Ok(true)
    });
    assert!(result.is_err());
    assert_eq!(fs::read(auth_path(&dir)).unwrap(), before);
    let _ = fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_refused_credential_write_names_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("typo-auth-readonly-{}", crate::freepi::new_uuid()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let result = update_auth_json(&dir, |_| Ok(true));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    let error = result.unwrap_err().to_string();
    assert!(error.starts_with("Could not save ") && error.contains("auth.json: permission denied"), "{error}");
}
