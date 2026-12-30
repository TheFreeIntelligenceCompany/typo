//! `typo trigger serve` through the real binary and real sockets. A run needs no model: a
//! `UserPromptSubmit` hook records the rendered prompt and blocks it.
#![cfg(unix)]
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

struct Env {
    dir: std::path::PathBuf,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-trigger-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("agent")).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        Self { dir }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        command
            .args(args)
            .current_dir(self.dir.join("work"))
            .env("TYPO_AGENT_DIR", self.dir.join("agent"))
            .env("HOME", &self.dir)
            .env("TYPO_OFFLINE", "1")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        self.command(args).output().unwrap()
    }

    fn secret(&self, name: &str, value: &str) {
        let mut child = self.command(&["secret", "set", name, "--stdin"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(value.as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
    }

    /// Record every prompt a run is asked to send, wait `delay` seconds, then refuse it.
    fn record_prompts(&self, delay: u32) {
        use std::os::unix::fs::PermissionsExt;
        let script = self.dir.join("record.sh");
        let log = self.dir.join("prompts.jsonl");
        std::fs::write(&script, format!("#!/bin/sh\ncat >> {0}\necho >> {0}\nsleep {delay}\necho refused >&2\nexit 2\n", log.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            self.dir.join("agent/settings.json"),
            format!(r#"{{"hooks":{{"UserPromptSubmit":[{{"hooks":[{{"command":"{}"}}]}}]}}}}"#, script.display()),
        )
        .unwrap();
    }

    fn prompts(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("prompts.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| json::parse(l).unwrap()["prompt"].as_str().unwrap().to_owned())
            .collect()
    }

    fn serve(&self) -> (Server, u16) {
        let mut child = self.command(&["trigger", "serve", "--port", "0"]).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        let port = line.split("127.0.0.1:").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|p| p.parse().ok()).unwrap_or_else(|| panic!("no port in {line:?}"));
        (Server(child), port)
    }
}

/// Stops the listener even when an assertion fails, so a failing test cannot leave it running.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn request(port: u16, method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> (u16, json::JsonValue) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30))).unwrap();
    let mut text = format!("{method} {target} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n", body.len());
    for (key, value) in headers {
        text.push_str(&format!("{key}: {value}\r\n"));
    }
    write!(stream, "{text}\r\n{body}").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let code = response.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = response.split("\r\n\r\n").nth(1).unwrap_or("");
    (code, json::parse(body).unwrap_or(json::JsonValue::Null))
}

/// `/health`, or `None` when the server refused or reset the connection because it was busy.
fn health(port: u16) -> Option<u16> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok()?;
    stream.write_all(b"GET /health HTTP/1.1\r\nHost: l\r\n\r\n").ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    response.split_whitespace().nth(1)?.parse().ok()
}

fn hmac_header(key: &str, body: &str) -> String {
    // The same construction GitHub documents; computed here with the system's openssl so the test
    // does not check the implementation against itself.
    let mut child = Command::new("openssl").args(["dgst", "-sha256", "-hmac", key]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    format!("sha256={}", out.trim().rsplit(' ').next().unwrap())
}

#[test]
fn a_trigger_without_credentials_is_refused_at_startup() {
    let env = Env::new("open");
    std::fs::write(env.dir.join("agent/triggers.json"), format!(r#"{{"triggers":{{"open":{{"prompt":"p","cwd":"{}"}}}}}}"#, env.dir.display())).unwrap();
    let out = env.run(&["trigger", "serve", "--port", "0"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no credentials"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn requests_are_authenticated_rendered_and_run_through_the_engine() {
    let env = Env::new("flow");
    env.record_prompts(0);
    env.secret("DEPLOY_TOKEN", "tok-123");
    let added = env.run(&["trigger", "add", "deploy", "Deploy of {{body.service}} finished: {{body.status}} (env {{query.env}}, event {{header.x-event}})", "--token-secret", "DEPLOY_TOKEN"]);
    assert!(added.status.success(), "{}", String::from_utf8_lossy(&added.stderr));
    assert!(String::from_utf8_lossy(&env.run(&["trigger", "list"]).stdout).contains("token DEPLOY_TOKEN"));
    let (_server, port) = env.serve();

    assert_eq!(request(port, "GET", "/health", &[], "").0, 200);
    let body = r#"{"service":"api","status":"failed"}"#;
    for (name, headers) in [
        ("no credentials", vec![]),
        ("wrong token", vec![("Authorization", "Bearer nope")]),
    ] {
        assert_eq!(request(port, "POST", "/trigger/deploy", &headers, body).0, 401, "{name}");
    }
    assert_eq!(request(port, "POST", "/trigger/missing", &[("Authorization", "Bearer tok-123")], body).0, 401, "an unknown trigger looks like a failed login");
    assert_eq!(request(port, "GET", "/trigger/deploy", &[("Authorization", "Bearer tok-123")], "").0, 405);
    assert_eq!(request(port, "POST", "/nope", &[], "").0, 404);
    assert!(env.prompts().is_empty(), "nothing ran for a refused request");

    let (code, reply) = request(port, "POST", "/trigger/deploy?wait=1&env=prod", &[("Authorization", "Bearer tok-123"), ("X-Event", "deploy")], body);
    assert_eq!(code, 200, "{reply}");
    assert_eq!(reply["status"], "failed (exit 1)", "{reply}");
    assert!(reply["output"].as_str().unwrap().contains("Prompt blocked by a hook"), "{reply}");
    assert_eq!(env.prompts(), ["Deploy of api finished: failed (env prod, event deploy)"]);

    let (code, reply) = request(port, "POST", "/trigger/deploy", &[("Authorization", "Bearer tok-123")], body);
    assert_eq!(code, 202, "{reply}");
    assert!(reply["log"].as_str().unwrap().contains("/runs/trigger-deploy/"));
}

#[test]
fn a_run_that_is_still_going_answers_409_and_signatures_are_verified() {
    let env = Env::new("busy");
    env.record_prompts(3);
    env.secret("HOOK_KEY", "shared-secret");
    assert!(env.run(&["trigger", "add", "gh", "Event: {{body.action}}", "--hmac-secret", "HOOK_KEY"]).status.success());
    let (_server, port) = env.serve();
    let body = r#"{"action":"opened"}"#;
    let good = hmac_header("shared-secret", body);
    let bad = hmac_header("other-secret", body);
    assert_eq!(request(port, "POST", "/trigger/gh", &[("X-Hub-Signature-256", &bad)], body).0, 401);
    assert_eq!(request(port, "POST", "/trigger/gh", &[], body).0, 401);
    let (first, _) = request(port, "POST", "/trigger/gh", &[("X-Hub-Signature-256", &good)], body);
    assert_eq!(first, 202);
    let (second, reply) = request(port, "POST", "/trigger/gh", &[("X-Hub-Signature-256", &good)], body);
    assert_eq!(second, 409, "{reply}");
    // Once it finishes, the next request is accepted again.
    std::thread::sleep(std::time::Duration::from_secs(6));
    assert_eq!(request(port, "POST", "/trigger/gh", &[("X-Hub-Signature-256", &good)], body).0, 202);
    assert_eq!(env.prompts()[0], "Event: opened");
}

#[test]
fn oversized_and_chunked_requests_are_refused() {
    let env = Env::new("limits");
    env.secret("K", "k");
    assert!(env.run(&["trigger", "add", "t", "x", "--token-secret", "K"]).status.success());
    let (_server, port) = env.serve();
    let huge = "x".repeat(1024 * 1024 + 1);
    assert_eq!(request(port, "POST", "/trigger/t", &[("Authorization", "Bearer k")], &huge).0, 413);
    assert_eq!(request(port, "POST", "/trigger/t", &[("Transfer-Encoding", "chunked"), ("Authorization", "Bearer k")], "0\r\n\r\n").0, 411);
}

#[test]
fn a_client_that_drips_its_request_is_cut_off_and_cannot_hold_the_server() {
    let env = Env::new("drip");
    env.secret("K", "k");
    assert!(env.run(&["trigger", "add", "t", "x", "--token-secret", "K"]).status.success());
    let (_server, port) = env.serve();
    // Many connections that send a little and then nothing, more than the server has slots for.
    let mut idle: Vec<TcpStream> = (0..70).filter_map(|_| TcpStream::connect(("127.0.0.1", port)).ok()).collect();
    for stream in &mut idle {
        let _ = stream.write_all(b"POST /trigger/t HTTP/1.1\r\n");
    }
    // The server answers the extra ones with 503 straight away, never hanging on them.
    let started = std::time::Instant::now();
    let busy = health(port);
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "the accept loop must not stall");
    assert!(busy.is_none() || busy == Some(200) || busy == Some(503), "{busy:?}");
    drop(idle);
    // Slots come back once the idle clients are gone.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut healthy = false;
    for _ in 0..20 {
        if health(port) == Some(200) {
            healthy = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    assert!(healthy, "the server recovers when the connections go away");
}

#[test]
fn removing_a_trigger_removes_only_the_token_it_generated() {
    let env = Env::new("rm");
    let secrets = |env: &Env| String::from_utf8_lossy(&env.run(&["secret", "list"]).stdout).into_owned();
    assert!(env.run(&["trigger", "add", "t9", "x"]).status.success());
    assert!(secrets(&env).contains("TYPO_TRIGGER_T9_TOKEN"));
    let removed = env.run(&["trigger", "rm", "t9"]);
    assert!(removed.status.success(), "{}", String::from_utf8_lossy(&removed.stderr));
    assert!(String::from_utf8_lossy(&removed.stdout).contains("and its generated token"), "{}", String::from_utf8_lossy(&removed.stdout));
    assert!(!secrets(&env).contains("TYPO_TRIGGER_T9_TOKEN"), "the generated token is gone");

    // A token the user named stays: they may use it elsewhere.
    env.secret("MY_TOKEN", "synthetic-user-token");
    assert!(env.run(&["trigger", "add", "t8", "x", "--token-secret", "MY_TOKEN"]).status.success());
    let removed = env.run(&["trigger", "rm", "t8"]);
    assert!(removed.status.success());
    assert!(!String::from_utf8_lossy(&removed.stdout).contains("token"), "{}", String::from_utf8_lossy(&removed.stdout));
    assert!(secrets(&env).contains("MY_TOKEN"));
}

#[test]
fn a_secret_flag_naming_a_missing_secret_is_refused() {
    let env = Env::new("nosecret");
    let out = env.run(&["trigger", "add", "t2", "x", "--token-secret", "NOPE"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("NOPE") && stderr.contains("typo secret set NOPE"), "{stderr}");
    assert!(!String::from_utf8_lossy(&env.run(&["trigger", "list"]).stdout).contains("t2"), "nothing was saved");
}

#[test]
fn a_trigger_list_that_cannot_be_read_whole_is_never_saved_over() {
    let env = Env::new("damaged");
    assert!(env.run(&["trigger", "add", "keep", "p"]).status.success());
    let file = env.dir.join("agent/triggers.json");
    let good = std::fs::read(&file).unwrap();
    let mut not_utf8 = good.clone();
    not_utf8.push(0xff);
    let partial = br#"{"triggers":{"keep":{"prompt":"p"},"ok":{"prompt":"q","cwd":"/"}}}"#.to_vec();
    for damaged in [not_utf8, partial] {
        std::fs::write(&file, &damaged).unwrap();
        for command in [&["trigger", "add", "new", "p"][..], &["trigger", "rm", "ok"], &["trigger", "list"]] {
            assert!(!env.run(command).status.success(), "{command:?}");
        }
        assert_eq!(std::fs::read(&file).unwrap(), damaged);
    }
}

#[test]
fn triggers_added_at_the_same_time_are_all_kept() {
    let env = Env::new("concurrent");
    env.secret("SHARED_TOKEN", "synthetic-shared-token");
    let children: Vec<_> = (0..16)
        .map(|n| env.command(&["trigger", "add", &format!("t{n}"), "p", "--token-secret", "SHARED_TOKEN"]).stdout(Stdio::null()).spawn().unwrap())
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let listing = env.run(&["trigger", "list"]);
    assert_eq!(String::from_utf8_lossy(&listing.stdout).lines().count(), 16);
}

#[test]
fn a_new_trigger_never_takes_over_another_triggers_token() {
    let env = Env::new("collide");
    assert!(env.run(&["trigger", "add", "a-b", "p"]).status.success());
    let token = |name: &str| String::from_utf8_lossy(&env.run(&["secret", "get", name, "--show"]).stdout).trim().to_owned();
    let first = token("TYPO_TRIGGER_A_B_TOKEN");
    assert!(!first.is_empty());
    for other in ["a_b", "A-B"] {
        assert!(env.run(&["trigger", "add", other, "p"]).status.success(), "{other}");
    }
    assert_eq!(token("TYPO_TRIGGER_A_B_TOKEN"), first);
    let listing = String::from_utf8_lossy(&env.run(&["trigger", "list"]).stdout).into_owned();
    assert!(listing.contains("TYPO_TRIGGER_A_B_TOKEN_2") && listing.contains("TYPO_TRIGGER_A_B_TOKEN_3"), "{listing}");
    assert!(env.run(&["trigger", "rm", "a_b"]).status.success());
    assert!(token("TYPO_TRIGGER_A_B_TOKEN_2").is_empty());
    assert_eq!(token("TYPO_TRIGGER_A_B_TOKEN"), first);
}

#[test]
fn a_model_from_no_provider_is_refused_before_anything_is_saved() {
    let env = Env::new("model");
    let out = env.run(&["trigger", "add", "deploy", "p", "--model", "nobody-has-this/model"]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!out.status.success() && said.contains("nobody-has-this"), "{said}");
    assert!(!env.dir.join("agent/triggers.json").exists());
}

#[test]
fn a_refused_client_cannot_keep_its_connection_by_trickling_bytes() {
    let env = Env::new("trickle");
    let (_server, port) = env.serve();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(b"POST /trigger/none HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 4"), "{answer}");
    let started = std::time::Instant::now();
    // The server has finished sending; a write fails once it has let the connection go.
    let closed = (0..16).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(500));
        stream.write_all(b"x").is_err()
    });
    assert!(closed, "still open after {:?}", started.elapsed());
}
