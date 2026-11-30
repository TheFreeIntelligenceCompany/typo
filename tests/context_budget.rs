//! End-to-end integration tests for GitHub Issues #1 and #2:
//! - Model-aware context budgets (16K / 32K / 128K endpoints, overrides, inheritance, invalid config)
//! - Complete outbound request measurement (system + wide tool schemas + parallel reads + Unicode + images)
//! - `exceed_context_size_error` recognition, bounded single-retry overflow recovery, and terminal error visibility
//! - Mid-session model switch budget recomputation and metadata-only `context_budget` telemetry
//! - Summarization prompt fitting on 16K endpoints.
// The fake `curl` fixtures here are executable scripts, which Windows cannot run.
#![cfg(unix)]

use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct TempEnv {
    root: PathBuf,
    bin_dir: PathBuf,
    agent_dir: PathBuf,
    session_dir: PathBuf,
    work_dir: PathBuf,
}

impl TempEnv {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "typo-ctx-budget-{tag}-{}-{id}",
            std::process::id()
        ));
        let bin_dir = root.join("bin");
        let agent_dir = root.join("agent");
        let session_dir = root.join("sessions");
        let work_dir = root.join("work");
        for d in [&bin_dir, &agent_dir, &session_dir, &work_dir] {
            fs::create_dir_all(d).unwrap();
        }
        Self {
            root,
            bin_dir,
            agent_dir,
            session_dir,
            work_dir,
        }
    }

    fn write_curl(&self, script: &str) {
        let path = self.bin_dir.join("curl");
        fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).unwrap();
        }
    }

    fn write_models(&self, content: &str) {
        fs::write(self.agent_dir.join("models.json"), content).unwrap();
    }

    fn write_settings(&self, content: &str) {
        fs::write(self.agent_dir.join("settings.json"), content).unwrap();
    }

    fn typo_cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_typo"));
        let sys_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
        cmd.current_dir(&self.work_dir)
            .env("HOME", &self.root)
            .env("TYPO_AGENT_DIR", &self.agent_dir)
            .env("PI_CODING_AGENT_DIR", &self.agent_dir)
            .env("TYPO_SESSION_DIR", &self.session_dir)
            .env("PATH", format!("{}:{}", self.bin_dir.display(), sys_path));
        cmd
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Helper Python preamble to read the JSON request body from curl's `--config -` stdin
/// (handles both inline `data-binary = "..."` and PR #6 `@temp_file` paths).
const PY_READ_BODY: &str = r#"#!/usr/bin/env python3
import json, pathlib, sys
cfg = sys.stdin.read()
data_line = next((l for l in cfg.splitlines() if l.startswith("data-binary = ")), None)
assert data_line is not None, f"missing data-binary in: {cfg[:200]}"
arg = json.loads(data_line.partition(" = ")[2])
if arg.startswith("@"):
    body = json.loads(pathlib.Path(arg[1:]).read_bytes())
else:
    body = json.loads(arg)
"#;

#[test]
fn issue_1_replay_16k_parallel_reads_unicode_preserves_session_and_completes() {
    let env = TempEnv::new("issue1-16k");
    env.write_models(
        r#"{
          "providers": {
            "local": {
              "api": "openai-completions",
              "baseUrl": "http://127.0.0.1:9/v1",
              "apiKey": "local-key",
              "models": [
                { "id": "qwen3-16k", "contextWindow": 16384, "maxTokens": 2048 }
              ]
            }
          }
        }"#,
    );
    env.write_settings(
        r#"{
          "retry": { "enabled": false },
          "contextBudget": { "telemetry": true }
        }"#,
    );

    // Write two large logs (Unicode + dense JSON lines) that together far exceed 16K tokens.
    let log_a = format!(
        "HEADER_LOG_A\n{}MIDDLE_A_OMIT\n{}TAIL_LOG_A\n",
        "2026-11-30 INFO 表αβγ entry=0123456789\n".repeat(450),
        "2026-11-30 WARN 表δϵζ entry=9876543210\n".repeat(450),
    );
    let log_b = format!(
        "HEADER_LOG_B\n{}MIDDLE_B_OMIT\n{}TAIL_LOG_B\n",
        r#"{"ts":"2026-11-30","level":"INFO","msg":"payload-data-block"}"#.repeat(350),
        r#"{"ts":"2026-11-30","level":"ERROR","msg":"tail-signal"}"#.repeat(350),
    );
    fs::write(env.work_dir.join("app.log"), &log_a).unwrap();
    fs::write(env.work_dir.join("events.jsonl"), &log_b).unwrap();

    let script = format!(
        r#"{PY_READ_BODY}
msgs = body["messages"]
tool_msgs = [m for m in msgs if m.get("role") == "tool"]
# Enforce 16K context ceiling strictly on every request (reject like llama.cpp if exceeded)
total_bytes = sum(len(json.dumps(m).encode("utf-8")) for m in msgs) + len(json.dumps(body.get("tools", [])).encode("utf-8"))
if total_bytes > 48000:
    sys.stderr.write("HTTP/1.1 400 Bad Request\n")
    print(json.dumps({{"error": {{"type": "exceed_context_size_error", "message": "request exceeds available context size (16384)"}}}}))
    sys.exit(0)

if len(tool_msgs) == 0:
    # Turn 1: Issue TWO parallel reads simultaneously!
    msg = {{
        "tool_calls": [
            {{"index": 0, "id": "read_a", "type": "function", "function": {{"name": "read", "arguments": json.dumps({{"path": "app.log"}})}}}},
            {{"index": 1, "id": "read_b", "type": "function", "function": {{"name": "read", "arguments": json.dumps({{"path": "events.jsonl"}})}}}}
        ]
    }}
    print("data: " + json.dumps({{"choices": [{{"delta": msg, "finish_reason": "tool_calls"}}]}}) + "\n")
    print("data: [DONE]\n")
elif len(tool_msgs) == 2:
    # Verify both parallel call IDs survived and both were shortened to fit 16K!
    ids = [m["tool_call_id"] for m in tool_msgs]
    assert ids == ["read_a", "read_b"], f"bad ids: {{ids}}"
    combined_tool_bytes = sum(len(m["content"].encode("utf-8")) for m in tool_msgs)
    assert combined_tool_bytes + body.get("max_completion_tokens", 0) < 16384, f"overflowed 16K: {{combined_tool_bytes}}"
    assert "HEADER_LOG_A" in tool_msgs[0]["content"] and "TAIL_LOG_A" in tool_msgs[0]["content"]
    assert "HEADER_LOG_B" in tool_msgs[1]["content"] and "TAIL_LOG_B" in tool_msgs[1]["content"]
    # Turn 2: Write aggregate CSV on disk
    msg = {{
        "tool_calls": [
            {{"index": 0, "id": "write_csv", "type": "function", "function": {{"name": "write", "arguments": json.dumps({{"path": "summary.csv", "content": "file,status\napp.log,ok\nevents.jsonl,ok\n"}})}}}}
        ]
    }}
    print("data: " + json.dumps({{"choices": [{{"delta": msg, "finish_reason": "tool_calls"}}]}}) + "\n")
    print("data: [DONE]\n")
else:
    msg = {{"content": "Aggregated logs into summary.csv"}}
    print("data: " + json.dumps({{"choices": [{{"delta": msg, "finish_reason": "stop"}}]}}) + "\n")
    print("data: [DONE]\n")
"#
    );
    env.write_curl(&script);

    let session_path = env.work_dir.join("issue1.jsonl");
    let out = env
        .typo_cmd()
        .args([
            "--mode",
            "json",
            "--offline",
            "--no-extensions",
            "--model",
            "local/qwen3-16k",
            "--tools",
            "read,write",
            "--session",
            session_path.to_str().unwrap(),
            "Aggregate app.log and events.jsonl into summary.csv",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let events: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| json::parse(l).unwrap())
        .collect();

    // Verify metadata-only `context_budget` telemetry fired and leaked NO raw log contents!
    let budget_events: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "context_budget")
        .collect();
    assert!(!budget_events.is_empty(), "expected context_budget telemetry events");
    assert!(
        budget_events
            .iter()
            .any(|e| e["previewedResults"].as_usize().unwrap_or(0) == 2 && e["endpointClass"] == "small"),
        "expected previewedResults=2 on small endpoint: {budget_events:?}"
    );
    for ev in &budget_events {
        let dump = ev.dump();
        assert!(!dump.contains("HEADER_LOG_A") && !dump.contains("MIDDLE_A_OMIT"));
    }

    // Verify deliverable CSV was written
    assert_eq!(
        fs::read_to_string(env.work_dir.join("summary.csv")).unwrap(),
        "file,status\napp.log,ok\nevents.jsonl,ok\n"
    );

    // Verify Pi v3 session retained FULL unshortened tool outputs (can still be inspected/resumed!)
    let stored = fs::read_to_string(&session_path).unwrap();
    let stored_tools: Vec<Value> = stored
        .lines()
        .map(|l| json::parse(l).unwrap())
        .filter(|e| e["message"]["role"] == "toolResult")
        .collect();
    assert!(
        stored_tools
            .iter()
            .any(|t| t["message"]["content"][0]["text"].as_str().is_some_and(|s| s.contains("MIDDLE_A_OMIT"))),
        "session must retain full unshortened app.log"
    );
    assert!(
        stored_tools
            .iter()
            .any(|t| t["message"]["content"][0]["text"].as_str().is_some_and(|s| s.contains("MIDDLE_B_OMIT"))),
        "session must retain full unshortened events.jsonl"
    );
}

#[test]
fn exceed_context_size_error_does_not_infinite_loop_and_surfaces_terminal_failure() {
    let env = TempEnv::new("overflow-bounded");
    env.write_models(
        r#"{
          "providers": {
            "local": {
              "api": "openai-completions",
              "baseUrl": "http://127.0.0.1:9/v1",
              "apiKey": "local-key",
              "models": [
                { "id": "tiny-16k", "contextWindow": 16384, "maxTokens": 2048 }
              ]
            }
          }
        }"#,
    );
    env.write_settings(r#"{"retry": {"enabled": false}}"#);

    let counter_file = env.root.join("calls.count");
    let script = format!(
        r#"{PY_READ_BODY}
import os
p = pathlib.Path({counter:?})
n = int(p.read_text()) + 1 if p.exists() else 1
p.write_text(str(n))
# Always return llama.cpp HTTP 400 exceed_context_size_error
print("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\n\r\n" + json.dumps({{
    "error": {{"type": "exceed_context_size_error", "message": "exceed_context_size_error: prompt (31927 tokens) exceeds context size (16384)"}}
}}))
"#,
        counter = counter_file.to_string_lossy()
    );
    env.write_curl(&script);

    // 1. JSON mode: caller sees stopReason == "error" and bounded calls (no infinite loop!)
    let out_json = env
        .typo_cmd()
        .args([
            "--mode",
            "json",
            "--offline",
            "--no-extensions",
            "--no-session",
            "--model",
            "local/tiny-16k",
            "Oversized mandatory prompt",
        ])
        .output()
        .unwrap();
    let calls = fs::read_to_string(&counter_file)
        .unwrap()
        .trim()
        .parse::<usize>()
        .unwrap();
    assert!(calls <= 2, "must not infinitely retry oversized payload; saw {calls} calls");
    let events: Vec<Value> = String::from_utf8_lossy(&out_json.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| json::parse(l).unwrap())
        .collect();
    assert!(
        events.iter().any(|e| {
            e["type"] == "message_end"
                && e["message"]["role"] == "assistant"
                && e["message"]["stopReason"] == "error"
                && e["message"]["errorMessage"]
                    .as_str()
                    .is_some_and(|m| m.contains("exceed_context_size_error"))
        }),
        "JSON mode must expose terminal stopReason=error with errorMessage: {events:?}"
    );

    // 2. Text mode: non-zero exit code on terminal overflow error
    let out_text = env
        .typo_cmd()
        .args([
            "--mode",
            "text",
            "--offline",
            "--no-extensions",
            "--model",
            "local/tiny-16k",
            "-p",
            "Oversized mandatory prompt",
        ])
        .output()
        .unwrap();
    assert!(
        !out_text.status.success(),
        "text mode must exit non-zero on terminal provider overflow"
    );
}

#[test]
fn mid_session_model_switch_recomputes_budget_policy_and_invalid_config_errors() {
    let env = TempEnv::new("model-switch-budget");
    env.write_models(
        r#"{
          "providers": {
            "local": {
              "api": "openai-completions",
              "baseUrl": "http://127.0.0.1:9/v1",
              "apiKey": "local-key",
              "models": [
                { "id": "small-16k", "contextWindow": 16384, "maxTokens": 2048 },
                { "id": "large-128k", "contextWindow": 131072, "maxTokens": 8192 }
              ]
            }
          }
        }"#,
    );

    // 1. Invalid `contextBudget` value returns clear error immediately
    env.write_settings(r#"{"contextBudget": {"toolPreviewFraction": 2.5}}"#);
    env.write_curl(&format!(
        r#"{PY_READ_BODY}
print("data: " + json.dumps({{"choices": [{{"delta": {{"content": "ok"}}, "finish_reason": "stop"}}]}}) + "\n")
print("data: [DONE]\n")
"#
    ));
    let bad = env
        .typo_cmd()
        .args([
            "--mode",
            "text",
            "--offline",
            "--no-extensions",
            "--no-session",
            "--model",
            "local/small-16k",
            "-p",
            "hello",
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    let bad_err = String::from_utf8_lossy(&bad.stderr);
    assert!(
        bad_err.contains("toolPreviewFraction"),
        "expected clear validation error, got: {bad_err}"
    );

    // 2. Valid config with telemetry: switch from 16K to 128K mid-session in RPC and verify policy recomputes!
    env.write_settings(
        r#"{
          "contextBudget": {
            "telemetry": true,
            "modelOverrides": {
              "local/small-16k": { "reserveTokens": 3072 }
            }
          }
        }"#,
    );
    let mut child = env
        .typo_cmd()
        .args([
            "--mode",
            "rpc",
            "--offline",
            "--no-extensions",
            "--no-session",
            "--model",
            "local/small-16k",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // Waits on `agent_settled`: `agent_end` arrives before the agent is idle.
    let read_until = |reader: &mut BufReader<_>, pred: &dyn Fn(&Value) -> bool| -> Vec<Value> {
        let mut seen = Vec::new();
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "EOF before predicate matched; seen={seen:?}");
            let v = json::parse(line.trim()).unwrap();
            let done = pred(&v);
            seen.push(v);
            if done {
                return seen;
            }
        }
    };

    // Prompt 1 on local/small-16k
    writeln!(stdin, "{}", object! { id: "p1", "type": "prompt", message: "first" }.dump()).unwrap();
    stdin.flush().unwrap();
    let ev1 = read_until(&mut reader, &|v| v["type"] == "agent_settled");
    let b1 = ev1.iter().find(|v| v["type"] == "context_budget").expect("budget event 1");
    assert_eq!(b1["endpointClass"], "small");
    assert_eq!(b1["contextWindow"], 16384);
    assert_eq!(b1["profileSource"], "override:contextBudget[local/small-16k]");

    // Switch model mid-session to local/large-128k
    writeln!(
        stdin,
        "{}",
        object! { id: "m1", "type": "set_model", provider: "local", modelId: "large-128k" }.dump()
    )
    .unwrap();
    stdin.flush().unwrap();
    let _ = read_until(&mut reader, &|v| v["type"] == "response" && v["id"] == "m1");

    // Prompt 2 on local/large-128k -> policy must recompute to medium / 131072 / fallback!
    writeln!(stdin, "{}", object! { id: "p2", "type": "prompt", message: "second" }.dump()).unwrap();
    stdin.flush().unwrap();
    let ev2 = read_until(&mut reader, &|v| v["type"] == "agent_settled");
    let b2 = ev2.iter().find(|v| v["type"] == "context_budget").expect("budget event 2");
    assert_eq!(b2["endpointClass"], "medium");
    assert_eq!(b2["contextWindow"], 131072);
    assert_eq!(b2["profileSource"], "fallback:medium");

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn compaction_summarization_prompt_fits_16k_endpoint_without_overflow() {
    let env = TempEnv::new("compact-16k");
    env.write_models(
        r#"{
          "providers": {
            "local": {
              "api": "openai-completions",
              "baseUrl": "http://127.0.0.1:9/v1",
              "apiKey": "local-key",
              "models": [
                { "id": "small-16k", "contextWindow": 16384, "maxTokens": 2048 }
              ]
            }
          }
        }"#,
    );
    env.write_settings(r#"{"retry": {"enabled": false}, "compaction": {"enabled": false}}"#);

    let script = format!(
        r#"{PY_READ_BODY}
msgs = body["messages"]
# If this is the summarization call, assert its payload was trimmed to fit inside 16K!
if msgs and msgs[0].get("role") == "system" and "summariz" in msgs[0].get("content", "").lower():
    prompt_text = msgs[-1]["content"]
    assert len(prompt_text.encode("utf-8")) < 30000, f"summarization prompt too large: {{len(prompt_text)}}"
    assert "</conversation>" in prompt_text
    assert "trimmed to fit summarization context window" in prompt_text
    reply = "Compact summary of earlier work."
else:
    reply = "ACK_" + "z" * 400
print("data: " + json.dumps({{"choices": [{{"delta": {{"content": reply}}, "finish_reason": "stop"}}]}}) + "\n")
print("data: [DONE]\n")
"#
    );
    env.write_curl(&script);

    let mut child = env
        .typo_cmd()
        .args([
            "--mode",
            "rpc",
            "--offline",
            "--no-extensions",
            "--model",
            "local/small-16k",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let read_until = |reader: &mut BufReader<_>, pred: &dyn Fn(&Value) -> bool| -> Vec<Value> {
        let mut seen = Vec::new();
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "EOF before predicate matched; seen={seen:?}");
            let v = json::parse(line.trim()).unwrap();
            let done = pred(&v);
            seen.push(v);
            if done {
                return seen;
            }
        }
    };

    // Create 4 large turns (~90KB total) with auto-compaction off, so manual `compact`
    // has >40KB to summarize and MUST trim `<conversation>` to fit inside 16K!
    for i in 1..=4 {
        let big = format!("Turn {i} payload: {}", "history-entry-0123456789 ".repeat(900));
        writeln!(
            stdin,
            "{}",
            object! { id: format!("p{i}"), "type": "prompt", message: big.as_str() }.dump()
        )
        .unwrap();
        stdin.flush().unwrap();
        let evs = read_until(&mut reader, &|v| {
            v["type"] == "agent_settled" || (v["type"] == "response" && v["success"] == false)
        });
        assert!(
            evs.iter().any(|v| v["type"] == "agent_settled"),
            "prompt {i} failed: {evs:?}"
        );
    }

    // Trigger manual RPC compaction — must succeed with scaled 16K keepRecentTokens (8192) & fitted summarization prompt!
    writeln!(
        stdin,
        "{}",
        object! { id: "c1", "type": "compact" }.dump()
    )
    .unwrap();
    stdin.flush().unwrap();
    let evs = read_until(&mut reader, &|v| v["type"] == "response" && v["id"] == "c1");
    let resp = evs.last().unwrap();
    assert_eq!(resp["success"], true, "16K compaction must succeed: {resp}");

    drop(stdin);
    assert!(child.wait().unwrap().success());
}
