//! `typo cron` through the real binary. Runs need no model: a prompt that a `UserPromptSubmit` hook
//! blocks still goes through the whole machinery (tick, headless process, log, result). Such a run
//! is recorded as failed.
#![cfg(unix)]
use std::process::{Command, Output, Stdio};

struct Env {
    dir: std::path::PathBuf,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-cron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("agent")).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        Self { dir }
    }

    fn typo(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["cron"])
            .args(args)
            .current_dir(self.dir.join("work"))
            .env("TYPO_AGENT_DIR", self.dir.join("agent"))
            .env("HOME", &self.dir)
            .env("TYPO_OFFLINE", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn out(&self, args: &[&str]) -> String {
        let output = self.typo(args);
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// A hook that blocks every prompt after `delay` seconds, so a run needs no model.
    fn block_prompts(&self, delay: u32) {
        use std::os::unix::fs::PermissionsExt;
        let script = self.dir.join("block.sh");
        std::fs::write(&script, format!("#!/bin/sh\ncat >/dev/null\nsleep {delay}\necho 'blocked for the test' >&2\nexit 2\n")).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            self.dir.join("agent/settings.json"),
            format!(r#"{{"hooks":{{"UserPromptSubmit":[{{"hooks":[{{"command":"{}"}}]}}]}}}}"#, script.display()),
        )
        .unwrap();
    }

    /// Workers run detached after a tick; wait until `done` holds for the stored jobs.
    fn wait_for(&self, what: &str, done: impl Fn(&json::JsonValue) -> bool) -> json::JsonValue {
        for _ in 0..300 {
            let jobs = self.jobs();
            if done(&jobs) {
                return jobs;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("timed out waiting for {what}: {:#}", self.jobs());
    }

    fn jobs(&self) -> json::JsonValue {
        json::parse(&std::fs::read_to_string(self.dir.join("agent/automation/jobs.json")).unwrap()).unwrap()
    }

    fn make_due(&self) {
        self.make_due_from(0);
    }

    /// Only the jobs from `first` on become due.
    fn make_due_from(&self, first: usize) {
        let mut jobs = self.jobs();
        for index in 0..jobs["jobs"].len() {
            jobs["jobs"][index]["nextFireAt"] = if index >= first { 1u64 } else { 9_999_999_999_999u64 }.into();
        }
        std::fs::write(self.dir.join("agent/automation/jobs.json"), jobs.dump()).unwrap();
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn jobs_are_added_listed_paused_resumed_and_removed_by_name_or_id() {
    let env = Env::new("crud");
    let added = env.out(&["add", "*/10 * * * *", "check the build", "--name", "build", "--permission-mode", "read-only"]);
    assert!(added.contains("Added j-") && added.contains("(build)"), "{added}");
    let listing = env.out(&["list"]);
    assert!(listing.contains("build") && listing.contains("[*/10 * * * *]") && listing.contains("never run"), "{listing}");
    let json = json::parse(&env.out(&["list", "--json"])).unwrap();
    assert_eq!(json[0]["permissionMode"], "read-only");
    assert!(env.out(&["show", "build"]).contains("check the build"));
    assert!(env.out(&["pause", "build"]).contains("Paused build."));
    assert!(env.out(&["list"]).contains("paused"));
    assert!(env.out(&["resume", "build"]).contains("Resumed build."));
    assert!(env.out(&["next", "2"]).lines().count() == 2);
    assert!(env.out(&["rm", "build"]).contains("Removed 1 job: build."));
    assert!(env.out(&["list"]).contains("No scheduled jobs"));
    assert!(!env.typo(&["show", "build"]).status.success());
    for bad in [&["add", "not a schedule", "x"][..], &["add", "5m", "x", "--permission-mode", "bogus"], &["add", "5m"], &["add", "5m", "x", "--timeout", "soon"]] {
        assert!(!env.typo(bad).status.success(), "{bad:?}");
    }
}

#[test]
fn tick_runs_due_jobs_once_records_the_result_and_keeps_the_log() {
    let env = Env::new("tick");
    env.block_prompts(0);
    env.out(&["add", "1h", "say hi", "--name", "hi", "--max-runs", "1"]);
    assert_eq!(env.out(&["tick"]).trim(), "", "nothing is due yet");
    env.make_due();
    assert!(env.out(&["tick"]).contains("started 1 job"));
    let jobs = env.wait_for("the run to be recorded", |j| j["jobs"][0]["last"]["status"].is_string());
    assert_eq!(env.out(&["tick"]).trim(), "", "a second tick must not start it again");
    let job = &jobs["jobs"][0];
    assert_eq!(job["runs"], 1);
    assert_eq!(job["last"]["status"], "failed (exit 1)");
    assert_eq!(job["enabled"], false, "maxRuns reached");
    let log = env.out(&["logs", "hi"]);
    assert!(log.contains("blocked for the test") && log.contains("# failed"), "{log}");
    assert!(env.out(&["logs", "hi", "--list"]).contains(".log"));
}

#[test]
fn a_run_that_overstays_its_timeout_is_stopped_and_an_overlapping_one_is_skipped() {
    let env = Env::new("timeout");
    env.block_prompts(8);
    env.out(&["add", "1h", "slow", "--name", "slow", "--timeout", "2s"]);
    env.make_due();
    let started = std::time::Instant::now();
    env.out(&["tick"]);
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "a tick hands the job to a worker and returns");
    let jobs = env.wait_for("the timeout", |j| j["jobs"][0]["last"]["status"].is_string());
    assert!(started.elapsed() < std::time::Duration::from_secs(20), "the run must be stopped, not waited out");
    let status = jobs["jobs"][0]["last"]["status"].as_str().unwrap().to_owned();
    assert!(status.starts_with("timed out after 2s"), "{status}");

    // While one run holds the job, a tick that finds it due again skips instead of piling up.
    env.out(&["add", "1h", "slow2", "--name", "slow2", "--timeout", "5s"]);
    let id = env.jobs()["jobs"][1]["id"].as_str().unwrap().to_owned();
    let first = std::thread::spawn({
        let dir = env.dir.clone();
        let id = id.clone();
        move || {
            Command::new(env!("CARGO_BIN_EXE_typo"))
                .args(["cron", "run", &id])
                .env("TYPO_AGENT_DIR", dir.join("agent"))
                .env("HOME", &dir)
                .env("TYPO_OFFLINE", "1")
                .current_dir(dir.join("work"))
                .output()
                .unwrap()
        }
    });
    std::thread::sleep(std::time::Duration::from_millis(1500));
    env.make_due_from(1);
    env.out(&["tick"]);
    // The skipped run is not counted and does not replace the result of the run that is going.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let jobs = env.jobs();
    let job = jobs["jobs"].members().find(|j| j["id"] == id.as_str()).unwrap();
    assert!(!job["last"]["status"].as_str().is_some_and(|s| s.starts_with("skipped")), "{jobs:#}");
    let _ = first.join();
}

#[test]
fn a_duplicate_or_empty_name_is_refused() {
    let env = Env::new("dupname");
    let first = env.out(&["add", "1h", "first job", "--name", "j1"]);
    let id = first.split_whitespace().nth(1).unwrap();
    let second = env.typo(&["add", "2h", "second job", "--name", "j1"]);
    assert!(!second.status.success());
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(stderr.contains("j1") && stderr.contains(id), "{stderr}");
    assert!(env.out(&["show", "j1"]).contains("first job"), "the name still picks out one job");
    // The default name is the prompt's first words, so the same prompt twice collides too.
    env.out(&["add", "1h", "check the build"]);
    assert!(!env.typo(&["add", "5m", "check the build"]).status.success());
    let empty = env.typo(&["add", "1h", "x", "--name", ""]);
    assert!(!empty.status.success() && String::from_utf8_lossy(&empty.stderr).contains("--name is empty"));
}

/// Hold the lock a run of `id` takes, as a run that is still going would.
fn hold_run_lock(env: &Env, id: &str) -> std::fs::File {
    let runs = env.dir.join("agent/automation/runs").join(id);
    std::fs::create_dir_all(&runs).unwrap();
    let file = std::fs::File::create(runs.join(".running")).unwrap();
    rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive).unwrap();
    file
}

#[test]
fn a_skipped_run_does_not_pause_a_job_at_its_run_limit() {
    let env = Env::new("skip-limit");
    env.block_prompts(0);
    env.out(&["add", "1h", "say hi", "--name", "hi", "--max-runs", "1"]);
    let id = env.jobs()["jobs"][0]["id"].as_str().unwrap().to_owned();
    let held = hold_run_lock(&env, &id);
    env.make_due();
    env.out(&["tick"]);
    let jobs = env.wait_for("the claim to be handed back", |j| j["jobs"][0]["runs"] == 0 && j["jobs"][0]["enabled"] == true);
    assert!(jobs["jobs"][0]["last"].is_null());
    drop(held);
}

#[test]
fn a_manual_run_that_is_skipped_is_neither_counted_nor_recorded() {
    let env = Env::new("skip-manual");
    env.out(&["add", "1h", "say hi", "--name", "hi", "--max-runs", "1"]);
    let id = env.jobs()["jobs"][0]["id"].as_str().unwrap().to_owned();
    let _held = hold_run_lock(&env, &id);
    let output = env.typo(&["run", "hi"]);
    assert!(String::from_utf8_lossy(&output.stdout).contains("skipped"));
    let job = &env.jobs()["jobs"][0];
    assert_eq!((job["runs"].as_u64(), job["enabled"].as_bool()), (Some(0), Some(true)));
    assert!(job["last"].is_null(), "{job:#}");
}

#[test]
fn manual_runs_stop_at_the_run_limit_and_a_limit_of_zero_means_none() {
    let env = Env::new("limit");
    env.block_prompts(0);
    env.out(&["add", "1h", "say hi", "--name", "once", "--max-runs", "1"]);
    env.out(&["add", "1h", "say hi", "--name", "always", "--max-runs", "0"]);
    env.typo(&["run", "once"]);
    assert_eq!(env.jobs()["jobs"][0]["enabled"], false);
    env.make_due_from(1);
    env.out(&["tick"]);
    let jobs = env.wait_for("the run", |j| j["jobs"][1]["last"]["status"].is_string());
    assert_eq!(jobs["jobs"][1]["enabled"], true);
    assert!(jobs["jobs"][1]["maxRuns"].is_null());
}

#[test]
fn a_run_that_cannot_start_is_recorded_as_failed() {
    let env = Env::new("no-cwd");
    let gone = env.dir.join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    env.out(&["add", "1h", "say hi", "--name", "hi", "--cwd", gone.to_str().unwrap()]);
    std::fs::remove_dir(&gone).unwrap();
    env.make_due();
    env.out(&["tick"]);
    let jobs = env.wait_for("the failure", |j| j["jobs"][0]["last"]["status"].is_string());
    let status = jobs["jobs"][0]["last"]["status"].as_str().unwrap();
    assert!(status.starts_with("failed: Could not start typo"), "{status}");
}

#[test]
fn runs_in_the_same_second_keep_separate_logs() {
    let env = Env::new("logs");
    env.block_prompts(0);
    env.out(&["add", "1h", "say hi", "--name", "hi"]);
    for _ in 0..3 {
        env.typo(&["run", "hi"]);
    }
    assert_eq!(env.out(&["logs", "hi", "--list"]).lines().count(), 3);
}

#[test]
fn a_timeout_under_a_second_is_refused() {
    let env = Env::new("short");
    assert!(!env.typo(&["add", "1h", "x", "--timeout", "500ms"]).status.success());
}

#[test]
fn interrupting_a_run_stops_the_headless_typo_it_started() {
    use rustix::process::{Pid, Signal, kill_process, test_kill_process};
    use std::os::unix::fs::PermissionsExt;
    let env = Env::new("interrupt");
    // The hook runs under a shell of the headless typo, whose id it writes down before waiting.
    let pid_file = env.dir.join("headless.pid");
    let script = env.dir.join("block.sh");
    std::fs::write(&script, format!("#!/bin/sh\nps -o ppid= -p $PPID > {}\ncat >/dev/null\nsleep 60\nexit 2\n", pid_file.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(env.dir.join("agent/settings.json"), format!(r#"{{"hooks":{{"UserPromptSubmit":[{{"hooks":[{{"command":"{}"}}]}}]}}}}"#, script.display())).unwrap();
    env.out(&["add", "1h", "slow", "--name", "slow"]);
    let mut run = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["cron", "run", "slow"])
        .current_dir(env.dir.join("work"))
        .env("TYPO_AGENT_DIR", env.dir.join("agent"))
        .env("HOME", &env.dir)
        .env("TYPO_OFFLINE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let wait = |done: &mut dyn FnMut() -> bool| {
        (0..300).any(|_| done() || { std::thread::sleep(std::time::Duration::from_millis(100)); false })
    };
    let mut headless = None;
    assert!(wait(&mut || {
        headless = std::fs::read_to_string(&pid_file).ok().and_then(|t| t.trim().parse().ok()).and_then(Pid::from_raw);
        headless.is_some()
    }));
    let headless = headless.unwrap();
    kill_process(Pid::from_child(&run), Signal::INT).unwrap();
    assert!(wait(&mut || run.try_wait().unwrap().is_some()), "the run ends");
    let stopped = wait(&mut || test_kill_process(headless).is_err());
    let _ = kill_process(headless, Signal::KILL);
    assert!(stopped, "the headless run was left behind");
}
