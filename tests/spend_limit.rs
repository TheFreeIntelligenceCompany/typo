//! The spending limit, on the real binary and a real session file. The session already holds
//! more spending than the limit, so every run stops before it would contact a provider.
#![cfg(unix)]
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

struct Project(PathBuf);
impl Project {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-spend-{label}-{}", std::process::id()));
        fs::create_dir_all(dir.join("agent")).unwrap();
        let cwd = dir.canonicalize().unwrap();
        let lines = [
            json::object! {"type":"session",version:3,id:"11111111-1111-4111-8111-111111111111",
                timestamp:"2026-01-01T00:00:00.000Z",cwd:cwd.to_str().unwrap()},
            json::object! {"type":"message",id:"aaaa0001",parentId:json::Null,timestamp:"2026-01-01T00:00:01.000Z",
                message:json::object!{role:"user",content:"hello",timestamp:1}},
            json::object! {"type":"message",id:"aaaa0002",parentId:"aaaa0001",timestamp:"2026-01-01T00:00:02.000Z",
                message:json::object!{role:"assistant",content:json::array![json::object!{"type":"text",text:"earlier answer"}],
                    api:"anthropic-messages",provider:"anthropic",model:"claude-sonnet-4-5",stopReason:"stop",timestamp:2,
                    usage:json::object!{input:10,output:10,cacheRead:0,cacheWrite:0,totalTokens:20,
                        cost:json::object!{input:0.2,output:0.3,cacheRead:0,cacheWrite:0,total:0.5}}}},
        ];
        let text: String = lines.iter().map(|l| l.dump() + "\n").collect();
        fs::write(dir.join("session.jsonl"), text).unwrap();
        Self(dir)
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", self.0.join("agent"))
            .env("ANTHROPIC_API_KEY", "dummy")
            .current_dir(&self.0)
            .args(["--provider", "anthropic", "--model", "claude-sonnet-4-5", "--session"])
            .arg(self.0.join("session.jsonl"));
        command
    }
    fn print(&self, args: &[&str]) -> Output {
        self.command().arg("-p").args(args).stdin(Stdio::null()).output().unwrap()
    }
    fn entries(&self) -> Vec<json::JsonValue> {
        fs::read_to_string(self.0.join("session.jsonl"))
            .unwrap()
            .lines()
            .map(|l| json::parse(l).expect("session stays valid JSONL"))
            .collect()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_print_run_over_the_limit_stops_with_its_own_exit_code() {
    let p = Project::new("print");
    let out = p.print(&["--spend-limit", "0.10", "go on"]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(err.contains("spending limit") && err.contains("spent $0.50 ") && err.contains("$0.10"), "{err}");
    let entries = p.entries();
    let last = &entries.last().unwrap()["message"];
    assert_eq!(last["stopReason"], "error");
    assert!(last["errorMessage"].as_str().unwrap().contains("spending limit"), "{last}");
    // The stopped session opens again, and the next run stops the same way.
    assert_eq!(p.print(&["--spend-limit", "0.10", "again"]).status.code(), Some(3));
}

#[test]
fn the_setting_applies_without_the_flag_and_a_project_cannot_loosen_it() {
    let p = Project::new("settings");
    fs::write(p.0.join("agent/settings.json"), r#"{"sessionSpendLimit":0.25}"#).unwrap();
    fs::create_dir(p.0.join(".pi")).unwrap();
    for project in [r#"{"sessionSpendLimit":100}"#, r#"{"sessionSpendLimit":"off"}"#, r#"{"sessionSpendLimit":null}"#] {
        fs::write(p.0.join(".pi/settings.json"), project).unwrap();
        let out = p.print(&["--approve", "go on"]);
        assert_eq!(out.status.code(), Some(3), "{project}: {}", text(&out.stderr));
        assert!(text(&out.stderr).contains("$0.25"), "{project}: {}", text(&out.stderr));
    }
    // A project may still ask for less.
    fs::write(p.0.join(".pi/settings.json"), r#"{"sessionSpendLimit":0.05}"#).unwrap();
    let out = p.print(&["--approve", "go on"]);
    assert!(text(&out.stderr).contains("$0.05"), "{}", text(&out.stderr));
}

#[test]
fn a_value_that_is_no_amount_is_refused_in_words() {
    let p = Project::new("nonsense");
    for bad in ["lots", "0", "-1", "inf"] {
        let out = p.print(&["--spend-limit", bad, "go on"]);
        assert!(!out.status.success());
        assert!(text(&out.stderr).contains("Use a number of dollars"), "{bad}: {}", text(&out.stderr));
    }
    fs::write(p.0.join("agent/settings.json"), r#"{"sessionSpendLimit":"a lot"}"#).unwrap();
    let out = p.print(&["go on"]);
    assert!(text(&out.stderr).contains("sessionSpendLimit"), "{}", text(&out.stderr));
}

#[test]
fn an_rpc_turn_over_the_limit_ends_with_an_ordinary_error_message() {
    let p = Project::new("rpc");
    let mut child = p
        .command()
        .args(["--mode", "rpc", "--spend-limit", "0.10"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, r#"{{"type":"prompt","id":"p","message":"go on"}}"#).unwrap();
    let mut seen = String::new();
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap()));
    for line in lines.by_ref().map(Result::unwrap) {
        let event = json::parse(&line).unwrap();
        assert_ne!(event["type"], "permission_request");
        if event["type"] == "message_end" && event["message"]["role"] == "assistant" {
            assert_eq!(event["message"]["stopReason"], "error");
            seen = event["message"]["errorMessage"].to_string();
        }
        if event["type"] == "agent_settled" {
            break;
        }
    }
    drop(stdin);
    child.wait().unwrap();
    assert!(seen.contains("spending limit"), "{seen}");
}
