//! End-to-end integration and protocol-fuzz tests for:
//! 1. Inbound ACP server (`typo acp` and `typo --mode acp`)
//!    - initialize, session/new, session/set_model, session/set_mode, session/list, session/load
//!    - live streaming `session/update` (`agent_message_chunk`, `tool_call`, `tool_call_update`, `plan`)
//!    - bidirectional server→client `session/request_permission` (`allow_once` vs `reject_once`)
//!    - mid-turn `session/cancel`
//! 2. General-purpose inbound MCP server (`typo mcp serve`)
//!    - initialize, ping, tools/list, tools/call (`typo_prompt` w/ progress, `typo_classify`,
//!      `typo_todo`, `typo_sessions`, `typo_models`, `read`, `write`, `bash` + hard safety floor)
//!    - `--read-only` hiding & blocking mutating tools
//!    - resources/list + resources/read, prompts/list + prompts/get
//! 3. Protocol robustness / fuzzing (corrupt JSON, invalid params, unknown methods, clean EOF exit)
// The fake `curl` fixtures here are executable scripts, which Windows cannot run.
#![cfg(unix)]

use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

static COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempEnv {
    dir: PathBuf,
    agent_dir: PathBuf,
    work_dir: PathBuf,
    session_dir: PathBuf,
}

impl TempEnv {
    fn new(tag: &str) -> Self {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "typo-acp-mcp-{tag}-{}-{seq}",
            std::process::id()
        ));
        let agent_dir = dir.join("agent");
        let work_dir = dir.join("work");
        let session_dir = dir.join("sessions");
        fs::create_dir_all(&agent_dir).unwrap();
        fs::create_dir_all(&work_dir).unwrap();
        fs::create_dir_all(&session_dir).unwrap();
        Self {
            dir,
            agent_dir,
            work_dir,
            session_dir,
        }
    }

    fn write_mock_models(&self) {
        fs::write(
            self.agent_dir.join("models.json"),
            r#"{
                "providers": {
                    "local": {
                        "baseUrl": "https://local.test",
                        "api": "openai-completions",
                        "apiKey": "test-key",
                        "models": [
                            {"id": "mock-a", "name": "Mock A", "contextWindow": 128000, "maxTokens": 4096},
                            {"id": "mock-b", "name": "Mock B", "contextWindow": 128000, "maxTokens": 4096}
                        ]
                    },
                    "typesafe": {
                        "baseUrl": "https://cls.test",
                        "api": "typesafe-system-one",
                        "apiKey": "cls-key",
                        "models": [
                            {"id": "jev-latest", "name": "Jev Mock", "type": "classifier", "contextWindow": 16000, "maxTokens": 512}
                        ]
                    }
                }
            }"#,
        )
        .unwrap();
        fs::write(
            self.agent_dir.join("settings.json"),
            r#"{"defaultProvider":"local","defaultModel":"mock-a","defaultClassifierModel":"typesafe/jev-latest"}"#,
        )
        .unwrap();
    }

    fn write_curl(&self, body: &str) {
        let p = self.dir.join("curl");
        fs::write(&p, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn typo_cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_typo"));
        cmd.env_clear()
            .env("HOME", &self.dir)
            .env("TYPO_AGENT_DIR", &self.agent_dir)
            .env("PI_CODING_AGENT_DIR", &self.agent_dir)
            .env("TYPO_SESSION_DIR", &self.session_dir)
            .env("PI_OFFLINE", "1")
            .env(
                "PATH",
                format!(
                    "{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
                    self.dir.display()
                ),
            )
            .current_dir(&self.work_dir);
        cmd
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn send_json(stdin: &mut impl Write, val: &Value) {
    writeln!(stdin, "{}", val.dump()).unwrap();
    stdin.flush().unwrap();
}

fn read_note(reader: &mut BufReader<impl std::io::Read>) -> Value {
    let mut line = String::new();
    assert!(reader.read_line(&mut line).unwrap() > 0, "EOF instead of a notification");
    json::parse(line.trim()).expect("valid jsonrpc line")
}

/// The two notifications that follow a response which changed the permission mode.
fn assert_settings_updates(reader: &mut BufReader<impl std::io::Read>, mode: &str) {
    let note = read_note(reader);
    assert_eq!(note["params"]["update"]["sessionUpdate"], "current_mode_update", "{note}");
    assert_eq!(note["params"]["update"]["currentModeId"], mode, "{note}");
    let note = read_note(reader);
    assert_eq!(note["params"]["update"]["sessionUpdate"], "config_option_update", "{note}");
    assert!(
        note["params"]["update"]["configOptions"]
            .members()
            .any(|c| c["id"] == "mode" && c["currentValue"] == mode),
        "{note}"
    );
}

fn read_until_id(
    reader: &mut BufReader<impl std::io::Read>,
    want_id: u64,
    notes: &mut Vec<Value>,
) -> Value {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "EOF before response id={want_id}; saw notes={notes:?}");
        let msg = json::parse(line.trim()).expect("valid jsonrpc line");
        if msg["id"].as_u64() == Some(want_id) {
            return msg;
        }
        notes.push(msg);
    }
}

#[test]
fn acp_server_full_lifecycle_streaming_todo_plan_and_session_load() {
    let env = TempEnv::new("acp-lifecycle");
    env.write_mock_models();
    env.write_curl(
        r#"#!/usr/bin/env python3
import json, sys
cfg = sys.stdin.read()
data_line = next((l for l in cfg.splitlines() if l.startswith("data-binary = ")), None)
body = json.loads(json.loads(data_line[14:]))
if body["messages"][-1]["role"] == "tool":
    msg = {"content": "ACP_TURN_COMPLETE"}
    reason = "stop"
else:
    msg = {"tool_calls": [
        {"index": 0, "id": "tc1", "type": "function", "function": {"name": "todo", "arguments": json.dumps({"action": "set", "items": [{"id": "t1", "title": "Inspect ACP", "status": "done", "verified": True}]})}}
    ]}
    reason = "tool_calls"
print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": reason}], "usage": {"prompt_tokens": 12, "completion_tokens": 8}}) + "\n")
print("data: [DONE]\n")
"#,
    );

    let mut child = env
        .typo_cmd()
        .args(["acp", "--offline", "--no-extensions", "--model", "local/mock-a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut notes = Vec::new();

    // 1. initialize
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: 1 } },
    );
    let init = read_until_id(&mut reader, 1, &mut notes);
    assert_eq!(init["result"]["protocolVersion"], 1);
    assert_eq!(init["result"]["agentInfo"]["name"], "typo");
    assert_eq!(init["result"]["agentCapabilities"]["loadSession"], true);

    // 2. session/new
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 2,
            method: "session/new",
            params: { cwd: env.work_dir.to_string_lossy().as_ref(), mcpServers: [] }
        },
    );
    let new_res = read_until_id(&mut reader, 2, &mut notes);
    let sid = new_res["result"]["sessionId"].as_str().unwrap().to_owned();
    assert!(!sid.is_empty());
    assert_eq!(new_res["result"]["models"]["currentModelId"], "local/mock-a");

    // 3. session/set_model -> local/mock-b
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 3,
            method: "session/set_model",
            params: { sessionId: sid.as_str(), modelId: "local/mock-b" }
        },
    );
    let set_model = read_until_id(&mut reader, 3, &mut notes);
    assert!(set_model["error"].is_null(), "{set_model}");
    // The mode did not change, so only the options follow.
    let note = read_note(&mut reader);
    assert_eq!(note["params"]["update"]["sessionUpdate"], "config_option_update", "{note}");
    assert!(
        note["params"]["update"]["configOptions"]
            .members()
            .any(|c| c["id"] == "model" && c["currentValue"] == "local/mock-b"),
        "{note}"
    );

    // 4. session/prompt -> streams tool_call, tool_call_update, plan, agent_message_chunk
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 4,
            method: "session/prompt",
            params: {
                sessionId: sid.as_str(),
                prompt: [{ "type": "text", text: "Track ACP work" }]
            }
        },
    );
    let prompt_res = read_until_id(&mut reader, 4, &mut notes);
    assert_eq!(prompt_res["result"]["stopReason"], "end_turn", "{prompt_res}");

    let update_kinds: Vec<&str> = notes
        .iter()
        .filter(|n| n["method"] == "session/update")
        .filter_map(|n| n["params"]["update"]["sessionUpdate"].as_str())
        .collect();
    assert!(update_kinds.contains(&"tool_call"), "{update_kinds:?}");
    assert!(update_kinds.contains(&"tool_call_update"), "{update_kinds:?}");
    assert!(update_kinds.contains(&"plan"), "{update_kinds:?}");
    assert!(update_kinds.contains(&"agent_message_chunk"), "{update_kinds:?}");

    // 5. session/list includes our session
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 5, method: "session/list", params: {} },
    );
    let list_res = read_until_id(&mut reader, 5, &mut notes);
    assert!(
        list_res["result"]["sessions"]
            .members()
            .any(|s| s["sessionId"] == sid.as_str()),
        "{list_res}"
    );

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());

    // 6. Fresh `typo --mode acp` process calls `session/load` and receives replayed history!
    let mut child2 = env
        .typo_cmd()
        .args(["--mode", "acp", "--offline", "--no-extensions", "--model", "local/mock-a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin2 = child2.stdin.take().unwrap();
    let mut reader2 = BufReader::new(child2.stdout.take().unwrap());
    let mut notes2 = Vec::new();
    send_json(
        &mut stdin2,
        &object! { jsonrpc: "2.0", id: 10, method: "session/load", params: { sessionId: sid.as_str(), cwd: env.work_dir.to_string_lossy().as_ref() } },
    );
    let load_res = read_until_id(&mut reader2, 10, &mut notes2);
    assert_eq!(load_res["result"]["sessionId"], sid.as_str(), "{load_res}");
    assert!(
        notes2.iter().any(|n| {
            n["method"] == "session/update"
                && n["params"]["update"]["content"]["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("ACP_TURN_COMPLETE"))
        }),
        "expected replayed assistant history on session/load: {notes2:?}"
    );
    drop(stdin2);
    assert!(child2.wait().unwrap().success());
}

#[test]
fn acp_sessions_ask_by_default_and_respect_a_configured_mode() {
    let new_session_mode = |settings: Option<&str>| {
        let env = TempEnv::new("acp-default-mode");
        if let Some(settings) = settings {
            fs::write(env.agent_dir.join("settings.json"), settings).unwrap();
        }
        let mut child = env
            .typo_cmd()
            .args(["acp", "--offline", "--no-extensions"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        send_json(
            &mut stdin,
            &object! { jsonrpc: "2.0", id: 1, method: "session/new", params: { cwd: env.work_dir.to_string_lossy().as_ref() } },
        );
        let mut notes = Vec::new();
        let reply = read_until_id(&mut reader, 1, &mut notes);
        drop(stdin);
        assert!(child.wait().unwrap().success());
        reply["result"]["modes"]["currentModeId"].to_string()
    };
    assert_eq!(new_session_mode(None), "ask");
    assert_eq!(
        new_session_mode(Some(r#"{"permissionMode":"unrestricted"}"#)),
        "unrestricted"
    );
}

#[test]
fn acp_server_bidirectional_permission_prompt_and_mid_turn_cancel() {
    let env = TempEnv::new("acp-perm-cancel");
    env.write_mock_models();
    env.write_curl(
        r#"#!/usr/bin/env python3
import json, sys, time
cfg = sys.stdin.read()
data_line = next((l for l in cfg.splitlines() if l.startswith("data-binary = ")), None)
body = json.loads(json.loads(data_line[14:]))
last = body["messages"][-1]
if last["role"] == "user" and "SLOW_CANCEL" in str(last.get("content", "")):
    for i in range(10):
        print("data: " + json.dumps({"choices": [{"delta": {"content": f"chunk{i} "}, "finish_reason": None}]}) + "\n", flush=True)
        time.sleep(0.25)
    print("data: " + json.dumps({"choices": [{"delta": {}, "finish_reason": "stop"}]}) + "\n", flush=True)
    print("data: [DONE]\n", flush=True)
elif last["role"] == "tool":
    # The denied call tells the model to stop and ask, not to retry or work around it.
    denied = [m for m in body["messages"] if m.get("role") == "tool" and m.get("tool_call_id") == "w2"]
    text = json.dumps(denied)
    assert "The user denied this `write` call, so it did not run." in text and "requires approval" not in text, text
    msg = {"content": "AFTER_PERMISSIONS"}
    print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "stop"}]}) + "\n")
    print("data: [DONE]\n")
else:
    msg = {"tool_calls": [
        {"index": 0, "id": "w1", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "allowed.txt", "content": "YES_ACP"})}},
        {"index": 1, "id": "w2", "type": "function", "function": {"name": "write", "arguments": json.dumps({"path": "denied.txt", "content": "NO_ACP"})}}
    ]}
    print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "tool_calls"}]}) + "\n")
    print("data: [DONE]\n")
"#,
    );

    let mut child = env
        .typo_cmd()
        .args(["acp", "--offline", "--no-extensions", "--no-session", "--model", "local/mock-a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut notes = Vec::new();

    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 1, method: "session/new", params: { cwd: env.work_dir.to_string_lossy().as_ref() } },
    );
    let sid = read_until_id(&mut reader, 1, &mut notes)["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();

    // Switch session to `ask` mode
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 2, method: "session/set_mode", params: { sessionId: sid.as_str(), modeId: "ask" } },
    );
    let mode_res = read_until_id(&mut reader, 2, &mut notes);
    assert!(mode_res["error"].is_null());
    assert_settings_updates(&mut reader, "ask");

    // Prompt triggers 2 writes -> server sends 2 bidirectional `session/request_permission` requests!
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 3,
            method: "session/prompt",
            params: { sessionId: sid.as_str(), prompt: "write two files" }
        },
    );

    let mut perm_count = 0usize;
    let mut line = String::new();
    let prompt_res = loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        let msg = json::parse(line.trim()).unwrap();
        if msg["method"] == "session/request_permission" {
            perm_count += 1;
            let title = msg["params"]["toolCall"]["title"].as_str().unwrap_or("");
            let option_id = if title.contains("allowed.txt") {
                "allow_once"
            } else {
                "reject_once"
            };
            send_json(
                &mut stdin,
                &object! {
                    jsonrpc: "2.0",
                    id: msg["id"].clone(),
                    result: { outcome: { outcome: "selected", optionId: option_id } }
                },
            );
            continue;
        }
        if msg["id"].as_u64() == Some(3) {
            break msg;
        }
    };
    assert_eq!(perm_count, 2, "expected 2 bidirectional permission requests");
    assert_eq!(prompt_res["result"]["stopReason"], "end_turn");
    assert_eq!(fs::read_to_string(env.work_dir.join("allowed.txt")).unwrap(), "YES_ACP");
    assert!(!env.work_dir.join("denied.txt").exists());

    // Mid-turn `session/cancel`!
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 4,
            method: "session/prompt",
            params: { sessionId: sid.as_str(), prompt: "SLOW_CANCEL test" }
        },
    );
    // Wait for first streamed chunk, then immediately send `session/cancel`
    loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        let msg = json::parse(line.trim()).unwrap();
        if msg["method"] == "session/update"
            && msg["params"]["update"]["sessionUpdate"] == "agent_message_chunk"
        {
            send_json(
                &mut stdin,
                &object! { jsonrpc: "2.0", method: "session/cancel", params: { sessionId: sid.as_str() } },
            );
            break;
        }
    }
    let cancel_res = read_until_id(&mut reader, 4, &mut notes);
    assert_eq!(cancel_res["result"]["stopReason"], "cancelled", "{cancel_res}");

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn mcp_serve_end_to_end_tools_classify_prompt_resources_prompts_and_safety() {
    let env = TempEnv::new("mcp-serve-e2e");
    env.write_mock_models();
    fs::write(env.work_dir.join("readme.txt"), "MCP_FILE_DATA_99").unwrap();
    // Create a user prompt template to verify MCP prompts/list + prompts/get discovery
    let prompts_dir = env.agent_dir.join("prompts");
    fs::create_dir_all(&prompts_dir).unwrap();
    fs::write(
        prompts_dir.join("review.md"),
        "---\ndescription: Code review helper\n---\nReview target: $ARGUMENTS\n",
    )
    .unwrap();

    env.write_curl(
        r#"#!/usr/bin/env python3
import json, sys
cfg = sys.stdin.read()
data_line = next((l for l in cfg.splitlines() if l.startswith("data-binary = ")), None)
body = json.loads(json.loads(data_line[14:])) if data_line else {}
if "state" in body:
    txt = str(body["state"])
    prob = 0.96 if "URGENT" in txt else 0.08
    resp = {"answers": {"urgent": {"type": "noul", "noul": prob}}, "usage": {"input_tokens": 10, "output_tokens": 1}}
    print("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n" + json.dumps(resp))
else:
    user_count = sum(1 for m in body["messages"] if m["role"] == "user")
    msg = {"content": f"MCP_PROMPT_REPLY_TURN_{user_count}"}
    print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "stop"}], "usage": {"prompt_tokens": 10, "completion_tokens": 15}}) + "\n")
    print("data: [DONE]\n")
"#,
    );

    let mut child = env
        .typo_cmd()
        .args([
            "mcp",
            "serve",
            "--offline",
            "--model",
            "local/mock-a",
            "--permission-mode",
            "ask",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut notes = Vec::new();

    // 1. initialize + ping
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25" } },
    );
    let init = read_until_id(&mut reader, 1, &mut notes);
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(init["result"]["serverInfo"]["name"], "typo");

    send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 2, method: "ping" });
    assert!(read_until_id(&mut reader, 2, &mut notes)["error"].is_null());

    // 2. Direct `read` works in `ask` mode, while `bash rm -fr /` is hard-blocked AND `write` fails closed!
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "read", arguments: { path: "readme.txt" } } },
    );
    let read_res = read_until_id(&mut reader, 3, &mut notes);
    assert_eq!(read_res["result"]["isError"], false);
    assert!(read_res["result"]["content"][0]["text"].as_str().unwrap().contains("MCP_FILE_DATA_99"));

    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "bash", arguments: { command: "rm -fr /" } } },
    );
    let rm_res = read_until_id(&mut reader, 4, &mut notes);
    assert_eq!(rm_res["result"]["isError"], true);
    assert!(rm_res["result"]["content"][0]["text"].as_str().unwrap().to_lowercase().contains("hard safety floor"));

    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 5, method: "tools/call", params: { name: "write", arguments: { path: "denied.txt", content: "x" } } },
    );
    let write_res = read_until_id(&mut reader, 5, &mut notes);
    assert_eq!(write_res["result"]["isError"], true);
    assert!(!env.work_dir.join("denied.txt").exists());

    // 3. `typo_classify` System-1 batch tool over MCP
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 6,
            method: "tools/call",
            params: {
                name: "typo_classify",
                arguments: {
                    items: ["URGENT prod outage", "routine note"],
                    questions: { urgent: { "type": "boolean", instructions: "Urgent?" } },
                    concurrency: 2
                }
            }
        },
    );
    let cls_res = read_until_id(&mut reader, 6, &mut notes);
    assert_eq!(cls_res["result"]["isError"], false, "{cls_res}");
    assert_eq!(cls_res["result"]["structuredContent"]["succeeded"], 2);

    // 4. `typo_prompt` across 2 persistent turns with MCP progressToken
    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 7,
            method: "tools/call",
            params: {
                name: "typo_prompt",
                arguments: { prompt: "first question" },
                _meta: { progressToken: "tok-1" }
            }
        },
    );
    let p1 = read_until_id(&mut reader, 7, &mut notes);
    assert_eq!(p1["result"]["isError"], false, "{p1}");
    assert_eq!(p1["result"]["structuredContent"]["text"], "MCP_PROMPT_REPLY_TURN_1");
    let sid = p1["result"]["structuredContent"]["sessionId"].as_str().unwrap().to_owned();
    assert!(notes.iter().any(|n| n["method"] == "notifications/progress" && n["params"]["progressToken"] == "tok-1"));

    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 8,
            method: "tools/call",
            params: {
                name: "typo_prompt",
                arguments: { prompt: "follow-up question", session_id: sid.as_str() }
            }
        },
    );
    let p2 = read_until_id(&mut reader, 8, &mut notes);
    assert_eq!(p2["result"]["structuredContent"]["text"], "MCP_PROMPT_REPLY_TURN_2");

    // 5. `resources/read` for `typo://session/<id>`, `typo://models`, `typo://permissions`
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 9, method: "resources/read", params: { uri: format!("typo://session/{sid}") } },
    );
    let sess_res = read_until_id(&mut reader, 9, &mut notes);
    assert!(sess_res["result"]["contents"][0]["text"].as_str().unwrap().contains("MCP_PROMPT_REPLY_TURN_2"));

    // 6. `prompts/list` + `prompts/get` for discovered `review` template
    send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 10, method: "prompts/list" });
    let pr_list = read_until_id(&mut reader, 10, &mut notes);
    assert!(pr_list["result"]["prompts"].members().any(|p| p["name"] == "review"), "{pr_list}");

    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", id: 11, method: "prompts/get", params: { name: "review", arguments: { args: "src/lib.rs" } } },
    );
    let pr_get = read_until_id(&mut reader, 11, &mut notes);
    assert!(pr_get["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("Review target: src/lib.rs"));

    // 7. Protocol fuzzing: garbage JSON, non-object, unknown method, unknown resource
    writeln!(stdin, "{{corrupt-json").unwrap();
    writeln!(stdin, "[1,2,3]").unwrap();
    send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 12, method: "no/such/method" });
    send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 13, method: "resources/read", params: { uri: "typo://nope" } });
    stdin.flush().unwrap();
    let r12 = read_until_id(&mut reader, 12, &mut notes);
    assert_eq!(r12["error"]["code"], -32601);
    let r13 = read_until_id(&mut reader, 13, &mut notes);
    assert_eq!(r13["error"]["code"], -32602);

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn typo_acp_server_can_attach_typo_mcp_serve_as_inline_mcp_server() {
    // Interop test: `typo acp` receives `typo mcp serve --read-only` as an inline
    // `mcpServers` entry in `session/new`, proving Typo's ACP server and MCP server
    // interoperate seamlessly end-to-end!
    let env = TempEnv::new("acp-mcp-interop");
    env.write_mock_models();
    fs::write(env.work_dir.join("interop.txt"), "INTEROP_SECRET_777").unwrap();
    env.write_curl(
        r#"#!/usr/bin/env python3
import json, sys
cfg = sys.stdin.read()
data_line = next((l for l in cfg.splitlines() if l.startswith("data-binary = ")), None)
body = json.loads(json.loads(data_line[14:]))
tool_names = [t["function"]["name"] for t in body.get("tools", [])]
assert any("typo_models" in n for n in tool_names), f"inline MCP server tools missing: {tool_names}"
msg = {"content": "INTEROP_TOOLS_DISCOVERED"}
print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "stop"}]}) + "\n")
print("data: [DONE]\n")
"#,
    );

    let typo_exe = Path::new(env!("CARGO_BIN_EXE_typo")).to_string_lossy().into_owned();
    let mut child = env
        .typo_cmd()
        .args(["acp", "--offline", "--no-extensions", "--no-session", "--model", "local/mock-a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut notes = Vec::new();

    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 1,
            method: "session/new",
            params: {
                cwd: env.work_dir.to_string_lossy().as_ref(),
                mcpServers: [{
                    name: "local_typo",
                    command: typo_exe.as_str(),
                    args: ["mcp", "serve", "--read-only", "--offline"],
                    env: [
                        { name: "TYPO_AGENT_DIR", value: env.agent_dir.to_string_lossy().as_ref() },
                        { name: "TYPO_SESSION_DIR", value: env.session_dir.to_string_lossy().as_ref() }
                    ]
                }]
            }
        },
    );
    let new_res = read_until_id(&mut reader, 1, &mut notes);
    let sid = new_res["result"]["sessionId"].as_str().unwrap().to_owned();

    send_json(
        &mut stdin,
        &object! {
            jsonrpc: "2.0",
            id: 2,
            method: "session/prompt",
            params: { sessionId: sid.as_str(), prompt: "check inline mcp tools" }
        },
    );
    let prompt_res = read_until_id(&mut reader, 2, &mut notes);
    assert_eq!(prompt_res["result"]["stopReason"], "end_turn", "{prompt_res}");
    assert!(
        notes.iter().any(|n| {
            n["method"] == "session/update"
                && n["params"]["update"]["content"]["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("INTEROP_TOOLS_DISCOVERED"))
        }),
        "{notes:?}"
    );

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn real_world_acp_and_mcp_client_dialects_succeed() {
    // 1. Zed / JetBrains / Neovim ACP dialect check:
    //    - string protocolVersion: "1", ping, notifications/initialized
    //    - configOptions returned on session/new and updated on session/set_config_option
    //    - `resource_link` prompt block forwarded into prompt text
    let env = TempEnv::new("dialects");
    env.write_mock_models();
    env.write_curl(
        r#"#!/usr/bin/env python3
import json, pathlib, sys
cfg = sys.stdin.read()
data_line = next((l for l in cfg.splitlines() if l.startswith("data-binary = ")), None)
arg = json.loads(data_line.partition(" = ")[2])
body = json.loads(pathlib.Path(arg[1:]).read_bytes()) if arg.startswith("@") else json.loads(arg)
last_user = next(m["content"] for m in reversed(body["messages"]) if m["role"] == "user")
text = last_user if isinstance(last_user, str) else " ".join(p.get("text", "") for p in last_user)
assert "file:///src/main.rs" in text, f"missing resource_link in prompt: {text}"
print("data: " + json.dumps({"choices": [{"delta": {"content": "DIALECT_OK"}, "finish_reason": "stop"}]}) + "\n")
print("data: [DONE]\n")
"#,
    );

    let mut acp = env
        .typo_cmd()
        .args(["acp", "--offline", "--no-extensions", "--no-session", "--model", "local/mock-a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut acp_in = acp.stdin.take().unwrap();
    let mut acp_rd = BufReader::new(acp.stdout.take().unwrap());
    let mut notes = Vec::new();

    send_json(&mut acp_in, &object! { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "1" } });
    let init = read_until_id(&mut acp_rd, 1, &mut notes);
    assert_eq!(init["result"]["protocolVersion"], 1);

    send_json(&mut acp_in, &object! { jsonrpc: "2.0", method: "notifications/initialized" });
    send_json(&mut acp_in, &object! { jsonrpc: "2.0", id: 2, method: "ping" });
    let ping = read_until_id(&mut acp_rd, 2, &mut notes);
    assert!(ping["error"].is_null());

    send_json(&mut acp_in, &object! { jsonrpc: "2.0", id: 3, method: "session/new", params: { cwd: env.work_dir.to_string_lossy().as_ref() } });
    let snew = read_until_id(&mut acp_rd, 3, &mut notes);
    let sid = snew["result"]["sessionId"].as_str().unwrap().to_owned();
    assert!(
        snew["result"]["configOptions"].members().any(|c| c["id"] == "mode")
            && snew["result"]["configOptions"].members().any(|c| c["id"] == "thinking")
            && snew["result"]["configOptions"].members().any(|c| c["id"] == "model"),
        "expected mode/thinking/model configOptions: {snew}"
    );

    send_json(
        &mut acp_in,
        &object! { jsonrpc: "2.0", id: 4, method: "session/set_config_option", params: { sessionId: sid.as_str(), configId: "mode", value: "read-only" } },
    );
    let scfg = read_until_id(&mut acp_rd, 4, &mut notes);
    assert!(
        scfg["result"]["configOptions"]
            .members()
            .any(|c| c["id"] == "mode" && c["currentValue"] == "read-only"),
        "expected updated mode configOption: {scfg}"
    );
    assert_settings_updates(&mut acp_rd, "read-only");

    send_json(
        &mut acp_in,
        &object! {
            jsonrpc: "2.0",
            id: 5,
            method: "session/prompt",
            params: {
                sessionId: sid.as_str(),
                prompt: [
                    { "type": "text", text: "Inspect this file:" },
                    { "type": "resource_link", uri: "file:///src/main.rs", name: "main.rs", description: "entry point" }
                ]
            }
        },
    );
    let pr = read_until_id(&mut acp_rd, 5, &mut notes);
    assert_eq!(pr["result"]["stopReason"], "end_turn", "{pr}");
    drop(acp_in);
    assert!(acp.wait().unwrap().success());

    // 2. Claude Desktop / Cursor / MCP Inspector dialect check:
    //    - resources/templates/list, logging/setLevel, completion/complete, notifications/roots/list_changed
    let mut mcp = env
        .typo_cmd()
        .args(["mcp", "serve", "--read-only", "--offline", "--no-extensions"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut mcp_in = mcp.stdin.take().unwrap();
    let mut mcp_rd = BufReader::new(mcp.stdout.take().unwrap());
    let mut mcp_notes = Vec::new();

    send_json(&mut mcp_in, &object! { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "claude-desktop", version: "1.0" } } });
    let minit = read_until_id(&mut mcp_rd, 1, &mut mcp_notes);
    assert!(minit["result"]["capabilities"]["logging"].is_object());
    assert!(minit["result"]["capabilities"]["completions"].is_object());

    send_json(&mut mcp_in, &object! { jsonrpc: "2.0", method: "notifications/roots/list_changed" });
    send_json(&mut mcp_in, &object! { jsonrpc: "2.0", id: 2, method: "resources/templates/list" });
    let tmpl = read_until_id(&mut mcp_rd, 2, &mut mcp_notes);
    assert!(
        tmpl["result"]["resourceTemplates"]
            .members()
            .any(|t| t["uriTemplate"] == "typo://session/{session_id}"),
        "{tmpl}"
    );

    send_json(&mut mcp_in, &object! { jsonrpc: "2.0", id: 3, method: "logging/setLevel", params: { level: "warning" } });
    let log_ok = read_until_id(&mut mcp_rd, 3, &mut mcp_notes);
    assert!(log_ok["error"].is_null(), "{log_ok}");

    send_json(&mut mcp_in, &object! { jsonrpc: "2.0", id: 4, method: "logging/setLevel", params: { level: "bogus" } });
    let log_err = read_until_id(&mut mcp_rd, 4, &mut mcp_notes);
    assert_eq!(log_err["error"]["code"], -32602, "{log_err}");

    send_json(&mut mcp_in, &object! { jsonrpc: "2.0", id: 5, method: "completion/complete", params: { "ref": { "type": "ref/resource", uri: "typo://session/{session_id}" }, argument: { name: "session_id", value: "" } } });
    let comp = read_until_id(&mut mcp_rd, 5, &mut mcp_notes);
    assert!(comp["result"]["completion"]["values"].is_array(), "{comp}");

    drop(mcp_in);
    assert!(mcp.wait().unwrap().success());
}

#[test]
fn acp_server_keeps_reading_requests_while_a_turn_holds_the_agent() {
    let env = TempEnv::new("acp-busy-turn");
    env.write_mock_models();
    // A provider that never answers: the kernel completes the TCP handshake and
    // the turn's curl then waits forever, holding the session's agent.
    let provider = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let models = env.agent_dir.join("models.json");
    let text = fs::read_to_string(&models).unwrap().replace(
        "https://local.test",
        &format!("http://{}", provider.local_addr().unwrap()),
    );
    fs::write(&models, text).unwrap();

    let mut child = env
        .typo_cmd()
        .args(["acp", "--offline", "--no-extensions", "--no-session", "--model", "local/mock-a"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in stdout.lines().map_while(Result::ok) {
            let _ = tx.send(json::parse(&line).expect("valid jsonrpc line"));
        }
    });
    let mut reply = |id: u64| loop {
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(msg) if msg["id"].as_u64() == Some(id) => break msg,
            Ok(_) => {}
            Err(e) => {
                let _ = child.kill();
                panic!("no response to id={id}: {e}");
            }
        }
    };
    let cwd = env.work_dir.to_string_lossy().into_owned();
    let mut request = |id: u64, method: &str, params: Value| {
        send_json(
            &mut stdin,
            &object! { jsonrpc: "2.0", id: id, method: method, params: params },
        );
    };

    request(1, "session/new", object! { cwd: cwd.as_str() });
    let sid = reply(1)["result"]["sessionId"].as_str().unwrap().to_owned();
    let sid = sid.as_str();
    request(2, "session/prompt", object! { sessionId: sid, prompt: "hang" });
    let _turn = provider.accept().unwrap();

    request(3, "session/list", object! {});
    let listed = reply(3);
    assert!(
        listed["result"]["sessions"].members().any(|s| s["sessionId"] == sid),
        "{listed}"
    );
    request(4, "session/load", object! { sessionId: sid });
    assert_eq!(reply(4)["result"]["sessionId"], sid);
    for (id, method, params) in [
        (5, "session/set_mode", object! { sessionId: sid, modeId: "read-only" }),
        (6, "session/set_model", object! { sessionId: sid, modelId: "local/mock-b" }),
        (7, "session/set_config_option", object! { sessionId: sid, configId: "mode", value: "auto" }),
    ] {
        request(id, method, params);
        let refused = reply(id);
        assert_eq!(refused["error"]["code"], -32000, "{method}: {refused}");
    }
    request(8, "session/cancel", object! { sessionId: sid });
    assert_eq!(reply(2)["result"]["stopReason"], "cancelled");

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

/// Run `typo mcp serve`, send every request, close stdin and collect the replies.
fn mcp_exchange(env: &TempEnv, args: &[&str], requests: &[Value]) -> Vec<Value> {
    let mut child = env
        .typo_cmd()
        .args(["mcp", "serve", "--offline"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for request in requests {
        send_json(&mut stdin, request);
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).expect("valid jsonrpc line"))
        .collect()
}

#[test]
fn mcp_session_reads_never_write_to_the_named_file() {
    let env = TempEnv::new("mcp-read-only-session");
    let empty = env.work_dir.join("__init__.py");
    fs::write(&empty, "").unwrap();
    let path = empty.to_string_lossy().into_owned();
    let replies = mcp_exchange(
        &env,
        &["--read-only"],
        &[
            object! { jsonrpc: "2.0", id: 1, method: "tools/call", params: {
                name: "typo_sessions", arguments: { action: "read", session_id: path.as_str() }
            } },
            object! { jsonrpc: "2.0", id: 2, method: "resources/read", params: {
                uri: format!("typo://session/{path}")
            } },
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], true, "{replies:?}");
    assert!(replies[1]["error"].is_object(), "{replies:?}");
    assert_eq!(fs::metadata(&empty).unwrap().len(), 0);
}

#[test]
fn mcp_serve_cancels_a_running_tool_call_and_answers_ping_during_it() {
    let env = TempEnv::new("mcp-cancel");
    let mut child = env
        .typo_cmd()
        .args(["mcp", "serve", "--offline", "--permission-mode", "unrestricted"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut notes = Vec::new();
    let bash = |id: u64, command: &str| {
        object! { jsonrpc: "2.0", id: id, method: "tools/call", params: {
            name: "bash", arguments: { command: command }
        } }
    };
    let wait_for = |name: &str| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !env.work_dir.join(name).exists() {
            assert!(std::time::Instant::now() < deadline, "{name} never appeared");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };

    let started = std::time::Instant::now();
    send_json(&mut stdin, &bash(1, "touch started; sleep 30; touch marker"));
    wait_for("started");
    send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 2, method: "ping" });
    assert!(read_until_id(&mut reader, 2, &mut notes)["error"].is_null());
    send_json(
        &mut stdin,
        &object! { jsonrpc: "2.0", method: "notifications/cancelled", params: { requestId: 1 } },
    );
    send_json(&mut stdin, &bash(3, "echo after"));
    assert_eq!(read_until_id(&mut reader, 3, &mut notes)["result"]["isError"], false);
    assert!(
        !notes.iter().any(|n| n["id"] == 1),
        "a cancelled request gets no response: {notes:?}"
    );

    // Closing stdin stops the call that is still running.
    send_json(&mut stdin, &bash(4, "touch started-2; sleep 30; touch marker"));
    wait_for("started-2");
    drop(stdin);
    assert!(child.wait().unwrap().success());
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    assert!(!env.work_dir.join("marker").exists());
}

#[test]
fn mcp_typo_prompt_rejects_overrides_it_cannot_apply() {
    let env = TempEnv::new("mcp-bad-override");
    env.write_mock_models();
    // The configured provider refuses connections: a turn that runs anyway
    // reports a connection failure rather than the override.
    let models = env.agent_dir.join("models.json");
    let text = fs::read_to_string(&models)
        .unwrap()
        .replace("https://local.test", "http://127.0.0.1:9");
    fs::write(&models, text).unwrap();
    let call = |id: u64, key: &str, value: &str| {
        let mut arguments = object! { prompt: "hi" };
        arguments[key] = value.into();
        object! { jsonrpc: "2.0", id: id, method: "tools/call", params: {
            name: "typo_prompt", arguments: arguments
        } }
    };
    let mut child = env
        .typo_cmd()
        .args(["mcp", "serve", "--offline"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut notes = Vec::new();
    for (id, key, value) in [(1, "model", "nope/nope"), (2, "thinking", "enormous")] {
        send_json(&mut stdin, &call(id, key, value));
        let reply = read_until_id(&mut reader, id, &mut notes);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(text.contains(value), "{reply}");
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_non_utf8_line_does_not_end_the_acp_or_mcp_server() {
    let env = TempEnv::new("non-utf8");
    for args in [&["acp", "--offline", "--no-extensions"][..], &["mcp", "serve", "--offline"]] {
        let mut child = env
            .typo_cmd()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        stdin.write_all(b"{\"text\":\"\xff\"}\n").unwrap();
        send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 1, method: "ping" });
        let reply = read_until_id(&mut reader, 1, &mut Vec::new());
        assert!(reply["error"].is_null(), "{args:?}: {reply}");
        drop(stdin);
        assert!(child.wait().unwrap().success(), "{args:?}");
    }
}

#[test]
fn one_sigterm_ends_acp_or_mcp_serve_when_the_client_has_stopped_reading() {
    let env = TempEnv::new("unread");
    env.write_mock_models();
    for (args, method) in [
        (&["acp", "--offline", "--no-extensions"][..], "initialize"),
        (&["mcp", "serve", "--offline"], "tools/list"),
    ] {
        let mut child = env
            .typo_cmd()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        send_json(&mut stdin, &object! { jsonrpc: "2.0", id: 1, method: method });
        read_until_id(&mut reader, 1, &mut Vec::new());
        for id in 2..402 {
            send_json(&mut stdin, &object! { jsonrpc: "2.0", id: id, method: method });
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while rustix::io::ioctl_fionread(reader.get_ref()).unwrap() < 16_000 {
            assert!(std::time::Instant::now() < deadline, "{args:?}: the pipe never filled");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(Command::new("/bin/kill").args(["-TERM", &child.id().to_string()]).status().unwrap().success());
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                panic!("{args:?} ignored SIGTERM");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(143), "{args:?}");
    }
}

#[test]
fn mcp_serve_names_a_tool_that_does_not_exist() {
    let env = TempEnv::new("mcp-tools-typo");
    let output = env
        .typo_cmd()
        .args(["mcp", "serve", "--offline", "--tools", "read,Bash"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Warning: --tools names no tool: Bash\n"), "{stderr}");
}

/// `typo acp` driven over its pipes: send requests, keep every other frame.
struct Acp {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    reader: BufReader<std::process::ChildStdout>,
    notes: Vec<Value>,
    next: u64,
}

impl Acp {
    fn start(env: &TempEnv, initialize: Value) -> Self {
        let mut child = env
            .typo_cmd()
            .args(["acp", "--offline", "--model", "local/mock-a"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut acp = Self {
            stdin: child.stdin.take(),
            reader: BufReader::new(child.stdout.take().unwrap()),
            child,
            notes: Vec::new(),
            next: 0,
        };
        acp.call("initialize", initialize);
        acp
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        send_json(
            self.stdin.as_mut().unwrap(),
            &object! { jsonrpc: "2.0", id: self.next, method: method, params: params },
        );
        read_until_id(&mut self.reader, self.next, &mut self.notes)
    }

    /// Ends the server and returns the `session/update`s it sent.
    fn finish(mut self) -> Vec<Value> {
        drop(self.stdin.take());
        let mut line = String::new();
        while self.reader.read_line(&mut line).unwrap() > 0 {
            self.notes.push(json::parse(line.trim()).unwrap());
            line.clear();
        }
        self.child.wait().unwrap();
        self.notes
            .iter()
            .filter(|n| n["method"] == "session/update")
            .map(|n| n["params"]["update"].clone())
            .collect()
    }
}

#[test]
fn acp_session_load_replays_the_images_the_user_sent() {
    let env = TempEnv::new("acp-image-replay");
    env.write_mock_models();
    let file = env.work_dir.join("saved.jsonl");
    let header = object! { "type": "session", version: 3, id: "img-replay", timestamp: "2026-12-24T00:00:00.000Z", cwd: env.work_dir.to_string_lossy().as_ref() };
    let entry = object! { "type": "message", id: "a1", parentId: Value::Null, timestamp: "2026-12-24T00:00:01.000Z",
        message: { role: "user", content: [{ "type": "text", text: "look" }, { "type": "image", mimeType: "image/png", data: "iVBORw0KGgo=" }], timestamp: 1u64 } };
    fs::write(&file, format!("{}\n{}\n", header.dump(), entry.dump())).unwrap();

    let mut acp = Acp::start(&env, object! { protocolVersion: 1 });
    let loaded = acp.call(
        "session/load",
        object! { sessionId: file.to_string_lossy().as_ref(), cwd: env.work_dir.to_string_lossy().as_ref(), mcpServers: [] },
    );
    assert!(loaded["error"].is_null(), "{loaded}");
    let updates = acp.finish();
    assert!(
        updates.iter().any(|u| u["sessionUpdate"] == "user_message_chunk"
            && u["content"]["type"] == "image"
            && u["content"]["data"] == "iVBORw0KGgo="
            && u["content"]["mimeType"] == "image/png"),
        "{updates:?}"
    );
}

#[test]
fn acp_reports_the_inline_mcp_servers_it_refuses() {
    let env = TempEnv::new("acp-mcp-refused");
    env.write_mock_models();
    fs::write(
        env.agent_dir.join("mcp.json"),
        r#"{"mcpServers":{"from-file":{"url":"http://127.0.0.1:1/mcp"}}}"#,
    )
    .unwrap();
    let http = |name: &str| object! { "type": "http", name: name, url: "http://127.0.0.1:1/mcp", headers: [] };
    // A client that shows notices gets notices; any other gets a message.
    for notices in [true, false] {
        let capabilities = if notices {
            object! { session: { notices: {} } }
        } else {
            object! {}
        };
        let mut acp = Acp::start(&env, object! { protocolVersion: 1, clientCapabilities: capabilities });
        let new = acp.call(
            "session/new",
            object! { cwd: env.work_dir.to_string_lossy().as_ref(), mcpServers: [
                http("my-lab"), http("my_lab"), http("from_file"), { name: "empty" }
            ] },
        );
        assert!(new["error"].is_null(), "{new}");
        let updates = acp.finish();
        let said = updates.iter().map(Value::dump).collect::<String>();
        for expected in [
            r#"\"my_lab\" conflicts with \"my-lab\""#,
            r#"\"from_file\" conflicts with \"from-file\""#,
            r#"\"empty\""#,
        ] {
            assert!(said.contains(expected), "{expected}: {said}");
        }
        let kind = if notices { "notice" } else { "agent_message_chunk" };
        assert!(updates.iter().all(|u| u["sessionUpdate"] == kind), "{said}");
    }
}

#[test]
fn acp_slow_inline_mcp_server_does_not_stall_session_new() {
    let env = TempEnv::new("acp-mcp-slow");
    env.write_mock_models();
    let mut acp = Acp::start(&env, object! { protocolVersion: 1 });
    let started = std::time::Instant::now();
    let new = acp.call(
        "session/new",
        object! { cwd: env.work_dir.to_string_lossy().as_ref(), mcpServers: [
            { name: "slow", command: "/bin/sh", args: ["-c", "cat >/dev/null"], env: [] }
        ] },
    );
    assert!(new["error"].is_null(), "{new}");
    assert!(started.elapsed() < std::time::Duration::from_secs(4), "{:?}", started.elapsed());
    acp.finish();
}

#[test]
fn acp_reports_a_dead_inline_mcp_server() {
    let env = TempEnv::new("acp-mcp-dead");
    env.write_mock_models();
    let mut acp = Acp::start(
        &env,
        object! { protocolVersion: 1, clientCapabilities: { session: { notices: {} } } },
    );
    let new = acp.call(
        "session/new",
        object! { cwd: env.work_dir.to_string_lossy().as_ref(), mcpServers: [
            { name: "gone", command: "/nonexistent-mcp-server", args: [], env: [] }
        ] },
    );
    let sid = new["result"]["sessionId"].as_str().unwrap().to_owned();
    // The turn itself fails (nothing answers at the model's address); the report comes first.
    acp.call("session/prompt", object! { sessionId: sid.as_str(), prompt: "hi" });
    let updates = acp.finish();
    let reports = updates
        .iter()
        .filter(|u| u["sessionUpdate"] == "notice" && u.dump().contains("gone"))
        .count();
    assert_eq!(reports, 1, "{updates:?}");
}

#[test]
fn mcp_add_takes_a_bare_address_and_refuses_a_clashing_name() {
    let env = TempEnv::new("mcp-add");
    let run = |args: &[&str]| env.typo_cmd().args(args).output().unwrap();
    let file = || json::parse(&fs::read_to_string(env.agent_dir.join("mcp.json")).unwrap()).unwrap();

    let added = run(&["mcp", "add", "my-lab", "http://127.0.0.1:1/mcp", "--exposure", "direct"]);
    assert!(added.status.success(), "{added:?}");
    assert_eq!(file()["mcpServers"]["my-lab"]["url"], "http://127.0.0.1:1/mcp", "{}", file());
    assert_eq!(file()["mcpServers"]["my-lab"]["exposure"], "direct");

    for args in [&["mcp", "add", "my_lab", "--", "true"][..], &["mcp", "add", "-l", "my_lab", "--", "true"]] {
        let clash = run(args);
        assert!(!clash.status.success(), "{clash:?}");
        let said = String::from_utf8_lossy(&clash.stderr);
        assert!(said.contains("\"my-lab\""), "{said}");
    }
    assert!(!file()["mcpServers"].has_key("my_lab"));
    // The same name is still replaced.
    assert!(run(&["mcp", "add", "my-lab", "--", "true"]).status.success());
}

#[test]
fn mcp_list_strips_terminal_controls_from_what_a_server_prints() {
    let env = TempEnv::new("mcp-escapes");
    // A real process that writes to its stderr and leaves, as a broken server would.
    fs::write(
        env.agent_dir.join("mcp.json"),
        r#"{"mcpServers":{"lab":{"command":"sh","args":["-c","printf '\\033]0;OWNED\\007\\033[2Jboom' >&2; exit 1","\u001b[31margument"]}}}"#,
    )
    .unwrap();
    let out = env.typo_cmd().args(["mcp", "list"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("boom") && text.contains("argument"), "{text:?}");
    assert!(!text.contains(['\x1b', '\x07']), "{text:?}");
}

#[test]
fn mcp_serve_answers_every_request_in_a_batch() {
    let env = TempEnv::new("batch");
    let mut child = env.typo_cmd().args(["mcp", "serve", "--offline"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let lines = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        "\n",
        r#"[{"jsonrpc":"2.0","id":2,"method":"ping"},{"jsonrpc":"2.0","id":3,"method":"tools/list"}]"#,
        "\n",
    );
    child.stdin.take().unwrap().write_all(lines.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    let ids: Vec<_> = said.lines().filter_map(|line| json::parse(line).ok()?["id"].as_u64()).collect();
    assert!([1, 2, 3].iter().all(|id| ids.contains(id)), "{said}");
}

#[test]
fn mcp_remove_reads_a_file_with_a_byte_order_mark() {
    let env = TempEnv::new("bom");
    fs::write(env.agent_dir.join("mcp.json"), "\u{feff}{\"mcpServers\":{\"a\":{\"url\":\"http://127.0.0.1:1/x\"}}}").unwrap();
    let out = env.typo_cmd().args(["mcp", "remove", "a"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn mcp_list_says_a_codemode_server_needs_node() {
    let env = TempEnv::new("mcp-no-node");
    fs::write(
        env.agent_dir.join("mcp.json"),
        r#"{"mcpServers":{"lab":{"url":"http://127.0.0.1:1/mcp"}}}"#,
    )
    .unwrap();
    let list = |path: &str| {
        let out = env.typo_cmd().env("PATH", path).args(["mcp", "list"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // Only the folder of curl, which has no `node`.
    let without = list(&env.dir.to_string_lossy());
    assert!(without.contains("Node.js"), "{without}");
}

#[test]
fn a_request_without_a_method_gets_an_invalid_request_error() {
    let env = TempEnv::new("no-method");
    env.write_mock_models();
    let replies = mcp_exchange(
        &env,
        &[],
        &[
            object! {jsonrpc: "2.0", id: 5},
            object! {jsonrpc: "2.0", id: 6, method: 7},
            object! {jsonrpc: "2.0", id: 8, result: {}},
            object! {jsonrpc: "2.0", id: 9, method: "nope"},
        ],
    );
    let codes: Vec<_> = replies
        .iter()
        .map(|reply| (reply["id"].as_u64(), reply["error"]["code"].as_i64()))
        .collect();
    assert_eq!(
        codes,
        [(Some(5), Some(-32600)), (Some(6), Some(-32600)), (Some(9), Some(-32601))]
    );
}

#[test]
fn acp_and_mcp_serve_exit_when_stdout_is_closed() {
    let env = TempEnv::new("gone");
    env.write_mock_models();
    for args in [&["acp"][..], &["mcp", "serve", "--offline"][..]] {
        let mut child = env
            .typo_cmd()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let mut stdin = child.stdin.take().unwrap();
        send_json(&mut stdin, &object! {jsonrpc: "2.0", id: 1, method: "ping"});
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while child.try_wait().unwrap().is_none() {
            assert!(std::time::Instant::now() < deadline, "{args:?} kept running");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
