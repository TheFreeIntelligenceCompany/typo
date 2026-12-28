#![cfg(unix)]
#[path = "fixtures/chat_sse.rs"]
mod chat_sse;

use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

// Ordinary fixture waits include cold process startup and extension loading.
const FIXTURE_WAIT: Duration = Duration::from_secs(30);
const RESPONSIVE_WAIT: Duration = Duration::from_secs(5);

struct Client {
    child: Child,
    output: Receiver<Value>,
    dir: PathBuf,
}
impl Client {
    fn new(label: &str, script: &str) -> Self {
        Self::configured(label, script, |_| {})
    }
    fn configured(label: &str, script: &str, setup: impl FnOnce(&std::path::Path)) -> Self {
        Self::with_args(label, script, setup, &[])
    }
    fn with_args(
        label: &str,
        script: &str,
        setup: impl FnOnce(&std::path::Path),
        args: &[&str],
    ) -> Self {
        let offline_args: Vec<_> = std::iter::once("--offline")
            .chain(args.iter().copied())
            .collect();
        Self::launch(label, script, setup, &offline_args, true)
    }
    fn launch(
        label: &str,
        script: &str,
        setup: impl FnOnce(&std::path::Path),
        args: &[&str],
        authenticated: bool,
    ) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-rpc-{label}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("fixture-sessions")).unwrap();
        setup(&dir);
        let curl = dir.join("curl");
        let script = if script.starts_with("#!") {
            script.to_owned()
        } else {
            format!(
                "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$@\" > curl-args\ncat > request\n{script}\n"
            )
        };
        fs::write(&curl, script).unwrap();
        fs::set_permissions(&curl, fs::Permissions::from_mode(0o700)).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        command.env_clear();
        if authenticated {
            command.env("OPENROUTER_API_KEY", "dummy");
        }
        command.args(["--mode", "rpc"]);
        if !args.contains(&"--session") {
            command.args(["--no-session", "--session-id", "controlled"]);
        }
        let mut child = command
            .args(args)
            .env("HOME", &dir)
            .env("PI_CODING_AGENT_DIR", &dir)
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let line = line.unwrap();
                if tx.send(json::parse(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self { child, output, dir }
    }
    fn send(&mut self, v: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{}", v.dump()).unwrap()
    }
    #[track_caller]
    fn read_before(&self, deadline: Instant, expected: &str) -> Value {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match self.output.recv_timeout(remaining) {
            Ok(frame) => frame,
            Err(error) => panic!("{} waiting for {expected} in {}", error, self.dir.display()),
        }
    }
    #[track_caller]
    fn next(&self) -> Value {
        self.read_before(Instant::now() + FIXTURE_WAIT, "next RPC frame")
    }
    #[track_caller]
    fn until_before(&self, key: &str, value: &str, deadline: Instant) -> Value {
        let expected = format!("RPC frame with {key}={value}");
        loop {
            let e = self.read_before(deadline, &expected);
            if e[key] == value {
                return e;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {expected}"
            );
        }
    }
    #[track_caller]
    fn until(&self, key: &str, value: &str) -> Value {
        self.until_before(key, value, Instant::now() + FIXTURE_WAIT)
    }
    /// Read frames until `done` accepts everything collected so far. Callers keep
    /// unrelated frames instead of skipping them the way `until` does.
    #[track_caller]
    fn gather(&self, deadline: Instant, mut done: impl FnMut(&[Value]) -> bool) -> Vec<Value> {
        let mut frames = Vec::new();
        while !done(&frames) {
            frames.push(self.read_before(deadline, "queued RPC frames"));
        }
        frames
    }
    #[track_caller]
    fn cmd(&mut self, kind: &str) -> Value {
        self.send(object! {"type":kind,id:"query"});
        self.until("id", "query")
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
const ANSWER: &str = "printf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"answer\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":1}}'";

#[test]
fn a_compact_still_waiting_when_input_ends_is_answered() {
    let dir = std::env::temp_dir().join(format!("typo-rpc-compact-eof-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["--mode", "rpc", "--offline", "--no-session", "--no-extensions"])
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", &dir)
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let commands = b"{\"id\":\"a\",\"type\":\"compact\"}\n{\"id\":\"b\",\"type\":\"compact\"}\n";
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), commands).unwrap();
    let out = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    for id in ["\"id\":\"a\"", "\"id\":\"b\""] {
        assert!(said.lines().any(|line| line.contains("\"type\":\"response\"") && line.contains(id)), "{id}: {said}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The peer bus and the agent tools follow the session that is open, not the first one.
#[cfg(unix)]
#[test]
fn after_new_session_the_peer_bus_speaks_for_the_new_one() {
    use std::io::BufRead as _;
    use std::io::Write as _;
    let dir = std::path::PathBuf::from(format!("/tmp/typo-rpc-peer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["--mode", "rpc", "--offline", "--no-extensions", "--peer-bus"])
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", &dir)
        .env("XDG_RUNTIME_DIR", &dir)
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
    let mut ask = |command: &str| {
        writeln!(input, "{{\"id\":\"{command}\",\"type\":\"{command}\"}}").unwrap();
        loop {
            let line = lines.next().unwrap().unwrap();
            let reply = json::parse(&line).unwrap();
            if reply["type"] == "response" && reply["id"] == command {
                return reply;
            }
        }
    };
    ask("new_session");
    let peers = ask("list_peers");
    // The replaced session's bus would still be up, and would list this one as another.
    assert!(peers["data"]["peers"].is_empty(), "{}", peers.dump());
    drop(input);
    child.wait().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn custom_model_definition_resets_builtin_metadata_and_merges_request_routing() {
    let id = "moonshotai/kimi-k2.6";
    let mut c = Client::with_args(
        "catalog-compose",
        ANSWER,
        |dir| {
            let cfg = object! { providers: object! {openrouter:object!{
                compat:object!{openRouterRouting:object!{allow_fallbacks:false,sort:"price"}},
                models:vec![object!{id:id,compat:object!{openRouterRouting:object!{sort:"latency"}}}],
                modelOverrides:object!{[id]:object!{maxTokens:512,compat:object!{openRouterRouting:object!{order:vec!["fixture"]}}}}
            }}};
            fs::write(dir.join("models.json"), cfg.dump()).unwrap();
        },
        &["--provider", "openrouter", "--model", id],
    );
    let state = c.cmd("get_state");
    let model = &state["data"]["model"];
    assert_eq!(model["name"], id);
    assert_eq!(model["contextWindow"], 128000);
    assert_eq!(model["reasoning"], false);
    assert_eq!(model["cost"]["input"], 0);
    assert_eq!(model["maxTokens"], 512);
    c.send(object! {"type":"prompt",message:"hello"});
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    let line = request
        .lines()
        .find_map(|l| l.strip_prefix("data-binary = "))
        .unwrap();
    let body = json::parse(json::parse(line).unwrap().as_str().unwrap()).unwrap();
    assert_eq!(
        body["provider"],
        object! {allow_fallbacks:false,sort:"latency",order:vec!["fixture"]}
    );
}

#[test]
fn explicit_api_key_only_authenticates_the_selected_provider() {
    let mut c = Client::launch(
        "scoped-runtime-key",
        ANSWER,
        |dir| {
            let config = object! {providers:object! {
                first:object!{baseUrl:"http://first.invalid",models:vec![object!{id:"one"},object!{id:"two"}]},
                second:object!{apiKey:"second-key",baseUrl:"http://second.invalid",models:vec![object!{id:"three"}]}
            }};
            fs::write(dir.join("models.json"), config.dump()).unwrap();
        },
        &[
            "--offline",
            "--model",
            "first/one",
            "--api-key",
            "first-key",
        ],
        false,
    );
    let all = c.cmd("get_available_models");
    assert_eq!(all["data"]["models"].len(), 3);
    for (provider, model, key) in [
        ("second", "three", "second-key"),
        ("first", "two", "first-key"),
    ] {
        c.send(object! {"type":"set_model",id:"switch",provider:provider,modelId:model});
        assert_eq!(c.until("id", "switch")["success"], true);
        c.send(object! {"type":"prompt",message:"hello"});
        c.until("type", "agent_settled");
        let request = fs::read_to_string(c.dir.join("request")).unwrap();
        assert!(request.contains(&format!("Authorization: Bearer {key}")));
    }
    assert_eq!(fs::read(c.dir.join("auth.json")).unwrap(), b"{}");
}

#[test]
fn startup_and_custom_model_fallback_follow_configuration_order() {
    let setup = |dir: &std::path::Path| {
        let config = object! {providers:object! {
            zebra:object!{apiKey:"fixture",baseUrl:"http://localhost.invalid",models:vec![
                object!{id:"z-first",maxTokens:987}, object!{id:"a-second",maxTokens:321}
            ]},
            alpha:object!{apiKey:"fixture",baseUrl:"http://localhost.invalid",models:vec![object!{id:"other"}]}
        }};
        fs::write(dir.join("models.json"), config.dump()).unwrap();
    };
    let mut initial = Client::launch("ordered-default", ANSWER, setup, &["--offline"], false);
    let state = initial.cmd("get_state");
    assert_eq!(state["data"]["model"]["provider"], "zebra");
    assert_eq!(state["data"]["model"]["id"], "z-first");
    let mut custom = Client::launch(
        "ordered-custom",
        ANSWER,
        setup,
        &["--offline", "--provider", "zebra", "--model", "unlisted"],
        false,
    );
    let state = custom.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "unlisted");
    assert_eq!(state["data"]["model"]["maxTokens"], 987);
}

#[test]
fn cli_fallback_uses_the_full_copilot_catalog_while_available_models_follow_oauth() {
    let mut c =
        Client::with_args(
            "copilot-custom-model",
            ANSWER,
            |dir| {
                fs::write(dir.join("auth.json"), object! {
                "github-copilot": object! {
                    "type":"oauth", access:"fixture", availableModelIds:vec!["claude-haiku-4.5"]
                }
            }.dump()).unwrap();
            },
            &["--offline", "--model", "github-copilot/unlisted:high"],
        );
    let state = c.cmd("get_state");
    let model = &state["data"]["model"];
    assert_eq!(model["id"], "unlisted");
    assert_eq!(model["name"], "unlisted");
    assert_eq!(model["api"], "openai-responses");
    assert_eq!(model["contextWindow"], 1_000_000);
    let models = c.cmd("get_available_models");
    let mut visible = models["data"]["models"]
        .members()
        .filter(|m| m["provider"] == "github-copilot");
    assert_eq!(visible.next().unwrap()["id"], "claude-haiku-4.5");
    assert!(visible.next().is_none());
    assert_eq!(state["data"]["thinkingLevel"], "high");
}

#[test]
fn request_headers_follow_the_selected_model_and_stay_out_of_rpc_descriptions() {
    let mut c = Client::with_args(
        "model-headers",
        ANSWER,
        |dir| {
            fs::write(
                dir.join("models.json"),
                r#"{"providers":{"local":{
            "api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.invalid",
            "headers":{"x-choice":"provider","X-Common":"common"},
            "models":[{"id":"first","headers":{"X-Choice":"definition"}},{"id":"second"}],
            "modelOverrides":{"first":{"headers":{"X-Extra":"extra","X-CHOICE":"$UNSET_FIXTURE"}},
                              "second":{"headers":{"X-Choice":"override"}}}
        }}}"#,
            )
            .unwrap();
        },
        &["--provider", "local", "--model", "first"],
    );
    for (id, value) in [("first", "definition"), ("second", "override")] {
        c.send(object! {"type":"set_model",provider:"local",modelId:id,id:"switch"});
        assert_eq!(c.until("id", "switch")["success"], true);
        for command in ["get_state", "get_available_models"] {
            assert!(!c.cmd(command)["data"].dump().contains("X-Choice"));
        }
        c.send(object! {"type":"prompt",message:"hello"});
        c.until("type", "agent_settled");
        let request = fs::read_to_string(c.dir.join("request")).unwrap();
        let choices: Vec<_> = request
            .lines()
            .filter(|line| line.to_ascii_lowercase().contains("x-choice:"))
            .collect();
        assert_eq!(choices, [format!("header = \"X-Choice: {value}\"")]);
        assert!(request.contains("X-Common: common"));
        assert_eq!(request.contains("X-Extra: extra"), id == "first");
    }
}

#[test]
fn a_model_without_thinking_does_not_forget_the_level() {
    let mut c = Client::with_args(
        "kept-thinking",
        ANSWER,
        |dir| {
            fs::write(
                dir.join("models.json"),
                r#"{"providers":{"local":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.invalid",
                "models":[{"id":"deep","reasoning":true},{"id":"plain"},{"id":"other","reasoning":true}]}}}"#,
            )
            .unwrap();
        },
        &["--provider", "local", "--model", "deep"],
    );
    c.send(object! {"type":"set_thinking_level",level:"high",id:"level"});
    assert_eq!(c.until("id", "level")["success"], true);
    for (model, level) in [("plain", "off"), ("plain", "off"), ("other", "high")] {
        c.send(object! {"type":"set_model",provider:"local",modelId:model,id:"switch"});
        assert_eq!(c.until("id", "switch")["success"], true);
        assert_eq!(c.cmd("get_state")["data"]["thinkingLevel"], level, "{model}");
    }
}

#[test]
fn rpc_lifecycle_and_transcript_queries() {
    let mut c = Client::new("history", ANSWER);
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["sessionId"], "controlled");
    assert_eq!(state["data"]["isStreaming"], false);
    assert!(!state["data"].has_key("sessionFile"));
    c.send(object! {"type":"prompt",id:"first",message:"hello"});
    let ack = c.next();
    assert_eq!(ack["id"], "first");
    assert_eq!(ack["data"]["disposition"], "started");
    let end = c.until("type", "agent_end");
    assert_eq!(end["messages"].len(), 3);
    assert_eq!(c.cmd("get_messages")["data"]["messages"], end["messages"]);
    assert_eq!(c.cmd("get_last_assistant_text")["data"]["text"], "answer");
    let entries = c.cmd("get_entries");
    let entries = &entries["data"]["entries"];
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0]["type"], "model_change");
    assert_eq!(entries[1]["type"], "thinking_level_change");
    assert_eq!(entries[2]["message"]["role"], "system");
    assert!(entries[2]["message"]["sections"]["preamble"].is_string());
    let tools: Vec<_> = entries[2]["message"]["toolsAdded"]
        .members()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(tools, ["read", "bash", "edit", "write"]);
    assert_eq!(entries[3]["message"]["role"], "user");
    assert_eq!(entries[4]["message"]["role"], "assistant");
    c.send(object! {"type":"get_entries",id:"since",since:entries[0]["id"].clone()});
    assert_eq!(c.until("id", "since")["data"]["entries"][0], entries[1]);
    c.send(object! {"type":"get_entries",id:"last",since:entries[4]["id"].clone()});
    let after_last = c.until("id", "last");
    assert_eq!(after_last["data"]["leafId"], entries[4]["id"]);
    assert_eq!(after_last["data"]["entries"].len(), 0);
    c.send(object! {"type":"get_entries",since:Value::Null});
    // Skip any event frame that lands first; the reply to this id-less request is the error.
    let invalid = c.until("error", "Entry not found: null");
    assert_eq!(invalid["error"], "Entry not found: null");
    assert!(!invalid.has_key("id"));
    let tree = c.cmd("get_tree");
    assert_eq!(tree["data"]["tree"][0]["children"][0]["entry"], entries[1]);
    let stats = c.cmd("get_session_stats");
    assert_eq!(stats["data"]["tokens"]["total"], 3);
    let usage = &stats["data"]["contextUsage"];
    assert_eq!(usage["tokens"], 3);
    assert!(usage["contextWindow"].as_u64().unwrap() > 3);
    assert!(usage["percent"].as_f64().unwrap() > 0.);
    c.send(object! {"type":"set_session_name",name:" demo\r\n\nname ",id:"name"});
    assert_eq!(
        c.next(),
        object! {"type":"session_info_changed",name:"demo name"}
    );
    assert_eq!(c.until("id", "name")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["sessionName"], "demo name");
    assert_eq!(c.cmd("new_session")["success"], true);
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 0);
}
#[test]
fn last_assistant_text_uses_ecmascript_whitespace_rules() {
    let cases = [
        ("empty", "\u{feff}", None),
        (
            "wrapped",
            "\u{feff} useful text \u{feff}",
            Some("useful text"),
        ),
        ("nel", "\u{85}keep\u{85}", Some("\u{85}keep\u{85}")),
    ];
    let mut c = Client::configured("last-assistant-whitespace", ANSWER, |dir| {
        for (id, body, _) in cases {
            let header = object! {"type":"session",version:3,id:id,cwd:dir.to_str().unwrap()};
            let reply = object! {"type":"message",id:"reply",parentId:Value::Null,
            message:{role:"assistant",stopReason:"stop",content:[{type:"text",text:body}]}};
            fs::write(
                dir.join(format!("fixture-sessions/{id}.jsonl")),
                format!("{header}\n{reply}\n"),
            )
            .unwrap();
        }
    });
    for (id, _, expected) in cases {
        c.send(object! {"type":"switch_session",id:"switch",sessionPath:format!("fixture-sessions/{id}.jsonl")});
        assert_eq!(c.until("id", "switch")["success"], true);
        let response = c.cmd("get_last_assistant_text");
        assert_eq!(response["success"], true);
        assert_eq!(response["data"]["text"].as_str(), expected);
        assert_eq!(response["data"].has_key("text"), expected.is_some());
    }
}

#[test]
fn assistant_start_follows_provider_acceptance_or_final_error() {
    for (label, failure, reports_usage) in [
        ("assistant-start", false, false),
        ("assistant-usage", false, true),
        ("assistant-error", true, false),
    ] {
        let mut client = Client::with_args(
            label,
            r#"
touch receiving
while [ ! -f headers ]; do sleep 0.01; done
if [ -f reject ]; then
    printf 'HTTP/1.1 401 Unauthorized\r\n\r\n{"error":{"message":"fixture rejection"}}'
    exit 22
fi
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
while [ ! -f body ]; do sleep 0.01; done
printf 'data: {"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}\n\n'
if [ -f usage ]; then
    printf 'data: {"choices":[],"usage":{"prompt_tokens":13,"completion_tokens":5,"completion_tokens_details":{"reasoning_tokens":2},"total_tokens":99}}\n\n'
fi
printf 'data: [DONE]\n\n'
"#,
            |dir| {
                fs::write(dir.join("models.json"), r#"{"providers":{"fixture":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"one","reasoning":true}]}}}"#).unwrap();
            },
            &["--model", "fixture/one", "--thinking", "high"],
        );
        if failure {
            fs::write(client.dir.join("reject"), "").unwrap();
        }
        if reports_usage {
            fs::write(client.dir.join("usage"), "").unwrap();
        }
        client.send(object! {"type":"prompt",id:"prompt",message:"hello"});
        assert_eq!(
            client.until("id", "prompt")["data"]["disposition"],
            "started"
        );
        let deadline = Instant::now() + FIXTURE_WAIT;
        while !client.dir.join("receiving").exists() {
            assert!(
                Instant::now() < deadline,
                "provider never received the request"
            );
            thread::sleep(Duration::from_millis(10));
        }
        client.send(object! {"type":"get_state",id:"before-headers"});
        loop {
            let event = client.read_before(deadline, "state before provider headers");
            assert!(!(event["type"] == "message_start" && event["message"]["role"] == "assistant"));
            if event["id"] == "before-headers" {
                assert_eq!(event["data"]["isStreaming"], true);
                break;
            }
        }
        fs::write(client.dir.join("headers"), "").unwrap();
        let start = loop {
            let event = client.next();
            if event["type"] == "message_start" && event["message"]["role"] == "assistant" {
                break event["message"].clone();
            }
        };
        if failure {
            assert_eq!(start["stopReason"], "error");
            assert_eq!(start["thinkingLevel"], "high");
            assert!(
                start["errorMessage"]
                    .as_str()
                    .unwrap()
                    .contains("fixture rejection")
            );
        } else {
            assert_eq!(start["stopReason"], "pending");
            assert!(start["content"].is_empty());
            assert!(!start.has_key("thinkingLevel"));
            fs::write(client.dir.join("body"), "").unwrap();
            client.until("type", "message_update");
        }
        let end = client.until("type", "message_end");
        assert_eq!(end["message"]["role"], "assistant");
        assert_eq!(end["message"]["thinkingLevel"], "high");
        assert!(!start["usage"].has_key("reasoning"));
        if reports_usage {
            assert_eq!(end["message"]["usage"]["totalTokens"], 18);
            assert_eq!(end["message"]["usage"]["reasoning"], 2);
        } else {
            assert_eq!(end["message"]["usage"]["totalTokens"], 0);
            assert!(!end["message"]["usage"].has_key("reasoning"));
        }
        if failure {
            assert_eq!(end["message"], start);
        } else {
            assert_eq!(end["message"]["content"][0]["text"], "answer");
        }
        client.until("type", "agent_settled");
    }
}

#[test]
fn streaming_state_and_abort_are_responsive() {
    let mut c = Client::new(
        "abort",
        "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\\n\\n'; exec sleep 30",
    );
    c.send(object! {"type":"prompt",message:"wait"});
    c.until("type", "message_update");
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    c.send(object! {"type":"get_state",id:"state"});
    assert_eq!(
        c.until_before("id", "state", deadline)["data"]["isStreaming"],
        true
    );
    c.send(object! {"type":"prompt",id:"collision",message:"wrong time"});
    assert_eq!(
        c.until_before("id", "collision", deadline)["success"],
        false
    );
    c.send(object! {"type":"abort",id:"abort"});
    let end = c.until_before("type", "agent_end", deadline);
    assert_eq!(end["messages"][2]["stopReason"], "aborted");
    assert_eq!(end["messages"][2]["content"][0]["text"], "partial");
    assert_eq!(c.until_before("id", "abort", deadline)["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], false);
}

#[test]
fn pi_messages_discards_partial_content_when_the_stream_fails_before_a_terminal_event() {
    let mut c = Client::with_args(
        "pi-messages-abort",
        "printf 'HTTP/1.1 200 OK\\r\\nContent-Type: text/event-stream\\r\\n\\r\\ndata: {\"type\":\"start\"}\\n\\ndata: {\"type\":\"text_start\",\"contentIndex\":0}\\n\\ndata: {\"type\":\"text_delta\",\"contentIndex\":0,\"delta\":\"partial\"}\\n\\n'; exec sleep 30",
        |dir| {
            fs::write(
                dir.join("models.json"),
                r#"{"providers":{"local-pi":{"api":"pi-messages","baseUrl":"https://local.fixture.dev","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
            )
            .unwrap();
        },
        &["--model", "local-pi/m"],
    );
    c.send(object! {"type":"prompt",message:"wait"});
    c.until("type", "message_update");
    c.send(object! {"type":"abort",id:"abort"});
    let end = c.until("type", "agent_end");
    assert_eq!(end["messages"][2]["stopReason"], "aborted");
    assert!(
        end["messages"][2]["content"].is_empty(),
        "{}",
        end["messages"][2]
    );
    c.until("type", "agent_settled");
}

#[test]
fn pi_messages_keeps_partial_content_when_the_gateway_sends_a_terminal_error() {
    let mut c = Client::with_args(
        "pi-messages-terminal-error",
        "printf 'HTTP/1.1 200 OK\\r\\nContent-Type: text/event-stream\\r\\n\\r\\ndata: {\"type\":\"start\"}\\n\\ndata: {\"type\":\"text_start\",\"contentIndex\":0}\\n\\ndata: {\"type\":\"text_delta\",\"contentIndex\":0,\"delta\":\"partial\"}\\n\\ndata: {\"type\":\"error\",\"reason\":\"error\",\"usage\":{\"input\":2,\"output\":1,\"totalTokens\":3},\"errorMessage\":\"gateway down\"}\\n\\n'",
        |dir| {
            fs::write(
                dir.join("models.json"),
                r#"{"providers":{"local-pi":{"api":"pi-messages","baseUrl":"https://local.fixture.dev","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
            )
            .unwrap();
        },
        &["--model", "local-pi/m"],
    );
    c.send(object! {"type":"prompt",message:"hello"});
    let end = c.until("type", "agent_end");
    assert_eq!(end["messages"][2]["stopReason"], "error");
    assert_eq!(end["messages"][2]["content"][0]["text"], "partial");
    assert_eq!(end["messages"][2]["errorMessage"], "gateway down");
    c.until("type", "agent_settled");
}

#[test]
fn follows_queued_input_after_stream_finishes() {
    let mut c = Client::configured(
        "queue",
        &format!(
            "if [ ! -f gate ]; then printf 'data: {{\"choices\":[{{\"delta\":{{\"content\":\"one\"}}}}]}}\\n\\n'; while [ ! -f gate ]; do sleep 0.01; done; printf 'data: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\\n\\ndata: [DONE]\\n\\n'; else {ANSWER}; fi"
        ),
        |dir| {
            fs::create_dir_all(dir.join("prompts")).unwrap();
            fs::write(dir.join("prompts/outer.md"), "/inner $1").unwrap();
            fs::write(dir.join("prompts/inner.md"), "expanded twice").unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"first"});
    c.until("type", "message_update");
    c.send(object! {"type":"follow_up",id:"queued",message:"/outer second"});
    assert_eq!(
        c.until("type", "queue_update")["followUp"][0],
        "/inner second"
    );
    assert_eq!(c.until("id", "queued")["data"]["disposition"], "queued");
    assert_eq!(c.cmd("get_state")["data"]["pendingMessageCount"], 1);
    assert!(c.cmd("get_commands")["data"]["commands"].is_array());
    fs::write(c.dir.join("gate"), []).unwrap();
    let end = c.until("type", "agent_end");
    assert_eq!(end["messages"].len(), 5);
    assert_eq!(end["messages"][3]["content"][0]["text"], "/inner second");
}
#[test]
fn builtin_mcp_command_is_discoverable_and_reports_configured_status() {
    let mut client = Client::configured("mcp-status-command", ANSWER, |dir| {
        fs::write(
            dir.join("mcp.json"),
            r#"{"mcpServers":{"docs":{"command":"unused","enabled":false,"exposure":"direct"}}}"#,
        )
        .unwrap();
    });
    assert!(
        client.cmd("get_commands")["data"]["commands"]
            .members()
            .any(|command| {
                command["name"] == "mcp" && command["sourceInfo"]["path"] == "builtin:mcp"
            })
    );
    client.send(object! {"type":"prompt",id:"mcp-status",message:"/mcp"});
    let notification = client.until("type", "extension_ui_request");
    assert_eq!(notification["method"], "notify");
    assert_eq!(notification["notifyType"], "info");
    assert_eq!(notification["message"], "docs: disabled (direct)");
    assert_eq!(
        client.until("id", "mcp-status")["data"]["disposition"],
        "handled"
    );
    assert_eq!(client.cmd("get_state")["data"]["messageCount"], 0);
    for (message, level, expected) in [
        (
            "/mcp login missing",
            "error",
            "No MCP server named \"missing\".",
        ),
        (
            "/mcp reconnect",
            "info",
            "No enabled MCP server to reconnect.",
        ),
        (
            "/mcp logout docs",
            "error",
            "No enabled MCP server uses OAuth. Only HTTP servers without an Authorization header do.",
        ),
    ] {
        client.send(object! {"type":"prompt",id:"mcp-status",message:message});
        let notification = client.until("type", "extension_ui_request");
        assert_eq!(notification["notifyType"], level);
        assert_eq!(notification["message"], expected);
        assert_eq!(
            client.until("id", "mcp-status")["data"]["disposition"],
            "handled"
        );
    }
    assert_eq!(client.cmd("get_state")["data"]["messageCount"], 0);
}

#[test]
fn abort_cancels_all_inflight_stdio_mcp_tools() {
    let mut c = Client::configured(
        "mcp-batch-abort",
        r#"
cat calls
"#,
        |dir| {
            let peer = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/mcp_out_of_order.py"
            );
            fs::write(dir.join("mcp.json"), object! {mcpServers:{docs:{command:"python3",args:[peer],env:{MCP_BATCH_HOLD:"1"},exposure:"direct"}}}.dump()).unwrap();
            let calls = [("first", "one"), ("second", "two")].into_iter().map(|(id,label)|
            object! {id:id,function:{name:"mcp__docs__probe",arguments:object! {label:label}.dump()}}).collect();
            fs::write(dir.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"call tools"});
    assert_eq!(
        c.until("type", "tool_execution_start")["toolCallId"],
        "first"
    );
    assert_eq!(
        c.until("type", "tool_execution_start")["toolCallId"],
        "second"
    );
    c.send(object! {"type":"abort",id:"cancel"});
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    let mut ends = Vec::new();
    let mut acknowledged = false;
    while ends.len() < 2 || !acknowledged {
        let event = c.read_before(deadline, "MCP batch cancellation");
        if event["type"] == "tool_execution_end" {
            assert_eq!(event["isError"], true);
            ends.push(event["toolCallId"].as_str().unwrap().to_owned());
        }
        if event["id"] == "cancel" {
            assert_eq!(event["success"], true);
            acknowledged = true;
        }
    }
    ends.sort();
    assert_eq!(ends, ["first", "second"]);
}

#[test]
fn mcp_stdio_batch_routes_out_of_order_results_and_progress() {
    let mut c = Client::configured(
        "mcp-batch",
        r#"
if [ -e sent ]; then
  printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
  touch sent
  cat calls
fi
"#,
        |dir| {
            let peer = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/mcp_out_of_order.py"
            );
            fs::write(
                dir.join("mcp.json"),
                object! {mcpServers:{docs:{command:"python3",args:[peer],exposure:"direct"}}}
                    .dump(),
            )
            .unwrap();
            let calls = [
                ("first", object! {label:"one"}),
                ("invalid", object! {}),
                ("second", object! {label:"two"}),
            ]
            .into_iter()
            .map(|(id, args)| object! {id:id,function:{name:"mcp__docs__probe",arguments:args.dump()}})
            .collect();
            fs::write(dir.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"call tools"});
    let mut events = Vec::new();
    loop {
        let event = c.next();
        let done = event["type"] == "agent_settled";
        events.push(event);
        if done {
            break;
        }
    }
    let ends: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_end")
        .collect();
    assert_eq!(ends.len(), 3);
    assert_eq!(ends[0]["toolCallId"], "invalid");
    assert_eq!(ends[0]["isError"], true);
    assert_eq!(ends[1]["toolCallId"], "second");
    assert_eq!(ends[1]["result"]["content"][0]["text"], "two");
    assert_eq!(ends[2]["toolCallId"], "first");
    assert_eq!(ends[2]["result"]["content"][0]["text"], "one");
    for (id, text) in [("first", "one"), ("second", "two")] {
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "tool_execution_update"
                    && event["toolCallId"] == id
                    && event["partialResult"]["content"][0]["text"] == text)
        );
    }
    let results: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "toolResult")
        .map(|event| event["message"]["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(results, ["first", "invalid", "second"]);
}

#[test]
fn custom_mcp_command_replaces_builtin_before_servers_connect() {
    let mut c = Client::configured("replace-builtin-mcp", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/custom-mcp.ts"),
            r#"export default pi => pi.registerCommand("mcp", {
 description: "Custom MCP command",
 handler: async (_, ctx) => ctx.ui.notify("custom MCP", "info"),
});"#,
        )
        .unwrap();
        fs::write(
            dir.join("mcp.json"),
            object! {mcpServers:{docs:{exposure:"direct",command:"sh",
            args:["-c", "touch connected; exec python3 \"$1\"", "fixture",
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py")],
            env:{MCP_FIXTURE_NAME:"echo"}}}}
            .dump(),
        )
        .unwrap();
    });
    let response = c.cmd("get_commands");
    let mcp: Vec<_> = response["data"]["commands"]
        .members()
        .filter(|command| command["name"] == "mcp")
        .collect();
    assert_eq!(mcp.len(), 1);
    assert_eq!(mcp[0]["description"], "Custom MCP command");
    assert!(!c.dir.join("connected").exists());

    c.send(object! {"type":"prompt",id:"custom",message:"/mcp"});
    assert_eq!(c.until("method", "notify")["message"], "custom MCP");
    assert_eq!(c.until("id", "custom")["data"]["disposition"], "handled");
    assert!(!c.dir.join("connected").exists());
}

#[test]
fn builtin_and_custom_llama_commands_have_distinct_rpc_aliases() {
    let mut client = Client::configured("namespace-builtin-llama", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/custom-llama.ts"),
            r#"export default pi => pi.registerCommand("llama", {
 description: "Custom llama command",
 handler: async (_, ctx) => ctx.ui.notify("custom llama", "info"),
});"#,
        )
        .unwrap();
    });
    let commands = client.cmd("get_commands");
    let llama: Vec<_> = commands["data"]["commands"]
        .members()
        .filter(|command| {
            command["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("llama"))
        })
        .collect();
    assert_eq!(llama.len(), 2);
    assert_eq!(llama[0]["name"], "llama:1");
    assert_eq!(llama[0]["description"], "Custom llama command");
    assert_eq!(llama[1]["name"], "llama:2");
    assert_eq!(llama[1]["sourceInfo"]["path"], "builtin:llama.cpp");

    for (message, notice) in [
        ("/llama:1", "custom llama"),
        ("/llama:2", "/llama is available in interactive mode"),
    ] {
        client.send(object! {"type":"prompt",id:"llama",message:message});
        assert_eq!(client.until("method", "notify")["message"], notice);
        assert_eq!(
            client.until("id", "llama")["data"]["disposition"],
            "handled"
        );
    }
}

#[test]
fn builtin_mcp_reconnect_restarts_the_live_stdio_peer() {
    let mut client = Client::configured("mcp-manual-reconnect", ANSWER, |dir| {
        let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
        let start = "import sys; open('peer-starts', 'a').write('started\\n'); exec(compile(open(sys.argv[1]).read(), sys.argv[1], 'exec'))";
        fs::write(
            dir.join("mcp.json"),
            object! {mcpServers:{docs:{command:"python3",args:["-c",start,peer],
            env:{MCP_FIXTURE_NAME:"echo"},exposure:"direct"}}}
            .dump(),
        )
        .unwrap();
    });
    // A prompt waits for directly exposed tools before calling the model. Reconnect
    // an established peer so this test measures replacement during a live session.
    client.send(object! {"type":"prompt",message:"inspect the catalog"});
    client.until("type", "agent_settled");
    let starts = client.dir.join("peer-starts");
    assert_eq!(fs::read_to_string(&starts).unwrap(), "started\n");
    let messages = client.cmd("get_state")["data"]["messageCount"].clone();
    client.send(object! {"type":"prompt",id:"reconnect",message:"/mcp reconnect docs"});
    let notification = client.until("type", "extension_ui_request");
    assert_eq!(notification["notifyType"], "info", "{notification}");
    assert!(
        notification["message"]
            .as_str()
            .unwrap()
            .starts_with("Reconnected to MCP server \"docs\"")
    );
    assert_eq!(
        client.until("id", "reconnect")["data"]["disposition"],
        "handled"
    );
    assert_eq!(
        fs::read_to_string(&starts).unwrap(),
        "started\nstarted\n"
    );
    assert_eq!(client.cmd("get_state")["data"]["messageCount"], messages);
}

#[test]
fn parse_errors_leave_connection_open() {
    let mut c = Client::new("parse", ANSWER);
    writeln!(c.child.stdin.as_mut().unwrap(), "bad").unwrap();
    let e = c.next();
    assert_eq!(e["command"], "parse");
    assert_eq!(e["success"], false);
    let input = c.child.stdin.as_mut().unwrap();
    input.write_all(b"\xff\n").unwrap();
    input
        .write_all(b"{\"type\":\"set_session_name\",\"name\":\"left\xff")
        .unwrap();
    input
        .write_all("\u{2028}middle\u{2029}right\"}\r\n".as_bytes())
        .unwrap();
    assert_eq!(c.next()["command"], "parse");
    assert_eq!(c.until("command", "set_session_name")["success"], true);
    assert_eq!(
        c.cmd("get_state")["data"]["sessionName"],
        "left�\u{2028}middle\u{2029}right"
    );
    assert_eq!(c.cmd("unknown")["error"], "Unknown command: unknown");
    for invalid in [0x0b, 0x0c] {
        for offset in [0, 1, 2] {
            let record = [
                b"{".as_slice(),
                br#""type":"set_session_name","name":"wrong"}"#,
                b"\n",
            ];
            let input = c.child.stdin.as_mut().unwrap();
            for (i, bytes) in record.into_iter().enumerate() {
                if i == offset {
                    input.write_all(&[invalid]).unwrap();
                }
                input.write_all(bytes).unwrap();
            }
            assert_eq!(c.next()["command"], "parse");
        }
    }
    assert_ne!(c.cmd("get_state")["data"]["sessionName"], "wrong");
    assert_eq!(c.cmd("get_state")["success"], true);
}

// B17: upstream rpc.test.ts / rpc-jsonl.test.ts / 5868 / prompt-semantics
// project onto these wire invariants. Pi 1.0.0 crashes on a bare `null`
// line (Bun TypeError in its catch block); Rust deliberately survives it
// with the same Unknown-command response it gives other non-objects.
#[test]
fn rpc_protocol_malformed_frames_preserve_ids_and_stay_open() {
    let mut c = Client::new("protocol-malformed", ANSWER);
    let unknown = object! {"type":"response","success":false,"error":"Unknown command: undefined"};
    for raw in ["[1,2]\n", "42\n", "\"hi\"\n", "true\n", "null\n"] {
        c.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(raw.as_bytes())
            .unwrap();
        assert_eq!(c.next(), unknown, "raw frame {raw:?}");
    }
    // Connection survives the `null` frame that exits Pi 1.0.0.
    assert_eq!(c.cmd("get_state")["success"], true);
    c.send(object! {"id":"x1"});
    let missing_type = c.next();
    assert_eq!(missing_type["id"], "x1");
    assert!(!missing_type.has_key("command"));
    assert_eq!(missing_type["error"], "Unknown command: undefined");
    c.send(object! {"type":42,"id":"t42"});
    let numeric_type = c.until("id", "t42");
    assert_eq!(numeric_type["command"], 42);
    assert_eq!(numeric_type["error"], "Unknown command: 42");
    c.send(object! {"type":"foobar","id":Value::Null});
    let null_id = c.next();
    assert!(null_id.has_key("id"));
    assert_eq!(null_id["id"], Value::Null);
    assert_eq!(null_id["error"], "Unknown command: foobar");
    // Duplicate request IDs each get their own response.
    c.send(object! {"type":"get_state","id":"dup"});
    c.send(object! {"type":"get_state","id":"dup"});
    assert_eq!(c.until("id", "dup")["success"], true);
    assert_eq!(c.until("id", "dup")["success"], true);
    // A ghost extension_ui_response produces no frame at all.
    c.send(object! {"type":"extension_ui_response","id":"ghost","value":"hi"});
    c.send(object! {"type":"get_state","id":"after-ghost"});
    assert_eq!(c.next()["id"], "after-ghost");
    // Missing-field diagnostics render like Pi's JS template literals.
    c.send(object! {"type":"set_model","id":"sm-missing"});
    assert_eq!(
        c.until("id", "sm-missing")["error"],
        "Model not found: undefined/undefined"
    );
    c.send(object! {"type":"set_model","id":"sm-part","provider":"local"});
    assert_eq!(
        c.until("id", "sm-part")["error"],
        "Model not found: local/undefined"
    );
    c.send(object! {"type":"get_entries","id":"ge-num","since":42});
    assert_eq!(c.until("id", "ge-num")["error"], "Entry not found: 42");
    c.send(object! {"type":"get_entries","id":"ge-obj","since":object!{"a":1}});
    assert_eq!(
        c.until("id", "ge-obj")["error"],
        "Entry not found: [object Object]"
    );
    // Missing or invalid thinking levels clamp instead of erroring.
    c.send(object! {"type":"set_thinking_level","id":"think-missing"});
    assert_eq!(c.until("id", "think-missing")["success"], true);
    c.send(object! {"type":"set_thinking_level","id":"think-bogus","level":"bogus"});
    assert_eq!(c.until("id", "think-bogus")["success"], true);
}

#[test]
fn rpc_protocol_every_command_responds_once_with_matching_id() {
    let mut c = Client::new("protocol-every-command", ANSWER);
    // Synchronous idle commands: exactly one response, echoed id, own name.
    for (id, cmd, success) in [
        ("get_state", object! {"type":"get_state"}, true),
        (
            "get_available_models",
            object! {"type":"get_available_models"},
            true,
        ),
        (
            "get_available_thinking_levels",
            object! {"type":"get_available_thinking_levels"},
            true,
        ),
        (
            "cycle_thinking_level",
            object! {"type":"cycle_thinking_level"},
            true,
        ),
        ("get_commands", object! {"type":"get_commands"}, true),
        (
            "get_session_stats",
            object! {"type":"get_session_stats"},
            true,
        ),
        (
            "get_last_assistant_text",
            object! {"type":"get_last_assistant_text"},
            true,
        ),
        ("get_messages", object! {"type":"get_messages"}, true),
        ("get_entries", object! {"type":"get_entries"}, true),
        ("get_tree", object! {"type":"get_tree"}, true),
        (
            "get_fork_messages",
            object! {"type":"get_fork_messages"},
            true,
        ),
        (
            "set_session_name",
            object! {"type":"set_session_name","name":"  "},
            false,
        ),
        (
            "set_model_unknown",
            object! {"type":"set_model","provider":"local","modelId":"absent"},
            false,
        ),
        (
            "get_entries_unknown",
            object! {"type":"get_entries","since":"missing-entry"},
            false,
        ),
        (
            "fork_invalid",
            object! {"type":"fork","entryId":"missing-entry"},
            false,
        ),
        ("export_html", object! {"type":"export_html"}, false),
        ("switch_missing", object! {"type":"switch_session"}, false),
        ("abort", object! {"type":"abort"}, true),
        ("abort_retry", object! {"type":"abort_retry"}, true),
        ("abort_bash", object! {"type":"abort_bash"}, true),
        (
            "set_auto_compaction",
            object! {"type":"set_auto_compaction","enabled":true},
            true,
        ),
        (
            "set_auto_retry",
            object! {"type":"set_auto_retry","enabled":true},
            true,
        ),
        (
            "set_steering_mode",
            object! {"type":"set_steering_mode","mode":"all"},
            true,
        ),
        (
            "set_follow_up_mode",
            object! {"type":"set_follow_up_mode","mode":"all"},
            true,
        ),
    ] {
        let mut request = cmd;
        request["id"] = id.into();
        let command = request["type"].as_str().unwrap().to_owned();
        c.send(request);
        let response = c.until("id", id);
        assert_eq!(response["command"].as_str(), Some(command.as_str()), "{id}");
        assert_eq!(response["success"], success, "{id}: {response}");
    }
    // Manual compaction on an empty session: start/end events, then one
    // failure response (upstream rpc-mode emits both boundary events).
    c.send(object! {"type":"compact","id":"compact-empty"});
    let mut kinds = Vec::new();
    let compact = loop {
        let frame = c.next();
        kinds.push(frame["type"].as_str().unwrap_or("").to_owned());
        if frame["id"] == "compact-empty" {
            break frame;
        }
    };
    assert_eq!(compact["success"], false);
    assert!(kinds.iter().any(|k| k == "compaction_start"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k == "compaction_end"), "{kinds:?}");
    // Queue commands publish queue_update immediately before their response.
    c.send(object! {"type":"steer","id":"q-steer","message":"steer text"});
    let frames = collect_until_id(&mut c, "q-steer");
    assert_eq!(frames[0]["type"], "queue_update");
    assert_eq!(frames[0]["steering"][0], "steer text");
    assert_eq!(frames.last().unwrap()["data"]["disposition"], "queued");
    c.send(object! {"type":"follow_up","id":"q-follow","message":"follow text"});
    let frames = collect_until_id(&mut c, "q-follow");
    assert_eq!(frames[0]["type"], "queue_update");
    assert_eq!(frames[0]["followUp"][0], "follow text");
    c.send(object! {"type":"clear_queue","id":"q-clear"});
    let frames = collect_until_id(&mut c, "q-clear");
    assert_eq!(frames[0]["type"], "queue_update");
    assert_eq!(frames[0]["steering"].len(), 0);
    assert_eq!(
        frames.last().unwrap()["data"],
        object! {steering:json::array!["steer text"],followUp:json::array!["follow text"]}
    );
    assert_eq!(
        c.cmd("clear_queue")["data"],
        object! {steering:json::array![],followUp:json::array![]}
    );
    // Bash updates precede its single response, which carries its id.
    c.send(object! {"type":"bash","id":"bash-once","command":"echo hello"});
    let frames = collect_until_id(&mut c, "bash-once");
    assert_eq!(frames[0]["type"], "bash_execution_update");
    assert_eq!(frames[0]["id"], "bash-once");
    let bash_responses: Vec<_> = frames.iter().filter(|f| f["type"] == "response").collect();
    assert_eq!(bash_responses.len(), 1);
    assert_eq!(bash_responses[0]["data"]["exitCode"], 0);
    // Prompt: one started ack before agent_start; one settled boundary.
    c.send(object! {"type":"prompt","id":"p-once","message":"hello"});
    let mut frames = Vec::new();
    loop {
        let frame = c.next();
        let settled = frame["type"] == "agent_settled";
        frames.push(frame);
        if settled {
            break;
        }
    }
    let acks: Vec<_> = frames.iter().filter(|f| f["id"] == "p-once").collect();
    assert_eq!(acks.len(), 1);
    assert_eq!(acks[0]["data"]["disposition"], "started");
    let order: Vec<_> = frames
        .iter()
        .map(|f| f["type"].as_str().unwrap_or(""))
        .collect();
    let at = |name: &str| order.iter().position(|k| *k == name).unwrap();
    assert!(order.iter().position(|k| *k == "response").unwrap() < at("agent_start"));
    assert!(at("agent_start") < at("turn_start"));
    assert!(at("turn_start") < at("turn_end"));
    assert!(at("turn_end") < at("agent_end"));
    assert!(at("agent_end") < at("agent_settled"));
    assert_eq!(order.iter().filter(|k| **k == "agent_settled").count(), 1);
    assert_eq!(c.cmd("get_last_assistant_text")["data"]["text"], "answer");
    // Session replacement commands each answer once.
    assert_eq!(c.cmd("clone")["success"], true);
    assert_eq!(c.cmd("new_session")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["messageCount"], 0);
}

fn collect_until_id(c: &mut Client, id: &str) -> Vec<Value> {
    let mut frames = Vec::new();
    loop {
        let frame = c.next();
        let done = frame["id"] == id && frame["type"] == "response";
        frames.push(frame);
        if done {
            return frames;
        }
    }
}

#[test]
fn rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line() {
    let dir = std::env::temp_dir().join(format!("typo-rpc-eof-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let script = format!("#!/bin/sh\nset -eu\ncat > request\n{ANSWER}\n");
    fs::write(dir.join("curl"), script).unwrap();
    fs::set_permissions(dir.join("curl"), fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args([
            "--offline",
            "--mode",
            "rpc",
            "--no-session",
            "--session-id",
            "controlled",
        ])
        .env_clear()
        .env("OPENROUTER_API_KEY", "dummy")
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", &dir)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, output) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    // CRLF framing is accepted. U+2028/U+2029 are JSON string characters, not
    // record separators, and must survive both input framing and JSONL output
    // without being escaped or split onto another line.
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all("{\"type\":\"get_state\",\"id\":\"left\u{2028}middle\u{2029}right\"}\r\n".as_bytes())
        .unwrap();
    let first_line = output
        .recv_timeout(FIXTURE_WAIT)
        .expect("CRLF get_state response");
    assert!(first_line.contains('\u{2028}'), "{first_line:?}");
    assert!(first_line.contains('\u{2029}'), "{first_line:?}");
    assert!(!first_line.contains("\\u2028"), "{first_line:?}");
    assert!(!first_line.contains("\\u2029"), "{first_line:?}");
    let first: Value = json::parse(&first_line).unwrap();
    assert_eq!(first["id"], "left\u{2028}middle\u{2029}right");
    assert_eq!(first["command"], "get_state");
    assert_eq!(first["success"], true);
    // A final line without LF is still processed before EOF.
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"{\"type\":\"get_state\",\"id\":\"eof-final\"}")
        .unwrap();
    drop(child.stdin.take());
    let second: Value = json::parse(
        &output
            .recv_timeout(FIXTURE_WAIT)
            .expect("final-line get_state response"),
    )
    .unwrap();
    assert_eq!(second["id"], "eof-final");
    assert_eq!(second["data"]["sessionId"], "controlled");
    let deadline = Instant::now() + FIXTURE_WAIT;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "RPC did not exit after EOF");
        thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "RPC EOF exit status: {status}");
    let mut stderr = Vec::new();
    std::io::Read::read_to_end(&mut child.stderr.take().unwrap(), &mut stderr).unwrap();
    assert!(
        stderr.is_empty(),
        "stderr: {}",
        String::from_utf8_lossy(&stderr)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clone_and_fork_select_distinct_positions_in_ephemeral_history() {
    let mut c = Client::configured("branches", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/fork.ts"),
            r#"
import {appendFileSync,existsSync} from "node:fs";
export default pi=>{
 pi.on("session_before_fork",event=>{
   appendFileSync("fork-events",JSON.stringify(event)+"\n");
   if(existsSync("cancel"))return {cancel:true};
 });
 pi.on("session_before_fork",event=>appendFileSync("allowed",event.position+"\n"));
};"#,
        )
        .unwrap();
    });
    for text in ["one", "two"] {
        c.send(object! {"type":"prompt",message:text});
        c.until("type", "agent_settled");
    }
    let list = c.cmd("get_fork_messages");
    let users = &list["data"]["messages"];
    assert_eq!(users.len(), 2);
    let leaf = c.cmd("get_tree")["data"]["leafId"].clone();
    fs::write(c.dir.join("cancel"), []).unwrap();
    c.send(object! {"type":"fork",entryId:"missing-entry",id:"cancel"});
    assert_eq!(c.until("id", "cancel")["data"], object! {cancelled:true});
    assert_eq!(c.cmd("clone")["data"], object! {cancelled:true});
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], "controlled");
    fs::remove_file(c.dir.join("cancel")).unwrap();
    assert_eq!(c.cmd("clone")["data"]["cancelled"], false);
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 5);
    c.send(object! {"type":"fork",entryId:users[1]["entryId"].clone(),id:"branch"});
    let response = c.until("id", "branch");
    assert_eq!(response["data"]["text"], "two");
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 3);
    c.send(object! {"type":"fork",entryId:users[0]["entryId"].clone(),id:"first"});
    assert_eq!(c.until("id", "first")["data"]["text"], "one");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["role"],
        "system"
    );
    let events: Vec<_> = fs::read_to_string(c.dir.join("fork-events"))
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let expected = [
        ("before", Value::from("missing-entry")),
        ("at", leaf.clone()),
        ("at", leaf),
        ("before", users[1]["entryId"].clone()),
        ("before", users[0]["entryId"].clone()),
    ];
    assert_eq!(events.len(), expected.len());
    for (event, (position, id)) in events.iter().zip(expected) {
        assert_eq!(
            *event,
            object! {"type":"session_before_fork",entryId:id,position:position}
        );
    }
    assert_eq!(
        fs::read_to_string(c.dir.join("allowed")).unwrap(),
        "at\nbefore\nbefore\n"
    );
}

#[test]
fn rpc_replays_numeric_session_parents() {
    let mut c = Client::configured("numeric-session-ids", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        let parent = object! {"type":"message",id:42,parentId:Value::Null,
        message:{role:"user",content:"numeric parent"}};
        let label = object! {"type":"label",id:"label",parentId:42,targetId:42,label:"numeric label",timestamp:"2026-01-01T00:00:00.000Z"};
        let child = object! {"type":"message",id:"child",parentId:"label",
        message:{role:"user",content:"child"}};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n{parent}\n{label}\n{child}\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    let messages = c.cmd("get_messages");
    assert_eq!(messages["data"]["messages"][0]["content"], "numeric parent");
    assert_eq!(messages["data"]["messages"][1]["content"], "child");
    c.send(object! {"type":"fork",entryId:"child",id:"fork-child"});
    let fork = c.until("id", "fork-child");
    assert_eq!(fork["success"], true);
    assert_eq!(fork["data"]["text"], "child");
    let messages = c.cmd("get_messages");
    assert_eq!(messages["data"]["messages"][0]["content"], "numeric parent");
    let entries = c.cmd("get_entries");
    assert!(
        entries["data"]["entries"]
            .members()
            .any(|entry| entry["type"] == "label"
                && entry["targetId"] == 42
                && entry["label"] == "numeric label")
    );
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"reopen"},
    );
    assert_eq!(c.until("id", "reopen")["success"], true);
    c.send(object! {"type":"fork",entryId:42,id:"fork-numeric"});
    let fork = c.until("id", "fork-numeric");
    assert_eq!(fork["success"], true);
    assert_eq!(fork["data"]["text"], "numeric parent");
}

#[test]
fn extension_tree_navigation_updates_rpc_leaf() {
    let mut c = Client::configured("tree-nav-leaf", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/nav.ts"),
            r#"
export default pi => {
    pi.registerCommand("nav", {
        handler: async (args, ctx) => {
            const request = JSON.parse(args);
            const result = await ctx.navigateTree(request.target, request.options || {});
            ctx.ui.notify("NAV " + JSON.stringify(result), "info");
        },
    });
};"#,
        )
        .unwrap();
        let header =
            object! {"type":"session",version:3,id:"tree-nav",cwd:dir.to_str().unwrap()};
        let entries = [
            object! {"type":"message",id:"u1",parentId:Value::Null,
            timestamp:"2026-01-01T00:00:00.000Z",message:{role:"user",content:[{type:"text",text:"first branch"}]}},
            object! {"type":"message",id:"a1",parentId:"u1",
            timestamp:"2026-01-01T00:00:01.000Z",message:{role:"assistant",stopReason:"stop",content:[{type:"text",text:"first reply"}]}},
            object! {"type":"message",id:"u2",parentId:"a1",
            timestamp:"2026-01-01T00:00:02.000Z",message:{role:"user",content:[{type:"text",text:"abandoned branch work"}]}},
            object! {"type":"message",id:"a2",parentId:"u2",
            timestamp:"2026-01-01T00:00:03.000Z",message:{role:"assistant",stopReason:"stop",content:[{type:"text",text:"abandoned reply"}]}},
        ];
        let body: Vec<_> = entries.iter().map(Value::dump).collect();
        fs::write(
            dir.join("fixture-sessions/tree-nav.jsonl"),
            format!("{header}\n{}\n", body.join("\n")),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/tree-nav.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    let initial = c.cmd("get_tree")["data"]["leafId"].clone();
    assert!(
        initial.is_string(),
        "opening the session should place the leaf on its settings entry: {initial}"
    );
    let navigate = |c: &mut Client, target: &str, options: Value| {
        let request = object! {target:target,options:options}.dump();
        c.send(object! {"type":"prompt",message:format!("/nav {request}")});
        let notice = c.until("type", "extension_ui_request");
        assert_eq!(notice["method"], "notify");
        assert_eq!(notice["notifyType"], "info");
        let message = notice["message"].as_str().unwrap();
        assert!(message.starts_with("NAV "), "{message}");
        json::parse(&message[4..]).unwrap()
    };

    assert_eq!(navigate(&mut c, "a1", object! {}), object! {cancelled:false});
    assert_eq!(c.cmd("get_tree")["data"]["leafId"], "a1");
    let roles: Vec<_> = c.cmd("get_messages")["data"]["messages"]
        .members()
        .map(|message| message["role"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(roles, vec!["user", "assistant"]);

    assert_eq!(navigate(&mut c, "u1", object! {}), object! {cancelled:false});
    assert_eq!(c.cmd("get_tree")["data"]["leafId"], Value::Null);
    assert_eq!(c.cmd("get_entries")["data"]["leafId"], Value::Null);
    let clone = c.cmd("clone");
    assert_eq!(clone["success"], false);
    assert_eq!(clone["error"], "Cannot clone session: no current entry selected");
    assert!(
        c.cmd("get_messages")["data"]["messages"]
            .members()
            .next()
            .is_none(),
        "the root user message is restored as a draft, not as history"
    );

    assert_eq!(navigate(&mut c, "a2", object! {}), object! {cancelled:false});
    assert_eq!(c.cmd("get_tree")["data"]["leafId"], "a2");
    let entries = c.cmd("get_entries")["data"]["entries"].clone();
    let count = entries.members().count();
    assert_eq!(
        navigate(&mut c, "a2", object! {summarize:false}),
        object! {cancelled:false}
    );
    assert_eq!(c.cmd("get_entries")["data"]["leafId"], "a2");
    assert_eq!(
        c.cmd("get_entries")["data"]["entries"].members().count(),
        count,
        "navigating to the current leaf must not append entries"
    );

    assert_eq!(
        navigate(&mut c, "a1", object! {summarize:true}),
        object! {cancelled:false}
    );
    let tree = c.cmd("get_tree")["data"].clone();
    let leaf = tree["leafId"].as_str().unwrap().to_owned();
    assert_ne!(leaf, "a1", "a summarised navigation selects the summary entry");
    let mut pending: Vec<Value> = tree["tree"].members().cloned().collect();
    let mut summary = None;
    while let Some(node) = pending.pop() {
        pending.extend(node["children"].members().cloned());
        if node["entry"]["id"].as_str() == Some(leaf.as_str()) {
            summary = Some(node);
            break;
        }
    }
    let summary = summary.unwrap_or_else(|| panic!("summary {leaf} is absent from the tree: {tree}"));
    assert_eq!(summary["entry"]["type"], "branch_summary");
    assert_eq!(summary["entry"]["parentId"], "a1");
    assert_eq!(summary["entry"]["fromId"], "a2");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"]
            .members()
            .last()
            .unwrap()["role"],
        "branchSummary"
    );

    assert_eq!(navigate(&mut c, "a1", object! {}), object! {cancelled:false});
    assert_eq!(c.cmd("clone")["success"], true);
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 2);
    c.send(object! {"type":"bash",command:"echo current-branch",id:"shell"});
    loop {
        let event = c.until("id", "shell");
        if event["type"] == "response" {
            assert_eq!(event["success"], true, "{event}");
            break;
        }
    }
    let entries = c.cmd("get_entries")["data"].clone();
    let shell_entry = entries["entries"].members().last().unwrap();
    assert_eq!(shell_entry["message"]["role"], "bashExecution");
    assert_eq!(entries["leafId"], shell_entry["id"]);
}

#[test]
fn rpc_loads_sessions_with_idless_entries() {
    let mut c = Client::configured("idless-session", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        let malformed = object! {"type":"custom",customType:"legacy"};
        let message = object! {"type":"message",id:"message",parentId:Value::Null,
        message:{role:"user",content:"retained"}};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n{malformed}\n{message}\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["content"],
        "retained"
    );
    assert_eq!(
        c.cmd("get_entries")["data"]["entries"][0]["customType"],
        "legacy"
    );
}

#[test]
fn rpc_loads_duplicate_session_entry_ids_using_the_last_record() {
    let mut c = Client::configured("duplicate-ids", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        let first = object! {"type":"message",id:"same",parentId:Value::Null,
        message:{role:"user",content:"first"}};
        let last = object! {"type":"message",id:"same",parentId:Value::Null,
        message:{role:"user",content:"second"}};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n{first}\n{last}\n"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"source"},
    );
    assert_eq!(c.until("id", "source")["success"], true);
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["content"],
        "second"
    );
    let entries = c.cmd("get_entries");
    let duplicates = entries["data"]["entries"]
        .members()
        .filter(|entry| entry["id"] == "same")
        .count();
    assert_eq!(duplicates, 2);
    c.send(object! {"type":"fork",entryId:"same",id:"fork"});
    let fork = c.until("id", "fork");
    assert_eq!(fork["success"], true);
    assert_eq!(fork["data"]["text"], "second");
}

#[test]
fn rpc_clone_recovers_surviving_history_when_an_ancestor_is_missing() {
    let mut c = Client::configured("clone-orphan", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        let entry = object! {"type":"message",id:"orphan",parentId:"lost-parent",
        message:{role:"user",content:"surviving message"}};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n{entry}\n"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"source"},
    );
    assert_eq!(c.until("id", "source")["success"], true);
    let original = fs::read(c.dir.join("fixture-sessions/source.jsonl")).unwrap();
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    assert_eq!(messages[0]["content"], "surviving message");
    assert_eq!(c.cmd("clone")["data"], object! {cancelled:false});
    assert_eq!(c.cmd("get_messages")["data"]["messages"], messages);
    let entries = c.cmd("get_entries");
    assert_eq!(entries["data"]["entries"][0]["id"], "orphan");
    assert!(entries["data"]["entries"][0]["parentId"].is_null());
    assert_eq!(
        fs::read(c.dir.join("fixture-sessions/source.jsonl")).unwrap(),
        original
    );

    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"reopen"},
    );
    assert_eq!(c.until("id", "reopen")["success"], true);
    c.send(object! {"type":"fork",entryId:"orphan",id:"fork"});
    assert_eq!(
        c.until("id", "fork")["error"],
        "Entry lost-parent not found"
    );
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], "source");
}

#[test]
fn rpc_fork_past_compaction_boundary_label_keeps_first_kept_entry() {
    // Port of upstream #8989: findCutPoint can move a compaction boundary back
    // to a context-invisible label. Forking/cloning must rewrite the surviving
    // compaction's firstKeptEntryId to the next retained entry, not leave it
    // dangling at the removed label.
    let mut c = Client::configured("fork-compaction-label", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap(),"timestamp":"2026-01-01T00:00:00.000Z"};
        let old = object! {"type":"message",id:"old",parentId:Value::Null,"timestamp":"2026-01-01T00:00:01.000Z",message:{role:"user",content:"old",timestamp:1}};
        let label = object! {"type":"label",id:"lab",parentId:"old",targetId:"old",label:"checkpoint","timestamp":"2026-01-01T00:00:02.000Z"};
        let kept = object! {"type":"message",id:"kept",parentId:"lab","timestamp":"2026-01-01T00:00:03.000Z",message:{role:"user",content:"kept",timestamp:3}};
        let comp = object! {"type":"compaction",id:"comp",parentId:"kept",summary:"summary",firstKeptEntryId:"lab",tokensBefore:100,"timestamp":"2026-01-01T00:00:04.000Z"};
        let after = object! {"type":"message",id:"after",parentId:"comp","timestamp":"2026-01-01T00:00:05.000Z",message:{role:"user",content:"after",timestamp:5}};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n{old}\n{label}\n{kept}\n{comp}\n{after}\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    // Original branch projects through the label boundary as recorded.
    let before = c.cmd("get_messages")["data"]["messages"].clone();
    assert_eq!(before[0]["role"], "compactionSummary");
    assert_eq!(before[0]["summary"], "summary");
    assert_eq!(before[1]["content"], "kept");
    assert_eq!(before[2]["content"], "after");
    let original_path = c.dir.join("fixture-sessions/source.jsonl");
    let original_bytes = fs::read(&original_path).unwrap();

    assert_eq!(c.cmd("clone")["data"], object! {cancelled:false});
    // The original file and its branch are untouched by the clone.
    assert_eq!(fs::read(&original_path).unwrap(), original_bytes);

    let entries = c.cmd("get_entries")["data"]["entries"].clone();
    let ids: Vec<_> = entries
        .members()
        .filter_map(|e| e["id"].as_str())
        .collect();
    assert!(ids.contains(&"old") && ids.contains(&"kept"));
    assert!(ids.contains(&"comp") && ids.contains(&"after"));
    assert!(!ids.contains(&"lab"), "boundary label entry must be dropped: {ids:?}");
    let compaction = entries
        .members()
        .find(|e| e["type"] == "compaction")
        .unwrap();
    assert_eq!(compaction["firstKeptEntryId"], "kept");
    // The checkpoint label is recreated against its surviving target.
    assert!(entries.members().any(|e| e["type"] == "label"
        && e["targetId"] == "old"
        && e["label"] == "checkpoint"));
    assert_eq!(c.cmd("get_messages")["data"]["messages"], before);

    // Saved JSONL carries the rewritten boundary and the same entry IDs.
    let forked = fs::read_dir(c.dir.join("fixture-sessions"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p != &original_path)
        .unwrap();
    let saved: Vec<Value> = fs::read_to_string(&forked)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    assert!(saved[0]["parentSession"]
        .as_str()
        .unwrap()
        .ends_with("source.jsonl"));
    let saved_comp = saved.iter().find(|e| e["type"] == "compaction").unwrap();
    assert_eq!(saved_comp["firstKeptEntryId"], "kept");
    assert_eq!(saved_comp["id"], "comp");

    // Restored context reaches the next provider request.
    c.send(object! {"type":"prompt",message:"next"});
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    let line = request
        .lines()
        .find_map(|l| l.strip_prefix("data-binary = "))
        .unwrap();
    let body = json::parse(json::parse(line).unwrap().as_str().unwrap()).unwrap();
    let texts: Vec<String> = body["messages"]
        .members()
        .map(|m| {
            m["content"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    m["content"]
                        .members()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
        })
        .collect();
    assert!(texts.iter().any(|t| t.contains("summary")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "kept"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "after"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "next"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "old"), "{texts:?}");
}

#[test]
fn rpc_get_entries_since_accepts_numeric_ids_and_reports_missing() {
    let mut c = Client::configured("entries-since-numeric", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        let first = object! {"type":"message",id:42,parentId:Value::Null,message:{role:"user",content:"first"}};
        let second = object! {"type":"message",id:"second",parentId:42,message:{role:"user",content:"second"}};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n{first}\n{second}\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    c.send(object! {"type":"get_entries",since:42,id:"since"});
    let since = c.until("id", "since");
    assert_eq!(since["success"], true);
    assert_eq!(since["data"]["entries"][0]["id"], "second");
    assert!(since["data"]["entries"]
        .members()
        .all(|e| e["id"] != 42));
    c.send(object! {"type":"get_entries",since:"missing-id",id:"missing"});
    assert_eq!(
        c.until("id", "missing")["error"],
        "Entry not found: missing-id"
    );
}

#[test]
fn rpc_replays_and_clones_a_branch_with_out_of_order_records() {
    let mut c = Client::configured("clone-unordered", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        let mut session = fs::File::create(dir.join("fixture-sessions/source.jsonl")).unwrap();
        writeln!(session, "{header}").unwrap();
        for (id, parent) in [
            ("child", Some("root")),
            ("root", None),
            ("leaf", Some("child")),
        ] {
            let entry = object! {"type":"message",id:id,parentId:parent,
            message:{role:"user",content:id}};
            writeln!(session, "{entry}").unwrap();
        }
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"source"},
    );
    assert_eq!(c.until("id", "source")["success"], true);
    let before = c.cmd("get_entries");
    assert_eq!(before["data"]["entries"][0]["id"], "child");
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    let visible: Vec<_> = messages
        .members()
        .filter_map(|message| message["content"].as_str())
        .collect();
    assert_eq!(visible, ["root", "child", "leaf"]);
    assert_eq!(c.cmd("clone")["data"], object! {cancelled:false});
    assert_eq!(c.cmd("get_messages")["data"]["messages"], messages);
    let after = c.cmd("get_entries");
    assert_eq!(after["data"]["entries"][0]["id"], "root");
    assert_eq!(after["data"]["entries"][1]["parentId"], "root");
    assert_eq!(after["data"]["entries"][2]["parentId"], "child");
}

#[test]
fn rpc_bash_combines_streams_and_records_the_exit_code() {
    let mut c = Client::new("shell", ANSWER);
    c.send(object! {"type":"bash",id:"shell",command:"printf alpha; printf beta >&2; exit 7"});
    let mut delta = String::new();
    let reply = loop {
        let e = c.next();
        if e["type"] == "response" {
            break e;
        }
        if e["type"] == "bash_execution_update" {
            assert_eq!(e["id"], "shell");
            delta.push_str(e["delta"].as_str().unwrap());
        }
    };
    assert_eq!(delta, "alphabeta");
    assert_eq!(reply["data"]["exitCode"], 7);
    assert_eq!(reply["data"]["output"].as_str(), Some(delta.as_str()));
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["role"],
        "bashExecution"
    );
    c.send(object! {"type":"prompt",message:"explain"});
    c.until("type", "agent_settled");
    let cfg = fs::read_to_string(c.dir.join("request")).unwrap();
    let payload = json::parse(
        cfg.lines()
            .find_map(|l| l.strip_prefix("data-binary = "))
            .unwrap(),
    )
    .unwrap();
    let req = json::parse(payload.as_str().unwrap()).unwrap();
    assert!(
        req["messages"][1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with("Command exited with code 7")
    );
}

#[test]
fn shell_signal_status_reaches_rpc_history_and_model_tools() {
    let term = "printf partial; kill -TERM $$";
    let killed = "printf killed; kill -KILL $$";
    let mut c = Client::configured(
        "shell-signal",
        r#"
if [ -f called ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch called
    cat call
fi"#,
        |dir| {
            let call = object! {id:"signal-bash",function:object!{name:"bash",arguments:object!{command:term}.dump()}};
            fs::write(dir.join("call"), chat_sse::tool_calls(vec![call])).unwrap();
        },
    );
    for (command, output, code) in [(term, "partial", 143), (killed, "killed", 137)] {
        c.send(object! {"type":"bash",id:"signal",command:command});
        let result = c.until("type", "response");
        assert_eq!(result["id"], "signal");
        assert_eq!(result["data"]["exitCode"], code);
        assert_eq!(result["data"]["output"], output);
        assert_eq!(result["data"]["cancelled"], false);
    }
    let messages = c.cmd("get_messages");
    assert_eq!(messages["data"]["messages"][0]["exitCode"], 143);
    assert_eq!(messages["data"]["messages"][1]["exitCode"], 137);

    c.send(object! {"type":"prompt",message:"run the shell tool"});
    let end = c.until("type", "tool_execution_end");
    assert_eq!(end["isError"], true);
    assert_eq!(end["result"]["structuredContent"]["exit_code"], 143);
    assert_eq!(
        end["result"]["content"][0]["text"],
        "partial\n\nCommand exited with code 143"
    );
    c.until("type", "agent_settled");
}

#[test]
fn rpc_bash_releases_idle_pipes_held_by_descendants() {
    let mut c = Client::new("shell-inherited-pipe", ANSWER);
    assert_eq!(c.cmd("get_state")["success"], true);
    c.send(object! {"type":"bash",id:"shell",command:"printf ready; sleep 3 &"});
    let deadline = Instant::now() + Duration::from_secs(2);
    let result = c.until_before("type", "response", deadline);
    assert_eq!(result["id"], "shell");
    assert_eq!(result["data"]["exitCode"], 0);
    assert_eq!(result["data"]["output"], "ready");
}

#[test]
fn rpc_bash_captures_output_written_by_descendants_after_shell_exit() {
    // Upstream regression #5303: output written after the shell exits, while a
    // descendant holds the pipe open, must be captured as long as it keeps
    // arriving; the wait re-arms its idle grace on every chunk.
    let mut c = Client::new("shell-descendant-ticks", ANSWER);
    // Start the writer before the shell exits. Spawning a new sleep process
    // for each tick can consume the entire 100 ms grace on a busy runner.
    let command = r#"python3 -c '
import os, time
parent = os.getppid()
print("head", flush=True)
open("writer-ready", "w").close()
while os.getppid() == parent:
    time.sleep(0.002)
for i in range(1, 25):
    print(f"tick{i}", flush=True)
    time.sleep(0.01)
' & while [ ! -f writer-ready ]; do sleep 0.01; done"#;
    c.send(object! {"type":"bash",id:"shell",command:command});
    let result = c.until("type", "response");
    assert_eq!(result["data"]["exitCode"], 0);
    let mut expected = String::from("head\n");
    for i in 1..=24 {
        expected.push_str(&format!("tick{i}\n"));
    }
    assert_eq!(result["data"]["output"].as_str(), Some(expected.as_str()));
}

#[test]
fn rpc_bash_releases_quiet_descendants_and_drops_output_after_the_grace() {
    // The quiet-descendant half of #5303: an idle inherited pipe releases the
    // caller after the grace period, and output written after that is dropped
    // (upstream regression #5208 keeps late callbacks out of the result).
    let mut c = Client::new("shell-descendant-late", ANSWER);
    assert_eq!(c.cmd("get_state")["success"], true);
    let started = Instant::now();
    c.send(object! {"type":"bash",id:"shell",command:"(sleep 1; echo late) & printf 'early\n'"});
    let result = c.until_before("type", "response", started + RESPONSIVE_WAIT);
    assert!(started.elapsed() < Duration::from_secs(1), "{result}");
    assert_eq!(result["data"]["exitCode"], 0);
    assert_eq!(result["data"]["output"], "early\n");
}

#[test]
fn rpc_bash_gives_commands_an_immediate_stdin_eof() {
    let mut c = Client::new("shell-stdin-eof", ANSWER);
    c.send(object! {"type":"bash",id:"shell",command:"read value; printf 'got:%s' \"$value\""});
    let result = c.until("type", "response");
    assert_eq!(result["data"]["exitCode"], 0);
    assert_eq!(result["data"]["output"], "got:");
}

#[test]
fn rpc_bash_decodes_utf8_like_pi() {
    let mut c = Client::new("shell-utf8", ANSWER);
    c.send(object! {
        "type":"bash",
        command:r"printf '\357\273\277hello\357\273\277world\342\202'"
    });
    let mut deltas = String::new();
    let response = loop {
        let event = c.next();
        if event["type"] == "response" {
            break event;
        }
        if event["type"] == "bash_execution_update" {
            deltas.push_str(event["delta"].as_str().unwrap());
        }
    };
    assert_eq!(response["success"], true);
    assert_eq!(deltas, "hello\u{feff}world");
    assert_eq!(response["data"]["output"].as_str(), Some(deltas.as_str()));
}

#[test]
fn rpc_bash_strips_terminal_character_set_escapes_without_eating_text() {
    let mut c = Client::new("shell-charset", ANSWER);
    c.send(object! {
        "type":"bash",
        command:r"printf 'before\033(B\033[mnormal\033(0|line\033)Bafter\033X'"
    });
    let mut streamed = String::new();
    let response = loop {
        let event = c.next();
        if event["type"] == "response" {
            break event;
        }
        if event["type"] == "bash_execution_update" {
            streamed.push_str(event["delta"].as_str().unwrap());
        }
    };
    assert_eq!(response["success"], true);
    assert_eq!(streamed, "beforenormal|lineafterX");
    assert_eq!(response["data"]["output"].as_str(), Some(streamed.as_str()));
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["output"].as_str(),
        Some(streamed.as_str())
    );
}

#[test]
fn rpc_bash_spills_large_raw_output_even_when_sanitized_output_fits() {
    let mut c = Client::new("shell-raw-spill", ANSWER);
    c.send(object! {
        "type":"bash",
        command:r"printf 'start\n'; printf '%060000d' 0 | tr 0 '\001'; printf 'end\n'"
    });
    let response = c.until("command", "bash");
    assert_eq!(response["success"], true, "{response}");
    let data = &response["data"];
    assert_eq!(data["output"], "start\nend\n");
    assert_eq!(data["truncated"], false);
    let log = data["fullOutputPath"].as_str().unwrap();
    assert_eq!(fs::read_to_string(log).unwrap(), "start\nend\n");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["fullOutputPath"],
        log
    );
    fs::remove_file(log).unwrap();
}

#[test]
fn rpc_user_bash_hooks_select_local_results_or_custom_operations() {
    let mut c = Client::configured("user-bash", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("settings.json"),
            r#"{"shellCommandPrefix":"export FROM_PREFIX=yes"}"#,
        )
        .unwrap();
        fs::write(dir.join("extensions/shell.ts"),r#"
export default pi => {
    pi.on("user_bash", async (event, ctx) => {
        if(event.command === "provided") {
            if (!event.excludeFromContext || ctx.cwd !== event.cwd) throw Error("wrong hook context");
            return {result:{output:"from handler",exitCode:8,cancelled:false,truncated:false,extra:"reply only"}};
        }
        if(event.command === "invalid") return {operations:{},result:{}};
        if(["remote","wait","large","fault"].includes(event.command)) return {operations:{
            async exec(script,cwd,{onData,signal}) {
                if (script !== "export FROM_PREFIX=yes\n"+event.command || cwd !== event.cwd) throw Error("wrong remote shell invocation");
                if(event.command === "fault") throw Error("remote backend unavailable");
                if(event.command === "large") {
                    onData(Buffer.alloc(60000, 113));
                    return {exitCode:0};
                }
                onData(Buffer.from([0x1b,0x5b,0x33,0x31,0x6d,0x72,0xc3]));
                onData(Buffer.from([0xa9,0x0d,0x1b,0x5b,0x30,0x6d]));
                if(event.command === "wait") {
                    await new Promise(resolve=>signal.addEventListener("abort",resolve,{once:true}));
                    throw Error("remote shell cancelled");
                }
                return {exitCode:17};
            }
        }};
    });
    pi.on("user_bash", event=>{
        if (!event.command.startsWith("printf")) throw Error("hook should already have handled this");
    });
};"#).unwrap();
    });
    c.send(object! {"type":"bash",id:"provided",command:"provided",excludeFromContext:true});
    let supplied = c.until("id", "provided");
    assert_eq!(supplied["data"]["extra"], "reply only");
    let msg = c.cmd("get_messages")["data"]["messages"][0].clone();
    assert_eq!(msg["role"], "bashExecution");
    assert_eq!(msg["output"], "from handler");
    assert_eq!(msg["exitCode"], 8);
    assert_eq!(msg["excludeFromContext"], true);
    assert!(!msg.has_key("extra"));
    c.send(object! {"type":"bash",id:"invalid",command:"invalid"});
    let error = c.until("type", "extension_error");
    assert_eq!(error["event"], "user_bash");
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .starts_with("Invalid user_bash handler result")
    );
    assert_eq!(c.until("id", "invalid")["success"], false);
    c.send(object! {"type":"bash",id:"remote",command:"remote"});
    let mut deltas = String::new();
    loop {
        let frame = c.next();
        assert_eq!(frame["id"], "remote");
        if frame["type"] == "response" {
            assert_eq!(frame["data"]["output"], "ré");
            assert_eq!(frame["data"]["exitCode"], 17);
            assert_eq!(frame["data"]["cancelled"], false);
            break;
        }
        deltas.push_str(frame["delta"].as_str().unwrap());
    }
    assert_eq!(deltas, "ré");
    c.send(object! {"type":"bash",id:"fault",command:"fault"});
    let fault = c.until("command", "bash");
    assert_eq!(fault["error"], "remote backend unavailable");
    c.send(object! {"type":"bash",id:"large",command:"large"});
    let large = c.until("command", "bash");
    assert_eq!(large["data"]["truncated"], true);
    assert_eq!(large["data"]["output"].as_str().unwrap().len(), 50 * 1024);
    let log = large["data"]["fullOutputPath"].as_str().unwrap();
    assert_eq!(fs::read(log).unwrap(), vec![b'q'; 60000]);
    fs::remove_file(log).unwrap();
    c.send(object! {"type":"bash",id:"wait",command:"wait"});
    c.until("type", "bash_execution_update");
    assert_eq!(c.cmd("abort_bash")["success"], true);
    let interrupted = c.until("command", "bash");
    assert_eq!(interrupted["data"]["cancelled"], true);
    assert!(!interrupted["data"].has_key("exitCode"));
    c.send(object! {"type":"bash",id:"local",command:"printf %s \"$FROM_PREFIX\""});
    let local = c.until("command", "bash");
    assert_eq!(local["data"]["output"], "yes");
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 5);
}

#[test]
fn signals_run_shutdown_while_a_history_response_has_no_reader() {
    let status = Command::new("python3").args(["-c", r#"
import json, os, pathlib, signal, socket, subprocess, sys, tempfile, time
with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    source = root / "fixture-sessions/big.jsonl"
    source.parent.mkdir()
    entries = [{"type":"session","version":3,"id":"full","cwd":tmp},
               {"type":"custom","id":"large","parentId":None,"customType":"test","data":"x" * 4000000}]
    source.write_text("".join(json.dumps(entry) + "\n" for entry in entries))
    ext = root / "shutdown.mjs"
    ext.write_text('import fs from "node:fs"; export default pi => pi.on("session_shutdown", e => fs.writeFileSync("closed", e.reason));')
    for sig in (signal.SIGTERM, signal.SIGHUP):
        (root / "closed").unlink(missing_ok=True)
        client, server = socket.socketpair()
        client.settimeout(10)
        with client, server, subprocess.Popen([sys.argv[1], "--offline", "--mode", "rpc", "--session", str(source), "-e", str(ext)],
                cwd=tmp, env=dict(os.environ, PI_CODING_AGENT_DIR=tmp), stdin=server, stdout=server) as p:
            try:
                with client.makefile("rb") as replies:
                    client.sendall(b'{"type":"get_state"}\n')
                    assert json.loads(replies.readline())["success"]
                    client.sendall(b'{"type":"get_')
                    time.sleep(0.05)
                    client.sendall(b'state","id":"split"}\n')
                    assert json.loads(replies.readline())["id"] == "split"
                    client.sendall(b'{"type":"get_entries"}\n')
                    assert replies.read(1) == b"{"
                    p.send_signal(sig)
                    deadline = time.monotonic() + 5
                    while not (root / "closed").exists():
                        assert time.monotonic() < deadline, "shutdown hook did not run"
                        time.sleep(0.01)
                    if sig == signal.SIGHUP:
                        frame = json.loads(b"{" + replies.readline())
                        assert frame["data"]["entries"][0]["data"] == entries[1]["data"]
                assert p.wait(timeout=5) == 128 + sig
                assert (root / "closed").read_text() == "quit"
                assert os.get_blocking(server.fileno())
            finally:
                p.kill()
"#, env!("CARGO_BIN_EXE_typo")]).status().unwrap();
    assert!(status.success());
}

#[test]
fn termination_signals_clean_up_rpc_children_and_run_shutdown_hooks() {
    for (signal, expected) in [("-TERM", 143), ("-HUP", 129)] {
        let mut c = Client::configured(&format!("signal-{expected}"), ANSWER, |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/shutdown.ts"),
                r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_shutdown", async e => {
    await new Promise(resolve => setTimeout(resolve, 25));
    writeFileSync("shutdown-reason", e.reason);
});"#,
            )
            .unwrap();
        });
        c.send(object! {"type":"bash",id:"shell",command:"echo $$ > shell-pid; echo ready; exec sleep 60"});
        c.until("type", "bash_execution_update");
        let shell_pid = fs::read_to_string(c.dir.join("shell-pid")).unwrap();
        assert!(
            Command::new("/bin/kill")
                .arg(signal)
                .arg(c.child.id().to_string())
                .status()
                .unwrap()
                .success()
        );
        let deadline = Instant::now() + FIXTURE_WAIT;
        let status = loop {
            if let Some(status) = c.child.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "RPC did not shut down after {signal}"
            );
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(expected));
        assert_eq!(
            fs::read_to_string(c.dir.join("shutdown-reason")).unwrap(),
            "quit"
        );
        assert!(
            !Command::new("/bin/kill")
                .args(["-0", shell_pid.trim()])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn bash_save_failure_returns_one_error_and_preserves_session_state() {
    let mut c = Client::configured("bash-save-error", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"shell-test",cwd:dir.to_str().unwrap()};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    let path = c.dir.join("fixture-sessions/source.jsonl");
    let before = fs::read(&path).unwrap();
    let entries = c.cmd("get_entries")["data"].clone();
    fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"\n")
        .unwrap();
    c.send(object! {"type":"bash",command:"printf failed",id:"conflict"});
    let failed = c.until("command", "bash");
    assert_eq!(failed["id"], "conflict");
    assert_eq!(failed["success"], false);
    assert_eq!(failed["error"], "Session changed in another process");
    c.send(object! {"type":"set_session_name",name:"unsaved title",id:"rename-conflict"});
    assert_eq!(c.until("id", "rename-conflict")["success"], false);
    assert!(!c.cmd("get_state")["data"].has_key("sessionName"));
    assert_eq!(c.cmd("get_entries")["data"], entries);
    assert!(c.cmd("get_messages")["data"]["messages"].is_empty());
    fs::write(&path, before).unwrap();
    c.send(object! {"type":"bash",command:"printf saved",id:"retry"});
    assert_eq!(c.until("command", "bash")["success"], true);
    let entries = c.cmd("get_entries")["data"]["entries"].clone();
    assert_eq!(
        entries
            .members()
            .filter(|e| e["message"]["role"] == "bashExecution")
            .count(),
        1
    );
    let file = fs::read_to_string(path).unwrap();
    assert!(file.contains("printf saved") && !file.contains("printf failed"));
}

#[test]
fn bash_stream_reports_a_chunk_even_when_its_content_is_sanitized_away() {
    let mut c = Client::new("bash-empty-update", ANSWER);
    c.send(object! {"type":"bash",id:"ansi",command:r"printf '\033[31m'"});
    let update = c.until("id", "ansi");
    assert_eq!(
        update,
        object! {"type":"bash_execution_update",id:"ansi",delta:""}
    );
    let result = c.until("id", "ansi");
    assert_eq!(result["success"], true);
    assert_eq!(result["data"]["output"], "");
    assert_eq!(result["data"]["exitCode"], 0);
}

#[test]
fn abort_bash_stops_children_and_retains_partial_output() {
    let mut c = Client::new("abort-shell", ANSWER);
    c.send(object!{"type":"bash",id:"shell",command:"printf ready; sleep 30; printf late",excludeFromContext:true});
    c.until("type", "bash_execution_update");
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    c.send(object! {"type":"abort_bash",id:"cancel"});
    assert_eq!(c.until_before("id", "cancel", deadline)["success"], true);
    let result = c.until_before("id", "shell", deadline);
    assert_eq!(result["data"]["cancelled"], true);
    assert_eq!(result["data"]["output"], "ready");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["excludeFromContext"],
        true
    );
}

#[test]
fn switch_session_to_missing_path_defers_persistence_until_a_prompt() {
    let mut c = Client::new("switch-to-new-path", ANSWER);
    let path = c.dir.canonicalize().unwrap().join("nested/new.jsonl");
    c.send(object! {"type":"switch_session",sessionPath:"./nested/new.jsonl",id:"switch"});
    assert_eq!(c.until("id", "switch")["data"], object! {cancelled:false});

    let state = c.cmd("get_state");
    assert_eq!(state["data"]["sessionFile"], path.to_str().unwrap());
    let session_id = state["data"]["sessionId"].clone();
    assert_ne!(session_id, "controlled");
    assert_eq!(state["data"]["messageCount"], 0);
    assert!(path.parent().unwrap().is_dir());
    assert!(!path.exists());

    c.send(object! {"type":"prompt",message:"save this",id:"prompt"});
    assert_eq!(c.until("id", "prompt")["success"], true);
    c.until("type", "agent_settled");
    let content = fs::read_to_string(path).unwrap();
    let entries: Vec<_> = content
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    assert_eq!(entries[0]["id"], session_id);
    assert!(
        entries
            .iter()
            .any(|entry| entry["message"]["role"] == "user")
    );
}

#[test]
fn switching_to_the_active_session_can_append_after_the_cancelled_turn() {
    let mut c = Client::with_args(
        "reopen-active-file",
        "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n'; exec sleep 30",
        |_| {},
        &["--session", "same.jsonl"],
    );
    c.send(object! {"type":"prompt",message:"start this turn"});
    c.until("type", "message_update");
    c.send(object! {"type":"switch_session",sessionPath:"same.jsonl",id:"reopen"});
    assert_eq!(c.until("id", "reopen")["data"], object! {cancelled:false});
    let messages = c.cmd("get_messages");
    assert!(
        messages["data"]["messages"]
            .members()
            .any(|m| m["role"] == "user")
    );
    assert!(
        !messages["data"]["messages"]
            .members()
            .any(|m| m["role"] == "assistant")
    );
    c.send(object! {"type":"set_session_name",name:"reopened",id:"rename"});
    assert_eq!(c.until("id", "rename")["success"], true);
    let saved = fs::read_to_string(c.dir.join("same.jsonl")).unwrap();
    let entries: Vec<_> = saved
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let aborted = entries
        .iter()
        .find(|entry| entry["message"]["stopReason"] == "aborted")
        .unwrap();
    let rename = entries.last().unwrap();
    assert_eq!(rename["name"], "reopened");
    assert_eq!(rename["parentId"], aborted["parentId"]);
}

#[test]
fn switch_session_preserves_structurally_compatible_newer_transcripts() {
    let mut c = Client::configured("switch-newer-format", ANSWER, |dir| {
        let header = object! {"type":"session",version:4,id:"newer",cwd:dir.to_str().unwrap(),futureHeader:"keep"};
        let user = object! {"type":"message",id:"first",parentId:Value::Null,futureEntry:"keep",
        message:{role:"user",content:"original message"}};
        fs::write(
            dir.join("fixture-sessions/newer.jsonl"),
            format!("{header}\n{user}\n"),
        )
        .unwrap();
    });
    let path = c.dir.join("fixture-sessions/newer.jsonl");
    let original = fs::read(&path).unwrap();
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/newer.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["data"], object! {cancelled:false});
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], "newer");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["content"],
        "original message"
    );
    assert_eq!(
        c.cmd("get_entries")["data"]["entries"][0]["futureEntry"],
        "keep"
    );
    c.send(object! {"type":"set_session_name",name:"Still here",id:"name"});
    assert_eq!(c.until("id", "name")["success"], true);
    let updated = fs::read_to_string(path).unwrap();
    assert!(updated.as_bytes().starts_with(&original));
    let entry = json::parse(updated.lines().last().unwrap()).unwrap();
    assert_eq!(entry["name"], "Still here");
}

#[test]
fn switch_session_reports_invalid_files_without_mutating_the_active_session() {
    let files = [
        ("invalid-text.jsonl", "not JSON\n"),
        ("no-header.jsonl", "{}\n"),
    ];
    let mut c = Client::configured("invalid-switch-formats", ANSWER, |dir| {
        for (file, text) in files {
            fs::write(dir.join(file), text).unwrap();
        }
        fs::create_dir(dir.join("directory")).unwrap();
    });
    let state = c.cmd("get_state")["data"].clone();
    let root = c.dir.canonicalize().unwrap();
    for (file, text) in files {
        c.send(object! {"type":"switch_session",sessionPath:file,id:"invalid"});
        let response = c.until("id", "invalid");
        assert_eq!(response["success"], false);
        let expected = format!(
            "Session file is not a valid pi session: {}",
            root.join(file).display()
        );
        assert_eq!(response["error"].as_str(), Some(expected.as_str()));
        assert_eq!(fs::read_to_string(c.dir.join(file)).unwrap(), text);
    }
    c.send(object! {"type":"switch_session",sessionPath:"directory",id:"dir"});
    let response = c.until("id", "dir");
    assert_eq!(response["success"], false);
    assert_eq!(
        response["error"],
        "EISDIR: illegal operation on a directory, read"
    );
    assert_eq!(c.cmd("get_state")["data"], state);
}

#[test]
fn new_session_persists_the_supplied_parent_reference() {
    let mut c = Client::new("new-session-parent", ANSWER);
    c.send(object! {"type":"switch_session",sessionPath:"source.jsonl",id:"source"});
    assert_eq!(c.until("id", "source")["success"], true);
    c.send(object! {"type":"new_session",parentSession:"./source.jsonl",id:"child"});
    assert_eq!(c.until("id", "child")["data"], object! {cancelled:false});
    let state = c.cmd("get_state");
    let path = std::path::Path::new(state["data"]["sessionFile"].as_str().unwrap());
    assert!(!path.exists());
    c.send(object! {"type":"prompt",message:"first child message"});
    c.until("type", "agent_settled");
    let file = fs::read_to_string(path).unwrap();
    let header = json::parse(file.lines().next().unwrap()).unwrap();
    assert_eq!(header["parentSession"], "./source.jsonl");
    assert_eq!(header["id"], state["data"]["sessionId"]);
}

#[test]
fn startup_session_directory_controls_rpc_descendants_until_explicit_switch() {
    let mut c = Client::with_args(
        "session-dir-descendants",
        ANSWER,
        |dir| {
            let source = dir.join("source");
            fs::create_dir(&source).unwrap();
            let header = object! {"type":"session",id:"source",version:3,cwd:dir.to_str().unwrap()};
            let entry = object! {"type":"message",id:"first-user",parentId:Value::Null,
            message:{role:"user",content:"original prompt"}};
            fs::write(source.join("saved.jsonl"), format!("{header}\n{entry}\n")).unwrap();
        },
        &[
            "--session",
            "source/saved.jsonl",
            "--session-dir",
            "./target",
        ],
    );
    let state = c.cmd("get_state");
    let root = c.dir.canonicalize().unwrap();
    let source = root.join("source");
    let target = std::path::Path::new("target");
    assert_eq!(
        std::path::Path::new(state["data"]["sessionFile"].as_str().unwrap()).parent(),
        Some(source.as_path())
    );
    assert_eq!(c.cmd("clone")["data"], object! {cancelled:false});
    let clone = c.cmd("get_state");
    let file = std::path::Path::new(clone["data"]["sessionFile"].as_str().unwrap());
    assert_eq!(file.parent(), Some(target));
    assert!(c.dir.join(file).is_file());
    assert_eq!(
        c.cmd("get_session_stats")["data"]["sessionFile"],
        clone["data"]["sessionFile"]
    );
    c.send(object! {"type":"fork",id:"fork",entryId:"first-user"});
    assert_eq!(c.until("id", "fork")["data"]["text"], "original prompt");
    let fork = c.cmd("get_state");
    let file = std::path::Path::new(fork["data"]["sessionFile"].as_str().unwrap());
    assert_eq!(file.parent(), Some(target));
    assert_eq!(c.cmd("new_session")["success"], true);
    let new = c.cmd("get_state");
    let file = std::path::Path::new(new["data"]["sessionFile"].as_str().unwrap());
    assert_eq!(file.parent(), Some(target));

    c.send(object! {"type":"switch_session",id:"switch",sessionPath:"source/saved.jsonl"});
    assert_eq!(c.until("id", "switch")["success"], true);
    assert_eq!(c.cmd("new_session")["success"], true);
    let new = c.cmd("get_state");
    let file = std::path::Path::new(new["data"]["sessionFile"].as_str().unwrap());
    assert_eq!(file.parent(), Some(source.as_path()));
}

#[test]
fn rpc_prompt_resizes_images_and_queue_commands_forward_original_attachments() {
    const ORIGINAL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGP4z8AARAAI/gH/xp559wAAAABJRU5ErkJggg==";
    const RESIZED: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAEElEQVR4AQEFAPr/AP8AAP8FAAH/+lyI0QAAAABJRU5ErkJggg==";
    let mut c = Client::with_args(
        "rpc-prompt-images",
        &format!(
            "if [ ! -f first-request ]; then cp request first-request; fi; printf '.\\n' >> request-count; {ANSWER}"
        ),
        |dir| {
            let config = object! {providers:{fixture:{apiKey:"fixture",baseUrl:"http://localhost.invalid",
            models:vec![object!{id:"one",input:["text","image"]}],
            modelOverrides:{one:{inputLimits:{images:{resize:{maxWidth:1,maxHeight:1}}}}}}}};
            fs::write(dir.join("models.json"), config.dump()).unwrap();
        },
        &["--model", "fixture/one"],
    );
    let image = object! {"type":"image",mimeType:"Image/PNG",data:ORIGINAL};
    for (kind, message) in [("steer", "steered image"), ("follow_up", "follow-up image")] {
        c.send(object! {"type":kind,id:kind,message:message,images:vec![image.clone()]});
        assert_eq!(c.until("id", kind)["data"]["disposition"], "queued");
    }
    c.send(object! {"type":"prompt",id:"prompt",message:"resize this",images:vec![image]});
    assert_eq!(c.until("id", "prompt")["data"]["disposition"], "started");
    c.until("type", "agent_settled");

    let first = fs::read_to_string(c.dir.join("first-request")).unwrap();
    assert!(first.contains("resize this") && first.contains("steered image"));
    assert!(!first.contains("follow-up image"));
    assert_eq!(
        fs::read_to_string(c.dir.join("request-count")).unwrap(),
        ".\n.\n"
    );
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    let data = request
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap();
    let request = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
    let users: Vec<_> = request["messages"]
        .members()
        .filter(|message| message["role"] == "user")
        .collect();
    assert_eq!(users.len(), 3);
    assert_eq!(
        users[0]["content"][0]["text"],
        "resize this\n\n[Image: original 2x1, displayed at 1x1. Multiply coordinates by 2.00 to map to original image.]"
    );
    assert_eq!(
        users[0]["content"][1]["image_url"]["url"].as_str(),
        Some(format!("data:image/png;base64,{RESIZED}").as_str())
    );
    for user in &users[1..] {
        assert_eq!(
            user["content"][1]["image_url"]["url"].as_str(),
            Some(format!("data:Image/PNG;base64,{ORIGINAL}").as_str())
        );
    }
}

#[test]
fn rpc_can_replace_an_active_session_after_veto_or_invalid_target() {
    let mut c = Client::configured(
        "replace-active",
        "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n'; exec sleep 30",
        |dir| {
            command_test_node(dir);
            fs::create_dir_all(dir.join("extensions")).unwrap();
            fs::write(
                dir.join("extensions/veto.ts"),
                r#"import {existsSync} from "node:fs";
            export default pi => pi.on("session_before_switch", () => {
                if (existsSync("deny")) return {cancel:true};
            });"#,
            )
            .unwrap();
            for id in ["first", "second"] {
                let header = object! {"type":"session",version:3,id:id,cwd:dir.to_str().unwrap()};
                fs::write(
                    dir.join(format!("fixture-sessions/{id}.jsonl")),
                    format!("{header}\n"),
                )
                .unwrap();
            }
            fs::write(dir.join("fixture-sessions/invalid.jsonl"), "{}\n").unwrap();
        },
    );
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/first.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    for (old, kind) in [("first", "switch_session"), ("second", "new_session")] {
        c.send(object! {"type":"prompt",message:"start generation",id:"go"});
        c.until("type", "message_update");
        fs::write(c.dir.join("deny"), "").unwrap();
        let veto = c.cmd("new_session");
        assert_eq!(veto["data"], object! {cancelled:true}, "{veto}");
        fs::remove_file(c.dir.join("deny")).unwrap();
        c.send(
            object! {"type":"switch_session",id:"invalid",sessionPath:"fixture-sessions/invalid.jsonl"},
        );
        assert_eq!(c.until("id", "invalid")["success"], false);
        let state = c.cmd("get_state");
        assert_eq!(state["data"]["sessionId"], old);
        assert_eq!(state["data"]["isStreaming"], true);
        c.send(object! {"type":kind,id:"replace",sessionPath:"fixture-sessions/second.jsonl"});
        let mut settled = false;
        loop {
            let event = c.next();
            if event["type"] == "agent_settled" {
                settled = true;
            }
            if event["id"] == "replace" {
                assert!(
                    settled,
                    "outgoing agent must settle before the replacement reply"
                );
                assert_eq!(event["data"], object! {cancelled:false}, "{event}");
                break;
            }
        }
        let disk = fs::read_to_string(c.dir.join(format!("fixture-sessions/{old}.jsonl"))).unwrap();
        let assistant = disk
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|e| e["message"]["role"] == "assistant")
            .unwrap();
        assert_eq!(assistant["message"]["stopReason"], "aborted");
        let state = c.cmd("get_state");
        assert_ne!(state["data"]["sessionId"], old);
        assert_eq!(state["data"]["isStreaming"], false);
        assert!(c.cmd("get_messages")["data"]["messages"].is_empty());
    }
}

#[test]
fn active_session_clone_and_fork_select_history_before_the_abort() {
    for kind in ["clone", "fork"] {
        let mut c = Client::new(
            &format!("active-{kind}"),
            "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n'; exec sleep 30",
        );
        c.send(object! {"type":"prompt",message:"in flight",id:"go"});
        c.until("type", "message_update");
        let user = c.cmd("get_fork_messages")["data"]["messages"][0].clone();
        c.send(object! {"type":"fork",id:"bad",entryId:"missing"});
        assert_eq!(
            c.until("id", "bad")["error"],
            "Invalid entry ID for forking"
        );
        assert_eq!(c.cmd("get_state")["data"]["isStreaming"], true);
        c.send(object! {"type":kind,id:"branch",entryId:user["entryId"].clone()});
        let outgoing = c.until("type", "agent_end");
        assert_eq!(
            outgoing["messages"].members().last().unwrap()["stopReason"],
            "aborted"
        );
        let copied = c.until("id", "branch");
        assert_eq!(copied["data"]["cancelled"], false, "{copied}");
        let history = c.cmd("get_messages")["data"]["messages"].clone();
        if kind == "clone" {
            assert_eq!(history.len(), 2);
            assert_eq!(history[0]["role"], "system");
            assert_eq!(history[1]["role"], "user");
            assert!(!copied["data"].has_key("text"));
        } else {
            assert_eq!(history.len(), 1);
            assert_eq!(history[0]["role"], "system");
            assert_eq!(copied["data"]["text"], "in flight");
        }
    }
}

#[test]
fn switching_sessions_cancels_outgoing_shell_jobs_even_when_ids_match() {
    let mut c = Client::configured("switch-shell", ANSWER, |dir| {
        let header = object! {"type":"session",version:3,id:"controlled",cwd:dir.to_str().unwrap()};
        for filename in [
            "fixture-sessions/outgoing.jsonl",
            "fixture-sessions/resumed.jsonl",
        ] {
            fs::write(dir.join(filename), format!("{header}\n")).unwrap();
        }
    });
    c.send(object! {"type":"switch_session",id:"initial",sessionPath:"fixture-sessions/outgoing.jsonl"});
    assert_eq!(c.until("id", "initial")["success"], true);
    c.send(object! {"type":"bash",id:"shell",command:"printf ready; exec sleep 30"});
    assert_eq!(c.until("type", "bash_execution_update")["delta"], "ready");
    c.send(
        object! {"type":"switch_session",id:"switch",sessionPath:"fixture-sessions/resumed.jsonl"},
    );
    let shell = c.next();
    assert_eq!(shell["id"], "shell");
    assert_eq!(shell["data"]["cancelled"], true);
    assert_eq!(shell["data"]["output"], "ready");
    assert_eq!(c.until("id", "switch")["success"], true);
    let outgoing = fs::read_to_string(c.dir.join("fixture-sessions/outgoing.jsonl")).unwrap();
    let entry = json::parse(outgoing.lines().last().unwrap()).unwrap();
    assert_eq!(entry["message"]["role"], "bashExecution");
    assert_eq!(entry["message"]["cancelled"], true);
    assert_eq!(entry["message"]["output"], "ready");
    assert!(c.cmd("get_messages")["data"]["messages"].is_empty());
    c.send(object! {"type":"bash",id:"new-job",command:"printf current"});
    assert_eq!(c.until("type", "bash_execution_update")["delta"], "current");
    assert_eq!(c.until("id", "new-job")["data"]["cancelled"], false);
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0]["output"],
        "current"
    );
    c.send(
        object! {"type":"switch_session",id:"reopen",sessionPath:"fixture-sessions/outgoing.jsonl"},
    );
    assert_eq!(c.until("id", "reopen")["success"], true);
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][0],
        entry["message"]
    );
}

#[test]
fn selecting_an_openrouter_model_preserves_the_provider_and_namespaced_id() {
    let mut c = Client::new("models", ANSWER);
    let id = "deepseek/deepseek-chat";
    let available = c.cmd("get_available_models");
    let model = available["data"]["models"]
        .members()
        .find(|m| m["provider"] == "openrouter" && m["id"] == id)
        .unwrap();
    assert!(model["contextWindow"].as_u64().unwrap() > 0);
    assert!(!model.has_key("apiKey"));
    c.send(object! {"type":"set_model",id:"select",provider:"openrouter",modelId:id});
    assert_eq!(&c.until("id", "select")["data"], model);
    c.send(object! {"type":"prompt",message:"hello"});
    c.until("type", "agent_settled");
    let args = fs::read_to_string(c.dir.join("curl-args")).unwrap();
    assert!(args.contains("https://openrouter.ai/api/v1/chat/completions"));
    let messages = c.cmd("get_messages");
    assert_eq!(messages["data"]["messages"][2]["model"], id);
    assert_eq!(messages["data"]["messages"][2]["provider"], "openrouter");
}

#[test]
fn rpc_model_payloads_omit_the_implicit_chat_type_for_models_json() {
    let mut c = Client::launch(
        "custom-chat-type",
        ANSWER,
        |dir| {
            let config = object! {providers:{fixture:{apiKey:"fixture",baseUrl:"http://localhost.invalid",
            models:vec![object!{id:"implicit"},object!{id:"explicit","type":"chat"}]}}};
            fs::write(dir.join("models.json"), config.dump()).unwrap();
        },
        &["--offline", "--model", "fixture/implicit"],
        false,
    );
    let models = c.cmd("get_available_models")["data"]["models"].clone();
    assert_eq!(models.len(), 2);
    assert!(!models[0].has_key("type"));
    assert!(!models[1].has_key("type"));
    assert_eq!(c.cmd("get_state")["data"]["model"], models[0]);
    c.send(object! {"type":"set_model",provider:"fixture",modelId:"explicit",id:"set"});
    assert_eq!(c.until("id", "set")["data"], models[1]);
    assert_eq!(c.cmd("get_state")["data"]["model"], models[1]);
    assert_eq!(c.cmd("cycle_model")["data"]["model"], models[0]);
}

#[test]
fn rpc_thinking_controls_clamp_cycle_and_record_effective_changes() {
    let mut c = Client::new("reasoning", ANSWER);
    c.send(object!{"type":"set_model",id:"plain",provider:"openrouter",modelId:"deepseek/deepseek-chat"});
    assert_eq!(c.until("id", "plain")["success"], true);
    assert_eq!(c.cmd("cycle_thinking_level")["data"], Value::Null);
    c.send(
        object! {"type":"set_model",id:"model",provider:"openrouter",modelId:"aion-labs/aion-3.5"},
    );
    c.until("id", "model");
    assert_eq!(
        c.cmd("get_available_thinking_levels")["data"]["levels"],
        json::array!["low", "high", "max"]
    );
    // The model without thinking did not lose the level: it comes back, clamped.
    assert_eq!(c.cmd("get_state")["data"]["thinkingLevel"], "high");
    c.send(object! {"type":"set_thinking_level",level:"low",id:"lower"});
    assert_eq!(c.next()["level"], "low");
    assert_eq!(c.until("id", "lower")["success"], true);
    c.send(object! {"type":"set_thinking_level",level:"medium",id:"change"});
    assert_eq!(c.next()["level"], "high");
    assert_eq!(c.until("id", "change")["success"], true);
    let entries = c.cmd("get_entries")["data"]["entries"].clone();
    assert_eq!(entries[entries.len() - 1]["thinkingLevel"], "high");
    c.send(object! {"type":"set_thinking_level",level:"high",id:"same"});
    assert_eq!(c.next()["id"], "same");
    assert_eq!(c.cmd("get_entries")["data"]["entries"], entries);
    assert_eq!(c.cmd("cycle_thinking_level")["data"]["level"], "max");
    assert_eq!(c.cmd("cycle_thinking_level")["data"]["level"], "low");
}

#[test]
fn commands_query_uses_enabled_templates_and_manually_invokable_skills() {
    let mut c = Client::configured("commands", ANSWER, |dir| {
        for path in [
            "more/prompts/nested",
            "prompts",
            "skills/private",
            "skills/skip",
            ".pi/prompts",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        fs::write(dir.join("settings.json"),r#"{"prompts":["more/prompts","!*.md","+more/prompts/nested/task.md","+prompts/list.md"],"skills":["!skip"]}"#).unwrap();
        fs::write(
            dir.join("more/prompts/nested/task.md"),
            "---\ndescription: Run a task\n---\nDo $1",
        )
        .unwrap();
        fs::write(
            dir.join("prompts/list.md"),
            format!("{}\nignored", "x".repeat(70)),
        )
        .unwrap();
        fs::write(dir.join("prompts/skip.md"), "skip").unwrap();
        fs::write(dir.join(".pi/prompts/untrusted.md"), "skip").unwrap();
        for name in ["private", "skip"] {
            fs::write(dir.join("skills").join(name).join("SKILL.md"),format!("---\nname: {name}\ndescription: Skill description\ndisable-model-invocation: true\n---\nInstructions")).unwrap();
        }
    });
    let response = c.cmd("get_commands");
    let commands: Vec<_> = response["data"]["commands"]
        .members()
        .filter(|c| c["sourceInfo"]["source"] != "builtin")
        .collect();
    assert_eq!(commands.len(), 3);
    let task = &commands[0];
    assert_eq!(task["name"], "task");
    assert_eq!(task["description"], "Run a task");
    assert_eq!(task["sourceInfo"]["source"], "local");
    assert_eq!(task["sourceInfo"]["scope"], "user");
    assert_eq!(commands[1]["description"], format!("{}...", "x".repeat(60)));
    assert_eq!(commands[1]["sourceInfo"]["source"], "auto");
    assert_eq!(commands[2]["name"], "skill:private");
    assert_eq!(commands[2]["sourceInfo"]["origin"], "top-level");
    c.send(object! {"type":"prompt",message:"/task review"});
    c.until("type", "agent_settled");
    let messages = c.cmd("get_messages");
    assert_eq!(
        messages["data"]["messages"][1]["content"][0]["text"],
        "Do review"
    );
}

#[test]
fn trusted_project_settings_win_command_name_collisions() {
    let mut c = Client::configured("command-precedence", ANSWER, |dir| {
        for path in [
            "prompts",
            ".pi/prompts",
            ".pi/custom",
            ".agents/skills/project-tool",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        fs::write(
            dir.join("settings.json"),
            r#"{"defaultProjectTrust":"always"}"#,
        )
        .unwrap();
        fs::write(dir.join(".pi/settings.json"), r#"{"prompts":["custom"]}"#).unwrap();
        for path in [
            "prompts/demo.md",
            ".pi/prompts/demo.md",
            ".pi/custom/demo.md",
        ] {
            fs::write(dir.join(path), path).unwrap();
        }
        fs::write(
            dir.join(".agents/skills/project-tool/SKILL.md"),
            "---\ndescription: Scoped skill\n---\nRun",
        )
        .unwrap();
    });
    let response = c.cmd("get_commands");
    let commands: Vec<_> = response["data"]["commands"]
        .members()
        .filter(|c| c["sourceInfo"]["source"] != "builtin")
        .collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0]["description"], ".pi/custom/demo.md");
    assert_eq!(commands[0]["sourceInfo"]["scope"], "project");
    assert_eq!(commands[1]["sourceInfo"]["source"], "auto");
    // The test HOME is the project directory, so this is a user .agents skill.
    assert_eq!(commands[1]["sourceInfo"]["scope"], "user");
    let base = std::path::Path::new(commands[1]["sourceInfo"]["baseDir"].as_str().unwrap());
    assert_eq!(
        base.canonicalize().unwrap(),
        c.dir.join(".agents").canonicalize().unwrap()
    );
}

fn exported_session_data(html: &str) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let data = html
        .split_once(r#"<script id="session-data" type="application/json">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    json::parse(&String::from_utf8(STANDARD.decode(data).unwrap()).unwrap()).unwrap()
}

#[test]
fn rpc_html_export_defaults_to_the_current_directory_and_keeps_dotfile_names() {
    let mut c = Client::configured("html-default", ANSWER, |dir| {
        let nested = dir.join("nested");
        let workspace = dir.join("workspace");
        fs::create_dir(&nested).unwrap();
        fs::create_dir(&workspace).unwrap();
        for filename in ["source.jsonl", ".jsonl", "other.JSONL"] {
            let header =
                object! {"type":"session",version:3,id:filename,cwd:workspace.to_str().unwrap()};
            fs::write(nested.join(filename), format!("{header}\n")).unwrap();
        }
    });
    for (filename, expected) in [
        ("source.jsonl", "pi-session-source.html"),
        (".jsonl", "pi-session-.jsonl.html"),
        ("other.JSONL", "pi-session-other.JSONL.html"),
    ] {
        c.send(
            object! {"type":"switch_session",id:"switch",sessionPath:format!("nested/{filename}")},
        );
        assert_eq!(c.until("id", "switch")["success"], true);
        assert_eq!(c.cmd("export_html")["data"]["path"], expected);
        let html = fs::read_to_string(c.dir.join(expected)).unwrap();
        let data = exported_session_data(&html);
        assert_eq!(data["header"]["id"], filename);
        assert!(!c.dir.join("nested").join(expected).exists());
        assert!(!c.dir.join("workspace").join(expected).exists());

        c.send(object! {"type":"export_html",id:"empty-path",outputPath:""});
        assert_eq!(c.until("id", "empty-path")["data"]["path"], expected);
    }
}

#[test]
fn rpc_html_export_follows_existing_and_dangling_destination_symlinks() {
    use std::os::unix::fs::symlink;
    let mut c = Client::configured("html-symlink", ANSWER, |dir| {
        let nested = dir.join("nested");
        fs::create_dir(&nested).unwrap();
        let header = object! {"type":"session",version:3,id:"source",cwd:dir.to_str().unwrap()};
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            format!("{header}\n"),
        )
        .unwrap();
        fs::write(
            nested.join("existing.html"),
            // An earlier export of this session: {"header":{"type":"session","id":"source"}}
            r#"<script id="session-data" type="application/json">eyJoZWFkZXIiOnsidHlwZSI6InNlc3Npb24iLCJpZCI6InNvdXJjZSJ9fQ==</script>"#,
        )
        .unwrap();
        symlink("nested/existing.html", dir.join("existing-link.html")).unwrap();
        symlink("nested/new.html", dir.join("first-link.html")).unwrap();
        symlink("first-link.html", dir.join("dangling-link.html")).unwrap();
        symlink(
            "fixture-sessions/source.jsonl",
            dir.join("source-link.html"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",id:"switch",sessionPath:"fixture-sessions/source.jsonl"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    for (link, target) in [
        ("existing-link.html", "nested/existing.html"),
        ("dangling-link.html", "nested/new.html"),
    ] {
        c.send(object! {"type":"export_html",id:"export",outputPath:link});
        let export = c.until("id", "export");
        assert_eq!(export["success"], true, "{export}");
        assert_eq!(export["data"]["path"], link);
        assert!(fs::symlink_metadata(c.dir.join(link)).unwrap().is_symlink());
        let html = fs::read_to_string(c.dir.join(target)).unwrap();
        assert_eq!(exported_session_data(&html)["header"]["id"], "source");
    }
    assert!(
        fs::symlink_metadata(c.dir.join("first-link.html"))
            .unwrap()
            .is_symlink()
    );
    let source = fs::read(c.dir.join("fixture-sessions/source.jsonl")).unwrap();
    c.send(object! {"type":"export_html",id:"source",outputPath:"source-link.html"});
    assert_eq!(c.until("id", "source")["success"], false);
    assert_eq!(
        fs::read(c.dir.join("fixture-sessions/source.jsonl")).unwrap(),
        source
    );
}

#[test]
fn exporting_active_rpc_session_includes_live_agent_context() {
    let mut c = Client::configured("export-runtime", ANSWER, |dir| {
        fs::write(dir.join("settings.json"), r#"{"theme":"light"}"#).unwrap();
    });
    assert_eq!(c.cmd("export_html")["success"], false);
    let path = c.dir.join("existing.jsonl");
    fs::write(
        &path,
        r#"{"type":"session","version":3,"id":"disk","cwd":"/tmp"}
"#,
    )
    .unwrap();
    c.send(
        object! {"type":"switch_session",id:"switch",sessionPath:path.to_string_lossy().as_ref()},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"prompt",message:"hello"});
    c.until("type", "agent_settled");
    c.send(object! {"type":"export_html",id:"result",outputPath:"rpc.html"});
    assert_eq!(c.until("id", "result")["data"]["path"], "rpc.html");
    let html = fs::read_to_string(c.dir.join("rpc.html")).unwrap();
    assert!(html.contains("--exportPageBg: #efeeee;"));
    let decoded = exported_session_data(&html);
    assert_eq!(decoded["header"]["id"], "disk");
    assert!(!decoded["systemPrompt"].as_str().unwrap().is_empty());
    assert!(decoded["tools"].members().any(|t| t["name"] == "read"));
    assert_eq!(
        decoded["entries"].members().last().unwrap()["message"]["role"],
        "assistant"
    );
}

#[test]
fn rpc_html_export_preserves_custom_tool_renderers() {
    let mut c = Client::configured("export-custom-tool", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/custom.ts"),
            r#"export default pi => pi.registerTool({
                name: "customtool", label: "Custom Tool", description: "Render demo",
                parameters: {type:"object",properties:{}}, execute: async () => ({content:[]}),
                renderCall: (_, theme) => ({render: () => [theme.fg("success", "call <safe>")]}),
                renderResult: (_, opts, theme, ctx) => ({render: () => [
                    "", opts.expanded ? "expanded " + ctx.args.name : "collapsed", "",
                ]}),
            });"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",version:3,id:"demo",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"call",parentId:Value::Null,message:{
                role:"assistant",content:[{"type":"toolCall",id:"tool-id",name:"customtool",arguments:{name:"example"}}],
                stopReason:"toolUse"
            }},
            object! {"type":"message",id:"result",parentId:"call",message:{
                role:"toolResult",toolCallId:"tool-id",toolName:"customtool",
                content:[{"type":"text",text:"raw"}],isError:false
            }},
        ];
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    });
    let path = c.dir.join("fixture-sessions/source.jsonl");
    c.send(object! {"type":"switch_session",id:"switch",sessionPath:path.to_str().unwrap()});
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"export_html",id:"export",outputPath:"tool.html"});
    assert_eq!(c.until("id", "export")["success"], true);
    let html = fs::read_to_string(c.dir.join("tool.html")).unwrap();
    let data = exported_session_data(&html);
    let rendered = &data["renderedTools"]["tool-id"];
    let call = rendered["callHtml"].as_str().unwrap();
    assert!(call.contains("color:"), "{call}");
    assert!(call.contains("call &lt;safe&gt;"), "{call}");
    assert_eq!(
        rendered["resultHtmlCollapsed"],
        r#"<div class="ansi-line">collapsed</div>"#
    );
    assert_eq!(
        rendered["resultHtmlExpanded"],
        r#"<div class="ansi-line">expanded example</div>"#
    );
}

#[test]
fn scoped_models_control_startup_and_cycle_without_hiding_the_rpc_catalog() {
    let setup = |dir: &std::path::Path| {
        let models = ["a", "b", "c"].map(|id| object! {id:id,reasoning:true});
        fs::write(dir.join("models.json"), object!{providers:object!{local:object!{apiKey:"fixture",baseUrl:"http://localhost.invalid",models:models.to_vec()}}}.dump()).unwrap();
        fs::write(dir.join("settings.json"), object!{defaultProvider:"local",defaultModel:"b",enabledModels:vec!["local/b:low","local/c:high"]}.dump()).unwrap();
    };
    let mut saved = Client::configured("scope-settings", ANSWER, setup);
    let state = saved.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "b");
    assert_eq!(state["data"]["thinkingLevel"], "low");
    let cycle = saved.cmd("cycle_model");
    assert_eq!(cycle["data"]["isScoped"], true);
    assert_eq!(cycle["data"]["model"]["id"], "c");
    assert_eq!(cycle["data"]["thinkingLevel"], "high");
    assert_eq!(saved.cmd("cycle_model")["data"]["model"]["id"], "b");
    assert!(
        saved.cmd("get_available_models")["data"]["models"]
            .members()
            .any(|m| m["id"] == "a")
    );
    let mut cli = Client::with_args(
        "scope-cli",
        ANSWER,
        setup,
        &[
            "--models",
            "local/c:high,local/a:low",
            "--thinking",
            "minimal",
        ],
    );
    let state = cli.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "c");
    assert_eq!(state["data"]["thinkingLevel"], "minimal");
    let next = cli.cmd("cycle_model");
    assert_eq!(next["data"]["model"]["id"], "a");
    assert_eq!(next["data"]["thinkingLevel"], "low");
}

#[test]
fn retries_transient_errors_without_resending_partial_assistant_messages() {
    let mut c = Client::configured(
        "retry-success",
        r#"
if [ -e failed ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]}'
else
    touch failed
    printf 'data: {"choices":[{"delta":{"content":"interrupted text"}}]}\n\ndata: {"error":{"message":"503 service unavailable"}}\n\n'
fi
"#,
        |dir| {
            fs::write(
                dir.join("settings.json"),
                r#"{"retry":{"baseDelayMs":1,"maxRetries":2}}"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"retry once"});
    c.until("type", "agent_start");
    let failed = c.until("type", "agent_end");
    assert_eq!(failed["willRetry"], true);
    assert_eq!(
        failed["messages"].members().last().unwrap()["stopReason"],
        "error"
    );
    let start = c.until("type", "auto_retry_start");
    assert_eq!(start["maxAttempts"], 2);
    assert_eq!(start["delayMs"], 1);
    assert_eq!(start["attempt"], 1);
    c.until("type", "agent_start");
    let end = c.until("type", "auto_retry_end");
    assert_eq!(end["success"], true);
    let recovered = c.until("type", "agent_end");
    assert_eq!(recovered["willRetry"], false);
    assert_eq!(recovered["messages"].len(), 1);
    assert_eq!(recovered["messages"][0]["content"][0]["text"], "recovered");
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert_eq!(request.matches("retry once").count(), 1);
    assert!(!request.contains("interrupted text"));
    let entries = c.cmd("get_entries");
    assert!(
        entries["data"]["entries"]
            .members()
            .any(|e| e["type"] == "context_edit" && e["replacement"].is_null())
    );
}

#[test]
fn abort_retry_interrupts_backoff_and_leaves_the_session_usable() {
    let mut c = Client::configured(
        "cancel-retry",
        "printf 'data: %s\\n\\n' '{\"error\":{\"message\":\"rate limited\"}}'",
        |dir| {
            fs::write(
                dir.join("settings.json"),
                r#"{"retry":{"baseDelayMs":60000}}"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"question"});
    assert_eq!(c.until("type", "agent_end")["willRetry"], true);
    c.until("type", "auto_retry_start");
    let edit = c.until("type", "entry_appended")["entry"].clone();
    let raw = c.cmd("get_entries")["data"]["entries"].clone();
    assert_eq!(raw.members().last().unwrap(), &edit);
    assert_eq!(edit["type"], "context_edit");
    assert!(
        raw.members()
            .any(|e| e["id"] == edit["targetId"] && e["message"]["stopReason"] == "error")
    );
    let projected = c.cmd("get_messages")["data"]["messages"].clone();
    assert!(projected.members().any(|m| m["role"] == "user"));
    assert!(!projected.members().any(|m| m["stopReason"] == "error"));
    assert!(c.cmd("get_last_assistant_text")["data"]["text"].is_null());
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    c.send(object! {"type":"abort_retry",id:"cancel"});
    assert_eq!(c.until_before("id", "cancel", deadline)["success"], true);
    let end = c.until_before("type", "auto_retry_end", deadline);
    assert_eq!(end["success"], false);
    assert_eq!(end["finalError"], "Retry cancelled");
    loop {
        let event = c.next();
        if event["type"] == "agent_settled" {
            break;
        }
        assert!(!matches!(
            event["type"].as_str(),
            Some("agent_start" | "agent_end")
        ));
    }
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], false);
}

#[test]
fn toggling_auto_retry_during_streaming_persists_for_the_next_process() {
    let mut client = Client::configured(
        "retry-toggle",
        r#"
echo attempt >> calls
printf 'data: {"choices":[{"delta":{"content":"working"}}]}\n\n'
while [ ! -f proceed ]; do sleep 0.02; done
printf 'data: {"error":{"message":"503 unavailable"}}\n\n'
"#,
        |dir| {
            fs::write(
                dir.join("settings.json"),
                r#"{"retry":{"maxRetries":1,"baseDelayMs":0},"other":"keep"}"#,
            )
            .unwrap();
        },
    );
    let setting = |c: &mut Client, enabled: bool| {
        c.send(object! {"type":"set_auto_retry",id:"toggle",enabled:enabled});
        c.until("id", "toggle")
    };
    client.send(object! {"type":"prompt",message:"first"});
    client.until("type", "message_update");
    let response = setting(&mut client, false);
    assert_eq!(response["success"], true);
    assert!(!response.has_key("data"));
    fs::write(client.dir.join("proceed"), []).unwrap();
    client.until("type", "agent_settled");
    let attempts = || {
        fs::read_to_string(client.dir.join("calls"))
            .unwrap()
            .lines()
            .count()
    };
    assert_eq!(attempts(), 1);
    let persisted =
        json::parse(&fs::read_to_string(client.dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(persisted["retry"]["enabled"], false);
    assert_eq!(persisted["retry"]["maxRetries"], 1);
    assert_eq!(persisted["other"], "keep");

    let fresh = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["-p", "--no-session", "after restart"])
        .env("PI_CODING_AGENT_DIR", &client.dir)
        .env("OPENROUTER_API_KEY", "fixture")
        .env("PATH", format!("{}:/usr/bin:/bin", client.dir.display()))
        .current_dir(&client.dir)
        .output()
        .unwrap();
    assert!(!fresh.status.success());
    assert_eq!(attempts(), 2);
    assert_eq!(setting(&mut client, true)["success"], true);
    client.send(object! {"type":"prompt",message:"enabled"});
    client.until("type", "auto_retry_start");
    client.until("type", "agent_settled");
    assert_eq!(
        fs::read_to_string(client.dir.join("calls"))
            .unwrap()
            .lines()
            .count(),
        4
    );
}

#[test]
fn failed_retry_settings_write_preserves_existing_configuration() {
    let mut c = Client::new("retry-invalid", ANSWER);
    c.cmd("get_state");
    let settings = c.dir.join("settings.json");
    fs::write(&settings, "damaged json").unwrap();
    c.send(object! {"type":"set_auto_retry",enabled:false,id:"save"});
    assert_eq!(c.until("id", "save")["success"], false);
    assert_eq!(fs::read_to_string(settings).unwrap(), "damaged json");
}

#[test]
fn rpc_queue_modes_load_from_settings_and_persist_across_session_changes() {
    let mut c = Client::configured("queue-settings", ANSWER, |dir| {
        fs::write(
            dir.join("settings.json"),
            r#"{"steeringMode":"all","retry":{"maxRetries":7}}"#,
        )
        .unwrap();
    });
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["steeringMode"], "all");
    assert_eq!(state["data"]["followUpMode"], "one-at-a-time");
    for (kind, mode) in [
        ("set_steering_mode", "one-at-a-time"),
        ("set_follow_up_mode", "all"),
    ] {
        c.send(object! {"type":kind,mode:mode,id:"update"});
        assert_eq!(c.until("id", "update")["success"], true);
    }
    assert_eq!(c.cmd("new_session")["success"], true);
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["steeringMode"], "one-at-a-time");
    assert_eq!(state["data"]["followUpMode"], "all");
    let persisted = json::parse(&fs::read_to_string(c.dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(persisted["steeringMode"], "one-at-a-time");
    assert_eq!(persisted["followUpMode"], "all");
    assert_eq!(persisted["retry"]["maxRetries"], 7);
}

#[test]
fn rpc_bash_completed_during_prompt_preflight_is_in_the_first_request() {
    let mut c = Client::configured("bash-during-preflight", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/preflight.ts"),
            r#"export default pi => pi.on("before_agent_start", async (_, ctx) => {
 await ctx.ui.input("Pause preflight");
});"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"prompt",message:"inspect the shell result",id:"prompt"});
    let dialog = c.until("method", "input");
    assert_eq!(dialog["title"], "Pause preflight");
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], false);
    c.send(object! {"type":"bash",command:"printf shell-preflight",id:"shell"});
    assert_eq!(c.until("command", "bash")["success"], true);
    let history = c.cmd("get_messages");
    let shell = history["data"]["messages"].members().last().unwrap();
    assert_eq!(shell["role"], "bashExecution");
    assert_eq!(shell["output"], "shell-preflight");
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"continue"});
    assert_eq!(c.until("id", "prompt")["data"]["disposition"], "started");
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(request.contains("shell-preflight"));
    let history = c.cmd("get_messages");
    assert_eq!(
        history["data"]["messages"]
            .members()
            .filter(|message| message["role"] == "bashExecution")
            .count(),
        1
    );
}

#[test]
fn rpc_bash_is_visible_while_agent_settled_extension_waits() {
    let mut c = Client::configured("bash-during-settlement", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/settled.ts"),
            r#"export default pi => {
 let paused = false;
 pi.on("agent_settled", async (_, ctx) => {
   if (paused) return;
   paused = true;
   await ctx.ui.input("Pause settlement");
 });
};"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"prompt",id:"first",message:"first prompt"});
    assert_eq!(c.until("id", "first")["success"], true);
    let dialog = c.until("method", "input");
    assert_eq!(dialog["title"], "Pause settlement");
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], false);
    c.send(object! {"type":"bash",id:"shell",command:"printf shell-settlement"});
    assert_eq!(c.until("command", "bash")["success"], true);
    let history = c.cmd("get_messages");
    let shell = history["data"]["messages"].members().last().unwrap();
    assert_eq!(shell["role"], "bashExecution");
    assert_eq!(shell["output"], "shell-settlement");
    let first = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(!first.contains("shell-settlement"));

    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"continue"});
    c.until("type", "agent_settled");
    c.send(object! {"type":"prompt",id:"next",message:"next prompt"});
    assert_eq!(c.until("id", "next")["success"], true);
    c.until("type", "agent_settled");
    let next = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(next.contains("shell-settlement"));
}

#[test]
fn rpc_bash_records_history_while_manual_compaction_waits() {
    let mut c = Client::configured("bash-during-compaction", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",id:"fixture",version:3,cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"old",parentId:Value::Null,message:{role:"user",content:"old question"}},
            object! {"type":"message",id:"kept",parentId:"old",message:{role:"user",content:"keep this"}},
        ];
        let mut session = fs::File::create(dir.join("fixture-sessions/source.jsonl")).unwrap();
        for entry in entries {
            writeln!(session, "{}", entry.dump()).unwrap();
        }
        fs::write(
            dir.join("extensions/compact.ts"),
            r#"export default pi => pi.on("session_before_compact", async (_, ctx) => {
 await ctx.ui.confirm("Pause", "Keep compaction running");
 return {cancel: true};
});"#,
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"compact",id:"compact"});
    let dialog = c.until("method", "confirm");
    c.send(object! {"type":"bash",command:"printf shell-output-during-compaction"});
    assert_eq!(c.until("command", "bash")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["isCompacting"], true);
    let history = c.cmd("get_messages");
    let shell = history["data"]["messages"].members().last().unwrap();
    assert_eq!(shell["role"], "bashExecution");
    assert_eq!(shell["output"], "shell-output-during-compaction");
    let on_disk = fs::read_to_string(c.dir.join("fixture-sessions/source.jsonl")).unwrap();
    assert_eq!(
        json::parse(on_disk.lines().last().unwrap()).unwrap()["message"],
        *shell
    );
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),confirmed:true});
    assert_eq!(c.until("id", "compact")["error"], "Compaction cancelled");
    assert_eq!(c.cmd("get_messages")["data"], history["data"]);
    c.send(object! {"type":"prompt",message:"continue"});
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(request.contains("shell-output-during-compaction"));
}

#[test]
fn rpc_tree_reads_do_not_move_the_leaf_while_manual_compaction_waits() {
    // #9178 projection: while compaction is busy, tree reads must not change
    // the active leaf, and cancelling the compaction leaves no checkpoint.
    let mut c = Client::configured("tree-during-compaction", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",id:"fixture",version:3,cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"old",parentId:Value::Null,message:{role:"user",content:"old question"}},
            object! {"type":"message",id:"kept",parentId:"old",message:{role:"user",content:"keep this"}},
        ];
        let mut session = fs::File::create(dir.join("fixture-sessions/source.jsonl")).unwrap();
        for entry in entries {
            writeln!(session, "{}", entry.dump()).unwrap();
        }
        fs::write(
            dir.join("extensions/compact.ts"),
            r#"export default pi => pi.on("session_before_compact", async (_, ctx) => {
 await ctx.ui.confirm("Pause", "Keep compaction running");
 return {cancel: true};
});"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"});
    assert_eq!(c.until("id", "switch")["success"], true);
    let leaf_before = c.cmd("get_entries")["data"]["leafId"].clone();
    c.send(object! {"type":"compact",id:"compact"});
    let dialog = c.until("method", "confirm");
    assert_eq!(c.cmd("get_state")["data"]["isCompacting"], true);
    let tree = c.cmd("get_tree");
    assert_eq!(tree["success"], true);
    assert!(tree["data"]["tree"].dump().contains("keep this"));
    assert_eq!(c.cmd("get_entries")["data"]["leafId"], leaf_before);
    // A fork requested while busy queues behind the compaction (Pi does not
    // cancel the compaction); it runs once the compaction settles.
    c.send(object! {"type":"fork",entryId:"kept",id:"fork"});
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),confirmed:true});
    assert_eq!(c.until("id", "compact")["error"], "Compaction cancelled");
    let fork = c.until("id", "fork");
    assert_eq!(fork["success"], true);
    assert_eq!(fork["data"]["text"], "keep this");
    assert_eq!(c.cmd("get_state")["data"]["isCompacting"], false);
    assert!(c.cmd("get_entries")["data"]["entries"]
        .members()
        .all(|e| e["type"] != "compaction"));
}

#[test]
fn second_rpc_compaction_cancels_and_replaces_running_compaction() {
    let mut c = Client::configured("replace-compaction", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",id:"fixture",version:3,cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"old",parentId:Value::Null,message:{role:"user",content:"old question"}},
            object! {"type":"message",id:"kept",parentId:"old",message:{role:"user",content:"keep this"}},
        ];
        let mut session = fs::File::create(dir.join("fixture-sessions/source.jsonl")).unwrap();
        for entry in entries {
            writeln!(session, "{}", entry.dump()).unwrap();
        }
        fs::write(
            dir.join("extensions/compact.ts"),
            r#"export default pi => pi.on("session_before_compact", async (event, ctx) => {
 if (!await ctx.ui.confirm(event.customInstructions, "Continue?", {signal: event.signal})) {
   return {cancel: true};
 }
 const {firstKeptEntryId, tokensBefore} = event.preparation;
 return {compaction: {summary: "Replacement checkpoint", firstKeptEntryId, tokensBefore}};
});"#,
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"compact",customInstructions:"first",id:"first"});
    assert_eq!(c.until("method", "confirm")["title"], "first");
    c.send(object! {"type":"compact",customInstructions:"replacement",id:"replacement"});
    assert_eq!(c.until("type", "compaction_end")["aborted"], true);
    c.until("type", "compaction_start");
    let (mut cancelled, mut confirmed) = (false, false);
    while !cancelled || !confirmed {
        let event = c.next();
        if event["id"] == "first" {
            assert_eq!(event["error"], "Compaction cancelled");
            cancelled = true;
        }
        if event["method"] == "confirm" {
            assert_eq!(event["title"], "replacement");
            c.send(object! {"type":"extension_ui_response",id:event["id"].clone(),confirmed:true});
            confirmed = true;
        }
    }
    let replacement = c.until("id", "replacement");
    assert_eq!(replacement["success"], true);
    assert_eq!(replacement["data"]["summary"], "Replacement checkpoint");
    assert_eq!(
        c.cmd("get_entries")["data"]["entries"]
            .members()
            .filter(|entry| entry["type"] == "compaction")
            .count(),
        1
    );
}

#[test]
fn rpc_compaction_hooks_cancel_or_supply_a_persisted_checkpoint_without_model_io() {
    let mut c = Client::configured("hook-checkpoint", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1,"reserveTokens":64}}"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",id:"fixture",version:3,cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"old",parentId:Value::Null,message:{role:"user",content:"old question"}},
            object! {"type":"message",id:"reply",parentId:"old",message:{role:"assistant",content:[{type:"text",text:"old answer"}],stopReason:"stop"}},
            object! {"type":"message",id:"kept",parentId:"reply",message:{role:"user",content:"keep this"}},
        ];
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        fs::write(dir.join("extensions/compact.ts"),r#"
import {appendFileSync} from "node:fs";
export default pi=>{
 pi.on("session_before_compact",async(e,ctx)=>{
    const p=e.preparation;
    if(!(e.signal instanceof AbortSignal) || !(p.fileOps.read instanceof Set) || !(p.fileOps.written instanceof Set) || !(p.fileOps.edited instanceof Set))throw Error("Missing compaction interfaces");
    if(!await ctx.ui.confirm(e.reason+":"+e.customInstructions,p.messagesToSummarize.map(m=>m.role).join(",")+":"+p.firstKeptEntryId+":"+p.settings.keepRecentTokens))return {cancel:true};
    return {compaction:{summary:"extension checkpoint",firstKeptEntryId:p.firstKeptEntryId,tokensBefore:p.tokensBefore,details:{source:"hook"}}};
 });
 pi.on("session_compact",async(e,ctx)=>{await ctx.ui.input(e.compactionEntry.summary,[e.fromExtension,e.compactionEntry.fromHook,e.reason,e.willRetry].join(","));});
 pi.on("session_compact_failed",e=>appendFileSync("failed",JSON.stringify(e)+"\n"));
};"#).unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    let initial = c.cmd("get_entries")["data"]["entries"].clone();
    for confirm in [false, true] {
        c.send(object! {"type":"compact",customInstructions:"focus",id:"compact"});
        let question = c.until("method", "confirm");
        assert_eq!(question["title"], "manual:focus");
        assert_eq!(question["message"], "user,assistant:kept:1");
        assert_eq!(c.cmd("get_state")["data"]["isCompacting"], true);
        c.send(
            object! {"type":"extension_ui_response",id:question["id"].clone(),confirmed:confirm},
        );
        if confirm {
            let after = c.until("method", "input");
            assert_eq!(after["title"], "extension checkpoint");
            assert_eq!(after["placeholder"], "true,true,manual,false");
            let history = c.cmd("get_entries");
            let checkpoint = history["data"]["entries"].members().last().unwrap();
            assert_eq!(checkpoint["fromHook"], true);
            assert_eq!(checkpoint["details"]["source"], "hook");
            assert_eq!(
                c.cmd("get_messages")["data"]["messages"][0]["role"],
                "compactionSummary"
            );
            c.send(object! {"type":"extension_ui_response",id:after["id"].clone(),value:"ok"});
        }
        let end = c.until("type", "compaction_end");
        assert_eq!(end["aborted"], !confirm);
        let response = c.until("id", "compact");
        assert_eq!(response["success"], confirm);
        if !confirm {
            assert_eq!(response["error"], "Compaction cancelled");
            assert_eq!(c.cmd("get_entries")["data"]["entries"], initial);
            let failed =
                json::parse(fs::read_to_string(c.dir.join("failed")).unwrap().trim()).unwrap();
            assert_eq!(failed["aborted"], true);
            assert!(!failed.has_key("errorMessage"));
        } else {
            assert_eq!(response["data"]["summary"], "extension checkpoint");
        }
    }
    assert!(!c.dir.join("request").exists());
    assert!(
        fs::read_to_string(c.dir.join("fixture-sessions/source.jsonl"))
            .unwrap()
            .contains("extension checkpoint")
    );
}

#[test]
fn rpc_virtual_model_limits_follow_projected_session_history() {
    let mut c = Client::configured("virtual-projected-context", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/router.ts"),
            r#"export default pi => pi.registerVirtualModel({
                provider:"router", id:"auto", name:"Fixture router", thinkingLevels:["low","high"],
                route: async () => { throw Error("The stats query should never need to route"); }
            });"#,
        )
        .unwrap();
        fs::write(
            dir.join("models.json"),
            object! {providers:{fixture:{api:"openai-completions",apiKey:"fixture",
            baseUrl:"http://127.0.0.1:1/v1",models:[{id:"physical",contextWindow:4096}]}}}
            .dump(),
        )
        .unwrap();
        let entries = [
            object! {"type":"session",version:3,id:"virtual-source",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"old",parentId:Value::Null,message:{
                role:"assistant",content:[{"type":"text",text:"old routed answer"}],
                provider:"fixture",model:"physical",api:"openai-completions",stopReason:"stop",
                usage:{input:20,output:10,cacheRead:0,cacheWrite:0,totalTokens:30}
            }},
            object! {"type":"message",id:"recent",parentId:"old",message:{role:"user",content:"recent question"}},
            object! {"type":"compaction",id:"summary",parentId:"recent",firstKeptEntryId:"recent",
            summary:"older part summarized",tokensBefore:30},
        ];
        for (name, count) in [
            ("fixture-sessions/full.jsonl", 3),
            ("fixture-sessions/compacted.jsonl", 4),
        ] {
            fs::write(
                dir.join(name),
                entries[..count]
                    .iter()
                    .map(Value::dump)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
        }
    });
    for name in [
        "fixture-sessions/full.jsonl",
        "fixture-sessions/compacted.jsonl",
    ] {
        c.send(object! {"type":"switch_session",sessionPath:name,id:"switch"});
        assert_eq!(c.until("id", "switch")["success"], true);
        c.send(object! {"type":"set_model",provider:"router",modelId:"auto",id:"router"});
        assert_eq!(c.until("id", "router")["success"], true);
        let stats = c.cmd("get_session_stats");
        assert_eq!(stats["data"]["tokens"]["total"], 30);
        if name == "fixture-sessions/full.jsonl" {
            assert_eq!(stats["data"]["contextUsage"]["contextWindow"], 4096);
        } else {
            assert!(!stats["data"].has_key("contextUsage"), "{stats}");
        }
    }
}

#[test]
fn manual_compaction_persists_only_complete_summaries_and_keeps_recent_messages() {
    let mut c = Client::configured(
        "manual-compaction",
        r#"
if [ -f truncate ]; then
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"length","delta":{"content":"partial summary"}}]}'
else
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"stop","delta":{"content":"checkpoint answer"}}],"usage":{"prompt_tokens":11,"completion_tokens":3}}'
fi"#,
        |dir| {
            fs::write(
                dir.join("settings.json"),
                r#"{"compaction":{"keepRecentTokens":4,"reserveTokens":100}}"#,
            )
            .unwrap();
            let entries = [
                object! {"type":"session",version:3,id:"compact-test",cwd:dir.to_str().unwrap()},
                object! {"type":"message",id:"a",parentId:Value::Null,message:object!{role:"user",content:"old hidden detail"}},
                object! {"type":"message",id:"b",parentId:"a",message:object!{role:"assistant",content:"older response",stopReason:"stop",usage:object!{input:900,output:100,totalTokens:1000}}},
                object! {"type":"message",id:"sibling",parentId:"a",message:object!{role:"assistant",content:"other branch",usage:object!{input:800}}},
                object! {"type":"context_edit",id:"edit",parentId:"b",targetId:"a",replacement:object!{content:"old hidden detail"}},
                object! {"type":"message",id:"shell",parentId:"edit",message:object!{role:"bashExecution",command:"pwd",output:"/work"}},
                object! {"type":"message",id:"c",parentId:"shell",message:object!{role:"user",content:"retained recent question"}},
            ];
            fs::write(
                dir.join("fixture-sessions/source.jsonl"),
                entries
                    .iter()
                    .map(Value::dump)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
        },
    );
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    let stats = c.cmd("get_session_stats");
    assert_eq!(stats["data"]["tokens"]["total"], 1800);
    assert_eq!(stats["data"]["contextUsage"]["tokens"], 17);
    let before = fs::read(c.dir.join("fixture-sessions/source.jsonl")).unwrap();
    fs::write(c.dir.join("truncate"), []).unwrap();
    c.send(object! {"type":"compact",id:"truncated"});
    assert!(
        c.until("id", "truncated")["error"]
            .as_str()
            .unwrap()
            .contains("token cap")
    );
    assert_eq!(
        fs::read(c.dir.join("fixture-sessions/source.jsonl")).unwrap(),
        before
    );
    fs::remove_file(c.dir.join("truncate")).unwrap();
    c.send(object! {"type":"compact",id:"compact",customInstructions:"focus on outcomes"});
    c.until("type", "compaction_start");
    assert_eq!(c.until("type", "compaction_end")["aborted"], false);
    let result = c.until("id", "compact");
    assert_eq!(result["success"], true);
    assert_eq!(result["data"]["summary"], "checkpoint answer");
    assert_eq!(result["data"]["firstKeptEntryId"], "c");
    assert_eq!(result["data"]["usage"]["totalTokens"], 14);
    assert_eq!(result["data"]["tokensBefore"], 17);
    assert_eq!(result["data"]["estimatedTokensAfter"], 11);
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(request.contains("old hidden detail") && request.contains("focus on outcomes"));
    assert!(!request.contains("retained recent question"));
    assert!(!request.contains("x-session-id:"));
    assert_eq!(c.cmd("compact")["error"], "Already compacted");
    let context = c.cmd("get_session_stats")["data"]["contextUsage"].clone();
    assert!(context["contextWindow"].as_u64().unwrap() > 0);
    assert!(context["percent"].is_null() && context["tokens"].is_null());
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"again"},
    );
    assert_eq!(c.until("id", "again")["success"], true);
    c.send(object! {"type":"prompt",message:"continue"});
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(request.contains("checkpoint answer") && request.contains("retained recent question"));
    assert!(!request.contains("old hidden detail"));
}

#[test]
fn split_turn_compaction_keeps_call_results_with_the_call_and_combines_summary_usage() {
    let mut c = Client::configured(
        "split-compaction",
        r#"
cp request "summary-$(wc -l < calls | tr -d ' ')"
echo call >> calls
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"summary text"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}'
"#,
        |dir| {
            fs::write(dir.join("calls"), "").unwrap();
            fs::write(
                dir.join("settings.json"),
                r#"{"compaction":{"keepRecentTokens":1}}"#,
            )
            .unwrap();
            let entries = [
                object! {"type":"session",version:3,id:"split",cwd:dir.to_str().unwrap()},
                object! {"type":"message",id:"a",message:object!{role:"user",content:"old task"}},
                object! {"type":"message",id:"b",parentId:"a",message:object!{role:"user",content:"current task"}},
                object! {"type":"message",id:"c",parentId:"b",message:object!{role:"assistant",content:json::array![object!{"type":"toolCall",id:"read-1",name:"read",arguments:object!{path:"notes.txt"}}]}},
                object! {"type":"message",id:"d",parentId:"c",message:object!{role:"toolResult",toolName:"read",toolCallId:"read-1",content:"contents"}},
            ];
            fs::write(
                dir.join("fixture-sessions/split.jsonl"),
                entries
                    .iter()
                    .map(Value::dump)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
        },
    );
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/split.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    let response = c.cmd("compact");
    assert_eq!(response["success"], true, "{response}");
    let data = &response["data"];
    assert_eq!(data["firstKeptEntryId"], "c");
    assert!(
        data["summary"]
            .as_str()
            .unwrap()
            .contains("Turn Context (split turn)")
    );
    assert_eq!(data["usage"]["totalTokens"], 12);
    assert!(
        fs::read_to_string(c.dir.join("summary-0"))
            .unwrap()
            .contains("old task")
    );
    let prefix = fs::read_to_string(c.dir.join("summary-1")).unwrap();
    assert!(prefix.contains("current task") && !prefix.contains("old task"));
}

// Upstream findProjectedCutPoint moves the boundary back over a label entry
// (compaction.test.ts; regression #8989 for firstKeptEntryId on the label).
#[test]
fn compaction_boundary_moves_back_over_label_using_captured_requests() {
    let mut c = Client::configured(
        "label-boundary-compaction",
        r#"
cp request "summary-$(wc -l < calls | tr -d ' ')"
echo call >> calls
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"summary text"},"finish_reason":"stop"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}'
"#,
        |dir| {
            fs::write(dir.join("calls"), "").unwrap();
            fs::write(
                dir.join("settings.json"),
                r#"{"compaction":{"keepRecentTokens":5,"reserveTokens":100}}"#,
            )
            .unwrap();
            let entries = [
                object! {"type":"session",version:3,id:"label-boundary",cwd:dir.to_str().unwrap()},
                object! {"type":"message",id:"a",parentId:Value::Null,message:object!{role:"user",content:"old request"}},
                object! {"type":"message",id:"b",parentId:"a",message:object!{role:"assistant",content:"old answer",stopReason:"stop"}},
                object! {"type":"label",id:"label1",parentId:"b",targetId:"a",label:"checkpoint"},
                object! {"type":"message",id:"c",parentId:"label1",message:object!{role:"user",content:"kept request"}},
                object! {"type":"message",id:"d",parentId:"c",message:object!{role:"assistant",content:"kept answer",stopReason:"stop"}},
            ];
            fs::write(
                dir.join("fixture-sessions/label.jsonl"),
                entries
                    .iter()
                    .map(Value::dump)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
        },
    );
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/label.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    let response = c.cmd("compact");
    assert_eq!(response["success"], true, "{response}");
    let data = &response["data"];
    assert_eq!(data["firstKeptEntryId"], "label1");
    assert!(
        data["summary"]
            .as_str()
            .unwrap()
            .contains("Turn Context (split turn)"),
        "{data}"
    );
    let summary_request = fs::read_to_string(c.dir.join("summary-0")).unwrap();
    assert!(summary_request.contains("old request"), "{summary_request}");
    assert!(summary_request.contains("old answer"), "{summary_request}");
    assert!(
        !summary_request.contains("kept request"),
        "{summary_request}"
    );
    c.send(object! {"type":"prompt",message:"continue"});
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(request.contains("summary text"), "{request}");
    assert!(request.contains("kept request"), "{request}");
    assert!(!request.contains("old request"), "{request}");
}

#[test]
fn rpc_prompt_runs_while_extension_navigation_holds_branch_summary() {
    let mut c = Client::configured(
        "navigation-prompt",
        r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request.part && mv summary-request.part summary-request
    while [ ! -f finish-summary ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"FIXTURE-SUMMARY"},"finish_reason":"stop"}],"usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}'
else
    cp request prompt-request.part && mv prompt-request.part prompt-request
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":2,"completion_tokens":1}}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/jump.ts"),
                r#"export default pi => {
 pi.registerCommand("jump", {handler: async (args, ctx) => {
   try {
     const result = await ctx.navigateTree(args, {summarize: true});
     ctx.ui.notify("JUMP " + JSON.stringify(result), "info");
   } catch (error) {
     ctx.ui.notify("JUMP-ERROR " + error.message, "error");
   }
 }});
};"#,
            )
            .unwrap();
            fs::write(
                dir.join("history.jsonl"),
                r#"{"type":"session","version":3,"id":"history"}
{"type":"message","id":"u1","message":{"role":"user","content":"first branch"}}
{"type":"message","id":"a1","parentId":"u1","message":{"role":"assistant","content":"first reply"}}
{"type":"message","id":"u2","parentId":"a1","message":{"role":"user","content":"abandoned branch work"}}
{"type":"message","id":"a2","parentId":"u2","message":{"role":"assistant","content":"abandoned reply"}}
"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"switch_session","sessionPath":"history.jsonl","id":"switch"});
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"prompt","message":"/jump u1","id":"jump"});
    let deadline = Instant::now() + FIXTURE_WAIT;
    while !c.dir.join("summary-request").exists() {
        assert!(Instant::now() < deadline, "summary request did not start");
        thread::sleep(Duration::from_millis(10));
    }
    c.send(object! {"type":"prompt","message":"while-summarising","id":"prompt"});
    let response = c.until_before("id", "prompt", Instant::now() + RESPONSIVE_WAIT);
    assert_eq!(response["success"], true, "{response}");
    let summary = fs::read_to_string(c.dir.join("summary-request")).unwrap();
    assert!(!summary.contains("while-summarising"), "{summary}");
    let deadline = Instant::now() + FIXTURE_WAIT;
    while !c.dir.join("prompt-request").exists() {
        assert!(Instant::now() < deadline, "prompt request did not start");
        thread::sleep(Duration::from_millis(10));
    }
    let prompt = fs::read_to_string(c.dir.join("prompt-request")).unwrap();
    assert!(prompt.contains("while-summarising"), "{prompt}");
    // This order needs the reply saved before navigation finishes.
    c.until("type", "agent_end");
    fs::write(c.dir.join("finish-summary"), "").unwrap();
    let note = c.until("method", "notify");
    assert!(
        note["message"]
            .as_str()
            .unwrap()
            .starts_with("JUMP {\"cancelled\":false}"),
        "{note}"
    );
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isCompacting"], false);
    assert_eq!(state["data"]["isStreaming"], false);
    assert_eq!(state["data"]["messageCount"], 1);
    let entries: Vec<_> = c.cmd("get_entries")["data"]["entries"]
        .members()
        .cloned()
        .collect();
    let at = entries
        .iter()
        .position(|entry| entry["type"] == "branch_summary")
        .expect("saved branch summary");
    assert_eq!(entries[at]["fromId"], entries[at - 1]["id"]);
    assert_eq!(entries[at - 1]["message"]["role"], "assistant");
    assert!(entries[..at].iter().any(|entry| {
        entry["message"]["role"] == "user" && entry.dump().contains("while-summarising")
    }));
    let messages = c.cmd("get_messages")["data"]["messages"].dump();
    assert!(messages.contains("FIXTURE-SUMMARY"), "{messages}");
}

const HELD_NAVIGATION_SCRIPT: &str = r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    while [ ! -f finish-summary ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"FIXTURE-SUMMARY"},"finish_reason":"stop"}],"usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}'
else
    cp request prompt-request
    while [ ! -f finish-prompt ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":2,"completion_tokens":1}}'
fi"#;
const NAVIGATION_EXTENSION: &str = r#"export default pi => {
 pi.registerCommand("jump", {handler: async (args, ctx) => {
   try {
     const result = await ctx.navigateTree(args, {summarize: true});
     ctx.ui.notify("JUMP " + JSON.stringify(result), "info");
   } catch (error) {
     ctx.ui.notify("JUMP-ERROR " + error.message, "error");
   }
 }});
};"#;
const NAVIGATION_HISTORY: &str = r#"{"type":"session","version":3,"id":"history"}
{"type":"message","id":"u1","message":{"role":"user","content":"first branch"}}
{"type":"message","id":"a1","parentId":"u1","message":{"role":"assistant","content":"first reply"}}
{"type":"message","id":"u2","parentId":"a1","message":{"role":"user","content":"abandoned branch work"}}
{"type":"message","id":"a2","parentId":"u2","message":{"role":"assistant","content":"abandoned reply"}}
"#;

fn held_navigation_client(label: &str, script: &str) -> Client {
    Client::configured(label, script, |dir| {
        command_test_node(dir);
        fs::write(dir.join("extensions/jump.ts"), NAVIGATION_EXTENSION).unwrap();
        fs::write(dir.join("history.jsonl"), NAVIGATION_HISTORY).unwrap();
    })
}

fn switch_to_navigation_history(c: &mut Client) {
    c.send(object! {"type":"switch_session","sessionPath":"history.jsonl","id":"switch"});
    assert_eq!(c.until("id", "switch")["success"], true);
}

fn wait_for_file(dir: &std::path::Path, name: &str) {
    let deadline = Instant::now() + FIXTURE_WAIT;
    while !dir.join(name).exists() {
        assert!(Instant::now() < deadline, "{name} did not appear");
        thread::sleep(Duration::from_millis(10));
    }
}

fn entries(client: &mut Client) -> Vec<Value> {
    client.cmd("get_entries")["data"]["entries"]
        .members()
        .cloned()
        .collect()
}

/// The summary can finish while the prompt navigation accepted is still
/// streaming. It must become the durable branch immediately, and the later
/// assistant reply must attach to it.
#[test]
fn rpc_branch_summary_finishes_before_the_prompt_it_accepted() {
    let mut c = held_navigation_client("summary-first", HELD_NAVIGATION_SCRIPT);
    switch_to_navigation_history(&mut c);
    c.send(object! {"type":"prompt","message":"/jump u1","id":"jump"});
    wait_for_file(&c.dir, "summary-request");
    c.send(object! {"type":"prompt","message":"while-summarising","id":"prompt"});
    let response = c.until_before("id", "prompt", Instant::now() + RESPONSIVE_WAIT);
    assert_eq!(response["success"], true, "{response}");
    wait_for_file(&c.dir, "prompt-request");
    fs::write(c.dir.join("finish-summary"), "").unwrap();
    let note = c.until("method", "notify");
    assert!(
        note["message"]
            .as_str()
            .unwrap()
            .starts_with("JUMP {\"cancelled\":false}"),
        "{note}"
    );
    // The summary committed, but the prompt it accepted still owns the turn.
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isCompacting"], false, "{state}");
    assert_eq!(state["data"]["isStreaming"], true, "{state}");
    assert_eq!(state["data"]["messageCount"], 1, "{state}");
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    assert_eq!(messages.len(), 1, "{messages}");
    assert_eq!(messages[0]["role"], "branchSummary", "{messages}");
    let before = entries(&mut c);
    let at = before
        .iter()
        .position(|entry| entry["type"] == "branch_summary")
        .expect("saved branch summary");
    assert!(before[at]["parentId"].is_null(), "{}", before[at]);
    let user = before
        .iter()
        .position(|entry| {
            entry["message"]["role"] == "user" && entry.dump().contains("while-summarising")
        })
        .expect("held prompt on the abandoned branch");
    assert_eq!(before[at]["fromId"], before[user]["id"], "{}", before[at]);
    assert_eq!(user + 1, at, "summary must be appended at the abandoned leaf");
    fs::write(c.dir.join("finish-prompt"), "").unwrap();
    let deadline = Instant::now() + FIXTURE_WAIT;
    let state = loop {
        let state = c.cmd("get_state");
        if state["data"]["isStreaming"] == false && state["data"]["isCompacting"] == false {
            break state;
        }
        assert!(Instant::now() < deadline, "navigation never settled: {state}");
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(state["data"]["messageCount"], 2, "{state}");
    let after = entries(&mut c);
    let at = after
        .iter()
        .position(|entry| entry["type"] == "branch_summary")
        .expect("saved branch summary");
    let reply = after
        .iter()
        .position(|entry| {
            entry["message"]["role"] == "assistant" && entry["parentId"] == after[at]["id"]
        })
        .expect("assistant reply on the summary branch");
    assert_eq!(reply, at + 1, "{}", after[at].dump());
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    let roles: Vec<_> = messages
        .members()
        .map(|message| message["role"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(roles, ["branchSummary", "assistant"], "{messages}");
    assert!(messages.dump().contains("answer"), "{messages}");
}

/// Aborting while the summary and the accepted prompt are both held cancels
/// both without appending a summary or leaking a second response.
#[test]
fn rpc_abort_cancels_the_held_summary_and_the_prompt_it_accepted() {
    let mut c = held_navigation_client("summary-abort", HELD_NAVIGATION_SCRIPT);
    switch_to_navigation_history(&mut c);
    c.send(object! {"type":"prompt","message":"/jump u1","id":"jump"});
    wait_for_file(&c.dir, "summary-request");
    c.send(object! {"type":"prompt","message":"while-summarising","id":"prompt"});
    let response = c.until_before("id", "prompt", Instant::now() + RESPONSIVE_WAIT);
    assert_eq!(response["success"], true, "{response}");
    wait_for_file(&c.dir, "prompt-request");
    c.send(object! {"type":"abort","id":"abort"});
    let frames = c.gather(Instant::now() + FIXTURE_WAIT, |frames| {
        frames.iter().any(|frame| frame["id"] == "abort")
            && frames.iter().any(|frame| frame["method"] == "notify")
    });
    let reply = frames
        .iter()
        .find(|frame| frame["id"] == "abort")
        .expect("abort response");
    assert_eq!(reply["success"], true, "{reply}");
    let note = frames
        .iter()
        .find(|frame| frame["method"] == "notify")
        .expect("navigation notification");
    assert!(
        note["message"]
            .as_str()
            .unwrap()
            .starts_with("JUMP {\"cancelled\":true}"),
        "{note}"
    );
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isCompacting"], false, "{state}");
    assert_eq!(state["data"]["isStreaming"], false, "{state}");
    let after = entries(&mut c);
    assert!(
        !after.iter().any(|entry| entry["type"] == "branch_summary"),
        "aborted navigation saved a summary"
    );
    let messages = c.cmd("get_messages")["data"]["messages"].dump();
    assert!(!messages.contains("FIXTURE-SUMMARY"), "{messages}");
}

/// Aborting after the summary committed stops the held prompt but keeps the
/// durable summary and attaches the aborted assistant reply to it.
#[test]
fn rpc_abort_after_the_summary_committed_keeps_the_summary() {
    let mut c = held_navigation_client("summary-abort-after", HELD_NAVIGATION_SCRIPT);
    switch_to_navigation_history(&mut c);
    c.send(object! {"type":"prompt","message":"/jump u1","id":"jump"});
    wait_for_file(&c.dir, "summary-request");
    c.send(object! {"type":"prompt","message":"while-summarising","id":"prompt"});
    let response = c.until_before("id", "prompt", Instant::now() + RESPONSIVE_WAIT);
    assert_eq!(response["success"], true, "{response}");
    wait_for_file(&c.dir, "prompt-request");
    fs::write(c.dir.join("finish-summary"), "").unwrap();
    let note = c.until("method", "notify");
    assert!(
        note["message"]
            .as_str()
            .unwrap()
            .starts_with("JUMP {\"cancelled\":false}"),
        "{note}"
    );
    c.send(object! {"type":"abort","id":"abort"});
    let reply = c.until("id", "abort");
    assert_eq!(reply["success"], true, "{reply}");
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isCompacting"], false, "{state}");
    assert_eq!(state["data"]["isStreaming"], false, "{state}");
    assert_eq!(state["data"]["messageCount"], 2, "{state}");
    let after = entries(&mut c);
    let at = after
        .iter()
        .position(|entry| entry["type"] == "branch_summary")
        .expect("saved branch summary");
    let reply = after
        .iter()
        .position(|entry| {
            entry["message"]["role"] == "assistant" && entry["parentId"] == after[at]["id"]
        })
        .expect("aborted assistant attached to the summary");
    assert_eq!(reply, at + 1, "{}", after[at].dump());
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    let roles: Vec<_> = messages
        .members()
        .map(|message| message["role"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(roles, ["branchSummary", "assistant"], "{messages}");
}

/// Two prompts issued while the summary is held must each receive exactly one
/// response: the first is accepted, the second is rejected because the first is
/// already streaming.
#[test]
fn rpc_two_prompts_during_navigation_each_answer_once() {
    let mut c = held_navigation_client(
        "summary-two-prompts",
        r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    while [ ! -f finish-summary ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"FIXTURE-SUMMARY"},"finish_reason":"stop"}],"usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}'
else
    cp request "$(mktemp prompt-request-XXXXXX)"
    while [ ! -f finish-prompt ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":2,"completion_tokens":1}}'
fi"#,
    );
    switch_to_navigation_history(&mut c);
    c.send(object! {"type":"prompt","message":"/jump u1","id":"jump"});
    wait_for_file(&c.dir, "summary-request");
    c.send(object! {"type":"prompt","message":"one","id":"p1"});
    let deadline = Instant::now() + FIXTURE_WAIT;
    while fs::read_dir(&c.dir)
        .unwrap()
        .filter_map(Result::ok)
        .all(|entry| {
            !entry
                .file_name()
                .to_string_lossy()
                .starts_with("prompt-request-")
        })
    {
        assert!(Instant::now() < deadline, "the first prompt never started");
        thread::sleep(Duration::from_millis(10));
    }
    c.send(object! {"type":"prompt","message":"two","id":"p2"});
    let frames = c.gather(Instant::now() + FIXTURE_WAIT, |frames| {
        ["p1", "p2"]
            .iter()
            .all(|id| frames.iter().any(|frame| frame["id"] == *id))
    });
    for id in ["p1", "p2"] {
        let replies: Vec<_> = frames
            .iter()
            .filter(|frame| frame["id"] == id && frame["type"] == "response")
            .collect();
        assert_eq!(replies.len(), 1, "{id}: {frames:?}");
    }
    let accepted = frames.iter().find(|frame| frame["id"] == "p1").unwrap();
    assert_eq!(accepted["success"], true, "{accepted}");
    let rejected = frames.iter().find(|frame| frame["id"] == "p2").unwrap();
    assert_eq!(rejected["success"], false, "{rejected}");
    assert!(rejected["error"].is_string(), "{rejected}");
    fs::write(c.dir.join("finish-summary"), "").unwrap();
    let note = c.until("method", "notify");
    assert!(
        note["message"]
            .as_str()
            .unwrap()
            .starts_with("JUMP {\"cancelled\":false}"),
        "{note}"
    );
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isCompacting"], false, "{state}");
    assert_eq!(state["data"]["isStreaming"], true, "{state}");
    assert_eq!(state["data"]["messageCount"], 1, "{state}");
    fs::write(c.dir.join("finish-prompt"), "").unwrap();
    let deadline = Instant::now() + FIXTURE_WAIT;
    loop {
        let state = c.cmd("get_state");
        if state["data"]["isStreaming"] == false && state["data"]["isCompacting"] == false {
            break;
        }
        assert!(Instant::now() < deadline, "navigation never settled: {state}");
        thread::sleep(Duration::from_millis(20));
    }
    let after = entries(&mut c);
    let at = after
        .iter()
        .position(|entry| entry["type"] == "branch_summary")
        .expect("saved branch summary");
    assert!(after[at]["parentId"].is_null(), "{}", after[at]);
    assert!(
        after[at + 1..]
            .iter()
            .any(|entry| entry["message"]["role"] == "assistant"),
        "no reply attached after the summary"
    );
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    assert_eq!(messages[0]["role"], "branchSummary", "{messages}");
    assert!(
        messages
            .members()
            .skip(1)
            .all(|message| message["role"] == "assistant"),
        "{messages}"
    );
}

#[test]
fn manual_compaction_hook_reports_rejected_prompt_and_keeps_its_checkpoint() {
    let mut c = Client::configured("compact-hook-prompt", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("extensions/compact.ts"),
            r#"export default pi => {
  pi.on("session_before_compact", (_, ctx) => ctx.ui.notify("before idle: " + ctx.isIdle(), "info"));
  pi.on("session_compact", async (_, ctx) => {
    ctx.ui.notify("after idle: " + ctx.isIdle(), "info");
    pi.sendUserMessage("manual hook follow-up", {deliverAs: "followUp"});
    ctx.ui.notify("send returned", "info");
    await Promise.resolve();
    ctx.ui.notify("hook resumed", "info");
    await Promise.resolve();
    ctx.ui.notify("hook completed", "info");
  });
};"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"prompt",message:"seed compactable history"});
    c.until("type", "agent_settled");
    let now_millis = || {
        std::time::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_millis() as u64
    };
    let started_at = now_millis();
    c.send(object! {"type":"compact",id:"compact"});
    c.until("type", "compaction_start");
    assert_eq!(c.until("method", "notify")["message"], "before idle: false");
    assert_eq!(c.until("method", "notify")["message"], "after idle: false");
    assert_eq!(c.next()["message"], "send returned");
    assert_eq!(c.next()["message"], "hook resumed");
    let rejected = c.next();
    assert_eq!(rejected["type"], "extension_error");
    assert_eq!(rejected["extensionPath"], "<runtime>");
    assert_eq!(rejected["event"], "send_user_message");
    assert_eq!(
        rejected["error"],
        "Cannot submit a prompt while compaction is in progress. Wait for compaction to finish and retry."
    );
    assert_eq!(c.next()["message"], "hook completed");
    assert_eq!(c.until("type", "compaction_end")["aborted"], false);
    assert_eq!(c.until("id", "compact")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["pendingMessageCount"], 0);
    let entries = c.cmd("get_entries");
    let checkpoint = entries["data"]["entries"]
        .members()
        .find(|entry| entry["type"] == "compaction")
        .expect("saved checkpoint");
    let system = &checkpoint["systemMessage"];
    let timestamp = system["timestamp"].as_u64().expect("system timestamp");
    assert!((started_at..=now_millis()).contains(&timestamp));
    assert!(
        system["sections"]["rules"]
            .as_str()
            .unwrap()
            .contains("You can inspect PI_* environment variables for current model and session details.")
    );
    for name in ["read", "bash", "edit", "write"] {
        let tool = system["toolsAdded"]
            .members()
            .find(|tool| tool["name"] == name)
            .expect("saved built-in tool");
        assert_eq!(
            tool["constrainedSampling"],
            object! {"type":"json_schema",strict:"prefer"}
        );
    }
    assert!(!entries.dump().contains("manual hook follow-up"));
}

#[test]
fn manual_compaction_can_be_cancelled_without_appending_a_checkpoint() {
    let mut c = Client::configured("abort-compact", "exec sleep 30", |dir| {
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("cancel.jsonl"),
            r#"{"type":"session","version":3,"id":"cancel"}
{"type":"message","id":"one","message":{"role":"user","content":"first question"}}
{"type":"message","id":"two","parentId":"one","message":{"role":"user","content":"second question"}}
"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"cancel.jsonl",id:"switch"});
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"compact",id:"save"});
    c.until("type", "compaction_start");
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isCompacting"], true);
    assert_eq!(state["data"]["isStreaming"], false);
    c.send(object! {"type":"prompt",id:"busy",message:"new turn"});
    assert_eq!(
        c.until("id", "busy")["error"],
        "Cannot submit a prompt while compaction is in progress. Wait for compaction to finish and retry."
    );
    c.send(object! {"type":"steer",id:"queued",message:"next turn"});
    assert_eq!(c.until("id", "queued")["data"]["disposition"], "queued");
    assert_eq!(c.cmd("clear_queue")["data"]["steering"][0], "next turn");
    c.send(object! {"type":"abort",id:"cancel"});
    assert_eq!(c.until("type", "compaction_end")["aborted"], true);
    assert_eq!(c.until("id", "save")["success"], false);
    assert_eq!(c.until("id", "cancel")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["isCompacting"], false);
    assert!(
        !fs::read_to_string(c.dir.join("cancel.jsonl"))
            .unwrap()
            .contains("\"type\":\"compaction\"")
    );
}

#[test]
fn preflight_failure_returns_a_prompt_error_without_starting_generation() {
    let mut c = Client::configured("preflight-failure", ANSWER, |dir| {
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"reserveTokens":"invalid"}}"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",version:3,id:"broken",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"earlier",parentId:null,message:{role:"assistant",content:[],stopReason:"stop",usage:{totalTokens:10}}},
        ];
        fs::write(
            dir.join("earlier.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"earlier.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    c.send(object! {"type":"prompt",id:"attempt",message:"launch"});
    let mut frames = collect_until_id(&mut c, "attempt");
    c.send(object! {"type":"get_state",id:"after-rejection"});
    frames.extend(collect_until_id(&mut c, "after-rejection"));
    assert_eq!(frames.last().unwrap()["data"]["isStreaming"], false);
    let responses: Vec<_> = frames
        .iter()
        .filter(|frame| frame["type"] == "response" && frame["id"] == "attempt")
        .collect();
    assert_eq!(responses.len(), 1, "{frames:?}");
    let failed = responses[0];
    assert_eq!(failed["success"], false, "{failed}");
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("compaction.reserveTokens")
    );
    assert!(!frames.iter().any(|frame| frame["type"] == "agent_start"));
    assert!(!c.dir.join("request").exists());
}

#[test]
fn rpc_prompt_queued_during_streaming_gets_one_success_response() {
    let mut c = Client::new(
        "prompt-queued-during-stream",
        "printf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}'; exec sleep 30",
    );
    c.send(object! {"type":"prompt",id:"start",message:"Start"});
    assert_eq!(c.until("id", "start")["data"]["disposition"], "started");
    c.until("type", "message_update");
    c.send(object! {
        "type":"prompt",id:"queued",message:"Queue this",streamingBehavior:"followUp"
    });
    let mut frames = collect_until_id(&mut c, "queued");
    c.send(object! {"type":"clear_queue",id:"clear"});
    frames.extend(collect_until_id(&mut c, "clear"));
    assert_eq!(frames.last().unwrap()["data"]["followUp"][0], "Queue this");
    c.send(object! {"type":"abort",id:"stop"});
    loop {
        let frame = c.output.recv_timeout(FIXTURE_WAIT).expect("agent end after abort");
        let ended = frame["type"] == "agent_end";
        frames.push(frame);
        if ended { break; }
    }
    c.send(object! {"type":"get_state",id:"settled"});
    frames.extend(collect_until_id(&mut c, "settled"));
    let queued: Vec<_> = frames.iter().filter(|frame| frame["id"] == "queued").collect();
    assert_eq!(queued.len(), 1, "{frames:?}");
    assert_eq!(queued[0]["success"], true);
    assert_eq!(queued[0]["data"]["disposition"], "queued");
    assert!(!frames.iter().any(|frame| frame["type"] == "agent_start"));
}

#[test]
fn automatic_compaction_observes_threshold_and_refreshes_visible_context() {
    let mut c = Client::configured(
        "auto-threshold",
        r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    while [ ! -f finish-summary ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"summary of first task"},"finish_reason":"stop"}]}'
else
    echo turn >> turns
    case $(wc -l < turns | tr -d ' ') in
    1) tokens=19990 ;;
    2) tokens=19991 ;;
    *) tokens=20 ;;
    esac
    printf 'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":%s,"completion_tokens":1,"total_tokens":%s}}\n\n' "$((tokens-1))" "$tokens"
fi"#,
        |dir| {
            fs::write(dir.join("models.json"),r#"{"providers":{"fixture":{"baseUrl":"http://fixture.invalid","apiKey":"fixture","models":[{"id":"small","contextWindow":20000}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"),r#"{"defaultProvider":"fixture","defaultModel":"small","compaction":{"keepRecentTokens":3,"reserveTokens":10}}"#).unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"first task with history"});
    c.until("type", "agent_settled");
    assert!(!c.dir.join("summary-request").exists());
    c.send(object! {"type":"prompt",message:"second task to retain"});
    assert_eq!(c.until("type", "compaction_start")["reason"], "threshold");
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isStreaming"], true);
    assert_eq!(state["data"]["isCompacting"], true);
    c.send(object! {"type":"prompt", id:"busy",message:"missing queue behavior"});
    assert!(
        c.until("id", "busy")["error"]
            .as_str()
            .unwrap()
            .contains("Specify streamingBehavior")
    );
    c.send(object! {"type":"prompt",id:"during-summary",message:"follow up during summary",streamingBehavior:"followUp"});
    assert_eq!(
        c.until("id", "during-summary")["data"]["disposition"],
        "queued"
    );
    fs::write(c.dir.join("finish-summary"), "").unwrap();
    let end = c.until("type", "compaction_end");
    assert_eq!(end["result"]["summary"], "summary of first task");
    assert_eq!(end["willRetry"], false);
    c.until("type", "agent_settled");
    assert_eq!(c.cmd("get_state")["data"]["pendingMessageCount"], 0);
    assert!(
        fs::read_to_string(c.dir.join("request"))
            .unwrap()
            .contains("follow up during summary")
    );
    let summary = fs::read_to_string(c.dir.join("summary-request")).unwrap();
    assert!(
        summary.contains("first task with history") && !summary.contains("second task to retain")
    );
    let entries = c.cmd("get_entries");
    assert!(
        entries["data"]["entries"]
            .members()
            .any(|e| e["type"] == "compaction")
    );
    let messages = c.cmd("get_messages")["data"]["messages"].dump();
    assert!(
        messages.contains("summary of first task") && !messages.contains("first task with history")
    );
    c.send(object! {"type":"prompt",message:"continue"});
    c.until("type", "agent_settled");
    let next = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(next.contains("summary of first task") && next.contains("second task to retain"));
    assert!(!next.contains("first task with history"));
}

fn preprompt_compaction_followup(delayed: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let extension = format!(
        r#"
import {{ appendFileSync, existsSync }} from "node:fs";
export default function(pi) {{
    pi.on("session_compact", () => {{
        pi.sendUserMessage("hook queued followup", {{ deliverAs: "followUp" }});
    }});
    if ({delayed:?} !== "none") {{
        pi.on("before_agent_start", async event => {{
            appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
            if (event.prompt === {delayed:?}) {{
                while (!existsSync("release-hook")) {{
                    await new Promise(resolve => setTimeout(resolve, 10));
                }}
            }}
        }});
    }}
}}
"#
    );
    let label = match delayed {
        "original RPC prompt" => "preprompt-followup-delayed-original",
        "hook queued followup" => "preprompt-followup-delayed-followup",
        "none" => "preprompt-followup-none",
        _ => "preprompt-followup-sync",
    };
    let mut c = Client::with_args(
        label,
        r#"
if grep -q 'context summarization assistant' request; then
    echo SUMMARY >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture checkpoint summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
elif grep -q 'original RPC prompt' request || grep -q 'hook queued followup' request; then
    o=0; f=0; s=0
    grep -q 'original RPC prompt' request && o=1
    grep -q 'hook queued followup' request && f=1
    grep -q 'fixture checkpoint summary' request && s=1
    printf 'TURN o=%s f=%s s=%s\n' "$o" "$f" "$s" >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"turn answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("followup.mjs"), extension).unwrap();
            fs::write(dir.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"),r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":false,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
        },
        &["-e", "./followup.mjs"],
    );
    c.send(object! {"type":"prompt",id:"seed",message:"seed fixture history"});
    c.until("type", "agent_settled");
    c.send(object! {"type":"set_auto_compaction","id":"enable",enabled:true});
    assert_eq!(c.until("id", "enable")["success"], true);
    c.send(object! {"type":"prompt",id:"original",message:"original RPC prompt"});
    let expected_events: Vec<&str> = match delayed {
        "original RPC prompt" => vec![
            "compaction_start", "compaction_end", "agent_start", "agent_end", "agent_settled",
            "ack", "agent_start", "agent_end", "agent_settled",
        ],
        "hook queued followup" => vec![
            "compaction_start", "compaction_end", "ack", "agent_start", "agent_end",
            "agent_settled", "agent_start", "agent_end", "agent_settled",
        ],
        _ => vec![
            "compaction_start", "compaction_end", "agent_start", "ack", "agent_settled",
            "agent_end", "agent_settled",
        ],
    };
    let mut events = Vec::new();
    while events.len() < expected_events.len() {
        let frame = c.next();
        match frame["type"].as_str() {
            Some("response") if frame["id"] == "original" => {
                assert_eq!(frame["data"]["disposition"], "started", "{frame}");
                events.push("ack".to_owned());
            }
            Some(kind @ ("agent_start" | "agent_end" | "agent_settled" | "compaction_start" | "compaction_end")) => {
                events.push(kind.to_owned());
                if kind == "agent_settled" {
                    fs::write(c.dir.join("release-hook"), "").unwrap();
                }
            }
            Some("extension_error") => panic!("{frame}"),
            _ => {}
        }
    }
    let requests: Vec<String> = fs::read_to_string(c.dir.join("reqlog"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let hooks_path = c.dir.join("hook-prompts.jsonl");
    let hooks: Vec<String> = if hooks_path.exists() {
        fs::read_to_string(hooks_path)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap().as_str().unwrap().to_owned())
            .collect()
    } else {
        Vec::new()
    };
    assert_eq!(
        events, expected_events,
        "delayed hook: {delayed}; requests: {requests:?}; hooks: {hooks:?}"
    );
    (requests, events, hooks)
}

#[test]
fn preprompt_compaction_followup_sync_hooks() {
    // Pi sends only the follow-up after the checkpoint; the original prompt
    // is acknowledged as started but never reaches the provider.
    let (requests, _, hooks) = preprompt_compaction_followup("");
    assert_eq!(requests, ["SEED", "SUMMARY", "TURN o=0 f=1 s=1"]);
    assert_eq!(hooks, ["seed fixture history", "hook queued followup", "original RPC prompt"]);
}

#[test]
fn preprompt_compaction_followup_no_listener() {
    let (requests, _, hooks) = preprompt_compaction_followup("none");
    assert_eq!(requests, ["SEED", "SUMMARY", "TURN o=0 f=1 s=1"]);
    assert!(hooks.is_empty(), "{hooks:?}");
}

#[test]
fn preprompt_compaction_followup_delayed_original() {
    let (requests, _, hooks) = preprompt_compaction_followup("original RPC prompt");
    assert_eq!(requests, ["SEED", "SUMMARY", "TURN o=0 f=1 s=1", "TURN o=1 f=1 s=1"]);
    assert_eq!(hooks, ["seed fixture history", "hook queued followup", "original RPC prompt"]);
}

#[test]
fn preprompt_compaction_followup_delayed_followup() {
    let (requests, _, hooks) = preprompt_compaction_followup("hook queued followup");
    assert_eq!(requests, ["SEED", "SUMMARY", "TURN o=1 f=0 s=1", "TURN o=1 f=1 s=1"]);
    assert_eq!(hooks, ["seed fixture history", "hook queued followup", "original RPC prompt"]);
}

#[test]
fn compact_reports_empty_history_without_a_selected_model() {
    let mut c = Client::launch("compact-no-model", ANSWER, |_| {}, &["--offline"], false);
    assert_eq!(c.cmd("get_state")["data"]["model"]["id"], "unknown");
    c.send(object! {"type":"compact",id:"compact"});
    assert_eq!(c.until("type", "compaction_start")["reason"], "manual");
    let end = c.until("type", "compaction_end");
    assert_eq!(end["aborted"], false);
    assert_eq!(
        end["errorMessage"],
        "Compaction failed: Nothing to compact (session too small)"
    );
    let response = c.until("id", "compact");
    assert_eq!(response["success"], false);
    assert_eq!(response["error"], "Nothing to compact (session too small)");
    assert!(!c.dir.join("request").exists());
}

#[test]
fn auto_compaction_toggle_persists_and_leaves_manual_compaction_available() {
    let mut c = Client::configured("toggle-compact", ANSWER, |dir| {
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"reserveTokens":12}}"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"set_auto_compaction",enabled:false,id:"toggle"});
    assert_eq!(c.until("id", "toggle")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["autoCompactionEnabled"], false);
    assert_eq!(c.cmd("new_session")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["autoCompactionEnabled"], false);
    let config = json::parse(&fs::read_to_string(c.dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(config["compaction"]["enabled"], false);
    assert_eq!(config["compaction"]["reserveTokens"], 12);
    assert_eq!(
        c.cmd("compact")["error"],
        "Nothing to compact (session too small)"
    );
}

#[test]
fn context_overflow_recovers_a_single_oversized_turn_and_retries_only_once() {
    let mut c = Client::configured(
        "overflow-retry",
        r#"
if grep -q 'context summarization assistant' request; then
    echo summary >> attempts
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"condensed request"},"finish_reason":"stop"}]}'
else
    echo attempt >> attempts
    printf 'data: %s\n\n' '{"error":{"message":"Your input exceeds the context window of this model"}}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/overflow.ts"),
                r#"
import {appendFileSync} from "node:fs";
export default pi => {
    for (const type of ["session_before_compact", "session_compact", "session_compact_failed"])
        pi.on(type, e => appendFileSync("hooks", JSON.stringify({
            type, reason:e.reason, willRetry:e.willRetry, fromExtension:e.fromExtension,
            summary:e.compactionEntry?.summary, errorMessage:e.errorMessage
        }) + "\n"));
};"#,
            )
            .unwrap();
            fs::write(
                dir.join("settings.json"),
                r#"{"compaction":{"keepRecentTokens":2}}"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"unique original oversized prompt"});
    let start = c.until("type", "compaction_start");
    assert_eq!(start["reason"], "overflow");
    let end = c.until("type", "compaction_end");
    assert_eq!(end["willRetry"], true, "{end}");
    let failed = c.until("type", "compaction_end");
    assert_eq!(failed["willRetry"], false);
    assert!(
        failed["errorMessage"]
            .as_str()
            .unwrap()
            .contains("after one")
    );
    c.until("type", "agent_settled");
    let hooks: Vec<_> = fs::read_to_string(c.dir.join("hooks"))
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    assert_eq!(
        hooks,
        vec![
            object! {"type":"session_before_compact",reason:"overflow",willRetry:true},
            object! {"type":"session_compact",reason:"overflow",willRetry:true,fromExtension:false,summary:"No prior history.\n\n---\n\n**Turn Context (split turn):**\n\ncondensed request"},
            object! {"type":"session_compact_failed",reason:"overflow",willRetry:false,fromExtension:false,errorMessage:failed["errorMessage"].clone()}
        ]
    );
    assert_eq!(
        fs::read_to_string(c.dir.join("attempts")).unwrap(),
        "attempt\nsummary\nattempt\n"
    );
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(
        request.contains("condensed request")
            && !request.contains("unique original oversized prompt")
    );
}

fn small_overflow_model(dir: &std::path::Path) {
    fs::write(
        dir.join("models.json"),
        r#"{"providers":{"fixture":{"baseUrl":"http://fixture.invalid","apiKey":"fixture","models":[{"id":"small","contextWindow":1000,"maxTokens":1024}]}}}"#,
    ).unwrap();
    fs::write(
        dir.join("settings.json"),
        r#"{"defaultProvider":"fixture","defaultModel":"small","compaction":{"keepRecentTokens":2,"reserveTokens":10},"retry":{"enabled":false}}"#,
    ).unwrap();
}

#[test]
fn repeated_zero_output_length_at_the_window_reports_context_overflow() {
    let mut c = Client::configured(
        "zero-output-overflow",
        r#"
if grep -q 'context summarization assistant' request; then
    echo summary >> attempts
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"condensed task"},"finish_reason":"stop"}]}'
else
    echo attempt >> attempts
    printf 'data: %s\n\n' '{"choices":[{"delta":{},"finish_reason":"length"}],"usage":{"prompt_tokens":995,"completion_tokens":0,"total_tokens":995}}'
fi"#,
        small_overflow_model,
    );
    c.send(object! {"type":"prompt",message:"please complete this task"});
    assert_eq!(c.until("type", "compaction_end")["willRetry"], true);
    let end = c.until("type", "compaction_end");
    assert_eq!(end["reason"], "overflow");
    assert_eq!(end["willRetry"], false);
    assert_eq!(end["errorMessage"], "Context overflow recovery failed after one compact-and-retry attempt. Try reducing context or switching to a larger-context model.");
    c.until("type", "agent_settled");
    assert_eq!(fs::read_to_string(c.dir.join("attempts")).unwrap(), "attempt\nsummary\nattempt\n");
}

#[test]
fn silent_overflow_compacts_a_completed_response_without_retrying_it() {
    let mut c = Client::configured(
        "silent-overflow",
        r#"
if grep -q 'context summarization assistant' request; then
    echo summary >> attempts
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"condensed completed response"},"finish_reason":"stop"}]}'
else
    echo attempt >> attempts
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"kept answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1001,"completion_tokens":1,"total_tokens":1002}}'
fi"#,
        small_overflow_model,
    );
    c.send(object! {"type":"prompt",message:"prompt near the context limit"});
    let start = c.until("type", "compaction_start");
    assert_eq!(start["reason"], "overflow");
    let end = c.until("type", "compaction_end");
    assert_eq!(end["willRetry"], false, "{end}");
    assert!(
        end["result"]["summary"]
            .as_str()
            .unwrap()
            .contains("condensed completed response"),
        "{end}"
    );
    c.until("type", "agent_settled");
    // A successful stop is compacted in place; only the summary request follows.
    assert_eq!(
        fs::read_to_string(c.dir.join("attempts")).unwrap(),
        "attempt\nsummary\n"
    );
    assert!(
        c.cmd("get_messages")["data"]["messages"]
            .dump()
            .contains("kept answer")
    );
}

#[test]
fn silent_overflow_does_not_compact_when_auto_compaction_is_disabled() {
    let mut c = Client::configured(
        "silent-overflow-disabled",
        r#"
echo attempt >> attempts
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"kept answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1001,"completion_tokens":1,"total_tokens":1002}}'"#,
        small_overflow_model,
    );
    c.send(object! {"type":"set_auto_compaction",enabled:false,id:"disable"});
    assert_eq!(c.until("id", "disable")["success"], true);
    c.send(object! {"type":"prompt",message:"prompt near the context limit"});
    let mut kinds = Vec::new();
    loop {
        let frame = c.next();
        kinds.push(frame["type"].as_str().unwrap_or("").to_owned());
        if frame["type"] == "agent_settled" {
            break;
        }
    }
    assert!(
        !kinds.iter().any(|kind| kind.starts_with("compaction_")),
        "{kinds:?}"
    );
    assert_eq!(
        fs::read_to_string(c.dir.join("attempts")).unwrap(),
        "attempt\n"
    );
}

#[test]
fn truncated_output_does_not_recover_when_auto_compaction_is_disabled() {
    let mut c = Client::configured(
        "length-recovery-disabled",
        r#"
echo attempt >> attempts
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"partial reply"},"finish_reason":"length"}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}'"#,
        |dir| {
            fs::write(dir.join("models.json"),r#"{"providers":{"fixture":{"baseUrl":"http://fixture.invalid","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"),r#"{"defaultProvider":"fixture","defaultModel":"small","compaction":{"keepRecentTokens":2,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
        },
    );
    c.send(object! {"type":"set_auto_compaction",enabled:false,id:"disable"});
    assert_eq!(c.until("id", "disable")["success"], true);
    c.send(object! {"type":"prompt",message:"please finish this task"});
    let mut kinds = Vec::new();
    loop {
        let frame = c.next();
        kinds.push(frame["type"].as_str().unwrap_or("").to_owned());
        if frame["type"] == "agent_settled" {
            break;
        }
    }
    assert!(
        !kinds.iter().any(|kind| kind.starts_with("compaction_")),
        "{kinds:?}"
    );
    assert_eq!(
        fs::read_to_string(c.dir.join("attempts")).unwrap(),
        "attempt\n"
    );
    assert!(
        c.cmd("get_messages")["data"]["messages"]
            .dump()
            .contains("partial reply")
    );
}

#[test]
fn truncated_output_retries_after_compaction_and_returns_the_completed_reply() {
    let mut c = Client::configured(
        "length-recovery",
        r#"
if grep -q 'context summarization assistant' request; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"condensed task"},"finish_reason":"stop"}]}'
elif grep -q 'condensed task' request; then
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"stop","delta":{"content":"complete reply"}}]}'
else
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"length","delta":{"content":"partial reply"}}],"usage":{"completion_tokens":2}}'
fi"#,
        |dir| {
            fs::write(
                dir.join("settings.json"),
                r#"{"compaction":{"keepRecentTokens":2}}"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"please finish this task"});
    assert_eq!(c.until("type", "compaction_end")["willRetry"], true);
    c.until("type", "agent_settled");
    let visible = c.cmd("get_messages")["data"]["messages"].dump();
    assert!(visible.contains("complete reply") && visible.contains("condensed task"));
    assert!(!visible.contains("partial reply"));
}

#[test]
fn streaming_changes_persist_immediately_and_only_affect_subsequent_model_requests() {
    let mut c = Client::with_args(
        "mutate-stream",
        r#"
if [ ! -f first ]; then
 cp request first
 printf 'data: {"choices":[{"delta":{"content":"old"}}]}\n\n'
 while [ ! -f release ]; do sleep 0.02; done
 printf 'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
else
 cp request second
 printf 'data: %s\n\n' '{"choices":[{"finish_reason":"stop","delta":{"content":"new"}}]}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("pick-model.mjs"),
                r#"import {writeFileSync} from "node:fs";
export default pi => {
    pi.registerCommand("pick-fixture-model", {handler:async (_,ctx) => {
        const selected = await pi.setModel(ctx.modelRegistry.find("local","b"));
        const returned = pi.setThinkingLevel("xhigh");
        writeFileSync("extension-selection", JSON.stringify([selected,ctx.model.id,returned===undefined,pi.getThinkingLevel(),ctx.thinkingLevel]));
    }});
};
"#,
            )
            .unwrap();
            fs::write(dir.join("models.json"), r#"{"providers":{"local":{"baseUrl":"https://local.invalid/v1","api":"openai-completions","apiKey":"fixture","models":[{"id":"a","reasoning":true},{"id":"b","reasoning":true}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"),r#"{"defaultProvider":"local","defaultModel":"a","defaultThinkingLevel":"low","enabledModels":["local/a","local/b"]}"#).unwrap();
            fs::write(
                dir.join("session.jsonl"),
                format!(
                    "{}\n",
                    object! {"type":"session",id:"mutations",version:3,cwd:dir.to_str().unwrap()}
                ),
            )
            .unwrap();
        },
        &["-e", "./pick-model.mjs"],
    );
    c.send(object! {"type":"switch_session",id:"open",sessionPath:"session.jsonl"});
    assert_eq!(c.until("id", "open")["success"], true);
    c.send(object! {"type":"prompt",id:"run",message:"old request"});
    c.until("type", "message_update");
    c.send(object! {"type":"set_model",id:"missing",provider:"local",modelId:"absent"});
    assert_eq!(
        c.until("id", "missing")["error"],
        "Model not found: local/absent"
    );
    c.send(object! {"type":"prompt",id:"extension-model",message:"/pick-fixture-model"});
    assert_eq!(
        c.until("id", "extension-model")["data"]["disposition"],
        "handled"
    );
    assert_eq!(
        fs::read_to_string(c.dir.join("extension-selection")).unwrap(),
        r#"[true,"b",true,"high","high"]"#
    );
    let selected = c.cmd("get_state");
    assert_eq!(selected["data"]["model"]["id"], "b");
    assert_eq!(selected["data"]["thinkingLevel"], "high");
    c.send(object! {"type":"set_model",id:"b",provider:"local",modelId:"b"});
    assert_eq!(c.until("id", "b")["data"]["id"], "b");
    assert_eq!(c.cmd("cycle_model")["data"]["model"]["id"], "a");
    assert_eq!(c.cmd("cycle_model")["data"]["model"]["id"], "b");
    c.send(object! {"type":"set_thinking_level",id:"think",level:"high"});
    assert_eq!(c.until("id", "think")["success"], true);
    c.send(object! {"type":"set_session_name",id:"rename",name:"  edited\n live "});
    assert_eq!(c.until("id", "rename")["success"], true);
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "b");
    assert_eq!(state["data"]["thinkingLevel"], "high");
    assert_eq!(state["data"]["sessionName"], "edited  live");
    assert_eq!(state["data"]["isStreaming"], true);
    let entries = c.cmd("get_entries")["data"]["entries"].clone();
    let disk = fs::read_to_string(c.dir.join("session.jsonl")).unwrap();
    let saved: Vec<_> = disk
        .lines()
        .skip(1)
        .map(|line| json::parse(line).unwrap())
        .collect();
    assert_eq!(entries, Value::from(saved));
    assert_eq!(entries[entries.len() - 1]["type"], "session_info");
    assert!(
        entries
            .members()
            .all(|e| e["message"]["role"] != "assistant")
    );
    c.send(object! {"type":"follow_up",id:"follow",message:"run on changed model"});
    assert_eq!(c.until("id", "follow")["data"]["disposition"], "queued");
    fs::write(c.dir.join("release"), "").unwrap();
    c.until("type", "agent_settled");
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    let replies: Vec<_> = messages
        .members()
        .filter(|m| m["role"] == "assistant")
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["model"], "a");
    assert_eq!(replies[1]["model"], "b");
    for (file, model, effort) in [("first", "a", "low"), ("second", "b", "high")] {
        let config = fs::read_to_string(c.dir.join(file)).unwrap();
        let raw = config
            .lines()
            .find_map(|l| l.strip_prefix("data-binary = "))
            .unwrap();
        let body = json::parse(json::parse(raw).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(body["model"], model);
        assert_eq!(body["reasoning_effort"], effort);
    }
    let disk = fs::read_to_string(c.dir.join("session.jsonl")).unwrap();
    let saved: Vec<_> = disk
        .lines()
        .skip(1)
        .map(|l| json::parse(l).unwrap())
        .collect();
    assert_eq!(
        c.cmd("get_entries")["data"]["entries"],
        Value::from(saved.clone())
    );
    for pair in saved.windows(2) {
        assert_eq!(pair[1]["parentId"], pair[0]["id"]);
    }
    c.send(object! {"type":"switch_session",id:"restore",sessionPath:"session.jsonl"});
    assert_eq!(c.until("id", "restore")["success"], true);
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "b");
    assert_eq!(state["data"]["thinkingLevel"], "high");
    assert_eq!(state["data"]["sessionName"], "edited  live");
}

#[test]
fn rpc_with_no_model_can_select_one_after_local_configuration_changes() {
    let mut c = Client::launch("no-model", ANSWER, |_| {}, &["--thinking", "high"], false);
    let state = c.cmd("get_state");
    assert_eq!(
        state["data"]["model"],
        object! {
            id:"unknown",name:"unknown",api:"unknown",provider:"unknown",baseUrl:"",
            reasoning:false,input:Value::new_array(),
            cost:object! {input:0,output:0,cacheRead:0,cacheWrite:0},
            contextWindow:0,maxTokens:0
        }
    );
    assert_eq!(state["data"]["thinkingLevel"], "off");
    assert_eq!(
        c.cmd("get_available_thinking_levels")["data"]["levels"],
        json::array!["off"]
    );
    c.send(object! {"type":"set_thinking_level", id:"level",level:"high"});
    assert_eq!(c.until("id", "level")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["thinkingLevel"], "off");
    assert_eq!(c.cmd("cycle_thinking_level")["data"], Value::Null);
    assert!(c.cmd("get_available_models")["data"]["models"].is_empty());
    assert!(
        c.cmd("get_entries")["data"]["entries"]
            .members()
            .all(|e| e["type"] != "model_change")
    );
    c.send(object! {"type":"prompt",id:"attempt",message:"hello"});
    let error = c.until("id", "attempt");
    assert_eq!(error["success"], false);
    let error = error["error"].as_str().unwrap();
    assert!(
        error.starts_with("No API key found for the selected model.\n\nUse /login"),
        "{error}"
    );
    assert!(
        error.contains("/provider")
            || (error.contains("providers.md") && error.ends_with("models.md")),
        "{error}"
    );
    assert!(c.cmd("get_messages")["data"]["messages"].is_empty());
    fs::write(c.dir.join("models.json"),r#"{"providers":{"local":{"baseUrl":"http://fixture.invalid","apiKey":"fixture","models":[{"id":"first"}]}}}"#).unwrap();
    c.send(object! {"type":"set_model",id:"switch",provider:"local",modelId:"first"});
    assert_eq!(c.until("id", "switch")["success"], true);
    c.send(object! {"type":"prompt",id:"again",message:"hello"});
    c.until("type", "agent_settled");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][2]["model"],
        "first"
    );
}

#[test]
fn checkpoint_replays_system_sections_and_tools_on_resume() {
    let mut c = Client::configured("checkpoint-system", ANSWER, |dir| {
        fs::write(
            dir.join("settings.json"),
            r#"{"compaction":{"keepRecentTokens":1}}"#,
        )
        .unwrap();
        let entries = [
            object! {"type":"session",version:3,id:"system-test",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"s",message:object! {role:"system",content:"base",timestamp:1, sections:object!{first:"persist this",second:"old section",gone:"obsolete"}, toolsAdded:json::array![object!{name:"read"},object!{name:"edit"}]}},
            object! {"type":"message",id:"u",parentId:"s",message:object!{role:"user",content:"early prompt"}},
            object! {"type":"message",id:"a",parentId:"u",message:object!{role:"assistant",content:"reply"}},
            object! {"type":"message",id:"s2",parentId:"a",message:object!{role:"system",content:json::array![object!{"type":"text",text:"new"},object!{"type":"text",text:"instructions"}],timestamp:2,sections:object!{second:"revised section",gone:Value::Null},toolsRemoved:json::array![object!{name:"read"}],toolsAdded:json::array![object!{name:"ls"}]}},
            object! {"type":"message",id:"latest",parentId:"s2",message:object!{role:"user",content:"latest"}},
        ];
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    assert_eq!(c.cmd("compact")["success"], true);
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"resume"},
    );
    assert_eq!(c.until("id", "resume")["success"], true);
    let entries = c.cmd("get_entries");
    let checkpoint = entries["data"]["entries"]
        .members()
        .find(|e| e["type"] == "compaction")
        .unwrap();
    let system = &checkpoint["systemMessage"];
    assert_eq!(system["content"], "base\n\nnew\ninstructions");
    assert_eq!(
        system["sections"],
        object! {first:"persist this",second:"revised section"}
    );
    assert_eq!(
        system["toolsAdded"],
        json::array![object! {name:"edit"}, object! {name:"ls"}]
    );
    assert!(system["timestamp"].as_u64().unwrap() > 2);
    assert_eq!(&c.cmd("get_messages")["data"]["messages"][0], system);
    c.send(object! {"type":"prompt",message:"continue"});
    c.until("type", "agent_settled");
    let config = fs::read_to_string(c.dir.join("request")).unwrap();
    let payload = config
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap();
    let payload = json::parse(payload).unwrap();
    let request = json::parse(payload.as_str().unwrap()).unwrap();
    let prompt = request["messages"][0]["content"].as_str().unwrap();
    assert_eq!(request["messages"][0]["role"], "system");
    assert!(prompt.starts_with("base\n\nnew\ninstructions"));
    assert!(prompt.contains("expert coding assistant"));
    assert!(!prompt.contains("persist this") && !prompt.contains("revised section"));
}

#[test]
fn rpc_tree_sorts_legacy_iso_timestamps_chronologically() {
    let mut c = Client::configured("tree-iso-timestamps", ANSWER, |dir| {
        let mut entries = vec![
            object! {"type":"session",version:3,id:"tree-iso",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"root",parentId:Value::Null,message:{role:"user",content:"root"}},
        ];
        for (id, timestamp) in [
            ("middle", "2026-11-28T12:30Z"),
            ("oldest", "2026-11-27"),
            ("latest", "2026-11-29T00:00:00+0200"),
            ("before-middle", "2026-11-28T12:15:00Z"),
        ] {
            entries.push(
                object! {"type":"message",id:id,parentId:"root",timestamp:timestamp,
                message:{role:"user",content:id}},
            );
        }
        fs::write(
            dir.join("fixture-sessions/tree.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/tree.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    let response = c.cmd("get_tree");
    let siblings = &response["data"]["tree"][0]["children"];
    assert_eq!(
        siblings
            .members()
            .map(|node| node["entry"]["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["oldest", "before-middle", "middle", "latest"]
    );
}

#[test]
fn tree_resolves_labels_and_orders_siblings_by_instant() {
    let mut c = Client::configured("tree-labels", ANSWER, |dir| {
        let entries = [
            object! {"type":"session",version:3,id:"tree-source",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"later",parentId:"root",timestamp:"2026-01-01T01:00:00Z",message:object!{role:"user",content:"later"}},
            object! {"type":"message",id:"root",parentId:Value::Null,message:object!{role:"user",content:"root"}},
            object! {"type":"message",id:"earlier",parentId:"root",timestamp:"2026-01-01T02:00:00+02:00",message:object!{role:"user",content:"earlier"}},
            object! {"type":"label",id:"first",parentId:"earlier",targetId:"later",label:"original",timestamp:"t1"},
            object! {"type":"label",id:"replace",parentId:"first",targetId:"later",label:"renamed",timestamp:"t2"},
            object! {"type":"label",id:"set",parentId:"later",targetId:"root",label:"obsolete"},
            object! {"type":"label",id:"unset",parentId:"set",targetId:"root"},
            object! {"type":"custom",id:"self",parentId:"self"},
            object! {"type":"custom",id:"orphan",parentId:"missing"},
        ];
        fs::write(
            dir.join("fixture-sessions/tree.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    });
    c.send(object! {"type":"switch_session",sessionPath:"fixture-sessions/tree.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    let response = c.cmd("get_tree");
    let tree = &response["data"]["tree"];
    assert_eq!(response["success"], true);
    assert_eq!(
        tree.members()
            .map(|node| node["entry"]["id"].as_str().unwrap())
            .take(3)
            .collect::<Vec<_>>(),
        ["root", "self", "orphan"]
    );
    assert!(!tree[0].has_key("label") && !tree[0].has_key("labelTimestamp"));
    let siblings = &tree[0]["children"];
    assert_eq!(siblings[0]["entry"]["id"], "earlier");
    assert_eq!(siblings[1]["entry"]["id"], "later");
    assert_eq!(siblings[1]["label"], "renamed");
    assert_eq!(siblings[1]["labelTimestamp"], "t2");
    assert_eq!(
        siblings[0]["children"][0]["children"][0]["entry"]["id"],
        "replace"
    );
}

#[test]
fn restored_v2_messages_keep_summary_and_custom_metadata_in_rpc() {
    let mut c = Client::configured("legacy-projection", ANSWER, |dir| {
        let entries = [
            object! {"type":"session",version:2,id:"legacy-projection",cwd:dir.to_str().unwrap()},
            object! {"type":"message",id:"abc12345",parentId:Value::Null,message:object!{role:"user",content:"obsolete"}},
            object! {"type":"message",id:"def67890",parentId:"abc12345",message:object!{role:"hookMessage",content:"retained hook"}},
            object! {"type":"compaction",id:"checkpoint",parentId:"def67890",firstKeptEntryId:"def67890",summary:"earlier turns",tokensBefore:42,timestamp:"2026-01-01T00:00:00Z"},
            object! {"type":"branch_summary",id:"branch",parentId:"checkpoint",fromId:"abc12345",summary:"other path",timestamp:"2026-01-01T00:00:01Z"},
            object! {"type":"custom_message",id:"custom",parentId:"branch",customType:"annotation",display:false,details:object!{source:"test"},timestamp:"2026-01-01T00:00:02Z"},
            object! {"type":"message",id:"empty",parentId:"custom",message:object!{role:"user",content:Value::Null}},
        ];
        fs::write(
            dir.join("fixture-sessions/source.jsonl"),
            entries
                .iter()
                .map(Value::dump)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",sessionPath:"fixture-sessions/source.jsonl",id:"switch"},
    );
    assert_eq!(c.until("id", "switch")["success"], true);
    let response = c.cmd("get_messages");
    let messages = &response["data"]["messages"];
    assert_eq!(messages.len(), 5);
    assert_eq!(
        messages[0],
        object! {role:"compactionSummary",summary:"earlier turns",tokensBefore:42,timestamp:1767225600000u64}
    );
    assert_eq!(messages[1], object! {role:"custom",content:"retained hook"});
    assert_eq!(
        messages[2],
        object! {role:"branchSummary",summary:"other path",fromId:"abc12345",timestamp:1767225601000u64}
    );
    assert_eq!(
        messages[3],
        object! {role:"custom",customType:"annotation",content:Value::new_array(),display:false,details:object!{source:"test"},timestamp:1767225602000u64}
    );
    assert_eq!(
        messages[4],
        object! {role:"user",content:Value::new_array()}
    );
    let entries = c.cmd("get_entries");
    assert_eq!(entries["data"]["entries"][0]["id"], "abc12345");
    assert_eq!(entries["data"]["entries"][1]["id"], "def67890");
    assert_eq!(entries["data"]["entries"][1]["parentId"], "abc12345");
    assert_eq!(entries["data"]["entries"][1]["message"]["role"], "custom");
    assert!(entries["data"]["entries"][5]["message"]["content"].is_null());
    c.send(object! {"type":"prompt",message:"continue"});
    c.until("type", "agent_settled");
    let config = fs::read_to_string(c.dir.join("request")).unwrap();
    let data = config
        .lines()
        .find_map(|s| s.strip_prefix("data-binary = "))
        .unwrap();
    let payload = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
    let wire = &payload["messages"];
    assert_eq!(wire[1]["role"], "user");
    assert!(
        wire[1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with("<summary>\nearlier turns\n</summary>")
    );
    assert_eq!(wire[3]["role"], "user");
    assert!(
        wire[3]["content"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with("<summary>\nother path</summary>")
    );
}

#[test]
fn configured_shell_and_prefix_apply_to_rpc_and_model_tool_calls() {
    let mut c = Client::configured(
        "shell-settings",
        r#"
if [ -f called ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch called
    cat call
fi"#,
        |dir| {
            let executable = |path: std::path::PathBuf, script: &str| {
                fs::write(&path, script).unwrap();
                fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
            };
            executable(
                dir.join("custom shell"),
                "#!/bin/sh\nexport PI_PORT_SHELL_TEST=custom\nexec /bin/bash \"$@\"\n",
            );
            fs::create_dir(dir.join("bin")).unwrap();
            executable(
                dir.join("bin/local-helper"),
                "#!/bin/sh\nprintf '%s' \"$PI_PORT_SHELL_TEST-$PI_PORT_PREFIX_TEST\"\n",
            );
            fs::write(dir.join("settings.json"),object!{shellPath:"~/custom shell",shellCommandPrefix:"export PI_PORT_PREFIX_TEST=prefix"}.dump()).unwrap();
            let call = object! {id:"model-bash",function:object!{name:"bash",arguments:object!{command:"local-helper"}.dump()}};
            fs::write(dir.join("call"), chat_sse::tool_calls(vec![call])).unwrap();
        },
    );
    c.send(object! {"type":"bash",id:"direct",command:"local-helper"});
    let response = c.until("id", "direct");
    // The update and final response carry the same RPC ID.
    let response = if response["type"] == "response" {
        response
    } else {
        c.until("type", "response")
    };
    assert_eq!(response["data"]["output"], "custom-prefix");
    let messages = c.cmd("get_messages");
    assert_eq!(messages["data"]["messages"][0]["command"], "local-helper");
    c.send(object! {"type":"prompt",message:"run tool"});
    let end = c.until("type", "tool_execution_end");
    assert_eq!(end["result"]["content"][0]["text"], "custom-prefix");
    c.until("type", "agent_settled");
}

#[test]
fn rpc_reports_missing_custom_shell_and_keeps_the_session_available() {
    let mut c = Client::configured("missing-shell", ANSWER, |dir| {
        fs::write(
            dir.join("settings.json"),
            r#"{"shellPath":"~/missing-shell"}"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"bash",id:"missing",command:"echo ignored"});
    let result = c.until("id", "missing");
    assert_eq!(result["success"], false);
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .contains("Custom shell path not found:")
    );
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 0);
}

#[test]
fn rpc_bash_accepts_a_custom_shell_file_url() {
    let mut c = Client::configured("file-url-shell", ANSWER, |dir| {
        let shell = dir.join("custom shell");
        fs::write(&shell, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o700)).unwrap();
        let shell_url = url::Url::from_file_path(shell).unwrap();
        fs::write(
            dir.join("settings.json"),
            object! {shellPath: shell_url.as_str()}.dump(),
        )
        .unwrap();
    });
    c.send(object! {"type":"bash",id:"shell",command:"printf from-url"});
    let result = c.until("type", "response");
    assert_eq!(result["data"]["output"], "from-url");
}

#[test]
fn rpc_bash_validates_a_relative_shell_from_the_launch_directory() {
    let mut c = Client::configured("relative-shell", ANSWER, |dir| {
        let project = dir.join("project");
        fs::create_dir(&project).unwrap();
        let shell = project.join("custom-shell");
        fs::write(&shell, "#!/bin/sh\nprintf 'from-project'\n").unwrap();
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(
            dir.join("settings.json"),
            r#"{"shellPath":"./custom-shell"}"#,
        )
        .unwrap();
        let header =
            object! {"type":"session",version:3,id:"shell-dir",cwd:project.to_str().unwrap()};
        fs::write(
            dir.join("fixture-sessions/session.jsonl"),
            format!("{header}\n"),
        )
        .unwrap();
    });
    c.send(
        object! {"type":"switch_session",id:"open",sessionPath:"fixture-sessions/session.jsonl"},
    );
    assert_eq!(c.until("id", "open")["success"], true);
    c.send(object! {"type":"bash",id:"shell",command:"printf from-project"});
    let result = c.until("type", "response");
    assert_eq!(
        result["error"],
        "Custom shell path not found: ./custom-shell"
    );
    let launch_shell = c.dir.join("custom-shell");
    fs::write(&launch_shell, "#!/bin/sh\nprintf 'from-launch'\n").unwrap();
    fs::set_permissions(&launch_shell, fs::Permissions::from_mode(0o700)).unwrap();
    c.send(object! {"type":"bash",id:"retry",command:"printf ignored"});
    let result = c.until("type", "response");
    assert_eq!(result["data"]["output"], "from-project");
}

#[test]
fn switched_session_uses_its_workspace_for_tools_and_keeps_its_session_directory() {
    let mut c = Client::configured(
        "switch-workspace",
        "if [ -f called ]; then printf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}]}'; else touch called; cat call; fi",
        |dir| {
            let project = dir.join("project");
            let sessions = dir.join("transcripts");
            fs::create_dir(&project).unwrap();
            fs::create_dir(&sessions).unwrap();
            fs::write(project.join("marker"), "resumed workspace").unwrap();
            fs::write(dir.join("marker"), "original workspace").unwrap();
            let alias = dir.join("alias");
            std::os::unix::fs::symlink(&project, &alias).unwrap();
            fs::create_dir(project.join(".pi")).unwrap();
            fs::write(
                project.join(".pi/SYSTEM.md"),
                "canonical project system prompt",
            )
            .unwrap();
            let mut trust = Value::new_object();
            trust[dir.canonicalize().unwrap().to_str().unwrap()] = false.into();
            trust[project.canonicalize().unwrap().to_str().unwrap()] = true.into();
            fs::write(dir.join("trust.json"), trust.dump()).unwrap();
            for (id, cwd) in [("live", "discarded/../alias"), ("gone", "missing")] {
                let header = object! {"type":"session",version:3,id:id,cwd:cwd};
                fs::write(sessions.join(format!("{id}.jsonl")), format!("{header}\n")).unwrap();
            }
            let call = object! {id:"read-file",function:{name:"read",arguments:object!{path:"marker"}.dump()}};
            fs::write(dir.join("call"), chat_sse::tool_calls(vec![call])).unwrap();
        },
    );
    c.send(object! {"type":"switch_session",id:"open",sessionPath:"transcripts/live.jsonl"});
    assert_eq!(c.until("id", "open")["success"], true);
    c.send(object! {"type":"switch_session",id:"missing",sessionPath:"transcripts/gone.jsonl"});
    assert!(
        c.until("id", "missing")["error"]
            .as_str()
            .unwrap()
            .contains("Stored session working directory does not exist")
    );
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], "live");
    c.send(object! {"type":"prompt",message:"read marker"});
    let end = c.until("type", "tool_execution_end");
    assert_eq!(end["result"]["content"][0]["text"], "resumed workspace");
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(request.contains("canonical project system prompt"));
    for command in ["clone", "new_session"] {
        assert_eq!(c.cmd(command)["success"], true);
        let state = c.cmd("get_state");
        let file = std::path::Path::new(state["data"]["sessionFile"].as_str().unwrap());
        assert_eq!(
            file.parent().unwrap().canonicalize().unwrap(),
            c.dir.join("transcripts").canonicalize().unwrap()
        );
        if command == "clone" {
            let header = fs::read_to_string(&file).unwrap();
            let header = json::parse(header.lines().next().unwrap()).unwrap();
            assert_eq!(
                std::path::Path::new(header["cwd"].as_str().unwrap())
                    .canonicalize()
                    .unwrap(),
                c.dir.join("project").canonicalize().unwrap()
            );
        }
        c.send(object! {"type":"bash",id:"shell",command:"cat marker"});
        assert_eq!(
            c.until("type", "response")["data"]["output"],
            "resumed workspace"
        );
    }
    let before = c.cmd("get_state")["data"]["sessionId"].clone();
    let clone = c.cmd("clone");
    assert_eq!(
        clone["error"],
        "This session has not been saved yet. Send a message before cloning or forking it."
    );
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], before);
    let mut trust = Value::new_object();
    trust[c.dir.canonicalize().unwrap().to_str().unwrap()] = true.into();
    trust[c
        .dir
        .join("project")
        .canonicalize()
        .unwrap()
        .to_str()
        .unwrap()] = false.into();
    fs::write(c.dir.join("trust.json"), trust.dump()).unwrap();
    c.send(object! {"type":"switch_session",id:"reopen",sessionPath:"transcripts/live.jsonl"});
    assert_eq!(c.until("id", "reopen")["success"], true);
    c.send(object! {"type":"prompt",message:"current instructions"});
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(!request.contains("canonical project system prompt"));
}

#[test]
fn command_waiting_during_a_run_observes_deferred_prompts_before_idle() {
    let mut c = Client::configured("wait-deferred", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(dir.join("extensions/wait.ts"),r#"
export default pi => {
    let first = true;
    pi.on("agent_before_settle", async (_event,ctx) => {
        if (first) await ctx.ui.confirm("before", "Release the first run?");
    });
    pi.on("agent_settled", async (_event,ctx) => {
        if (!first) return;
        first = false;
        await ctx.ui.confirm("defer", "Submit a second prompt");
    });
    pi.registerCommand("watch", {handler:async (_args,ctx)=>{
        const idle=ctx.waitForIdle();
        ctx.ui.notify("watching");
        await idle;
        const users=ctx.sessionManager.getBranch().filter(e=>e.type==="message" && e.message.role==="user");
        ctx.ui.notify("users="+users.length);
    }});
};"#).unwrap();
    });
    c.send(object! {"type":"prompt",message:"first"});
    let before = c.until("method", "confirm");
    c.send(object! {"type":"prompt",message:"/watch",id:"watch"});
    assert_eq!(c.until("method", "notify")["message"], "watching");
    c.send(object! {"type":"extension_ui_response",id:before["id"].clone(),confirmed:true});
    let defer = c.until("method", "confirm");
    assert_eq!(defer["title"], "defer");
    c.send(object! {"type":"prompt",message:"second",id:"next"});
    c.send(object! {"type":"extension_ui_response",id:defer["id"].clone(),confirmed:true});
    assert_eq!(c.until("method", "notify")["message"], "users=2");
    assert_eq!(c.until("id", "watch")["data"]["disposition"], "handled");
}

#[test]
fn prompts_during_settled_handler_wait_then_execute_in_order() {
    let mut c = Client::configured("deferred-settled", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/settled.ts"),
            r#"import {appendFileSync} from "node:fs";
export default pi => {
    let first = true;
    pi.on("agent_settled", async (_event, ctx) => {
        if (first) {
            first = false;
            await ctx.ui.confirm("settled", "Release incoming prompts?");
        }
    });
    pi.registerCommand("inspect", {handler: async (_args, ctx) => {
        await ctx.ui.confirm("inspect", "Finish command?");
        appendFileSync("observed", "inspect\n");
    }});
    pi.on("input", event => { appendFileSync("observed", event.text+"\n"); });
};"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"prompt",id:"first",message:"first"});
    c.until("type", "agent_end");
    let dialog = c.until("method", "confirm");
    assert_eq!(dialog["title"], "settled");
    c.send(object! {"type":"abort",id:"already-idle"});
    assert_eq!(c.until("id", "already-idle")["success"], true);
    for (id, message) in [
        ("command", "/inspect"),
        ("second", "second"),
        ("third", "third"),
    ] {
        c.send(object! {"type":"prompt",id:id,message:message});
    }
    c.send(object! {"type":"get_state",id:"state"});
    let state = c.next();
    assert_eq!(state["id"], "state", "{state}");
    assert_eq!(state["data"]["isStreaming"], false);
    assert_eq!(state["data"]["pendingMessageCount"], 0);
    assert_eq!(
        fs::read_to_string(c.dir.join("observed")).unwrap(),
        "first\n"
    );
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),confirmed:true});
    c.until("type", "agent_settled");
    let command = c.until("method", "confirm");
    assert_eq!(command["title"], "inspect");
    assert_eq!(
        fs::read_to_string(c.dir.join("observed")).unwrap(),
        "first\n"
    );
    c.send(object! {"type":"extension_ui_response",id:command["id"].clone(),confirmed:true});
    assert_eq!(c.until("id", "command")["data"]["disposition"], "handled");
    for id in ["second", "third"] {
        assert_eq!(c.until("id", id)["data"]["disposition"], "started");
        c.until("type", "agent_settled");
    }
    assert_eq!(
        fs::read_to_string(c.dir.join("observed")).unwrap(),
        "first\ninspect\nsecond\nthird\n"
    );
}

#[test]
fn rpc_abort_signals_the_javascript_provider_and_keeps_the_host_available() {
    let mut c = Client::with_args(
        "provider-stream-abort",
        "exit 8",
        command_test_node,
        &[
            "-e",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/provider-stream.mjs"
            ),
            "--provider",
            "scripted",
            "--model",
            "demo",
            "--tools",
            "read",
        ],
    );
    c.send(object! {"type":"prompt",message:"cancel"});
    loop {
        let update = c.until("type", "message_update");
        assert!(!update.has_key("message"));
        assert!(!update["assistantMessageEvent"].has_key("partial"));
        assert_eq!(update["usage"]["totalTokens"], 14);
        if update["assistantMessageEvent"]["type"] == "text_delta" {
            break;
        }
    }
    c.send(object! {"type":"abort",id:"cancelled"});
    let ended = c.until("type", "turn_end");
    assert_eq!(ended["message"]["stopReason"], "aborted");
    assert_eq!(ended["message"]["content"][0]["text"], "partial");
    assert_eq!(ended["message"]["errorMessage"], "fixture observed abort");
    c.until("type", "agent_settled");
    c.send(object! {"type":"prompt",message:"again"});
    let next = c.until("type", "turn_end");
    assert_eq!(next["message"]["stopReason"], "stop");
    assert_eq!(next["message"]["content"][0]["text"], "partial");
}

#[test]
fn rpc_abort_delivers_cancelled_turn_end_before_agent_settles() {
    let mut c = Client::configured(
        "extension-turn-end-cancel",
        r#"
if [ ! -f waiting ]; then
    touch waiting
    printf '%s\n\n' 'data: {"choices":[{"delta":{"content":"partial"}}]}'
    exec sleep 30
fi
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
"#,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("extensions/cancel.ts"),r#"
        import {appendFileSync} from "node:fs";
        export default pi=>{
          pi.on("turn_end",(event,ctx)=>{
            const stored=ctx.sessionManager.getEntry(event.messageEntryId);
            appendFileSync("turn-log", JSON.stringify({outcome:event.outcome,signal:ctx.signal?.aborted,
              reason:stored.message.stopReason,id:event.messageEntryId,results:event.toolResultEntryIds})+"\n");
            if (event.outcome==="aborted")
              return {entries:[{type:"custom_message",customType:"cancel-note",display:false,content:"preserve partial work"}],continue:true};
          });
        };"#).unwrap();
        },
    );
    let header =
        object! {"type":"session",version:3,id:"aborted-session",cwd:c.dir.to_str().unwrap()};
    let file = c.dir.join("saved.jsonl");
    fs::write(&file, format!("{header}\n")).unwrap();
    c.send(object! {"type":"switch_session",sessionPath:"saved.jsonl",id:"open"});
    assert_eq!(c.until("id", "open")["success"], true);
    c.send(object! {"type":"prompt",message:"wait"});
    c.until("type", "message_update");
    c.send(object! {"type":"abort",id:"stop"});
    let mut observed_turn = false;
    let mut ack = false;
    let mut settled = false;
    while !ack || !settled {
        let event = c.next();
        if event["id"] == "stop" {
            ack = event["success"] == true;
        }
        if event["type"] == "turn_end" {
            assert_eq!(event["message"]["stopReason"], "aborted");
            observed_turn = true;
        }
        if event["type"] == "agent_settled" {
            assert!(observed_turn);
            settled = true;
        }
    }
    let log = fs::read_to_string(c.dir.join("turn-log")).unwrap();
    let first = json::parse(log.trim()).unwrap();
    assert_eq!(first["outcome"], "aborted");
    assert_eq!(first["reason"], "aborted");
    assert_eq!(first["signal"], true);
    assert_eq!(first["results"].len(), 0);
    let entries = c.cmd("get_entries");
    assert!(
        entries["data"]["entries"]
            .members()
            .any(|e| e["id"] == first["id"] && e["message"]["stopReason"] == "aborted")
    );
    assert!(
        entries["data"]["entries"]
            .members()
            .any(|e| e["customType"] == "cancel-note")
    );
    let disk = fs::read_to_string(file).unwrap();
    let persisted = disk
        .lines()
        .skip(1)
        .map(|line| json::parse(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(entries["data"]["entries"], Value::from(persisted));
    c.send(object! {"type":"prompt",message:"resume"});
    c.until("type", "agent_settled");
    let log = fs::read_to_string(c.dir.join("turn-log")).unwrap();
    let turns = log
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[1]["outcome"], "completed");
    assert_eq!(turns[1]["signal"], false);
}

#[test]
fn abort_during_tool_preparation_skips_unprepared_calls() {
    let mut c = Client::configured(
        "parallel-prepare-abort",
        r#"
printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"first","function":{"name":"bash","arguments":"{\"command\":\"touch first-done\"}"}},{"index":1,"id":"second","function":{"name":"bash","arguments":"{\"command\":\"touch second-done\"}"}}]},"finish_reason":"tool_calls"}]}'
"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/delay.js"),
                r#"
export default pi => pi.on("tool_call", async event => {
 if (event.toolCallId === "first") await new Promise(resolve => setTimeout(resolve, 700));
});
"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"run"});
    assert_eq!(
        c.until("type", "tool_execution_start")["toolCallId"],
        "first"
    );
    c.send(object! {"type":"abort",id:"cancel"});
    let deadline = Instant::now() + FIXTURE_WAIT;
    let mut acknowledged = false;
    let mut ended = false;
    let mut started_second = false;
    while !acknowledged || !ended {
        let event = c.read_before(deadline, "preparation cancellation");
        started_second |=
            event["type"] == "tool_execution_start" && event["toolCallId"] == "second";
        if event["id"] == "cancel" {
            acknowledged = true;
            assert_eq!(event["success"], true);
        }
        if event["type"] == "agent_end" {
            ended = true;
        }
    }
    assert!(!started_second);
    assert!(!c.dir.join("first-done").exists());
    assert!(!c.dir.join("second-done").exists());
}

#[test]
fn abort_during_mixed_batch_preparation_skips_unprepared_calls() {
    let mut c = Client::configured(
        "parallel-mixed-prepare-abort",
        r#"
printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"first","function":{"name":"probe","arguments":"{}"}},{"index":1,"id":"second","function":{"name":"bash","arguments":"{\"command\":\"touch second-done\"}"}}]},"finish_reason":"tool_calls"}]}'
"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/delay.js"),
                r#"
import {appendFileSync} from "node:fs";
export default pi => {
  pi.on("tool_call", async event => {
    if (event.toolCallId === "first") await new Promise(resolve => setTimeout(resolve, 700));
  });
  pi.registerTool({
    name: "probe", label: "Probe", description: "Mixed preparation fixture",
    parameters: {type: "object"},
    async execute() {
      appendFileSync("first-done", "");
      return {content: [{type: "text", text: "probe"}], details: {}};
    }
  });
};
"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"run"});
    assert_eq!(
        c.until("type", "tool_execution_start")["toolCallId"],
        "first"
    );
    c.send(object! {"type":"abort",id:"cancel"});
    let deadline = Instant::now() + FIXTURE_WAIT;
    let mut acknowledged = false;
    let mut ended = false;
    let mut started_second = false;
    let mut results = Vec::new();
    while !acknowledged || !ended {
        let event = c.read_before(deadline, "mixed preparation cancellation");
        started_second |=
            event["type"] == "tool_execution_start" && event["toolCallId"] == "second";
        if event["type"] == "message_end" && event["message"]["role"] == "toolResult" {
            results.push((
                event["message"]["toolCallId"].as_str().unwrap().to_owned(),
                event["message"]["isError"].as_bool().unwrap(),
                event["message"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_lowercase(),
            ));
        }
        if event["id"] == "cancel" {
            acknowledged = true;
            assert_eq!(event["success"], true);
        }
        if event["type"] == "agent_end" {
            ended = true;
        }
    }
    assert!(!started_second);
    assert!(!c.dir.join("first-done").exists());
    assert!(!c.dir.join("second-done").exists());
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, "first");
    assert!(results[0].1);
    assert!(results[0].2.contains("aborted"), "{}", results[0].2);
}

#[test]
fn abort_cancels_all_parallel_shell_calls() {
    let mut c = Client::configured(
        "parallel-shell-abort",
        r#"
printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"bash","arguments":"{\"command\":\"printf ready; sleep 10; touch a-done\"}"}},{"index":1,"id":"b","function":{"name":"bash","arguments":"{\"command\":\"printf ready; sleep 10; touch b-done\"}"}}]},"finish_reason":"tool_calls"}]}'
"#,
        |_| {},
    );
    c.send(object! {"type":"prompt",message:"run"});
    let first = c.until("type", "tool_execution_start");
    let second = c.until("type", "tool_execution_start");
    assert_eq!(first["toolCallId"], "a");
    assert_eq!(second["toolCallId"], "b");
    let mut ready = Vec::new();
    while ready.len() < 2 {
        let event = c.next();
        if event["type"] == "tool_execution_update"
            && event["partialResult"]["content"][0]["text"] == "ready"
        {
            let id = event["toolCallId"].as_str().unwrap().to_owned();
            if !ready.contains(&id) {
                ready.push(id);
            }
        }
    }
    c.send(object! {"type":"abort",id:"cancel"});
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    let mut ends = Vec::new();
    let mut acknowledged = false;
    while ends.len() < 2 || !acknowledged {
        let event = c.read_before(deadline, "parallel shell cancellation");
        if event["type"] == "tool_execution_end" {
            assert_eq!(event["isError"], true);
            assert_eq!(
                event["result"]["content"][0]["text"],
                "ready\n\nCommand aborted"
            );
            ends.push(event["toolCallId"].as_str().unwrap().to_owned());
        }
        if event["id"] == "cancel" {
            assert_eq!(event["success"], true);
            acknowledged = true;
        }
    }
    ends.sort();
    assert_eq!(ends, ["a", "b"]);
    assert!(!c.dir.join("a-done").exists());
    assert!(!c.dir.join("b-done").exists());
}

#[test]
fn abort_during_parallel_tool_preparation_finalizes_results_in_source_order() {
    let mut c = Client::configured(
        "parallel-preparation-abort",
        r#"
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
        |dir| {
            command_test_node(dir);
            fs::create_dir_all(dir.join("extensions")).unwrap();
            fs::write(
                dir.join("extensions/stress.js"),
                include_str!("fixtures/tool_scheduler_stress.mjs"),
            )
            .unwrap();
            let prep = dir.join("prep-hold");
            let calls = vec![
                object! {id:"w0",function:{name:"stress",arguments:"{}"}},
                object! {id:"w1",function:{name:"stress",arguments:"{}"}},
                object! {id:"w2",function:{name:"stress",arguments:object!{label:"w2"}.dump()}},
                object! {id:"w3",function:{name:"stress",arguments:object!{label:"w3"}.dump()}},
                object! {id:"hold",function:{name:"stress",arguments:object!{label:"hold",prep:prep.display().to_string()}.dump()}},
                object! {id:"w6",function:{name:"stress",arguments:object!{label:"w6"}.dump()}},
                object! {id:"w7",function:{name:"stress",arguments:object!{label:"w7"}.dump()}},
            ];
            fs::write(dir.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"go"});
    let mut events = Vec::new();
    loop {
        let event = c.next();
        let started_hold = event["type"] == "tool_execution_start" && event["toolCallId"] == "hold";
        events.push(event);
        if started_hold {
            break;
        }
    }
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    while !c.dir.join("prep-hold").exists() {
        assert!(
            Instant::now() < deadline,
            "tool_call preparation hook did not start"
        );
        thread::sleep(Duration::from_millis(10));
    }
    c.send(object! {"type":"abort",id:"cancel"});
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    let mut acknowledged = false;
    let mut settled = false;
    while !acknowledged || !settled {
        let event = c.read_before(deadline, "parallel preparation cancellation");
        if event["id"] == "cancel" {
            assert_eq!(event["success"], true);
            acknowledged = true;
        }
        if event["type"] == "agent_settled" {
            settled = true;
        }
        events.push(event);
    }

    let starts: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_start")
        .map(|event| event["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(starts, ["w0", "w1", "w2", "w3", "hold"]);

    let mut ends: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_end")
        .map(|event| {
            (
                event["toolCallId"].as_str().unwrap().to_owned(),
                event["isError"].as_bool().unwrap(),
                event["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
        })
        .collect();
    ends.sort_unstable();
    assert_eq!(
        ends.iter()
            .map(|(id, _, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["hold", "w0", "w1", "w2", "w3"]
    );
    for (id, is_error, text) in &ends {
        assert!(is_error, "{id}: {text}");
        if id.starts_with('w') && id != "w0" && id != "w1" {
            assert_eq!(text, "Operation aborted", "{id}");
        } else if id == "w0" || id == "w1" {
            assert!(text.starts_with("Validation failed"), "{id}: {text}");
        } else {
            assert_eq!(text, "Operation aborted");
        }
    }

    let results: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "toolResult")
        .map(|event| {
            (
                event["message"]["toolCallId"].as_str().unwrap().to_owned(),
                event["message"]["isError"].as_bool().unwrap(),
                event["message"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
        })
        .collect();
    assert_eq!(
        results
            .iter()
            .map(|(id, _, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["w0", "w1", "w2", "w3", "hold"]
    );
    assert!(results.iter().all(|(_, is_error, _)| *is_error));
    for (id, _, text) in &results {
        if id == "w0" || id == "w1" {
            assert!(text.starts_with("Validation failed"), "{id}: {text}");
        } else {
            assert_eq!(text, "Operation aborted", "{id}");
        }
    }
    assert!(!c.dir.join("ready-w6").exists());
    assert!(!c.dir.join("ready-w7").exists());
}

#[test]
fn abort_mixed_parallel_batch_ends_nested_calls_before_their_codemode_parent() {
    let mut c = Client::with_args(
        "parallel-mixed-abort",
        r#"
printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"bash","arguments":"{\"command\":\"printf ready; sleep 10; touch a-done\"}"}},{"index":1,"id":"b","function":{"name":"probe","arguments":"{}"}},{"index":2,"id":"script","function":{"name":"codemode","arguments":"{\"code\":\"text(await tools.bash({command:\\\"printf nestedready; sleep 10\\\"}));\"}"}}]},"finish_reason":"tool_calls"}]}'
"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/probe.js"),
                r#"
export default pi => {
  pi.registerTool({
    name: "probe", label: "Probe", description: "Mixed abort fixture",
    parameters: {type: "object"},
    async execute(id, args, signal, update) {
      update({content: [{type: "text", text: "waiting"}]});
      await new Promise(resolve => signal.addEventListener("abort", resolve, {once: true}));
      throw Error("probe aborted seen");
    }
  });
};
"#,
            )
            .unwrap();
        },
        &["--tools", "bash,probe,codemode"],
    );
    c.send(object! {"type":"prompt",message:"run"});
    let mut ready = Vec::new();
    while ready.len() < 3 {
        let event = c.next();
        if event["type"] == "tool_execution_update" {
            let text = event["partialResult"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            if matches!(text.as_str(), "ready" | "waiting" | "nestedready")
                && !ready.contains(&text)
            {
                ready.push(text);
            }
        }
    }
    c.send(object! {"type":"abort",id:"cancel"});
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    let mut ends = Vec::new();
    let mut results = Vec::new();
    let mut acknowledged = false;
    while ends.len() < 4 || results.len() < 3 || !acknowledged {
        let event = c.read_before(deadline, "mixed parallel cancellation");
        if event["type"] == "tool_execution_end" {
            assert_eq!(event["isError"], true);
            ends.push(event["toolCallId"].as_str().unwrap().to_owned());
        }
        if event["type"] == "message_end" && event["message"]["role"] == "toolResult" {
            results.push((
                event["message"]["toolCallId"].as_str().unwrap().to_owned(),
                event["message"]["isError"].as_bool().unwrap(),
            ));
        }
        if event["id"] == "cancel" {
            assert_eq!(event["success"], true);
            acknowledged = true;
        }
    }
    let nested_end = ends.iter().position(|id| id == "script/1").unwrap();
    let parent_end = ends.iter().position(|id| id == "script").unwrap();
    assert!(nested_end < parent_end, "ends: {ends:?}");
    assert_eq!(results, [("a".into(), true), ("b".into(), true), ("script".into(), true)]);
    assert!(!c.dir.join("a-done").exists());
}

#[test]
fn rpc_abort_reaches_an_extension_tool_and_preserves_its_module_state() {
    let mut c = Client::configured(
        "extension-abort",
        r#"
if [ -f second ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    if [ -f first ]; then touch second; else touch first; fi
    printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"id":"ext","function":{"name":"waiter","arguments":"{}"},"index":0}]},"finish_reason":"tool_calls"}]}'
fi"#,
        |dir| {
            let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|p| p.join("node"))
                .find(|p| p.is_file())
                .unwrap();
            std::os::unix::fs::symlink(node, dir.join("node")).unwrap();
            fs::create_dir(dir.join("extensions")).unwrap();
            fs::write(dir.join("extensions/waiter.ts"),r#"
export default pi => {
    let aborted=false;
    pi.registerTool({name:"waiter",description:"Wait for cancellation",parameters:{type:"object",properties:{}},
        async execute(id, args, signal, update) {
            if (!aborted) {
                update({content:[{type:"text",text:"waiting"}]});
                await new Promise(resolve=>signal.addEventListener("abort",resolve,{once:true}));
                aborted=true;
                throw Error("Extension received cancellation");
            }
            return {content:[{type:"text",text:"resumed"}]};
        }
    });
};"#).unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"wait"});
    assert_eq!(
        c.until("type", "tool_execution_update")["partialResult"]["content"][0]["text"],
        "waiting"
    );
    c.send(object! {"type":"abort",id:"cancel"});
    let end = c.until("type", "tool_execution_end");
    assert_eq!(end["isError"], true);
    assert_eq!(
        end["result"]["content"][0]["text"],
        "Extension received cancellation"
    );
    assert_eq!(c.until("id", "cancel")["success"], true);
    c.send(object! {"type":"prompt",message:"try again"});
    assert_eq!(
        c.until("type", "tool_execution_end")["result"]["content"][0]["text"],
        "resumed"
    );
    c.until("type", "agent_settled");
}

#[test]
fn terminating_tool_batch_still_delivers_a_queued_follow_up() {
    let mut c = Client::configured(
        "terminate-queued",
        r#"
if [ ! -f called ]; then
    touch called
    printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"id":"blocked","function":{"name":"write","arguments":"{\"path\":\"out\",\"content\":\"unused\"}"},"index":0}]},"finish_reason":"tool_calls"}]}'
else
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"follow-up received"},"finish_reason":"stop"}]}'
fi"#,
        |dir| {
            let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|d| d.join("node"))
                .find(|p| p.is_file())
                .unwrap();
            std::os::unix::fs::symlink(node, dir.join("node")).unwrap();
            fs::create_dir(dir.join("extensions")).unwrap();
            fs::write(
                dir.join("extensions/block.ts"),
                r#"
import {existsSync} from "node:fs";
import {setTimeout} from "node:timers/promises";
export default pi => pi.on("tool_call", async () => {
    while (!existsSync("release")) await setTimeout(10);
    return {block:true,terminate:true,reason:"finished"};
});
"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"begin"});
    c.until("type", "tool_execution_start");
    c.send(object! {"type":"follow_up",message:"queued message",id:"next"});
    assert_eq!(c.until("id", "next")["data"]["disposition"], "queued");
    fs::write(c.dir.join("release"), "").unwrap();
    c.until("type", "agent_settled");
    assert!(!c.dir.join("out").exists());
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    assert!(
        messages
            .members()
            .any(|m| m["role"] == "user" && m["content"][0]["text"] == "queued message")
    );
    assert_eq!(
        c.cmd("get_last_assistant_text")["data"]["text"],
        "follow-up received"
    );
}

fn command_test_node(dir: &std::path::Path) {
    let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("node"))
        .find(|p| p.is_file())
        .unwrap();
    std::os::unix::fs::symlink(node, dir.join("node")).unwrap();
    fs::create_dir(dir.join("extensions")).unwrap();
}

#[test]
fn extension_context_reads_the_current_typed_model_catalog_and_auth_status() {
    let mut c = Client::configured("registry-reads", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(dir.join("auth.json"),r#"{"github-copilot":{"type":"oauth","access":"fixture","refresh":"fixture","expires":5000000000000,"availableModelIds":["claude-fable-5"]}}"#).unwrap();
        fs::write(dir.join("models.json"),r#"{"providers":{"local":{"name":"Local models","api":"openai-completions","baseUrl":"http://local","apiKey":"private-config-key","models":[{"id":"one","headers":{"x-private":"private-header"}}]},"unavailable":{"api":"openai-completions","baseUrl":"http://local","apiKey":"${ABSENT_TEST_KEY}","models":[{"id":"two"}]}}}"#).unwrap();
        fs::write(
            dir.join("extensions/registry.ts"),
            r#"
import {writeFileSync} from "node:fs";
export default pi => {
    const inspect = async (event, ctx) => {
        const r = ctx.modelRegistry;
        pi.registerVirtualModel({provider:"temporary-registry",id:"dynamic",name:"Dynamic",route(){}});
        const registered = r.find("temporary-registry","dynamic");
        const dynamic = !!registered && r.getAvailable().includes(registered);
        const typedDynamic = (await r.getAvailableOfType("chat","temporary-registry")).includes(r.find("temporary-registry","dynamic"));
        pi.unregisterVirtualModel("temporary-registry","dynamic");
        const typedRemoved = (await r.getAvailableOfType("chat","temporary-registry")).length === 0;
        const local = r.find("local","one");
        const classifier = r.findOfType("classifier","typesafe","jev-latest");
        writeFileSync("inspected",JSON.stringify({
            local, dynamic:dynamic && !r.find("temporary-registry","dynamic"),
            typedDynamic, typedRemoved,
            auth:r.getProviderAuthStatus("local"), missing:r.getProviderAuthStatus("absent"),
            name:r.getProviderDisplayName("local"),oauth:r.isUsingOAuth({provider:"local"}),
            matches:local === r.getModelOfType("chat","local","one"),
            typed:!!classifier && r.getModelsOfType("classifier","typesafe").includes(classifier),
            copilot:r.getAvailable().filter(m=>m.provider==="github-copilot").map(m=>m.id),
            unlisted:!!r.find("github-copilot","claude-fable-5.1"),
            visible:r.getAvailable().some(m=>m.provider==="local"),
            unavailable:r.hasConfiguredAuth({provider:"unavailable"}),
            known:r.getAll().some(m=>m.provider==="unavailable"), error:r.getError()
        }));
    };
    pi.on("session_start",inspect);
    pi.registerCommand("inspect",{handler:inspect});
};"#,
        )
        .unwrap();
    });
    c.cmd("get_state");
    let read = || json::parse(&fs::read_to_string(c.dir.join("inspected")).unwrap()).unwrap();
    let first = read();
    assert_eq!(first["name"], "Local models");
    assert_eq!(
        first["auth"],
        object! {configured:true,source:"models_json_key"}
    );
    assert_eq!(first["missing"], object! {configured:false});
    assert!(
        [
            "matches",
            "typed",
            "visible",
            "known",
            "dynamic",
            "unlisted",
            "typedDynamic",
            "typedRemoved"
        ]
        .iter()
        .all(|&key| first[key] == true),
        "{first}"
    );
    assert_eq!(first["oauth"], false);
    assert_eq!(first["copilot"], json::array!["claude-fable-5"]);
    assert_eq!(first["unavailable"], false);
    assert!(!first.has_key("error"));
    assert!(!first.dump().contains("private-"));
    fs::write(c.dir.join("models.json"), "{bad").unwrap();
    c.send(object! {"type":"prompt",id:"inspect",message:"/inspect"});
    assert_eq!(c.until("id", "inspect")["success"], true);
    let changed = json::parse(&fs::read_to_string(c.dir.join("inspected")).unwrap()).unwrap();
    assert!(!changed.has_key("local"));
    assert!(changed["error"].as_str().unwrap().contains("models.json"));
}

#[test]
fn extension_commands_discover_collisions_and_handle_rpc_dialogs_without_a_model() {
    let mut c = Client::launch(
        "extension-commands",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::create_dir_all(dir.join("prompts")).unwrap();
            fs::write(dir.join("prompts/demo.md"), "demo prompt").unwrap();
            fs::create_dir_all(dir.join("skills/demo")).unwrap();
            fs::write(
                dir.join("skills/demo/SKILL.md"),
                "---\nname: demo\ndescription: Demo skill\n---\nDetails",
            )
            .unwrap();
            fs::write(dir.join("extensions/a.ts"),r#"
export default pi=>{
 pi.registerCommand("registry",{handler:(_,ctx)=>ctx.ui.notify(JSON.stringify(pi.getCommands()))});
 pi.registerCommand("ask",{description:"first",handler:async(args,ctx)=>{
   if(!ctx.isIdle() || ctx.mode!=="rpc" || !ctx.hasUI) throw Error("invalid command context");
   const ui=ctx.ui;
   const terminalOnly=()=>{throw Error("unexpected terminal callback")};
   ui.onTerminalInput(terminalOnly)();
   ui.setWorkingMessage("reading");
   ui.setWorkingVisible(false);
   ui.setWorkingIndicator({frames:["."]});
   ui.setHiddenThinkingLabel("thinking");
   ui.setFooter(terminalOnly);
   ui.setHeader(terminalOnly);
   ui.addAutocompleteProvider(terminalOnly);
   ui.setEditorComponent(terminalOnly);
   ui.setToolsExpanded(true);
   const themeResult=ui.setTheme("light");
   if(themeResult.success || themeResult.error !== "Theme switching not supported in RPC mode"
      || ui.getAllThemes().length || ui.getTheme("light") !== undefined || ui.getToolsExpanded()
      || ui.getEditorComponent() !== undefined || await ui.custom(terminalOnly) !== undefined) throw Error("wrong RPC UI fallback");
   ctx.ui.setTitle("Working");
   ctx.ui.setWidget("factory",()=>{throw Error("RPC cannot render components")});
   ctx.ui.setWidget("status",["first","second"],{placement:"aboveEditor"});
   ctx.ui.setWidget("status",undefined);
   ctx.ui.pasteToEditor("draft");
   const value=await ctx.ui.input("Question",args);
   const ok=await ctx.ui.confirm("Confirm",value);
   ctx.ui.notify(ctx.sessionManager.getSessionId()+":"+value+":"+ok,"info");
 }});
 pi.registerCommand("timeout",{handler:async(args,ctx)=>ctx.ui.notify(String(await ctx.ui.select("choose",["a"],{timeout:20})))});
 pi.registerCommand("fail",{handler:()=>{throw Error("fixture failure")}});
};"#).unwrap();
            fs::write(dir.join("extensions/b.js"),r#"export default pi=>pi.registerCommand("ask",{description:"second",handler:(args,ctx)=>ctx.ui.notify(args)});"#).unwrap();
        },
        &[],
        false,
    );
    let listed = c.cmd("get_commands")["data"]["commands"].clone();
    let first = listed.members().find(|c| c["name"] == "ask:1").unwrap();
    assert_eq!(first["description"], "first");
    assert_eq!(first["source"], "extension");
    assert_eq!(first["sourceInfo"]["scope"], "user");
    assert!(
        listed
            .members()
            .any(|c| c["name"] == "ask:2" && c["description"] == "second")
    );
    c.send(object! {"type":"prompt",message:"/registry",id:"registry"});
    let notice = c.until("method", "notify");
    let from_extension = json::parse(notice["message"].as_str().unwrap()).unwrap();
    assert_eq!(from_extension, listed);
    assert!(
        from_extension
            .members()
            .any(|cmd| cmd["name"] == "demo" && cmd["source"] == "prompt")
    );
    assert!(
        from_extension
            .members()
            .any(|cmd| cmd["name"] == "skill:demo" && cmd["source"] == "skill")
    );
    c.until("id", "registry");
    c.send(object! {"type":"prompt",message:"/ask:1  preserve spaces",id:"ask"});
    let title = c.next();
    assert_eq!(title["method"], "setTitle", "{title}");
    assert_eq!(title["title"], "Working");
    let widget = c.until("method", "setWidget");
    assert_eq!(widget["widgetKey"], "status");
    assert_eq!(widget["widgetLines"], json::array!["first", "second"]);
    assert_eq!(widget["widgetPlacement"], "aboveEditor");
    let cleared = c.until("method", "setWidget");
    assert_eq!(cleared["widgetKey"], "status");
    assert!(!cleared.has_key("widgetLines"));
    assert_eq!(c.until("method", "set_editor_text")["text"], "draft");
    let input = c.until("method", "input");
    assert_eq!(input["placeholder"], " preserve spaces");
    assert_eq!(c.cmd("get_state")["success"], true);
    c.send(object! {"type":"extension_ui_response",id:input["id"].clone(),value:"answer"});
    let confirm = c.until("method", "confirm");
    assert_eq!(confirm["message"], "answer");
    c.send(object! {"type":"extension_ui_response",id:confirm["id"].clone(),confirmed:true});
    assert_eq!(
        c.until("method", "notify")["message"],
        "controlled:answer:true"
    );
    assert_eq!(c.until("id", "ask")["data"]["disposition"], "handled");
    c.send(object! {"type":"prompt",message:"/timeout",id:"timeout"});
    assert_eq!(c.until("method", "notify")["message"], "undefined");
    assert_eq!(c.until("id", "timeout")["success"], true);
    c.send(object! {"type":"steer",message:"/ask:2",id:"queue"});
    assert!(
        c.until("id", "queue")["error"]
            .as_str()
            .unwrap()
            .contains("cannot be queued")
    );
    c.send(object! {"type":"prompt",message:"/fail",id:"failure"});
    assert_eq!(
        c.until("type", "extension_error")["error"],
        "fixture failure"
    );
    assert_eq!(c.until("id", "failure")["data"]["disposition"], "handled");
    assert!(c.cmd("get_messages")["data"]["messages"].is_empty());
    assert!(!c.dir.join("request").exists());
}

#[test]
fn extension_command_can_release_a_running_tool_in_the_same_module() {
    let mut c = Client::configured(
        "extension-command-busy",
        r#"
if [ -f called ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch called
    printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"id":"t","function":{"name":"waiting","arguments":"{}"},"index":0}]},"finish_reason":"tool_calls"}]}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/shared.ts"),
                r#"
export default pi=>{
 let release;
 pi.on("input",(event,ctx)=>{
     if(event.text.startsWith("/release")) return {action:"handled"};
     if(!ctx.isIdle()) return {action:"transform",text:event.streamingBehavior+" "+event.text};
 });
 pi.registerTool({name:"waiting",description:"Wait",parameters:{type:"object",properties:{}},
   async execute(id,args,signal,update,ctx){
    if(ctx.isIdle() || !ctx.hasUI || ctx.mode!=="rpc" || ctx.sessionManager.getSessionId()!=="controlled" || !ctx.getSystemPrompt() || ctx.waitForIdle) throw Error("wrong tool context");
    if(!await ctx.ui.confirm("Run tool?","Continue")) throw Error("dialog cancelled");
    const result=new Promise(resolve=>release=resolve);
    update({content:[{type:"text",text:"ready"}]});
    return {content:[{type:"text",text:await result}]};
   }});
 pi.registerCommand("release",{handler:async(args,ctx)=>{
     release(ctx.isIdle()?"idle":args);
     await ctx.waitForIdle();
     if (!ctx.isIdle() || ctx.sessionManager.getBranch().at(-1).message.content[0].text !== "done") throw Error("stale session");
     ctx.ui.notify(JSON.stringify(ctx.getContextUsage()));
 }});
};"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",message:"start"});
    let dialog = c.until("method", "confirm");
    assert_eq!(dialog["title"], "Run tool?");
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),confirmed:true});
    c.until("type", "tool_execution_update");
    c.send(object! {"type":"prompt",message:"correction",streamingBehavior:"steer",id:"steer"});
    assert_eq!(c.until("id", "steer")["data"]["disposition"], "queued");
    c.send(object! {"type":"follow_up",message:"extra",id:"follow"});
    assert_eq!(c.until("id", "follow")["data"]["disposition"], "queued");
    let cleared = c.cmd("clear_queue");
    assert_eq!(cleared["data"]["steering"][0], "steer correction");
    assert_eq!(cleared["data"]["followUp"][0], "followUp extra");
    c.send(object! {"type":"prompt",message:"/release released",id:"release"});
    let mut handled = false;
    let mut settled = false;
    let mut notified = false;
    while !handled || !settled || !notified {
        let event = c.next();
        if event["method"] == "notify" {
            let usage = json::parse(event["message"].as_str().unwrap()).unwrap();
            assert!(usage["contextWindow"].as_u64().unwrap() > 0);
            assert!(usage["tokens"].is_number() && usage["percent"].is_number());
            notified = true;
        }
        if event["id"] == "release" {
            assert_eq!(event["data"]["disposition"], "handled");
            handled = true;
        }
        if event["type"] == "agent_settled" {
            settled = true;
        }
    }
    assert!(
        c.cmd("get_messages")["data"]["messages"]
            .members()
            .any(|m| m["role"] == "toolResult" && m["content"][0]["text"] == "released")
    );
}

#[test]
fn input_hooks_chain_transformations_and_intercept_rpc_before_authentication() {
    let mut c = Client::launch(
        "input-hooks",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("extensions/input.ts"),r#"
export default pi=>{
    pi.on("input",event=>{
        if(event.text==="skip") throw Error("fixture input error");
        const values=[];
        const unsubscribe=pi.events.on("reply",value=>values.push(value));
        pi.events.emit("question",event.text);
        unsubscribe();
        if(values.join()!==event.text) throw Error("missing cross-extension reply");

        return {action:"transform",text:"changed "+event.text,images:[]};
    });
    pi.on("input",async(event,ctx)=>{
        if(event.source!=="rpc" || event.streamingBehavior!==undefined) throw Error("wrong input source");
        if(event.text==="skip"){
            if(await ctx.ui.confirm("Consume",event.images[0].data)) return {action:"handled"};
        }
        if(event.images?.length===0) return {action:"transform",text:event.text+" again"};
    });
};
"#).unwrap();
            fs::write(
                dir.join("extensions/bus.ts"),
                r#"export default pi=>{
        const unsubscribe=pi.events.on("question",()=>pi.events.emit("reply","expired"));
        unsubscribe();
        pi.events.on("question",async()=>{throw Error("isolated subscriber failure")});
        pi.events.on("question",value=>pi.events.emit("reply",value));
    };"#,
            )
            .unwrap();
        },
        &[],
        false,
    );
    c.send(object! {"type":"prompt",id:"test",message:"skip",images:vec![object!{"type":"image",data:"aQ==",mimeType:"image/png"}]});
    assert_eq!(
        c.until("type", "extension_error")["error"],
        "fixture input error"
    );
    let dialog = c.until("method", "confirm");
    assert_eq!(dialog["message"], "aQ==");
    assert_eq!(c.cmd("get_state")["success"], true);
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),confirmed:true});
    assert_eq!(c.until("id", "test")["data"]["disposition"], "handled");
    c.send(object! {"type":"follow_up",id:"queue",message:"queued"});
    assert_eq!(c.until("id", "queue")["data"]["disposition"], "queued");
    assert_eq!(
        c.cmd("clear_queue")["data"]["followUp"][0],
        "changed queued again"
    );
    assert!(c.cmd("get_messages")["data"]["messages"].is_empty());
    assert!(!c.dir.join("request").exists());
}

#[test]
fn message_end_waits_for_rpc_dialog_before_publishing_and_saving() {
    let mut c = Client::configured("message-review", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/review.ts"),
            r#"
export default pi=>{
    pi.on("message_end",({message})=>{
        if(message.role==="assistant")throw Error("first reviewer unavailable");
    });
    pi.on("message_end",async({message},ctx)=>{
        if(message.role==="assistant"){
            const text=await ctx.ui.input("Review answer",message.content[0].text);
            return {message:{...message,content:[{type:"text",text}]}};
        }
    });
};
"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"prompt",message:"review"});
    let error = c.until("type", "extension_error");
    assert_eq!(error["event"], "message_end");
    assert_eq!(error["error"], "first reviewer unavailable");
    let input = c.until("method", "input");
    assert_eq!(input["placeholder"], "answer");
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], true);
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 2);
    c.send(object! {"type":"extension_ui_response",id:input["id"].clone(),value:"approved"});
    assert_eq!(
        c.until("type", "message_end")["message"]["content"][0]["text"],
        "approved"
    );
    c.until("type", "agent_settled");
    assert_eq!(
        c.cmd("get_messages")["data"]["messages"][2]["content"][0]["text"],
        "approved"
    );
}

#[test]
fn context_with_system_can_remove_the_prompt_and_tools_for_one_request() {
    let mut c = Client::configured("context-remove-head", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/context.ts"),
            r#"export default pi=>{
            pi.on("context",()=>{throw Error("filter failed")});
            pi.on("context_with_system",({messages})=>{
                if(messages.at(-1).content[0].text==="first") messages.shift();
            });
        };"#,
        )
        .unwrap();
    });
    for text in ["first", "second"] {
        c.send(object! {"type":"prompt",message:text});
        let failed = c.until("type", "extension_error");
        assert_eq!(failed["error"], "filter failed");
        if text == "first" {
            let warning = c.until("type", "extension_error");
            assert_eq!(warning["event"], "context_with_system");
            assert!(
                warning["error"]
                    .as_str()
                    .unwrap()
                    .contains("removed the leading system message")
            );
        }
        c.until("type", "agent_settled");
        let config = fs::read_to_string(c.dir.join("request")).unwrap();
        let line = config
            .lines()
            .find_map(|l| l.strip_prefix("data-binary = "))
            .unwrap();
        let body = json::parse(json::parse(line).unwrap().as_str().unwrap()).unwrap();
        if text == "first" {
            assert!(body["tools"].is_empty());
            assert_eq!(body["messages"].len(), 1);
            assert_eq!(body["messages"][0]["role"], "user");
        } else {
            assert!(!body["tools"].is_empty());
            assert!(matches!(
                body["messages"][0]["role"].as_str(),
                Some("system" | "developer")
            ));
        }
    }
    assert_eq!(c.cmd("get_messages")["data"]["messages"].len(), 5);
}

#[test]
fn rpc_session_hooks_route_dialogs_to_the_active_session() {
    let mut c = Client::configured("session-dialogs", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(dir.join("extensions/sessions.ts"),r#"
import {appendFileSync,existsSync} from "node:fs";
export default pi=>{
 const loadedAfterShutdown=existsSync("outgoing-complete");
 pi.on("session_before_switch",(event,ctx)=>{
   if(event.reason==="new" || event.targetSessionFile==="fixture-sessions/missing.jsonl")return {cancel:true};
   if(event.targetSessionFile!=="fixture-sessions/saved.jsonl")throw Error("missing switch destination");
 });
 pi.on("session_before_switch",event=>appendFileSync("permitted",event.reason+"\n"));
 for (const type of ["session_start","session_shutdown"]) {
  pi.on(type,async(event,ctx)=>{
   const id=ctx.sessionManager.getSessionId();
   const answer=await ctx.ui.input(event.reason,id);
   if(type==="session_shutdown" && event.reason==="resume") appendFileSync("outgoing-complete","done");
   appendFileSync("observed",JSON.stringify({event,id,answer,loadedAfterShutdown,name:pi.getSessionName(),idle:ctx.isIdle(),mode:ctx.mode})+"\n");
  });
 }
};"#).unwrap();
        fs::write(
            dir.join("fixture-sessions/saved.jsonl"),
            r#"{"type":"session","version":3,"id":"saved","cwd":"."}
{"type":"session_info","id":"n","parentId":null,"name":"  Saved title  "}
"#,
        )
        .unwrap();
    });
    let startup = c.until("method", "input");
    assert_eq!(startup["title"], "startup");
    c.send(
        object! {"type":"switch_session",id:"switch",sessionPath:"fixture-sessions/saved.jsonl"},
    );
    c.send(object! {"type":"extension_ui_response",id:startup["id"].clone(),value:"started"});
    for answer in ["outgoing", "incoming"] {
        let dialog = c.until("method", "input");
        assert_eq!(dialog["title"], "resume");
        let expected = if answer == "outgoing" {
            "controlled"
        } else {
            "saved"
        };
        assert_eq!(c.cmd("get_state")["data"]["sessionId"], expected);
        assert!(c.cmd("get_messages")["data"]["messages"].is_array());
        c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:answer});
    }
    assert_eq!(c.until("id", "switch")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], "saved");
    c.send(
        object! {"type":"switch_session",id:"missing",sessionPath:"fixture-sessions/missing.jsonl"},
    );
    assert_eq!(c.until("id", "missing")["data"], object! {cancelled:true});
    assert_eq!(c.cmd("new_session")["data"]["cancelled"], true);
    assert_eq!(c.cmd("get_state")["data"]["sessionId"], "saved");
    assert_eq!(
        fs::read_to_string(c.dir.join("permitted")).unwrap(),
        "resume\n"
    );
    drop(c.child.stdin.take());
    assert!(c.child.wait().unwrap().success());
    let records: Vec<_> = fs::read_to_string(c.dir.join("observed"))
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    assert_eq!(records.len(), 4);
    for (r, (kind, reason, id, answer)) in records.iter().zip([
        ("session_start", "startup", "controlled", Some("started")),
        ("session_shutdown", "resume", "controlled", Some("outgoing")),
        ("session_start", "resume", "saved", Some("incoming")),
        ("session_shutdown", "quit", "saved", None),
    ]) {
        assert_eq!(r["event"]["type"], kind);
        assert_eq!(r["event"]["reason"], reason);
        assert_eq!(r["id"], id);
        assert_eq!(r["loadedAfterShutdown"], id == "saved");
        assert_eq!(r["answer"].as_str(), answer);
        assert_eq!(r["name"].as_str(), (id == "saved").then_some("Saved title"));
        assert_eq!(r["idle"], true);
        assert_eq!(r["mode"], "rpc");
    }
    assert_eq!(
        records[1]["event"]["targetSessionFile"],
        c.dir
            .join("fixture-sessions/saved.jsonl")
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
    );
    assert!(!records[2]["event"].has_key("previousSessionFile"));
}

#[test]
fn closing_rpc_input_releases_an_open_startup_dialog() {
    let mut c = Client::configured("session-dialog-eof", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/start.ts"),
            r#"
import {writeFileSync} from "node:fs";
export default pi=>pi.on("session_start",async(_e,ctx)=>{
 const confirmed=await ctx.ui.confirm("Start?","OK");
 writeFileSync("confirmed",String(confirmed));
});"#,
        )
        .unwrap();
    });
    assert_eq!(c.until("method", "confirm")["title"], "Start?");
    drop(c.child.stdin.take());
    assert!(c.child.wait().unwrap().success());
    assert_eq!(
        fs::read_to_string(c.dir.join("confirmed")).unwrap(),
        "false"
    );
}

#[test]
fn selection_hooks_see_updated_model_level_and_session_name() {
    check_selection_hooks(false);
    check_selection_hooks(true);
}

fn check_selection_hooks(streaming: bool) {
    let mut c = Client::configured("selection-hooks", ANSWER, |dir| {
        command_test_node(dir);
        if streaming {
            fs::write(dir.join("extensions/hold.ts"),
                r#"export default pi=>pi.on("agent_start",async(_e,ctx)=>{await ctx.ui.input("Hold active run");});"#).unwrap();
        }
        let models = vec![
            object! {id:"a",reasoning:true},
            object! {id:"b",reasoning:false},
        ];
        fs::write(dir.join("models.json"),object!{providers:object!{local:object!{apiKey:"fixture",api:"openai-completions",baseUrl:"https://local.invalid/v1",models:models}}}.dump()).unwrap();
        fs::write(dir.join("settings.json"),object!{defaultProvider:"local",defaultModel:"a",defaultThinkingLevel:"low",enabledModels:vec!["local/a:low","local/b"]}.dump()).unwrap();
        fs::write(dir.join("extensions/selection.ts"),r#"
import {appendFileSync} from "node:fs";
export default pi=>{
 for(const type of ["thinking_level_select","model_select","session_info_changed"]) {
   pi.on(type,(event,ctx)=>appendFileSync("selection-events",JSON.stringify({
     scope:ctx.scopedModels.map(({model,thinkingLevel})=>({id:model.id,provider:model.provider,thinkingLevel})),type,apiLevel:pi.getThinkingLevel(),level:ctx.thinkingLevel,id:ctx.model.id,previousLevel:event.previousLevel,
     previousId:event.previousModel?.id,source:event.source,name:ctx.sessionManager.getSessionName(),apiName:pi.getSessionName(),
     selected:event.model?.id ?? event.level ?? event.name
   })+"\n"));
 }
};"#).unwrap();
    });
    let dialog = if streaming {
        c.send(object! {"type":"prompt", message:"start streaming"});
        let request = c.until("method", "input");
        assert_eq!(request["title"], "Hold active run");
        assert_eq!(c.cmd("get_state")["data"]["isStreaming"], true);
        Some(request["id"].clone())
    } else {
        None
    };
    for _ in 0..2 {
        c.send(object! {"type":"set_model",provider:"local",modelId:"b",id:"set"});
        assert_eq!(c.until("id", "set")["success"], true);
    }
    assert_eq!(c.cmd("cycle_model")["data"]["model"]["id"], "a");
    for _ in 0..2 {
        c.send(object! {"type":"set_thinking_level",id:"level",level:"high"});
        assert_eq!(c.until("id", "level")["success"], true);
    }
    c.send(object! {"type":"set_session_name",id:"name",name:"  Review  "});
    assert_eq!(c.until("id", "name")["success"], true);
    let mut records: Vec<_> = fs::read_to_string(c.dir.join("selection-events"))
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    for record in &mut records {
        assert_eq!(record.remove("apiLevel"), record["level"]);
        assert_eq!(record.remove("apiName"), record["name"]);
        assert_eq!(
            record.remove("scope"),
            json::array![
                object! {id:"a",provider:"local",thinkingLevel:"low"},
                object! {id:"b",provider:"local"}
            ]
        );
    }
    assert_eq!(
        records,
        [
            object! {"type":"thinking_level_select",level:"off",id:"b",previousLevel:"low",selected:"off"},
            object! {"type":"model_select",level:"off",id:"b",previousId:"a",source:"set",selected:"b"},
            object! {"type":"thinking_level_select",level:"low",id:"a",previousLevel:"off",selected:"low"},
            object! {"type":"model_select",level:"low",id:"a",previousId:"b",source:"cycle",selected:"a"},
            object! {"type":"thinking_level_select",level:"high",id:"a",previousLevel:"low",selected:"high"},
            object! {"type":"session_info_changed",level:"high",id:"a",name:"Review",selected:"Review"}
        ]
    );
    if let Some(dialog) = dialog {
        c.send(object! {"type":"extension_ui_response",id:dialog,value:"continue"});
        c.until("type", "agent_end");
    }
}

#[test]
fn rpc_session_names_trim_ecmascript_whitespace() {
    let mut c = Client::new("session-name-whitespace", ANSWER);
    c.send(object! {"type":"set_session_name",name:"\u{feff}",id:"empty"});
    let rejected = c.until("id", "empty");
    assert_eq!(rejected["success"], false);
    assert_eq!(rejected["error"], "Session name cannot be empty");
    assert!(!c.cmd("get_state")["data"].has_key("sessionName"));

    c.send(object! {"type":"set_session_name",name:"\u{feff} Demo \u{feff}",id:"name"});
    assert_eq!(c.until("type", "session_info_changed")["name"], "Demo");
    assert_eq!(c.until("id", "name")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["sessionName"], "Demo");

    c.send(object! {"type":"set_session_name",name:"\u{85}Demo\u{85}",id:"nel"});
    assert_eq!(
        c.until("type", "session_info_changed")["name"],
        "\u{85}Demo\u{85}"
    );
    assert_eq!(c.until("id", "nel")["success"], true);
    assert_eq!(
        c.cmd("get_state")["data"]["sessionName"],
        "\u{85}Demo\u{85}"
    );
}

#[test]
fn extension_command_reads_the_live_session_name_after_rpc_rename() {
    let mut c = Client::configured("live-session-name", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/session-name.ts"),
            r#"export default pi => pi.registerCommand("inspect-name", {
 handler: async (_, ctx) => {
   const before = ctx.sessionManager.getSessionName();
   await ctx.ui.input("Rename while waiting");
   ctx.ui.notify([before, ctx.sessionManager.getSessionName(), pi.getSessionName()].join("|"));
 },
});"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"set_session_name",name:"before",id:"initial"});
    assert_eq!(c.until("id", "initial")["success"], true);
    c.send(object! {"type":"prompt",message:"/inspect-name",id:"inspect"});
    let dialog = c.until("method", "input");
    c.send(object! {"type":"set_session_name",name:"after",id:"updated"});
    assert_eq!(c.until("id", "updated")["success"], true);
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"continue"});
    assert_eq!(c.until("method", "notify")["message"], "before|after|after");
    assert_eq!(c.until("id", "inspect")["data"]["disposition"], "handled");
}

#[test]
fn extension_command_reads_live_model_and_thinking_level_after_rpc_changes() {
    let mut c = Client::with_args(
        "live-model-thinking",
        ANSWER,
        |dir| {
            command_test_node(dir);
            let config = object! {providers:{fixture:{apiKey:"fixture",baseUrl:"http://localhost.invalid",
            models:vec![object!{id:"a"},object!{id:"b",reasoning:true}]}}};
            fs::write(dir.join("models.json"), config.dump()).unwrap();
            fs::write(
                dir.join("extensions/model-context.ts"),
                r#"export default pi => pi.registerCommand("inspect-model", {
 handler: async (_, ctx) => {
   const before = [ctx.model.id, ctx.thinkingLevel];
   await ctx.ui.input("Change model while waiting");
   ctx.ui.notify([...before, ctx.model.id, ctx.thinkingLevel, pi.getThinkingLevel()].join("|"));
 },
});"#,
            )
            .unwrap();
        },
        &["--model", "fixture/a", "--thinking", "off"],
    );
    c.send(object! {"type":"prompt",message:"/inspect-model",id:"inspect"});
    let dialog = c.until("method", "input");
    c.send(object! {"type":"set_model",provider:"fixture",modelId:"b",id:"model"});
    assert_eq!(c.until("id", "model")["success"], true);
    c.send(object! {"type":"set_thinking_level",level:"high",id:"thinking"});
    assert_eq!(c.until("id", "thinking")["success"], true);
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"continue"});
    assert_eq!(c.until("method", "notify")["message"], "a|off|b|high|high");
    assert_eq!(c.until("id", "inspect")["data"]["disposition"], "handled");
}

#[test]
fn session_name_notification_can_wait_for_input_after_rpc_command_completes() {
    let mut c = Client::configured("name-notification", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/notify.ts"),
            r#"
export default pi=>pi.on("session_info_changed",async(event,ctx)=>{
 if(event.name !== "working")return;
 const answer=await ctx.ui.input("Renamed",pi.getSessionName());
 ctx.ui.notify(answer+" "+pi.getSessionName());
});"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"set_session_name",id:"rename",name:"working"});
    let dialog = c.until("method", "input");
    assert_eq!(dialog["placeholder"], "working");
    assert_eq!(c.until("id", "rename")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["sessionName"], "working");
    c.send(object! {"type":"set_session_name",id:"second",name:"finished"});
    assert_eq!(c.until("id", "second")["success"], true);
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"received"});
    assert_eq!(c.until("method", "notify")["message"], "received finished");
}

#[test]
fn model_hook_can_await_an_open_thinking_notification() {
    let mut c = Client::configured("model-awaits-thinking", ANSWER, |dir| {
        command_test_node(dir);
        fs::write(dir.join("extensions/order.ts"),r#"
export default pi=>{
 let answer;
 pi.on("thinking_level_select",(_event,ctx)=>{ answer=ctx.ui.input("Level changed"); return answer; });
 pi.on("model_select",async(_event,ctx)=>{ if(answer)ctx.ui.notify("Model selected: "+await answer); });
};"#).unwrap();
    });
    c.send(object! {"type":"set_model",provider:"openrouter",modelId:"deepseek/deepseek-chat",id:"plain"});
    // The startup model can support reasoning. Acknowledge any resulting level change.
    loop {
        let event = c.next();
        if event["method"] == "input" {
            c.send(object! {"type":"extension_ui_response",id:event["id"].clone(),value:"plain"});
        }
        if event["id"] == "plain" {
            assert_eq!(event["success"], true);
            break;
        }
    }
    c.send(object! {"type":"set_model",provider:"openrouter",modelId:"aion-labs/aion-3.5",id:"reasoning"});
    let dialog = c.until("method", "input");
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"ready"});
    assert_eq!(
        c.until("method", "notify")["message"],
        "Model selected: ready"
    );
    assert_eq!(c.until("id", "reasoning")["success"], true);
}

#[test]
fn running_session_connects_mcp_tools_after_external_oauth_sign_in() {
    let script = r#"#!/bin/sh
set -eu
request=$(mktemp ./curl-input.XXXXXX)
trap 'rm -f "$request"' EXIT
cat > "$request"
case " $* " in
  *" --include "*)
    if ! grep -q 'authorization: Bearer fresh-token' "$request"; then
      echo attempt >> challenges
      printf 'HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer\r\n\r\n'
    elif grep -q initialize "$request" && ! grep -q notifications "$request"; then
      printf 'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n%s' '{"jsonrpc":"2.0","id":1,"result":{"serverInfo":{"name":"fixture","version":"1"},"protocolVersion":"2025-06-18","instructions":"Consult the lunar catalog.\nPrivate second line.","capabilities":{"tools":{},"resources":{}}}}'
    elif grep -q tools/list "$request"; then
      printf 'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n%s' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"available_now","inputSchema":{"type":"object"}}]}}'
    elif grep -q resources/list "$request"; then
      printf 'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n%s' '{"jsonrpc":"2.0","id":3,"result":{"resources":[{"name":"document","uri":"fixture://document"}]}}'
    else
      printf 'HTTP/1.1 202 Accepted\r\n\r\n'
    fi ;;
  *)
    cp "$request" model-request
    if [ -e list-resources ]; then
      rm list-resources
      printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"id":"list","function":{"name":"list_mcp_resources","arguments":"{}"},"index":0}]},"finish_reason":"tool_calls"}]}'
      exit 0
    fi
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}' ;;
esac"#;
    let mut c = Client::configured("oauth-reconnect", script, |dir| {
        let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
        fs::write(
            dir.join("mcp.json"),
            object!{mcpServers:{docs:{url:"https://mcp.invalid/docs",exposure:"direct",toolExposure:{other:"deferred"}},
                local:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"echo"},exposure:"deferred"}}}.dump(),
        )
        .unwrap();
    });
    let path = c.dir.join("oauth.jsonl");
    fs::write(
        &path,
        format!(
            "{}\n",
            object! {"type":"session",version:3,id:"oauth",cwd:c.dir.canonicalize().unwrap().to_str().unwrap()}.dump()
        ),
    )
    .unwrap();
    // Each session discovers direct servers asynchronously. A settled model turn
    // has observed its catalog, while the switch acknowledgement can arrive earlier.
    c.send(object! {"type":"prompt",message:"inspect the initial catalog"});
    c.until("type", "agent_settled");
    c.send(object! {"type":"switch_session",id:"disk",sessionPath:path.to_str().unwrap()});
    assert_eq!(c.until("id", "disk")["success"], true);
    c.send(object! {"type":"prompt",message:"inspect the switched catalog"});
    c.until("type", "agent_settled");
    assert_eq!(
        fs::read_to_string(c.dir.join("challenges")).unwrap(),
        "attempt\nattempt\n"
    );
    c.send(object! {"type":"prompt",id:"rpc-login",message:"/mcp login docs"});
    let notice = c.until("type", "extension_ui_request");
    assert_eq!(notice["notifyType"], "error");
    assert_eq!(
        notice["message"],
        "Signing in to MCP server \"docs\" requires interactive mode."
    );
    assert_eq!(c.until("id", "rpc-login")["data"]["disposition"], "handled");
    let stale = object! {access_token:"stale",refresh_token:"first"};
    let rotated = object! {access_token:"stale",refresh_token:"second"};
    for (tokens, challenges, signed_in) in [
        (Value::Null, 1, false),
        (stale, 2, false),
        (rotated.clone(), 3, false),
        (rotated, 3, false),
        (Value::Null, 4, false),
        (object! {access_token:"fresh-token"}, 4, true),
    ] {
        let mut store = Value::new_object();
        if !tokens.is_null() {
            store["mcp__docs|https://mcp.invalid/docs"] = object! {tokens:tokens};
        }
        fs::write(c.dir.join("mcp-auth.json"), store.dump()).unwrap();
        c.send(object! {"type":"prompt",message:"list tools"});
        c.until("type", "agent_settled");
        let request = fs::read_to_string(c.dir.join("model-request")).unwrap();
        assert_eq!(request.contains("mcp__docs__available_now"), signed_in);
        assert_eq!(request.contains("Consult the lunar catalog."), signed_in);
        assert!(!request.contains("Private second line."));
        assert_eq!(
            fs::read_to_string(c.dir.join("challenges")).unwrap(),
            "attempt\n".repeat(challenges + 1)
        );
    }
    c.send(object! {"type":"prompt",id:"reconnect-docs",message:"/mcp reconnect docs"});
    let notice = c.until("type", "extension_ui_request");
    assert_eq!(notice["notifyType"], "info", "{notice}");
    assert_eq!(
        c.until("id", "reconnect-docs")["data"]["disposition"],
        "handled"
    );
    fs::write(c.dir.join("list-resources"), []).unwrap();
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], false);
    c.send(object! {"type":"prompt",id:"list-resources",message:"list resources"});
    let deadline = Instant::now() + Duration::from_secs(30);
    let result = loop {
        let event = c.read_before(deadline, "resource-list tool result");
        if event["id"] == "list-resources" && event["type"] == "response" {
            assert_eq!(event["success"], true, "{event}");
        }
        if event["type"] == "tool_execution_end" {
            break event;
        }
        assert_ne!(
            event["type"], "agent_end",
            "Turn ended without a resource-list tool result: {event}"
        );
    };
    let rows = &result["result"]["structuredContent"]["resources"];
    assert_eq!(rows.len(), 2, "{result}");
    assert_eq!(rows[0]["server"], "docs");
    assert_eq!(rows[1]["server"], "local");
    c.until("type", "agent_settled");
    let history = c.cmd("get_entries");
    let updates = history["data"]["entries"]
        .members()
        .filter(|m| {
            m["message"]["sections"]["mcp_servers"]
                .as_str()
                .is_some_and(|text| text.contains("Consult the lunar catalog."))
        })
        .count();
    assert_eq!(updates, 1);
    let messages = c.cmd("get_messages");
    assert!(
        messages["data"]["messages"]
            .members()
            .any(|m| m["sections"].has_key("mcp_servers"))
    );
    c.send(object! {"type":"export_html",id:"html",outputPath:"oauth.html"});
    assert_eq!(c.until("id", "html")["success"], true);
    let exported = exported_session_data(&fs::read_to_string(c.dir.join("oauth.html")).unwrap());
    assert!(
        exported["systemPrompt"]
            .as_str()
            .unwrap()
            .contains("Consult the lunar catalog.")
    );
    assert!(
        exported["tools"]
            .members()
            .any(|t| t["name"] == "mcp__docs__available_now")
    );
    c.send(object! {"type":"prompt",id:"logout",message:"/mcp logout docs"});
    let notice = c.until("type", "extension_ui_request");
    assert_eq!(notice["message"], "Signed out of MCP server \"docs\".");
    assert_eq!(c.until("id", "logout")["data"]["disposition"], "handled");
    let auth = fs::read_to_string(c.dir.join("mcp-auth.json")).unwrap_or_default();
    assert!(!auth.contains("fresh-token"));
    c.send(object! {"type":"prompt",id:"status",message:"/mcp"});
    let notice = c.until("type", "extension_ui_request");
    assert!(
        notice["message"]
            .as_str()
            .unwrap()
            .contains("docs: needs sign-in")
    );
    assert_eq!(c.until("id", "status")["success"], true);
    c.send(object! {"type":"export_html",id:"logged-out",outputPath:"logged-out.html"});
    assert_eq!(c.until("id", "logged-out")["success"], true);
    let exported =
        exported_session_data(&fs::read_to_string(c.dir.join("logged-out.html")).unwrap());
    assert!(
        !exported["tools"]
            .members()
            .any(|t| t["name"] == "mcp__docs__available_now")
    );
    assert!(
        !exported["systemPrompt"]
            .as_str()
            .unwrap()
            .contains("Consult the lunar catalog.")
    );
    fs::write(
        c.dir.join("mcp-auth.json"),
        object! {"mcp__docs|https://mcp.invalid/docs": {tokens:{access_token:"fresh-token"}}}
            .dump(),
    )
    .unwrap();
    c.send(object! {"type":"prompt",message:"list restored tools"});
    c.until("type", "agent_end");
    let request = fs::read_to_string(c.dir.join("model-request")).unwrap();
    assert!(request.contains("mcp__docs__available_now"));
    assert!(request.contains("Consult the lunar catalog."));
    assert!(!request.contains("Private second line."));
}

#[test]
fn extension_command_aborts_active_generation_and_leaves_next_prompt_usable() {
    let mut c = Client::configured(
        "command-abort",
        r#"
if [ -f started ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch started
    printf 'data: {"choices":[{"delta":{"content":"partial"}}]}\n\n'
    exec sleep 30
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/cancel.ts"),
                r#"export default pi => {
            pi.registerCommand("stop", {handler:(_args,ctx)=>ctx.abort()});
        };"#,
            )
            .unwrap();
        },
    );
    c.send(object! {"type":"prompt",id:"idle",message:"/stop"});
    assert_eq!(c.until("id", "idle")["data"]["disposition"], "handled");
    c.send(object! {"type":"prompt",message:"first"});
    c.until("type", "message_update");
    c.send(object! {"type":"prompt",id:"stop",message:"/stop"});
    let mut stopped = false;
    let mut handled = false;
    let mut settled = false;
    while !stopped || !handled || !settled {
        let event = c.next();
        if event["type"] == "agent_end" {
            let reply = &event["messages"][2];
            assert_eq!(reply["content"][0]["text"], "partial");
            assert_eq!(reply["stopReason"], "aborted");
            stopped = true;
        } else if event["id"] == "stop" {
            assert_eq!(event["data"]["disposition"], "handled");
            handled = true;
        } else if event["type"] == "agent_settled" {
            settled = true;
        }
    }
    c.send(object! {"type":"prompt",message:"second"});
    let end = c.until("type", "agent_end");
    assert_eq!(end["messages"][1]["content"][0]["text"], "done");
}

#[test]
fn extension_shutdown_flushes_command_or_turn_and_runs_quit_hook_with_stdin_open() {
    for command in [true, false] {
        let mut c = Client::configured(
            if command { "quit-command" } else { "quit-turn" },
            ANSWER,
            |dir| {
                command_test_node(dir);
                fs::write(
                    dir.join("extensions/quit.ts"),
                    r#"import {appendFileSync} from "node:fs";
export default pi=>{
 pi.registerCommand("finish",{handler:(_args,ctx)=>ctx.shutdown()});
 pi.registerCommand("ask",{handler:async(_args,ctx)=>{ await ctx.ui.input("Waiting"); }});
 pi.on("message_end",(event,ctx)=>{if(event.message.role==="assistant") ctx.shutdown()});
 pi.on("session_shutdown",event=>appendFileSync("shutdown-reason",event.reason+"\n"));
};"#,
                )
                .unwrap();
            },
        );
        if command {
            c.send(object! {"type":"prompt",id:"ask",message:"/ask"});
            c.until("method", "input");
        }
        c.send(object! {"type":"prompt",id:"p",message:if command {"/finish"} else {"hello"}});
        let response = c.until("id", "p");
        assert_eq!(
            response["data"]["disposition"],
            if command { "handled" } else { "started" }
        );
        if command {
            c.until("id", "ask");
        } else {
            assert_eq!(
                c.until("type", "agent_end")["messages"][2]["content"][0]["text"],
                "answer"
            );
            c.until("type", "agent_settled");
        }
        assert!(matches!(
            c.output.recv_timeout(RESPONSIVE_WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(c.child.wait().unwrap().success());
        assert_eq!(
            fs::read_to_string(c.dir.join("shutdown-reason")).unwrap(),
            "quit\n"
        );
    }
}

#[test]
fn extension_settings_follow_trust_migrations_and_live_rpc_changes() {
    for trusted in [false, true] {
        let mut c = Client::with_args(
            if trusted {
                "settings-approved"
            } else {
                "settings-denied"
            },
            ANSWER,
            |dir| {
                command_test_node(dir);
                fs::create_dir(dir.join(".pi")).unwrap();
                fs::write(dir.join("settings.json"),r#"{"queueMode":"one-at-a-time","websockets":false,"skills":{"enableSkillCommands":true,"customDirectories":[]},"retry":{"maxDelayMs":75,"maxRetries":2}}"#).unwrap();
                fs::write(
                    dir.join(".pi/settings.json"),
                    r#"{"retry":{"maxRetries":4},"enableSkillCommands":false}"#,
                )
                .unwrap();
                fs::write(
                    dir.join("extensions/settings.js"),
                    r#"
                export default pi => pi.on("session_info_changed", async (_,ctx) => {
                    const original = pi.getSettings();
                    const copy = pi.getSettings();
                    copy.retry.maxRetries = 99;
                    await ctx.ui.input("Settings captured");
                    ctx.ui.notify(JSON.stringify([original,pi.getSettings()]));
                });
            "#,
                )
                .unwrap();
            },
            &[if trusted { "--approve" } else { "--no-approve" }],
        );
        c.send(object! {"type":"set_session_name",id:"rename",name:"settings"});
        let dialog = c.until("method", "input");
        assert_eq!(c.until("id", "rename")["success"], true);
        let path = c.dir.join("settings.json");
        let mut external = json::parse(&fs::read_to_string(&path).unwrap()).unwrap();
        external["retry"]["maxRetries"] = 8.into();
        fs::write(&path, external.dump()).unwrap();
        for (kind, changes) in [
            ("set_auto_retry", object! {enabled:false}),
            ("set_auto_compaction", object! {enabled:false}),
            ("set_steering_mode", object! {mode:"all"}),
            ("set_follow_up_mode", object! {mode:"all"}),
        ] {
            let mut cmd = changes;
            cmd["type"] = kind.into();
            cmd["id"] = kind.into();
            c.send(cmd);
            assert_eq!(c.until("id", kind)["success"], true);
        }
        c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"ok"});
        let result = c.until("method", "notify");
        let views = json::parse(result["message"].as_str().unwrap()).unwrap();
        let mut expected = object! {steeringMode:"one-at-a-time",transport:"sse",enableSkillCommands:!trusted,retry:{maxRetries:if trusted {4} else {2},provider:{maxRetryDelayMs:75}}};
        assert_eq!(views[0], expected);
        expected["steeringMode"] = "all".into();
        expected["followUpMode"] = "all".into();
        expected["compaction"]["enabled"] = false.into();
        expected["retry"]["enabled"] = false.into();
        assert_eq!(views[1], expected);
    }
}

#[test]
fn skill_read_failures_report_the_path_and_preserve_direct_and_queued_input() {
    let mut c = Client::configured("skill-reread", ANSWER, |dir| {
        for folder in ["skills/alpha", "skills/beta"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(
            dir.join("skills/alpha/SKILL.md"),
            "---\nname: reread\ndescription: Demo\n---\nLoaded",
        )
        .unwrap();
        std::os::unix::fs::symlink("../alpha/SKILL.md", dir.join("skills/beta/SKILL.md")).unwrap();
    });
    let response = c.cmd("get_commands");
    let commands: Vec<_> = response["data"]["commands"]
        .members()
        .filter(|c| c["sourceInfo"]["source"] != "builtin")
        .collect();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0]["name"], "skill:reread");
    let path = commands[0]["sourceInfo"]["path"].as_str().unwrap().to_owned();
    let skill = c.dir.join("skills/alpha/SKILL.md");
    assert_eq!(std::path::Path::new(&path).canonicalize().unwrap(), skill.canonicalize().unwrap());
    fs::write(&skill, "---\ndescription: [broken\n---\nInvalid").unwrap();
    c.send(object! {"type":"steer",id:"queue",message:"/skill:reread queued"});
    let failure = c.until("type", "extension_error");
    assert_eq!(failure["event"], "skill_expansion");
    assert_eq!(failure["extensionPath"], path.as_str());
    assert_eq!(
        c.until("type", "queue_update")["steering"][0],
        "/skill:reread queued"
    );
    assert_eq!(c.until("id", "queue")["success"], true);
    fs::remove_file(&skill).unwrap();
    c.send(object! {"type":"prompt",message:"/skill:reread direct"});
    c.until("type", "extension_error");
    c.until("type", "agent_start");
    c.until("type", "agent_settled");
    let messages = c.cmd("get_messages")["data"]["messages"].clone();
    let users: Vec<_> = messages
        .members()
        .filter(|m| m["role"] == "user")
        .map(|m| m["content"][0]["text"].as_str())
        .collect();
    assert_eq!(
        users,
        [Some("/skill:reread direct"), Some("/skill:reread queued")]
    );
}

#[test]
fn radius_rpc_refreshes_gateway_models_without_blocking_or_overwriting_other_providers() {
    let mut client = Client::launch(
        "radius-gateway",
        r#"#!/usr/bin/env python3
import sys,json
assert sys.argv[-1]=="https://radius.pi.dev/v1/config"
assert "Authorization: Bearer catalog-fixture" in sys.stdin.read()
print(json.dumps(dict(baseUrl="https://inference.fixture/v1",models=[dict(id="fast",name="Gateway Fast",reasoning=False,input=["text"],cost={},contextWindow=8192,maxTokens=111),dict(id="skip-missing-fields")])))
"#,
        |dir| {
            fs::write(
                dir.join("auth.json"),
                r#"{"radius":{"type":"api_key","key":"catalog-fixture"}}"#,
            )
            .unwrap();
            fs::write(
                dir.join("models-store.json"),
                r#"{"other":{"models":[],"checkedAt":17}}"#,
            )
            .unwrap();
        },
        &[],
        false,
    );
    let state = client.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "balanced");
    let deadline = Instant::now() + FIXTURE_WAIT;
    loop {
        let available = client.cmd("get_available_models");
        if let Some(fast) = available["data"]["models"]
            .members()
            .find(|m| m["provider"] == "radius" && m["id"] == "fast")
        {
            assert_eq!(fast["name"], "Gateway Fast");
            assert_eq!(fast["baseUrl"], "https://inference.fixture/v1");
            break;
        }
        assert!(Instant::now() < deadline, "gateway refresh never published");
        thread::sleep(Duration::from_millis(100));
    }
    let stored =
        json::parse(&fs::read_to_string(client.dir.join("models-store.json")).unwrap()).unwrap();
    assert_eq!(stored["other"]["checkedAt"], 17);
    assert_eq!(stored["radius"]["models"].len(), 1);
    client.send(object! {"type":"set_model",id:"selected",provider:"radius",modelId:"fast"});
    assert_eq!(client.until("id", "selected")["data"]["maxTokens"], 111);
}

#[test]
fn idle_cache_warming_replays_the_request_and_accounts_for_usage() {
    let script = format!(
        "if test -e first-request; then cp request second-request; else cp request first-request; fi\n{}",
        ANSWER.replace("prompt_tokens\":2", "prompt_tokens\":20000")
    );
    let mut c = Client::with_args(
        "cache-warm-idle",
        &script,
        |dir| {
            fs::write(dir.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.invalid","models":[{"id":"warm","promptCache":{"short":15},"cost":{"input":20,"cacheWrite":25,"cacheRead":0.1,"output":8}}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"), r#"{"cacheWarming":"idle"}"#).unwrap();
        },
        &["--offline", "--provider", "local", "--model", "warm"],
    );
    assert_eq!(
        c.cmd("get_state")["data"]["model"]["promptCache"]["short"],
        15
    );
    c.send(object! {"type":"prompt",message:"cache fixture"});
    c.until("type", "agent_settled");
    let entry = c.until("type", "entry_appended")["entry"].clone();
    assert_eq!(entry["kind"], "cache_warm");
    assert_eq!(entry["usage"]["input"], 20000);
    assert!(entry["usage"]["cost"]["total"].as_f64().unwrap() > 0.);
    let body = |file: &str| {
        let text = fs::read_to_string(c.dir.join(file)).unwrap();
        let payload = text
            .lines()
            .find_map(|l| l.strip_prefix("data-binary = "))
            .unwrap();
        json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap()
    };
    let first = body("first-request");
    let second = body("second-request");
    assert_eq!(first["messages"], second["messages"]);
    assert_eq!(first["tools"], second["tools"]);
    assert!(second["max_tokens"] == 1 || second["max_completion_tokens"] == 1);
}

#[test]
fn cache_warming_decision_extension_can_override_and_stop_the_timer() {
    let mut c = Client::with_args(
        "cache-warm-override",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/warm.ts"),
                r#"import { appendFileSync } from 'node:fs';
            export default function(pi) {
                let warm = true;
                pi.on("cache_warming_decision", (event) => {
                    appendFileSync("decisions", JSON.stringify(event)+"\n");
                    const action = warm ? "warm" : "stop";
                    warm = false;
                    return {action};
                });
            }"#,
            )
            .unwrap();
            fs::write(dir.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.invalid","models":[{"id":"warm","promptCache":{"short":15}}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"), r#"{"cacheWarming":"idle"}"#).unwrap();
        },
        &["--offline", "--provider", "local", "--model", "warm"],
    );
    c.send(object! {"type":"prompt",message:"force a warm"});
    c.until("type", "agent_settled");
    let entry = c.until("type", "entry_appended")["entry"].clone();
    assert_eq!(entry["note"], "extension override");
    let stats = c.cmd("get_session_stats")["data"].clone();
    assert_eq!(stats["assistantMessages"], 1);
    assert_eq!(stats["tokens"]["input"], 4);
    let deadline = Instant::now() + FIXTURE_WAIT;
    loop {
        let records = fs::read_to_string(c.dir.join("decisions")).unwrap();
        if records.lines().count() >= 2 {
            for record in records.lines() {
                let event = json::parse(record).unwrap();
                assert_eq!(event["continuationProbability"], 0.15);
                assert_eq!(event["action"], "stop");
            }
            break;
        }
        assert!(Instant::now() < deadline, "second decision missing");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn streaming_cache_warming_runs_during_generation_and_stops_on_settle() {
    let script = r#"#!/bin/sh
set -eu
warm=false
while IFS= read -r line; do
    case "$line" in
        *'\"max_completion_tokens\":1,'*|*'\"max_completion_tokens\":1}'*) warm=true ;;
    esac
done
wait_for_file() {
    i=0
    while test ! -e "$1" && test "$i" -lt 300; do
        sleep 0.05
        i=$((i+1))
    done
    test -e "$1"
}
if "$warm"; then
    wait_for_file real-in-flight
    touch refreshed
else
    touch real-in-flight
    wait_for_file refreshed
fi
"#;
    let script = format!("{script}\n{ANSWER}");
    let mut c = Client::with_args(
        "cache-warm-stream",
        &script,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("extensions/warm.ts"),
                r#"import { appendFileSync } from 'node:fs';
            export default function(pi) {
                pi.on("cache_warming_decision", event => {
                    appendFileSync("decisions", JSON.stringify(event)+"\n");
                    return {action:"warm"};
                });
            }"#,
            )
            .unwrap();
            fs::write(dir.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.invalid","models":[{"id":"warm","promptCache":{"short":11}}]}}}"#).unwrap();
        },
        &["--offline", "--provider", "local", "--model", "warm"],
    );
    c.send(object! {"type":"prompt",message:"hold the mock provider open"});
    c.until("type", "agent_settled");
    assert!(
        c.dir.join("refreshed").exists(),
        "no refresh while real request in flight"
    );
    let decisions = fs::read_to_string(c.dir.join("decisions")).unwrap();
    for line in decisions.lines() {
        assert_eq!(json::parse(line).unwrap()["continuationProbability"], 1);
    }
    thread::sleep(Duration::from_millis(1300));
    assert_eq!(
        fs::read_to_string(c.dir.join("decisions")).unwrap(),
        decisions
    );
    assert_eq!(c.cmd("get_session_stats")["data"]["assistantMessages"], 1);
}

#[test]
fn switching_models_invalidates_a_pending_cache_refresh() {
    let mut c = Client::with_args(
        "cache-warm-switch",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("extensions/warm.ts"),r#"import {appendFileSync} from 'node:fs';
            export default function(pi){pi.on("cache_warming_decision",()=>{appendFileSync("decisions","warm\n");return {action:"warm"}})}"#).unwrap();
            fs::write(dir.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.invalid","models":[{"id":"warm","promptCache":{"short":12}},{"id":"cold"}]}}}"#).unwrap();
            fs::write(dir.join("settings.json"), r#"{"cacheWarming":"idle"}"#).unwrap();
        },
        &["--offline", "--provider", "local", "--model", "warm"],
    );
    c.send(object! {"type":"prompt",message:"switch before refresh"});
    c.until("type", "agent_settled");
    c.send(object! {"type":"set_model",provider:"local",modelId:"cold",id:"switch"});
    assert_eq!(c.until("id", "switch")["success"], true);
    let decisions = || fs::read_to_string(c.dir.join("decisions")).unwrap_or_default();
    let at_switch = decisions();
    thread::sleep(Duration::from_millis(2300));
    assert_eq!(decisions(), at_switch);
}

#[test]
fn extension_selects_model_before_prompt_image_normalization() {
    check_model_selection_before_prompt("before_agent_start");
}

#[test]
fn extension_input_selects_model_before_prompt_image_normalization() {
    check_model_selection_before_prompt("input");
}

fn check_model_selection_before_prompt(hook: &str) {
    const IMAGE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGP4z8AARAAI/gH/xp559wAAAABJRU5ErkJggg==";
    const RESIZED: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAEElEQVR4AQEFAPr/AP8AAP8FAAH/+lyI0QAAAABJRU5ErkJggg==";
    let mut c = Client::with_args(
        &format!("extension-model-selection-{hook}"),
        ANSWER,
        |dir| {
            command_test_node(dir);
            let config = object! {providers:{
                fixture:{apiKey:"fixture",baseUrl:"http://localhost.invalid",
                    models:vec![object!{id:"wide",input:["text","image"]},object!{id:"strict",input:["text","image"],reasoning:true}],
                    modelOverrides:{strict:{inputLimits:{images:{resize:{maxWidth:1,maxHeight:1}}}}}},
                unauthenticated:{baseUrl:"http://localhost.invalid",models:[{id:"unused"}]}
            }};
            fs::write(dir.join("models.json"), config.dump()).unwrap();
            fs::write(
                dir.join("pick-model.mjs"),
                r#"
import {appendFileSync} from "node:fs";
const note = value => appendFileSync("selection", JSON.stringify(value) + "\n");
export default pi => {
    pi.on("select_hook", async (event, ctx) => {
        note([await pi.setModel(ctx.modelRegistry.find("unauthenticated","unused")),ctx.model.id]);
        note([await pi.setModel(ctx.modelRegistry.find("fixture","strict")),ctx.model.id]);
        const returned = pi.setThinkingLevel("xhigh");
        note([returned===undefined,pi.getThinkingLevel(),ctx.thinkingLevel]);
        if (event.type === "input") return {action:"transform",text:event.text+" routed"};
    });
    pi.on("model_select", (event, ctx) => {
        note([event.previousModel.id,event.model.id,event.source,ctx.model.id]);
    });
};
"#
                .replace("select_hook", hook),
            )
            .unwrap();
        },
        &[
            "--model",
            "fixture/wide",
            "-e",
            "./pick-model.mjs",
            "--session",
            "selection.jsonl",
        ],
    );
    c.send(object! {"type":"prompt",id:"resize",message:"inspect",images:[{"type":"image",mimeType:"image/png",data:IMAGE}]});
    assert_eq!(c.until("id", "resize")["success"], true);
    c.until("type", "agent_settled");
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "strict");
    assert_eq!(state["data"]["thinkingLevel"], "high");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    let payload = request
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap();
    let payload = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
    assert_eq!(payload["model"], "strict");
    assert_eq!(payload["reasoning_effort"], "high");
    let user = payload["messages"]
        .members()
        .find(|message| message["role"] == "user")
        .unwrap();
    assert!(
        user["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("original 2x1, displayed at 1x1")
    );
    if hook == "input" {
        assert!(
            user["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("inspect routed")
        );
    }
    assert_eq!(
        user["content"][1]["image_url"]["url"],
        format!("data:image/png;base64,{RESIZED}")
    );
    let selection = fs::read_to_string(c.dir.join("selection")).unwrap();
    assert_eq!(
        selection
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect::<Vec<_>>(),
        vec![
            json::array![false, "wide"],
            json::array!["wide", "strict", "set", "strict"],
            json::array![true, "strict"],
            json::array![true, "high", "high"]
        ]
    );
    let transcript = fs::read_to_string(c.dir.join("selection.jsonl")).unwrap();
    assert!(
        transcript
            .lines()
            .map(|line| json::parse(line).unwrap())
            .any(|entry| {
                entry["type"] == "model_change"
                    && entry["provider"] == "fixture"
                    && entry["modelId"] == "strict"
            })
    );
}

#[test]
fn extension_tool_and_hooks_can_select_the_model_for_the_next_request() {
    let mut c = Client::with_args(
        "tool-model-selection",
        r#"
if [ -f first-request ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"finished"},"finish_reason":"stop"}]}'
else
    cp request first-request
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"tool_calls","delta":{"tool_calls":[{"id":"pick","type":"function","function":{"name":"pick_model","arguments":"{}"},"index":0}]}}]}'
fi
"#,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("models.json"), r#"{"providers":{"local":{"baseUrl":"https://local.invalid/v1","api":"openai-completions","apiKey":"fixture","models":[{"id":"a"},{"id":"b"},{"id":"c"},{"id":"d"}]}}}"#).unwrap();
            fs::write(
                dir.join("pick-model.mjs"),
                r#"
import {appendFileSync} from "node:fs";
export default pi => {
    async function pick(ctx, id) {
        const previous = ctx.model.id;
        const selected = await pi.setModel(ctx.modelRegistry.find("local",id));
        appendFileSync("tool-models", JSON.stringify([previous,selected,ctx.model.id]) + "\n");
    }
    pi.on("tool_call", (_,ctx) => pick(ctx,"b"));
    pi.registerTool({
        name:"pick_model",label:"Pick model",description:"Select a session model",
        parameters:{type:"object",properties:{}},
        execute:async (_id,_parameters,_signal,_update,ctx)=>{
            await pick(ctx,"c");
            return {content:[{type:"text",text:"model selected"}]};
        },
    });
    pi.on("tool_result", (_,ctx) => pick(ctx,"d"));
};
"#,
            )
            .unwrap();
        },
        &["--model", "local/a", "-e", "./pick-model.mjs"],
    );
    c.send(object! {"type":"prompt",id:"select",message:"pick the next model"});
    assert_eq!(c.until("id", "select")["success"], true);
    c.until("type", "agent_settled");
    assert_eq!(c.cmd("get_state")["data"]["model"]["id"], "d");
    let trace = fs::read_to_string(c.dir.join("tool-models")).unwrap();
    assert_eq!(
        trace
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect::<Vec<_>>(),
        vec![
            json::array!["a", true, "b"],
            json::array!["b", true, "c"],
            json::array!["c", true, "d"]
        ]
    );
    for (filename, model) in [("first-request", "a"), ("request", "d")] {
        let request = fs::read_to_string(c.dir.join(filename)).unwrap();
        let payload = request
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let payload = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(payload["model"], model);
    }
    let entries = c.cmd("get_entries");
    let models: Vec<_> = entries["data"]["entries"]
        .members()
        .filter(|entry| entry["type"] == "model_change")
        .map(|entry| entry["modelId"].as_str().unwrap())
        .collect();
    assert_eq!(models, ["a", "b", "c", "d"]);
}

#[test]
fn thinking_notification_from_prompt_hook_does_not_block_the_request() {
    let mut c = Client::with_args(
        "thinking-notification-from-hook",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("models.json"), r#"{"providers":{"local":{"baseUrl":"https://local.invalid/v1","api":"openai-completions","apiKey":"fixture","models":[{"id":"thinking","reasoning":true}]}}}"#).unwrap();
            fs::write(dir.join("notify-thinking.mjs"), r#"
export default pi => {
    pi.on("before_agent_start", () => pi.setThinkingLevel("high"));
    pi.on("thinking_level_select", async (event, ctx) => {
        if (event.level === "high" && await ctx.ui.confirm("Thinking", "Review the active level?")) {
            ctx.ui.notify("thinking confirmed");
        }
    });
};
"#).unwrap();
        },
        &["--model", "local/thinking", "-e", "./notify-thinking.mjs"],
    );
    c.send(object! {"type":"prompt",id:"think",message:"start thinking"});
    let dialog = c.until("method", "confirm");
    c.until("type", "agent_settled");
    assert_eq!(c.cmd("get_state")["data"]["thinkingLevel"], "high");
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),confirmed:true});
    let confirmed = c.until("method", "notify");
    assert_eq!(confirmed["message"], "thinking confirmed");
}

#[test]
fn startup_extension_applies_a_preset_before_the_first_rpc_prompt() {
    let mut c = Client::with_args(
        "startup-extension-preset",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("models.json"), r#"{"providers":{"local":{"baseUrl":"https://local.invalid/v1","api":"openai-completions","apiKey":"fixture","models":[{"id":"initial","reasoning":false},{"id":"focused","reasoning":true}]}}}"#).unwrap();
            fs::write(dir.join("preset.mjs"), r#"
import {VERSION,CONFIG_DIR_NAME,getAgentDir,DynamicBorder} from "@earendil-works/pi-coding-agent";
import {existsSync} from "node:fs";
export default pi => {
    pi.on("session_start", async (_,ctx) => {
        if (VERSION !== "1.0.0") throw Error("wrong Pi SDK version");
        if (CONFIG_DIR_NAME !== ".pi" || !existsSync(getAgentDir() + "/models.json")) throw Error("wrong config");
        if (new DynamicBorder(text => text).render(3).join("") !== "───") throw Error("wrong border");
        if (await pi.setModel(ctx.modelRegistry.find("local","focused"))) {
            pi.setThinkingLevel("xhigh");
            pi.setActiveTools(["read"]);
        }
    });
    pi.on("model_select", () => pi.appendEntry("model-from-startup"));
    pi.on("turn_start", () => pi.appendEntry("preset-state",{name:"focused"}));
    pi.on("before_agent_start", event => ({systemPrompt:event.systemPrompt + "\n\nStay focused."}));
};
"#).unwrap();
        },
        &[
            "--model",
            "local/initial",
            "-e",
            "./preset.mjs",
            "--session",
            "startup.jsonl",
        ],
    );
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["model"]["id"], "focused");
    assert_eq!(state["data"]["thinkingLevel"], "high");
    c.send(object! {"type":"prompt",id:"first",message:"start"});
    assert_eq!(c.until("id", "first")["success"], true);
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    let data = request
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap();
    let payload = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
    assert_eq!(payload["model"], "focused");
    assert_eq!(payload["reasoning_effort"], "high");
    assert_eq!(payload["tools"].len(), 1);
    assert_eq!(payload["tools"][0]["function"]["name"], "read");
    assert!(
        payload["messages"][0]["content"]
            .as_str()
            .unwrap()
            .ends_with("Stay focused.")
    );
    let transcript = fs::read_to_string(c.dir.join("startup.jsonl")).unwrap();
    let custom: Vec<_> = transcript
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|entry| entry["type"] == "custom")
        .collect();
    assert_eq!(custom.len(), 2);
    assert_eq!(custom[0]["customType"], "model-from-startup");
    assert_eq!(custom[1]["customType"], "preset-state");
    assert_eq!(custom[1]["data"], object! {name:"focused"});
}

#[test]
fn turn_end_extension_saves_provider_capture_as_a_custom_entry() {
    let mut c = Client::with_args(
        "turn-end-provider-capture",
        r#"
printf 'data: {"choices":[{"delta":{"content":"captured"}}]}\n\n'
printf 'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
"#,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("capture-provider.mjs"),
                r#"
import {writeFileSync} from "node:fs";
export default pi => {
    let packets = [];
    pi.on("turn_start", () => { packets = []; });
    pi.on("provider_stream_event", event => packets.push(structuredClone(event.data)));
    pi.on("turn_end", (_, ctx) => {
        pi.appendEntry("captured-packets", {packets});
        const manager = ctx.sessionManager;
        const leaf = manager.getLeafEntry();
        writeFileSync("entry-readback", JSON.stringify({
            leaf, leafId: manager.getLeafId(), branchTail: manager.getBranch().at(-1),
            listingTail: manager.getEntries().at(-1), found: manager.getEntry(leaf.id),
        }));
    });
};
"#,
            )
            .unwrap();
        },
        &["-e", "./capture-provider.mjs", "--session", "capture.jsonl"],
    );
    c.send(object! {"type":"prompt",id:"capture",message:"capture the response"});
    assert_eq!(c.until("id", "capture")["success"], true);
    let entry = c.until("type", "entry_appended")["entry"].clone();
    c.until("type", "agent_settled");
    assert_eq!(entry["customType"], "captured-packets");
    assert_eq!(entry["data"]["packets"].len(), 2);
    assert_eq!(
        entry["data"]["packets"][0]["choices"][0]["delta"]["content"],
        "captured"
    );
    let transcript = fs::read_to_string(c.dir.join("capture.jsonl")).unwrap();
    let saved: Vec<_> = transcript
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    assert_eq!(saved.last(), Some(&entry));
    let observed = json::parse(&fs::read_to_string(c.dir.join("entry-readback")).unwrap()).unwrap();
    assert_eq!(observed["leafId"], entry["id"]);
    for key in ["leaf", "branchTail", "listingTail", "found"] {
        assert_eq!(observed[key], entry);
    }
    let parent = saved.iter().rev().nth(1).unwrap();
    assert_eq!(parent["message"]["role"], "assistant");
    assert_eq!(entry["parentId"], parent["id"]);
}

#[test]
fn extension_names_and_bookmarks_sessions_synchronously() {
    let mut c = Client::with_args(
        "extension-session-metadata",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("metadata.mjs"), r#"
import {writeFileSync} from "node:fs";
export default pi => {
    pi.registerCommand("metadata", {handler:(_, ctx) => {
        const manager = ctx.sessionManager;
        const target = manager.getEntries().find(entry => entry.message?.role === "assistant").id;
        pi.setSessionName("  Review\r\n notes  ");
        const name = pi.getSessionName();
        const contextName = manager.getSessionName();
        pi.setLabel(target, "fixed");
        const set = manager.getLabel(target);
        pi.setLabel(target, undefined);
        let missing;
        try { pi.setLabel("missing-entry", "unused"); }
        catch (error) { missing = error.message; }
        writeFileSync("metadata-observed", JSON.stringify([name,contextName,set,manager.getLabel(target),missing]));
    }});
};
"#).unwrap();
        },
        &["-e", "./metadata.mjs", "--session", "metadata.jsonl"],
    );
    c.send(object! {"type":"prompt",id:"seed",message:"make a reply"});
    assert_eq!(c.until("id", "seed")["success"], true);
    c.until("type", "agent_settled");
    c.send(object! {"type":"prompt",id:"metadata",message:"/metadata"});
    assert_eq!(
        c.until("type", "session_info_changed")["name"],
        "Review  notes"
    );
    assert_eq!(c.until("id", "metadata")["success"], true);
    assert_eq!(c.cmd("get_state")["data"]["sessionName"], "Review  notes");
    let observed = fs::read_to_string(c.dir.join("metadata-observed")).unwrap();
    assert_eq!(
        json::parse(&observed).unwrap(),
        json::array![
            "Review  notes",
            "Review  notes",
            "fixed",
            Value::Null,
            "Entry missing-entry not found"
        ]
    );
    let transcript = fs::read_to_string(c.dir.join("metadata.jsonl")).unwrap();
    let records: Vec<_> = transcript
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let labels: Vec<_> = records
        .iter()
        .filter(|entry| entry["type"] == "label")
        .collect();
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0]["label"], "fixed");
    assert!(!labels[1].has_key("label"));
    assert_eq!(labels[0]["targetId"], labels[1]["targetId"]);
    assert_eq!(labels[1]["parentId"], labels[0]["id"]);
}

#[test]
fn extension_custom_messages_can_be_immediate_or_wait_for_the_next_prompt() {
    let mut c = Client::with_args(
        "extension-send-message",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("note.mjs"), r#"
export default pi => {
    pi.registerCommand("now-note", {
        handler:()=>pi.sendMessage({customType:"note",content:"immediate message",display:true,details:{timing:"now"}})
    });
    pi.registerCommand("next-note", {
        handler:()=>pi.sendMessage({customType:"note",content:"next turn message",display:false}, {deliverAs:"nextTurn"})
    });
    pi.on("turn_end", () => {
        pi.sendMessage({customType:"note",content:"after the turn",display:false}, {triggerTurn:false});
    });
};
"#).unwrap();
        },
        &["-e", "./note.mjs", "--session", "notes.jsonl"],
    );
    c.send(object! {"type":"prompt",id:"now",message:"/now-note"});
    let shown = c.until("type", "message_end");
    assert_eq!(shown["message"]["role"], "custom");
    assert_eq!(shown["message"]["details"]["timing"], "now");
    assert_eq!(c.until("id", "now")["data"]["disposition"], "handled");
    assert!(!c.dir.join("request").exists());
    assert!(!c.dir.join("notes.jsonl").exists());
    c.send(object! {"type":"prompt",id:"next",message:"/next-note"});
    assert_eq!(c.until("id", "next")["data"]["disposition"], "handled");
    let history = c.cmd("get_messages");
    let visible: Vec<_> = history["data"]["messages"]
        .members()
        .filter(|message| message["role"] == "custom")
        .collect();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0]["content"], "immediate message");
    c.send(object! {"type":"prompt",id:"ask",message:"real prompt"});
    assert_eq!(c.until("id", "ask")["success"], true);
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    let body = request
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap();
    let payload = json::parse(json::parse(body).unwrap().as_str().unwrap()).unwrap();
    let context: Vec<_> = payload["messages"]
        .members()
        .filter(|entry| entry["role"] == "user")
        .map(|entry| entry["content"].clone())
        .collect();
    assert_eq!(
        context,
        [
            json::array![object! {type: "text", text: "immediate message"}],
            json::array![object! {type: "text", text: "real prompt"}],
            json::array![object! {type: "text", text: "next turn message"}],
        ]
    );
    let transcript = fs::read_to_string(c.dir.join("notes.jsonl")).unwrap();
    let custom: Vec<_> = transcript
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|entry| entry["type"] == "custom_message")
        .collect();
    assert_eq!(custom.len(), 3);
    assert_eq!(custom[0]["details"]["timing"], "now");
    assert_eq!(custom[1]["display"], false);
    assert_eq!(custom[2]["content"], "after the turn");
    let entries = c.cmd("get_entries");
    let saved = &entries["data"]["entries"];
    assert_eq!(saved[saved.len() - 2]["message"]["role"], "assistant");
    assert_eq!(
        saved[saved.len() - 1]["parentId"],
        saved[saved.len() - 2]["id"]
    );
}

#[test]
fn extension_custom_messages_trigger_and_queue_real_turns() {
    let mut c = Client::with_args(
        "extension-trigger-queue",
        r#"
if [ ! -f request-1 ]; then
    cp request request-1
    printf 'data: {"choices":[{"delta":{"content":"first"}}]}\n\n'
    while [ ! -f release ]; do sleep 0.02; done
    printf 'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
else
    if [ -f request-2 ]; then cp request request-3; else cp request request-2; fi
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"next"},"finish_reason":"stop"}]}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("messages.mjs"), r#"
export default pi => {
    const note = content => ({customType:"note",content,display:false});
    pi.registerCommand("trigger-note", {handler:()=>pi.sendMessage(note("trigger text"),{triggerTurn:true})});
    pi.registerCommand("steer-note", {handler:()=>pi.sendMessage(note("steering text"))});
    pi.registerCommand("follow-note", {handler:()=>pi.sendMessage(note("follow-up text"),{deliverAs:"followUp"})});
};
"#).unwrap();
        },
        &["-e", "./messages.mjs", "--session", "turns.jsonl"],
    );
    c.send(object! {"type":"prompt",id:"trigger",message:"/trigger-note"});
    let (mut handled, mut streaming) = (false, false);
    while !handled || !streaming {
        let frame = c.next();
        if frame["id"] == "trigger" {
            assert_eq!(frame["data"]["disposition"], "handled");
            handled = true;
        }
        streaming |= frame["type"] == "message_update";
    }
    c.send(object! {"type":"prompt",id:"follow",message:"/follow-note"});
    assert_eq!(c.until("id", "follow")["data"]["disposition"], "handled");
    c.send(object! {"type":"prompt",id:"steer",message:"/steer-note"});
    assert_eq!(c.until("id", "steer")["data"]["disposition"], "handled");
    fs::write(c.dir.join("release"), "").unwrap();
    c.until("type", "agent_settled");

    for (index, expected) in [
        (1, vec!["trigger text"]),
        (2, vec!["trigger text", "steering text"]),
        (3, vec!["trigger text", "steering text", "follow-up text"]),
    ] {
        let request = fs::read_to_string(c.dir.join(format!("request-{index}"))).unwrap();
        let body = request
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let payload = json::parse(json::parse(body).unwrap().as_str().unwrap()).unwrap();
        let texts: Vec<_> = payload["messages"]
            .members()
            .filter(|msg| msg["role"] == "user")
            .map(|msg| msg["content"][0]["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, expected);
    }
    let transcript = fs::read_to_string(c.dir.join("turns.jsonl")).unwrap();
    let messages: Vec<_> = transcript
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|entry| entry["type"] == "custom_message")
        .map(|entry| entry["content"].clone())
        .collect();
    assert_eq!(
        messages,
        vec!["trigger text", "steering text", "follow-up text"]
    );
}

#[test]
fn extension_user_messages_preserve_source_content_and_streaming_delivery() {
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGP4z8AARAAI/gH/xp559wAAAABJRU5ErkJggg==";
    let mut c = Client::with_args(
        "extension-user-send",
        r#"
if [ ! -f first-request ]; then
    cp request first-request
    printf 'data: {"choices":[{"delta":{"content":"first"}}]}\n\n'
    while [ ! -f release ]; do sleep 0.02; done
    printf 'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
else
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"next"},"finish_reason":"stop"}]}'
fi"#,
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("models.json"), r#"{"providers":{"local":{"baseUrl":"https://local.invalid/v1","api":"openai-completions","apiKey":"fixture","models":[{"id":"images","input":["text","image"]}]}}}"#).unwrap();
            let extension = r#"
import {writeFileSync} from "node:fs";
export default pi => {
    pi.registerCommand("shadow", {handler:(_,ctx)=>{
        writeFileSync("expanded","yes");
        ctx.ui.notify("expanded explicitly");
    }});
    pi.registerCommand("expand", {
        handler:()=>pi.sendUserMessage("/shadow",{expandPromptTemplates:true})
    });
    pi.registerCommand("kick", {handler:()=>pi.sendUserMessage([
        {type:"text",text:"/shadow literal"},
        {type:"image",mimeType:"image/png",data:"PNG_CONTENT"},
        {type:"text",text:"second block"}
    ])});
    pi.registerCommand("send-follow", {handler:()=>pi.sendUserMessage("second request",{deliverAs:"followUp"})});
    pi.registerCommand("send-without-delivery", {handler:()=>pi.sendUserMessage("must be rejected")});
    pi.on("input", event => {
        if (event.source === "extension") return {
            action:"transform",text:event.text+" <"+(event.streamingBehavior ?? "idle")+">"
        };
    });
};
"#.replace("PNG_CONTENT", PNG);
            fs::write(dir.join("send.mjs"), extension).unwrap();
        },
        &["--model", "local/images", "-e", "./send.mjs"],
    );
    c.send(object! {"type":"prompt",id:"launch",message:"/kick"});
    let (mut handled, mut streaming) = (false, false);
    while !handled || !streaming {
        let frame = c.next();
        if frame["id"] == "launch" {
            assert_eq!(frame["data"]["disposition"], "handled");
            handled = true;
        }
        streaming |= frame["type"] == "message_update";
    }
    c.send(object! {"type":"prompt",id:"reject",message:"/send-without-delivery"});
    let (mut handled, mut rejected) = (false, false);
    while !handled || !rejected {
        let frame = c.next();
        if frame["id"] == "reject" {
            assert_eq!(frame["data"]["disposition"], "handled");
            handled = true;
        }
        if frame["type"] == "extension_error" {
            assert_eq!(frame["extensionPath"], "<runtime>");
            assert_eq!(frame["event"], "send_user_message");
            assert!(
                frame["error"]
                    .as_str()
                    .unwrap()
                    .contains("Specify streamingBehavior")
            );
            rejected = true;
        }
    }
    c.send(object! {"type":"prompt",id:"follow",message:"/send-follow"});
    let (mut handled, mut queued) = (false, false);
    while !handled || !queued {
        let frame = c.next();
        if frame["id"] == "follow" {
            assert_eq!(frame["data"]["disposition"], "handled");
            handled = true;
        }
        queued |=
            frame["type"] == "queue_update" && frame["followUp"][0] == "second request <followUp>";
    }
    assert!(!c.dir.join("expanded").exists());
    fs::write(c.dir.join("release"), "").unwrap();
    c.until("type", "agent_settled");
    let history = c.cmd("get_messages");
    let messages: Vec<_> = history["data"]["messages"]
        .members()
        .filter(|message| message["role"] == "user")
        .collect();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        messages[0]["content"][0]["text"],
        "/shadow literal\nsecond block <idle>"
    );
    assert_eq!(messages[0]["content"][1]["type"], "image");
    assert_eq!(messages[0]["content"][1]["data"], PNG);
    assert_eq!(
        messages[1]["content"][0]["text"],
        "second request <followUp>"
    );
    c.send(object! {"type":"prompt",id:"expand",message:"/expand"});
    let (mut handled, mut expanded) = (false, false);
    while !handled || !expanded {
        let frame = c.next();
        if frame["id"] == "expand" {
            assert_eq!(frame["data"]["disposition"], "handled");
            handled = true;
        }
        assert_ne!(frame["type"], "agent_start");
        expanded |=
            frame["type"] == "extension_ui_request" && frame["message"] == "expanded explicitly";
    }
    assert!(c.dir.join("expanded").exists());
}

#[test]
fn extension_custom_message_during_preflight_is_visible_and_sent() {
    let mut c = Client::with_args(
        "extension-message-preflight",
        ANSWER,
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("notice.mjs"),
                r#"
export default pi => {
    pi.on("before_agent_start", async (_,ctx) => { await ctx.ui.input("Pause preflight"); });
    pi.registerCommand("notice", {handler:()=>pi.sendMessage({
        customType:"preflight",content:"preflight custom notice",display:false
    })});
};
"#,
            )
            .unwrap();
        },
        &["-e", "./notice.mjs"],
    );
    c.send(object! {"type":"prompt",id:"ask",message:"actual prompt"});
    let dialog = c.until("method", "input");
    c.send(object! {"type":"prompt",id:"notice",message:"/notice"});
    assert_eq!(c.until("id", "notice")["success"], true);
    let history = c.cmd("get_messages");
    assert!(
        history["data"]["messages"]
            .members()
            .any(|m| { m["role"] == "custom" && m["content"] == "preflight custom notice" })
    );
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"go"});
    assert_eq!(c.until("id", "ask")["success"], true);
    c.until("type", "agent_settled");
    let request = fs::read_to_string(c.dir.join("request")).unwrap();
    assert!(
        request.find("preflight custom notice").unwrap() < request.find("actual prompt").unwrap()
    );
}

#[test]
fn extension_turn_completes_while_prompt_waits_for_preflight_dialog() {
    let mut c = Client::with_args(
        "extension-turn-during-preflight",
        &format!("cat request >> requests; printf '\\nEND REQUEST\\n' >> requests; {ANSWER}"),
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("launch.mjs"),
                r#"
export default pi => {
    pi.on("before_agent_start", async (event,ctx) => {
        if (event.prompt === "original prompt") await ctx.ui.input("Pause preflight");
    });
    pi.registerCommand("launch", {handler:()=>pi.sendMessage({
        customType:"preflight",content:"independent extension turn",display:false
    }, {triggerTurn:true})});
};
"#,
            )
            .unwrap();
        },
        &["-e", "./launch.mjs"],
    );
    c.send(object! {"type":"prompt",id:"original",message:"original prompt"});
    let dialog = c.until("method", "input");
    c.send(object! {"type":"prompt",id:"launch",message:"/launch"});
    let (mut launched, mut settled) = (false, false);
    while !launched || !settled {
        let frame = c.next();
        assert_ne!(frame["id"], "original");
        assert_ne!(frame["type"], "extension_error", "{frame}");
        if frame["id"] == "launch" {
            assert_eq!(frame["success"], true);
            launched = true;
        }
        settled |= frame["type"] == "agent_settled";
    }
    assert_eq!(c.cmd("get_state")["data"]["isStreaming"], false);
    let history = c.cmd("get_messages");
    let messages = &history["data"]["messages"];
    assert_eq!(messages[0]["role"], "system");
    assert!(!messages[0].has_key("sections"));
    assert_eq!(messages[0]["toolsAdded"].len(), 4);
    assert_eq!(messages[1]["role"], "custom");
    c.send(object! {"type":"prompt",id:"second",message:"independent RPC prompt"});
    let mut second_started = false;
    loop {
        let frame = c.next();
        assert_ne!(frame["id"], "original");
        if frame["id"] == "second" {
            assert_eq!(frame["data"]["disposition"], "started");
            second_started = true;
        }
        if frame["type"] == "agent_settled" {
            assert!(second_started);
            break;
        }
    }
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"continue"});
    assert_eq!(c.until("id", "original")["data"]["disposition"], "started");
    c.until("type", "agent_settled");
    let requests = fs::read_to_string(c.dir.join("requests")).unwrap();
    let requests: Vec<_> = requests.split_terminator("\nEND REQUEST\n").collect();
    assert_eq!(requests.len(), 3);
    let request_messages = |request: &str| {
        let line = request
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        json::parse(json::parse(line).unwrap().as_str().unwrap())
            .unwrap()
            .remove("messages")
    };
    assert_eq!(request_messages(requests[0])[0]["role"], "user");
    assert_eq!(request_messages(requests[1])[0]["role"], "system");
    assert!(requests[0].contains("independent extension turn"));
    assert!(!requests[0].contains("independent RPC prompt"));
    assert!(!requests[0].contains("original prompt"));
    assert!(requests[1].contains("independent extension turn"));
    assert!(requests[1].contains("independent RPC prompt"));
    assert!(!requests[1].contains("original prompt"));
    assert!(
        requests[2].find("independent RPC prompt").unwrap()
            < requests[2].find("original prompt").unwrap()
    );
}

#[test]
fn preflight_finishing_during_a_second_rpc_turn_acknowledges_without_sending() {
    let mut c = Client::with_args(
        "interrupted-rpc-preflight",
        &format!(
            "printf '.\\n' >> calls; touch waiting; while [ ! -f release ]; do sleep 0.02; done; {ANSWER}"
        ),
        |dir| {
            command_test_node(dir);
            fs::write(
                dir.join("models.json"),
                r#"{"providers":{"fixture":{"api":"openai-completions","apiKey":"fixture","baseUrl":"https://fixture.example/v1","models":[{"id":"one"},{"id":"two"}]}}}"#,
            )
            .unwrap();
            fs::write(
                dir.join("pause.mjs"),
                r#"
export default pi => {
    pi.on("before_agent_start", async (event,ctx) => {
        if (event.prompt !== "original prompt") return;
        await ctx.ui.input("Pause preflight");
        const models = await ctx.modelRegistry.getAvailableOfType("chat", "fixture");
        const selected = await pi.setModel(models.find(model => model.id === "two"));
        ctx.ui.notify(`selected=${selected}`);
    });
    pi.on("agent_settled", (_, ctx) => ctx.ui.notify("settle hook"));
};
"#,
            )
            .unwrap();
        },
        &["-e", "./pause.mjs", "--model", "fixture/one"],
    );
    c.send(object! {"type":"prompt",id:"original",message:"original prompt"});
    let dialog = c.until("method", "input");
    c.send(object! {"type":"prompt",id:"second",message:"second prompt"});
    assert_eq!(c.until("id", "second")["data"]["disposition"], "started");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !c.dir.join("waiting").exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "provider never received second prompt"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"continue"});
    assert_eq!(c.until("method", "notify")["message"], "selected=true");
    assert_eq!(c.until("id", "original")["data"]["disposition"], "started");
    assert_eq!(c.until("method", "notify")["message"], "settle hook");
    c.until("type", "agent_settled");
    let state = c.cmd("get_state");
    assert_eq!(state["data"]["isStreaming"], false);
    assert_eq!(state["data"]["model"]["id"], "two");
    fs::write(c.dir.join("release"), "").unwrap();
    c.until("type", "agent_end");
    assert_eq!(c.until("method", "notify")["message"], "settle hook");
    c.until("type", "agent_settled");
    let history = c.cmd("get_messages");
    let users: Vec<_> = history["data"]["messages"]
        .members()
        .filter(|m| m["role"] == "user")
        .map(|m| m["content"][0]["text"].as_str().unwrap())
        .collect();
    assert_eq!(users, ["second prompt"]);
    assert_eq!(fs::read_to_string(c.dir.join("calls")).unwrap(), ".\n");
}

#[test]
fn extension_turns_requested_in_agent_settled_start_after_the_hook() {
    let mut c = Client::with_args(
        "extension-send-settled",
        &format!("printf 'request\\n' >> calls; cat request >> requests; {ANSWER}"),
        |dir| {
            command_test_node(dir);
            fs::write(dir.join("launch-after.mjs"), r#"
export default pi => {
    let handled = false;
    pi.on("agent_settled", async (_,ctx)=>{
        if (handled) return;
        handled = true;
        pi.sendMessage({customType:"after",content:"custom after settling",display:false},{triggerTurn:true});
        pi.sendUserMessage("user after settling");
        await ctx.ui.input("Pause settlement");
    });
};
"#).unwrap();
        },
        &["-e", "./launch-after.mjs"],
    );
    c.send(object! {"type":"prompt",id:"ask",message:"initial request"});
    assert_eq!(c.until("id", "ask")["success"], true);
    let dialog = c.until("method", "input");
    assert_eq!(
        fs::read_to_string(c.dir.join("calls"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    c.send(object! {"type":"extension_ui_response",id:dialog["id"].clone(),value:"go"});
    let mut phases = Vec::new();
    while phases
        .iter()
        .filter(|phase| **phase == "agent_settled")
        .count()
        < 3
    {
        let frame = c.next();
        if let Some(kind @ ("agent_settled" | "agent_start")) = frame["type"].as_str() {
            phases.push(kind.to_owned());
        }
    }
    assert_eq!(
        phases,
        [
            "agent_settled",
            "agent_start",
            "agent_settled",
            "agent_start",
            "agent_settled"
        ]
    );
    assert_eq!(
        fs::read_to_string(c.dir.join("calls"))
            .unwrap()
            .lines()
            .count(),
        3
    );
    let history = c.cmd("get_messages");
    let actual: Vec<_> = history["data"]["messages"]
        .members()
        .filter_map(|m| match m["role"].as_str()? {
            "user" => m["content"][0]["text"].as_str(),
            "custom" => m["content"].as_str(),
            _ => None,
        })
        .collect();
    assert_eq!(
        actual,
        [
            "initial request",
            "custom after settling",
            "user after settling"
        ]
    );
}

mod upstream_auto_compaction_queue {
    use super::*;
    use std::path::Path;

    fn configure_models(dir: &Path) {
        fs::write(
            dir.join("models.json"),
            r#"{"providers":{"local":{"baseUrl":"http://fixture.invalid","apiKey":"fixture","models":[{"id":"small","contextWindow":20000}]}}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("settings.json"),
            r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"keepRecentTokens":1,"reserveTokens":10},"retry":{"enabled":false}}"#,
        )
        .unwrap();
    }

    fn session_header(dir: &Path, id: &str) -> Value {
        object! {
            type:"session",
            version:3,
            id:id,
            cwd:dir.canonicalize().unwrap().to_str().unwrap()
        }
    }

    fn write_session(dir: &Path, id: &str, entries: Vec<Value>) {
        let mut raw = session_header(dir, id).dump();
        raw.push('\n');
        for entry in entries {
            raw.push_str(&entry.dump());
            raw.push('\n');
        }
        fs::write(dir.join("session.jsonl"), raw).unwrap();
    }

    fn user(text: &str, timestamp: u64) -> Value {
        object! {
            type:"message",
            id:format!("u{timestamp}"),
            parentId:Value::Null,
            message:object! {
                role:"user",
                content:vec![object! {type:"text",text:text}],
                timestamp:timestamp
            }
        }
    }

    fn linked_user(text: &str, timestamp: u64, parent: &str) -> Value {
        let mut entry = user(text, timestamp);
        entry["parentId"] = parent.into();
        entry["id"] = format!("u{timestamp}").into();
        entry
    }

    fn assistant(text: &str, total: u64, stop: &str, timestamp: u64) -> Value {
        object! {
            type:"message",
            id:format!("a{timestamp}"),
            parentId:Value::Null,
            message:object! {
                role:"assistant",
                content:vec![object! {type:"text",text:text}],
                api:"openai-completions",
                provider:"local",
                model:"small",
                usage:object! {
                    input:total.saturating_sub(1),
                    output:1,
                    cacheRead:0,
                    cacheWrite:0,
                    totalTokens:total,
                    cost:object! {input:0,output:0,cacheRead:0,cacheWrite:0,total:0}
                },
                stopReason:stop,
                timestamp:timestamp
            }
        }
    }

    fn linked(mut entry: Value, parent: &str) -> Value {
        entry["parentId"] = parent.into();
        entry
    }

    fn error_assistant(timestamp: u64, parent: &str) -> Value {
        linked(assistant("", 0, "error", timestamp), parent)
    }

    fn compaction(summary: &str, first_kept: &str, parent: &str, timestamp: u64) -> Value {
        object! {
            type:"compaction",
            id:"c",
            parentId:parent,
            summary:summary,
            firstKeptEntryId:first_kept,
            tokensBefore:190000,
            timestamp:timestamp
        }
    }

    fn collect_until_settled(c: &Client) -> Vec<Value> {
        let mut frames = Vec::new();
        loop {
            let frame = c.next();
            let settled = frame["type"] == "agent_settled";
            frames.push(frame);
            if settled {
                return frames;
            }
        }
    }

    fn calls(c: &Client) -> Vec<String> {
        fs::read_to_string(c.dir.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn runs_custom_followup_sent_by_session_compact_after_threshold() {
        let mut c = Client::with_args(
            "upstream-auto-queue-resume",
            r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    echo SUMMARY >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"compacted"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}'
elif grep -q 'queued custom' request; then
    echo CUSTOM >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"custom answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi
"#,
            |dir| {
                command_test_node(dir);
                configure_models(dir);
                fs::write(
                    dir.join("queue-resume.mjs"),
                    r#"
import {appendFileSync, existsSync} from "node:fs";
export default pi => {
    pi.on("session_compact", async () => {
        pi.sendMessage(
            {customType:"queue-resume",content:[{type:"text",text:"queued custom"}],display:false},
            {deliverAs:"followUp"},
        );
        appendFileSync("custom-queued", "yes");
        while (!existsSync("release-custom")) await new Promise(resolve => setTimeout(resolve, 10));
    });
};
"#,
                )
                .unwrap();
            },
            &["-e", "./queue-resume.mjs"],
        );

        c.send(object! {"type":"prompt",message:"seed the threshold"});
        let mut frames = Vec::new();
        loop {
            let frame = c.next();
            frames.push(frame.clone());
            if frame["type"] == "compaction_start" {
                let deadline = Instant::now() + FIXTURE_WAIT;
                while !c.dir.join("custom-queued").exists() {
                    assert!(Instant::now() < deadline, "custom message was never queued");
                    thread::sleep(Duration::from_millis(10));
                }
                // Pi keeps agent-level custom messages out of the session's
                // steering/follow-up queue while compaction is still running.
                assert_eq!(c.cmd("get_state")["data"]["pendingMessageCount"], 0);
                fs::write(c.dir.join("release-custom"), "").unwrap();
            }
            let done = frame["type"] == "agent_settled" && calls(&c).iter().any(|c| c == "CUSTOM");
            if done {
                break;
            }
        }

        assert_eq!(calls(&c), ["SEED", "SUMMARY", "CUSTOM"]);
        assert!(
            !frames.iter().any(|frame| frame["type"] == "queue_update"),
            "agent custom messages must not appear in session queue updates: {frames:?}"
        );
        assert_eq!(
            frames
                .iter()
                .filter(|frame| frame["type"] == "compaction_start")
                .map(|frame| frame["reason"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["threshold"]
        );
        assert_eq!(
            frames
                .iter()
                .filter(|frame| frame["type"] == "agent_start")
                .count(),
            2,
            "{frames:?}"
        );
        assert!(
            !frames
                .iter()
                .any(|frame| frame["type"] == "extension_error")
        );
        let messages = c.cmd("get_messages")["data"]["messages"].dump();
        assert!(messages.contains("queued custom"), "{messages}");
        assert!(
            c.cmd("get_entries")["data"]["entries"]
                .members()
                .any(|entry| entry["type"] == "compaction")
        );
    }

    #[test]
    fn compacts_only_once_after_overflow_recovery_already_attempted() {
        let mut c = Client::configured(
            "upstream-auto-overflow-once",
            r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    echo SUMMARY >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"recovered summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}'
else
    echo ATTEMPT >> calls
    printf 'data: {"error":{"message":"prompt is too long"}}\n\n'
fi
"#,
            |dir| {
                configure_models(dir);
            },
        );

        c.send(object! {"type":"prompt",message:"overflow twice"});
        let frames = collect_until_settled(&c);
        assert_eq!(calls(&c), ["ATTEMPT", "SUMMARY", "ATTEMPT"]);
        assert_eq!(
            frames
                .iter()
                .filter(|frame| frame["type"] == "compaction_start")
                .count(),
            1,
            "{frames:?}"
        );
        let ends: Vec<_> = frames
            .iter()
            .filter(|frame| frame["type"] == "compaction_end")
            .collect();
        assert_eq!(ends.len(), 2, "{frames:?}");
        assert_eq!(ends[0]["reason"], "overflow");
        assert_eq!(ends[0]["willRetry"], true);
        assert_eq!(ends[1]["reason"], "overflow");
        assert_eq!(ends[1]["willRetry"], false);
        assert_eq!(
            ends[1]["errorMessage"],
            "Context overflow recovery failed after one compact-and-retry attempt. Try reducing context or switching to a larger-context model."
        );
    }

    #[test]
    fn ignores_stale_pre_compaction_assistant_usage_on_pre_prompt_checks() {
        let mut c = Client::with_args(
            "upstream-auto-stale-preprompt",
            r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    echo SUMMARY >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"must not summarize"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}'
else
    echo TURN >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"continued"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
fi
"#,
            |dir| {
                configure_models(dir);
                write_session(
                    dir,
                    "stale-preprompt",
                    vec![
                        user("before compaction", 1),
                        linked(
                            assistant("large response before compaction", 610000, "stop", 2),
                            "u1",
                        ),
                        compaction("summary", "u1", "a2", 3),
                        linked_user("session recovery payload", 4, "c"),
                    ],
                );
            },
            &["--session", "session.jsonl"],
        );

        c.send(object! {"type":"prompt",message:"continue after recovery"});
        let frames = collect_until_settled(&c);
        assert_eq!(calls(&c), ["TURN"]);
        assert!(!c.dir.join("summary-request").exists());
        assert!(
            !frames
                .iter()
                .any(|frame| frame["type"] == "compaction_start"),
            "{frames:?}"
        );
    }

    #[test]
    fn triggers_threshold_compaction_for_error_messages_using_last_successful_usage() {
        let mut c = Client::configured(
            "upstream-auto-error-last-usage",
            r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    echo SUMMARY >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"summary after error"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}'
elif grep -q 'error after success' request; then
    echo ERROR >> calls
    printf 'data: {"error":{"message":"529 overloaded"}}\n\n'
else
    echo SEED >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"successful seed"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19989,"completion_tokens":1,"total_tokens":19990}}'
fi
"#,
            |dir| {
                configure_models(dir);
            },
        );

        c.send(object! {"type":"prompt",message:"seed successful usage"});
        c.until("type", "agent_settled");
        assert_eq!(calls(&c), ["SEED"]);
        c.send(object! {"type":"prompt",message:"error after success"});
        let frames = collect_until_settled(&c);
        assert_eq!(calls(&c), ["SEED", "ERROR", "SUMMARY"]);
        assert!(
            frames.iter().any(|frame| {
                frame["type"] == "compaction_start" && frame["reason"] == "threshold"
            }),
            "{frames:?}"
        );
        assert!(c.dir.join("summary-request").exists());
    }

    #[test]
    fn does_not_trigger_threshold_compaction_for_error_messages_without_prior_usage() {
        let mut c = Client::configured(
            "upstream-auto-error-no-usage",
            r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    echo SUMMARY >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"must not summarize"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}'
else
    echo ERROR >> calls
    printf 'data: {"error":{"message":"529 overloaded"}}\n\n'
fi
"#,
            |dir| {
                configure_models(dir);
            },
        );

        c.send(object! {"type":"prompt",message:"error without history"});
        let frames = collect_until_settled(&c);
        assert_eq!(calls(&c), ["ERROR"]);
        assert!(!c.dir.join("summary-request").exists());
        assert!(
            !frames
                .iter()
                .any(|frame| frame["type"] == "compaction_start"),
            "{frames:?}"
        );
    }

    #[test]
    fn does_not_trigger_threshold_compaction_for_errors_when_only_kept_pre_compaction_usage_exists()
    {
        let mut c = Client::with_args(
            "upstream-auto-kept-stale-usage",
            r#"
if grep -q 'context summarization assistant' request; then
    cp request summary-request
    echo SUMMARY >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"must not summarize"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}'
else
    echo TURN >> calls
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"continued"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
fi
"#,
            |dir| {
                configure_models(dir);
                write_session(
                    dir,
                    "kept-stale-usage",
                    vec![
                        user("kept user msg", 1),
                        linked(
                            assistant("kept response from before compaction", 190000, "stop", 2),
                            "u1",
                        ),
                        compaction("summary", "u1", "a2", 3),
                        linked_user("new prompt", 4, "c"),
                        error_assistant(5, "u4"),
                    ],
                );
            },
            &["--session", "session.jsonl"],
        );

        c.send(object! {"type":"prompt",message:"continue after the error"});
        let frames = collect_until_settled(&c);
        assert_eq!(calls(&c), ["TURN"]);
        assert!(!c.dir.join("summary-request").exists());
        assert!(
            !frames
                .iter()
                .any(|frame| frame["type"] == "compaction_start"),
            "{frames:?}"
        );
    }
}

#[test]
fn failed_extension_reload_keeps_the_session_usable() {
    let mut c = Client::configured("failed-reload", "exit 1", |dir| {
        command_test_node(dir);
        fs::write(
            dir.join("extensions/breaker.ts"),
            r#"import {writeFileSync} from "node:fs";
export default pi => pi.registerCommand("break-reload", {handler: async (_, ctx) => {
 writeFileSync(new URL("./broken.ts", import.meta.url), "export default (");
 try { await ctx.reload(); ctx.ui.notify("reloaded", "info"); }
 catch (error) { ctx.ui.notify("reload failed", "error"); }
}});"#,
        )
        .unwrap();
    });
    c.send(object! {"type":"prompt",id:"break",message:"/break-reload"});
    assert_eq!(c.until("method", "notify")["message"], "reload failed");
    c.until("id", "break");
    assert_eq!(c.cmd("get_state")["success"], true);
    assert_eq!(c.cmd("cycle_model")["success"], true);
    drop(c.child.stdin.take());
    let deadline = Instant::now() + FIXTURE_WAIT;
    while c.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "RPC server did not exit on EOF");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The real binary and curl against a closed local port: no model is needed.
fn closed_port_rpc(label: &str) -> (Child, BufReader<std::process::ChildStdout>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("typo-rpc-{label}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","apiKey":"none","baseUrl":"http://127.0.0.1:9/v1","models":[{"id":"one"}]}}}"#,
    )
    .unwrap();
    fs::write(dir.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &dir)
        .env("PI_CODING_AGENT_DIR", &dir)
        .env("PATH", "/usr/bin:/bin")
        .args(["--mode", "rpc", "--offline", "--no-session", "--model", "local/one"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    (child, stdout, dir)
}

#[test]
fn sigint_ends_rpc_when_the_client_has_stopped_reading() {
    let (mut child, mut stdout, dir) = closed_port_rpc("unread");
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, r#"{{"type":"get_state"}}"#).unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    stdin.write_all("{\"type\":\"get_state\"}\n".repeat(400).as_bytes()).unwrap();
    let deadline = Instant::now() + FIXTURE_WAIT;
    while rustix::io::ioctl_fionread(stdout.get_ref()).unwrap() < 16_000 {
        assert!(Instant::now() < deadline, "the pipe never filled");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(Command::new("/bin/kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("SIGINT did not end RPC mode");
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.code(), Some(130));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn prompts_sent_back_to_back_are_never_dropped() {
    let (mut child, stdout, dir) = closed_port_rpc("burst");
    let burst = concat!(
        r#"{"type":"prompt","id":"1","message":"AAA"}"#, "\n",
        r#"{"type":"prompt","id":"2","message":"BBB"}"#, "\n",
        r#"{"type":"prompt","id":"3","message":"CCC","streamingBehavior":"followUp"}"#, "\n",
    );
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(burst.as_bytes()).unwrap();
    let mut lines = stdout.lines();
    let mut next = || json::parse(&lines.next().unwrap().unwrap()).unwrap();
    let mut replies = std::collections::HashMap::new();
    let mut settled = false;
    while replies.len() < 3 || !settled {
        let frame = next();
        settled |= frame["type"] == "agent_settled";
        if frame["type"] == "response" {
            replies.insert(frame["id"].to_string(), frame);
        }
    }
    assert_eq!(replies["1"]["data"]["disposition"], "started");
    assert!(replies["2"]["error"].as_str().unwrap().contains("already processing"));
    assert_eq!(replies["3"]["data"]["disposition"], "queued");
    writeln!(child.stdin.as_mut().unwrap(), r#"{{"type":"get_messages","id":"m"}}"#).unwrap();
    let history = loop {
        let frame = next();
        if frame["id"] == "m" {
            break frame.dump();
        }
    };
    assert!(history.contains("AAA") && !history.contains("BBB"), "{history}");
    drop(child.stdin.take());
    child.wait().unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_closed_stdout_stops_the_running_command() {
    let (mut child, stdout, dir) = closed_port_rpc("gone");
    writeln!(
        child.stdin.as_mut().unwrap(),
        r#"{{"type":"bash","command":"echo $$ > pid.part && mv pid.part pid && exec sleep 30"}}"#
    )
    .unwrap();
    wait_for_file(&dir, "pid");
    drop(stdout);
    writeln!(child.stdin.as_mut().unwrap(), r#"{{"type":"get_state"}}"#).unwrap();
    let deadline = Instant::now() + RESPONSIVE_WAIT;
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "typo kept running");
        thread::sleep(Duration::from_millis(10));
    }
    let pid = fs::read_to_string(dir.join("pid")).unwrap();
    let alive = Command::new("/bin/kill")
        .args(["-0", pid.trim()])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "the command outlived typo");
    fs::remove_dir_all(dir).unwrap();
}
