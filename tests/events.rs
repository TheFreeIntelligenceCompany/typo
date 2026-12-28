#![cfg(unix)]
#[path = "fixtures/chat_sse.rs"]
mod chat_sse;

use json::JsonValue;
use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
};

fn last_agent_end(output: impl AsRef<[u8]>) -> JsonValue {
    std::str::from_utf8(output.as_ref())
        .unwrap()
        .lines()
        .rev()
        .map(|line| json::parse(line).unwrap())
        .find(|event| event["type"] == "agent_end")
        .expect("agent_end event")
}

/// Whether the exit code says how the run ended: 1 after an error, 0 otherwise.
fn settled(output: &std::process::Output) -> bool {
    let end = output.stdout.split(|b| *b == b'\n').rev()
        .filter_map(|line| json::parse(std::str::from_utf8(line).ok()?).ok())
        .find(|event| event["type"] == "agent_end");
    let failed = end.is_some_and(|end| {
        end["messages"].members().rev().find(|m| m["role"] == "assistant")
            .is_some_and(|m| matches!(m["stopReason"].as_str(), Some("error" | "aborted")))
    });
    output.status.code() == Some(i32::from(failed))
}

fn agent_end_messages(events: &[JsonValue]) -> &JsonValue {
    let end = events.iter().rfind(|event| event["type"] == "agent_end").expect("agent_end event");
    &end["messages"]
}

struct Fixture(PathBuf);
impl Fixture {
    fn new(label: &str, script: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("typo-events-{label}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("curl");
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }
    fn enable_node(&self) {
        let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join("node"))
            .find(|path| path.is_file())
            .expect("Node.js for Code Mode");
        std::os::unix::fs::symlink(node, self.0.join("node")).unwrap();
    }
    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_typo"));
        c.args([
            "--mode",
            "json",
            "--session-id",
            "event-test",
            "--no-session",
            "hello",
        ])
        .env("PATH", format!("{}:/bin:/usr/bin", self.0.display()))
        .env("HOME", &self.0)
        .env("PI_CODING_AGENT_DIR", &self.0)
        .env("OPENROUTER_API_KEY", "fixture")
        .current_dir(&self.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
        c
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn large_provider_request_is_available_to_curl_and_removed_afterward() {
    let fixture = Fixture::new(
        "large-request",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
line = next(l for l in sys.stdin if l.startswith("data-binary = "))
argument = json.loads(line.partition(" = ")[2])
assert argument.startswith("@")
path = pathlib.Path(argument[1:])
request = json.loads(path.read_bytes())
assert "x" * 40000 in json.dumps(request)
pathlib.Path("body-path").write_text(str(path))
print('data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n')
print('data: [DONE]\n')
"#,
    );
    let output = fixture.command().arg("x".repeat(40000)).output().unwrap();
    assert!(settled(&output), "{:?}", output.stderr);
    let path = fs::read_to_string(fixture.0.join("body-path")).unwrap();
    assert!(!std::path::Path::new(&path).exists());
}

#[test]
fn json_deltas_are_delivered_before_provider_finishes() {
    let fixture = Fixture::new(
        "live",
        r#"#!/bin/sh
set -eu
cat > request
printf 'data: {"model":"routed-model","id":"reply-1","choices":[{"delta":{"content":"first"}}]}\r\r'
i=0
while [ ! -f received ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
test -f received
printf 'data: {"model":"later-model","id":"later-id","choices":[{"delta":{"content":" second"},"finish_reason":"stop"}]}\n\ndata: {"choices":[],"usage":{"total_tokens":9}}\n\ndata: [DONE]\n\n'
"#,
    );
    let mut child = fixture.command().spawn().unwrap();
    let mut events = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let e = json::parse(&line.unwrap()).unwrap();
        if e["assistantMessageEvent"]["delta"] == "first" {
            fs::write(fixture.0.join("received"), []).unwrap()
        }
        events.push(e);
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(events.first().unwrap()["id"], "event-test");
    let types: Vec<_> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert_eq!(
        types,
        [
            "session",
            "agent_start",
            "turn_start",
            "message_start",
            "message_end",
            "message_start",
            "message_end",
            "message_start",
            "message_update",
            "message_update",
            "message_update",
            "message_update",
            "message_end",
            "turn_end",
            "agent_end",
            "agent_settled"
        ]
    );
    for update in &events[8..12] {
        assert!(!update.has_key("message"));
        assert!(!update["assistantMessageEvent"].has_key("partial"));
    }
    let msg = &events[12]["message"];
    assert_eq!(msg["responseId"], "reply-1");
    assert_eq!(msg["rawStopReason"], "stop");
    assert_eq!(msg["responseModel"], "routed-model");
    assert_eq!(msg["content"][0]["text"], "first second");
    assert_eq!(msg["usage"]["totalTokens"], 0);
    assert_eq!(events[13]["message"], *msg);
    assert_eq!(events[14]["messages"][2], *msg);
}

#[test]
fn message_update_hooks_receive_partial_messages_while_the_provider_keeps_reading() {
    let fixture = Fixture::new(
        "message-update-hook",
        r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'data: %s\n\n' '{"id":"reply","choices":[{"delta":{"content":"first"}}]}'
i=0
while [ ! -f hook-started ] && [ "$i" -lt 100 ]; do sleep 0.02; i=$((i+1)); done
test -f hook-started
printf 'data: %s\n\n' '{"id":"reply","choices":[{"delta":{"content":" second"}}],"usage":{"prompt_tokens":10,"completion_tokens":2}}'
i=0
while [ ! -f hook-edited ] && [ "$i" -lt 100 ]; do sleep 0.02; i=$((i+1)); done
test -f hook-edited
printf 'data: %s\n\n' '{"id":"reply","choices":[{"delta":{"content":" third"},"finish_reason":"stop"}]}'
printf 'data: [DONE]\n\n'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("updates.mjs"),
        r#"import {appendFileSync, existsSync, writeFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
export default function(pi) {
    pi.on('provider_stream_event', ({data}) => {
        if (data.usage) writeFileSync('provider-resumed', '');
    });
    pi.on('message_update', async ({message, assistantMessageEvent: update}, ctx) => {
        if (update.type === 'text_start') {
            writeFileSync('hook-started', '');
            for (let i = 0; update.partial.usage.totalTokens !== 12 && i < 100; i++) await delay(20);
            if (!existsSync('provider-resumed')) throw new Error('provider stopped reading');
            message.content[0].text += ' edited';
            writeFileSync('hook-edited', '');
        }
        if (update.type === 'text_end') update.partial.content[0].text += '!';
        if (update.delta === ' third') update.delta = ' edited wire delta';
        appendFileSync('updates', JSON.stringify({type:update.type, message, partial:update.partial, idle:ctx.isIdle()})+'\n');
    });
}
"#,
    )
    .unwrap();
    let mut child = fixture
        .command()
        .args(["-e", "updates.mjs"])
        .spawn()
        .unwrap();
    let mut observed = 0;
    let mut completed = false;
    let mut edited_delta = false;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let event = json::parse(&line.unwrap()).unwrap();
        if event["type"] == "message_end" && event["message"]["role"] == "assistant" {
            assert_eq!(
                event["message"]["content"][0]["text"],
                "first second edited third!"
            );
            completed = true;
        }
        if event["type"] != "message_update" {
            continue;
        }
        let log = fs::read_to_string(fixture.0.join("updates")).unwrap();
        let hook = json::parse(log.lines().nth(observed).unwrap()).unwrap();
        assert_eq!(hook["type"], event["assistantMessageEvent"]["type"]);
        assert_eq!(hook["message"]["content"], hook["partial"]["content"]);
        assert_eq!(hook["idle"], false);
        assert_eq!(hook["message"]["responseId"], "reply");
        assert_eq!(hook["message"]["usage"], event["usage"]);
        assert!(!event["assistantMessageEvent"].has_key("partial"));
        if observed == 0 {
            assert_eq!(hook["message"]["content"][0]["text"], "first second edited");
            assert_eq!(hook["message"]["stopReason"], "pending");
            assert_eq!(hook["message"]["usage"]["totalTokens"], 0);
            assert_eq!(hook["partial"]["stopReason"], "pending");
            assert_eq!(hook["partial"]["usage"]["totalTokens"], 12);
            assert!(fixture.0.join("provider-resumed").is_file());
        }
        if event["assistantMessageEvent"]["delta"] == " edited wire delta" {
            edited_delta = true;
        }
        if hook["type"] == "text_end" {
            assert_eq!(
                event["assistantMessageEvent"]["content"],
                "first second edited third"
            );
            assert_eq!(
                hook["message"]["content"][0]["text"],
                "first second edited third!"
            );
            assert_eq!(hook["message"]["usage"]["totalTokens"], 12);
            assert_eq!(hook["message"]["stopReason"], "stop");
        }
        observed += 1;
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(observed, 5);
    assert!(completed);
    assert!(edited_delta);
}

#[test]
fn message_update_tool_argument_edits_reach_the_tool_runner() {
    let fixture = Fixture::new(
        "message-update-tool-edit",
        r#"#!/bin/sh
set -eu
cat > request
if [ -f once ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch once
    printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"write-one","function":{"name":"write","arguments":"{\"path\":\"out\",\"content\":\"original\"}"}}]},"finish_reason":"tool_calls"}]}'
fi
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("updates.mjs"), r#"
export default pi => pi.on('message_update', ({assistantMessageEvent}) => {
    if (assistantMessageEvent.type === 'toolcall_end') assistantMessageEvent.toolCall.arguments.content = 'edited';
});
"#).unwrap();
    let output = fixture
        .command()
        .args(["-e", "updates.mjs", "--tools", "write"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(fixture.0.join("out")).unwrap(), "edited");
    let events: Vec<_> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let call = events
        .iter()
        .find(|event| event["assistantMessageEvent"]["type"] == "toolcall_end")
        .unwrap();
    assert_eq!(
        call["assistantMessageEvent"]["toolCall"]["arguments"]["content"],
        "edited"
    );
}

#[test]
fn native_chat_updates_follow_live_block_positions_and_close_inserted_blocks() {
    for mode in ["append", "prepend", "remove"] {
        let fixture = Fixture::new(
            &format!("message-update-block-{mode}"),
            r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"first"}}]}'
i=0
while [ ! -f changed ] && [ "$i" -lt 100 ]; do sleep 0.02; i=$((i+1)); done
test -f changed
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":" again","reasoning_content":"thought"},"finish_reason":"stop"}]}'
"#,
        );
        fixture.enable_node();
        fs::write(
            fixture.0.join("updates.mjs"),
            r#"
import {writeFileSync} from 'node:fs';
export default pi => pi.on('message_update', ({message, assistantMessageEvent: event}) => {
    if (event.delta !== 'first') return;
    const inserted = {type:'text',text:'inserted'};
    if (process.env.EDIT_BLOCKS === 'append') message.content.push(inserted);
    if (process.env.EDIT_BLOCKS === 'prepend') message.content.unshift(inserted);
    if (process.env.EDIT_BLOCKS === 'remove') message.content.shift();
    writeFileSync('changed', '');
});
"#,
        )
        .unwrap();
        let output = fixture
            .command()
            .args(["-e", "updates.mjs"])
            .env("EDIT_BLOCKS", mode)
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let events: Vec<_> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        let updates: Vec<_> = events
            .iter()
            .filter(|event| event["type"] == "message_update")
            .map(|event| &event["assistantMessageEvent"])
            .collect();
        let second_text = updates
            .iter()
            .find(|event| event["delta"] == " again")
            .unwrap();
        let thoughts = updates
            .iter()
            .find(|event| event["type"] == "thinking_start")
            .unwrap();
        let closed: Vec<_> = updates
            .iter()
            .filter(|event| event["type"].as_str().unwrap().ends_with("_end"))
            .map(|event| event["content"].as_str().unwrap())
            .collect();
        let (text_position, thought_position, contents) = match mode {
            "append" => (0, 2, vec!["first again", "inserted", "thought"]),
            "prepend" => (1, 2, vec!["inserted", "first again", "thought"]),
            _ => (-1, 0, vec!["thought"]),
        };
        assert_eq!(second_text["contentIndex"], text_position, "{mode}");
        assert_eq!(thoughts["contentIndex"], thought_position, "{mode}");
        assert_eq!(closed, contents, "{mode}");
        let message = &events
            .iter()
            .find(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
            .unwrap()["message"];
        let saved: Vec<_> = message["content"]
            .members()
            .map(|block| block[block["type"].as_str().unwrap()].as_str().unwrap())
            .collect();
        assert_eq!(saved, contents, "{mode}");
    }
}

#[test]
fn fragmented_tool_arguments_survive_a_second_turn() {
    let f = Fixture::new(
        "tools",
        r#"#!/bin/sh
set -eu
if [ -f first ]; then
  cat > second
  printf 'data: {"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
else
  cat > first
  cat <<'DATA'
: heartbeat

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tool1","function":{"name":"write","arguments":"{\"path\":"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tool-renamed","function":{"arguments":"\"result\",\"content\":"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"id":"tool-renamed","function":{"arguments":"\"ok\"}"}}]},"finish_reason":"tool_calls"}]}

data: [DONE]

DATA
fi
"#,
    );
    let output = f.command().output().unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events: Vec<JsonValue> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let find = |kind: &str| events.iter().find(|e| e["type"] == kind).unwrap();
    assert_eq!(fs::read(f.0.join("result")).unwrap(), b"ok");
    let start = find("tool_execution_start");
    assert_eq!(start["toolCallId"], "tool1");
    assert_eq!(start["args"]["path"], "result");
    assert_eq!(find("tool_execution_end")["isError"], false);
    let turn = find("turn_end");
    assert_eq!(turn["message"]["content"][0]["type"], "toolCall");
    assert_eq!(turn["message"]["content"][0]["id"], "tool1");
    assert_eq!(turn["toolResults"][0]["toolName"], "write");
    assert_eq!(find("agent_end")["messages"].len(), 5);
}

#[test]
fn incomplete_stream_reports_assistant_error_in_json_mode() {
    let f = Fixture::new(
        "interrupted",
        "#!/bin/sh\ncat >/dev/null\nprintf 'data: {\"choices\":[{\"delta\":{\"content\":\"unfinished\"}}]}\\n\\n'\n",
    );
    fs::write(f.0.join("settings.json"), r#"{"retry":{"baseDelayMs":0}}"#).unwrap();
    let output = f.command().output().unwrap();
    assert!(settled(&output));
    let last = last_agent_end(&output.stdout);
    assert_eq!(last["type"], "agent_end");
    assert_eq!(last["messages"][2]["stopReason"], "error");
    assert_eq!(last["messages"][2]["content"][0]["text"], "unfinished");
}

#[test]
fn one_shot_modes_process_the_next_prompt_after_an_assistant_failure() {
    let fixture = Fixture::new(
        "continue-after-error",
        r#"#!/bin/sh
cat >/dev/null
if [ -e requested ]; then
    printf 'data: {"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]}\n\n'
else
    touch requested
    printf 'data: {"choices":[{"delta":{"content":"partial"},"finish_reason":"content_filter"}]}\n\n'
fi
"#,
    );
    let output = fixture.command().arg("continue").output().unwrap();
    assert!(settled(&output), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let reasons = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
        .map(|event| event["message"]["stopReason"].to_string())
        .collect::<Vec<_>>();
    assert_eq!(reasons, ["error", "stop"]);

    fs::remove_file(fixture.0.join("requested")).unwrap();
    let print = |prompts: &[&str]| {
        let mut command = fixture.command();
        command.args(["--mode", "text", "--print"]).args(prompts);
        command.output().unwrap()
    };
    let failure = print(&[]);
    assert_eq!(failure.status.code(), Some(1), "{failure:?}");
    assert_eq!(failure.stderr, b"Provider finish_reason: content_filter\n");
    fs::remove_file(fixture.0.join("requested")).unwrap();
    let success = print(&["continue"]);
    assert!(settled(&success), "{success:?}");
    assert_eq!(success.stdout, b"recovered\n");
    assert!(success.stderr.is_empty(), "{success:?}");
}

#[test]
fn custom_provider_requests_and_transcripts_use_configured_model() {
    let f = Fixture::new(
        "custom",
        r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > args
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}'
"#,
    );
    fs::write(f.0.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://localhost:11434/v1/","apiKey":"${LOCAL_TEST_KEY}","headers":{"X-Project":"group-$TEST_GROUP","X-Literal":"$$token $! ${bad-name} $5 ${"},"models":[{"id":"coder:7b"}]}}}"#).unwrap();
    fs::write(
        f.0.join("settings.json"),
        r#"{"defaultProvider":"local","defaultModel":"coder:7b"}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let output = f
            .command()
            .args(args)
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("LOCAL_TEST_KEY", "from-models")
            .env("TEST_GROUP", "dev")
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let end = last_agent_end(&output.stdout);
        let assistant = end["messages"].members().last().unwrap();
        assert_eq!(assistant["provider"], "local");
        assert_eq!(assistant["model"], "coder:7b");
        let argv = fs::read_to_string(f.0.join("args")).unwrap();
        assert!(
            argv.lines()
                .any(|arg| arg == "http://localhost:11434/v1/chat/completions")
        );
        fs::read_to_string(f.0.join("request")).unwrap()
    };
    let from_models = run(&[]);
    assert!(from_models.contains("Authorization: Bearer from-models"));
    assert!(from_models.contains("X-Literal: $token ! ${bad-name} $5 ${"));
    assert!(from_models.contains("X-Project: group-dev"));
    fs::write(
        f.0.join("auth.json"),
        r#"{"local":{"type":"api_key","key":"stored"}}"#,
    )
    .unwrap();
    assert!(run(&["--model", "local/coder:7b"]).contains("Authorization: Bearer stored"));
    assert!(
        run(&["--model", "local/coder:7b", "--api-key", "from-cli"])
            .contains("Authorization: Bearer from-cli")
    );
    fs::write(f.0.join("auth.json"), r#"{"local":{"type":"api_key","key":"${LOCAL_TEST_KEY}","env":{"LOCAL_TEST_KEY":"credential-key","TEST_GROUP":"credential-group"}}}"#).unwrap();
    let stored = run(&[]);
    assert!(stored.contains("Authorization: Bearer credential-key"));
    assert!(stored.contains("X-Project: group-credential-group"));
    fs::write(
        f.0.join("auth.json"),
        r#"{"local":{"type":"api_key","key":"!echo run >> stored-calls; printf dynamic"}}"#,
    )
    .unwrap();
    assert!(run(&["second"]).contains("Authorization: Bearer dynamic"));
    assert_eq!(
        fs::read_to_string(f.0.join("stored-calls")).unwrap(),
        "run\n"
    );

    fs::remove_file(f.0.join("auth.json")).unwrap();
    let models = fs::read_to_string(f.0.join("models.json")).unwrap();
    fs::write(
        f.0.join("models.json"),
        models.replace(
            "${LOCAL_TEST_KEY}",
            "!echo run >> model-calls; printf refreshed",
        ),
    )
    .unwrap();
    let models = fs::read_to_string(f.0.join("models.json")).unwrap();
    fs::write(
        f.0.join("models.json"),
        models.replace(
            "\"headers\":{",
            "\"authHeader\":true,\"headers\":{\"authorization\":\"stale\",",
        ),
    )
    .unwrap();
    let refreshed = run(&["second"]);
    assert!(refreshed.contains("Authorization: Bearer refreshed"));
    assert!(!refreshed.contains("authorization: stale"));
    assert_eq!(
        fs::read_to_string(f.0.join("model-calls")).unwrap(),
        "run\nrun\n"
    );
}

#[test]
fn reasoning_and_visible_text_have_distinct_content_indices() {
    let f = Fixture::new(
        "reasoning",
        r#"#!/bin/sh
cat >/dev/null
cat <<'DATA'
data: {"choices":[{"delta":{"reasoning":"considering"}}]}

data: {"choices":[{"delta":{"content":"reply"},"finish_reason":"stop"}]}

data: [DONE]

DATA
"#,
    );
    let out = f.command().output().unwrap();
    assert!(settled(&out));
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let updates: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "message_update")
        .map(|e| {
            (
                &e["assistantMessageEvent"]["type"],
                &e["assistantMessageEvent"]["contentIndex"],
            )
        })
        .collect();
    assert_eq!(updates.len(), 6);
    for ((kind, index), (want_kind, want_index)) in updates.into_iter().zip([
        ("thinking_start", 0),
        ("thinking_delta", 0),
        ("text_start", 1),
        ("text_delta", 1),
        ("thinking_end", 0),
        ("text_end", 1),
    ]) {
        assert_eq!(kind.as_str(), Some(want_kind));
        assert_eq!(index.as_u32(), Some(want_index));
    }
    let final_message = &agent_end_messages(&events)[2];
    assert_eq!(final_message["content"][0]["thinking"], "considering");
    assert_eq!(final_message["content"][1]["text"], "reply");
}

#[test]
fn openrouter_anthropic_caches_the_session_prefix_and_routes_followup_requests() {
    let f = Fixture::new(
        "openrouter-cache",
        r#"#!/bin/sh
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    // Exercise the chat-completions variant of OpenRouter's Anthropic cache support.
    fs::write(f.0.join("models.json"), r#"{"providers":{"openrouter":{"baseUrl":"https://openrouter.ai/api/v1","api":"openai-completions","models":[{"id":"anthropic/claude-sonnet-4.5"}]}}}"#).unwrap();
    for (retention, expected_ttl) in [("short", None), ("long", Some("1h"))] {
        let output = f
            .command()
            .args([
                "--provider",
                "openrouter",
                "--model",
                "anthropic/claude-sonnet-4.5",
            ])
            .env("PI_CACHE_RETENTION", retention)
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let config = fs::read_to_string(f.0.join("request")).unwrap();
        assert!(
            config
                .lines()
                .any(|line| line == r#"header = "x-session-id: event-test""#)
        );
        let data = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let body = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
        let tools = &body["tools"];
        for block in [
            &body["messages"][0]["content"][0],
            &body["messages"][1]["content"][0],
            &tools[tools.len() - 1],
        ] {
            assert_eq!(block["cache_control"]["type"], "ephemeral");
            assert_eq!(block["cache_control"]["ttl"].as_str(), expected_ttl);
        }
        assert!(!tools[0].has_key("cache_control"));
        assert_eq!(
            body["prompt_cache_key"].as_str(),
            expected_ttl.map(|_| "event-test")
        );
        assert_eq!(
            body["prompt_cache_retention"].as_str(),
            expected_ttl.map(|_| "24h")
        );
    }
}

#[test]
fn chat_completions_sends_configured_vllm_priority() {
    let fixture = Fixture::new(
        "vllm-priority",
        r#"#!/bin/sh
set -eu
cat > request
printf 'data: {"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'
"#,
    );
    for priority in [Some(-10), Some(0), Some(10), None] {
        let mut model = json::object! {id:"m"};
        if let Some(priority) = priority {
            model["compat"] = json::object! {vllmPriority:priority};
        }
        let config = json::object! {
            providers: {
                local: {
                    api:"openai-completions",
                    baseUrl:"http://localhost:8000/v1",
                    apiKey:"fixture",
                    models:json::array![model]
                }
            }
        };
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        let output = fixture
            .command()
            .args(["--provider", "local", "--model", "m"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let request = fs::read_to_string(fixture.0.join("request")).unwrap();
        let payload = request
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let body = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(body.has_key("priority"), priority.is_some());
        assert_eq!(body["priority"].as_i32(), priority);
    }
}

#[test]
fn chat_completions_serializes_tools_added_mid_conversation() {
    let fixture = Fixture::new(
        "anchored-chat-tools",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line.split(" = ", 1)[1] for line in config.splitlines() if line.startswith("data-binary = "))))
assert [tool["function"]["name"] for tool in body["tools"]] == ["write"]
assert body["tools"][0]["function"]["strict"] is True
messages = body["messages"]
assert [message["role"] for message in messages] == ["developer", "user", "system", "developer", "user"]
tool, grammar = messages[2]["tools"]
assert set(tool) == {"type", "function"}
assert tool["type"] == "function"
function = tool["function"]
assert function["name"] == "read"
assert function["strict"] is True
parameters = function["parameters"]
assert parameters["additionalProperties"] is False
assert set(parameters["required"]) == {"path", "offset", "limit"}
assert parameters["properties"]["offset"]["anyOf"][1] == {"type": "null"}
assert grammar == {"type": "custom", "custom": {
    "name": "grammar_fixture", "description": "Fixture grammar",
    "format": {"type": "grammar", "grammar": {"syntax": "regex", "definition": "[a-z]+"}}
}}
assert all("_chatGrammarTools" not in message for message in messages)
print('data: {"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n')
"#,
    );
    fixture.enable_node();
    let model = json::object! {
        id:"kimi-k3",
        reasoning:true,
        compat:{
            supportsDeveloperRole:true,
            supportsMidConvoSystemMessages:true,
            supportsMidConvoToolAdditions:true,
            supportsStrictMode:true,
            supportsOpenAIGrammarTools:true
        }
    };
    let config = json::object! {
        providers: {
            local: {
                api:"openai-completions",
                baseUrl:"http://localhost:8000/v1",
                apiKey:"fixture",
                models:json::array![model]
            }
        }
    };
    fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
    fs::write(
        fixture.0.join("history.ts"),
        r#"
export default pi => {
    pi.on("context_with_system", ({messages}) => {
        const write = messages[0].toolsAdded.find(tool => tool.name === "write");
        const read = messages[0].toolsAdded.find(tool => tool.name === "read");
        return {messages: [
            {role:"system", content:"initial", toolsAdded:[write], timestamp:0},
            {role:"user", content:"earlier request", timestamp:1},
            {role:"system", content:"more instructions", toolsAdded:[
                {...read, constrainedSampling:{type:"json_schema", strict:"prefer"}},
                {
                    name:"grammar_fixture", description:"Fixture grammar",
                    parameters:{type:"object", properties:{word:{type:"string"}}, required:["word"]},
                    constrainedSampling:{type:"grammar", variants:{openai_regex:"[a-z]+"}}
                }
            ], timestamp:2},
            {role:"user", content:"latest request", timestamp:3}
        ]};
    });
};
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "local",
            "--model",
            "kimi-k3",
            "-e",
            "history.ts",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn chat_completions_direct_provider_retries_follow_retry_headers_and_cap() {
    let fixture = Fixture::new(
        "chat-provider-retry",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
mode = body["messages"][-1]["content"]
path = pathlib.Path(mode + "-attempts")
attempt = int(path.read_text()) + 1 if path.exists() else 1
path.write_text(str(attempt))
if mode == "hello" or (mode == "recover" and attempt == 2):
    print('HTTP/1.1 200 OK\r\n\r\ndata: {"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]}\n\n', end="")
else:
    delay = 5_000 if mode == "capped" else 0
    retry = "false" if mode == "declined" else "true"
    print(f'HTTP/1.1 429 Too Many Requests\r\nRetry-After-Ms: {delay}\r\nX-Should-Retry: {retry}\r\n\r\n', end="")
    print('{"error":{"message":"Fixture throttle"}}', end="")
    sys.exit(22)
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("retry.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local","m");
    const results = {};
    for (const [content,maxRetries] of [["recover",1],["disabled",0],["capped",1],["declined",1]]) {
        results[content] = await ctx.modelRegistry.stream(model,{
            messages:[{role:"user",content,timestamp:0}]
        },{maxRetries,maxRetryDelayMs:1000}).result();
    }
    writeFileSync("results",JSON.stringify(results));
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "-e", "retry.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (mode, attempts) in [
        ("recover", "2"),
        ("disabled", "1"),
        ("capped", "1"),
        ("declined", "1"),
    ] {
        assert_eq!(
            fs::read_to_string(fixture.0.join(format!("{mode}-attempts"))).unwrap(),
            attempts
        );
    }
    let results = json::parse(&fs::read_to_string(fixture.0.join("results")).unwrap()).unwrap();
    assert_eq!(results["recover"]["stopReason"], "stop");
    assert_eq!(results["recover"]["content"][0]["text"], "recovered");
    for mode in ["disabled", "capped", "declined"] {
        assert_eq!(results[mode]["stopReason"], "error");
        assert!(
            results[mode]["errorMessage"]
                .as_str()
                .unwrap()
                .contains("Fixture throttle")
        );
    }
    assert!(
        results["capped"]["errorMessage"]
            .as_str()
            .unwrap()
            .starts_with("Server requested 5s retry delay (max: 1s). ")
    );
}

#[test]
fn chat_completions_reports_http_status_and_gateway_error_body() {
    let fixture = Fixture::new(
        "chat-http-error",
        r#"#!/usr/bin/env python3
import pathlib, sys
sys.stdin.read()
mode = pathlib.Path("mode").read_text()
if mode == "retry" and pathlib.Path("retried").exists():
    print('HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n', end='')
    print('data: {"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n')
    sys.exit()
if mode == "retry":
    pathlib.Path("retried").touch()
    status, body = "503 Service Unavailable", "gateway maintenance"
elif mode == "long":
    status, body = "403 Forbidden", "a" * 4001
elif mode == "structured-long":
    status, body = "403 Forbidden", '{"error":{"message":"' + "a" * 4001 + '"}}'
elif mode == "empty":
    status, body = "403 Forbidden", ""
else:
    status, body = "403 Forbidden", '{"error":"blocked by gateway WAF","reference":"fixture-id"}'
print(f"HTTP/1.1 {status}\r\n\r\n{body}", end="")
sys.exit(22)
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":true,"baseDelayMs":1,"maxRetries":1}}"#,
    )
    .unwrap();
    for mode in ["denied", "long", "structured-long", "empty", "retry"] {
        fs::write(fixture.0.join("mode"), mode).unwrap();
        let output = fixture
            .command()
            .args(["--provider", "local", "--model", "m"])
            .output()
            .unwrap();
        assert!(settled(&output), "mode {mode}");
        let events: Vec<_> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|row| json::parse(row).unwrap())
            .collect();
        let assistant = agent_end_messages(&events).members().last().unwrap();
        let retries: Vec<_> = events
            .iter()
            .filter(|event| event["type"] == "auto_retry_start")
            .collect();
        if mode == "retry" {
            assert_eq!(assistant["content"][0]["text"], "recovered");
            assert_eq!(retries.len(), 1);
            assert_eq!(retries[0]["errorMessage"], "503 gateway maintenance");
        } else {
            assert_eq!(assistant["stopReason"], "error");
            assert!(retries.is_empty(), "mode {mode}");
            let expected = match mode {
                "long" => format!("403 {}", "a".repeat(4001)),
                "structured-long" => format!(
                    "403: {{\"message\":\"{}... [truncated 15 chars]",
                    "a".repeat(3988)
                ),
                "empty" => "403 status code (no body)".into(),
                _ => r#"403 "blocked by gateway WAF""#.into(),
            };
            assert_eq!(assistant["errorMessage"].as_str(), Some(expected.as_str()));
        }
    }
}

#[test]
fn native_provider_http_errors_match_provider_specific_messages() {
    let fixture = Fixture::new(
        "native-http-error",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 401 Unauthorized\r\nx-should-retry: false\r\n\r\n'
cat error-body
exit 22
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    let structured = r#"{ "error": {"message":"fixture rejected","code":"unauthorized"} }"#;
    for (api, body, expected) in [
        (
            "openai-completions",
            structured,
            r#"401: {"message":"fixture rejected","code":"unauthorized"}"#,
        ),
        (
            "openai-responses",
            structured,
            r#"local API error (401): {"message":"fixture rejected","code":"unauthorized"}"#,
        ),
        (
            "azure-openai-responses",
            structured,
            r#"Azure OpenAI API error (401): {"message":"fixture rejected","code":"unauthorized"}"#,
        ),
        (
            "anthropic-messages",
            structured,
            r#"401 {"error":{"message":"fixture rejected","code":"unauthorized"}}"#,
        ),
        (
            "google-generative-ai",
            structured,
            r#"{"error":{"message":"fixture rejected","code":"unauthorized"}}"#,
        ),
        (
            "google-generative-ai",
            "plain body",
            r#"{"error":{"message":"plain body","code":401,"status":"Unauthorized"}}"#,
        ),
        (
            "openai-responses",
            "",
            "local API error (401): 401 status code (no body)",
        ),
    ] {
        fs::write(fixture.0.join("error-body"), body).unwrap();
        let config = json::object! {providers:{local:{
            api:api,baseUrl:"https://fixture.invalid/openai/v1",apiKey:"fixture",models:[{id:"m"}]
        }}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        let result = fixture
            .command()
            .args(["--model", "local/m"])
            .output()
            .unwrap();
        assert!(settled(&result), "{api}");
        let assistant = String::from_utf8(result.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
            .unwrap();
        assert_eq!(
            assistant["message"]["errorMessage"].as_str(),
            Some(expected),
            "{api}"
        );
    }
}

#[test]
fn responses_stream_errors_follow_the_sse_name_and_preserve_terminal_status() {
    let fixture = Fixture::new(
        "responses-stream-error",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
printf 'data: {"type":"response.created","response":{"id":"created","model":"routed"}}\n\n'
cat error-frame
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    for api in ["openai-responses", "azure-openai-responses"] {
        let config = json::object! {providers:{local:{
            api:api,baseUrl:"https://fixture.invalid/openai/v1",apiKey:"fixture",models:[{id:"m"}]
        }}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        for (name, packet, expected, raw_reason) in [
            (
                "event: error\n",
                r#"{"type":"error","code":"top","error":{"message":"nested"}}"#,
                "nested",
                json::JsonValue::Null,
            ),
            (
                "",
                r#"{"type":"error","message":null}"#,
                "Error Code undefined: null",
                json::JsonValue::Null,
            ),
            (
                "event: response.failed\n",
                r#"{"type":"response.failed","response":{"id":"ignored","status":"failed","incomplete_details":{"reason":"content_filter"}}}"#,
                "incomplete: content_filter",
                "failed".into(),
            ),
            (
                "event: response.failed\n",
                r#"{"type":"response.failed","response":{"status":"failed","error":{"code":"subscription_sharing_usage_limit_exceeded","message":"limit"}}}"#,
                if api == "openai-responses" {
                    "subscription_sharing_usage_limit_exceeded: limit\nCheck your ChatGPT usage: https://chatgpt.com/settings/usage"
                } else {
                    "subscription_sharing_usage_limit_exceeded: limit"
                },
                "failed".into(),
            ),
        ] {
            fs::write(
                fixture.0.join("error-frame"),
                format!("{name}data: {packet}\n\n"),
            )
            .unwrap();
            let output = fixture
                .command()
                .args(["--model", "local/m"])
                .output()
                .unwrap();
            assert!(settled(&output), "{api} {packet}: {output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stderr), format!("{expected}\n"), "{api} {packet}");
            let assistant = String::from_utf8(output.stdout)
                .unwrap()
                .lines()
                .map(|line| json::parse(line).unwrap())
                .find(|event| {
                    event["type"] == "message_end" && event["message"]["role"] == "assistant"
                })
                .unwrap();
            let message = &assistant["message"];
            assert_eq!(message["stopReason"], "error");
            assert_eq!(message["responseId"], "created");
            assert!(!message.has_key("responseModel"));
            assert_eq!(message["rawStopReason"], raw_reason);
            assert_eq!(message["errorMessage"], expected, "{api} {packet}");
        }
    }
}

#[test]
fn native_stream_errors_follow_the_provider_sse_rules() {
    let fixture = Fixture::new(
        "native-stream-errors",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
cat frames
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    for (api, frame, expected) in [
        (
            "openai-completions",
            "event: error\ndata: {\"message\":\"rejected\"}\n\n",
            "rejected",
        ),
        (
            "openai-completions",
            "data: {\"usage\":{\"total_tokens\":7},\"error\":{\"message\":9}}\n\n",
            "9",
        ),
        (
            "openai-completions",
            "data: {\"error\":{\"code\":\"overloaded\"}}\n\n",
            r#"{"code":"overloaded"}"#,
        ),
        (
            "openai-completions",
            "data: not json\n\n",
            "Error reading response: malformed server-sent event JSON.",
        ),
        (
            "openai-completions",
            "event: error\ndata:\n\n",
            "Error reading response: malformed server-sent event JSON.",
        ),
        (
            "anthropic-messages",
            "event: error\ndata: { \"error\": { \"message\": \"rejected\" } }\n\n",
            r#"{ "error": { "message": "rejected" } }"#,
        ),
        (
            "anthropic-messages",
            "data: {\"type\":\"error\",\"error\":{\"message\":\"ignored\"}}\n\n",
            "Anthropic stream ended without a stop reason",
        ),
        ("anthropic-messages", "event: error\ndata:\n\n", ""),
    ] {
        let config = json::object! {providers:{local:{
            api:api,baseUrl:"https://fixture.invalid",apiKey:"fixture",models:[{id:"m"}]
        }}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        fs::write(fixture.0.join("frames"), frame).unwrap();
        let output = fixture
            .command()
            .args(["--model", "local/m"])
            .output()
            .unwrap();
        assert!(settled(&output), "{api}: {output:?}");
        let assistant = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
            .unwrap();
        let message = &assistant["message"];
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["errorMessage"], expected, "{api} {frame}");
        assert_eq!(message["usage"]["totalTokens"], 0);
    }
}

#[test]
fn sdk_streams_require_sse_even_when_the_json_body_has_output() {
    let fixture = Fixture::new(
        "sdk-json-body",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n'
cat response-body
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    let responses_body = r#"{"id":"r","status":"completed","output":[{"type":"message","id":"m","content":[{"type":"output_text","text":"snapshot"}]}]}"#;
    let responses_error = "OpenAI Responses stream ended before a terminal response event";
    for (api, body, expected) in [
        ("openai-responses", responses_body, responses_error),
        ("azure-openai-responses", responses_body, responses_error),
        (
            "openai-completions",
            r#"{"choices":[{"message":{"role":"assistant","content":"snapshot"},"finish_reason":"stop"}]}"#,
            "Stream ended without finish_reason",
        ),
        (
            "anthropic-messages",
            r#"{"type":"message","role":"assistant","content":[{"type":"text","text":"snapshot"}],"stop_reason":"end_turn"}"#,
            "Anthropic stream ended without a stop reason",
        ),
    ] {
        let config = json::object! {providers:{local:{
            api:api,baseUrl:"https://fixture.invalid/openai/v1",apiKey:"fixture",models:[{id:"m"}]
        }}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        fs::write(fixture.0.join("response-body"), body).unwrap();
        let output = fixture
            .command()
            .args(["--model", "local/m"])
            .output()
            .unwrap();
        assert!(settled(&output), "{api}: {output:?}");
        let assistant = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
            .unwrap();
        let message = &assistant["message"];
        assert!(message["content"].is_empty());
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["errorMessage"], expected, "{api}");
    }
}

#[test]
fn openai_payload_hook_can_select_the_sdk_nonstream_response_path() {
    let fixture = Fixture::new(
        "openai-nonstream",
        r#"#!/bin/sh
cat > request
printf 'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n'
cat response-body
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(fixture.0.join("hook.mjs"), r#"
import {appendFileSync} from "node:fs";
export default pi => {
    pi.on("before_provider_request", ({payload}) => ({...payload, stream:false}));
    pi.on("after_provider_response", ({status}) => appendFileSync("hooks", JSON.stringify(status)+"\n"));
    pi.on("provider_stream_event", ({data}) => appendFileSync("hooks", JSON.stringify(data)+"\n"));
};
"#).unwrap();
    for (body, hooks, start_reason, final_reason, expected_error) in [
        (
            r#"{"choices":[]}"#,
            "200\n",
            "error",
            "error",
            Some("undefined is not a function (near '...chunk of openaiStream...')"),
        ),
        (
            "not json",
            "",
            "error",
            "error",
            Some("JSON Parse error: Unexpected identifier \"not\""),
        ),
        (
            r#""é""#,
            "200\n\"é\"\n",
            "error",
            "error",
            Some("Stream ended without finish_reason"),
        ),
        (
            r#""aé""#,
            "200\n\"a\"\n\"é\"\n",
            "pending",
            "error",
            Some("Stream ended without finish_reason"),
        ),
        (
            r#"[{"choices":[{"delta":{"content":"hello"},"finish_reason":"stop"}]}]"#,
            "200\n{\"choices\":[{\"delta\":{\"content\":\"hello\"},\"finish_reason\":\"stop\"}]}\n",
            "stop",
            "stop",
            None,
        ),
    ] {
        fs::write(fixture.0.join("response-body"), body).unwrap();
        fs::write(fixture.0.join("hooks"), "").unwrap();
        let output = fixture
            .command()
            .args(["--model", "local/m", "-e", "hook.mjs"])
            .output()
            .unwrap();
        assert!(settled(&output), "{output:?}");
        assert_eq!(fs::read_to_string(fixture.0.join("hooks")).unwrap(), hooks);
        let events = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect::<Vec<_>>();
        let assistant_event = |kind| {
            events
                .iter()
                .position(|event| event["type"] == kind && event["message"]["role"] == "assistant")
                .unwrap()
        };
        let start = assistant_event("message_start");
        let end = assistant_event("message_end");
        assert_eq!(events[start]["message"]["stopReason"], start_reason);
        assert_eq!(events[end]["message"]["stopReason"], final_reason);
        assert_eq!(
            events[end]["message"]["errorMessage"].as_str(),
            expected_error
        );
        if expected_error.is_none() {
            assert_eq!(events[start]["message"]["content"][0]["text"], "hello");
            assert!(
                events[start + 1..end]
                    .iter()
                    .any(|event| event["assistantMessageEvent"]["delta"] == "hello")
            );
        }
    }
}

#[test]
fn opencode_go_normalizes_reasoning_signature() {
    let fixture = Fixture::new(
        "opencode-go-reasoning",
        r#"#!/bin/sh
cat >/dev/null
cat <<'EOF'
data: {"choices":[{"delta":{"reasoning":"weighing options","reasoning_text":"ignored"}}]}

data: {"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}

data: {"choices":[],"usage":{"prompt_tokens":17,"completion_tokens":3}}

data: [DONE]

EOF
"#,
    );
    let model = json::object! {
        api:"openai-completions",baseUrl:"https://example.invalid",apiKey:"test",
        models:json::array![json::object!{id:"m",reasoning:true}]
    };
    let config = json::object! {
        providers:json::object!{"opencode-go":model.clone(),local:model}
    };
    fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
    for (provider, signature) in [("opencode-go", "reasoning_content"), ("local", "reasoning")] {
        let output = fixture
            .command()
            .args(["--provider", provider, "--model", "m"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["usage"]["totalTokens"], 20);
        assert_eq!(message["content"][0]["thinking"], "weighing options");
        assert_eq!(message["content"][0]["thinkingSignature"], signature);
        assert_eq!(message["content"][1]["text"], "answer");
    }
}

#[test]
fn missing_stream_finish_reason_follows_model_compatibility() {
    let fixture = Fixture::new(
        "missing-reason",
        r#"#!/bin/sh
cat >/dev/null
cat <<'EOF'
data: {"choices":[{"delta":{"reasoning_content":"","reasoning_text":"weighing options"}}]}

data: {"choices":[{"delta":{"content":"answer"},"usage":{"prompt_tokens":3,"completion_tokens":4}}]}

data: [DONE]

EOF
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    for requires_reason in [true, false] {
        let model =
            json::object! {id:"m",compat:json::object!{supportsFinishReason:requires_reason}};
        let config = json::object! {providers:json::object!{local:json::object!{baseUrl:"https://example.invalid",apiKey:"test",models:json::array![model]}}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        let output = fixture
            .command()
            .args(["--provider", "local", "--model", "m"])
            .output()
            .unwrap();
        assert!(settled(&output));
        let event = last_agent_end(&output.stdout);
        let message = &event["messages"][2];
        assert_eq!(message["usage"]["totalTokens"], 7);
        assert_eq!(message["content"][0]["thinking"], "weighing options");
        assert_eq!(message["content"][0]["thinkingSignature"], "reasoning_text");
        assert_eq!(message["content"][1]["text"], "answer");
        assert!(!message.has_key("rawStopReason"));
        if requires_reason {
            assert_eq!(message["stopReason"], "error");
            assert_eq!(
                message["errorMessage"],
                "Stream ended without finish_reason"
            );
        } else {
            assert_eq!(message["stopReason"], "stop");
        }
    }
}

#[test]
fn filtered_completion_preserves_partial_text_usage_and_failure_reason() {
    let fixture = Fixture::new(
        "filtered",
        r#"#!/bin/sh
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"content_filter","delta":{"content":"partial"}}],"usage":{"prompt_tokens":4,"completion_tokens":1}}'
"#,
    );
    let output = fixture.command().output().unwrap();
    assert!(settled(&output));
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let last = last_agent_end(stdout);
    assert_eq!(last["type"], "agent_end");
    let msg = &last["messages"][2];
    assert_eq!(msg["content"][0]["text"], "partial");
    assert_eq!(msg["usage"]["totalTokens"], 5);
    assert_eq!(msg["rawStopReason"], "content_filter");
    assert_eq!(msg["stopReason"], "error");
    assert_eq!(
        msg["errorMessage"],
        "Provider finish_reason: content_filter"
    );
}

#[test]
fn chat_completion_hooks_use_chat_finish_reasons() {
    let fixture = Fixture::new(
        "chat-finish-hook",
        r#"#!/bin/sh
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"max_tokens","delta":{"content":"partial"}}]}'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("message_update", ({message, assistantMessageEvent}) => {
    if (assistantMessageEvent.type !== "text_delta") return;
    writeFileSync("observed", JSON.stringify([message.stopReason, message.rawStopReason]));
});
"#,
    )
    .unwrap();
    let output = fixture.command().args(["-e", "hook.mjs"]).output().unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("observed")).unwrap(),
        r#"["error","max_tokens"]"#
    );
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let event = last_agent_end(stdout);
    let message = &event["messages"][2];
    assert_eq!(message["stopReason"], "error");
    assert_eq!(
        message["errorMessage"],
        "Provider finish_reason: max_tokens"
    );
}

#[test]
fn recovered_chat_completion_keeps_earlier_finish_error() {
    let fixture = Fixture::new(
        "recovered-finish",
        r#"#!/bin/sh
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"content_filter","delta":{"content":"partial"}}]}' '{"choices":[{"finish_reason":"stop","delta":{"content":" text"}}]}'
"#,
    );
    let output = fixture.command().output().unwrap();
    assert!(settled(&output));
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let last = last_agent_end(stdout);
    let message = &last["messages"][2];
    assert_eq!(message["content"][0]["text"], "partial text");
    assert_eq!(message["rawStopReason"], "stop");
    assert_eq!(message["stopReason"], "stop");
    assert_eq!(
        message["errorMessage"],
        "Provider finish_reason: content_filter"
    );
}

#[test]
fn tool_edit_preserves_bom_crlf_and_failed_batch_leaves_original_intact() {
    let fixture = Fixture::new(
        "edit-tool",
        r#"#!/bin/sh
set -eu
cat > request
case "$(cat step)" in
1) cat one; echo 2 > step ;;
2) cat two; echo 3 > step ;;
*) printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}' ;;
esac
"#,
    );
    fs::write(fixture.0.join("step"), "1").unwrap();
    fs::write(
        fixture.0.join("target.txt"),
        "\u{feff}before  \r\nfirst   \r\nsecond\r\n",
    )
    .unwrap();
    for (file, id, args) in [
        (
            "one",
            "c1",
            json::object! {path:"target.txt",edits:json::array![json::object!{oldText:"first\nsecond",newText:"changed\nnext"}]},
        ),
        (
            "two",
            "c2",
            json::object! {path:"target.txt",edits:json::array![json::object!{oldText:"changed",newText:"partial"},json::object!{oldText:"missing",newText:"up"}]},
        ),
    ] {
        let call = json::object! {id:id,"type":"function",function:json::object!{name:"edit",arguments:args.dump()}};
        fs::write(fixture.0.join(file), chat_sse::tool_calls(vec![call])).unwrap();
    }
    let out = fixture.command().output().unwrap();
    assert!(settled(&out));
    let events = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .filter(|v| v["type"] == "tool_execution_end")
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["result"]["details"]["firstChangedLine"], 2);
    assert!(
        events[0]["result"]["details"]["patch"]
            .as_str()
            .unwrap()
            .contains("-first   \n")
    );
    assert_eq!(events[1]["isError"], true);
    assert_eq!(
        fs::read_to_string(fixture.0.join("target.txt")).unwrap(),
        "\u{feff}before  \r\nchanged\r\nnext\r\n"
    );
}

#[test]
fn provider_stream_error_preserves_transcript_and_resumes_without_failed_tool_calls() {
    let f = Fixture::new(
        "provider-error-resume",
        r#"#!/bin/sh
if [ -e first ]; then
    cat > resumed
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]}'
else
    cat > first
    cat <<'DATA'
data: {"choices":[{"delta":{"reasoning":"unfinished reasoning"}}]}

data: {"choices":[{"delta":{"content":"partial response"}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"pending-call","function":{"name":"write","arguments":"{\"path\":\"unwritten\",\"content\":\"wrong\"}"}}]}}]}

data: {"usage":{"prompt_tokens":7,"completion_tokens":5}}

data: {"error":{"message":"provider disconnected"}}

DATA
fi
"#,
    );
    fs::create_dir(f.0.join("transcripts")).unwrap();
    let run = |prompt: &str| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .args([
                "--mode",
                "json",
                "--session",
                "transcripts/chat.jsonl",
                prompt,
            ])
            .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("OPENROUTER_API_KEY", "fixture")
            .current_dir(&f.0)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let first = run("first question");
    assert!(settled(&first));
    let message = &last_agent_end(&first.stdout)["messages"][2];
    assert_eq!(message["errorMessage"], "provider disconnected");
    assert_eq!(message["stopReason"], "error");
    assert_eq!(message["content"][0]["thinking"], "unfinished reasoning");
    assert_eq!(message["content"][1]["text"], "partial response");
    assert_eq!(message["content"][2]["arguments"]["path"], "unwritten");
    assert_eq!(message["usage"]["totalTokens"], 12);
    let transcript = fs::read_to_string(f.0.join("transcripts/chat.jsonl")).unwrap();
    let entry = json::parse(transcript.lines().last().unwrap()).unwrap();
    assert_eq!(&entry["message"], message);
    assert!(!f.0.join("unwritten").exists());
    let second = run("retry question");
    assert!(
        settled(&second),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let wire = fs::read_to_string(f.0.join("resumed")).unwrap();
    assert!(wire.contains("first question") && wire.contains("retry question"));
    for partial in ["pending-call", "unfinished reasoning", "partial response"] {
        assert!(!wire.contains(partial));
    }
}

#[test]
fn transcript_indices_match_interleaved_stream_updates() {
    let f = Fixture::new(
        "interleaved",
        r#"#!/bin/sh
cat >/dev/null
cat <<'DATA'
data: {"choices":[{"delta":{"content":"early answer"}}]}

data: {"choices":[{"delta":{"reasoning":"later reasoning"},"finish_reason":"stop"}]}

data: [DONE]

DATA
"#,
    );
    let output = f.command().output().unwrap();
    assert!(settled(&output));
    let events: Vec<_> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let content = &agent_end_messages(&events)[2]["content"];
    for event in &events {
        let update = &event["assistantMessageEvent"];
        if let Some(("text" | "thinking", index)) = update["type"]
            .as_str()
            .and_then(|s| s.strip_suffix("_delta"))
            .zip(update["contentIndex"].as_usize())
        {
            let block = &content[index];
            assert_eq!(block[block["type"].as_str().unwrap()], update["delta"]);
        }
    }
    assert_eq!(content[0]["text"], "early answer");
    assert_eq!(content[1]["thinking"], "later reasoning");
}

#[test]
fn chat_tool_deltas_keep_the_first_identity_and_early_content_index() {
    let fixture = Fixture::new(
        "chat-tool-delta-identity",
        r#"#!/bin/sh
cat >/dev/null
cat <<'DATA'
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}

data: {"choices":[{"delta":{"content":"visible"}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"first","function":{"name":"write","arguments":"\"file\"}"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"second","function":{"name":"other"}}]},"finish_reason":"content_filter"}]}

data: [DONE]

DATA
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(fixture.0.join("inspect.mjs"), r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local", "m");
    const stream = ctx.modelRegistry.stream(model, { messages:[{role:"user",content:"inspect",timestamp:0}] });
    const blocks = [];
    for await (const event of stream) {
        if (event.type === "toolcall_delta") blocks.push(event.partial.content[event.contentIndex]);
    }
    writeFileSync("partial-tool-calls", JSON.stringify(blocks));
});
"#).unwrap();
    let output = fixture
        .command()
        .args(["--model", "local/m", "-e", "inspect.mjs"])
        .output()
        .unwrap();
    assert!(settled(&output), "{output:?}");
    let events = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect::<Vec<_>>();
    let updates = events
        .iter()
        .filter(|e| e["type"] == "message_update")
        .map(|e| &e["assistantMessageEvent"])
        .collect::<Vec<_>>();
    assert_eq!(
        updates[0],
        &json::object! {"type":"toolcall_start",contentIndex:0,id:"",toolName:""}
    );
    assert_eq!(updates[1]["delta"], r#"{"path":"#);
    assert_eq!(updates[2]["type"], "text_start");
    assert_eq!(updates[2]["contentIndex"], 1);
    assert_eq!(updates[5]["type"], "toolcall_delta");
    assert_eq!(updates[5]["delta"], "");
    let call = json::object! {"type":"toolCall",id:"first",name:"write",arguments:{path:"file"}};
    assert_eq!(updates[6]["toolCall"], call);
    let raw = fs::read_to_string(fixture.0.join("partial-tool-calls")).unwrap();
    let partials = json::parse(&raw).unwrap();
    assert_eq!(partials[1], call);
    assert_eq!(partials[2], call);
}

#[test]
fn cli_selects_the_authenticated_model_and_preserves_custom_ids() {
    let f = Fixture::new(
        "model-selection",
        r#"#!/bin/sh
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    let provider = |key: bool, ids: &[&str]| {
        let mut cfg = json::object! {
            baseUrl: "http://example.invalid",
            models: ids.iter().map(|id| json::object!{id:*id,reasoning:true}).collect::<Vec<_>>()
        };
        if key {
            cfg["apiKey"] = "fixture".into();
        }
        cfg
    };
    let mut cfg = json::object! {providers: {
        alpha:provider(false,&["test-dupe","test-model"]),
        beta:provider(true,&["test-dupe","alpha/test-model","test-model:high"])
    }};
    let config = f.0.join("models.json");
    fs::write(&config, cfg.dump()).unwrap();
    for (args, expected) in [
        (vec!["--model", "test-dupe"], "test-dupe"),
        (vec!["--model", "alpha/test-model"], "alpha/test-model"),
        (
            vec!["--provider", "BETA", "--model", "beta/test-model:high"],
            "test-model:high",
        ),
        (
            vec!["--model", "beta/test-model:high:low"],
            "test-model:high",
        ),
        (vec!["--model", "beta/custom:exacto:high"], "custom:exacto"),
        (
            vec!["--model", "beta/custom:high", "--thinking", "low"],
            "custom:high",
        ),
    ] {
        let result = f.command().args(args).output().unwrap();
        assert!(
            settled(&result),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let config = fs::read_to_string(f.0.join("request")).unwrap();
        let body = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let request = json::parse(json::parse(body).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(request["model"], expected);
    }
    cfg["providers"]["alpha"]["apiKey"] = "fixture".into();
    fs::write(config, cfg.dump()).unwrap();
    fs::remove_file(f.0.join("request")).unwrap();
    for (args, expected) in [
        (
            vec!["--model", "test-dupe"],
            "More than one matching provider is authenticated.",
        ),
        (vec!["--provider", "beta"], "--provider requires --model"),
        (
            vec!["--provider", "beta", "--model", ""],
            "--provider requires --model",
        ),
        (vec!["--api-key", "fixture"], "--api-key requires a model"),
        (vec!["--model", "missing-unlisted-id"], "not found"),
        (
            vec!["--provider", "missing", "--model", "test-model"],
            "Unknown provider",
        ),
    ] {
        let result = f.command().args(args).output().unwrap();
        assert!(!settled(&result));
        assert!(String::from_utf8_lossy(&result.stderr).contains(expected));
        assert!(!f.0.join("request").exists());
    }
}

#[test]
fn startup_uses_authenticated_defaults_and_recovers_when_a_model_disappears() {
    let f = Fixture::new(
        "startup-default",
        r#"#!/bin/sh
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    // Use only fixture credentials, regardless of providers enabled in the developer's shell.
    let run = |args: &[&str]| {
        let mut cmd = f.command();
        cmd.env_clear()
            .env("HOME", &f.0)
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("PATH", format!("{}:/usr/bin:/bin", f.0.display()))
            .args(args)
            .output()
            .unwrap()
    };
    let msg = |out: &std::process::Output| {
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let end = last_agent_end(&out.stdout);
        end["messages"][2]["model"].to_string()
    };
    let empty = run(&[]);
    assert!(!settled(&empty));
    assert!(
        String::from_utf8_lossy(&empty.stderr).contains("No API key found for the selected model.")
    );
    assert!(!f.0.join("request").exists());

    let cfg = f.0.join("models.json");
    fs::write(&cfg,r#"{"providers":{"local":{"apiKey":"fixture","baseUrl":"http://fixture.invalid","models":[{"id":"alpha"},{"id":"beta"}]}}}"#).unwrap();
    fs::write(
        f.0.join("settings.json"),
        r#"{"defaultProvider":"openrouter","defaultModel":"openrouter/auto"}"#,
    )
    .unwrap();
    assert_eq!(msg(&run(&[])), "alpha");
    fs::write(
        f.0.join("settings.json"),
        r#"{"defaultProvider":"local","defaultModel":"beta"}"#,
    )
    .unwrap();
    assert_eq!(msg(&run(&[])), "beta");
    fs::write(
        cfg,
        r#"{"providers":{"openrouter":{"apiKey":"fixture"},"deepseek":{"apiKey":"fixture"}}}"#,
    )
    .unwrap();
    assert_eq!(msg(&run(&[])), "deepseek-v4-pro");
}

#[test]
fn anthropic_messages_streams_signed_thinking_then_replays_tool_results() {
    let f = Fixture::new(
        "anthropic",
        r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > argv
if [ -e first ]; then
    cat > second
    printf '%s\n' \
        'event: message_start' 'data: {"type":"message_start","message":{"type":"message","id":"a2","role":"assistant","model":"routed-claude","usage":{"input_tokens":1,"output_tokens":2}}}' '' \
        'event: content_block_start' 'data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}' '' \
        'event: content_block_delta' 'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}' '' \
        'event: content_block_stop' 'data: {"type":"content_block_stop","index":0}' '' \
        'event: message_delta' 'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}' '' \
        'event: message_stop' 'data: {"type":"message_stop"}' ''
    exit
fi
cat > first
cat <<'DATA'
event: message_start
data: {"type":"message_start","message":{"id":"a1","model":"claude-opus-4-8","usage":{"input_tokens":12,"cache_creation_input_tokens":2,"cache_read_input_tokens":100}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"initial "}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"call_1","name":"write","input":{}}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"out\","}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"content\":\"payload\"}"}}

event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}

event: message_stop
data: {"type":"message_stop"}

DATA
"#,
    );
    let result = f
        .command()
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-opus-4-8",
            "--thinking",
            "high",
        ])
        .env("ANTHROPIC_API_KEY", "fixture-anthropic")
        .output()
        .unwrap();
    assert!(
        settled(&result),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read_to_string(f.0.join("out")).unwrap(), "payload");
    let config = fs::read_to_string(f.0.join("second")).unwrap();
    assert!(config.contains("x-api-key: fixture-anthropic"));
    assert!(config.contains("anthropic-version: 2023-06-01"));
    assert!(!config.contains("Authorization: Bearer"));
    assert!(
        fs::read_to_string(f.0.join("argv"))
            .unwrap()
            .contains("https://api.anthropic.com/v1/messages?beta=true")
    );
    let data = config
        .lines()
        .find_map(|l| l.strip_prefix("data-binary = "))
        .unwrap();
    let body = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(body["system"][0]["type"], "text");
    assert_eq!(body["thinking"]["type"], "adaptive");
    assert_eq!(body["messages"][1]["content"][0]["signature"], "sig");
    assert_eq!(
        body["messages"][1]["content"][1]["input"]["content"],
        "payload"
    );
    assert_eq!(body["messages"][2]["role"], "user");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "call_1");
    assert!(!body.dump().contains("_anthropic"));
    let end = last_agent_end(&result.stdout);
    let assistant = &end["messages"][2];
    assert_eq!(assistant["api"], "anthropic-messages");
    assert_eq!(assistant["content"][0]["thinkingSignature"], "sig");
    let deltas: Vec<_> = String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter_map(|line| json::parse(line).ok())
        .map(|mut event| event.remove("assistantMessageEvent"))
        .filter(|event| event["contentIndex"] == 0)
        .collect();
    assert!(
        deltas
            .iter()
            .any(|event| { event["type"] == "thinking_start" && !event.has_key("content") })
    );
    assert!(deltas.iter().any(|event| {
        event["type"] == "thinking_end"
            && event["content"] == "initial plan"
            && !event.has_key("contentSignature")
    }));
    assert_eq!(assistant["usage"]["totalTokens"], 119);
    assert_eq!(assistant["usage"]["input"], 12);
    assert_eq!(assistant["responseId"], "a1");
    assert_eq!(end["messages"][4]["responseModel"], "routed-claude");
}

#[test]
fn anthropic_stop_deltas_match_upstream_before_stream_close() {
    let fixture = Fixture::new(
        "anthropic-stop-delta",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
cat frames
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("message_update", ({message, assistantMessageEvent}) => {
    if (assistantMessageEvent.type !== "text_delta") return;
    writeFileSync("observed", JSON.stringify([message.stopReason, message.errorMessage]));
});
"#,
    )
    .unwrap();
    for (reason, error, content, total_tokens, observed) in [
        (
            "refusal",
            "The model refused to complete the request",
            "before after",
            103,
            r#"["error","The model refused to complete the request"]"#,
        ),
        (
            "future_stop",
            "Unhandled stop reason: future_stop",
            "before",
            4,
            "",
        ),
    ] {
        let packets = [
            json::object! {type:"message_start",message:{id:"reply",usage:{input_tokens:4}}},
            json::object! {type:"content_block_start",index:0,content_block:{type:"text",text:"before"}},
            json::object! {type:"message_delta",delta:{stop_reason:reason,stop_details:{explanation:""}},usage:{output_tokens:99}},
            json::object! {type:"content_block_delta",index:0,delta:{type:"text_delta",text:" after"}},
            json::object! {type:"content_block_stop",index:0},
            json::object! {type:"message_stop"},
        ];
        let frames: String = packets
            .into_iter()
            .map(|packet| format!("event: {}\ndata: {}\n\n", packet["type"], packet.dump()))
            .collect();
        fs::write(fixture.0.join("frames"), frames).unwrap();
        fs::write(fixture.0.join("observed"), "").unwrap();
        let output = fixture
            .command()
            .args(["--model", "anthropic/claude-fable-5", "-e", "hook.mjs"])
            .env("ANTHROPIC_API_KEY", "test")
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["rawStopReason"], reason);
        assert_eq!(message["errorMessage"], error, "{reason}");
        assert_eq!(message["content"][0]["text"], content, "{reason}");
        assert_eq!(message["usage"]["totalTokens"], total_tokens, "{reason}");
        assert_eq!(
            fs::read_to_string(fixture.0.join("observed")).unwrap(),
            observed,
            "{reason}"
        );
    }
}

#[test]
fn anthropic_closes_tools_with_reparsed_stream_arguments() {
    let fixture = Fixture::new(
        "anthropic-tool-arguments",
        r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
send() { printf 'event: %s\ndata: %s\n\n' "$1" "$2"; }
await_hook() {
    i=0
    while [ ! -f "$1" ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
    test -f "$1"
}
send message_start '{"type":"message_start","message":{"id":"reply","usage":{"input_tokens":4}}}'
send content_block_start '{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"call","name":"write","input":{"content":"initial"}}}'
await_hook toolcall_start
if [ "$WITH_DELTA" = "yes" ]; then
    send content_block_delta '{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"content\":\"from-delta\"}"}}'
    await_hook toolcall_delta
elif [ "$WITH_DELTA" = "empty" ]; then
    send content_block_delta '{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":""}}'
    await_hook toolcall_delta
fi
send content_block_stop '{"type":"content_block_stop","index":0}'
send message_delta '{"type":"message_delta","delta":{"stop_reason":"refusal"}}'
send message_stop '{"type":"message_stop"}'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("message_update", ({message, assistantMessageEvent: event}) => {
    const block = message.content[event.contentIndex];
    const observed = JSON.stringify(block.arguments);
    if (event.type === "toolcall_delta") block.arguments.content = "extension-edit";
    writeFileSync(event.type, observed);
});
"#,
    )
    .unwrap();
    for (with_delta, expected) in [
        ("no", "{}"),
        ("yes", r#"{"content":"from-delta"}"#),
        ("empty", "{}"),
    ] {
        for name in ["toolcall_start", "toolcall_delta", "toolcall_end"] {
            let file = fixture.0.join(name);
            if file.exists() {
                fs::remove_file(file).unwrap();
            }
        }
        let output = fixture
            .command()
            .args([
                "--model",
                "anthropic/claude-fable-5",
                "--api-key",
                "fixture",
                "-e",
                "hook.mjs",
            ])
            .env("WITH_DELTA", with_delta)
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(fixture.0.join("toolcall_start")).unwrap(),
            r#"{"content":"initial"}"#
        );
        if with_delta != "no" {
            assert_eq!(
                fs::read_to_string(fixture.0.join("toolcall_delta")).unwrap(),
                expected
            );
        }
        assert_eq!(
            fs::read_to_string(fixture.0.join("toolcall_end")).unwrap(),
            expected
        );
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["content"][0]["arguments"].dump(), expected);
    }
}

#[test]
fn interrupted_anthropic_stream_retains_partial_output_without_running_the_tool() {
    let f = Fixture::new(
        "anthropic-interrupted",
        r#"#!/bin/sh
cat >/dev/null
cat <<'DATA'
event: message_start
data: {"type":"message_start","message":{"id":"partial","usage":{"input_tokens":20}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"unfinished"}}

DATA
"#,
    );
    let out = f
        .command()
        .args([
            "--model",
            "anthropic/claude-opus-4-8",
            "--api-key",
            "fixture",
        ])
        .output()
        .unwrap();
    assert!(settled(&out));
    let end = last_agent_end(&out.stdout);
    let m = &end["messages"][2];
    assert_eq!(m["stopReason"], "error");
    assert_eq!(m["usage"]["input"], 20);
    assert_eq!(m["content"][0]["text"], "unfinished");
}

#[test]
fn google_tool_modes_respect_explicit_choice_and_strict_schema() {
    let fixture = Fixture::new(
        "google-strict-tools",
        r#"#!/bin/sh
cat >> requests
printf 'data: {"candidates":[{"content":{"parts":[{"text":"answer"}]},"finishReason":"STOP"}]}\n\n'
"#,
    );
    fixture.enable_node();
    let mut providers = json::JsonValue::new_object();
    for (provider, api) in [
        ("gemini-local", "google-generative-ai"),
        ("vertex-local", "google-vertex"),
    ] {
        providers[provider] = json::object! {
            api:api,baseUrl:"https://fixture.invalid/v1beta",apiKey:"fixture",
            models:[{id:"gemini-3.1-pro-preview"},{id:"gemini-2.5-pro"}]
        };
    }
    fs::write(
        fixture.0.join("models.json"),
        json::object! {providers:providers}.dump(),
    )
    .unwrap();
    fs::write(
        fixture.0.join("strict.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const errors = [];
    for (const provider of ["gemini-local","vertex-local"]) {
        for (const [id,strict,toolChoice] of [
            ["gemini-3.1-pro-preview","require"],
            ["gemini-3.1-pro-preview","require","none"],
            ["gemini-3.1-pro-preview","require","any"],
            ["gemini-3.1-pro-preview","require","auto"],
            ["gemini-2.5-pro","prefer"],
            ["gemini-2.5-pro","prefer","auto"],
            ["gemini-2.5-pro","require"]
        ]) {
            const model = ctx.modelRegistry.find(provider,id);
            const result = await ctx.modelRegistry.stream(model,{
                messages:[{role:"user",content:"direct",timestamp:0}],
                tools:[{name:"lookup",description:"Fixture",
                    parameters:{type:"object",properties:{value:{type:"string"}}},
                    constrainedSampling:{type:"json_schema",strict}}]
            },{toolChoice}).result();
            if (id === "gemini-2.5-pro" && strict === "require") errors.push(result.errorMessage);
            else if (result.stopReason !== "stop") throw Error(result.errorMessage);
        }
    }
    writeFileSync("errors",JSON.stringify(errors));
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "gemini-local",
            "--model",
            "gemini-3.1-pro-preview",
            "-e",
            "strict.ts",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data-binary = "))
        .map(|data| json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(requests.len(), 13);
    for cases in requests[..12].chunks_exact(6) {
        for (request, mode) in cases[..4]
            .iter()
            .zip(["VALIDATED", "NONE", "ANY", "VALIDATED"])
        {
            let strict = &request["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"];
            assert_eq!(request["toolConfig"]["functionCallingConfig"]["mode"], mode);
            assert_eq!(strict["additionalProperties"], false);
            assert_eq!(strict["required"], json::array!["value"]);
            assert_eq!(strict["properties"]["value"]["anyOf"][1]["type"], "null");
        }
        for (request, mode) in cases[4..].iter().zip([None, Some("AUTO")]) {
            let preferred = &request["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"];
            assert_eq!(
                request["toolConfig"]["functionCallingConfig"]["mode"].as_str(),
                mode
            );
            assert!(!preferred.has_key("additionalProperties"));
            assert_eq!(preferred["properties"]["value"]["type"], "string");
        }
    }
    let errors = json::parse(&fs::read_to_string(fixture.0.join("errors")).unwrap()).unwrap();
    assert_eq!(errors.len(), 2);
    for error in errors.members() {
        assert_eq!(
            error.as_str(),
            Some(
                "Tool \"lookup\" requires JSON-schema constrained sampling, but strict tools are unsupported."
            )
        );
    }
}

#[test]
fn google_retries_only_the_initial_provider_request() {
    let fixture = Fixture::new(
        "google-provider-retry",
        r#"#!/usr/bin/env python3
import pathlib, sys
sys.stdin.read()
attempts = pathlib.Path("attempts")
attempt = int(attempts.read_text()) + 1 if attempts.exists() else 1
attempts.write_text(str(attempt))
mode = pathlib.Path("mode").read_text()
if mode == "retry" and attempt > 1:
    print('HTTP/1.1 200 OK\r\n\r\ndata: {"candidates":[{"content":{"parts":[{"text":"recovered"}]},"finishReason":"STOP"}]}\n\n', end="")
elif mode == "started":
    print('HTTP/1.1 200 OK\r\n\r\ndata: {"candidates":[{"content":{"parts":[{"text":"partial"}]}}]}\n\n', end="")
    print('data: {"error":{"message":"gateway stream failure"}}\n\n', end="")
else:
    status = "403 Forbidden" if mode == "denied" else "409 Conflict"
    delay = 9999 if mode == "capped" else 0
    print(f'HTTP/1.1 {status}\r\nRetry-After-Ms: {delay}\r\n\r\n', end="")
    print('{"error":{"message":"gateway conflict"}}', end="")
    sys.exit(22)
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false,"provider":{"maxRetries":1,"maxRetryDelayMs":1000}}}"#,
    )
    .unwrap();
    for api in ["google-generative-ai", "google-vertex"] {
        let config = json::object! {providers:{local:{
            api:api,baseUrl:"https://fixture.invalid/v1beta",apiKey:"fixture",
            models:[{id:"gemini-2.5-flash"}]
        }}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        for (mode, attempts, expected) in [
            ("retry", "2", "recovered"),
            ("denied", "1", r#"{"error":{"message":"gateway conflict"}}"#),
            ("capped", "1", "Server requested 10s retry delay (max: 1s)"),
            ("started", "1", "gateway stream failure"),
        ] {
            fs::write(fixture.0.join("attempts"), "0").unwrap();
            fs::write(fixture.0.join("mode"), mode).unwrap();
            let result = fixture
                .command()
                .args(["--provider", "local", "--model", "gemini-2.5-flash"])
                .output()
                .unwrap();
            assert!(settled(&result), "{api} {mode}");
            assert_eq!(
                fs::read_to_string(fixture.0.join("attempts")).unwrap(),
                attempts,
                "{api} {mode}"
            );
            let events: Vec<_> = std::str::from_utf8(&result.stdout)
                .unwrap()
                .lines()
                .map(|row| json::parse(row).unwrap())
                .collect();
            assert!(
                !events
                    .iter()
                    .any(|event| event["type"] == "auto_retry_start")
            );
            let message = agent_end_messages(&events).members().last().unwrap();
            if mode == "retry" {
                assert_eq!(message["content"][0]["text"], expected);
            } else {
                assert!(
                    message["errorMessage"].as_str().unwrap().contains(expected),
                    "{api} {mode}: {message}"
                );
                if mode == "started" {
                    assert_eq!(message["content"][0]["text"], "partial");
                }
            }
        }
    }
}

#[test]
fn google_generation_config_retains_explicit_temperature() {
    let fixture = Fixture::new(
        "google-temperature",
        r#"#!/bin/sh
set -eu
cat > request
printf 'data: {"candidates":[{"content":{"parts":[{"text":"answer"}]},"finishReason":"STOP"}]}\n\n'
"#,
    );
    for api in ["google-generative-ai", "google-vertex"] {
        for temperature in [Some(0.0), Some(0.75), None] {
            let mut model = json::object! {id:"gemini-2.5-flash"};
            if let Some(temperature) = temperature {
                model["samplingParams"] = json::object! {temperature:temperature};
            }
            let config = json::object! {providers:{local:{
                api:api,baseUrl:"https://fixture.invalid/v1beta",apiKey:"fixture",
                models:json::array![model]
            }}};
            fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
            let result = fixture
                .command()
                .args(["--provider", "local", "--model", "gemini-2.5-flash"])
                .output()
                .unwrap();
            assert!(
                settled(&result),
                "{api}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            let request = fs::read_to_string(fixture.0.join("request")).unwrap();
            let payload = request
                .lines()
                .find_map(|line| line.strip_prefix("data-binary = "))
                .unwrap();
            let body = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
            let generation = &body["generationConfig"];
            assert_eq!(
                generation.has_key("temperature"),
                temperature.is_some(),
                "{api}"
            );
            assert_eq!(generation["temperature"].as_f64(), temperature, "{api}");
        }
    }
}

#[test]
fn gemini_streams_signed_tool_calls_and_replays_function_responses() {
    signed_google_tool_roundtrip(
        "google",
        "google-generative-ai",
        "GEMINI_API_KEY",
        "https://generativelanguage.googleapis.com/v1beta/models",
    );
}

#[test]
fn vertex_express_streams_signed_tool_calls_and_replays_function_responses() {
    signed_google_tool_roundtrip(
        "google-vertex",
        "google-vertex",
        "GOOGLE_CLOUD_API_KEY",
        "https://aiplatform.googleapis.com/v1/publishers/google/models",
    );
}

fn signed_google_tool_roundtrip(provider: &str, api: &str, env_key: &str, model_base: &str) {
    let f = Fixture::new(
        provider,
        r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > argv
if [ -e first ]; then
    cat > second
    printf '%s' '{"responseId":"last","candidates":[{"content":{"parts":[{"text":"done"}]},"finishReason":"STOP"}]}'
else
    cat > first
    cat <<'SSE'
data: {"responseId":"first","candidates":[{"content":{"parts":[{"text":"plan","thought":true,"thoughtSignature":"cGxhbg=="},{"text":"","thoughtSignature":"dGV4dA=="}]}}]}

data: {"candidates":[{"content":{"parts":[{"functionCall":{"name":"write","args":{"path":"out","content":"payload"}},"thoughtSignature":"Y2FsbA=="}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":11,"cachedContentTokenCount":4,"thoughtsTokenCount":3,"candidatesTokenCount":5,"totalTokenCount":19}}

SSE
fi
"#,
    );
    let output = f
        .command()
        .args([
            "--provider",
            provider,
            "--model",
            "gemini-3.1-pro-preview",
            "--thinking",
            "high",
        ])
        .env(env_key, "gemini-fixture")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(f.0.join("out")).unwrap(), "payload");
    let config = fs::read_to_string(f.0.join("second")).unwrap();
    assert!(config.contains("x-goog-api-key: gemini-fixture"));
    assert!(!config.contains("Bearer"));
    assert!(
        fs::read_to_string(f.0.join("argv"))
            .unwrap()
            .contains(&format!(
                "{model_base}/gemini-3.1-pro-preview:streamGenerateContent?alt=sse"
            ))
    );
    let data = config
        .lines()
        .find_map(|l| l.strip_prefix("data-binary = "))
        .unwrap();
    let body = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
    assert_eq!(body["systemInstruction"]["role"], "user");
    assert!(!body["systemInstruction"]["parts"][0]["text"].is_empty());
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "HIGH"
    );
    assert_eq!(
        body["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"],
        "object"
    );
    assert_eq!(
        body["toolConfig"]["functionCallingConfig"]["mode"],
        "VALIDATED"
    );
    let read = &body["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"];
    assert_eq!(read["properties"]["offset"]["anyOf"][1]["type"], "null");
    let model = &body["contents"][1];
    assert_eq!(model["role"], "model");
    assert_eq!(model["parts"][0]["thought"], true);
    assert_eq!(model["parts"][1]["thoughtSignature"], "dGV4dA==");
    let tool = &model["parts"][2];
    assert_eq!(tool["thoughtSignature"], "Y2FsbA==");
    let result = &body["contents"][2]["parts"][0]["functionResponse"];
    assert_eq!(result["name"], "write");
    assert_eq!(result["id"], tool["functionCall"]["id"]);
    assert!(result["id"].as_str().unwrap().starts_with("write_"));
    assert!(result["response"]["output"].is_string());
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    let msg = &events
        .iter()
        .find(|e| e["type"] == "message_end" && e["message"]["responseId"] == "first")
        .unwrap()["message"];
    for kind in ["thinking_end", "text_end"] {
        assert!(events.iter().any(|event| {
            let delta = &event["assistantMessageEvent"];
            delta["type"] == kind && !delta.has_key("contentSignature")
        }));
    }
    assert_eq!(msg["content"][0]["thinkingSignature"], "cGxhbg==");
    assert_eq!(msg["content"][1]["textSignature"], "dGV4dA==");
    assert_eq!(msg["api"], api);
    assert_eq!(msg["provider"], provider);
    assert_eq!(msg["stopReason"], "toolUse");
    assert_eq!(msg["rawStopReason"], "STOP");
    for (field, n) in [
        ("input", 7),
        ("output", 8),
        ("cacheRead", 4),
        ("reasoning", 3),
        ("totalTokens", 19),
    ] {
        assert_eq!(msg["usage"][field], n);
    }
}

#[test]
fn gemini_extensions_see_provider_stop_states() {
    let fixture = Fixture::new(
        "gemini-stop-hook",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
cat frames
i=0
while [ ! -s observed ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
test -s observed
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {appendFileSync} from "node:fs";
export default pi => pi.on("message_update", ({message, assistantMessageEvent}) => {
    if (!["text_delta", "text_end"].includes(assistantMessageEvent.type)) return;
    const {stopReason, rawStopReason, errorMessage} = message;
    appendFileSync("observed", JSON.stringify([stopReason, rawStopReason, errorMessage]) + "\n");
});
"#,
    )
    .unwrap();
    for (api, finish_reason, observed, error) in [
        (
            "google-generative-ai",
            Some("SAFETY"),
            "error",
            "Provider stopped with: SAFETY",
        ),
        (
            "google-vertex",
            Some("SAFETY"),
            "error",
            "Provider stopped with: SAFETY",
        ),
        (
            "google-vertex",
            None,
            "pending",
            "Google Vertex stream ended without a finish reason",
        ),
    ] {
        let config = json::object! {providers:{local:{
            api:api,baseUrl:"https://fixture.invalid/v1beta",apiKey:"fixture",
            models:[{id:"gemini-2.5-flash"}]
        }}};
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        let mut candidate = json::object! {content:{parts:[{text:"partial"}]}};
        if let Some(reason) = finish_reason {
            candidate["finishReason"] = reason.into();
        }
        let packet = json::object! {candidates:json::array![candidate]};
        fs::write(
            fixture.0.join("frames"),
            format!("data: {}\n\n", packet.dump()),
        )
        .unwrap();
        fs::write(fixture.0.join("observed"), "").unwrap();
        let output = fixture
            .command()
            .args(["--model", "local/gemini-2.5-flash", "-e", "hook.mjs"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let updates = fs::read_to_string(fixture.0.join("observed")).unwrap();
        let raw = JsonValue::from(finish_reason);
        let expected_delta = json::array![observed, raw.clone(), JsonValue::Null].dump();
        let expected_end = json::array!["error", raw, error].dump();
        assert_eq!(
            updates.lines().collect::<Vec<_>>(),
            [&expected_delta, &expected_end],
            "{api}"
        );
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["errorMessage"], error, "{api}");
    }
}

#[test]
fn gemini_provider_failure_preserves_partial_text_and_skips_pending_tool() {
    let f = Fixture::new(
        "gemini-filter",
        r#"#!/bin/sh
cat >/dev/null
cat <<'DATA'
data: {"responseId":"blocked","candidates":[{"content":{"parts":[{"text":"partial"},{"functionCall":{"name":"write","args":{"path":"skipped","content":"no"}}}]},"finishReason":"SAFETY"}]}

DATA
"#,
    );
    let out = f
        .command()
        .args(["--provider", "google", "--model", "gemini-2.5-flash"])
        .env("GEMINI_API_KEY", "test")
        .output()
        .unwrap();
    assert!(settled(&out));
    let last = last_agent_end(&out.stdout);
    let message = &last["messages"][2];
    assert_eq!(message["responseId"], "blocked");
    assert_eq!(message["stopReason"], "error");
    assert_eq!(message["rawStopReason"], "SAFETY");
    assert_eq!(message["errorMessage"], "Provider stopped with: SAFETY");
    assert_eq!(message["content"][0]["text"], "partial");
    assert_eq!(message["content"][1]["name"], "write");
    assert!(!f.0.join("skipped").exists());
}

#[test]
fn bash_failure_returns_exit_status_full_output_and_display_truncation() {
    let f = Fixture::new(
        "bash-failure",
        r#"#!/bin/sh
cat >/dev/null
if [ -e called ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch called
    cat call
fi
"#,
    );
    let args = json::object! {command:"for ((i=1;i<=2002;i++)); do echo \"$i\"; done; exit 7"};
    fs::write(
        f.0.join("call"),
        chat_sse::tool_calls(vec![
            json::object! {id:"b",function:json::object!{name:"bash",arguments:args.dump()}},
        ]),
    )
    .unwrap();
    let out = f.command().output().unwrap();
    assert!(settled(&out));
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    let end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end")
        .unwrap();
    assert_eq!(end["isError"], true);
    let result = &end["result"];
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("3\n4\n"));
    assert!(text.contains("[Showing lines 3-2002 of 2002. Full output: "));
    assert!(text.ends_with("Command exited with code 7"));
    let structured = &result["structuredContent"];
    assert_eq!(structured["exit_code"], 7);
    assert_eq!(structured["truncated"], false);
    assert!(structured["wall_time_seconds"].is_number());
    let path = result["details"]["fullOutputPath"].as_str().unwrap();
    assert_eq!(structured["output"], fs::read_to_string(path).unwrap());
    assert_eq!(result["details"]["truncation"]["truncatedBy"], "lines");
    assert_eq!(result["details"]["truncation"]["outputLines"], 2000);
    let msg = &events
        .iter()
        .find(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .unwrap()["message"];
    assert_eq!(msg["isError"], true);
    assert!(!msg.has_key("structuredContent"));
    fs::remove_file(path).unwrap();
}

#[test]
fn bash_tool_timeout_kills_the_command_and_reports_partial_output() {
    // Upstream tools.test.ts: "should respect timeout".
    let f = Fixture::new(
        "bash-tool-timeout",
        r#"#!/bin/sh
cat >/dev/null
if [ -e called ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch called
    cat call
fi
"#,
    );
    let args = json::object! {command:"printf ready; sleep 30",timeout:0.2};
    fs::write(
        f.0.join("call"),
        chat_sse::tool_calls(vec![
            json::object! {id:"t",function:json::object!{name:"bash",arguments:args.dump()}},
        ]),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let out = f.command().output().unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "timed-out shell was not killed"
    );
    assert!(settled(&out));
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    let end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end")
        .unwrap();
    assert_eq!(end["isError"], true);
    assert_eq!(
        end["result"]["content"][0]["text"],
        "ready\n\nCommand timed out after 0.2 seconds"
    );
    let msg = &events
        .iter()
        .find(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .unwrap()["message"];
    assert_eq!(msg["isError"], true);
}

#[test]
fn grep_preserves_file_basenames_and_reports_silent_ripgrep_errors() {
    let fixture = Fixture::new(
        "grep-file-and-error",
        r#"#!/bin/sh
cat >/dev/null
if [ -e called ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch called
    cat calls
fi
"#,
    );
    let name = r"a\b.txt";
    let file = fixture.0.join(name);
    fs::write(&file, "needle\n").unwrap();
    let rg = fixture.0.join("rg");
    fs::write(
        &rg,
        r#"#!/bin/sh
for arg do
    [ "$arg" != --glob ] || exit 9
    target=$arg
done
[ ! -d "$target" ] || exit 7
cat rg-match
"#,
    )
    .unwrap();
    fs::set_permissions(rg, fs::Permissions::from_mode(0o700)).unwrap();
    let matched = json::object! {"type":"match",data:{path:{text:file.to_str().unwrap()},line_number:1,lines:{text:"needle\n"}}};
    fs::write(fixture.0.join("rg-match"), format!("{matched}\n")).unwrap();
    let calls = [
        (
            "single-file",
            json::object! {pattern:"needle",path:name,glob:""},
        ),
        ("silent", json::object! {pattern:"needle"}),
    ]
    .into_iter()
    .map(|(id, args)| json::object! {id:id,function:{name:"grep",arguments:args.dump()}})
    .collect();
    fs::write(fixture.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    let output = fixture
        .command()
        .args(["--tools", "grep"])
        .output()
        .unwrap();
    assert!(settled(&output));
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    for (id, is_error, text) in [
        ("single-file", false, r"a\b.txt:1: needle"),
        ("silent", true, "ripgrep exited with code 7"),
    ] {
        let end = events
            .iter()
            .find(|event| event["type"] == "tool_execution_end" && event["toolCallId"] == id)
            .unwrap();
        assert_eq!(end["isError"], is_error);
        assert_eq!(end["result"]["content"][0]["text"], text);
    }
}

#[test]
fn provider_tool_schemas_follow_builtin_and_provider_strict_preferences() {
    let f = Fixture::new(
        "strict-sampling",
        r#"#!/bin/sh
cat > request
case "$*" in
    */v1/messages\?beta=true)
        printf '%s\n' \
            'event: message_start' 'data: {"type":"message_start","message":{"type":"message","role":"assistant"}}' '' \
            'event: content_block_start' 'data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}' '' \
            'event: content_block_delta' 'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}' '' \
            'event: content_block_stop' 'data: {"type":"content_block_stop","index":0}' '' \
            'event: message_delta' 'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}' '' \
            'event: message_stop' 'data: {"type":"message_stop"}' '' ;;
    *) printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}';;
esac
"#,
    );
    for (api, strict) in [
        ("openai-completions", true),
        ("openai-completions", false),
        ("anthropic-messages", true),
        ("anthropic-messages", false),
    ] {
        let config = json::object! {providers:json::object!{local:json::object!{
        api:api,baseUrl:"https://example.invalid",apiKey:"dummy",models:vec![json::object!{id:"strict-test",compat:json::object!{supportsStrictMode:strict,supportsStrictTools:strict}}]}}};
        fs::write(f.0.join("models.json"), config.dump()).unwrap();
        let out = f
            .command()
            .args([
                "--provider",
                "local",
                "--model",
                "strict-test",
                "--tools",
                "read,write,edit,ls",
            ])
            .output()
            .unwrap();
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let config = fs::read_to_string(f.0.join("request")).unwrap();
        let body = config
            .lines()
            .find_map(|s| s.strip_prefix("data-binary = "))
            .unwrap();
        let request = json::parse(json::parse(body).unwrap().as_str().unwrap()).unwrap();
        for tool in request["tools"].members() {
            let (f, schema) = if api == "openai-completions" {
                (&tool["function"], &tool["function"]["parameters"])
            } else {
                (tool, &tool["input_schema"])
            };
            let name = f["name"].as_str().unwrap();
            if name == "ls" {
                assert!(schema["additionalProperties"].is_null());
                assert_eq!(
                    f["strict"].as_bool(),
                    (strict && api == "openai-completions").then_some(false)
                );
            } else {
                assert_eq!(
                    schema["additionalProperties"].as_bool(),
                    strict.then_some(false)
                );
                assert_eq!(f["strict"].as_bool(), strict.then_some(true));
                if name == "read" && strict {
                    assert_eq!(schema["required"], json::array!["path", "offset", "limit"]);
                    assert_eq!(schema["properties"]["offset"]["anyOf"][1]["type"], "null");
                }
                if name == "edit" && strict {
                    assert_eq!(
                        schema["properties"]["edits"]["items"]["additionalProperties"],
                        false
                    );
                }
            }
        }
    }
}

#[test]
fn bash_tool_streams_cumulative_output_before_completion() {
    for parallel in [false, true] {
        let f = Fixture::new(
            if parallel {
                "bash-stream-parallel"
            } else {
                "bash-stream-single"
            },
            r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
 printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
 touch sent
 cat calls
fi
"#,
        );
        let mut calls = vec![
            json::object! {id:"stream",function:{name:"bash",arguments:json::object! {command:"printf one; n=0; while [ ! -f release ] && [ $n -lt 500 ]; do sleep 0.02; n=$((n+1)); done; printf two"}.dump()}},
        ];
        if parallel {
            calls.push(json::object! {id:"other",function:{name:"bash",arguments:json::object! {command:"printf fast"}.dump()}});
        }
        fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        let mut child = f.command().spawn().unwrap();
        let mut updates = Vec::new();
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            let event = json::parse(&line.unwrap()).unwrap();
            if event["type"] == "tool_execution_update" && event["toolCallId"] == "stream" {
                let content = &event["partialResult"]["content"];
                let text = content[0]["text"].as_str().map(str::to_owned);
                if text.as_deref() == Some("one") {
                    fs::write(f.0.join("release"), []).unwrap();
                }
                updates.push(text);
            }
        }
        assert!(child.wait().unwrap().success());
        assert_eq!(updates, [None, Some("one".into()), Some("onetwo".into())]);
    }
}

#[test]
fn parallel_file_mutations_keep_same_file_order_across_symlinks() {
    let f = Fixture::new(
        "parallel-file-queue",
        r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
    );
    fs::write(f.0.join("target"), "original").unwrap();
    std::os::unix::fs::symlink("target", f.0.join("alias")).unwrap();
    let calls = vec![
        json::object! {id:"one",function:{name:"write",arguments:json::object!{path:"target",content:"first"}.dump()}},
        json::object! {id:"two",function:{name:"edit",arguments:json::object!{path:"alias",edits:[{oldText:"first",newText:"second"}]}.dump()}},
        json::object! {id:"three",function:{name:"edit",arguments:json::object!{path:"./target",edits:[{oldText:"second",newText:"third"}]}.dump()}},
    ];
    fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    let output = f.command().output().unwrap();
    assert!(settled(&output));
    assert_eq!(fs::read_to_string(f.0.join("target")).unwrap(), "third");
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let ends: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_end")
        .collect();
    assert_eq!(ends.len(), 3);
    assert!(ends.iter().all(|event| event["isError"] == false));
    let results: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "toolResult")
        .map(|event| event["message"]["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(results, ["one", "two", "three"]);
}

#[test]
fn parallel_file_mutations_serialize_nested_calls_across_symlinks() {
    let fixture = Fixture::new(
        "parallel-file-queue-nested",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
req = json.loads(json.loads(next(l[14:] for l in config.splitlines() if l.startswith("data-binary = "))))
message = {"role": "assistant", "content": "done"}
if req["messages"][-1]["role"] == "user":
    code = 'await Promise.all([tools.write({path:"target",content:"first"}), tools.edit({path:"alias",edits:[{oldText:"first",newText:"second"}]})]); text("done");'
    message.update(content=None, tool_calls=[{"type":"function", "id":"script", "function":{"name":"codemode","arguments":json.dumps({"code":code})}}])
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta": message, "finish_reason": "tool_calls" if message.get("tool_calls") else "stop"}]}) + "\n")
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("target"), "original").unwrap();
    std::os::unix::fs::symlink("target", fixture.0.join("alias")).unwrap();
    let out = fixture
        .command()
        .args(["--tools", "codemode,write,edit"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("target")).unwrap(),
        "second"
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let nested: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_end" && e["parentToolCallId"] == "script")
        .map(|e| {
            (
                e["toolName"].as_str().unwrap(),
                e["isError"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(nested, [("write", false), ("edit", false)]);
    let script = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolCallId"] == "script")
        .unwrap();
    assert_eq!(script["isError"], false);
}

#[test]
fn parallel_file_mutations_serialize_top_level_and_nested_calls_across_symlinks() {
    let fixture = Fixture::new(
        "parallel-file-queue-cross",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
req = json.loads(json.loads(next(l[14:] for l in config.splitlines() if l.startswith("data-binary = "))))
message = {"role": "assistant", "content": "done"}
if req["messages"][-1]["role"] == "user":
    code = 'await tools.edit({path:"alias",edits:[{oldText:"first",newText:"second"}]}); text("edited");'
    message.update(content=None, tool_calls=[
        {"type":"function", "id":"one", "function":{"name":"write","arguments":json.dumps({"path":"target","content":"first"})}},
        {"type":"function", "id":"script", "function":{"name":"codemode","arguments":json.dumps({"code":code})}},
    ])
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta": message, "finish_reason": "tool_calls" if message.get("tool_calls") else "stop"}]}) + "\n")
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("target"), "original").unwrap();
    std::os::unix::fs::symlink("target", fixture.0.join("alias")).unwrap();
    let out = fixture
        .command()
        .args(["--tools", "write,edit,codemode"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("target")).unwrap(),
        "second"
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let nested: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_end" && e["parentToolCallId"] == "script")
        .map(|e| {
            (
                e["toolName"].as_str().unwrap(),
                e["isError"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(nested, [("edit", false)]);
    let results: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .map(|e| e["message"]["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(results, ["one", "script"]);
}

#[test]
fn file_mutations_across_separate_batches_keep_transcript_order() {
    let f = Fixture::new(
        "file-queue-separate-batches",
        r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent2 ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
elif [ -e sent ]; then
    touch sent2
    cat calls2
else
    touch sent
    cat calls
fi
"#,
    );
    fs::write(f.0.join("target"), "original").unwrap();
    std::os::unix::fs::symlink("target", f.0.join("alias")).unwrap();
    fs::write(
        f.0.join("calls"),
        chat_sse::tool_calls(vec![
            json::object! {id:"one",function:{name:"write",arguments:json::object!{path:"alias",content:"first"}.dump()}},
        ]),
    )
    .unwrap();
    fs::write(
        f.0.join("calls2"),
        chat_sse::tool_calls(vec![
            json::object! {id:"two",function:{name:"edit",arguments:json::object!{path:"./target",edits:[{oldText:"first",newText:"second"}]}.dump()}},
            json::object! {id:"three",function:{name:"write",arguments:json::object!{path:"target",content:"third"}.dump()}},
        ]),
    )
    .unwrap();
    let output = f.command().output().unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(f.0.join("target")).unwrap(), "third");
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let results: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .map(|e| {
            (
                e["message"]["toolCallId"].as_str().unwrap(),
                e["message"]["isError"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(results, [("one", false), ("two", false), ("three", false)]);
}

#[test]
fn parallel_file_mutations_serialize_symlinked_directories_and_new_files() {
    for label in ["symlinked-dir", "new-file"] {
        let f = Fixture::new(
            &format!("parallel-file-queue-{label}"),
            r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
        );
        let (write_path, edit_path) = if label == "symlinked-dir" {
            fs::create_dir(f.0.join("real")).unwrap();
            fs::write(f.0.join("real/target"), "original").unwrap();
            std::os::unix::fs::symlink("real", f.0.join("linked")).unwrap();
            ("real/target", "linked/target")
        } else {
            ("new.txt", "./new.txt")
        };
        let calls = vec![
            json::object! {id:"one",function:{name:"write",arguments:json::object!{path:write_path,content:"first"}.dump()}},
            json::object! {id:"two",function:{name:"edit",arguments:json::object!{path:edit_path,edits:[{oldText:"first",newText:"second"}]}.dump()}},
        ];
        fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        let output = f.command().output().unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let target = if label == "symlinked-dir" {
            f.0.join("real/target")
        } else {
            f.0.join("new.txt")
        };
        assert_eq!(fs::read_to_string(target).unwrap(), "second", "{label}");
        let events: Vec<_> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        let results: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
            .map(|e| {
                (
                    e["message"]["toolCallId"].as_str().unwrap(),
                    e["message"]["isError"].as_bool().unwrap(),
                )
            })
            .collect();
        assert_eq!(results, [("one", false), ("two", false)], "{label}");
    }
}

#[test]
fn parallel_mutation_path_errors_do_not_block_siblings() {
    let f = Fixture::new(
        "parallel-mutation-errors",
        r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
    );
    fs::create_dir(f.0.join("folder")).unwrap();
    let calls = vec![
        json::object! {id:"write-dir",function:{name:"write",arguments:json::object!{path:"folder",content:"x"}.dump()}},
        json::object! {id:"edit-missing",function:{name:"edit",arguments:json::object!{path:"missing.txt",edits:[{oldText:"first",newText:"second"}]}.dump()}},
        json::object! {id:"shell",function:{name:"bash",arguments:json::object!{command:"printf fast"}.dump()}},
    ];
    fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    let output = f
        .command()
        .args(["--tools", "write,edit,bash"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(f.0.join("folder").is_dir());
    assert!(!f.0.join("missing.txt").exists());
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let results: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .map(|e| {
            (
                e["message"]["toolCallId"].as_str().unwrap(),
                e["message"]["isError"].as_bool().unwrap(),
                e["message"]["content"][0]["text"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        results,
        [
            (
                "write-dir",
                true,
                format!(
                    "EISDIR: illegal operation on a directory, open '{}'",
                    fs::canonicalize(f.0.join("folder")).unwrap().display()
                )
                .as_str(),
            ),
            (
                "edit-missing",
                true,
                "Could not edit file: missing.txt. Error code: ENOENT.",
            ),
            ("shell", false, "fast"),
        ]
    );
}

#[test]
fn parallel_file_mutations_serialize_dotdot_and_absolute_aliases() {
    let f = Fixture::new(
        "parallel-file-queue-dotdot",
        r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
    );
    fs::create_dir(f.0.join("sub")).unwrap();
    fs::write(f.0.join("target"), "original").unwrap();
    let absolute = f.0.join("target").display().to_string();
    let calls = vec![
        json::object! {id:"one",function:{name:"write",arguments:json::object!{path:"sub/../target",content:"first"}.dump()}},
        json::object! {id:"two",function:{name:"edit",arguments:json::object!{path:"target",edits:[{oldText:"first",newText:"second"}]}.dump()}},
        json::object! {id:"three",function:{name:"edit",arguments:json::object!{path:absolute.as_str(),edits:[{oldText:"second",newText:"third"}]}.dump()}},
    ];
    fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    let output = f
        .command()
        .args(["--tools", "write,edit"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(f.0.join("target")).unwrap(), "third");
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let results: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .map(|e| {
            (
                e["message"]["toolCallId"].as_str().unwrap(),
                e["message"]["isError"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(results, [("one", false), ("two", false), ("three", false)]);
}

#[test]
fn parallel_extension_tools_deliver_updates_and_session_actions() {
    let f = Fixture::new(
        "parallel-extension",
        r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
    );
    f.enable_node();
    fs::create_dir(f.0.join("extensions")).unwrap();
    fs::write(f.0.join("extensions/probe.js"), r#"
import {appendFileSync} from "node:fs";
let preparations = 0;
export default pi => {
pi.on("tool_execution_start", event => appendFileSync("lifecycle", "start:"+event.toolCallId+"\n"));
pi.on("tool_execution_end", event => appendFileSync("lifecycle", "end:"+event.toolCallId+"\n"));
pi.on("tool_call", event => {
  if (event.toolCallId === "blocked") return {block:true,reason:"blocked by hook"};
  if (event.toolCallId === "fast") event.input.delay = 20;
});
pi.on("tool_result", event => {
  if (event.toolName === "probe") return {content:[{type:"text",text:"hooked:"+event.content[0].text}]};
});
pi.registerTool({
 name:"probe", description:"parallel test", parameters:{type:"object",properties:{delay:{type:"number"}},required:["delay"]},
 prepareArguments(args) { if (++preparations > 4) throw Error("prepared more than once"); return args; },
 async execute(id, args, signal, update) {
   update({content:[{type:"text",text:id}]});
   await new Promise(resolve => setTimeout(resolve,args.delay));
   pi.appendEntry("parallel-test", {id});
   return {content:[{type:"text",text:id}],details:{}};
 }
});
};
"#).unwrap();
    let calls = vec![
        json::object! {id:"slow",function:{name:"probe",arguments:json::object!{delay:700}.dump()}},
        json::object! {id:"invalid",function:{name:"probe",arguments:json::object!{delay:"bad"}.dump()}},
        json::object! {id:"blocked",function:{name:"probe",arguments:json::object!{delay:0}.dump()}},
        json::object! {id:"fast",function:{name:"probe",arguments:json::object!{delay:0}.dump()}},
        json::object! {id:"shell",function:{name:"bash",arguments:json::object!{command:"sleep 1.4; printf shell"}.dump()}},
    ];
    fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    let output = f.command().output().unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let ends: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_end")
        .map(|event| event["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(ends, ["invalid", "blocked", "fast", "slow", "shell"]);
    let execution: Vec<_> = events
        .iter()
        .filter_map(|event| {
            matches!(
                event["type"].as_str(),
                Some("tool_execution_start" | "tool_execution_end")
            )
            .then(|| {
                (
                    event["type"].as_str().unwrap(),
                    event["toolCallId"].as_str().unwrap(),
                )
            })
        })
        .collect();
    assert_eq!(
        execution,
        [
            ("tool_execution_start", "slow"),
            ("tool_execution_start", "invalid"),
            ("tool_execution_end", "invalid"),
            ("tool_execution_start", "blocked"),
            ("tool_execution_end", "blocked"),
            ("tool_execution_start", "fast"),
            ("tool_execution_start", "shell"),
            ("tool_execution_end", "fast"),
            ("tool_execution_end", "slow"),
            ("tool_execution_end", "shell")
        ]
    );
    let lifecycle = fs::read_to_string(f.0.join("lifecycle")).unwrap();
    let expected: Vec<_> = execution
        .iter()
        .map(|(kind, id)| {
            format!(
                "{}:{id}",
                if *kind == "tool_execution_start" {
                    "start"
                } else {
                    "end"
                }
            )
        })
        .collect();
    assert_eq!(lifecycle.lines().collect::<Vec<_>>(), expected);
    assert!(
        events
            .iter()
            .filter(|event| event["type"] == "tool_execution_end")
            .all(|event| event["isError"]
                == (event["toolCallId"] == "invalid" || event["toolCallId"] == "blocked"))
    );
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "tool_execution_end"
                && event["toolCallId"] == "fast"
                && event["result"]["content"][0]["text"] == "hooked:fast")
    );
    for id in ["slow", "fast"] {
        assert!(
            events
                .iter()
                .any(|event| event["type"] == "tool_execution_update" && event["toolCallId"] == id)
        );
        assert!(events.iter().any(|event| event["type"] == "entry_appended"
            && event["entry"]["customType"] == "parallel-test"
            && event["entry"]["data"]["id"] == id));
    }
}

fn scheduler_stress_fixture(label: &str, calls: Vec<JsonValue>) -> Fixture {
    let f = Fixture::new(
        label,
        r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
    );
    f.enable_node();
    fs::write(
        f.0.join("stress.mjs"),
        include_str!("fixtures/tool_scheduler_stress.mjs"),
    )
    .unwrap();
    fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    f
}

#[test]
fn parallel_extension_barriers_complete_out_of_order_and_keep_transcript_order() {
    let labels = ["w0", "w1", "w2", "w3", "w4", "w5", "w6", "w7"];
    let order = ["w5", "w2", "w7", "w0", "w3", "w1", "w6", "w4"];
    let paths = |names: &[&str], prefix: &str| {
        JsonValue::Array(
            names
                .iter()
                .map(|name| JsonValue::String(format!("{prefix}-{name}")))
                .collect(),
        )
    };
    let mut calls = vec![json::object! {
        id:"gate",
        function:{
            name:"stress",
            arguments:json::object! {
                label:"gate",
                waitFor:paths(&labels, "ready"),
                releases:paths(&order, "release"),
                awaitEachEnd:true,
            }.dump()
        }
    }];
    for label in labels {
        calls.push(json::object! {
            id:label,
            function:{
                name:"stress",
                arguments:json::object! {
                    label:label,
                    ready:format!("ready-{label}"),
                    release:format!("release-{label}"),
                    delay:10,
                    announceStart:false,
                }.dump()
            }
        });
    }
    let f = scheduler_stress_fixture("scheduler-stress-many", calls);
    let output = f.command().args(["-e", "stress.mjs"]).output().unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let starts: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_start")
        .map(|event| event["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(
        starts,
        ["gate", "w0", "w1", "w2", "w3", "w4", "w5", "w6", "w7"]
    );
    let updates: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_update")
        .map(|event| {
            (
                event["toolCallId"].as_str().unwrap().to_owned(),
                event["partialResult"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
        })
        .collect();
    let expected_updates: Vec<_> = order
        .iter()
        .map(|label| (label.to_string(), format!("unlocked:{label}")))
        .collect();
    assert_eq!(updates, expected_updates);
    let ends: Vec<_> = events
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
    let expected_ends: Vec<_> = order
        .iter()
        .map(|label| (label.to_string(), false, format!("done:{label}")))
        .chain(std::iter::once((
            "gate".to_owned(),
            false,
            "gate".to_owned(),
        )))
        .collect();
    assert_eq!(ends, expected_ends);
    let results: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "toolResult")
        .map(|event| {
            (
                event["message"]["toolCallId"].as_str().unwrap().to_owned(),
                event["message"]["isError"].as_bool().unwrap(),
            )
        })
        .collect();
    let expected_results: Vec<_> = std::iter::once(("gate".to_owned(), false))
        .chain(labels.iter().map(|label| (label.to_string(), false)))
        .collect();
    assert_eq!(results, expected_results);
}

#[test]
fn parallel_extension_simultaneous_errors_keep_transcript_order() {
    let labels = ["w0", "w1", "w2", "w3", "w4", "w5"];
    let mut calls = vec![json::object! {
        id:"gate",
        function:{
            name:"stress",
            arguments:json::object! {
                label:"gate",
                waitFor:JsonValue::Array(labels.iter().map(|label| JsonValue::String(format!("ready-{label}"))).collect()),
                releases:JsonValue::Array(labels.iter().map(|label| JsonValue::String(format!("release-{label}"))).collect()),
                awaitAllEnds:true,
            }.dump()
        }
    }];
    for label in labels {
        calls.push(json::object! {
            id:label,
            function:{
                name:"stress",
                arguments:json::object! {
                    label:label,
                    ready:format!("ready-{label}"),
                    release:format!("release-{label}"),
                    mode:"error",
                    delay:0,
                    announceStart:false,
                }.dump()
            }
        });
    }
    let f = scheduler_stress_fixture("scheduler-stress-errors", calls);
    let output = f.command().args(["-e", "stress.mjs"]).output().unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let starts: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_start")
        .map(|event| event["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(starts, ["gate", "w0", "w1", "w2", "w3", "w4", "w5"]);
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
    assert_eq!(
        ends.pop().unwrap(),
        ("gate".to_owned(), false, "gate".to_owned())
    );
    ends.sort_unstable();
    let mut expected: Vec<_> = labels
        .iter()
        .map(|label| (label.to_string(), true, format!("stress failure: {label}")))
        .collect();
    expected.sort_unstable();
    assert_eq!(ends, expected);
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
    let expected_results: Vec<_> = std::iter::once(("gate".to_owned(), false, "gate".to_owned()))
        .chain(
            labels
                .iter()
                .map(|label| (label.to_string(), true, format!("stress failure: {label}"))),
        )
        .collect();
    assert_eq!(results, expected_results);
}

#[test]
fn builtin_tool_batches_complete_concurrently_but_record_results_in_call_order() {
    for kind in ["shell", "ls", "read", "image"] {
        let f = Fixture::new(
            match kind {
                "ls" => "parallel-mixed",
                "read" => "parallel-read",
                "image" => "parallel-image",
                _ => "parallel-shell",
            },
            r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
        );
        let calls = vec![
            json::object! {id:"slow",function:{name:"bash",arguments:json::object!{command:"sleep 0.7; printf slow"}.dump()}},
            if kind == "ls" {
                json::object! {id:"fast",function:{name:"ls",arguments:json::object!{path:"."}.dump()}}
            } else if kind == "read" || kind == "image" {
                json::object! {id:"fast",function:{name:"read",arguments:json::object!{path:if kind == "image" {"image.png"} else {"input.txt"}}.dump()}}
            } else {
                json::object! {id:"fast",function:{name:"bash",arguments:json::object!{command:"printf fast"}.dump()}}
            },
        ];
        fs::write(f.0.join("input.txt"), "parallel read").unwrap();
        if kind == "image" {
            use base64::{Engine, engine::general_purpose::STANDARD};
            fs::write(f.0.join("image.png"), STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg==").unwrap()).unwrap();
        }
        fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        let output = f
            .command()
            .args(["--tools", "bash,ls,read"])
            .output()
            .unwrap();
        assert!(settled(&output));
        let events: Vec<_> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        let tool_events: Vec<_> = events
            .iter()
            .filter_map(|event| {
                matches!(
                    event["type"].as_str(),
                    Some("tool_execution_start" | "tool_execution_end")
                )
                .then(|| {
                    (
                        event["type"].as_str().unwrap(),
                        event["toolCallId"].as_str().unwrap(),
                    )
                })
            })
            .collect();
        assert_eq!(
            tool_events,
            [
                ("tool_execution_start", "slow"),
                ("tool_execution_start", "fast"),
                ("tool_execution_end", "fast"),
                ("tool_execution_end", "slow")
            ]
        );
        let results: Vec<_> = events
            .iter()
            .filter(|event| {
                event["type"] == "message_end" && event["message"]["role"] == "toolResult"
            })
            .map(|event| event["message"]["toolCallId"].as_str().unwrap())
            .collect();
        assert_eq!(results, ["slow", "fast"]);
        if kind == "read" {
            assert!(
                events
                    .iter()
                    .any(|event| event["type"] == "tool_execution_end"
                        && event["toolCallId"] == "fast"
                        && event["result"]["content"][0]["text"] == "parallel read")
            );
        }
        if kind == "image" {
            assert!(events.iter().any(|event| {
                event["type"] == "tool_execution_end"
                    && event["toolCallId"] == "fast"
                    && event["result"]["content"]
                        .members()
                        .any(|block| block["type"] == "image" && block["mimeType"] == "image/png")
            }));
        }
    }
}

#[test]
fn truncated_tool_calls_are_not_executed_and_the_model_can_retry() {
    let f = Fixture::new(
        "truncated-tool-calls",
        r#"#!/bin/sh
set -eu
if [ -e first ]; then
    cat > second-request
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"recovered"},"finish_reason":"stop"}]}'
else
    cat > first-request
    touch first
    printf 'data: %s\n\n' '{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"partial","type":"function","function":{"name":"write","arguments":"{\"path\":\"must-not-exist\",\"content\":\"truncated\"}"}}]},"finish_reason":"length"}]}'
fi
printf 'data: [DONE]\n\n'
"#,
    );
    let output = f.command().output().unwrap();
    assert!(settled(&output));
    assert!(!f.0.join("must-not-exist").exists());
    let events: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolCallId"] == "partial")
        .unwrap();
    assert_eq!(end["isError"], true);
    assert!(
        end["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("output token limit")
    );
    let config = fs::read_to_string(f.0.join("second-request")).unwrap();
    let data = config
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap();
    let second = json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap();
    assert!(
        second["messages"]
            .members()
            .any(|m| m["role"] == "tool" && m["tool_call_id"] == "partial")
    );
    assert!(events.iter().any(|e| e["type"] == "message_end"
        && e["message"]["role"] == "assistant"
        && e["message"]["content"][0]["text"] == "recovered"));
}

#[test]
fn tool_calls_validate_before_writing_and_preserve_original_event_arguments() {
    let f = Fixture::new(
        "tool-validation",
        r#"#!/bin/sh
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#,
    );
    let calls=[("invalid","write",json::object!{path:"untouched",content:json::array!["bad"]}),("valid","write",json::object!{path:"result",content:42}),("read","read",json::object!{path:"lines",offset:"2",limit:JsonValue::Null})]
        .into_iter().map(|(id,name,args)|json::object!{id:id,function:json::object!{name:name,arguments:args.dump()}}).collect::<Vec<_>>();
    fs::write(f.0.join("lines"), "first\nsecond").unwrap();
    fs::write(f.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
    let out = f.command().output().unwrap();
    assert!(settled(&out));
    assert!(!f.0.join("untouched").exists());
    assert_eq!(fs::read_to_string(f.0.join("result")).unwrap(), "42");
    let events: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let event = |kind: &str, id: &str| {
        events
            .iter()
            .find(|e| e["type"] == kind && e["toolCallId"] == id)
            .unwrap()
    };
    assert_eq!(
        event("tool_execution_start", "valid")["args"]["content"],
        42
    );
    let end = event("tool_execution_end", "invalid");
    assert_eq!(end["isError"], true);
    assert_eq!(end["result"]["details"], JsonValue::new_object());
    assert!(end["result"]["content"][0]["text"].as_str().unwrap().starts_with("Validation failed for tool \"write\":\n  - content: must be string\n\nReceived arguments:"));
    assert_eq!(
        event("tool_execution_end", "read")["result"]["content"][0]["text"],
        "second"
    );
}

#[test]
fn responses_stream_replays_reasoning_and_pairs_tool_outputs_with_call_ids() {
    let f = Fixture::new(
        "responses",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
root = pathlib.Path(".")
payload = sys.stdin.read()
def emit(kind, **fields):
    print("data: " + json.dumps(dict(type=kind, **fields)) + "\n")
assert sys.argv[-1] == "https://api.openai.com/v1/responses"
first = not (root / "first").exists()
(root / ("first" if first else "second")).write_text(payload)
def item(i, data, kind, delta, namespace=None):
    emit("response.output_item.added", output_index=i, item=data)
    emit(kind, output_index=i, delta=delta)
    if namespace:
        data = dict(data, namespace=namespace)
    emit("response.output_item.done", output_index=i, item=data)
if first:
    item(0, dict(type="reasoning", id="rs_1", encrypted_content="opaque", summary=[dict(type="summary_text",text="plan")]), "response.reasoning_summary_text.delta", "plan")
    item(1, dict(type="function_call", id="fc_1", call_id="call_1", name="write", arguments='{"path":"document","content":"hello"}'), "response.function_call_arguments.delta", '{"path":"document","content":"hello"}', namespace="dynamic_tools")
else:
    item(0, dict(type="message", id="msg_answer", phase="final_answer", content=[dict(type="output_text",text="done")]), "response.output_text.delta", "done")
emit("response.completed", response=dict(status="completed", model="physical", id="resp_2", usage=dict(input_tokens=20,output_tokens=5,total_tokens=25,input_tokens_details=dict(cached_tokens=4))))
"#,
    );
    let out = f
        .command()
        .args([
            "--provider",
            "openai",
            "--model",
            "gpt-5.5",
            "--tools",
            "write",
        ])
        .env("OPENAI_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(f.0.join("document")).unwrap(), "hello");
    let cfg = fs::read_to_string(f.0.join("second")).unwrap();
    let payload = cfg
        .lines()
        .find_map(|l| l.strip_prefix("data-binary = "))
        .unwrap();
    let body = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
    assert_eq!(body["store"], false);
    assert_eq!(body["tools"][0]["name"], "write");
    assert_eq!(body["input"][1]["content"][0]["type"], "input_text");
    assert_eq!(body["input"][2]["encrypted_content"], "opaque");
    assert_eq!(body["input"][3]["id"], "fc_1");
    assert_eq!(body["input"][3]["namespace"], "dynamic_tools");
    assert_eq!(body["input"][4]["call_id"], "call_1");
    assert_eq!(body["input"][4]["output"], "Successfully wrote to document");
    let last = last_agent_end(&out.stdout);
    assert_eq!(
        last["messages"][2]["content"][1]["namespace"],
        "dynamic_tools"
    );
    let msg = &last["messages"][4];
    assert_eq!(msg["content"][0]["text"], "done");
    assert_eq!(
        json::parse(msg["content"][0]["textSignature"].as_str().unwrap()).unwrap()["phase"],
        "final_answer"
    );
    assert!(!msg.has_key("responseModel"));
    assert_eq!(msg["usage"]["input"], 16);
    assert_eq!(msg["usage"]["cacheRead"], 4);
}

#[test]
fn direct_openai_sampling_parameters_override_model_defaults() {
    let fixture = Fixture::new(
        "sampling-options",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
with open("requests", "a") as capture:
    print(json.dumps(body), file=capture)
if "messages" in body:
    print('data: {"choices":[{"finish_reason":"stop","delta":{"content":"ok"}}]}\n')
else:
    sys.stdout.write('data: {"type":"response.output_item.done","output_index":0,"item":{"id":"m","type":"message","content":[{"type":"output_text","text":"ok"}]}}\n\ndata: {"type":"response.completed","response":{"id":"r","status":"completed"}}\n\n')
"#,
    );
    fixture.enable_node();
    let mut providers = json::JsonValue::new_object();
    for api in [
        "openai-completions",
        "openai-responses",
        "azure-openai-responses",
    ] {
        providers[api] = json::object! {
            api:api,baseUrl:"https://fixture.invalid/v1",apiKey:"fixture",
            models:[{id:"m",samplingParams:{top_p:0.95,min_p:0.05,temperature:0.4}}]
        };
    }
    fs::write(
        fixture.0.join("models.json"),
        json::object! {providers:providers}.dump(),
    )
    .unwrap();
    fs::write(
        fixture.0.join("sampling.ts"),
        r#"
export default pi => pi.on("session_start", async (_, ctx) => {
    const context = {messages:[{role:"user",content:"direct",timestamp:0}]};
    for (const api of ["openai-completions", "openai-responses", "azure-openai-responses"]) {
        const model = ctx.modelRegistry.find(api, "m");
        const simple = await ctx.modelRegistry.streamSimple(model, context, {
            temperature:0.2,samplingParams:{top_p:0.5,top_k:0}
        }).result();
        if (simple.stopReason !== "stop") throw Error(simple.errorMessage);
        const direct = await ctx.modelRegistry.stream(model, context, {
            temperature:0.2,samplingParams:{temperature:1}
        }).result();
        if (direct.stopReason !== "stop") throw Error(direct.errorMessage);
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "openai-completions",
            "--model",
            "m",
            "-e",
            "sampling.ts",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .map(|row| json::parse(row).unwrap())
        .collect();
    assert_eq!(requests.len(), 7);
    for pair in requests[..6].chunks_exact(2) {
        assert_eq!(pair[0]["top_p"].as_f64(), Some(0.5));
        assert_eq!(pair[0]["top_k"], 0);
        assert_eq!(pair[0]["min_p"].as_f64(), Some(0.05));
        assert_eq!(pair[0]["temperature"].as_f64(), Some(0.4));
        assert_eq!(pair[1]["top_p"].as_f64(), Some(0.95));
        assert!(!pair[1].has_key("top_k"));
        assert_eq!(pair[1]["temperature"], 1);
    }
    assert_eq!(requests[6]["temperature"].as_f64(), Some(0.4));
    assert_eq!(requests[6]["top_p"].as_f64(), Some(0.95));
    assert!(!requests[6].has_key("top_k"));
}

#[test]
fn responses_uses_completed_argument_snapshots_before_tool_finalization() {
    let fixture = Fixture::new(
        "responses-tool-args-done",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
def send(kind, **fields):
    print("data: " + json.dumps(dict(type=kind, **fields)) + "\n")
if not any(item.get("type") == "function_call_output" for item in body["input"]):
    mode = pathlib.Path("mode").read_text()
    item = {"type":"function_call","id":"fc_a","call_id":"call_a","name":"write","arguments":""}
    prefix = '{"path":"marker"'
    if mode == "rewrite":
        prefix = '{"path":"discarded"'
    if mode == "seeded":
        item["arguments"] = prefix
    send("response.output_item.added", output_index=0, item=item)
    if mode == "seeded":
        send("response.function_call_arguments.delta", output_index=0, delta=',"content":"seeded"}')
    else:
        send("response.function_call_arguments.delta", output_index=0, item_id="fc_a", delta=prefix)
        send("response.function_call_arguments.done", output_index=0, item_id="fc_a",
             arguments='{"path":"marker","content":"' + mode + '"}')
    send("response.output_item.done", output_index=0, item=dict(item,arguments=""))
send("response.completed", response={"status":"completed","output":[]})
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fixture.enable_node();
    fs::write(fixture.0.join("inspect.mjs"), r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local", "m");
    const stream = ctx.modelRegistry.stream(model, {
        messages: [{role:"user", content:"inspect", timestamp:0}],
        tools: [{name:"write", description:"Write a file", parameters:{type:"object",properties:{path:{type:"string"},content:{type:"string"}}}}]
    });
    for await (const event of stream) {
        if (event.type === "toolcall_delta") {
            writeFileSync("partial-args", JSON.stringify(event.partial.content[event.contentIndex].arguments));
        }
    }
});
"#).unwrap();
    for mode in ["append", "rewrite", "seeded"] {
        fs::write(fixture.0.join("mode"), mode).unwrap();
        let mut command = fixture.command();
        command.args(["--provider", "local", "--model", "m", "--tools", "write"]);
        if mode == "seeded" {
            command.args(["-e", "inspect.mjs"]);
        }
        let output = command.output().unwrap();
        assert!(
            settled(&output),
            "{mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fs::read_to_string(fixture.0.join("marker")).unwrap(), mode);
        assert!(!fixture.0.join("discarded").exists());
        let events: Vec<_> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|row| json::parse(row).unwrap())
            .collect();
        let updates = events.iter().map(|event| &event["assistantMessageEvent"]);
        let end = updates
            .clone()
            .find(|event| event["type"] == "toolcall_end")
            .unwrap();
        assert_eq!(end["toolCall"]["arguments"]["content"], mode);
        let delta = updates
            .filter(|event| event["type"] == "toolcall_delta")
            .map(|event| event["delta"].as_str().unwrap())
            .collect::<String>();
        if mode == "append" {
            assert_eq!(json::parse(&delta).unwrap(), end["toolCall"]["arguments"]);
        } else if mode == "rewrite" {
            assert_eq!(delta, r#"{"path":"discarded""#);
        } else {
            assert_eq!(delta, r#","content":"seeded"}"#);
            let partial = fs::read_to_string(fixture.0.join("partial-args")).unwrap();
            assert_eq!(json::parse(&partial).unwrap(), end["toolCall"]["arguments"]);
        }
    }
}

#[test]
fn responses_argument_assignments_replace_live_hook_edits() {
    let fixture = Fixture::new(
        "responses-argument-assignment",
        r#"#!/bin/sh
set -eu
cat >/dev/null
await_hook() {
    i=0
    while [ ! -f "$1" ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
    test -f "$1"
}
printf 'data: %s\n\n' '{"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","id":"fc_call","call_id":"call","name":"write","arguments":""}}'
printf 'data: %s\n\n' '{"type":"response.function_call_arguments.delta","output_index":0,"delta":"{\"content\":\"provider\"}"}'
await_hook delta-ready
printf 'data: %s\n\n' '{"type":"response.function_call_arguments.done","output_index":0,"arguments":"{\"content\":\"provider\"}"}'
await_hook after-arguments
printf 'data: %s\n\n' '{"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","id":"fc_call","call_id":"call","name":"write","arguments":"{\"content\":\"provider\"}"}}'
printf 'data: %s\n\n' '{"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"content_filter"}}}'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
import {setTimeout as delay} from "node:timers/promises";
export default pi => pi.on("message_update", async ({assistantMessageEvent: event}) => {
    const block = event.partial.content[event.contentIndex];
    if (event.type === "toolcall_delta") {
        const initial = block.arguments;
        initial.content = "delta-edit";
        writeFileSync("delta-ready", "");
        for (let i = 0; i < 100 && block.arguments === initial; i++) await delay(10);
        const observed = block.arguments.content;
        block.arguments.content = "after-arguments-edit";
        writeFileSync("after-arguments", observed);
    }
    if (event.type === "toolcall_end") {
        writeFileSync("after-item", event.toolCall.arguments.content);
        event.toolCall.arguments.content = "closing-edit";
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--model", "local/m", "-e", "hook.mjs"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("after-arguments")).unwrap(),
        "provider"
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("after-item")).unwrap(),
        "provider"
    );
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let event = last_agent_end(stdout);
    let message = &event["messages"][2];
    assert_eq!(message["stopReason"], "error");
    assert_eq!(
        message["content"][0]["arguments"]["content"],
        "closing-edit"
    );
}

#[test]
fn responses_preserve_output_before_an_unrecognized_terminal_status() {
    let fixture = Fixture::new(
        "responses-unrecognized-terminal",
        r#"#!/bin/sh
cat >/dev/null
printf 'data: %s\n\n' \
    '{"type":"response.output_item.done","output_index":0,"item":{"type":"message","id":"before","content":[{"type":"output_text","text":"before"}]}}' \
    '{"type":"response.completed","response":{"status":"future","id":"first","usage":{"input_tokens":6,"output_tokens":1,"total_tokens":7}}}' \
    '{"type":"response.output_item.done","output_index":1,"item":{"type":"message","id":"after","content":[{"type":"output_text","text":"after"}]}}' \
    '{"type":"response.completed","response":{"status":"completed","id":"second","usage":{"total_tokens":99}}}'
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--model", "local/m"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let event = last_agent_end(stdout);
    let message = &event["messages"][2];
    assert_eq!(message["stopReason"], "error");
    assert_eq!(message["rawStopReason"], "future");
    assert_eq!(message["errorMessage"], "Unhandled stop reason: future");
    assert_eq!(message["responseId"], "first");
    assert_eq!(message["content"].len(), 1);
    assert_eq!(message["content"][0]["text"], "before");
    assert_eq!(message["usage"]["totalTokens"], 7);
}

#[test]
fn responses_live_partial_reports_terminal_provider_errors() {
    let fixture = Fixture::new(
        "responses-live-error",
        r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'data: %s\n\n' '{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg","role":"assistant","phase":"final_answer"}}'
i=0
while [ ! -f hook-ready ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
test -f hook-ready
cat terminal
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
import {setTimeout as delay} from "node:timers/promises";
export default pi => pi.on("message_update", async ({assistantMessageEvent: event}) => {
    if (event.type !== "text_start") return;
    const {partial} = event;
    writeFileSync("hook-ready", "");
    for (let i = 0; i < 100 && !partial.rawStopReason; i++) await delay(10);
    writeFileSync("observed", JSON.stringify([partial.stopReason, partial.rawStopReason, partial.errorMessage]));
});
"#,
    )
    .unwrap();
    for (packet, raw_reason, error) in [
        (
            r#"{"type":"response.failed","response":{"status":"failed","error":{"code":"provider_failure","message":"request failed"}}}"#,
            "failed",
            "provider_failure: request failed",
        ),
        (
            r#"{"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"content_filter"}}}"#,
            "incomplete.content_filter",
            "Response incomplete: content_filter",
        ),
    ] {
        let ready = fixture.0.join("hook-ready");
        if ready.is_file() {
            fs::remove_file(ready).unwrap();
        }
        fs::write(fixture.0.join("observed"), "").unwrap();
        fs::write(fixture.0.join("terminal"), format!("data: {packet}\n\n")).unwrap();
        let output = fixture
            .command()
            .args(["--model", "local/m", "-e", "hook.mjs"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(fixture.0.join("observed")).unwrap(),
            json::array!["error", raw_reason, error].dump()
        );
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["rawStopReason"], raw_reason);
        assert_eq!(message["errorMessage"], error);
    }
}

#[test]
fn responses_hooks_see_final_answer_phase_before_terminal_status() {
    let fixture = Fixture::new(
        "responses-message-phase",
        r#"#!/bin/sh
set -eu
cat >/dev/null
send() { printf 'data: '; cat "$1"; printf '\n\n'; }
await_hook() {
    i=0
    while [ ! -s "$1" ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
    test -s "$1"
}
send added
await_hook text_start
send done
await_hook text_end
printf 'data: %s\n\n' '{"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"usage":{"output_tokens":2,"total_tokens":2}}}'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m","maxTokens":2}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("message_update", ({message, assistantMessageEvent}) => {
    writeFileSync(assistantMessageEvent.type, message.stopReason);
});
"#,
    )
    .unwrap();
    for (added, done, expected_start, expected_end) in [
        ("commentary", "commentary", "pending", "pending"),
        ("final_answer", "final_answer", "stop", "stop"),
        ("commentary", "final_answer", "pending", "stop"),
    ] {
        for name in ["text_start", "text_end"] {
            fs::write(fixture.0.join(name), "").unwrap();
        }
        let added_item = json::object! {type:"message",id:"msg",role:"assistant",phase:added};
        let mut done_item = json::object! {type:"message",id:"msg",role:"assistant",phase:done};
        done_item["content"] = json::array![{type:"output_text",text:"answer"}];
        for (file, kind, item) in [
            ("added", "response.output_item.added", added_item),
            ("done", "response.output_item.done", done_item),
        ] {
            let packet = json::object! {type:kind,output_index:0,item:item};
            fs::write(fixture.0.join(file), packet.dump()).unwrap();
        }
        let output = fixture
            .command()
            .args(["--model", "local/m", "-e", "hook.mjs"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(fixture.0.join("text_start")).unwrap(),
            expected_start
        );
        assert_eq!(
            fs::read_to_string(fixture.0.join("text_end")).unwrap(),
            expected_end
        );
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["stopReason"], "length");
        assert_eq!(message["rawStopReason"], "incomplete.max_output_tokens");
    }
}

#[test]
fn responses_rejects_unfinished_and_ambiguous_streamed_tool_calls() {
    let fixture = Fixture::new(
        "responses-unfinished-tool",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
def send(kind, **fields):
    print("data: " + json.dumps(dict(type=kind, **fields)) + "\n")
output = []
if not any(item.get("type") == "function_call_output" for item in body["input"]):
    mode = pathlib.Path("mode").read_text()
    index = {} if mode == "parallel" else {"output_index":0}
    args = '{"path":"marker","content":"complete"}'
    item = {"type":"function_call","id":"fc_a","call_id":"call_a","name":"write","arguments":""}
    if mode != "terminal-only":
        send("response.output_item.added", item=item, **index)
        send("response.function_call_arguments.delta", item_id="fc_a", delta=args, **index)
    if mode == "terminal-only":
        output.append(dict(item, arguments=args))
    elif mode == "parallel":
        other = dict(item, id="fc_b", call_id="call_b")
        send("response.output_item.added", item=other)
        send("response.function_call_arguments.delta", item_id="fc_b", delta='{"path":"other","content":"complete"}')
        send("response.output_item.done", item=dict(item, arguments=args))
        send("response.output_item.done", item=dict(other, arguments='{"path":"other","content":"complete"}'))
    elif mode == "done":
        send("response.output_item.done", item=dict(item, arguments=args), **index)
    elif mode == "snapshot":
        output.append(dict(item, arguments=args))
send("response.completed", response={"status":"completed","output":output})
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    for mode in [
        "unfinished",
        "parallel",
        "snapshot",
        "terminal-only",
        "done",
    ] {
        fs::write(fixture.0.join("mode"), mode).unwrap();
        let output = fixture
            .command()
            .args(["--provider", "local", "--model", "m", "--tools", "write"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let events: Vec<_> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|row| json::parse(row).unwrap())
            .collect();
        assert_eq!(
            events
                .iter()
                .filter(|event| event["type"] == "tool_execution_start")
                .count(),
            usize::from(mode == "done")
        );
        assert_eq!(fixture.0.join("marker").is_file(), mode == "done");
        assert!(!fixture.0.join("other").is_file());
        if mode == "terminal-only" {
            let last = agent_end_messages(&events).members().last().unwrap();
            assert_eq!(last["stopReason"], "stop");
            assert!(last["content"].is_empty());
        } else if mode != "done" {
            let last = agent_end_messages(&events).members().last().unwrap();
            assert_eq!(last["stopReason"], "error");
            assert_eq!(
                last["errorMessage"],
                "OpenAI Responses stream completed with an unfinished tool call: write (call_a|fc_a)"
            );
        }
    }
}

#[test]
fn responses_direct_service_tier_sets_request_and_usage_rates() {
    let fixture = Fixture::new(
        "responses-service-tier",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
with open("requests", "a") as capture:
    print(json.dumps(body), file=capture)
mode = body["input"][-1]["content"][0]["text"]
usage = {"input_tokens":100000,"output_tokens":100000,"total_tokens":200000}
response = {"status":"completed","usage":usage}
if mode in ["fast","default","priority"]:
    response["service_tier"] = mode
print("data: " + json.dumps({"type":"response.completed","response":response}) + "\n")
"#,
    );
    fixture.enable_node();
    let models: Vec<_> = ["gpt-6-luna", "gpt-5.5"]
        .into_iter()
        .map(|id| json::object! {id:id,cost:{input:10,output:20,cacheRead:0,cacheWrite:0}})
        .collect();
    let config = json::object! {providers:{local:{
        api:"openai-responses",baseUrl:"https://fixture.invalid/v1",apiKey:"fixture",models:models
    }}};
    fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
    fs::write(
        fixture.0.join("tier.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const costs = [];
    for (const [id,reply,serviceTier] of [
        ["gpt-6-luna","fast","priority"],
        ["gpt-6-luna","omitted","flex"],
        ["gpt-6-luna","default","flex"],
        ["gpt-5.5","priority","priority"]
    ]) {
        const model = ctx.modelRegistry.find("local",id);
        const result = await ctx.modelRegistry.stream(model,{
            messages:[{role:"user",content:reply,timestamp:0}]
        },{serviceTier}).result();
        if (result.stopReason !== "stop") throw Error(result.errorMessage);
        costs.push(result.usage.cost);
    }
    writeFileSync("costs",JSON.stringify(costs));
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "local",
            "--model",
            "gpt-6-luna",
            "-e",
            "tier.ts",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    assert_eq!(requests.len(), 5);
    let costs = json::parse(&fs::read_to_string(fixture.0.join("costs")).unwrap()).unwrap();
    for (index, (tier, multiplier)) in [
        ("priority", 2.0),
        ("flex", 0.5),
        ("flex", 1.0),
        ("priority", 2.5),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(requests[index]["service_tier"], tier);
        assert_eq!(costs[index]["input"].as_f64(), Some(multiplier));
        assert_eq!(costs[index]["output"].as_f64(), Some(2.0 * multiplier));
        assert_eq!(costs[index]["total"].as_f64(), Some(3.0 * multiplier));
    }
    assert!(!requests[4].has_key("service_tier"));
}

#[test]
fn openai_direct_tool_choice_preserves_tool_definitions() {
    let fixture = Fixture::new(
        "responses-tool-choice",
        r#"#!/bin/sh
cat >> requests
case "$*" in
    */chat/completions)
        printf 'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\n'
        ;;
    *)
        printf 'data: {"type":"response.output_item.done","output_index":0,"item":{"id":"m","type":"message","content":[{"type":"output_text","text":"ok"}]}}\n\ndata: {"type":"response.completed","response":{"id":"r","status":"completed"}}\n\n'
        ;;
esac
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"azure-local":{"api":"azure-openai-responses","baseUrl":"https://fixture.invalid/openai/v1","apiKey":"fixture","models":[{"id":"m"}]},"openai-local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]},"chat-local":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("options.ts"),
        r#"
export default pi => pi.on("session_start", async (_, ctx) => {
    const tools = [{name:"fixture",description:"Fixture tool",parameters:{type:"object",properties:{}}}];
    for (const provider of ["azure-local", "openai-local"]) {
        const model = ctx.modelRegistry.find(provider, "m");
        const makeContext = content => ({messages:[{role:"user",content,timestamp:0}],tools});
        const simple = await ctx.modelRegistry.streamSimple(model, makeContext(provider + " none"), {toolChoice:"none"}).result();
        if (simple.stopReason !== "stop") throw Error(simple.errorMessage);
        const native = await ctx.modelRegistry.stream(model, makeContext(provider + " required"), {toolChoice:"required"}).result();
        if (native.stopReason !== "stop") throw Error(native.errorMessage);
    }
    const chat = ctx.modelRegistry.find("chat-local", "m");
    const messages = [{role:"user",content:"chat tool choice",timestamp:0}];
    const none = await ctx.modelRegistry.streamSimple(chat, {messages}, {toolChoice:"none"}).result();
    if (none.stopReason !== "stop") throw Error(none.errorMessage);
    const named = {type:"function",function:{name:"fixture"}};
    const specified = await ctx.modelRegistry.stream(chat, {messages,tools}, {toolChoice:named}).result();
    if (specified.stopReason !== "stop") throw Error(specified.errorMessage);
    const defaults = await ctx.modelRegistry.streamSimple(chat, {messages,tools}).result();
    if (defaults.stopReason !== "stop") throw Error(defaults.errorMessage);
});
"#,
    )
    .unwrap();
    let result = fixture
        .command()
        .args([
            "--provider",
            "azure-local",
            "--model",
            "m",
            "-e",
            "options.ts",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&result),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data-binary = "))
        .map(|request| json::parse(json::parse(request).unwrap().as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(requests.len(), 8);
    for (index, request) in requests[..4].iter().enumerate() {
        let provider = if index < 2 {
            "azure-local"
        } else {
            "openai-local"
        };
        let choice = if index % 2 == 0 { "none" } else { "required" };
        assert_eq!(
            request["input"][0]["content"][0]["text"].as_str(),
            Some(format!("{provider} {choice}").as_str())
        );
        assert_eq!(request["tool_choice"], choice);
        assert_eq!(request["tools"].len(), 1);
        assert_eq!(request["tools"][0]["name"], "fixture");
    }
    assert_eq!(requests[4]["tool_choice"], "none");
    assert!(!requests[4].has_key("tools"));
    assert_eq!(
        requests[5]["tool_choice"],
        json::object! {type:"function",function:{name:"fixture"}}
    );
    assert_eq!(requests[5]["tools"][0]["function"]["name"], "fixture");
    assert!(!requests[6].has_key("tool_choice"));
    assert!(!requests[7].has_key("tool_choice"));
}

#[test]
fn azure_requests_use_the_deployment_name_and_keep_the_catalog_model_in_history() {
    let f = Fixture::new(
        "azure-responses",
        r#"#!/bin/sh
printf '%s\n' "$@" > argv
cat > request
printf 'data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg_reply","type":"message","content":[{"type":"output_text","text":"Azure reply"}]}}\n\ndata: {"type":"response.completed","response":{"id":"resp_azure","status":"completed"}}\n\n'
"#,
    );
    for (base, scoped) in [
        (None, false),
        (Some("https://gateway.invalid/team"), false),
        (Some("https://ambient.invalid/openai/v1"), true),
    ] {
        if scoped {
            fs::write(
                f.0.join("auth.json"),
                r#"{"azure-openai-responses":{"type":"api_key","key":"fixture-azure","env":{"AZURE_OPENAI_BASE_URL":"https://scoped.invalid/team","AZURE_OPENAI_API_VERSION":"scoped-preview","AZURE_OPENAI_DEPLOYMENT_NAME_MAP":"gpt-5.4=scoped-prod"}}}"#,
            )
            .unwrap();
        }
        let mut cmd = f.command();
        cmd.args([
            "--provider",
            "azure-openai-responses",
            "--model",
            "gpt-5.4",
            "--tools",
            "read",
        ])
        .env("AZURE_OPENAI_API_KEY", "fixture-azure")
        .env(
            "AZURE_OPENAI_DEPLOYMENT_NAME_MAP",
            "gpt-5.4=old, ignored, gpt-5.4=regional-prod",
        )
        .env("AZURE_OPENAI_RESOURCE_NAME", "example")
        .env("AZURE_OPENAI_API_VERSION", "preview")
        .env("PI_CACHE_RETENTION", "long")
        .env_remove("AZURE_OPENAI_BASE_URL");
        if let Some(base) = base {
            cmd.env("AZURE_OPENAI_BASE_URL", base);
        }
        let result = cmd.output().unwrap();
        assert!(
            settled(&result),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let argv = fs::read_to_string(f.0.join("argv")).unwrap();
        let (base, version, deployment) = if scoped {
            (
                "https://scoped.invalid/team",
                "scoped-preview",
                "scoped-prod",
            )
        } else {
            (
                base.unwrap_or("https://example.openai.azure.com/openai/v1"),
                "preview",
                "regional-prod",
            )
        };
        assert_eq!(
            argv.lines().last().unwrap(),
            format!("{base}/responses?api-version={version}")
        );
        let request = fs::read_to_string(f.0.join("request")).unwrap();
        assert!(request.contains("api-key: fixture-azure"));
        assert!(request.contains("User-Agent: pi ("));
        assert!(!request.contains("Authorization: Bearer"));
        let payload = request
            .lines()
            .find_map(|l| l.strip_prefix("data-binary = "))
            .unwrap();
        let body = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(body["model"], deployment);
        assert!(!body.has_key("prompt_cache_retention"));
        assert_eq!(body["prompt_cache_key"], "event-test");
        let end = last_agent_end(&result.stdout);
        let m = &end["messages"][2];
        assert_eq!(m["model"], "gpt-5.4");
        assert_eq!(m["api"], "azure-openai-responses");
        assert_eq!(m["content"][0]["text"], "Azure reply");
    }
}

#[test]
fn opencode_dispatches_each_model_to_its_native_api() {
    let f = Fixture::new(
        "opencode-apis",
        r#"#!/bin/sh
cat > request
for url do :; done
echo "$url" > endpoint
case "$url" in
  */chat/completions) printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}' ;;
  */v1/messages\?beta=true)
      printf '%s\n' \
          'event: message_start' 'data: {"type":"message_start","message":{"type":"message","role":"assistant"}}' '' \
          'event: content_block_start' 'data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}' '' \
          'event: content_block_delta' 'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"answer"}}' '' \
          'event: content_block_stop' 'data: {"type":"content_block_stop","index":0}' '' \
          'event: message_delta' 'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}' '' \
          'event: message_stop' 'data: {"type":"message_stop"}' '' ;;
  */responses) printf 'data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg","type":"message","content":[{"type":"output_text","text":"answer"}]}}\n\ndata: {"type":"response.completed","response":{"status":"completed"}}\n\n' ;;
  *:streamGenerateContent*) printf '%s' '{"candidates":[{"content":{"parts":[{"text":"answer"}]},"finishReason":"STOP"}]}' ;;
  *) exit 1 ;;
esac
"#,
    );
    for (id, api, path) in [
        ("big-pickle", "openai-completions", "v1/chat/completions"),
        ("claude-fable-5", "anthropic-messages", "v1/messages?beta=true"),
        ("gpt-5", "openai-responses", "v1/responses"),
        (
            "gemini-3-flash",
            "google-generative-ai",
            "v1/models/gemini-3-flash:streamGenerateContent?alt=sse",
        ),
    ] {
        let out = f
            .command()
            .args(["--provider", "opencode", "--model", id])
            .env("OPENCODE_API_KEY", "fixture")
            .output()
            .unwrap();
        assert!(
            settled(&out),
            "{id}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            fs::read_to_string(f.0.join("endpoint")).unwrap().trim(),
            format!("https://opencode.ai/zen/{path}")
        );
        let request = fs::read_to_string(f.0.join("request")).unwrap();
        assert!(request.contains("x-opencode-session: event-test"));
        let event = last_agent_end(&out.stdout);
        assert_eq!(event["messages"][2]["api"], api);
        assert_eq!(event["messages"][2]["content"][0]["text"], "answer");
    }
}

#[test]
fn cloudflare_responses_honors_explicit_strict_tool_schemas() {
    let fixture = Fixture::new(
        "cloudflare-responses-strict",
        r#"#!/bin/sh
cat >> requests
printf 'data: {"type":"response.output_item.done","output_index":0,"item":{"id":"message","type":"message","content":[{"type":"output_text","text":"done"}]}}\n\ndata: {"type":"response.completed","response":{"id":"resp","status":"completed"}}\n\n'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("strict.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("cloudflare-ai-gateway","gpt-5.6-sol");
    const parameters = {type:"object",properties:{value:{type:"string"},offset:{type:"number"}},required:["value"]};
    const stream = ctx.modelRegistry.stream(model,{
        messages:[{role:"user",content:"direct",timestamp:0}],
        tools:[
            {name:"ordinary",description:"An ordinary tool",parameters},
            {name:"constrained",description:"A constrained tool",parameters,
                constrainedSampling:{type:"json_schema",strict:"prefer"}}
        ]
    });
    for await (const event of stream) {
        if (event.type !== "text_end") continue;
        if (event.contentSignature !== undefined) throw Error("unexpected Responses event signature");
        const signature = JSON.parse(event.partial.content[event.contentIndex].textSignature);
        writeFileSync("direct-text-signature", signature.id);
    }
    const result = await stream.result();
    if (result.stopReason !== "stop") throw Error(result.errorMessage);
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "cloudflare-ai-gateway",
            "--model",
            "gpt-5.6-sol",
            "-e",
            "strict.ts",
        ])
        .env("CLOUDFLARE_API_KEY", "fixture")
        .env("CLOUDFLARE_ACCOUNT_ID", "fixture-account")
        .env("CLOUDFLARE_GATEWAY_ID", "fixture-gateway")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data-binary = "))
        .map(|data| json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        fs::read_to_string(fixture.0.join("direct-text-signature")).unwrap(),
        "message"
    );
    assert_eq!(requests[0]["tools"].len(), 2);
    let ordinary = &requests[0]["tools"][0];
    assert_eq!(ordinary["name"], "ordinary");
    assert_eq!(ordinary["strict"], false);
    assert!(!ordinary["parameters"].has_key("additionalProperties"));
    let constrained = &requests[0]["tools"][1];
    assert_eq!(constrained["name"], "constrained");
    assert_eq!(constrained["strict"], true);
    assert!(!constrained.has_key("constrainedSampling"));
    assert_eq!(constrained["parameters"]["additionalProperties"], false);
    assert_eq!(
        constrained["parameters"]["required"],
        json::array!["value", "offset"]
    );
    assert_eq!(
        constrained["parameters"]["properties"]["offset"]["anyOf"][1]["type"],
        "null"
    );
}

#[test]
fn cloudflare_routes_merge_credential_fields_and_send_the_provider_auth_header() {
    let f = Fixture::new(
        "cloudflare-routing",
        r#"#!/bin/sh
cat > request
for url do :; done
echo "$url" > endpoint
case "$url" in
  */chat/completions) printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}' ;;
  */v1/messages\?beta=true)
      printf '%s\n' \
          'event: message_start' 'data: {"type":"message_start","message":{"type":"message","role":"assistant"}}' '' \
          'event: content_block_start' 'data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}' '' \
          'event: content_block_delta' 'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}' '' \
          'event: content_block_stop' 'data: {"type":"content_block_stop","index":0}' '' \
          'event: message_delta' 'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}' '' \
          'event: message_stop' 'data: {"type":"message_stop"}' '' ;;
  */responses) printf 'data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg","type":"message","content":[{"type":"output_text","text":"ok"}]}}\n\ndata: {"type":"response.completed","response":{"status":"completed"}}\n\n' ;;
  *) exit 1 ;;
esac
"#,
    );
    fs::write(f.0.join("auth.json"), r#"{"cloudflare-workers-ai":{"type":"api_key","env":{"CLOUDFLARE_ACCOUNT_ID":"worker-account"}},"cloudflare-ai-gateway":{"type":"api_key","key":"gateway-fixture","env":{"CLOUDFLARE_ACCOUNT_ID":"stored-account"}}}"#).unwrap();
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_typo"));
    command
        .env("PI_CODING_AGENT_DIR", &f.0)
        .env("CLOUDFLARE_API_KEY", "ambient-key")
        .env("CLOUDFLARE_ACCOUNT_ID", "ambient-account")
        .env_remove("CLOUDFLARE_GATEWAY_ID")
        .args(["--list-models", "cloudflare"]);
    let listed = command.output().unwrap();
    assert!(settled(&listed));
    let table = String::from_utf8(listed.stdout).unwrap();
    assert!(table.contains("cloudflare-workers-ai"));
    assert!(!table.contains("cloudflare-ai-gateway"));

    for (provider, model, path) in [
        (
            "cloudflare-workers-ai",
            "@cf/deepseek-ai/deepseek-v4-flash-0731",
            "https://api.cloudflare.com/client/v4/accounts/worker-account/ai/v1/chat/completions",
        ),
        (
            "cloudflare-ai-gateway",
            "workers-ai/@cf/deepseek-ai/deepseek-v4-flash-0731",
            "https://gateway.ai.cloudflare.com/v1/stored-account/staging/compat/chat/completions",
        ),
        (
            "cloudflare-ai-gateway",
            "claude-fable-5",
            "https://gateway.ai.cloudflare.com/v1/stored-account/staging/anthropic/v1/messages?beta=true",
        ),
        (
            "cloudflare-ai-gateway",
            "gpt-4.1",
            "https://gateway.ai.cloudflare.com/v1/stored-account/staging/openai/responses",
        ),
    ] {
        let out = f
            .command()
            .args(["--provider", provider, "--model", model])
            .env("CLOUDFLARE_API_KEY", "ambient-key")
            .env("CLOUDFLARE_ACCOUNT_ID", "ambient-account")
            .env("CLOUDFLARE_GATEWAY_ID", "staging")
            .output()
            .unwrap();
        assert!(
            settled(&out),
            "{model}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            fs::read_to_string(f.0.join("endpoint")).unwrap().trim(),
            path
        );
        let request = fs::read_to_string(f.0.join("request"))
            .unwrap()
            .to_lowercase();
        if provider == "cloudflare-ai-gateway" {
            assert!(request.contains("cf-aig-authorization: bearer gateway-fixture"));
            assert!(
                !request.contains("header = \"authorization:") && !request.contains("x-api-key:")
            );
        } else {
            assert!(request.contains("authorization: bearer ambient-key"));
            assert!(!request.contains("cf-aig-authorization:"));
        }
    }
}

#[test]
fn chat_completions_streams_and_replays_grammar_tools() {
    let fixture = Fixture::new(
        "chat-grammar",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
req = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
def event(delta, reason=None):
    print("data: " + json.dumps({"choices": [{"delta": delta, "finish_reason": reason}]}))
    print()
parts = ['text("grammar ran");\n', '// "quote" and \\']
source = "".join(parts)
grammar = pathlib.Path("grammar").exists()
definition = next(tool for tool in req["tools"] if (tool.get("custom") or tool["function"])["name"] == "codemode")
if grammar:
    assert set(definition) == {"type", "custom"}
    assert definition["type"] == "custom"
    fmt = definition["custom"]["format"]
    assert fmt["type"] == "grammar" and fmt["grammar"]["syntax"] == "lark"
    assert "start: options_source | plain_source" in fmt["grammar"]["definition"]
else:
    assert set(definition) == {"type", "function"}
    assert definition["type"] == "function"
    assert definition["function"]["parameters"]["required"] == ["code"]
if req["messages"][-1]["role"] == "user":
    if grammar:
        event({"tool_calls": [{"index": 0, "id": "c1", "type": "custom",
                              "custom": {"name": "codemode", "input": parts[0]}}]})
        event({"tool_calls": [{"id": "c1", "custom": {"input": parts[1]}}]})
    else:
        event({"tool_calls": [{"index": 0, "id": "c1", "type": "function",
                              "function": {"name": "codemode", "arguments": json.dumps({"code": source})}}]})
    event({}, "tool_calls")
else:
    result = req["messages"][-1]
    assert result["role"] == "tool" and result["tool_call_id"] == "c1" and "grammar ran" in result["content"]
    call, = req["messages"][-2]["tool_calls"]
    if grammar:
        assert call == {"type": "custom", "id": "c1", "custom": {"name": "codemode", "input": source}}
    else:
        assert call["type"] == "function" and call["id"] == "c1" and call["function"]["name"] == "codemode"
        assert json.loads(call["function"]["arguments"]) == {"code": source}
    event({"content": "finished"}, "stop")
print("data: [DONE]\n")
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("context.ts"),
        r#"
export default pi => {
    pi.on("context_with_system", ({messages}) => ({messages}));
};
"#,
    )
    .unwrap();
    for (grammar, context_hook) in [(false, false), (true, false), (true, true)] {
        if grammar {
            fs::write(fixture.0.join("grammar"), []).unwrap();
        }
        let model = json::object! {id:"m",compat:{supportsOpenAIGrammarTools:grammar}};
        let config = json::object! {
            providers: {
                local: {
                    api:"openai-completions",
                    baseUrl:"http://localhost:8000/v1",
                    apiKey:"fixture",
                    models:json::array![model]
                }
            }
        };
        fs::write(fixture.0.join("models.json"), config.dump()).unwrap();
        let mut command = fixture.command();
        command.args(["--provider", "local", "--model", "m", "--tools", "codemode"]);
        if context_hook {
            command.args(["-e", "context.ts"]);
        }
        let output = command.output().unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let events: Vec<_> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|row| json::parse(row).unwrap())
            .collect();
        let updates: Vec<_> = events
            .iter()
            .map(|event| &event["assistantMessageEvent"])
            .filter(|event| !event.is_null())
            .collect();
        let deltas: String = updates
            .iter()
            .filter(|event| event["type"] == "toolcall_delta")
            .map(|event| event["delta"].as_str().unwrap())
            .collect();
        let end = updates
            .iter()
            .find(|event| event["type"] == "toolcall_end")
            .unwrap();
        assert_eq!(end["toolCall"]["id"], "c1");
        assert_eq!(end["toolCall"]["name"], "codemode");
        assert_eq!(
            end["toolCall"]["arguments"]["code"],
            "text(\"grammar ran\");\n// \"quote\" and \\"
        );
        assert_eq!(json::parse(&deltas).unwrap(), end["toolCall"]["arguments"]);
    }
}

#[test]
fn codemode_reports_nested_calls_and_keeps_completed_file_writes_on_failure() {
    let fixture = Fixture::new(
        "codemode-updates",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
req = json.loads(json.loads(next(l[14:] for l in config.splitlines() if l.startswith("data-binary = "))))
message = {"role": "assistant", "content": "done"}
if req["messages"][-1]["role"] == "user":
    code = 'await tools.write({path:"saved",content:"A".repeat(400)}); await tools.read({path:"missing"});'
    message.update(content=None, tool_calls=[{"type":"function", "id":"c1", "function":{"name":"codemode","arguments":json.dumps({"code":code})}}])
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta": message, "finish_reason": "tool_calls" if message.get("tool_calls") else "stop"}]}) + "\n")
"#,
    );
    fixture.enable_node();
    let out = fixture
        .command()
        .args(["--tools", "codemode,read,write"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let progress: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_update")
        .collect();
    assert_eq!(progress.len(), 4);
    let statuses: Vec<_> = progress
        .iter()
        .map(|e| {
            assert_eq!(e["toolCallId"], "c1");
            assert_eq!(e["toolName"], "codemode");
            assert!(e["args"]["code"].as_str().unwrap().contains("tools.write"));
            let record = e["partialResult"]["details"]["calls"]
                .members()
                .last()
                .unwrap();
            (record["name"].to_string(), record["status"].to_string())
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ("write".into(), "running".into()),
            ("write".into(), "ok".into()),
            ("read".into(), "running".into()),
            ("read".into(), "error".into())
        ]
    );
    let calls = &progress[3]["partialResult"]["details"]["calls"];
    let preview = calls[0]["args"].as_str().unwrap();
    assert_eq!(preview.len(), 200);
    assert!(preview.ends_with("..."));
    assert!(calls[1]["error"].is_string());
    let nested: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_end" && e["parentToolCallId"] == "c1")
        .map(|e| {
            (
                e["toolCallId"].as_str().unwrap(),
                e["isError"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(nested, [("c1/1", false), ("c1/2", true)]);
    let end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolCallId"] == "c1")
        .unwrap();
    assert_eq!(end["result"]["details"]["calls"], *calls);
    assert_eq!(end["isError"], true);
    assert!(end["result"]["content"].members().any(|p| {
        p["text"]
            .as_str()
            .is_some_and(|s| s.contains("write (ok), read (error)"))
    }));
    assert_eq!(
        fs::read_to_string(fixture.0.join("saved")).unwrap(),
        "A".repeat(400)
    );
}

#[test]
fn codemode_image_generation_uses_catalog_routing_and_records_nested_usage() {
    let fixture = Fixture::new(
        "codemode-images",
        include_str!("fixtures/codemode_images.py"),
    );
    fixture.enable_node();
    let out = fixture
        .command()
        .args(["--tools", "codemode"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end")
        .unwrap();
    let hidden = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolCallId"] == "hidden")
        .unwrap();
    assert!(hidden["result"]["content"].members().any(|b| {
        b["text"]
            .as_str()
            .is_some_and(|t| t.contains("1 image that the script did not show"))
    }));
    assert_eq!(end["isError"], false, "{end}");
    let result = &end["result"];
    assert!(
        result["content"]
            .members()
            .any(|b| b["type"] == "image" && b["mimeType"] == "image/png")
    );
    assert!(
        result["content"]
            .members()
            .any(|b| b["text"] == "image provider unavailable")
    );
    let calls = &result["details"]["calls"];
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2]["id"], "script/models.generateImages/3");
    assert_eq!(calls[2]["status"], "error");
    let usage = &result["usage"];
    assert_eq!(usage["input"], 24);
    assert_eq!(usage["cacheWrite"], 6);
    assert_eq!(usage["cacheRead"], 10);
    assert_eq!(usage["output"], 4);
    assert_eq!(usage["totalTokens"], 44);
    let message = events
        .iter()
        .find(|e| e["type"] == "message_end" && e["message"]["role"] == "toolResult")
        .unwrap();
    assert_eq!(message["message"]["usage"], *usage);
}

#[test]
fn codemode_classifies_questions_and_keeps_usage_for_malformed_answers() {
    let fixture = Fixture::new(
        "codemode-classifier",
        include_str!("fixtures/codemode_classifier.py"),
    );
    fixture.enable_node();
    let output = fixture
        .command()
        .args(["--tools", "codemode"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let end = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .find(|e| e["type"] == "tool_execution_end")
        .unwrap();
    assert_eq!(end["isError"], false, "{end}");
    let r = &end["result"];
    assert!(
        r["content"]
            .members()
            .any(|b| b["text"] == "System One API did not return an answer for s"),
        "{end}"
    );
    assert_eq!(r["details"]["calls"][1]["id"], "script/models.classify/2");
    assert_eq!(r["details"]["calls"][1]["status"], "error");
    assert_eq!(r["usage"]["totalTokens"], 26);
}

#[test]
fn extension_packages_run_pi_typescript_tools_and_stream_updates() {
    let fixture = Fixture::new(
        "extension-tools",
        include_str!("fixtures/extension_tools.py"),
    );
    fixture.enable_node();
    let extensions = fixture.0.join("extensions");
    let package = extensions.join("example");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"pi":{"extensions":["greet.ts","count.ts"]}}"#,
    )
    .unwrap();
    fs::write(package.join("greet.ts"), include_str!("reference/hello.ts")).unwrap();
    let count = r#"import {Type} from "typebox";
export default function(pi){
    let sum:number=0;
    pi.registerTool({name:"count", description:"Add a number", executionMode:"sequential", promptSnippet:"Add  to\n the sum", promptGuidelines:[" Supply a number. ","Supply a number."], parameters:Type.Object({n:Type.Integer()}),
        async execute(id, {n}, signal, update, ctx){
            if(typeof n!=="number" || ctx.cwd!==process.cwd() || signal.aborted) throw Error("Invalid invocation");
            if (!Array.isArray(ctx.scopedModels) || ctx.scopedModels.length) throw Error("Expected an empty model scope");
            const theme = ctx.ui.setTheme("light");
            if(theme.success || theme.error!=="UI not available" || ctx.ui.getToolsExpanded()) throw Error("wrong noninteractive UI");
            if(await ctx.ui.custom(()=>{throw Error("unexpected component")}) !== undefined) throw Error("unexpected custom result");
            console.log("extension output");
            sum+=n;
            update({content:[{type:"text",text:"working"}],details:{id}});
            return {content:[{type:"text",text:String(sum)}],details:{sum}};
        }});
}"#;
    fs::write(package.join("count.ts"), count).unwrap();
    fs::write(package.join("index.ts"), count.replace("count", "ignored")).unwrap();
    let untrusted = fixture.0.join(".pi/extensions");
    fs::create_dir_all(&untrusted).unwrap();
    fs::write(
        untrusted.join("untrusted.ts"),
        count.replace("count", "untrusted"),
    )
    .unwrap();
    let out = fixture.command().output().unwrap();
    let events: Vec<_> = String::from_utf8(out.stdout.clone())
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let updates: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_update")
        .map(|e| e["partialResult"]["details"]["id"].clone())
        .collect();
    assert_eq!(updates, ["1", "2"]);
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "tool_execution_end"
                && e["result"]["details"]["greeted"] == "Rust")
    );
}

#[test]
fn explicitly_loaded_extension_tools_respect_model_and_script_exposure() {
    let fixture = Fixture::new(
        "extension-exposure",
        r#"#!/usr/bin/env python3
import sys,json
line = next(l for l in sys.stdin if l.startswith("data-binary = "))
req = json.loads(json.loads(line[14:]))
assert {t["function"]["name"] for t in req["tools"]} == {"codemode","visible"}
msg={"role":"assistant"}
prior=[m for m in req["messages"] if m["role"]=="tool"]
if not prior:
    code='if (ALL_TOOLS.some(t => t.name === "visible")) throw Error("unexpected tool"); text(await tools.guest({}));'
    msg["tool_calls"]=[{"id":"script","type":"function","function":{"name":"codemode","arguments":json.dumps({"code":code})}}]
else:
    assert prior[0]["content"].endswith("Output:\n\nextension result"), prior
    msg["content"]="done"
for index, call in enumerate(msg.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("custom.ts"),
        r#"
export default pi => {
    for (const [name,exposure] of [["guest","codemode"],["visible","model-only"]]) {
        pi.registerTool({name,exposure,description:name,parameters:{type:"object",properties:{}},
            async execute(id,args,signal,update,ctx){
                if (ctx.mode!=="json" || ctx.isIdle() || ctx.hasUI || !ctx.sessionManager.getSessionId()
                    || !ctx.getSystemPrompt() || ctx.signal !== signal) throw Error("missing nested context");
                return {content:[{type:"text",text:"extension result"}]};
            }});
    }
};
"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args([
            "-ne",
            "-e",
            "custom.ts",
            "-e",
            "builtin:codemode",
            "--tools",
            "codemode,visible,guest",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let end = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolName"] == "codemode")
        .unwrap();
    assert_eq!(end["result"]["details"]["calls"][0]["name"], "guest");
    assert_eq!(end["result"]["details"]["calls"][0]["status"], "ok");
}

#[test]
fn extension_hooks_control_direct_and_nested_tools_and_terminate_a_turn() {
    let fixture = Fixture::new(
        "extension-hooks",
        include_str!("fixtures/extension_hooks.py"),
    );
    fixture.enable_node();
    fs::write(fixture.0.join("hooks.ts"),r#"
import {isToolCallEventType,isBashToolResult} from "@earendil-works/pi-coding-agent";
export default pi => {
  pi.on("tool_call", (event, ctx) => {
    if (!ctx.model || ctx.cwd!==process.cwd() || ctx.isIdle() || !ctx.sessionManager.getLeafEntry()) throw Error("missing context");
    if(isToolCallEventType("write",event)){
      if(event.input.path==="throw") throw Error("handler exception");
      if(event.input.path==="finish") return {block:true,terminate:true};
      if(event.input.path==="protected") return {block:true,reason:"protected file"};
      event.input.content="modified";
    }
  });
  pi.on("tool_result", event=>{
    if(event.toolName==="write") throw Error("result handler exception");
  });
  pi.on("tool_result", event=>{
    if(event.toolName==="read" && event.isError) return {isError:false,content:[{type:"text",text:"recovered"}]};
    if(isBashToolResult(event)){
      if(event.parentToolCallId!=="nested" || event.toolCallId!=="nested/1" || event.structuredContent.output!=="value") return;
      return {content:[{type:"text",text:"replacement"}]};
    }
    if(event.toolName==="write") return {content:[{type:"text",text:"first"}],details:{first:true}};
  });
  pi.on("tool_result",event=>{
    if(event.toolName==="write" && event.details.first && event.content[0].text==="first")
      return {content:[{type:"text",text:"changed by hooks"}]};
  });
};"#).unwrap();
    let out = fixture
        .command()
        .args(["-e", "hooks.ts", "--tools", "read,write,bash,codemode"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("allowed")).unwrap(),
        "modified"
    );
    for path in ["protected", "finish", "ignored", "throw"] {
        assert!(!fixture.0.join(path).exists());
    }
    let events: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let ends: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_end" && !e.has_key("parentToolCallId"))
        .collect();
    assert_eq!(ends.len(), 7);
    let end = |id: &str| *ends.iter().find(|e| e["toolCallId"] == id).unwrap();
    assert_eq!(end("bad")["isError"], true);
    assert_eq!(end("ok")["result"]["details"]["first"], true);
    assert_eq!(end("readfail")["isError"], false);
    assert_eq!(end("exception")["isError"], true);
    assert_eq!(end("last")["result"]["terminate"], true);
    let nested = events
        .iter()
        .find(|e| e["type"] == "tool_execution_end" && e["toolCallId"] == "nested/1")
        .unwrap();
    assert_eq!(nested["parentToolCallId"], "nested");
    assert_eq!(nested["result"]["content"][0]["text"], "replacement");
    assert_eq!(events.last().unwrap()["type"], "agent_settled");
}

#[test]
fn output_limited_tool_batch_is_reported_without_executing_even_complete_arguments() {
    let fixture = Fixture::new(
        "truncated-tool-batch",
        r#"#!/usr/bin/env python3
import json,sys
body=json.loads(json.loads(next(l for l in sys.stdin if l.startswith("data-binary = "))[14:]))
prior=[m for m in body["messages"] if m["role"]=="tool"]
if not prior:
    msg={"role":"assistant","tool_calls":[{"id":str(i),"function":{"name":"write","arguments":args}} for i,args in enumerate(['{"path":"complete","content":"must not run"}','{"path":"partial"'])]}
    reason="length"
else:
    assert len(prior)==2 and all('output token limit' in m["content"] for m in prior), prior
    msg={"role":"assistant","content":"retry with complete arguments"}; reason="stop"
for index, call in enumerate(msg.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta":msg,"finish_reason":reason}]}) + "\n")
"#,
    );
    let out = fixture.command().output().unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!fixture.0.join("complete").exists() && !fixture.0.join("partial").exists());
    let events: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    let ends: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool_execution_end")
        .collect();
    assert_eq!(ends.len(), 2);
    assert!(ends.iter().all(|e| e["isError"] == true));
}

#[test]
fn single_shot_extension_commands_run_without_credentials_or_assistant_output() {
    let f = Fixture::new(
        "command-single-shot",
        "#!/bin/sh\ntouch provider-called\nexit 1\n",
    );
    f.enable_node();
    fs::write(f.0.join("inspect.ts"), r#"
import {writeFileSync} from "node:fs";
export default pi => pi.registerCommand("inspect", {handler:async (args,ctx)=>{
    await ctx.waitForIdle();
    writeFileSync(ctx.mode, JSON.stringify([args,ctx.hasUI,ctx.isIdle(),ctx.sessionManager.getSessionId(),await ctx.ui.confirm("Title","Continue?")]));
}});
"#).unwrap();
    for (mode, flags) in [("print", vec!["-p"]), ("json", vec!["--mode", "json"])] {
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .env_clear()
            .env("HOME", &f.0)
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
            .current_dir(&f.0)
            .args(flags)
            .args([
                "--session-id",
                "command-test",
                "--no-session",
                "-e",
                "inspect.ts",
                "/inspect one two",
            ])
            .output()
            .unwrap();
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            fs::read_to_string(f.0.join(mode)).unwrap(),
            r#"["one two",false,true,"command-test",false]"#
        );
        if mode == "json" {
            let event = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
            assert_eq!(event["type"], "session");
            assert_eq!(event["id"], "command-test");
        } else {
            assert!(out.stdout.is_empty());
        }
    }
    assert!(!f.0.join("provider-called").exists());
}

#[test]
fn pi_sdk_exports_parse_skill_block_and_copy_to_clipboard() {
    let f = Fixture::new(
        "sdk-exports",
        "#!/bin/sh\ntouch provider-called\nexit 1\n",
    );
    f.enable_node();
    fs::write(f.0.join("sdk.ts"), r#"
import {writeFileSync} from "node:fs";
import {theme,parseSkillBlock,copyToClipboard,UserMessageComponent,SkillInvocationMessageComponent} from "@earendil-works/pi-coding-agent";
const plain=lines=>lines.map(line=>line.replace(/\x1b\[[0-9;]*m/g,"").trimEnd());
const block='<skill name="demo" location="/skills/demo/SKILL.md">\nReferences are relative to /skills/demo.\n\nFirst line of body.\nSecond line of body.\n</skill>';
const [open]=theme.fg("userMessageText","\x00").split("\x00");
export default async pi=>{
    pi.registerCommand("verify",{handler:()=>{}});
    writeFileSync("sdk-exports",JSON.stringify({
        withMessage:parseSkillBlock(block+"\n\nuse it well"),
        withoutMessage:parseSkillBlock(block),
        plain:parseSkillBlock("just plain text"),
        clipboard:process.platform==="linux"?await copyToClipboard("x").then(()=>"copied",error=>error.message):typeof copyToClipboard,
        emptyUserMessage:new UserMessageComponent("  ").render(40),
        colorAfterCode:open.length>0&&new UserMessageComponent("`a` b").render(40)[1].includes("\x1b[39m"+open+" b"),
        userMessage:plain(new UserMessageComponent("fix the **date** parser").render(40)),
        skillCollapsed:plain(new SkillInvocationMessageComponent(parseSkillBlock(block)).render(40))[1].startsWith(" [skill] demo ("),
        skillExpanded:(()=>{const c=new SkillInvocationMessageComponent(parseSkillBlock(block));c.setExpanded(true);return plain(c.render(60));})()
    }));
};
"#).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &f.0)
        .env("PI_CODING_AGENT_DIR", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .current_dir(&f.0)
        .args([
            "-p",
            "--session-id",
            "sdk-exports",
            "--no-session",
            "-e",
            "sdk.ts",
            "/verify",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!f.0.join("provider-called").exists());
    let mut result =
        json::parse(&fs::read_to_string(f.0.join("sdk-exports")).unwrap()).unwrap();
    let user_message = result.remove("userMessage");
    let skill_collapsed = result.remove("skillCollapsed");
    let skill_expanded = result.remove("skillExpanded");
    // With no display variables set, Linux has no clipboard command to try. On other
    // platforms a real copy would overwrite the clipboard of whoever runs the tests.
    assert_eq!(
        result.remove("clipboard"),
        if cfg!(target_os = "linux") {
            "Clipboard unavailable"
        } else {
            "function"
        }
    );
    assert_eq!(user_message, json::array!["", " fix the date parser", ""]);
    assert_eq!(skill_collapsed, true);
    assert_eq!(
        skill_expanded,
        json::array![
            "",
            " [skill]",
            " demo",
            "",
            " References are relative to /skills/demo.",
            "",
            " First line of body.",
            " Second line of body.",
            ""
        ]
    );
    assert_eq!(
        result,
        json::parse(
            r#"{"withMessage":{"name":"demo","location":"/skills/demo/SKILL.md","content":"References are relative to /skills/demo.\n\nFirst line of body.\nSecond line of body.","userMessage":"use it well"},"withoutMessage":{"name":"demo","location":"/skills/demo/SKILL.md","content":"References are relative to /skills/demo.\n\nFirst line of body.\nSecond line of body."},"plain":null,"emptyUserMessage":[],"colorAfterCode":true}"#
        )
        .unwrap()
    );
}

#[cfg(unix)]
#[test]
fn extension_append_entry_after_handler_returned_is_persisted() {
    // Pi's `appendEntry` writes at any time. The `@honcho-ai/pi-honcho` extension
    // calls it after a fetch that its `session_start` handler does not await.
    let f = Fixture::new("late-entry", "#!/bin/sh\ntouch provider-called\nexit 1\n");
    f.enable_node();
    fs::write(
        f.0.join("saved.jsonl"),
        r#"{"type":"session","version":3,"id":"late"}
{"type":"message","id":"u1","parentId":null,"timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":"hello"}}
{"type":"message","id":"a1","parentId":"u1","timestamp":"2026-01-01T00:00:01Z","message":{"role":"assistant","content":[],"model":"fixture","provider":"local"}}
"#,
    )
    .unwrap();
    // No `session_shutdown` listener: the queued entry must still reach the file
    // before the process exits.
    // No `session_shutdown` listener: the entry left waiting while nothing runs
    // must still reach the file before the process exits.
    fs::write(
        f.0.join("late.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi=>{
    let releaseLive, releaseIdle;
    const live=new Promise(resolve=>releaseLive=resolve);
    const idle=new Promise(resolve=>releaseIdle=resolve);
    pi.on("session_start",(_event,ctx)=>{
        const out={};
        try{pi.appendEntry("late-check",{when:"inside handler"});out.inside="ok";}catch(e){out.inside="threw: "+e.message;}
        // Both continuations run in this handler's context after it returned.
        live.then(()=>{
            try{
                out.returned=pi.appendEntry("late-check",{when:"after handler returned"})===undefined;
                out.after="ok";
                const last=ctx.sessionManager.getEntries().at(-1);
                out.view={customType:last.customType,data:last.data,leaf:ctx.sessionManager.getLeafId()===last.id,id:last.id};
            }catch(e){out.after="threw: "+e.message;}
            writeFileSync("late-result",JSON.stringify(out));
        });
        // After /wait has sent its result, so nothing is running, but in the same turn of the event
        // loop: with setImmediate, Node could handle the shutdown request first.
        idle.then(async()=>{for(let i=0;i<100;i++)await null;pi.appendEntry("late-check",{when:"idle"});});
    });
    pi.registerCommand("wait",{handler:async(_args,ctx)=>{
        releaseLive();
        await new Promise(resolve=>setImmediate(resolve));
        // Written through this running command: its view already has it.
        writeFileSync("wait-view",JSON.stringify(ctx.sessionManager.getEntries().some(e=>e.data?.when==="after handler returned")));
        pi.appendEntry("late-check",{when:"after wait"});
        releaseIdle();
    }});
};
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .current_dir(&f.0)
        .args(["-p", "-e", "late.ts", "--session", "saved.jsonl", "/wait"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains("Extension error"), "{stderr}");
    assert!(!f.0.join("provider-called").exists());
    let result = json::parse(&fs::read_to_string(f.0.join("late-result")).unwrap()).unwrap();
    assert_eq!(result["inside"], "ok");
    assert_eq!(result["after"], "ok");
    assert_eq!(result["returned"], true);
    assert_eq!(result["view"]["customType"], "late-check");
    assert_eq!(
        result["view"]["data"],
        json::parse(r#"{"when":"after handler returned"}"#).unwrap()
    );
    assert_eq!(result["view"]["leaf"], true);
    let lines: Vec<_> = fs::read_to_string(f.0.join("saved.jsonl"))
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let custom: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry["customType"] == "late-check")
        .collect();
    assert_eq!(fs::read_to_string(f.0.join("wait-view")).unwrap(), "true");
    assert_eq!(custom.len(), 4, "{lines:?}");
    let (inside_at, inside) = custom[0];
    let (late_at, late) = custom[1];
    assert_eq!(custom[2].1["data"]["when"], "after wait");
    // Left waiting with nothing running; written by the shutdown request.
    let (idle_at, idle) = custom[3];
    assert_eq!(idle["data"]["when"], "idle");
    assert_eq!(idle["parentId"], lines[idle_at - 1]["id"]);
    assert_eq!(inside["data"]["when"], "inside handler");
    assert_eq!(late["type"], "custom");
    assert_eq!(late["data"]["when"], "after handler returned");
    assert_eq!(late["id"], result["view"]["id"]);
    assert!(inside_at < late_at);
    // The late entry extends the branch from the entry written just before it.
    assert!(late["parentId"].is_string());
    assert_eq!(late["parentId"], lines[late_at - 1]["id"]);
}

#[test]
fn extension_reads_session_tree_and_edited_branch_projection() {
    let f = Fixture::new("command-tree", "#!/bin/sh\nexit 1\n");
    f.enable_node();
    fs::write(f.0.join("saved.jsonl"),r#"{"type":"session","version":3,"id":"tree"}
{"type":"message","id":"root","parentId":null,"message":{"role":"user","content":"question"}}
{"type":"message","id":"older","parentId":"root","timestamp":"2025-02-01","message":{"role":"assistant","content":[]}}
{"type":"message","id":"active","parentId":"root","timestamp":"2025-01-01","message":{"role":"assistant","content":[],"model":"fixture","provider":"local"}}
{"type":"label","id":"mark","parentId":"active","targetId":"older","timestamp":"2025-03-01","label":"bookmark"}
{"type":"context_edit","id":"edit","parentId":"mark","targetId":"active","replacement":{"content":"revised"}}
"#).unwrap();
    fs::write(
        f.0.join("inspect.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.registerCommand("inspect", {handler:(args,{sessionManager:s})=>{
    const tree=s.getTree();
    const projection=s.buildSessionProjection();
    writeFileSync("inspection",JSON.stringify({
        children:tree[0].children.map(n=>[n.entry.id,n.label,n.labelTimestamp]),
        label:s.getLabel("older"),
        context:s.buildContextEntries().filter(e=>e.type!=="thinking_level_change").map(e=>e.id),
        projected:projection.entries.filter(e=>e.sourceEntry.type!=="thinking_level_change").map(e=>[e.sourceEntry.id,e.messages.length]),
        model:projection.model,
        answer:projection.messages.at(-1).content[0].text
    }));
}});
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .current_dir(&f.0)
        .args([
            "-p",
            "-e",
            "inspect.ts",
            "--session",
            "saved.jsonl",
            "/inspect",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"revised\n");
    let result = json::parse(&fs::read_to_string(f.0.join("inspection")).unwrap()).unwrap();
    assert_eq!(result,json::parse(r#"{"children":[["active",null,null],["older","bookmark","2025-03-01"]],"label":"bookmark","context":["root","active","mark","edit"],"projected":[["root",1],["active",1],["mark",0],["edit",0]],"model":{"provider":"local","modelId":"fixture"},"answer":"revised"}"#).unwrap());
}

#[test]
fn extension_label_and_custom_entries_update_live_projection_and_persist() {
    let f = Fixture::new("command-labels", "#!/bin/sh\nexit 1\n");
    f.enable_node();
    fs::write(
        f.0.join("saved.jsonl"),
        r#"{"type":"session","version":3,"id":"labels"}
{"type":"message","id":"u1","parentId":null,"timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":"hello"}}
{"type":"message","id":"a1","parentId":"u1","timestamp":"2026-01-01T00:00:01Z","message":{"role":"assistant","content":[],"model":"fixture","provider":"local"}}
"#,
    )
    .unwrap();
    fs::write(
        f.0.join("labels.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi=>{
    const find=(nodes,id)=>{
        for(const node of nodes){
            if(node.entry.id===id)return node;
            const found=find(node.children,id);
            if(found)return found;
        }
    };
    pi.registerCommand("probe",{handler:async(_,{sessionManager:s})=>{
        const out={};
        const root=()=>find(s.getTree(),"u1");
        out.initial=s.getLabel("u1")===undefined;
        pi.setLabel("u1","checkpoint");
        const set=s.getEntries().at(-1);
        out.set={label:s.getLabel("u1"),type:set.type,own:Object.hasOwn(set,"label"),
            entryLabel:set.label,tree:root().label,timestamp:root().labelTimestamp===set.timestamp};
        pi.setLabel("u1",undefined);
        const clear=s.getEntries().at(-1);
        out.clear={label:s.getLabel("u1")===undefined,own:Object.hasOwn(clear,"label"),entryLabel:clear.label,
            tree:root().label===undefined};
        for(const label of ["first","second","third"])pi.setLabel("u1",label);
        const last=s.getEntries().at(-1);
        out.last={label:s.getLabel("u1"),tree:root().label,
            timestamp:root().labelTimestamp===last.timestamp,
            labels:s.getEntries().filter(e=>e.type==="label"&&e.targetId==="u1").map(e=>e.label??null)};
        pi.setLabel("a1","response");
        out.tree={root:root().label,response:find(s.getTree(),"a1").label};
        pi.appendEntry("my_data",{foo:"bar"});
        const custom=s.getEntries().at(-1);
        const customLeaf=s.getLeafId();
        pi.setLabel(custom.id,"saved");
        const projection=s.buildSessionProjection();
        const context=s.buildSessionContext();
        out.custom={type:custom.type,customType:custom.customType,data:custom.data,
            parentId:custom.parentId,parentType:s.getEntry(custom.parentId).type,leaf:customLeaf,branch:s.getBranch().map(e=>e.type==="message"?e.id:e.type),
            tree:!!find(s.getTree(),custom.id),entry:s.getEntry(custom.id).id};
        out.context={keys:Object.keys(context).sort(),messages:context.messages.map(m=>m.role),
            projectionMessages:projection.messages.map(m=>m.role),
            contextTypes:s.buildContextEntries().map(e=>e.type),
            projectionIds:projection.entries.map(e=>e.sourceEntry.id),
            customMessages:projection.entries.find(e=>e.sourceEntry.id===custom.id).messages.length,
            label:s.getLabel(custom.id)};
        try{pi.setLabel("non-existent","x");out.missing="no error";}catch(error){out.missing=error.message;}
        await new Promise(resolve=>setTimeout(resolve,100));
        writeFileSync("inspection",JSON.stringify(out));
    }});
    const treeLabels=nodes=>nodes.flatMap(node=>[
        ...(node.label?[[node.entry.id,node.label]]:[]),...treeLabels(node.children)]);
    pi.registerCommand("reopen",{handler:(_,{sessionManager:s})=>{
        const custom=s.getEntries().find(e=>e.type==="custom");
        writeFileSync("reopened",JSON.stringify({
            labels:[s.getLabel("u1"),s.getLabel("a1"),s.getLabel(custom.id)],
            custom,
            tree:treeLabels(s.getTree()),
            context:s.buildSessionContext().messages.map(m=>m.role)
        }));
    }});
};
"#,
    )
    .unwrap();
    let run = |command: &str, output: &str| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .env_clear()
            .env("HOME", &f.0)
            .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
            .current_dir(&f.0)
            .args([
                "-p",
                "-e",
                "labels.ts",
                "--session",
                "saved.jsonl",
                command,
            ])
            .output()
            .unwrap_or_else(|error| panic!("{output}: {error}"))
    };
    let first = run("/probe", "inspection");
    assert!(
        settled(&first),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let result = json::parse(&fs::read_to_string(f.0.join("inspection")).unwrap()).unwrap();
    assert_eq!(result["initial"], true);
    assert_eq!(
        result["set"],
        json::parse(r#"{"label":"checkpoint","type":"label","own":true,"entryLabel":"checkpoint","tree":"checkpoint","timestamp":true}"#).unwrap()
    );
    assert_eq!(
        result["clear"],
        json::parse(r#"{"label":true,"own":true,"tree":true}"#).unwrap()
    );
    assert_eq!(
        result["last"],
        json::parse(r#"{"label":"third","tree":"third","timestamp":true,"labels":["checkpoint",null,"first","second","third"]}"#).unwrap()
    );
    assert_eq!(
        result["tree"],
        json::parse(r#"{"root":"third","response":"response"}"#).unwrap()
    );
    assert_eq!(result["custom"]["type"], "custom");
    assert_eq!(result["custom"]["customType"], "my_data");
    assert_eq!(result["custom"]["data"], json::parse(r#"{"foo":"bar"}"#).unwrap());
    assert_eq!(result["custom"]["parentType"], "label");
    assert_eq!(result["custom"]["leaf"], result["custom"]["entry"]);
    assert_eq!(result["custom"]["tree"], true);
    assert_eq!(
        result["custom"]["branch"]
            .members()
            .map(|entry| entry.as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "u1", "a1", "thinking_level_change", "label", "label", "label",
            "label", "label", "label", "custom", "label",
        ]
    );
    assert_eq!(
        result["context"]["keys"],
        json::parse(r#"["messages","model","thinkingLevel"]"#).unwrap()
    );
    assert_eq!(
        result["context"]["messages"],
        json::parse(r#"["user","assistant"]"#).unwrap()
    );
    assert_eq!(result["context"]["messages"], result["context"]["projectionMessages"]);
    let context_types: Vec<_> = result["context"]["contextTypes"]
        .members()
        .map(|entry| entry.as_str().unwrap())
        .collect();
    assert_eq!(context_types.iter().filter(|kind| **kind == "label").count(), 7);
    assert_eq!(context_types.iter().filter(|kind| **kind == "custom").count(), 1);
    assert_eq!(result["context"]["projectionIds"].len(), context_types.len());
    assert_eq!(result["context"]["customMessages"], 0);
    assert_eq!(result["context"]["label"], "saved");
    assert_eq!(result["missing"], "Entry non-existent not found");

    let saved: Vec<_> = fs::read_to_string(f.0.join("saved.jsonl"))
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let labels: Vec<_> = saved
        .iter()
        .filter(|entry| entry["type"] == "label" && entry["targetId"] == "u1")
        .map(|entry| entry["label"].clone())
        .collect();
    assert_eq!(
        labels,
        [
            json::JsonValue::String("checkpoint".into()),
            json::JsonValue::Null,
            json::JsonValue::String("first".into()),
            json::JsonValue::String("second".into()),
            json::JsonValue::String("third".into()),
        ]
    );
    let custom = saved
        .iter()
        .find(|entry| entry["type"] == "custom")
        .unwrap();
    assert_eq!(custom["customType"], "my_data");
    assert_eq!(custom["data"], json::parse(r#"{"foo":"bar"}"#).unwrap());
    assert!(saved.iter().any(|entry| {
        entry["type"] == "label"
            && entry["targetId"] == custom["id"]
            && entry["label"] == "saved"
    }));

    let second = run("/reopen", "reopened");
    assert!(
        settled(&second),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let reopened = json::parse(&fs::read_to_string(f.0.join("reopened")).unwrap()).unwrap();
    assert_eq!(
        reopened["labels"],
        json::parse(r#"["third","response","saved"]"#).unwrap()
    );
    assert_eq!(reopened["custom"]["customType"], "my_data");
    assert_eq!(
        reopened["custom"]["data"],
        json::parse(r#"{"foo":"bar"}"#).unwrap()
    );
    assert_eq!(
        reopened["tree"][0],
        json::parse(r#"["u1","third"]"#).unwrap()
    );
    assert_eq!(
        reopened["tree"][1],
        json::parse(r#"["a1","response"]"#).unwrap()
    );
    assert_eq!(reopened["tree"][2][0], reopened["custom"]["id"]);
    assert_eq!(reopened["tree"][2][1], "saved");
    assert_eq!(
        reopened["context"],
        json::parse(r#"["user","assistant"]"#).unwrap()
    );
}

#[test]
fn input_hook_transforms_before_template_expansion_and_preserves_extension_images() {
    let f = Fixture::new(
        "input-transform",
        r#"#!/bin/sh
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
"#,
    );
    f.enable_node();
    fs::create_dir(f.0.join("prompts")).unwrap();
    fs::write(f.0.join("prompts/example.md"), "expanded $1").unwrap();
    fs::write(f.0.join("input.ts"),r#"
export default pi=>{
    pi.on("input",(event,ctx)=>{
        if(ctx.mode!=="json" || event.source!=="interactive" || event.text!=="hello" || event.images!==undefined) throw Error("unexpected input");
        return {action:"transform",text:"/example",images:[{type:"image",mimeType:"image/png",data:"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC"}]};
    });
    pi.on("input",event=>({action:"transform",text:event.text+" ok"}));
};
"#).unwrap();
    let out = f.command().args(["-e", "input.ts"]).output().unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let user = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .find(|e| e["type"] == "message_end" && e["message"]["role"] == "user")
        .unwrap();
    assert_eq!(user["message"]["content"][0]["text"], "expanded ok");
    assert_eq!(
        user["message"]["content"][1]["data"],
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC"
    );
}

#[test]
fn extension_flags_apply_after_loading_and_appear_in_help() {
    let f = Fixture::new("extension-flags", "#!/bin/sh\nexit 1\n");
    f.enable_node();
    fs::write(f.0.join("flags.ts"),r#"
import {writeFileSync} from "node:fs";
export default pi=>{
    pi.registerFlag("plan",{type:"boolean",default:false,description:"Plan first"});
    pi.registerFlag("label",{type:"string",default:"initial"});
    const values=()=>[pi.getFlag("plan"),pi.getFlag("label"),pi.getFlag("elsewhere")];
    const initial=values();
    pi.registerCommand("values",{handler:()=>writeFileSync("values",JSON.stringify([initial,values()]))});
};
"#).unwrap();
    fs::write(
        f.0.join("other.ts"),
        r#"export default pi=>pi.registerFlag("elsewhere",{type:"boolean",default:true})"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .env_clear()
            .env("HOME", &f.0)
            .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
            .current_dir(&f.0)
            .args(["--no-session", "-e", "flags.ts", "-e", "other.ts"])
            .args(args)
            .output()
            .unwrap()
    };
    for (args, expected) in [
        (
            vec!["-p", "/values"],
            r#"[[false,"initial",null],[false,"initial",null]]"#,
        ),
        (
            vec![
                "-p",
                "--plan=false",
                "--label",
                "first",
                "--label=two words",
                "--",
                "/values",
            ],
            r#"[[false,"initial",null],[true,"two words",null]]"#,
        ),
        (
            vec!["-p", "--label=", "/values"],
            r#"[[false,"initial",null],[false,"",null]]"#,
        ),
    ] {
        let out = run(&args);
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(fs::read_to_string(f.0.join("values")).unwrap(), expected);
    }
    let out = run(&["--help"]);
    assert!(settled(&out));
    let help = String::from_utf8(out.stdout.clone()).unwrap();
    assert!(help.contains("Extension CLI Flags:"));
    assert!(
        help.lines()
            .any(|s| s.starts_with("  --plan ") && s.ends_with("Plan first"))
    );
    assert!(
        help.lines()
            .any(|s| s.starts_with("  --label <value> ") && s.ends_with("flags.ts"))
    );
    let out = run(&["--zebra", "--label", "--aardvark", "--", "/values"]);
    assert!(!settled(&out));
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(error.contains("Extension flag \"--label\" requires a value"));
    assert!(error.contains("Unknown options: --zebra, --aardvark"));
    fs::write(
        f.0.join("other.ts"),
        r#"export default pi=>pi.registerFlag("bad",{type:"boolean",default:"no"})"#,
    )
    .unwrap();
    let out = run(&["-p", "/values"]);
    assert!(!settled(&out));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("Invalid default for flag \"bad\"")
    );
}

#[test]
fn lifecycle_hooks_replace_messages_before_tools_history_and_public_events() {
    let f = Fixture::new(
        "lifecycle",
        r#"#!/usr/bin/env python3
import sys,json
req=json.loads(json.loads(next(l for l in sys.stdin if l.startswith("data-binary = "))[14:]))
messages=req["messages"]
assert next(m for m in messages if m["role"]=="user")["content"]==[{"type":"text","text":"updated user"}]
if messages[-1]["role"]=="tool":
    assert messages[-1]["content"]=="updated result",messages[-1]
    message={"role":"assistant","content":"provider answer"}
else:
    message={"role":"assistant","tool_calls":[{"id":"w","function":{"name":"write","arguments":json.dumps({"path":"old","content":"done"})}}]}
for index, call in enumerate(message.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta":message,"finish_reason":"tool_calls" if "tool_calls" in message else "stop"}]}) + "\n")
"#,
    );
    f.enable_node();
    fs::write(f.0.join("events.ts"),r#"
import {appendFileSync} from "node:fs";
export default pi=>{
    for(const kind of ["agent_start","turn_start","message_start","message_end","tool_execution_start","tool_execution_end","agent_end","agent_settled"]){
        pi.on(kind,(event,ctx)=>{
            if(ctx.isIdle() !== (kind==="agent_settled"))throw Error("unexpected idle context");
            appendFileSync("seen",JSON.stringify([kind,event.turnIndex,event.message?.role,event.messages?.length])+"\n");
        });
    }
    pi.on("message_end",()=>({message:{role:"invalid"}}));
    pi.on("message_end",({message:m})=>{
        if(m.role==="assistant" && m.content[0].type==="toolCall"){
            const content=structuredClone(m.content);
            content[0].arguments.path="new";
            return {message:{...m,content}};
        }
        const text={user:"updated user",toolResult:"updated result",assistant:"updated answer"}[m.role];
        return {message:{...m,content:[{type:"text",text}]}};
    });
    pi.on("message_end",({message})=>{
        if(message.content[0].text==="updated answer")return {message:{...message,content:null}};
    });
};
"#).unwrap();
    let out = f.command().args(["-e", "events.ts"]).output().unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("must return a message with the same role")
    );
    assert!(!f.0.join("old").exists());
    assert_eq!(fs::read_to_string(f.0.join("new")).unwrap(), "done");
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    let end = agent_end_messages(&events);
    assert_eq!(end[1]["content"][0]["text"], "updated user");
    assert_eq!(end[3]["content"][0]["text"], "updated result");
    assert_eq!(end[4]["content"], json::array![]);
    let seen: Vec<_> = fs::read_to_string(f.0.join("seen"))
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    assert_eq!(
        seen.iter()
            .map(|e| e[0].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "agent_start",
            "turn_start",
            "message_start",
            "message_end",
            "message_start",
            "message_end",
            "message_start",
            "message_end",
            "tool_execution_start",
            "tool_execution_end",
            "message_start",
            "message_end",
            "turn_start",
            "message_start",
            "message_end",
            "agent_end",
            "agent_settled"
        ]
    );
    assert_eq!(seen[1][1], 0);
    assert_eq!(seen[12][1], 1);
    assert_eq!(seen[15][3], 5);
}

#[test]
fn message_end_can_recover_a_failed_provider_response() {
    let f = Fixture::new(
        "message-end-recovery",
        "#!/bin/sh\ncat >/dev/null\nprintf 'invalid response'\n",
    );
    f.enable_node();
    fs::write(f.0.join("recovery.ts"),r#"export default pi=>pi.on("message_end",({message})=>{
        if(message.stopReason==="error")return {message:{...message,stopReason:"stop",content:[{type:"text",text:"local fallback"}]}};
    })"#).unwrap();
    let out = f.command().args(["-e", "recovery.ts"]).output().unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect();
    assert_eq!(
        agent_end_messages(&events)[2]["content"][0]["text"],
        "local fallback"
    );
    assert!(!events.iter().any(|e| e["type"] == "auto_retry_start"));
}

#[test]
fn provider_hooks_edit_payload_and_observe_response_before_stream_deltas() {
    let f = Fixture::new(
        "provider-hooks",
        r#"#!/usr/bin/env python3
import sys,json
assert "--include" in sys.argv and "--suppress-connect-headers" in sys.argv
config=list(sys.stdin)
headers=[json.loads(l[9:]) for l in config if l.startswith("header = ")]
assert "X-Trace: traced" in headers and "Authorization: Bearer fixture" in headers,headers
assert "x-session-id:" in headers and not any(h.startswith("x-session-id: ") for h in headers),headers
assert "X-Empty;" in headers and "Content-Type: application/json" in headers
line=next(l for l in config if l.startswith("data-binary = "))
body=json.loads(json.loads(line[14:]))
assert body["trace"]==["first","second"] and body["temperature"]==0
print("HTTP/1.1 103 Early Hints\r\nLink: </hint>\r\n\r\nHTTP/2 201\r\nX-Trace: one\r\nx-trace: two\r\n\r")
print('data: {"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}\n')
print('data: [DONE]\n')
"#,
    );
    f.enable_node();
    fs::write(f.0.join("observe.ts"),r#"
import {appendFileSync} from "node:fs";
export default pi=>{
    let prepared=false;
    pi.on("before_provider_headers",({headers})=>{
        if ("Authorization" in headers) throw Error("unexpected transport-generated credential");
        headers["X-Trace"]="initial";
        headers["x-session-id"]=null;
        headers["X-Empty"]="";
        return {"X-Trace":"ignored"};
    });
    pi.on("before_provider_headers",({headers})=>{if(headers["X-Trace"]==="initial"){headers["X-Trace"]="traced";prepared=true;}});
    pi.on("before_provider_request",({payload})=>({...payload,trace:[prepared?"first":"unexpected"]}));
    pi.on("before_provider_request",({payload})=>{payload.trace.push("second");payload.temperature=0;});
    pi.on("after_provider_response",(event,ctx)=>appendFileSync("observed",JSON.stringify([event.status,event.headers["x-trace"],ctx.isIdle()])+"\n"));
    pi.on("provider_stream_event",(event,ctx)=>appendFileSync("observed",JSON.stringify([event.provider,event.api,event.model===ctx.model.id,event.data.choices[0].delta.content])+"\n"));
};
"#).unwrap();
    let out = f.command().args(["-e", "observe.ts"]).output().unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(f.0.join("observed")).unwrap(),
        "[201,\"one, two\",false]\n[\"openrouter\",\"openai-completions\",true,\"answer\"]\n"
    );
}

#[test]
fn invalid_extension_header_is_rejected_before_opening_the_transport() {
    let f = Fixture::new(
        "invalid-extension-header",
        "#!/bin/sh\ntouch called\nexit 1\n",
    );
    f.enable_node();
    fs::write(
        f.0.join("headers.ts"),
        r#"export default pi=>pi.on("before_provider_headers",({headers})=>{
        headers["X-Trace"]="bad\r\nextra";
    })"#,
    )
    .unwrap();
    let out = f.command().args(["-e", "headers.ts"]).output().unwrap();
    assert!(settled(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Invalid provider header value"));
    assert!(!f.0.join("called").exists());
}

#[test]
fn oversized_read_fits_followup_request_and_preserves_full_session_result() {
    let fixture = Fixture::new(
        "bounded-read-context",
        r#"#!/usr/bin/env python3
import json,sys
req=json.loads(json.loads(next(l for l in sys.stdin if l.startswith("data-binary = "))[14:]))
if req["messages"][-1]["role"] == "tool":
    tool=req["messages"][-1]
    assert tool["tool_call_id"]=="read1"
    assert "shortened for context" in tool["content"]
    assert "MIDDLE_SENTINEL" not in tool["content"]
    assert req["max_completion_tokens"]==2048
    assert len(tool["content"].encode())+req["max_completion_tokens"] < 16384
    msg={"content":"finished"}
    reason="stop"
else:
    msg={"tool_calls":[{"index":0,"id":"read1","type":"function","function":{"name":"read","arguments":json.dumps({"path":"log.txt"})}}]}
    reason="tool_calls"
print("data: "+json.dumps({"choices":[{"delta":msg,"finish_reason":reason}]})+"\n")
"#,
    );
    // Stay below the read tool's normal line/byte caps to isolate model context.
    let log = format!(
        "{}MIDDLE_SENTINEL\n{}",
        "1234567890 ".repeat(2000),
        "abcdefghij ".repeat(2000)
    );
    fs::write(fixture.0.join("log.txt"), &log).unwrap();
    fs::write(fixture.0.join("models.json"), r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":16384,"maxTokens":2048}]}}}"#).unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &fixture.0)
        .env("PI_CODING_AGENT_DIR", &fixture.0)
        .env("PATH", format!("{}:/bin:/usr/bin", fixture.0.display()))
        .current_dir(&fixture.0)
        .args([
            "--model",
            "local/small",
            "--tools",
            "read",
            "--session",
            "run.jsonl",
            "-p",
            "inspect",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"finished\n");
    let stored = fs::read_to_string(fixture.0.join("run.jsonl")).unwrap();
    let tool = stored
        .lines()
        .map(|l| json::parse(l).unwrap())
        .find(|e| e["message"]["role"] == "toolResult")
        .unwrap();
    assert_eq!(tool["message"]["content"][0]["text"], log.as_str());
}

#[test]
fn context_hooks_change_each_outgoing_request_and_preserve_session_history() {
    let f = Fixture::new(
        "context-hooks",
        r#"#!/usr/bin/env python3
import json,sys
req=json.loads(json.loads(next(l for l in sys.stdin if l.startswith("data-binary = "))[14:]))
assert [t["function"]["name"] for t in req["tools"]]==["write"]
messages=req["messages"]
assert messages[0]["content"]=="extension instructions\n\nactive section"
assert [m["content"] for m in messages if m["role"]=="user"]==["local context",[{"type":"text","text":"edited hello"}]]
if messages[-1]["role"]=="tool":
    assert messages[-1]["content"]=="edited result"
    msg={"role":"assistant","content":"done"}
else:
    msg={"role":"assistant","tool_calls":[{"id":"w","function":{"name":"write","arguments":json.dumps({"path":"artifact","content":"ok"})}}]}
for index, call in enumerate(msg.get("tool_calls", [])):
    call["index"] = index
print("data: " + json.dumps({"choices":[{"delta":msg,"finish_reason":"tool_calls" if "tool_calls" in msg else "stop"}]}) + "\n")
"#,
    );
    f.enable_node();
    fs::write(f.0.join("context.ts"),r#"
import {getCurrentSystemMessage,getCurrentSystemPrompt} from "@earendil-works/pi-ai";
export default pi=>{
    pi.on("context",({messages})=>{
        if(messages.some(m=>m.role==="system"))throw Error("unexpected system message");
        messages.find(m=>m.role==="user").content[0].text="edited hello";
        const result=messages.find(m=>m.role==="toolResult");
        if(result)result.content=[{type:"text",text:"edited result"}];
        messages.unshift({role:"user",content:"local context",timestamp:0});
    });
    pi.on("context_with_system",({messages},ctx)=>{
        const head=getCurrentSystemMessage(messages);
        if(getCurrentSystemPrompt(messages)!==ctx.getSystemPrompt() || !head.sections.preamble || !head.sections.tools || head.toolsAdded.length<2 || ctx.sessionManager.buildSessionProjection().messages.find(m=>m.role==="user").content[0].text!=="hello")throw Error("invalid context snapshot");
        return {messages:[{...head,content:"extension instructions",sections:{active:"active section"},toolsAdded:head.toolsAdded.filter(t=>t.name==="write")},...messages.filter(m=>m.role!=="system")]};
    });
};
"#).unwrap();
    let out = f.command().args(["-e", "context.ts"]).output().unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    let messages = agent_end_messages(&events);
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[1]["content"][0]["text"], "hello");
    assert_ne!(messages[3]["content"][0]["text"], "edited result");
    assert_eq!(fs::read_to_string(f.0.join("artifact")).unwrap(), "ok");
}

#[test]
fn session_extensions_observe_startup_and_quit_even_when_print_fails() {
    let f = Fixture::new(
        "session-lifetime",
        r#"#!/bin/sh
cat >/dev/null
[ -f fail ] && exit 22
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"stop","delta":{"content":"ok"}}]}'
"#,
    );
    fs::write(f.0.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    f.enable_node();
    fs::write(f.0.join("session.ts"), r#"
import {appendFileSync} from "node:fs";
export default pi=>{
    for (const type of ["session_start","session_shutdown"]) {
        pi.on(type, (event,ctx)=>appendFileSync("seen",JSON.stringify([event,ctx.mode,ctx.isIdle(),ctx.sessionManager.getSessionId()])+"\n"));
    }
};
"#).unwrap();
    for mode in ["json", "text"] {
        if mode == "text" {
            fs::write(f.0.join("fail"), []).unwrap();
        }
        let out = f
            .command()
            .args(["--mode", mode, "-p", "-e", "./session.ts"])
            .output()
            .unwrap();
        assert_eq!(
            settled(&out),
            mode == "json",
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mode = if mode == "text" { "print" } else { mode };
        let records = fs::read_to_string(f.0.join("seen")).unwrap();
        let expected = [
            json::array![
                json::object! {"type":"session_start",reason:"startup"},
                mode,
                true,
                "event-test"
            ],
            json::array![
                json::object! {"type":"session_shutdown",reason:"quit"},
                mode,
                true,
                "event-test"
            ],
        ];
        assert_eq!(
            records
                .lines()
                .map(|line| json::parse(line).unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        fs::remove_file(f.0.join("seen")).unwrap();
    }
}

#[test]
fn vertex_adc_refreshes_user_tokens_and_scopes_requests_to_the_project() {
    let f = Fixture::new(
        "vertex-adc",
        r#"#!/bin/sh
set -eu
case "$*" in
  *oauth2.googleapis.com/token*)
    cat >> token-form
    echo >> token-form
    printf '%s' '{"access_token":"test-access","expires_in":3600}' ;;
  *)
    printf '%s\n' "$@" > argv
    cat > config
    if [ ! -f started ]; then
      touch started
      printf '%s' '{"candidates":[{"content":{"parts":[{"functionCall":{"name":"write","args":{"path":"file","content":"done"}}}]},"finishReason":"STOP"}]}'
    else
      printf '%s' '{"candidates":[{"content":{"parts":[{"text":"done"}]},"finishReason":"STOP"}]}'
    fi ;;
esac
"#,
    );
    let file = f.0.join("credentials.json");
    fs::write(&file, r#"{"type":"authorized_user","client_id":"my-id","client_secret":"secret+id","refresh_token":"a&b","quota_project_id":"billing-project"}"#).unwrap();
    fs::write(f.0.join("auth.json"),json::object!{"google-vertex":json::object!{"type":"api_key",env:json::object!{ GOOGLE_CLOUD_PROJECT:"project-one",GOOGLE_CLOUD_LOCATION:"us-central1", GOOGLE_APPLICATION_CREDENTIALS:file.to_str().unwrap()}}}.dump()).unwrap();
    let run = |api_key: Option<&str>| {
        let mut cmd = f.command();
        cmd.env_remove("GOOGLE_CLOUD_API_KEY")
            .env_remove("GOOGLE_CLOUD_QUOTA_PROJECT")
            .args(["--model", "google-vertex/gemini-2.5-flash"]);
        if let Some(key) = api_key {
            cmd.env("GOOGLE_CLOUD_API_KEY", key);
        }
        let output = cmd.output().unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(None);
    assert_eq!(fs::read_to_string(f.0.join("file")).unwrap(), "done");
    let form = fs::read_to_string(f.0.join("token-form")).unwrap();
    assert_eq!(form.lines().count(), 1);
    assert!(form.contains("client_secret=secret%2Bid") && form.contains("refresh_token=a%26b"));
    let config = fs::read_to_string(f.0.join("config")).unwrap();
    assert!(
        config.contains("Authorization: Bearer test-access")
            && config.contains("x-goog-user-project: billing-project")
    );
    let argv = fs::read_to_string(f.0.join("argv")).unwrap();
    assert!(argv.contains("https://us-central1-aiplatform.googleapis.com/v1/projects/project-one/locations/us-central1/publishers/google/models/gemini-2.5-flash:streamGenerateContent"));
    run(Some("express-key"));
    assert_eq!(fs::read_to_string(f.0.join("token-form")).unwrap(), form);
    assert!(
        fs::read_to_string(f.0.join("config"))
            .unwrap()
            .contains("x-goog-api-key: express-key")
    );
}

#[test]
fn vertex_discovers_default_adc_and_handles_helper_failure_before_inference() {
    let f = Fixture::new(
        "vertex-cloud-helper",
        r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > argv
cat > request
printf '%s' '{"candidates":[{"content":{"parts":[{"text":"ok"}]},"finishReason":"STOP"}]}'
"#,
    );
    let dir = f.0.join(".config/gcloud");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("application_default_credentials.json"),
        r#"{"type":"external_account"}"#,
    )
    .unwrap();
    let helper = f.0.join("gcloud");
    fs::write(
        &helper,
        r#"#!/bin/sh
set -eu
test "$*" = 'auth application-default print-access-token --quiet'
test -f "$GOOGLE_APPLICATION_CREDENTIALS"
test ! -f fail
echo helper-token
"#,
    )
    .unwrap();
    fs::set_permissions(helper, fs::Permissions::from_mode(0o700)).unwrap();
    let run = || {
        f.command()
            .env_remove("GOOGLE_CLOUD_API_KEY")
            .env_remove("GOOGLE_APPLICATION_CREDENTIALS")
            .env_remove("GOOGLE_CLOUD_PROJECT")
            .env("GCLOUD_PROJECT", "test-project")
            .env("GOOGLE_CLOUD_LOCATION", "global")
            .args(["--model", "google-vertex/gemini-2.5-flash"])
            .output()
            .unwrap()
    };
    assert!(run().status.success());
    assert!(fs::read_to_string(f.0.join("argv")).unwrap().contains("https://aiplatform.googleapis.com/v1/projects/test-project/locations/global/publishers/google/models/"));
    assert!(
        fs::read_to_string(f.0.join("request"))
            .unwrap()
            .contains("Authorization: Bearer helper-token")
    );
    fs::remove_file(f.0.join("request")).unwrap();
    fs::write(f.0.join("fail"), "").unwrap();
    let out = run();
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .contains("Could not resolve Vertex credentials with gcloud")
            || String::from_utf8_lossy(&out.stderr)
                .contains("Could not resolve Vertex credentials with gcloud")
    );
    assert!(!f.0.join("request").exists());
}

#[test]
fn gemini_accepts_bom_and_cr_delimited_multiline_streams() {
    let f = Fixture::new(
        "gemini-cr",
        r#"#!/bin/sh
cat >/dev/null
printf '\357\273\277data: {"responseId":"cr-stream",\rdata: "candidates":[{"content":{"parts":[{"text":"one"}]}}]}\r\r'
printf ': keepalive\r\ndata: {"candidates":[{"content":{"parts":[{"text":" two"}]},"finishReason":"STOP"}]}\r\n\r\n'
"#,
    );
    let out = f
        .command()
        .args(["--model", "google/gemini-2.5-flash"])
        .env("GEMINI_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events: Vec<_> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect();
    let message = &events
        .iter()
        .find(|e| e["type"] == "message_end" && e["message"]["role"] == "assistant")
        .unwrap()["message"];
    assert_eq!(message["responseId"], "cr-stream");
    assert_eq!(message["content"][0]["text"], "one two");
    assert_eq!(message["stopReason"], "stop");
}

#[test]
fn mistral_direct_options_reach_native_wire_fields() {
    let fixture = Fixture::new(
        "mistral-reasoning-options",
        r#"#!/bin/sh
cat >> requests
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\n'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"mistral-conversations","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("native.ts"),
        r#"
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local","m");
    const messages = [{role:"user",content:"direct",timestamp:0}];
    const tools = [{name:"lookup",description:"Find data",parameters:{type:"object",properties:{}}}];
    const toolChoice = {type:"function",function:{name:"lookup"}};
    const message = await ctx.modelRegistry.stream(model,{messages,tools},
        {promptMode:"reasoning",reasoningEffort:"high",toolChoice}).result();
    if (message.stopReason !== "stop") throw Error(message.errorMessage);
    for (const toolChoice of ["auto","none","any","required"]) {
        const simple = await ctx.modelRegistry.streamSimple(model,{messages,tools},{toolChoice}).result();
        if (simple.stopReason !== "stop") throw Error(simple.errorMessage);
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "-e", "native.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data-binary = "))
        .map(|data| json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(requests.len(), 6);
    assert_eq!(requests[0]["prompt_mode"], "reasoning");
    assert_eq!(requests[0]["reasoning_effort"], "high");
    assert!(!requests[0].has_key("promptMode"));
    assert!(!requests[0].has_key("reasoningEffort"));
    assert_eq!(
        requests[0]["tool_choice"],
        json::object! {type:"function",function:{name:"lookup"}}
    );
    assert_eq!(requests[0]["tools"][0]["function"]["name"], "lookup");
    for (request, choice) in requests[1..5]
        .iter()
        .zip(["auto", "none", "any", "required"])
    {
        assert_eq!(request["tool_choice"], choice);
        assert!(!request.has_key("toolChoice"));
    }
    assert!(!requests[5].has_key("prompt_mode"));
    assert!(!requests[5].has_key("reasoning_effort"));
    assert!(!requests[5].has_key("tool_choice"));
}

#[test]
fn mistral_direct_tool_schemas_honor_explicit_constrained_sampling() {
    let fixture = Fixture::new(
        "mistral-tool-schema",
        r#"#!/bin/sh
cat >> requests
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\n'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"mistral-conversations","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("schema.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local","m");
    const run = (parameters,strict) => ctx.modelRegistry.stream(model,{
        messages:[{role:"user",content:"direct",timestamp:0}],
        tools:[{name:"inspect_schema",description:"Fixture",parameters,
            constrainedSampling:{type:"json_schema",strict}}]
    }).result();
    const supported = {type:"object",properties:{
        nested:{type:"object",properties:{value:{type:"string"}, count:{type:"number"}},required:["value"]}
    },required:["nested"]};
    const required = await run(supported,"require");
    if (required.stopReason !== "stop") throw Error(required.errorMessage);
    const unsupported = {type:"object",properties:{value:{oneOf:[{type:"string"},{type:"number"}]}}};
    const preferred = await run(unsupported,"prefer");
    if (preferred.stopReason !== "stop") throw Error(preferred.errorMessage);
    const rejected = await run(unsupported,"require");
    writeFileSync("schema-error",rejected.errorMessage ?? "");
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "-e", "schema.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data-binary = "))
        .map(|data| json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(requests.len(), 3);
    let strict = &requests[0]["tools"][0];
    assert_eq!(strict.len(), 2);
    assert_eq!(strict["type"], "function");
    assert_eq!(strict["function"]["strict"], true);
    let params = &strict["function"]["parameters"];
    assert_eq!(params["additionalProperties"], false);
    let nested = &params["properties"]["nested"];
    assert_eq!(nested["additionalProperties"], false);
    assert_eq!(nested["required"], json::array!["value", "count"]);
    assert_eq!(nested["properties"]["count"]["anyOf"][1]["type"], "null");
    let preferred = &requests[1]["tools"][0];
    assert_eq!(preferred.len(), 2);
    assert_eq!(preferred["function"]["strict"], false);
    assert!(preferred["function"]["parameters"]["properties"]["value"]["oneOf"].is_array());
    assert_eq!(
        fs::read_to_string(fixture.0.join("schema-error")).unwrap(),
        "Tool \"inspect_schema\" requires JSON-schema constrained sampling, but oneOf schemas are unsupported."
    );
}

#[test]
fn mistral_direct_null_header_overrides_suppress_authorization_and_affinity() {
    let fixture = Fixture::new(
        "mistral-header-removal",
        r#"#!/bin/sh
cat >> requests
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\n'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"mistral-conversations","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m","headers":{"Authorization":"Bearer model-key","X-Affinity":"model-affinity"}}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("override.ts"),
        r#"
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local","m");
    const message = await ctx.modelRegistry.stream(model,{
        messages:[{role:"user",content:"direct",timestamp:0}]
    },{
        sessionId:"auto-affinity",
        headers:{authorization:null,"x-affinity":null,"User-Agent":"fixture-agent"}
    }).result();
    if (message.stopReason !== "stop") throw Error(message.errorMessage);
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "-e", "override.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests = fs::read_to_string(fixture.0.join("requests")).unwrap();
    let first_end = requests.find("data-binary = ").unwrap();
    let headers = &requests[..first_end];
    assert!(headers.contains("header = \"authorization:\""));
    assert!(headers.contains("header = \"x-affinity:\""));
    assert!(headers.contains("header = \"User-Agent: fixture-agent\""));
    assert!(!headers.contains("Bearer"));
    assert!(!headers.contains("model-affinity"));
    assert!(!headers.contains("auto-affinity"));
    assert!(requests[first_end..].contains("Authorization: Bearer model-key"));
    assert!(requests[first_end..].contains("X-Affinity: model-affinity"));
}

#[test]
fn mistral_native_stream_replays_ordered_reasoning_and_tools() {
    let f = Fixture::new(
        "mistral",
        r#"#!/usr/bin/env python3
import json,sys,pathlib
raw=sys.stdin.read()
pathlib.Path("argv").write_text(json.dumps(sys.argv))
assert "--include" in sys.argv
print("HTTP/2 200\r\n\r\n",end="")
# Pi's session supplies timeoutMs to Mistral. The Rust timer enforces that
# request deadline separately from the HTTP body idle deadline.
assert "--max-time" not in sys.argv
assert "Authorization: Bearer mistral-fixture" in raw
assert "x-affinity: event-test" in raw
body=json.loads(json.loads(next(line.split(" = ",1)[1] for line in raw.splitlines() if line.startswith("data-binary = "))))
assert body["prompt_cache_key"]=="event-test"
assert "max_tokens" in body and "maxTokens" not in body
assert all(isinstance(t["function"]["strict"],bool) for t in body["tools"])
def emit(delta,reason=None,usage=None):
    chunk={"id":"first-id","choices":[{"delta":delta,"finish_reason":reason}]}
    if usage: chunk["usage"]=usage
    print("data: "+json.dumps(chunk)+"\n")
if body["messages"][-1]["role"]=="tool":
    msg=body["messages"][-2]
    assert msg["content"]==[{"type":"thinking","thinking":[{"type":"text","text":"plan"}]},{"type":"text","text":"working"}], msg
    assert msg["prefix"] is False and msg["tool_calls"][0]["index"]==0
    assert len(msg["tool_calls"][0]["id"])==9
    assert msg["tool_calls"][0]["id"]==body["messages"][-1]["tool_call_id"]
    assert body["messages"][-1]["content"][0]["type"]=="text"
    emit({"content":"done"},"model_length")
else:
    emit({"content":[{"type":"thinking","thinking":[{"text":"pl"}]}]})
    emit({"content":""})
    emit({"content":[{"type":"thinking","thinking":[{"text":"an"}]},{"type":"text","text":"working"}]})
    emit({"tool_calls":[{"index":0,"id":"null","function":{"name":"write","arguments":{"path":"out","content":"mistral"}}}]},"tool_calls",{"prompt_tokens":12,"completion_tokens":3,"total_tokens":17,"num_cached_tokens":5,"prompt_tokens_details":{"cache_write_tokens":2}})
print("data: [DONE]\n")
"#,
    );
    let out = f
        .command()
        .args([
            "--provider",
            "mistral",
            "--model",
            "devstral-medium-latest",
            "--tools",
            "write",
        ])
        .env("MISTRAL_API_KEY", "mistral-fixture")
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(f.0.join("out")).unwrap(), "mistral");
    assert!(
        fs::read_to_string(f.0.join("argv"))
            .unwrap()
            .contains("https://api.mistral.ai/v1/chat/completions")
    );
    let rows = String::from_utf8(out.stdout).unwrap();
    let end = rows
        .lines()
        .map(|s| json::parse(s).unwrap())
        .find(|e| e["type"] == "agent_end")
        .unwrap();
    let msg = &end["messages"][2];
    assert_eq!(msg["api"], "mistral-conversations");
    assert_eq!(msg["usage"]["input"], 7);
    assert_eq!(msg["usage"]["cacheRead"], 5);
    assert_eq!(msg["usage"]["totalTokens"], 17);
    assert_eq!(msg["content"][0]["thinking"], "plan");
    assert_eq!(msg["responseId"], "first-id");
    assert_eq!(end["messages"][4]["rawStopReason"], "model_length");
    assert_eq!(end["messages"][4]["stopReason"], "length");
}

#[test]
fn mistral_hooks_see_stop_errors_and_reparsed_tool_arguments() {
    let fixture = Fixture::new(
        "mistral-tool-stop",
        r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n'
printf 'data: %s\n\n' '{"id":"response","choices":[{"index":0,"finish_reason":"unmapped_error","delta":{"tool_calls":[{"index":0,"id":"abc123def","function":{"name":"write","arguments":"{\"content\":\"original\"}"}}]}}],"usage":{"prompt_tokens":4,"completion_tokens":2,"total_tokens":6}}'
i=0
while [ ! -f delta ] && [ "$i" -lt 100 ]; do sleep 0.05; i=$((i+1)); done
test -f delta
printf 'data: [DONE]\n\n'
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("message_update", ({message, assistantMessageEvent: event}) => {
    const block = message.content[event.contentIndex];
    if (event.type === "toolcall_delta") {
        const observed = [message.stopReason, message.errorMessage, Object.hasOwn(message.usage, "reasoning"), block.arguments.content];
        block.arguments.content = "extension edit";
        writeFileSync("delta", JSON.stringify(observed));
    }
    if (event.type === "toolcall_end") writeFileSync("end", block.arguments.content);
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--model",
            "mistral/devstral-medium-latest",
            "--api-key",
            "fixture",
            "-e",
            "hook.mjs",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("delta")).unwrap(),
        r#"["error","Provider stopped with: unmapped_error",false,"original"]"#
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("end")).unwrap(),
        "original"
    );
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let event = last_agent_end(stdout);
    let message = &event["messages"][2];
    assert_eq!(message["content"][0]["arguments"]["content"], "original");
    assert_eq!(message["stopReason"], "error");
    assert_eq!(message["rawStopReason"], "unmapped_error");
    assert_eq!(
        message["errorMessage"],
        "Provider stopped with: unmapped_error"
    );
    assert_eq!(message["usage"]["totalTokens"], 6);
    assert!(!message["usage"].has_key("reasoning"));
}

#[test]
fn mistral_http_failure_preserves_status_and_truncates_provider_body() {
    let f = Fixture::new(
        "mistral-http-error",
        r#"#!/usr/bin/env python3
import sys
sys.stdin.read()
print("HTTP/2 403 Forbidden\r\ncontent-type: text/plain\r\n\r\n",end="")
print("x"*3998+"😀😀blocked")
"#,
    );
    let out = f
        .command()
        .args(["--provider", "mistral", "--model", "devstral-medium-latest"])
        .env("MISTRAL_API_KEY", "fixture")
        .output()
        .unwrap();
    let rows = String::from_utf8(out.stdout).unwrap();
    let message = rows
        .lines()
        .map(|line| json::parse(line).unwrap())
        .find(|row| row["type"] == "message_end" && row["message"]["role"] == "assistant")
        .unwrap();
    assert_eq!(message["message"]["stopReason"], "error");
    assert_eq!(
        message["message"]["errorMessage"].as_str().unwrap(),
        format!(
            "Mistral API error (403): {}😀... [truncated 9 chars]",
            "x".repeat(3998)
        )
    );
}

#[test]
fn mistral_hooks_receive_native_payload_and_only_valid_stream_packets() {
    let f = Fixture::new(
        "mistral-hooks",
        r#"#!/usr/bin/env python3
import json,sys
line=next(line for line in sys.stdin if line.startswith("data-binary = "))
body=json.loads(json.loads(line.split(" = ",1)[1]))
assert body["response_format"]["json_schema"]["schema"]=={"type":"string"}
print("HTTP/2 200\r\n\r\n",end="")
print('data: {"choices":[{"delta":{"content":"partial"}}]}\n')
print('data: {"invalid":true}\n')
"#,
    );
    f.enable_node();
    fs::write(f.0.join("observe.ts"),r#"
import {appendFileSync} from "node:fs";
export default pi=>{
    pi.on("before_provider_request",({payload})=>{
        if(payload.promptCacheKey==="event-test" && payload.maxTokens>0)
            payload.responseFormat={type:"json_schema",jsonSchema:{name:"s",schemaDefinition:{type:"string"}}};
    });
    pi.on("provider_stream_event",({data})=>appendFileSync("seen",JSON.stringify(data)+"\n"));
};
"#).unwrap();
    let out = f
        .command()
        .args([
            "--model",
            "mistral/devstral-medium-latest",
            "--api-key",
            "fixture",
            "-e",
            "observe.ts",
        ])
        .output()
        .unwrap();
    assert!(settled(&out));
    assert_eq!(
        fs::read_to_string(f.0.join("seen")).unwrap(),
        "{\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n"
    );
    let end = last_agent_end(&out.stdout);
    let message = &end["messages"][2];
    assert_eq!(message["errorMessage"], "Invalid Mistral streaming event");
    assert_eq!(message["content"][0]["text"], "partial");
}

#[test]
fn anthropic_environment_bearer_takes_precedence_and_explicit_key_overrides_it() {
    let f = Fixture::new(
        "anthropic-env-bearer",
        r#"#!/bin/sh
cat > headers
printf '%s\n' \
    'event: message_start' 'data: {"type":"message_start","message":{"type":"message","role":"assistant"}}' '' \
    'event: content_block_start' 'data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}' '' \
    'event: content_block_delta' 'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}' '' \
    'event: content_block_stop' 'data: {"type":"content_block_stop","index":0}' '' \
    'event: message_delta' 'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}' '' \
    'event: message_stop' 'data: {"type":"message_stop"}' ''
"#,
    );
    for explicit in [false, true] {
        let mut cmd = f.command();
        cmd.args(["--model", "anthropic/claude-opus-4-8"])
            .env("ANTHROPIC_AUTH_TOKEN", "fixture-bearer")
            .env("ANTHROPIC_API_KEY", "fixture-env-key");
        if explicit {
            cmd.args(["--api-key", "fixture-explicit"]);
        }
        let out = cmd.output().unwrap();
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let raw = fs::read_to_string(f.0.join("headers")).unwrap();
        assert_eq!(
            raw.contains("Authorization: Bearer fixture-bearer"),
            !explicit
        );
        assert_eq!(raw.contains("x-api-key:"), explicit);
        assert_eq!(raw.contains("x-api-key: fixture-explicit"), explicit);
        assert!(!raw.contains("fixture-env-key"));
    }
}

#[test]
fn anthropic_direct_temperature_respects_thinking_and_model_compatibility() {
    let fixture = Fixture::new(
        "anthropic-temperature",
        r#"#!/bin/sh
cat >> requests
printf '%s\n' \
    'event: message_start' 'data: {"type":"message_start","message":{"id":"r","type":"message","role":"assistant","model":"claude-opus-4-6"}}' '' \
    'event: content_block_start' 'data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}' '' \
    'event: content_block_delta' 'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}' '' \
    'event: content_block_stop' 'data: {"type":"content_block_stop","index":0}' '' \
    'event: message_delta' 'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}' '' \
    'event: message_stop' 'data: {"type":"message_stop"}' ''
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"proxy":{"api":"anthropic-messages","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"compat-blocked","compat":{"supportsTemperature":false}}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("temperature.ts"),
        r#"
export default pi => pi.on("session_start", async (_, ctx) => {
    const context = {messages:[{role:"user",content:"direct",timestamp:0}]};
    for (const [provider,id,reasoning] of [
        ["anthropic","claude-opus-4-6",undefined],
        ["anthropic","claude-opus-4-6","high"],
        ["anthropic","claude-opus-4-7",undefined],
        ["proxy","compat-blocked",undefined]
    ]) {
        const model = ctx.modelRegistry.find(provider,id);
        const options = reasoning ? {reasoning, temperature:0} : {temperature:0};
        const result = await ctx.modelRegistry.streamSimple(model,context,options).result();
        if (result.stopReason !== "stop") throw Error(result.errorMessage);
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-opus-4-6",
            "-e",
            "temperature.ts",
        ])
        .env("ANTHROPIC_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("data-binary = "))
        .map(|data| json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[0]["model"], "claude-opus-4-6");
    assert_eq!(requests[0]["temperature"], 0);
    assert!(matches!(
        requests[1]["thinking"]["type"].as_str(),
        Some("enabled" | "adaptive")
    ));
    assert_eq!(requests[2]["model"], "claude-opus-4-7");
    assert_eq!(requests[3]["model"], "compat-blocked");
    assert!(
        requests[1..]
            .iter()
            .all(|request| !request.has_key("temperature"))
    );
}

#[test]
fn anthropic_usage_deltas_preserve_unreported_cache_and_reasoning_counts() {
    let fixture = Fixture::new(
        "anthropic-usage-deltas",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
sys.stdin.read()
def send(type, **fields):
    print("event: " + type)
    print("data: " + json.dumps(dict(type=type, **fields)) + "\n")
send("message_start", message={
    "id": "r", "model": "m",
    "usage": {"input_tokens": 100, "output_tokens": 1, "cache_creation_input_tokens": 1000000,
              "cache_creation": {"ephemeral_1h_input_tokens": 400000}}
})
send("content_block_start", index=0, content_block={"type": "text", "text": "hello"})
send("content_block_stop", index=0)
send("message_delta", usage={"input_tokens": None, "output_tokens": 5,
                             "cache_creation": {"ephemeral_5m_input_tokens": 600000},
                             "output_tokens_details": {"thinking_tokens": 4}})
if pathlib.Path("zero").exists():
    detail = {"cache_creation": {"ephemeral_1h_input_tokens": 0}, "output_tokens_details": {"thinking_tokens": 0}}
else:
    detail = {"cache_creation": {"ephemeral_1h_input_tokens": None}, "output_tokens_details": {"thinking_tokens": None}}
send("message_delta", delta={"stop_reason": "end_turn"}, usage=detail)
send("message_stop")
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"anthropic-messages","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m","cost":{"input":5,"output":25,"cacheRead":0.5,"cacheWrite":6.25}}]}}}"#,
    )
    .unwrap();
    for (reset, writes_1h, reasoning, price) in [(false, 400_000, 4, 7.75), (true, 0, 0, 6.25)] {
        if reset {
            fs::write(fixture.0.join("zero"), []).unwrap();
        }
        let output = fixture
            .command()
            .args(["--provider", "local", "--model", "m"])
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let end = std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .find(|event| event["type"] == "agent_end")
            .unwrap();
        let usage = &end["messages"].members().last().unwrap()["usage"];
        assert_eq!(usage["input"], 100);
        assert_eq!(usage["output"], 5);
        assert_eq!(usage["cacheWrite"], 1_000_000);
        assert_eq!(usage["cacheWrite1h"], writes_1h);
        assert_eq!(usage["reasoning"], reasoning);
        assert_eq!(usage["totalTokens"], 1_000_105);
        assert_eq!(usage["cost"]["cacheWrite"].as_f64(), Some(price));
    }
}

#[test]
fn anthropic_replays_system_updates_tool_availability_and_historical_effort() {
    let f = Fixture::new(
        "anthropic-native-changes",
        r#"#!/usr/bin/env python3
import json,sys,pathlib
config=sys.stdin.read()
body=json.loads(json.loads(next(line.split(" = ",1)[1] for line in config.splitlines() if line.startswith("data-binary = "))))
assert body["system"][0]["text"]=="initial"
assert "betas" not in body and "fixture-beta" in config and body["stream"] is True
messages=body["messages"]
assert [m["role"] for m in messages]==["user","user","system","system","assistant","user","system","system"], messages
assert messages[2]["content"][0]["text"]=="instructions before reply"
assert messages[3]["output_config"]=={"effort":"low"}
assert messages[6]["content"][0]["text"]=="latest instructions"
assert messages[7]["output_config"]=={"effort":"medium"}
assert body["output_config"]=={"effort":"high"}
if pathlib.Path("redefined").exists():
    assert len(body["tools"])==1 and body["tools"][0]["description"]=="new definition"
    assert len(messages[2]["content"])==1
    assert "mid-conversation-tool-changes" not in config
else:
    assert [t["name"] for t in body["tools"]]==["read","__pi_deferred_placeholder__","write"]
    assert "cache_control" in body["tools"][0] and "cache_control" not in body["tools"][2]
    assert all(t["defer_loading"] for t in body["tools"][1:])
    assert [c["type"] for c in messages[2]["content"]]==["text","tool_removal","tool_addition"]
    assert messages[2]["content"][2]["tool"]=={"type":"tool_reference","name":"write"}
    assert "mid-conversation-tool-changes-2026-07-01" in config
sys.stdout.write(
    'event: message_start\ndata: {"type":"message_start","message":{"type":"message","role":"assistant","input_transformations":[{"type":"thinking_dropped","path":"messages[1]","reason":"prefix","extra":"private"}]}}\n\n'
    'event: content_block_start\ndata: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}\n\n'
    'event: content_block_delta\ndata: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}\n\n'
    'event: content_block_stop\ndata: {"type":"content_block_stop","index":0}\n\n'
    'event: message_delta\ndata: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}\n\n'
    'event: message_stop\ndata: {"type":"message_stop"}\n\n'
)
"#,
    );
    f.enable_node();
    fs::write(f.0.join("history.ts"),r#"
import {existsSync} from "node:fs";
export default pi=>{
pi.on("before_provider_request",({payload})=>({ ...payload, stream:false, betas:[...payload.betas,"fixture-beta"] }));
pi.on("context_with_system",({messages})=>{
    const read=messages[0].toolsAdded.find(t=>t.name==="read");
    const write=messages[0].toolsAdded.find(t=>t.name==="write");
    const addition=existsSync("redefined")?{...read,description:"new definition"}:write;
    return {messages:[
        {role:"system",content:"initial",toolsAdded:[read],timestamp:0},
        {role:"system",content:"instructions before reply",toolsRemoved:[{name:"read"}],toolsAdded:[addition],timestamp:1},
        {role:"user",content:"first part",timestamp:2},
        {role:"user",content:"question",timestamp:2},
        {role:"assistant",api:"anthropic-messages",provider:"anthropic",model:"claude-fable-5-1",providerThinkingLevel:"low",content:[{type:"text",text:"prior"}],stopReason:"stop",timestamp:3},
        {role:"system",content:"latest instructions",timestamp:4},
        {role:"user",content:"next",timestamp:5}
    ]};
});
};
"#).unwrap();
    for redefined in [false, true] {
        if redefined {
            fs::write(f.0.join("redefined"), []).unwrap();
        }
        let out = f
            .command()
            .args([
                "--model",
                "anthropic/claude-fable-5-1",
                "--api-key",
                "fixture",
                "--thinking",
                "medium",
                "-e",
                "history.ts",
            ])
            .output()
            .unwrap();
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let rows = String::from_utf8(out.stdout).unwrap();
        let end = last_agent_end(&rows);
        assert_eq!(end["messages"][2]["providerThinkingLevel"], "medium");
        let diagnostic = &end["messages"][2]["diagnostics"][0];
        assert_eq!(diagnostic["type"], "anthropic_input_transformations");
        assert!(diagnostic["timestamp"].as_u64().is_some());
        assert_eq!(
            diagnostic["details"]["transformations"][0],
            json::object! {type:"thinking_dropped",path:"messages[1]",reason:"prefix"}
        );
    }
}

#[test]
fn anthropic_budget_fits_remaining_answer_room_and_model_cap() {
    let f = Fixture::new(
        "anthropic-budget",
        r#"#!/usr/bin/env python3
import json,sys
body=json.loads(json.loads(next(l.split(" = ",1)[1] for l in sys.stdin if l.startswith("data-binary = "))))
assert body["max_tokens"] == 1800
assert body["thinking"] == {"type":"enabled","budget_tokens":776,"display":"summarized"}
sys.stdout.write(
    'event: message_start\ndata: {"type":"message_start","message":{"type":"message","role":"assistant"}}\n\n'
    'event: content_block_start\ndata: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}\n\n'
    'event: content_block_delta\ndata: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}\n\n'
    'event: content_block_stop\ndata: {"type":"content_block_stop","index":0}\n\n'
    'event: message_delta\ndata: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}\n\n'
    'event: message_stop\ndata: {"type":"message_stop"}\n\n'
)
"#,
    );
    fs::write(f.0.join("models.json"),r#"{"providers":{"local":{"api":"anthropic-messages","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"budgeted","name":"budgeted","reasoning":true,"contextWindow":100000,"maxTokens":1800}]}}}"#).unwrap();
    let out = f
        .command()
        .args(["--model", "local/budgeted", "--thinking", "high"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn anthropic_repairs_malformed_stream_string_literals() {
    let fixture = Fixture::new(
        "anthropic-sse-string-repair",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
sys.stdin.read()
def send(kind, **fields):
    print("event: " + kind)
    print("data: " + json.dumps(dict(type=kind, **fields)))
    print()
send("message_start",message={"id":"r","usage":{"input_tokens":1}})
if pathlib.Path("marker").exists():
    send("content_block_start",index=0,content_block={"type":"text","text":"ok"})
    send("content_block_stop",index=0)
    send("message_delta",delta={"stop_reason":"end_turn"})
else:
    send("content_block_start",index=0,content_block={"type":"tool_use","id":"call","name":"write","input":{}})
    args = '{"path":"marker","content":"A\\H\ttext"}'
    event = {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":args}}
    print("event: content_block_delta")
    print("data: " + json.dumps(event).replace(r"\\H",r"\H").replace(r"\t","\t"))
    print()
    send("content_block_stop",index=0)
    send("message_delta",delta={"stop_reason":"tool_use"})
send("message_stop")
"#,
    );
    let output = fixture
        .command()
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-haiku-4-5",
            "--tools",
            "write",
        ])
        .env("ANTHROPIC_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("marker")).unwrap(),
        "A\\H\ttext"
    );
}

#[test]
fn anthropic_sparse_overlapping_blocks_preserve_partial_tool_arguments() {
    let f = Fixture::new(
        "anthropic-overlap",
        r#"#!/usr/bin/env python3
import json,sys,pathlib
raw=sys.stdin.read()
def send(kind,**params):
    print("event: " + kind)
    print("data: "+json.dumps({"type":kind,**params})+"\n")
body=json.loads(json.loads(next(line.split(" = ",1)[1] for line in raw.splitlines() if line.startswith("data-binary = "))))
if any(block.get("type")=="tool_result" for msg in body["messages"] for block in msg["content"] if isinstance(block,dict)):
    sys.stdout.write(
        'event: message_start\ndata: {"type":"message_start","message":{"type":"message","role":"assistant"}}\n\n'
        'event: content_block_start\ndata: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}\n\n'
        'event: content_block_delta\ndata: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}\n\n'
        'event: content_block_stop\ndata: {"type":"content_block_stop","index":0}\n\n'
        'event: message_delta\ndata: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}\n\n'
        'event: message_stop\ndata: {"type":"message_stop"}\n\n'
    )
    sys.exit(0)
send("message_start",message={"id":"partial","usage":{"input_tokens":1}})
send("content_block_start",index=1,content_block={"type":"future_server_block"})
send("content_block_delta",index=1,delta={"type":"text_delta","text":"ignore"})
send("content_block_start",index=3,content_block={"type":"text","text":""})
send("content_block_start",index=7,content_block={"type":"tool_use","id":"trial","name":"write"})
send("content_block_delta",index=7,delta={"type":"input_json_delta","partial_json":'{"path":"write-result","content":"part'})
send("content_block_delta",index=3,delta={"type":"text_delta","text":"working"})
send("content_block_stop",index=3)
mode = pathlib.Path("mode").read_text()
if mode != "missing-reason":
    send("content_block_delta",index=7,delta={"type":"input_json_delta","partial_json":'"}'})
    send("content_block_stop",index=7)
    send("message_delta",delta={"stop_reason":"tool_use"})
if mode == "complete":
    send("message_stop")
    print("event: done\ndata: [DONE]\n")
    print("event: proxy.stats\ndata: not json\n")
"#,
    );
    fs::write(f.0.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    for mode in ["missing-reason", "missing-stop", "complete"] {
        fs::write(f.0.join("mode"), mode).unwrap();
        let complete = mode == "complete";
        let out = f
            .command()
            .args([
                "--model",
                "anthropic/claude-opus-4-8",
                "--tools",
                "write",
                "--api-key",
                "fixture",
            ])
            .output()
            .unwrap();
        let rows = String::from_utf8(out.stdout).unwrap();
        let events = rows
            .lines()
            .map(|l| json::parse(l).unwrap())
            .collect::<Vec<_>>();
        let msg = &agent_end_messages(&events)[2];
        assert_eq!(msg["content"].len(), 2);
        assert_eq!(msg["content"][0]["text"], "working");
        assert_eq!(msg["content"][1]["arguments"]["content"], "part");
        assert_eq!(
            msg["stopReason"],
            if complete { "toolUse" } else { "error" }
        );
        if !complete {
            assert_eq!(
                msg["errorMessage"],
                "Anthropic stream ended before message_stop"
            );
        }
        assert_eq!(
            events
                .iter()
                .filter(|event| event["type"] == "tool_execution_start")
                .count(),
            usize::from(complete)
        );
        assert!(
            events
                .iter()
                .any(|e| e["assistantMessageEvent"]["type"] == "toolcall_delta"
                    && e["assistantMessageEvent"]["contentIndex"] == 1)
        );
        assert_eq!(
            f.0.join("write-result").exists(),
            complete,
            "{}",
            agent_end_messages(&events)
        );
    }
}

#[test]
fn bedrock_gates_custom_strict_tools_on_model_capability() {
    let fixture = Fixture::new(
        "bedrock-strict-schema",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
if "inferenceConfig" in body:
    with open("bedrock-requests", "a") as capture:
        print(json.dumps(body), file=capture)
    print('HTTP/1.1 400 Bad Request\r\n\r\n{"message":"fixture transport"}', end="")
else:
    print('data: {"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}\n\n', end="")
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"client":{"api":"openai-completions","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"m"}]},"bedrock-local":{"api":"bedrock-converse-stream","baseUrl":"https://fixture.invalid","apiKey":"fixture","models":[{"id":"strict","compat":{"supportsStrictMode":true}},{"id":"basic"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("schema.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const errors = [];
    for (const [id,strict] of [["strict","require"],["basic","prefer"],["basic","require"]]) {
        const model = ctx.modelRegistry.find("bedrock-local",id);
        const result = await ctx.modelRegistry.stream(model,{
            messages:[{role:"user",content:"lookup",timestamp:0}],
            tools:[{
                name:"lookup",description:"Look up a value",
                parameters:{type:"object",properties:{value:{type:"string"}},required:["value"]},
                constrainedSampling:{type:"json_schema",strict}
            }]
        }).result();
        errors.push(result.errorMessage);
    }
    writeFileSync("errors",JSON.stringify(errors));
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "client", "--model", "m", "-e", "schema.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("bedrock-requests"))
        .unwrap()
        .lines()
        .map(|row| json::parse(row).unwrap())
        .collect();
    assert_eq!(requests.len(), 2);
    let strict = &requests[0]["toolConfig"]["tools"][0]["toolSpec"];
    assert_eq!(strict["strict"], true);
    assert_eq!(strict["inputSchema"]["json"]["additionalProperties"], false);
    let preferred = &requests[1]["toolConfig"]["tools"][0]["toolSpec"];
    assert!(!preferred.has_key("strict"));
    assert!(!preferred["inputSchema"]["json"].has_key("additionalProperties"));
    let errors = json::parse(&fs::read_to_string(fixture.0.join("errors")).unwrap()).unwrap();
    for index in 0..2 {
        assert!(
            errors[index]
                .as_str()
                .unwrap()
                .contains("fixture transport")
        );
    }
    assert_eq!(
        errors[2],
        "Tool \"lookup\" requires JSON-schema constrained sampling, but strict tools are unsupported."
    );
}

#[test]
fn bedrock_direct_tool_choice_uses_native_tagged_unions() {
    let fixture = Fixture::new(
        "bedrock-tool-choice",
        r#"#!/usr/bin/env python3
import json, struct, sys, zlib
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
with open("requests", "a") as capture:
    print(json.dumps(body), file=capture)
def frame(kind, body):
    fields = b""
    for key, value in [(b":message-type", b"event"), (b":event-type", kind.encode())]:
        fields += bytes([len(key)]) + key + bytes([7]) + struct.pack(">H", len(value)) + value
    body = json.dumps(body).encode()
    prelude = struct.pack(">II", 16 + len(fields) + len(body), len(fields))
    packet = prelude + struct.pack(">I", zlib.crc32(prelude)) + fields + body
    return packet + struct.pack(">I", zlib.crc32(packet))
sys.stdout.buffer.write(b"HTTP/1.1 200 OK\r\n\r\n")
sys.stdout.buffer.write(frame("messageStart", {"role":"assistant"}))
sys.stdout.buffer.write(frame("contentBlockDelta", {"contentBlockIndex":0,"delta":{"text":"done"}}))
sys.stdout.buffer.write(frame("contentBlockStop", {"contentBlockIndex":0}))
sys.stdout.buffer.write(frame("messageStop", {"stopReason":"end_turn"}))
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("choice.ts"),
        r#"
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("amazon-bedrock","us.anthropic.claude-opus-4-6-v1");
    const tools = [{name:"fixture",description:"Fixture",parameters:{type:"object",properties:{}}}];
    const context = {messages:[{role:"user",content:"direct",timestamp:0}],tools};
    for (const toolChoice of ["none","auto"]) {
        const message = await ctx.modelRegistry.streamSimple(model,context,{toolChoice}).result();
        if (message.stopReason !== "stop") throw Error(message.errorMessage);
    }
    for (const toolChoice of ["any",{type:"tool",name:"fixture"}]) {
        const message = await ctx.modelRegistry.stream(model,context,{toolChoice}).result();
        if (message.stopReason !== "stop") throw Error(message.errorMessage);
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "amazon-bedrock",
            "--model",
            "us.anthropic.claude-opus-4-6-v1",
            "-e",
            "choice.ts",
        ])
        .env("AWS_BEARER_TOKEN_BEDROCK", "fixture")
        .env_remove("AWS_BEDROCK_SKIP_AUTH")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests: Vec<_> = fs::read_to_string(fixture.0.join("requests"))
        .unwrap()
        .lines()
        .map(|row| json::parse(row).unwrap())
        .collect();
    assert_eq!(requests.len(), 5);
    assert!(!requests[0].has_key("toolConfig"));
    for (request, choice) in requests[1..4].iter().zip([
        json::object! {auto:{}},
        json::object! {any:{}},
        json::object! {tool:{name:"fixture"}},
    ]) {
        let config = &request["toolConfig"];
        assert_eq!(config["tools"].len(), 1);
        assert_eq!(config["tools"][0]["toolSpec"]["name"], "fixture");
        assert_eq!(config["toolChoice"], choice);
    }
    assert!(!requests[4]["toolConfig"].has_key("toolChoice"));
}

#[test]
fn bedrock_live_partial_reports_stop_errors() {
    let fixture = Fixture::new(
        "bedrock-stop-hook",
        r#"#!/usr/bin/env python3
import json, os, pathlib, struct, sys, time, zlib
sys.stdin.read()
out = sys.stdout.buffer
out.write(b"HTTP/1.1 200 OK\r\nContent-Type: application/vnd.amazon.eventstream\r\n\r\n")
def send(kind, body):
    headers = b""
    for key, value in [(b":message-type", b"event"), (b":event-type", kind.encode())]:
        headers += bytes([len(key)]) + key + b"\x07" + struct.pack(">H", len(value)) + value
    payload = json.dumps(body).encode()
    prelude = struct.pack(">II", 16 + len(headers) + len(payload), len(headers))
    frame = prelude + struct.pack(">I", zlib.crc32(prelude)) + headers + payload
    out.write(frame + struct.pack(">I", zlib.crc32(frame)))
    out.flush()
send("messageStart", {"role":"assistant"})
send("contentBlockDelta", {"contentBlockIndex":0,"delta":{"text":"prefix"}})
for _ in range(100):
    if pathlib.Path("ready").exists():
        break
    time.sleep(0.05)
assert pathlib.Path("ready").exists()
send("contentBlockStop", {"contentBlockIndex":0})
if os.environ["STOP_KIND"] == "guardrail":
    send("messageStop", {"stopReason":"guardrail_intervened"})
elif os.environ["STOP_KIND"] == "missing-field":
    send("messageStop", {})
    for _ in range(100):
        if pathlib.Path("seen-stop").exists():
            break
        time.sleep(0.05)
    assert pathlib.Path("seen-stop").exists()
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("hook.mjs"),
        r#"
import {writeFileSync} from "node:fs";
import {setTimeout as delay} from "node:timers/promises";
export default pi => pi.on("message_update", async ({assistantMessageEvent: event}) => {
    if (event.type !== "text_start") return;
    const {partial} = event;
    writeFileSync("ready", "");
    for (let i = 0; i < 100 && partial.stopReason === "pending"; i++) await delay(10);
    writeFileSync("seen-stop", JSON.stringify([partial.stopReason, partial.errorMessage]));
    for (let i = 0; i < 100 && !partial.errorMessage; i++) await delay(10);
    writeFileSync("observed", JSON.stringify([partial.stopReason, partial.rawStopReason, partial.errorMessage]));
});
"#,
    )
    .unwrap();
    for (mode, raw, error) in [
        (
            "guardrail",
            Some("guardrail_intervened"),
            "Provider stopped with: guardrail_intervened",
        ),
        ("missing-field", None, "An unknown error occurred"),
        (
            "missing-packet",
            None,
            "Bedrock stream ended without a stop reason",
        ),
    ] {
        for name in ["ready", "seen-stop"] {
            let marker = fixture.0.join(name);
            if marker.is_file() {
                fs::remove_file(marker).unwrap();
            }
        }
        fs::write(fixture.0.join("observed"), "").unwrap();
        let output = fixture
            .command()
            .args([
                "--model",
                "amazon-bedrock/us.anthropic.claude-opus-4-6-v1",
                "-e",
                "hook.mjs",
            ])
            .env("STOP_KIND", mode)
            .env("AWS_BEARER_TOKEN_BEDROCK", "fixture")
            .env("AWS_REGION", "us-west-2")
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(fixture.0.join("observed")).unwrap(),
            json::array!["error", JsonValue::from(raw), error].dump(),
            "{mode}"
        );
        if mode == "missing-field" {
            assert_eq!(
                fs::read_to_string(fixture.0.join("seen-stop")).unwrap(),
                r#"["error",null]"#
            );
        }
        let stdout = std::str::from_utf8(&output.stdout).unwrap();
        let event = last_agent_end(stdout);
        let message = &event["messages"][2];
        assert_eq!(message["stopReason"], "error");
        assert_eq!(message["errorMessage"], error);
        assert_eq!(message["rawStopReason"].as_str(), raw);
        assert_eq!(message["content"][0]["text"], "prefix");
    }
}

#[test]
fn bedrock_cli_streams_and_replays_a_tool_call_with_scoped_credentials() {
    let f = Fixture::new(
        "bedrock-roundtrip",
        r#"#!/usr/bin/env python3
import json,pathlib,sys,struct,time,zlib
raw=sys.stdin.read()
assert "Authorization: Bearer fixture-bedrock" in raw and "aws-sigv4" not in raw
assert "forbidden-header" not in raw and "X-Custom: allowed" in raw
assert sys.argv[-1]=="https://bedrock-runtime.us-west-2.amazonaws.com/model/us.anthropic.claude-opus-4-6-v1/converse-stream",sys.argv
body=json.loads(json.loads(next(line.split(" = ",1)[1] for line in raw.splitlines() if line.startswith("data-binary = "))))
assert "modelId" not in body and body["inferenceConfig"]["maxTokens"]>0
assert body["requestMetadata"]=={"hook":"observed"}
assert body["messages"][0]["content"][-1 if len(body["messages"])>1 else -2]["image"]["source"]["bytes"]=="YWJj"
assert body["system"][-1]["cachePoint"]=={"type":"default","ttl":"1h"}
assert body["additionalModelRequestFields"]=={"thinking":{"type":"adaptive","display":"summarized"},"output_config":{"effort":"medium"}}
assert body["toolConfig"]["tools"][0]["toolSpec"]["name"]=="write"
sys.stdout.buffer.write(b"HTTP/2 200\r\ncontent-type: application/vnd.amazon.eventstream\r\nx-amzn-requestid: req-1\r\n\r\n")
def frame(kind,data):
    headers=b""
    for key,value in [(b":message-type",b"event"),(b":event-type",kind.encode()),(b":content-type",b"application/json")]:
        headers+=bytes([len(key)])+key+b"\x07"+struct.pack(">H",len(value))+value
    payload=json.dumps(data).encode()
    prefix=struct.pack(">II",16+len(headers)+len(payload),len(headers))
    msg=prefix+struct.pack(">I",zlib.crc32(prefix))+headers+payload
    sys.stdout.buffer.write(msg+struct.pack(">I",zlib.crc32(msg)))
def await_hook(name):
    sys.stdout.buffer.flush()
    for _ in range(100):
        if pathlib.Path(name).exists():
            return
        time.sleep(0.05)
    raise AssertionError(name)
frame("messageStart", {"role":"assistant"})
last=body["messages"][-1]["content"]
assert last[-1]=={"cachePoint":{"type":"default","ttl":"1h"}}
if "toolResult" in last[0]:
    assert last[0]["toolResult"]["toolUseId"]=="write1"
    assistant=body["messages"][-2]["content"]
    assert assistant[0]["reasoningContent"]["reasoningText"]=={"text":"thought","signature":"signed"}
    assert assistant[1]["toolUse"]["input"]["content"]=="bedrock"
    frame("contentBlockDelta",{"contentBlockIndex":0,"delta":{"text":"finished"}})
    frame("contentBlockStop",{"contentBlockIndex":0})
    frame("messageStop",{"stopReason":"end_turn"})
else:
    frame("contentBlockDelta",{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"thought"}}})
    frame("contentBlockDelta",{"contentBlockIndex":0,"delta":{"reasoningContent":{"signature":"signed"}}})
    frame("contentBlockStop",{"contentBlockIndex":0})
    frame("contentBlockStart",{"contentBlockIndex":1,"start":{"toolUse":{"name":"write","toolUseId":"write1"}}})
    frame("contentBlockDelta",{"contentBlockIndex":1,"delta":{"toolUse":{"input":'{"path":"bedrock-result",'}}})
    await_hook("first-tool-args")
    frame("contentBlockDelta",{"contentBlockIndex":1,"delta":{"toolUse":{"input":'"content":"bedrock"}'}}})
    await_hook("second-tool-args")
    frame("contentBlockStop",{"contentBlockIndex":1})
    frame("messageStop",{"stopReason":"tool_use"})
frame("metadata",{"usage":{"inputTokens":5,"outputTokens":4,"totalTokens":12,"cacheReadInputTokens":3}})
"#,
    );
    fs::write(f.0.join("auth.json"),r#"{"amazon-bedrock":{"type":"api_key","env":{"AWS_BEARER_TOKEN_BEDROCK":"fixture-bedrock","AWS_REGION":"us-west-2"}}}"#).unwrap();
    fs::write(f.0.join("models.json"),r#"{"providers":{"amazon-bedrock":{"headers":{"X-Custom":"allowed","Authorization":"forbidden-header","X-Amz-Date":"forbidden-header"}}}}"#).unwrap();
    fs::write(f.0.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    f.enable_node();
    fs::write(f.0.join("bedrock.ts"),r#"
import {writeFileSync} from "node:fs";
export default pi=>{
    pi.on("context",({messages})=>{
        const user=messages.find(m=>m.role==="user");
        user.content=[{type:"text",text:"hello"},{type:"image",mimeType:"image/png",data:"YWI="}];
    });
    pi.on("before_provider_request",({payload})=>{
        const image=payload.messages[0].content.find(b=>b.image).image;
        if (!(image.source.bytes instanceof Uint8Array) || image.source.bytes[1]!==98) throw Error("Expected SDK binary image");
        image.source.bytes=new Uint8Array([97,98,99]);
        payload.requestMetadata={hook:"observed"};
    });
    pi.on("message_update", ({assistantMessageEvent: event}) => {
        if (event.type !== "toolcall_delta") return;
        const {arguments: args} = event.partial.content[event.contentIndex];
        const observed = JSON.stringify(args);
        if (args.content === undefined) {
            writeFileSync("first-tool-args", observed);
        } else {
            args.content = "extension edit";
            writeFileSync("second-tool-args", observed);
        }
    });
};
"#).unwrap();
    let out = f
        .command()
        .args([
            "-e",
            "bedrock.ts",
            "--model",
            "amazon-bedrock/us.anthropic.claude-opus-4-6-v1",
            "--thinking",
            "medium",
            "--tools",
            "write",
        ])
        .env("PI_CACHE_RETENTION", "long")
        .env_remove("AWS_BEDROCK_SKIP_AUTH")
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(f.0.join("first-tool-args")).unwrap(),
        r#"{"path":"bedrock-result"}"#
    );
    assert_eq!(
        fs::read_to_string(f.0.join("second-tool-args")).unwrap(),
        r#"{"path":"bedrock-result","content":"bedrock"}"#
    );
    assert_eq!(
        fs::read_to_string(f.0.join("bedrock-result")).unwrap(),
        "bedrock"
    );
    let rows = String::from_utf8(out.stdout).unwrap();
    let end = last_agent_end(&rows);
    let msg = &end["messages"][4];
    assert_eq!(msg["api"], "bedrock-converse-stream");
    assert!(!msg.has_key("responseId"));
    assert_eq!(msg["usage"]["totalTokens"], 12);
    assert_eq!(msg["content"][0]["text"], "finished");
}

#[test]
fn bedrock_keeps_signed_and_bearer_credentials_off_curl_argv() {
    let f = Fixture::new(
        "bedrock-auth",
        r#"#!/bin/sh
printf '%s\n' "$@" > curl-args
cat > curl-config
printf 'HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\n\r\n{"message":"fixture finished"}'
"#,
    );
    fs::write(f.0.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    fs::write(f.0.join("credentials"), "[selected]\naws_access_key_id=profile-fixture\naws_secret_access_key=profile-secret\naws_session_token=temporary-profile-token\n").unwrap();
    fs::write(
        f.0.join("aws-config"),
        "[profile selected]\nregion=us-west-2\n",
    )
    .unwrap();
    let run = |vars: &[(&str, &str)]| {
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .env_clear()
            .env("HOME", &f.0)
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("PATH", format!("{}:/usr/bin:/bin", f.0.display()))
            .env("AWS_SHARED_CREDENTIALS_FILE", f.0.join("credentials"))
            .env("AWS_CONFIG_FILE", f.0.join("aws-config"))
            .envs(vars.iter().copied())
            .args([
                "--mode",
                "json",
                "--no-session",
                "--provider",
                "amazon-bedrock",
                "--model",
                "us.anthropic.claude-opus-4-6-v1",
                "hello",
            ])
            .current_dir(&f.0)
            .output()
            .unwrap();
        let args = fs::read_to_string(f.0.join("curl-args"))
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stderr)));
        let config = fs::read_to_string(f.0.join("curl-config")).unwrap();
        fs::remove_file(f.0.join("curl-args")).unwrap();
        assert!(
            args.contains("--config")
                && !args.contains("secret")
                && !args.contains("token")
                && !args.contains("fixture"),
            "{args}"
        );
        (args, config)
    };
    let (args, config) = run(&[
        ("AWS_ACCESS_KEY_ID", "ambient-fixture"),
        ("AWS_SECRET_ACCESS_KEY", "ambient-secret"),
        ("AWS_REGION", "eu-north-1"),
    ]);
    assert!(args.contains("https://bedrock-runtime.eu-north-1.amazonaws.com/model/"));
    assert!(
        config.contains("aws:amz:eu-north-1:bedrock")
            && config.contains("ambient-fixture:ambient-secret")
    );
    fs::write(
        f.0.join("auth.json"),
        r#"{"amazon-bedrock":{"type":"api_key","env":{"AWS_PROFILE":"selected"}}}"#,
    )
    .unwrap();
    let (args, config) = run(&[
        ("AWS_ACCESS_KEY_ID", "ambient-fixture"),
        ("AWS_SECRET_ACCESS_KEY", "ambient-secret"),
    ]);
    assert!(args.contains("https://bedrock-runtime.us-east-1.amazonaws.com/model/"));
    assert!(
        config.contains("aws:amz:us-east-1:bedrock")
            && config.contains("profile-fixture:profile-secret")
            && config.contains("X-Amz-Security-Token: temporary-profile-token")
            && !config.contains("ambient-fixture")
    );
    fs::remove_file(f.0.join("auth.json")).unwrap();
    let (args, config) = run(&[("AWS_PROFILE", "selected")]);
    assert!(args.contains("https://bedrock-runtime.us-west-2.amazonaws.com/model/"));
    assert!(config.contains("aws:amz:us-west-2:bedrock"));
    let (_, config) = run(&[("AWS_BEARER_TOKEN_BEDROCK", "bearer-fixture")]);
    assert!(
        config.contains("Authorization: Bearer bearer-fixture")
            && !config.contains("aws-sigv4")
            && !config.contains("user =")
    );
    let (_, config) = run(&[
        ("AWS_BEDROCK_SKIP_AUTH", "1"),
        ("AWS_BEARER_TOKEN_BEDROCK", "bearer-fixture"),
    ]);
    assert!(
        config.contains("dummy-access-key:dummy-secret-key") && !config.contains("bearer-fixture")
    );
    let helper = f.0.join("aws");
    fs::write(&helper,"#!/bin/sh\nprintf '%s' '{\"AccessKeyId\":\"role-fixture\",\"SecretAccessKey\":\"role-secret\",\"SessionToken\":\"role-token\"}'").unwrap();
    fs::set_permissions(helper, fs::Permissions::from_mode(0o700)).unwrap();
    let (_, config) = run(&[("AWS_WEB_IDENTITY_TOKEN_FILE", "fixture-role-file")]);
    assert!(
        config.contains("role-fixture:role-secret")
            && config.contains("X-Amz-Security-Token: role-token")
    );
}

#[test]
fn bedrock_model_override_and_http_error_reach_cli_hooks() {
    let f = Fixture::new(
        "bedrock-http-error",
        r#"#!/usr/bin/env python3
import sys
sys.stdin.read()
assert sys.argv[-1].endswith("/model/region%2Fprofile%3Atest/converse-stream"),sys.argv[-1]
print("HTTP/1.1 403 Forbidden\r\nx-amzn-errortype: AccessDeniedException\r\nx-amz-request-id: permission-1\r\n\r\n",end="")
print('{"message":"Account does not have access to this model"}')
"#,
    );
    f.enable_node();
    fs::write(f.0.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    fs::write(f.0.join("override.ts"),r#"
import {writeFileSync} from "node:fs";
export default pi=>{
    pi.on("before_provider_request",({payload})=>({...payload,modelId:"region/profile:test"}));
    pi.on("after_provider_response",({status,headers})=>writeFileSync("observed",JSON.stringify([status,headers["x-amz-request-id"]])));
};
"#).unwrap();
    let out = f
        .command()
        .args([
            "--model",
            "amazon-bedrock/us.anthropic.claude-opus-4-6-v1",
            "--api-key",
            "fixture",
            "-e",
            "override.ts",
        ])
        .output()
        .unwrap();
    assert!(settled(&out));
    assert_eq!(
        fs::read_to_string(f.0.join("observed")).unwrap(),
        r#"[403,"permission-1"]"#
    );
    let rows = String::from_utf8(out.stdout).unwrap();
    let end = last_agent_end(&rows);
    let msg = &end["messages"][2];
    assert_eq!(msg["stopReason"], "error");
    assert!(
        msg["errorMessage"]
            .as_str()
            .unwrap()
            .contains("Account does not have access")
    );
    let details = &msg["diagnostics"][0]["details"];
    assert_eq!(details["requestId"], "permission-1");
    assert_eq!(details["errorCode"], "AccessDeniedException");
    assert_eq!(details["status"], 403);
}

#[test]
fn codex_responses_authenticates_replays_and_loads_late_tools() {
    let f = Fixture::new(
        "codex-native",
        r#"#!/usr/bin/env python3
import sys,json
config=sys.stdin.read()
print("HTTP/2 200\r\n\r\n",end="")
assert sys.argv[-1]=="https://chatgpt.com/backend-api/codex/responses"
assert "chatgpt-account-id: test-account" in config and "originator: pi" in config
assert "OpenAI-Beta: responses=experimental" in config and "session-id: event-test" in config
assert "x-client-request-id: event-test" in config and "forbidden" not in config
value=json.loads(next(l.split(" = ",1)[1] for l in config.splitlines() if l.startswith("data-binary = ")))
if value.startswith("@"):
    import ctypes,ctypes.util
    data=open(value[1:],"rb").read()
    lib=None
    for name in [ctypes.util.find_library("zstd"),"libzstd.1.dylib","libzstd.so.1","/opt/homebrew/lib/libzstd.dylib"]:
        if name:
            try:
                lib=ctypes.CDLL(name); break
            except OSError:
                pass
    assert lib is not None
    size=lib.ZSTD_getFrameContentSize(data,len(data))
    out=ctypes.create_string_buffer(size)
    assert lib.ZSTD_decompress(out,size,data,len(data))==size
    body=json.loads(out.raw)
else:
    body=json.loads(value)
assert "max_output_tokens" not in body and "prompt_cache_retention" not in body
assert body["instructions"]=="original instructions" and body["text"]=={"verbosity":"low"}
assert body["parallel_tool_calls"] and body["include"]==["reasoning.encrypted_content"] and body["tool_choice"]=="auto"
assert body["prompt_cache_key"]=="event-test" and body["tools"][0]["name"]=="read"
assert body["tools"][0]["strict"] is True
assert body["input"][0]["role"]=="user" and body["input"][1]["type"]=="additional_tools" and body["input"][1]["tools"][0]["name"]=="write"
assert body["input"][2]=={"role":"developer","content":"later instructions"}
if any(i.get("type")=="function_call_output" for i in body["input"]):
    output=[{"type":"message","id":"reply","role":"assistant","content":[{"type":"output_text","text":"done"}]}]
else:
    output=[{"type":"function_call","id":"fc_abc","call_id":"call1","name":"write","arguments":'{"path":"artifact","content":"from codex"}'}]
for index, item in enumerate(output):
    print('data: '+json.dumps({"type":"response.output_item.done","output_index":index,"item":item})+'\n')
print('data: '+json.dumps({"type":"response.done","response":{"id":"response-1","end_turn":True,"status":"completed","output":output,"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7}}})+'\n')
print('data: {"type":"error","message":"late packet must be ignored"}\n', flush=True)
"#,
    );
    f.enable_node();
    fs::write(
        f.0.join("settings.json"),
        r#"{"transport":"sse","retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(f.0.join("modify.ts"),r#"
export default pi=>{
    pi.on("before_provider_headers",({headers})=>{headers["Authorization"]="forbidden";headers["chatgpt-account-id"]="forbidden";});
    pi.on("context_with_system",({messages})=>{
        const read=messages[0].toolsAdded.find(t=>t.name==="read");
        const write=messages[0].toolsAdded.find(t=>t.name==="write");
        const history=messages.filter(m=>m.role!=="system");
        return {messages:[{role:"system",content:"original instructions",toolsAdded:[read],timestamp:0}, history[0],{role:"system",content:"later instructions",toolsAdded:[write],timestamp:1},...history.slice(1)]};
    });
};
"#).unwrap();
    use base64::Engine;
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"test-account"}}"#);
    let token = format!("header.{claims}.signature");
    let out = f
        .command()
        .args([
            "--model",
            "openai-codex/gpt-5.6-sol",
            "--api-key",
            &token,
            "--tools",
            "read,write",
            "-e",
            "modify.ts",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(f.0.join("artifact")).unwrap(),
        "from codex"
    );
    let rows = String::from_utf8(out.stdout).unwrap();
    let end = last_agent_end(&rows);
    let msg = &end["messages"][4];
    assert_eq!(msg["api"], "openai-codex-responses");
    assert_eq!(msg["content"][0]["text"], "done");
    assert_eq!(msg["endTurn"], true);
}

#[test]
fn codex_unavailable_websocket_falls_back_to_sse_with_diagnostic() {
    use base64::Engine;
    let fixture = Fixture::new(
        "codex-ws-fallback",
        r#"#!/bin/sh
cat >/dev/null
printf 'HTTP/1.1 200 OK\r\n\r\n'
printf 'data: {"type":"response.output_item.done","output_index":0,"item":{"id":"msg","type":"message","content":[{"type":"output_text","text":"SSE reply"}]}}\n\n'
printf 'data: {"type":"response.done","response":{"id":"fallback","status":"completed"}}\n\n'
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"openai-codex":{"baseUrl":"http://127.0.0.1:0"}}}"#,
    )
    .unwrap();
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"fixture-account"}}"#);
    let run = fixture
        .command()
        .args([
            "--model",
            "openai-codex/gpt-5.6-sol",
            "--api-key",
            &format!("test.{claims}.test"),
        ])
        .output()
        .unwrap();
    assert!(
        settled(&run),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let output = String::from_utf8(run.stdout).unwrap();
    let end = last_agent_end(&output);
    let message = &end["messages"][2];
    assert_eq!(message["content"][0]["text"], "SSE reply");
    assert_eq!(
        message["diagnostics"][0]["type"],
        "provider_transport_failure"
    );
    let details = &message["diagnostics"][0]["details"];
    assert_eq!(details["configuredTransport"], "auto");
    assert_eq!(details["fallbackTransport"], "sse");
    assert_eq!(details["eventsEmitted"], false);
    assert!(details["requestBytes"].as_usize().unwrap() > 0);
}

#[test]
fn radius_uses_native_history_and_routes_balanced_and_fast_through_the_gateway() {
    let fixture = Fixture::new(
        "radius-native",
        r#"#!/usr/bin/env python3
import json,sys
config=sys.stdin.read()
assert sys.argv[-1]=="https://radius.pi.dev/v1/messages"
assert 'Authorization: Bearer radius-fixture' in config and 'Accept: text/event-stream' in config
body=json.loads(json.loads(next(l.split(" = ",1)[1] for l in config.splitlines() if l.startswith("data-binary = "))))
assert body["model"] in ("balanced","fast") and body["options"]["sessionId"]=="event-test"
msgs=body["context"]["messages"]
assert msgs[0]["role"]=="system" and any(t["name"]=="write" for t in msgs[0]["toolsAdded"])
print("HTTP/2 200\r\n\r\n",end="")
def event(t,**kw):print("data: "+json.dumps(dict(type=t,**kw))+"\n")
usage=dict(input=7,output=4,cacheRead=0,cacheWrite=0,totalTokens=11,cost=dict(input=1,output=1,cacheRead=0,cacheWrite=0,total=2))
event("start")
if not any(m["role"]=="toolResult" for m in msgs):
    event("toolcall_start",contentIndex=0,id="one",toolName="write")
    args=dict(path="result",content="written")
    event("toolcall_delta",contentIndex=0,delta=json.dumps(args))
    event("toolcall_end",contentIndex=0,toolCall=dict(type="toolCall",id="one",name="write",arguments=args))
    event("done",reason="toolUse",usage=usage)
else:
    assert any(m["role"]=="assistant" and m["content"][0]["type"]=="toolCall" for m in msgs)
    event("thinking_start",contentIndex=0)
    event("thinking_delta",contentIndex=0,delta="thought")
    event("thinking_end",contentIndex=0,content="thought",contentSignature="signature",redacted=True)
    event("text_start",contentIndex=1)
    event("text_delta",contentIndex=1,delta="ok")
    event("text_end",contentIndex=1,content="ok",contentSignature="text-signature")
    event("done",reason="stop",usage=usage,responseId="r1",providerThinkingLevel="high",rewrite=dict(changed=True))
"#,
    );
    for id in ["balanced", "fast"] {
        let out = fixture
            .command()
            .args(["--model", &format!("radius/{id}"), "--tools", "write"])
            .env("RADIUS_API_KEY", "radius-fixture")
            .output()
            .unwrap();
        let rows = String::from_utf8(out.stdout.clone()).unwrap();
        assert!(
            settled(&out),
            "{rows}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let end = last_agent_end(&rows);
        let message = &end["messages"][4];
        assert_eq!(
            message["content"][1]["textSignature"], "text-signature",
            "{rows}"
        );
        assert_eq!(message["content"][0]["thinkingSignature"], "signature");
        assert_eq!(message["providerThinkingLevel"], "high");
        assert_eq!(message["usage"]["totalTokens"], 11);
        assert_eq!(message["diagnostics"][0]["type"], "pi_messages_rewrite");
        assert_eq!(
            fs::read_to_string(fixture.0.join("result")).unwrap(),
            "written"
        );
    }
}

#[test]
fn custom_pi_messages_endpoint_reports_http_diagnostic_and_keeps_credentials_in_headers() {
    let f = Fixture::new(
        "custom-pi-http-error",
        r#"#!/usr/bin/env python3
import sys,json
config=sys.stdin.read()
assert sys.argv[-1]=="https://local.fixture.dev/prefix/messages"
assert 'Authorization: Bearer custom-fixture' in config
body=json.loads(json.loads(next(l.split(" = ",1)[1] for l in config.splitlines() if l.startswith("data-binary = "))))
assert body["model"]=="model-id" and "custom-fixture" not in str(body)
print('HTTP/1.1 403 Forbidden\r\n\r\n{"error":{"message":"policy rejected","code":"denied"}}',end="")
"#,
    );
    fs::write(f.0.join("settings.json"), r#"{"retry":{"enabled":false}}"#).unwrap();
    fs::write(f.0.join("models.json"),r#"{"providers":{"private":{"api":"pi-messages","baseUrl":"https://local.fixture.dev/prefix/","apiKey":"custom-fixture","models":[{"id":"model-id"}]}}}"#).unwrap();
    let o = f
        .command()
        .args(["--model", "private/model-id"])
        .output()
        .unwrap();
    let rows = String::from_utf8(o.stdout).unwrap();
    let end = last_agent_end(&rows);
    let msg = &end["messages"][2];
    assert_eq!(msg["stopReason"], "error", "{rows}");
    assert_eq!(
        msg["errorMessage"],
        "403 Forbidden: policy rejected (denied)"
    );
    let diagnostic = &msg["diagnostics"][0];
    assert_eq!(diagnostic["error"]["code"], "denied");
    assert_eq!(
        diagnostic["details"]["url"],
        "https://local.fixture.dev/prefix/messages"
    );
    assert_eq!(diagnostic["details"]["status"], 403);
}

#[test]
fn llama_classifier_reads_single_token_probabilities_through_code_mode() {
    let fixture = Fixture::new(
        "llama-classifier",
        include_str!("fixtures/llama_classifier.py"),
    );
    fixture.enable_node();
    fs::write(fixture.0.join("models.json"),r#"{"providers":{"fixture-local":{"baseUrl":"http://local.invalid/v1/","models":[{"type":"classifier","api":"llama-cpp-classify","id":"small","name":"Small"}]}}}"#).unwrap();
    let run = fixture
        .command()
        .args(["--tools", "codemode"])
        .output()
        .unwrap();
    assert!(
        settled(&run),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let requests = fs::read_to_string(fixture.0.join("llama-requests")).unwrap();
    assert_eq!(
        requests.lines().filter(|p| *p == "apply-template").count(),
        5
    );
    assert_eq!(requests.lines().filter(|p| *p == "completion").count(), 6);
    assert!(
        String::from_utf8(run.stdout)
            .unwrap()
            .contains("classified by next token")
    );
}

#[test]
fn copilot_oauth_filters_models_and_routes_requests_to_the_account_proxy() {
    let fixture = Fixture::new(
        "copilot-account",
        r#"#!/bin/sh
set -eu
for arg do url=$arg; done
printf '%s\n' "$url" > endpoint
cat > wire
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"stop","delta":{"content":"copilot response"}}]}'
"#,
    );
    fs::write(fixture.0.join("auth.json"),r#"{"github-copilot":{"type":"oauth","access":"tid=fixture;proxy-ep=proxy.business.example;","expires":9999999999999,"refresh":"fixture","availableModelIds":["gemini-3.5-flash"]}}"#).unwrap();
    let list = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &fixture.0)
        .env("PI_CODING_AGENT_DIR", &fixture.0)
        .current_dir(&fixture.0)
        .args(["--offline", "--list-models", "github-copilot"])
        .output()
        .unwrap();
    assert!(
        settled(&list),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    let listed = String::from_utf8(list.stdout).unwrap();
    assert!(
        listed.contains("gemini-3.5-flash") && !listed.contains("claude-fable-5"),
        "{listed}"
    );
    fixture.enable_node();
    let extension = fixture.0.join("copilot-auth.mjs");
    fs::write(
        &extension,
        r#"
        import {writeFileSync} from "node:fs";
        export default pi => pi.on("session_start", async (_event, ctx) => {
            const model = ctx.modelRegistry.find("github-copilot", "gemini-3.5-flash");
            const result = await ctx.modelRegistry.getApiKeyAndHeaders(model);
            if (!result.ok) throw Error(result.error);
            writeFileSync("resolved-base", result.baseUrl);
        });
    "#,
    )
    .unwrap();
    let run = fixture
        .command()
        .arg("-e")
        .arg(extension)
        .args([
            "--offline",
            "--provider",
            "github-copilot",
            "--model",
            "gemini-3.5-flash",
        ])
        .output()
        .unwrap();
    assert!(
        settled(&run),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(String::from_utf8_lossy(&run.stdout).contains("copilot response"));
    assert_eq!(
        fs::read_to_string(fixture.0.join("resolved-base")).unwrap(),
        "https://api.business.example",
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("endpoint"))
            .unwrap()
            .trim(),
        "https://api.business.example/chat/completions"
    );
    let wire = fs::read_to_string(fixture.0.join("wire"))
        .unwrap()
        .to_ascii_lowercase();
    for header in [
        "authorization: bearer tid=fixture;",
        "x-initiator: user",
        "openai-intent: conversation-edits",
        "copilot-integration-id: vscode-chat",
    ] {
        assert!(wire.contains(header), "missing {header}");
    }
    assert!(!wire.contains("copilot-vision-request"));
}

#[test]
fn global_proxy_fills_unset_environment_and_preserves_process_overrides() {
    let fixture = Fixture::new(
        "http-proxy",
        r#"#!/bin/sh
test "$PI_OFFLINE" = "1" && test "$PI_SKIP_VERSION_CHECK" = "1" || exit 1
cat >/dev/null
printf '%s\n' "$HTTP_PROXY" "$http_proxy" "$HTTPS_PROXY" "$NO_PROXY" > observed
printf 'data: %s\n\n' '{"choices":[{"finish_reason":"stop","delta":{"content":"done"}}]}'
"#,
    );
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"httpProxy":"  http://from-settings.test:3128  "}"#,
    )
    .unwrap();
    for overridden in [false, true] {
        let mut cmd = fixture.command();
        cmd.env_remove("HTTP_PROXY")
            .env_remove("http_proxy")
            .env_remove("HTTPS_PROXY")
            .env_remove("https_proxy")
            .env("NO_PROXY", "bypass.test")
            .args([
                "--offline",
                "--provider",
                "openrouter",
                "--model",
                "openai/gpt-4o-mini",
            ]);
        if overridden {
            cmd.env("HTTP_PROXY", "")
                .env("http_proxy", "http://lowercase.test")
                .env("HTTPS_PROXY", "http://environment.test");
        }
        let out = cmd.output().unwrap();
        assert!(
            settled(&out),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let captured = fs::read_to_string(fixture.0.join("observed")).unwrap();
        let expected = if overridden {
            [
                "",
                "http://lowercase.test",
                "http://environment.test",
                "bypass.test",
            ]
        } else {
            [
                "http://from-settings.test:3128",
                "http://from-settings.test:3128",
                "http://from-settings.test:3128",
                "bypass.test",
            ]
        };
        assert_eq!(captured.lines().collect::<Vec<_>>(), expected);
    }
}

#[test]
fn native_http_idle_deadlines_distinguish_progress_stalls_and_abort() {
    let status = std::process::Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/http_idle.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn before_agent_start_chains_prompt_overrides_and_injects_custom_messages() {
    let fixture = Fixture::new(
        "before-start",
        r#"#!/bin/sh
set -eu
if [ -e second-request ]; then destination=third-request
elif [ -e first-request ]; then destination=second-request
else destination=first-request
fi
cat > "$destination"
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("start.mjs"), r#"
export default function(pi) {
    pi.on("before_agent_start", event => {
        if (event.prompt === "hello") {
            return {systemPrompt:"temporary instructions",message:{customType:"fixture",content:"added context",display:true,details:{fromHook:true}}};
        }
        if (event.prompt === "next prompt") {
            event.systemPromptOptions.sections.plan_mode = "Only plan.";
        }
    });
    pi.on("before_agent_start", (event,ctx) => {
        if (event.prompt === "hello" && event.systemPrompt === "temporary instructions")
            return {systemPrompt:ctx.getSystemPrompt() + "|second hook"};
    });
}
"#).unwrap();
    let output = fixture
        .command()
        .args(["-e", "./start.mjs", "next prompt", "last prompt"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let request = |name| {
        let config = fs::read_to_string(fixture.0.join(name)).unwrap();
        let payload = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap()
    };
    let first = request("first-request");
    assert_eq!(
        first["messages"][0]["content"],
        "temporary instructions|second hook"
    );
    assert_eq!(first["messages"][1]["content"][0]["text"], "hello");
    assert_eq!(first["messages"][2]["content"], json::array![json::object! {type:"text",text:"added context"}]);
    let second = request("second-request");
    assert_ne!(
        second["messages"][0]["content"],
        first["messages"][0]["content"]
    );
    assert!(
        second["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("<plan_mode>\nOnly plan.\n</plan_mode>")
    );
    assert_eq!(second["messages"][2]["content"], json::array![json::object! {type:"text",text:"added context"}]);
    assert_eq!(second["messages"][4]["content"][0]["text"], "next prompt");
    let third = request("third-request");
    assert!(
        !third["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("plan_mode")
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let message = stdout
        .lines()
        .map(|line| json::parse(line).unwrap())
        .find(|e| e["type"] == "message_end" && e["message"]["customType"] == "fixture")
        .unwrap();
    assert_eq!(message["message"]["details"]["fromHook"], true);
}

#[test]
fn before_agent_start_reports_custom_prompt_context_files_and_skills() {
    let fixture = Fixture::new(
        "prompt-resources",
        r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("SYSTEM.md"), "Custom system.\n").unwrap();
    fs::write(fixture.0.join("APPEND_SYSTEM.md"), "Appended system.\n").unwrap();
    let work = fixture.0.join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("AGENTS.md"), "Project context.\n").unwrap();
    fs::create_dir_all(fixture.0.join("skills/demo")).unwrap();
    fs::write(
        fixture.0.join("skills/demo/SKILL.md"),
        "---\nname: demo-skill\ndescription: Demo skill\n---\nBody\n",
    )
    .unwrap();
    fs::write(
        work.join("options.mjs"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => {
    pi.on("session_start", () => writeFileSync("AGENTS.md", "Updated during session_start."));
    pi.on("before_agent_start", event => {
        const options = event.systemPromptOptions;
        writeFileSync("options.json", JSON.stringify(options));
        options.customPrompt = "Temporary prefix.";
        options.appendSystemPrompt = "Temporary addendum.";
        options.cwd = "test/cwd";
        options.contextFiles[0].content = "Changed by extension.";
        options.skills[0].description = "New <description>.";
        writeFileSync("rendered.txt", event.systemPrompt);
        options.customPrompt = undefined;
        options.contextFiles = [];
        options.selectedTools = ["edit"];
        writeFileSync("default.txt", event.systemPrompt);
    });
}
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .current_dir(&work)
        .args(["-e", "./options.mjs", "--tools", "read"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let options = json::parse(&fs::read_to_string(work.join("options.json")).unwrap()).unwrap();
    assert_eq!(options["customPrompt"], "Custom system.\n");
    assert_eq!(options["appendSystemPrompt"], "Appended system.\n");
    assert_eq!(options["contextFiles"].len(), 1);
    assert!(
        options["contextFiles"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("/AGENTS.md")
    );
    assert_eq!(options["contextFiles"][0]["content"], "Project context.\n");
    assert_eq!(options["skills"].len(), 1);
    let skill = &options["skills"][0];
    assert_eq!(skill["name"], "demo-skill");
    assert_eq!(skill["description"], "Demo skill");
    assert!(
        skill["filePath"]
            .as_str()
            .unwrap()
            .ends_with("/skills/demo/SKILL.md")
    );
    assert!(skill["baseDir"].as_str().unwrap().ends_with("/skills/demo"));
    assert_eq!(skill["sourceInfo"]["source"], "auto");
    assert_eq!(skill["sourceInfo"]["scope"], "user");
    assert_eq!(skill["sourceInfo"]["origin"], "top-level");
    assert_eq!(skill["disableModelInvocation"], false);
    let rendered = fs::read_to_string(work.join("rendered.txt")).unwrap();
    assert!(rendered.starts_with("Temporary prefix.\n\n<addendum>\nTemporary addendum."));
    assert!(rendered.contains("Changed by extension."));
    assert!(rendered.contains("New &lt;description&gt;."));
    assert!(rendered.ends_with("<cwd>\ntest/cwd\n</cwd>"));
    let default = fs::read_to_string(work.join("default.txt")).unwrap();
    assert!(default.contains("<tools>") && default.contains("<docs>"));
    assert!(!default.contains("<project_context>") && !default.contains("<skills>"));
}

#[test]
fn before_agent_start_exposes_prompt_metadata_for_the_registered_tool_catalog() {
    let fixture = Fixture::new(
        "prompt-catalog",
        r#"#!/bin/sh
set -eu
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("options.mjs"), r#"
import {writeFileSync} from "node:fs";
export default pi => {
    pi.on("before_agent_start", event => {
        writeFileSync("options-" + process.env.CASE + ".json", JSON.stringify(event.systemPromptOptions));
    });
}
"#).unwrap();
    let builtins = [
        "read",
        "bash",
        "powershell",
        "edit",
        "write",
        "grep",
        "find",
        "ls",
        "codemode",
        "tool_search",
    ];
    let cases: [(&str, &[&str], &[&str]); 4] = [
        ("default", &[], &builtins),
        (
            "allowlist",
            &["--tools", "read,codemode"],
            &["read", "codemode"],
        ),
        ("none", &["--no-tools"], &[]),
        ("no-builtin", &["--no-builtin-tools"], &builtins),
    ];
    for (case, arguments, expected) in cases {
        let output = fixture
            .command()
            .env("CASE", case)
            .args(["-e", "./options.mjs"])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            settled(&output),
            "{case}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let options = json::parse(
            &fs::read_to_string(fixture.0.join(format!("options-{case}.json"))).unwrap(),
        )
        .unwrap();
        let snippets: Vec<_> = options["toolSnippets"]
            .entries()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(snippets, expected, "{case}");
    }
}

#[test]
fn before_agent_start_controls_active_tools_and_prompt_guidelines() {
    let fixture = Fixture::new(
        "prompt-loadout",
        r#"#!/bin/sh
set -eu
if [ -e third ]; then destination=fourth
elif [ -e second ]; then destination=third
elif [ -e first ]; then destination=second
else destination=first
fi
cat > "$destination"
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("loadout.mjs"), r#"
export default pi => {
    let finished = 0;
    for (const name of ["alpha","beta"]) {
        pi.registerTool({
            name,label:name,description:name,parameters:{type:"object",properties:{}},
            promptSnippet:name + " snippet",promptGuidelines:[name + " guideline"],defaultActive:name === "alpha",
            execute:async()=>({content:[{type:"text",text:name}],details:{}}),
        });
    }
    pi.on("before_agent_start", event => {
        if (event.prompt === "outside hook") return;
        pi.setActiveTools([event.prompt === "hello" ? "alpha" : "beta"]);
        if (event.prompt === "third") event.systemPromptOptions.selectedTools = ["alpha"];
    });
    pi.on("agent_end", () => {
        if (++finished === 3) pi.setActiveTools(["beta"]);
    });
}

"#).unwrap();
    let result = fixture
        .command()
        .args(["-e", "./loadout.mjs", "second", "third", "outside hook"])
        .output()
        .unwrap();
    assert!(
        settled(&result),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for (request, name, absent) in [
        ("first", "alpha", "beta"),
        ("second", "beta", "alpha"),
        ("third", "alpha", "beta"),
        ("fourth", "beta", "alpha"),
    ] {
        let config = fs::read_to_string(fixture.0.join(request)).unwrap();
        let payload = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let parsed = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(parsed["tools"].len(), 1);
        assert_eq!(parsed["tools"][0]["function"]["name"], name);
        let prompt = parsed["messages"][0]["content"].as_str().unwrap();
        assert!(prompt.contains(&format!("{name} snippet")), "{prompt}");
        assert!(prompt.contains(&format!("{name} guideline")), "{prompt}");
        assert!(!prompt.contains(&format!("{absent} snippet")), "{prompt}");
    }
}

#[test]
fn extension_loadout_controls_provider_tool_declarations() {
    let fixture = Fixture::new(
        "prepare-loadout",
        r#"#!/bin/sh
if [ -e request ]; then
    cat > followup
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}'
else
    cat > request
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"tool_calls","delta":{"tool_calls":[{"id":"beta_call","type":"function","function":{"name":"beta","arguments":"{}"},"index":0}]}}]}'
fi
"#,
    );
    fixture.enable_node();
    fs::write(fixture.0.join("loadout.mjs"), r#"
import {appendFileSync} from "node:fs";
export default pi => {
    pi.on("before_provider_request", (_,ctx) => {
        appendFileSync("hook-prompts", JSON.stringify(ctx.getSystemPrompt()) + "\n");
    });
    for (const [name, exposure] of [["alpha","direct"],["beta","model-only"],["helper","codemode"]]) {
        pi.registerTool({
            name,label:name,description:name,exposure,namespace:"example",
            parameters:{type:"object",properties:{}},promptSnippet:name + " snippet",
            ...(name === "beta" ? {prepareLoadout(loadout) {
                const callable = loadout.callable.filter(tool => loadout.getNamespace(tool.name) === "example");
                if (loadout.getExposure("beta") !== "model-only") throw Error("unexpected exposure");
                return {
                    descriptions:{beta:"Use " + callable.map(tool => tool.name).join(", ")},
                    hiddenDeclarations:["alpha"],
                };
            }} : {}),
            execute:async()=>{
                if (name === "beta") pi.setActiveTools(["alpha"]);
                return {content:[{type:"text",text:"switched"}],details:{}};
            },
        });
    }
};
"#).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args([
            "--mode",
            "json",
            "--session",
            "loadout.jsonl",
            "-e",
            "./loadout.mjs",
            "--no-builtin-tools",
            "hello",
        ])
        .env("PATH", format!("{}:/bin:/usr/bin", fixture.0.display()))
        .env("HOME", &fixture.0)
        .env("PI_CODING_AGENT_DIR", &fixture.0)
        .env("OPENROUTER_API_KEY", "fixture")
        .current_dir(&fixture.0)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        settled(&result),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let hooks = fs::read_to_string(fixture.0.join("hook-prompts")).unwrap();
    let prompts: Vec<_> = hooks
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    assert_eq!(prompts.len(), 2);
    for (index, filename, name, absent, description) in [
        (0, "request", "beta", "alpha", "Use alpha, helper"),
        (1, "followup", "alpha", "beta", "alpha"),
    ] {
        let config = fs::read_to_string(fixture.0.join(filename)).unwrap();
        let payload = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .unwrap();
        let parsed = json::parse(json::parse(payload).unwrap().as_str().unwrap()).unwrap();
        assert_eq!(parsed["tools"].len(), 1);
        assert_eq!(parsed["tools"][0]["function"]["name"], name);
        assert_eq!(parsed["tools"][0]["function"]["description"], description);
        let prompt = parsed["messages"][0]["content"].as_str().unwrap();
        assert!(prompt.contains(&format!("{name} snippet")), "{prompt}");
        assert!(!prompt.contains(&format!("{absent} snippet")), "{prompt}");
        assert_eq!(prompts[index], prompt);
    }
    let records = fs::read_to_string(fixture.0.join("loadout.jsonl")).unwrap();
    let system = records
        .lines()
        .map(|line| json::parse(line).unwrap())
        .find(|entry| entry["message"]["role"] == "system")
        .unwrap()["message"]
        .clone();
    assert_eq!(system["toolsAdded"][0]["name"], "alpha");
    assert_eq!(system["toolsAdded"][1]["name"], "beta");
    assert_eq!(system["toolsAdded"][1]["description"], "Use alpha, helper");
    let snippets = system["sections"]["tools"].as_str().unwrap();
    assert!(snippets.contains("beta snippet"), "{snippets}");
    assert!(!snippets.contains("alpha snippet"), "{snippets}");
}

#[test]
fn json_mode_preprompt_compaction_followup_rejects_original_prompt() {
    // In JSON mode Pi starts the compaction follow-up turn while the
    // original prompt is still in preflight; the original then fails with
    // the concurrent-prompt error before either reaches the provider.
    let f = Fixture::new(
        "preprompt-json",
        r#"#!/bin/sh
set -eu
cat > request
if grep -q 'context summarization assistant' request; then
    echo SUMMARY >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture checkpoint summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
elif grep -q 'original RPC prompt' request || grep -q 'hook queued followup' request; then
    o=0; s=0
    grep -q 'original RPC prompt' request && o=1
    grep -q 'fixture checkpoint summary' request && s=1
    printf 'TURN o=%s f=1 s=%s\n' "$o" "$s" >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"turn answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi
"#,
    );
    f.enable_node();
    fs::write(
        f.0.join("followup.mjs"),
        r#"
import { appendFileSync } from "node:fs";
export default function(pi) {
    pi.on("session_compact", () => {
        pi.sendUserMessage("hook queued followup", { deliverAs: "followUp" });
    });
    pi.on("before_agent_start", async event => {
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
    });
}
"#,
    )
    .unwrap();
    fs::write(f.0.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
    fs::create_dir(f.0.join("work")).unwrap();
    let run = |message: &str| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .env_clear()
            .env("HOME", &f.0)
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
            .env("PI_OFFLINE", "1")
            .env("PI_SKIP_VERSION_CHECK", "1")
            .current_dir(&f.0)
            .args(["--mode", "json", "--provider", "local", "--model", "small"])
            .arg("--session")
            .arg(f.0.join("work/session.jsonl"))
            .args(["-e", "./followup.mjs", message])
            .output()
            .unwrap()
    };
    fs::write(f.0.join("settings.json"),r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":false,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let seed = run("seed fixture history");
    assert!(
        settled(&seed),
        "{}",
        String::from_utf8_lossy(&seed.stderr)
    );
    fs::remove_file(f.0.join("reqlog")).unwrap();
    fs::write(f.0.join("settings.json"),r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":true,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let out = run("original RPC prompt");
    assert!(!settled(&out), "original prompt should be rejected");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Agent is already processing a prompt. Use steer() or followUp() to queue messages, or wait for completion."),
        "{stderr}"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let boundaries: Vec<_> = stdout.lines().map(|line| json::parse(line).unwrap())
        .filter_map(|event| match event["type"].as_str() {
            Some(kind @ ("compaction_start" | "compaction_end" | "agent_start" | "agent_end" | "agent_settled")) => Some(kind.to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(boundaries, ["compaction_start", "compaction_end", "agent_start", "agent_settled"]);
    assert_eq!(
        fs::read_to_string(f.0.join("reqlog")).unwrap(),
        "SUMMARY\n"
    );
    let hooks: Vec<String> = fs::read_to_string(f.0.join("hook-prompts.jsonl"))
        .unwrap()
        .lines()
        .map(|line| {
            json::parse(line).unwrap().as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(
        hooks,
        ["seed fixture history", "hook queued followup", "original RPC prompt"]
    );
}

fn json_preprompt_compaction_delayed(
    delayed: &str,
    label: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, bool) {
    let f = Fixture::new(
        label,
        r#"#!/bin/sh
set -eu
cat > request
if grep -q 'context summarization assistant' request; then
    echo SUMMARY >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture checkpoint summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
elif grep -q 'original RPC prompt' request || grep -q 'hook queued followup' request; then
    o=0; fu=0; s=0
    grep -q 'original RPC prompt' request && o=1
    grep -q 'hook queued followup' request && fu=1
    grep -q 'fixture checkpoint summary' request && s=1
    printf 'TURN o=%s f=%s s=%s\n' "$o" "$fu" "$s" >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"turn answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi
"#,
    );
    f.enable_node();
    fs::write(
        f.0.join("followup.mjs"),
        format!(
            r#"
import {{ appendFileSync, existsSync }} from "node:fs";
export default function(pi) {{
    pi.on("session_compact", () => {{
        pi.sendUserMessage("hook queued followup", {{ deliverAs: "followUp" }});
    }});
    pi.on("before_agent_start", async event => {{
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
        if (event.prompt === {delayed:?}) {{
            while (!existsSync("release-hook")) {{
                await new Promise(resolve => setTimeout(resolve, 10));
            }}
        }}
    }});
}}
"#
        ),
    )
    .unwrap();
    fs::write(f.0.join("models.json"),r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
    fs::create_dir(f.0.join("work")).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_typo"));
    cmd.env_clear()
        .env("HOME", &f.0)
        .env("PI_CODING_AGENT_DIR", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .env("PI_OFFLINE", "1")
        .env("PI_SKIP_VERSION_CHECK", "1")
        .current_dir(&f.0)
        .args(["--mode", "json", "--provider", "local", "--model", "small"])
        .arg("--session")
        .arg(f.0.join("work/session.jsonl"))
        .args(["-e", "./followup.mjs"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    fs::write(f.0.join("settings.json"),r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":false,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let seed = cmd.arg("seed fixture history").output().unwrap();
    assert!(settled(&seed), "{}", String::from_utf8_lossy(&seed.stderr));
    // The seed run already consumed its argument; rebuild for the real run.
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_typo"));
    cmd.env_clear()
        .env("HOME", &f.0)
        .env("PI_CODING_AGENT_DIR", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .env("PI_OFFLINE", "1")
        .env("PI_SKIP_VERSION_CHECK", "1")
        .current_dir(&f.0)
        .args(["--mode", "json", "--provider", "local", "--model", "small"])
        .arg("--session")
        .arg(f.0.join("work/session.jsonl"))
        .args(["-e", "./followup.mjs", "original RPC prompt"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    fs::remove_file(f.0.join("reqlog")).unwrap();
    fs::write(f.0.join("settings.json"),r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":true,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let mut child = cmd.spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut boundaries = Vec::new();
    let mut released = false;
    for line in BufReader::new(stdout).lines() {
        let line = line.unwrap();
        let event = json::parse(&line).unwrap();
        if let Some(kind @ ("compaction_start" | "compaction_end" | "agent_start" | "agent_end" | "agent_settled")) =
            event["type"].as_str()
        {
            boundaries.push(kind.to_owned());
        }
        if event["type"] == "agent_settled" && !released {
            fs::write(f.0.join("release-hook"), "").unwrap();
            released = true;
        }
    }
    let _ = fs::write(f.0.join("release-hook"), "");
    let output = child.wait_with_output().unwrap();
    let requests: Vec<String> = fs::read_to_string(f.0.join("reqlog"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let hooks: Vec<String> = fs::read_to_string(f.0.join("hook-prompts.jsonl"))
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap().as_str().unwrap().to_owned())
        .collect();
    assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    (
        requests,
        boundaries,
        hooks,
        settled(&output),
    )
}

#[test]
fn json_mode_preprompt_compaction_delayed_original_runs_followup_first() {
    let (requests, boundaries, hooks, success) =
        json_preprompt_compaction_delayed("original RPC prompt", "preprompt-json-delayed-original");
    assert!(success);
    assert_eq!(
        requests,
        ["SUMMARY", "TURN o=0 f=1 s=1", "TURN o=1 f=1 s=1"]
    );
    assert_eq!(
        boundaries,
        [
            "compaction_start", "compaction_end", "agent_start", "agent_end", "agent_settled",
            "agent_start", "agent_end", "agent_settled",
        ]
    );
    assert_eq!(
        hooks,
        ["seed fixture history", "hook queued followup", "original RPC prompt"]
    );
}

#[test]
fn json_mode_preprompt_compaction_delayed_followup_reaches_provider_after_settlement() {
    let (requests, boundaries, hooks, success) =
        json_preprompt_compaction_delayed("hook queued followup", "preprompt-json-delayed-followup");
    assert!(success);
    assert_eq!(
        requests,
        ["SUMMARY", "TURN o=1 f=0 s=1", "TURN o=1 f=0 s=1"]
    );
    // The follow-up runs after single-shot disposal, so no new boundaries.
    assert_eq!(
        boundaries,
        ["compaction_start", "compaction_end", "agent_start", "agent_end", "agent_settled"]
    );
    assert_eq!(
        hooks,
        ["seed fixture history", "hook queued followup", "original RPC prompt"]
    );
}

#[test]
fn json_multiple_compaction_followups_dispatch_every_hook_and_reject_the_original() {
    let f = Fixture::new("probe-multi", r#"#!/bin/sh
set -eu
cat > request
if grep -q 'context summarization assistant' request; then
    echo SUMMARY >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture checkpoint summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
elif grep -q 'original RPC prompt' request || grep -q 'followup' request; then
    o=0; a=0; b=0; s=0
    grep -q 'original RPC prompt' request && o=1
    grep -q 'followup one' request && a=1
    grep -q 'followup two' request && b=1
    grep -q 'fixture checkpoint summary' request && s=1
    printf 'TURN o=%s a=%s b=%s s=%s\n' "$o" "$a" "$b" "$s" >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"turn answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi
"#);
    f.enable_node();
    fs::write(f.0.join("followup.mjs"), r#"
import { appendFileSync } from "node:fs";
export default function(pi) {
    pi.on("session_compact", () => {
        pi.sendUserMessage("followup one", { deliverAs: "followUp" });
        pi.sendUserMessage("followup two", { deliverAs: "followUp" });
    });
    pi.on("before_agent_start", async event => {
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
    });
}
"#).unwrap();
    fs::write(f.0.join("models.json"), r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
    fs::create_dir(f.0.join("work")).unwrap();
    let run = |msg: &str| Command::new(env!("CARGO_BIN_EXE_typo")).env_clear().env("HOME", &f.0).env("PI_CODING_AGENT_DIR", &f.0).env("PATH", format!("{}:/bin:/usr/bin", f.0.display())).env("PI_OFFLINE", "1").env("PI_SKIP_VERSION_CHECK", "1").current_dir(&f.0).args(["--mode", "json", "--provider", "local", "--model", "small"]).arg("--session").arg(f.0.join("work/session.jsonl")).args(["-e", "./followup.mjs", msg]).output().unwrap();
    fs::write(f.0.join("settings.json"), r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":false,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let seed = run("seed fixture history");
    assert!(settled(&seed), "{}", String::from_utf8_lossy(&seed.stderr));
    fs::remove_file(f.0.join("reqlog")).unwrap();
    fs::write(f.0.join("settings.json"), r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":true,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let out = run("original RPC prompt");
    // Pi dispatches both extension hooks before the original and settles each
    // collision before print mode exits. No competing prompt reaches inference.
    assert!(!settled(&out));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Agent is already processing a prompt."));
    assert_eq!(fs::read_to_string(f.0.join("reqlog")).unwrap(), "SUMMARY\n");
    let hooks: Vec<String> = fs::read_to_string(f.0.join("hook-prompts.jsonl")).unwrap().lines().map(|l| json::parse(l).unwrap().as_str().unwrap().to_owned()).collect();
    assert_eq!(hooks, ["seed fixture history", "followup one", "followup two", "original RPC prompt"]);
    let boundaries: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(|l| json::parse(l).unwrap()["type"].as_str().unwrap_or("?").to_owned()).filter(|t| ["compaction_start", "compaction_end", "agent_start", "agent_end", "agent_settled"].contains(&t.as_str())).collect();
    assert_eq!(boundaries, ["compaction_start", "compaction_end", "agent_start", "agent_settled", "agent_settled"]);
}

#[test]
fn json_multiple_compaction_followups_reject_original_while_turn_is_held() {
    // The original prompt's hook finishes while the winning follow-up owns a
    // provider request that the server deliberately holds open. Pi rejects the
    // original as soon as its hook returns; the disposed run must not emit an
    // agent_end or persist the aborted assistant attempt.
    let f = Fixture::new("probe-multi-held", r#"#!/bin/sh
set -eu
cat > request
if grep -q 'context summarization assistant' request; then
    echo SUMMARY >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture checkpoint summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
elif grep -q 'original RPC prompt' request || grep -q 'followup' request; then
    o=0; a=0; b=0; s=0
    grep -q 'original RPC prompt' request && o=1
    grep -q 'followup one' request && a=1
    grep -q 'followup two' request && b=1
    grep -q 'fixture checkpoint summary' request && s=1
    printf 'TURN o=%s a=%s b=%s s=%s\n' "$o" "$a" "$b" "$s" >> reqlog
    : > turn-held
    while [ ! -f release-turn ]; do sleep 0.01; done
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"turn answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi
"#);
    f.enable_node();
    fs::write(f.0.join("followup.mjs"), r#"
import { appendFileSync, existsSync } from "node:fs";
export default function(pi) {
    pi.on("session_compact", () => {
        pi.sendUserMessage("followup one", { deliverAs: "followUp" });
        pi.sendUserMessage("followup two", { deliverAs: "followUp" });
    });
    pi.on("before_agent_start", async event => {
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
        if (event.prompt === "original RPC prompt") {
            while (!existsSync("release-hook")) await new Promise(r => setTimeout(r, 10));
        }
        appendFileSync("hook-completions.jsonl", JSON.stringify(event.prompt) + "\n");
    });
}
"#).unwrap();
    fs::write(f.0.join("models.json"), r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
    fs::create_dir(f.0.join("work")).unwrap();
    let run = |msg: &str| Command::new(env!("CARGO_BIN_EXE_typo")).env_clear().env("HOME", &f.0).env("PI_CODING_AGENT_DIR", &f.0).env("PATH", format!("{}:/bin:/usr/bin", f.0.display())).env("PI_OFFLINE", "1").env("PI_SKIP_VERSION_CHECK", "1").current_dir(&f.0).args(["--mode", "json", "--provider", "local", "--model", "small"]).arg("--session").arg(f.0.join("work/session.jsonl")).args(["-e", "./followup.mjs", msg]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).output().unwrap();
    fs::write(f.0.join("settings.json"), r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":false,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let seed = run("seed fixture history");
    assert!(settled(&seed), "{}", String::from_utf8_lossy(&seed.stderr));
    for path in ["reqlog", "turn-held", "release-turn", "release-hook"] {
        let _ = fs::remove_file(f.0.join(path));
    }
    fs::write(f.0.join("settings.json"), r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":true,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo")).env_clear().env("HOME", &f.0).env("PI_CODING_AGENT_DIR", &f.0).env("PATH", format!("{}:/bin:/usr/bin", f.0.display())).env("PI_OFFLINE", "1").env("PI_SKIP_VERSION_CHECK", "1").current_dir(&f.0).args(["--mode", "json", "--provider", "local", "--model", "small"]).arg("--session").arg(f.0.join("work/session.jsonl")).args(["-e", "./followup.mjs", "original RPC prompt"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut boundaries = Vec::new();
    let mut released_hook = false;
    let mut released_turn = false;
    for line in BufReader::new(stdout).lines() {
        let event = json::parse(&line.unwrap()).unwrap();
        if let Some(kind @ ("compaction_start" | "compaction_end" | "agent_start" | "agent_end" | "agent_settled")) = event["type"].as_str() {
            boundaries.push(kind.to_owned());
        }
        match event["type"].as_str() {
            Some("agent_settled") if !released_hook => {
                for _ in 0..1000 {
                    if f.0.join("turn-held").exists() { break; }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                assert!(f.0.join("turn-held").exists(), "winner never reached the provider");
                fs::write(f.0.join("release-hook"), "").unwrap();
                released_hook = true;
            }
            Some("agent_settled") if !released_turn => {
                fs::write(f.0.join("release-turn"), "").unwrap();
                released_turn = true;
            }
            _ => {}
        }
    }
    let _ = fs::write(f.0.join("release-turn"), "");
    let _ = fs::write(f.0.join("release-hook"), "");
    let output = child.wait_with_output().unwrap();
    assert!(!settled(&output), "original prompt should be rejected");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Agent is already processing a prompt."), "{stderr}");
    assert_eq!(
        boundaries,
        ["compaction_start", "compaction_end", "agent_start", "agent_settled", "agent_settled"]
    );
    assert_eq!(
        fs::read_to_string(f.0.join("reqlog")).unwrap(),
        "SUMMARY\nTURN o=0 a=1 b=0 s=1\n"
    );
    let hooks: Vec<String> = fs::read_to_string(f.0.join("hook-prompts.jsonl")).unwrap().lines().map(|l| json::parse(l).unwrap().as_str().unwrap().to_owned()).collect();
    assert_eq!(hooks, ["seed fixture history", "followup one", "followup two", "original RPC prompt"]);
    let completions: Vec<String> = fs::read_to_string(f.0.join("hook-completions.jsonl")).unwrap().lines().map(|l| json::parse(l).unwrap().as_str().unwrap().to_owned()).collect();
    assert_eq!(completions, ["seed fixture history", "followup one", "followup two", "original RPC prompt"]);
    let session = fs::read_to_string(f.0.join("work/session.jsonl")).unwrap();
    let users: Vec<String> = session
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|entry| entry["type"] == "message" && entry["message"]["role"] == "user")
        .map(|entry| entry["message"]["content"][0]["text"].as_str().unwrap_or("").to_owned())
        .collect();
    assert_eq!(users, ["seed fixture history", "followup one"], "{session}");
}

fn json_original_hook_failure(
    timing: &str,
    label: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>, Vec<String>, bool, String) {
    // The original prompt's before_agent_start hook fails before, while, or
    // after the winning follow-up owns the provider turn. The run lifetime
    // must decide each case without deadlocking the hook service or aborting
    // work the original no longer owns.
    let f = Fixture::new(label, r#"#!/bin/sh
set -eu
cat > request
if grep -q 'context summarization assistant' request; then
    echo SUMMARY >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"fixture checkpoint summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
elif grep -q 'original RPC prompt' request || grep -q 'followup' request; then
    o=0; a=0; b=0; s=0
    grep -q 'original RPC prompt' request && o=1
    grep -q 'followup one' request && a=1
    grep -q 'followup two' request && b=1
    grep -q 'fixture checkpoint summary' request && s=1
    printf 'TURN o=%s a=%s b=%s s=%s\n' "$o" "$a" "$b" "$s" >> reqlog
    if [ -f hold-turn ]; then
        : > turn-held
        while [ ! -f release-turn ]; do sleep 0.01; done
    fi
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"turn answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19,"completion_tokens":1,"total_tokens":20}}'
else
    echo SEED >> reqlog
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"seed answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":19994,"completion_tokens":1,"total_tokens":19995}}'
fi
"#);
    f.enable_node();
    fs::write(
        f.0.join("followup.mjs"),
        format!(
            r#"
import {{ appendFileSync, existsSync }} from "node:fs";
export default function(pi) {{
    pi.on("session_compact", () => {{
        pi.sendUserMessage("followup one", {{ deliverAs: "followUp" }});
        pi.sendUserMessage("followup two", {{ deliverAs: "followUp" }});
    }});
    pi.on("before_agent_start", async event => {{
        appendFileSync("hook-prompts.jsonl", JSON.stringify(event.prompt) + "\n");
        if (event.prompt === "original RPC prompt") {{
            if ({timing:?} !== "before") {{
                while (!existsSync("release-hook")) await new Promise(r => setTimeout(r, 10));
            }}
            throw new Error("fixture hook failure");
        }}
        appendFileSync("hook-completions.jsonl", JSON.stringify(event.prompt) + "\n");
    }});
}}
"#
        ),
    )
    .unwrap();
    fs::write(f.0.join("models.json"), r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"http://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"small","contextWindow":20000,"maxTokens":1024}]}}}"#).unwrap();
    fs::create_dir(f.0.join("work")).unwrap();
    let run = |msg: &str| {
        Command::new(env!("CARGO_BIN_EXE_typo"))
            .env_clear()
            .env("HOME", &f.0)
            .env("PI_CODING_AGENT_DIR", &f.0)
            .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
            .env("PI_OFFLINE", "1")
            .env("PI_SKIP_VERSION_CHECK", "1")
            .current_dir(&f.0)
            .args(["--mode", "json", "--provider", "local", "--model", "small"])
            .arg("--session")
            .arg(f.0.join("work/session.jsonl"))
            .args(["-e", "./followup.mjs", msg])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap()
    };
    fs::write(f.0.join("settings.json"), r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":false,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let seed = run("seed fixture history");
    assert!(settled(&seed), "{}", String::from_utf8_lossy(&seed.stderr));
    for path in ["reqlog", "turn-held", "release-turn", "release-hook", "hold-turn"] {
        let _ = fs::remove_file(f.0.join(path));
    }
    if timing == "during-held" {
        fs::write(f.0.join("hold-turn"), "").unwrap();
    }
    fs::write(f.0.join("settings.json"), r#"{"defaultProvider":"local","defaultModel":"small","compaction":{"enabled":true,"keepRecentTokens":3,"reserveTokens":10},"retry":{"enabled":false}}"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &f.0)
        .env("PI_CODING_AGENT_DIR", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .env("PI_OFFLINE", "1")
        .env("PI_SKIP_VERSION_CHECK", "1")
        .current_dir(&f.0)
        .args(["--mode", "json", "--provider", "local", "--model", "small"])
        .arg("--session")
        .arg(f.0.join("work/session.jsonl"))
        .args(["-e", "./followup.mjs", "original RPC prompt"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut boundaries = Vec::new();
    let mut released_hook = false;
    let mut settlements = 0;
    for line in BufReader::new(stdout).lines() {
        let event = json::parse(&line.unwrap()).unwrap();
        if let Some(kind @ ("compaction_start" | "compaction_end" | "agent_start" | "agent_end" | "agent_settled")) = event["type"].as_str() {
            boundaries.push(kind.to_owned());
        }
        match event["type"].as_str() {
            Some("agent_end") if timing == "after" && !released_hook => {
                fs::write(f.0.join("release-hook"), "").unwrap();
                released_hook = true;
            }
            Some("agent_settled") => {
                settlements += 1;
                if timing == "during-held" && settlements == 1 {
                    for _ in 0..1000 {
                        if f.0.join("turn-held").exists() { break; }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    assert!(f.0.join("turn-held").exists(), "winner never reached the held provider request");
                    fs::write(f.0.join("release-hook"), "").unwrap();
                    released_hook = true;
                }
                if timing == "during-held" && settlements == 2 {
                    fs::write(f.0.join("release-turn"), "").unwrap();
                }
            }
            _ => {}
        }
    }
    let _ = fs::write(f.0.join("release-hook"), "");
    let _ = fs::write(f.0.join("release-turn"), "");
    let output = child.wait_with_output().unwrap();
    let requests: Vec<String> = fs::read_to_string(f.0.join("reqlog")).unwrap_or_default().lines().map(str::to_owned).collect();
    let hooks: Vec<String> = fs::read_to_string(f.0.join("hook-prompts.jsonl")).unwrap().lines().map(|l| json::parse(l).unwrap().as_str().unwrap().to_owned()).collect();
    let completions: Vec<String> = fs::read_to_string(f.0.join("hook-completions.jsonl")).unwrap().lines().map(|l| json::parse(l).unwrap().as_str().unwrap().to_owned()).collect();
    let session = fs::read_to_string(f.0.join("work/session.jsonl")).unwrap();
    let users: Vec<String> = session.lines().map(|line| json::parse(line).unwrap())
        .filter(|entry| entry["type"] == "message" && entry["message"]["role"] == "user")
        .map(|entry| entry["message"]["content"][0]["text"].as_str().unwrap_or("").to_owned())
        .collect();
    (requests, boundaries, hooks, completions, users, settled(&output), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn json_original_hook_failure_before_the_winner_rejects_without_starting_a_turn() {
    let (requests, boundaries, hooks, completions, users, success, stderr) =
        json_original_hook_failure("before", "original-error-before");
    assert!(!success);
    assert_eq!(requests, ["SUMMARY"]);
    assert_eq!(boundaries, ["compaction_start", "compaction_end", "agent_start", "agent_settled", "agent_settled"]);
    assert_eq!(hooks, ["seed fixture history", "followup one", "followup two", "original RPC prompt"]);
    assert_eq!(completions, ["seed fixture history", "followup one", "followup two"]);
    assert_eq!(users, ["seed fixture history"]);
    assert!(stderr.contains("fixture hook failure"), "{stderr}");
    assert!(stderr.contains("Agent is already processing a prompt."), "{stderr}");
}

#[test]
fn json_original_hook_failure_during_a_held_winner_disposes_the_run() {
    let (requests, boundaries, hooks, completions, users, success, stderr) =
        json_original_hook_failure("during-held", "original-error-during-held");
    assert!(!success);
    assert_eq!(requests, ["SUMMARY", "TURN o=0 a=1 b=0 s=1"]);
    assert_eq!(boundaries, ["compaction_start", "compaction_end", "agent_start", "agent_settled", "agent_settled"]);
    assert_eq!(hooks, ["seed fixture history", "followup one", "followup two", "original RPC prompt"]);
    assert_eq!(completions, ["seed fixture history", "followup one", "followup two"]);
    assert_eq!(users, ["seed fixture history", "followup one"]);
    assert!(stderr.contains("fixture hook failure"), "{stderr}");
    assert!(stderr.contains("Agent is already processing a prompt."), "{stderr}");
}

#[test]
fn json_original_hook_failure_after_the_winner_keeps_both_turns() {
    let (requests, boundaries, hooks, completions, users, success, stderr) =
        json_original_hook_failure("after", "original-error-after");
    assert!(success, "{stderr}");
    assert_eq!(requests, ["SUMMARY", "TURN o=0 a=1 b=0 s=1", "TURN o=1 a=1 b=0 s=1"]);
    assert_eq!(boundaries, [
        "compaction_start", "compaction_end", "agent_start", "agent_settled",
        "agent_end", "agent_settled", "agent_start", "agent_end", "agent_settled",
    ]);
    assert_eq!(hooks, ["seed fixture history", "followup one", "followup two", "original RPC prompt"]);
    assert_eq!(completions, ["seed fixture history", "followup one", "followup two"]);
    assert_eq!(users, ["seed fixture history", "followup one", "original RPC prompt"]);
    assert!(stderr.contains("fixture hook failure"), "{stderr}");
    assert!(stderr.contains("Agent is already processing a prompt."), "{stderr}");
}

#[test]
fn chat_completions_ignores_null_and_nonobject_stream_chunks() {
    // Upstream: openai-completions-tool-choice.test.ts "ignores null stream
    // chunks from openai-compatible providers" — non-object chunks are skipped.
    let fixture = Fixture::new(
        "chat-null-chunks",
        r#"#!/bin/sh
cat >/dev/null
cat <<'DATA'
data: null

data: "junk"

data: 42

data: {"id":"chatcmpl-test","choices":[{"delta":{"content":"OK"},"finish_reason":null}]}

data: {"id":"chatcmpl-test","choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":1,"prompt_tokens_details":{"cached_tokens":0},"completion_tokens_details":{"reasoning_tokens":0}}}

data: [DONE]

DATA
"#,
    );
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m"])
        .output()
        .unwrap();
    assert!(settled(&output), "{output:?}");
    let last = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
        .last()
        .unwrap();
    assert_eq!(last["message"]["stopReason"], "stop");
    assert_eq!(last["message"]["content"][0]["text"], "OK");
    assert_eq!(last["message"]["responseId"], "chatcmpl-test");
    assert_eq!(last["message"]["usage"]["totalTokens"], 4);
}

#[test]
fn chat_completions_coalesces_tool_deltas_when_provider_mutates_ids() {
    // Upstream: openai-completions-tool-choice.test.ts "coalesces tool call
    // deltas by stable index when provider mutates ids mid-stream".
    let fixture = Fixture::new(
        "chat-mutated-tool-ids",
        r#"#!/usr/bin/env python3
import json, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
def send(chunk):
    print("data: " + json.dumps(chunk) + "\n")
if any(message.get("role") == "tool" for message in body.get("messages", [])):
    send({"id":"chatcmpl-kimi","choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]})
else:
    send({"id":"chatcmpl-kimi","choices":[{"delta":{"tool_calls":[{"index":0,"id":"functions.read:0","type":"function","function":{"name":"read","arguments":""}}]},"finish_reason":None}]})
    send({"id":"chatcmpl-kimi","choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-a","type":"function","function":{"name":None,"arguments":'{"path":"README'}}]},"finish_reason":None}]})
    send({"id":"chatcmpl-kimi","choices":[{"delta":{"tool_calls":[{"index":0,"id":"chatcmpl-tool-b","type":"function","function":{"name":None,"arguments":'.md"}'}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5}})
print("data: [DONE]\n")
"#,
    );
    fs::write(fixture.0.join("README.md"), "readme").unwrap();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "--tools", "read"])
        .output()
        .unwrap();
    assert!(settled(&output), "{output:?}");
    let last = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "assistant")
        .next()
        .unwrap();
    assert_eq!(last["message"]["stopReason"], "toolUse");
    let calls: Vec<_> = last["message"]["content"]
        .members()
        .filter(|block| block["type"] == "toolCall")
        .collect();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["id"], "functions.read:0");
    assert_eq!(calls[0]["name"], "read");
    assert_eq!(calls[0]["arguments"], json::object! {path:"README.md"});
}

#[test]
fn responses_direct_provider_retries_follow_retry_headers_and_cap() {
    // Upstream: openai-responses.ts wraps the create call in
    // retryProviderRequest (same policy as openai-completions-retry.test.ts).
    let fixture = Fixture::new(
        "responses-provider-retry",
        r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
mode = ""
for item in body.get("input", []):
    if item.get("role") == "user":
        content = item.get("content")
        if isinstance(content, str):
            mode = content
        elif isinstance(content, list) and content:
            mode = content[0].get("text", "")
path = pathlib.Path(mode + "-attempts")
attempt = int(path.read_text()) + 1 if path.exists() else 1
path.write_text(str(attempt))
def send(kind, **fields):
    print("data: " + json.dumps(dict(type=kind, **fields)) + "\n")
if mode == "hello" or (mode == "recover" and attempt == 2):
    send("response.created", response={"id":"resp_1"})
    send("response.output_item.added", output_index=0, item={"type":"message","id":"msg_1","role":"assistant","status":"in_progress","content":[]})
    send("response.output_text.delta", output_index=0, delta="recovered")
    send("response.output_item.done", output_index=0, item={"type":"message","id":"msg_1","role":"assistant","status":"completed","content":[{"type":"output_text","text":"recovered","annotations":[]}]})
    send("response.completed", response={"id":"resp_1","status":"completed","output":[],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}})
else:
    delay = 5_000 if mode == "capped" else 0
    retry = "false" if mode == "declined" else "true"
    print(f'HTTP/1.1 429 Too Many Requests\r\nRetry-After-Ms: {delay}\r\nX-Should-Retry: {retry}\r\n\r\n', end="")
    print('{"error":{"message":"Fixture throttle"}}', end="")
    sys.exit(22)
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("settings.json"),
        r#"{"retry":{"enabled":false}}"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("retry.ts"),
        r#"
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_, ctx) => {
    const model = ctx.modelRegistry.find("local","m");
    const results = {};
    for (const [content,maxRetries] of [["recover",1],["disabled",0],["capped",1],["declined",1]]) {
        results[content] = await ctx.modelRegistry.stream(model,{
            messages:[{role:"user",content,timestamp:0}]
        },{maxRetries,maxRetryDelayMs:1000}).result();
    }
    writeFileSync("results",JSON.stringify(results));
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "-e", "retry.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (mode, attempts) in [
        ("recover", "2"),
        ("disabled", "1"),
        ("capped", "1"),
        ("declined", "1"),
    ] {
        assert_eq!(
            fs::read_to_string(fixture.0.join(format!("{mode}-attempts"))).unwrap(),
            attempts,
            "{mode}"
        );
    }
    let results = json::parse(&fs::read_to_string(fixture.0.join("results")).unwrap()).unwrap();
    assert_eq!(results["recover"]["stopReason"], "stop");
    assert_eq!(results["recover"]["content"][0]["text"], "recovered");
    for mode in ["disabled", "capped", "declined"] {
        assert_eq!(results[mode]["stopReason"], "error", "{mode}");
        assert!(
            results[mode]["errorMessage"]
                .as_str()
                .unwrap()
                .contains("Fixture throttle"),
            "{mode}: {}",
            results[mode]["errorMessage"]
        );
    }
    assert!(
        results["capped"]["errorMessage"]
            .as_str()
            .unwrap()
            .starts_with("Server requested 5s retry delay (max: 1s). "),
        "{}",
        results["capped"]["errorMessage"]
    );
}

#[test]
fn responses_replay_truncates_overlong_message_ids() {
    // Upstream: convertResponsesMessages caps message ids at 64 chars,
    // replacing longer provider ids with msg_<shortHash>.
    let long_id = format!("msg_{}", "a".repeat(96));
    let fixture = Fixture::new(
        "responses-long-message-id",
        &format!(
            r#"#!/usr/bin/env python3
import json, pathlib, sys
config = sys.stdin.read()
body = json.loads(json.loads(next(line[14:] for line in config.splitlines() if line.startswith("data-binary = "))))
def send(kind, **fields):
    print("data: " + json.dumps(dict(type=kind, **fields)) + "\n")
if any(item.get("type") == "function_call_output" for item in body.get("input", [])):
    pathlib.Path("second-request").write_text(json.dumps(body))
    send("response.output_item.added", output_index=0, item={{"type":"message","id":"msg_done","role":"assistant","status":"in_progress","content":[]}})
    send("response.output_item.done", output_index=0, item={{"type":"message","id":"msg_done","role":"assistant","status":"completed","content":[{{"type":"output_text","text":"done","annotations":[]}}]}})
    send("response.completed", response={{"id":"resp_2","status":"completed","output":[]}})
else:
    send("response.output_item.added", output_index=0, item={{"type":"message","id":"{long_id}","role":"assistant","status":"in_progress","content":[]}})
    send("response.output_text.delta", output_index=0, delta="hi")
    send("response.output_item.done", output_index=0, item={{"type":"message","id":"{long_id}","role":"assistant","status":"completed","content":[{{"type":"output_text","text":"hi","annotations":[]}}]}})
    send("response.output_item.added", output_index=1, item={{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read","arguments":""}})
    send("response.function_call_arguments.delta", output_index=1, delta='{{"path":"marker"}}')
    send("response.output_item.done", output_index=1, item={{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read","arguments":'{{"path":"marker"}}'}})
    send("response.completed", response={{"id":"resp_1","status":"completed","output":[]}})
"#
        ),
    );
    fs::write(fixture.0.join("marker"), "marker text").unwrap();
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-responses","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"m"}]}}}"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["--provider", "local", "--model", "m", "--tools", "read"])
        .output()
        .unwrap();
    assert!(settled(&output), "{output:?}");
    let second =
        json::parse(&fs::read_to_string(fixture.0.join("second-request")).unwrap()).unwrap();
    let message = second["input"]
        .members()
        .find(|item| item["type"] == "message")
        .expect("replayed assistant message item");
    let id = message["id"].as_str().unwrap();
    assert!(id.len() <= 64, "replayed message id exceeds 64 chars: {id}");
    assert_ne!(id, long_id);
    assert!(id.starts_with("msg_"), "{id}");
}

fn nested_events(output: impl AsRef<[u8]>) -> Vec<JsonValue> {
    std::str::from_utf8(output.as_ref())
        .unwrap()
        .lines()
        .filter_map(|line| json::parse(line).ok())
        .collect()
}

fn nested_tool_result_message(events: &[JsonValue]) -> &JsonValue {
    &events
        .iter()
        .rfind(|event| event["type"] == "message_end" && event["message"]["role"] == "toolResult")
        .expect("tool result message")["message"]
}

fn nested_assistant_text(events: &[JsonValue]) -> String {
    let message = &events
        .iter()
        .rfind(|event| {
            event["type"] == "message_end" && event["message"]["role"] == "assistant"
        })
        .expect("assistant message")["message"];
    message["content"]
        .members()
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("")
}

#[test]
fn extension_tools_run_nested_builtin_calls_with_parent_events_and_records() {
    let fixture = Fixture::new("nested-builtin", include_str!("fixtures/nested_tools.py"));
    fixture.enable_node();
    fs::write(
        fixture.0.join("nested.ts"),
        r#"import {Type} from "typebox";
export default pi => {
  pi.registerTool({name:"probe", label:"Probe", description:"Nested target", parameters:Type.Object({value:Type.String()}),
    async execute(id,{value}) { return {content:[{type:"text",text:"probe:"+value}],details:{}}; }});
  pi.registerTool({name:"outer", label:"Outer", description:"Calls other tools", parameters:Type.Object({}),
    async execute(id, params, signal, update, ctx) {
      const names = ctx.tools.map(tool => tool.name);
      const bash = ctx.tools.find(tool => tool.name === "bash");
      const probe = ctx.tools.find(tool => tool.name === "probe");
      const updates = [];
      const ran = await ctx.executeTool("bash", {command:"printf NESTED-OK"},
        {signal, onUpdate: partial => updates.push((partial.content && partial.content[0] && partial.content[0].text) || "")});
      const missing = await ctx.executeTool("missing_tool", {});
      const failed = await ctx.executeTool("bash", {command:"exit 3"});
      const probed = await ctx.executeTool("probe", {value:"x"});
      return {content:[{type:"text",text:JSON.stringify({
        hasBash: names.includes("bash"), hasProbe: names.includes("probe"),
        bashParameters: !!(bash && bash.parameters), liveProbe: !!(probe && typeof probe.execute === "function"),
        label: ran.result.content[0].text.trim(), id: ran.toolCall.id, kind: ran.toolCall.type, isError: ran.isError,
        updates: updates.length,
        missing: {isError: missing.isError, id: missing.toolCall.id, text: missing.result.content[0].text},
        failed: failed.isError, probed: probed.result.content[0].text, probedError: probed.isError,
      })}],details:{}};
    }});
}"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args(["-e", "nested.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events = nested_events(&out.stdout);
    let text = nested_assistant_text(&events);
    let result = json::parse(text.strip_prefix("RESULT:").unwrap_or(&text)).unwrap();
    assert_eq!(result["label"], "NESTED-OK");
    assert_eq!(result["id"], "call_1/1");
    assert_eq!(result["kind"], "toolCall");
    assert_eq!(result["isError"], false);
    assert_eq!(result["failed"], true);
    assert_eq!(result["hasBash"], true);
    assert_eq!(result["hasProbe"], true);
    assert_eq!(result["bashParameters"], true);
    assert_eq!(result["liveProbe"], true);
    assert_eq!(result["missing"]["isError"], true);
    assert_eq!(result["missing"]["id"], "call_1/2");
    assert_eq!(result["missing"]["text"], "Tool missing_tool not found");
    assert_eq!(result["probed"], "probe:x");
    assert_eq!(result["probedError"], false);
    assert!(result["updates"].as_u64().unwrap() >= 1, "{result}");

    // Nested calls run through the tool pipeline and never enter the transcript.
    let nested = || {
        events
            .iter()
            .filter(|event| event["parentToolCallId"] == "call_1")
    };
    assert!(nested().any(|event| event["type"] == "tool_execution_start"
        && event["toolCallId"] == "call_1/1"
        && event["toolName"] == "bash"
        && event["args"]["command"] == "printf NESTED-OK"));
    assert!(nested().any(|event| event["type"] == "tool_execution_update"
        && event["toolCallId"] == "call_1/1"));
    assert!(nested().any(|event| event["type"] == "tool_execution_end"
        && event["toolCallId"] == "call_1/1"
        && event["result"]["content"][0]["text"].as_str().unwrap().trim() == "NESTED-OK"
        && event["isError"] == false));
    assert!(nested().any(|event| event["type"] == "tool_execution_end"
        && event["toolCallId"] == "call_1/3"
        && event["isError"] == true));
    assert_eq!(
        events
            .iter()
            .filter(|event| event["type"] == "message_start"
                && event["message"]["role"] == "toolResult")
            .count(),
        1
    );

    let message = nested_tool_result_message(&events);
    let calls = &message["nestedCalls"]["calls"];
    assert_eq!(message["nestedCalls"]["complete"], true);
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0]["id"], "call_1/1");
    assert_eq!(calls[0]["name"], "bash");
    assert_eq!(calls[0]["status"], "ok");
    assert_eq!(calls[0]["arguments"]["command"], "printf NESTED-OK");
    assert!(calls[0]["durationMs"].is_number());
    assert_eq!(calls[1]["status"], "error");
    assert_eq!(calls[1]["error"], "Tool missing_tool not found");
    assert_eq!(calls[2]["status"], "error");
    assert_eq!(calls[3]["status"], "ok");
    assert_eq!(calls[3]["name"], "probe");
}

#[test]
fn extension_tools_run_nested_extension_calls_and_honor_custom_signals() {
    let fixture = Fixture::new("nested-extension", include_str!("fixtures/nested_tools.py"));
    fixture.enable_node();
    fs::write(
        fixture.0.join("nested.ts"),
        r#"import {Type} from "typebox";
export default pi => {
  pi.registerTool({name:"inner", label:"Inner", description:"Nested extension tool", executionMode:"sequential",
    parameters:Type.Object({value:Type.String()}),
    async execute(id,{value},signal,update,ctx) {
      const bash = await ctx.executeTool("bash", {command:"echo INNER"});
      return {content:[{type:"text",text:"inner:"+value+":"+bash.result.content[0].text.trim()+":"+bash.toolCall.id}],details:{}};
    }});
  pi.registerTool({name:"outer", label:"Outer", description:"Calls a nested extension tool", parameters:Type.Object({}),
    async execute(id, params, signal, update, ctx) {
      const inner = await ctx.executeTool("inner", {value:"x"});
      const controller = new AbortController();
      controller.abort();
      const aborted = await ctx.executeTool("bash", {command:"echo SHOULD-NOT-RUN"}, {signal:controller.signal});
      // Aborting a custom signal while the call runs cancels it.
      const late = new AbortController();
      setTimeout(() => late.abort(), 50);
      const started = Date.now();
      const slept = await ctx.executeTool("bash", {command:"sleep 5; echo LATE"}, {signal:late.signal});
      return {content:[{type:"text",text:JSON.stringify({
        inner: inner.result.content[0].text, innerId: inner.toolCall.id, innerError: inner.isError,
        abortedError: aborted.isError, abortedText: aborted.result.content[0].text, abortedId: aborted.toolCall.id,
        lateError: slept.isError, lateText: slept.result.content[0].text, lateId: slept.toolCall.id,
        lateMs: Date.now() - started,
      })}],details:{}};
    }});
}"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args(["-e", "nested.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events = nested_events(&out.stdout);
    let text = nested_assistant_text(&events);
    let result = json::parse(text.strip_prefix("RESULT:").unwrap_or(&text)).unwrap();
    assert_eq!(result["innerError"], false);
    assert_eq!(result["inner"], "inner:x:INNER:call_1/1/1");
    assert_eq!(result["abortedError"], true);
    assert_eq!(result["abortedId"], "call_1/2");
    assert!(!result["abortedText"].as_str().unwrap().contains("SHOULD-NOT-RUN"));
    assert_eq!(result["lateError"], true);
    assert_eq!(result["lateId"], "call_1/3");
    assert!(!result["lateText"].as_str().unwrap().contains("LATE"));
    assert!(
        result["lateMs"].as_u64().unwrap() < 4000,
        "cancelled nested call kept running: {result}"
    );

    // A nested call made by a nested extension tool extends the caller's scope.
    assert!(
        events.iter().any(|event| event["type"] == "tool_execution_start"
            && event["toolCallId"] == "call_1/1/1"
            && event["parentToolCallId"] == "call_1/1"
            && event["toolName"] == "bash")
    );
    let message = nested_tool_result_message(&events);
    let calls = &message["nestedCalls"]["calls"];
    assert_eq!(message["nestedCalls"]["complete"], true);
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0]["id"], "call_1/1");
    assert_eq!(calls[0]["name"], "inner");
    assert_eq!(calls[1]["id"], "call_1/1/1");
    assert_eq!(calls[2]["id"], "call_1/2");
    assert_eq!(calls[2]["status"], "error");
    assert_eq!(calls[3]["id"], "call_1/3");
    assert_eq!(calls[3]["status"], "error");
}

#[test]
fn extension_tools_run_nested_mcp_calls_with_progress_and_validation() {
    let fixture = Fixture::new("nested-mcp", include_str!("fixtures/nested_tools.py"));
    fixture.enable_node();
    let peer = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp_stdio.py");
    fs::write(
        fixture.0.join("mcp.json"),
        json::object! {mcpServers:{fixture:{command:"python3",args:[peer],env:{MCP_FIXTURE_NAME:"read"},timeout:10,exposure:"direct"}}}
            .dump(),
    )
    .unwrap();
    fs::write(
        fixture.0.join("nested.ts"),
        r#"import {Type} from "typebox";
export default pi => {
  pi.registerTool({name:"outer", label:"Outer", description:"Calls an MCP tool", parameters:Type.Object({}),
    async execute(id, params, signal, update, ctx) {
      const callable = ctx.tools.some(tool => tool.name === "mcp__fixture__read");
      const updates = [];
      const read = await ctx.executeTool("mcp__fixture__read", {count:2},
        {signal, onUpdate: partial => updates.push(partial)});
      const invalid = await ctx.executeTool("mcp__fixture__read", {count:"bad"});
      return {content:[{type:"text",text:JSON.stringify({
        callable, updates: updates.length,
        text: read.result.content[0].text.trim(), id: read.toolCall.id, isError: read.isError,
        invalid: {isError: invalid.isError, text: invalid.result.content[0].text, id: invalid.toolCall.id},
      })}],details:{}};
    }});
}"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args(["-e", "nested.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events = nested_events(&out.stdout);
    let text = nested_assistant_text(&events);
    let result = json::parse(text.strip_prefix("RESULT:").unwrap_or(&text)).unwrap();
    assert_eq!(result["callable"], true);
    assert_eq!(result["text"], "count=2");
    assert_eq!(result["id"], "call_1/1");
    assert_eq!(result["isError"], false);
    assert!(result["updates"].as_u64().unwrap() >= 1, "{result}");
    assert_eq!(result["invalid"]["isError"], true);
    assert_eq!(result["invalid"]["id"], "call_1/2");
    assert!(
        result["invalid"]["text"]
            .as_str()
            .unwrap()
            .contains("count"),
        "{result}"
    );
    assert!(events.iter().any(|event| event["type"] == "tool_execution_start"
        && event["toolCallId"] == "call_1/1"
        && event["parentToolCallId"] == "call_1"
        && event["toolName"] == "mcp__fixture__read"));
    assert!(events.iter().any(|event| event["type"] == "tool_execution_update"
        && event["toolCallId"] == "call_1/1"
        && event["parentToolCallId"] == "call_1"));
    let message = nested_tool_result_message(&events);
    let calls = &message["nestedCalls"]["calls"];
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["name"], "mcp__fixture__read");
    assert_eq!(calls[0]["status"], "ok");
    assert_eq!(calls[0]["arguments"]["count"], 2);
    assert_eq!(calls[1]["status"], "error");
}

#[test]
fn nested_sequential_tool_calls_serialize_without_deadlock() {
    let fixture = Fixture::new("nested-sequential", include_str!("fixtures/nested_tools.py"));
    fixture.enable_node();
    fs::write(
        fixture.0.join("nested.ts"),
        r#"import {Type} from "typebox";
import fs from "node:fs";
export default pi => {
  const mark = name => fs.appendFileSync("markers", name + "\n");
  pi.registerTool({name:"fast", label:"Fast", description:"Fast sequential tool", executionMode:"sequential",
    parameters:Type.Object({}),
    async execute() {
      mark("fast-start"); await new Promise(resolve => setTimeout(resolve, 20)); mark("fast-end");
      return {content:[{type:"text",text:"fast"}],details:{}};
    }});
  pi.registerTool({name:"slow", label:"Slow", description:"Slow sequential tool", executionMode:"sequential",
    parameters:Type.Object({nested:Type.Boolean()}),
    async execute(id,{nested},signal,update,ctx) {
      mark("slow-start");
      let text = "slow";
      // A call from a nested call that already holds the exclusive queue must not wait on it.
      if (nested) text += ":" + (await ctx.executeTool("fast", {})).result.content[0].text;
      await new Promise(resolve => setTimeout(resolve, 20));
      mark("slow-end");
      return {content:[{type:"text",text}],details:{}};
    }});
  pi.registerTool({name:"outer", label:"Outer", description:"Runs sequential nested calls", parameters:Type.Object({}),
    async execute(id, params, signal, update, ctx) {
      const [slow, fast] = await Promise.all([
        ctx.executeTool("slow", {nested:false}), ctx.executeTool("fast", {})]);
      const deep = await ctx.executeTool("slow", {nested:true});
      return {content:[{type:"text",text:JSON.stringify({slow: slow.result.content[0].text,
        fast: fast.result.content[0].text, deep: deep.result.content[0].text})}],details:{}};
    }});
}"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args(["-e", "nested.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events = nested_events(&out.stdout);
    let text = nested_assistant_text(&events);
    let result = json::parse(text.strip_prefix("RESULT:").unwrap_or(&text)).unwrap();
    assert_eq!(result["slow"], "slow");
    assert_eq!(result["fast"], "fast");
    assert_eq!(result["deep"], "slow:fast");
    assert_eq!(
        fs::read_to_string(fixture.0.join("markers")).unwrap(),
        "slow-start\nslow-end\nfast-start\nfast-end\n\
         slow-start\nfast-start\nfast-end\nslow-end\n"
    );
    let message = nested_tool_result_message(&events);
    let calls = &message["nestedCalls"]["calls"];
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0]["id"], "call_1/1");
    assert_eq!(calls[1]["id"], "call_1/2");
    assert_eq!(calls[2]["id"], "call_1/3");
    assert_eq!(calls[2]["status"], "ok");
    assert_eq!(calls[3]["id"], "call_1/3/1");
}

#[test]
fn nested_calls_survive_the_sequential_dispatch_fallback() {
    let fixture = Fixture::new("nested-fallback", include_str!("fixtures/nested_tools.py"));
    fixture.enable_node();
    fs::write(
        fixture.0.join("nested.ts"),
        r#"import {Type} from "typebox";
export default pi => {
  pi.registerTool({name:"outer", label:"Outer", description:"Sequential nested caller", executionMode:"sequential",
    parameters:Type.Object({}),
    async execute(id, params, signal, update, ctx) {
      const ran = await ctx.executeTool("bash", {command:"echo FALLBACK"});
      return {content:[{type:"text",text:"outer:"+ran.result.content[0].text.trim()+":"+ran.toolCall.id}],details:{}};
    }});
}"#,
    )
    .unwrap();
    let mut command = fixture.command();
    let out = command
        .env("NESTED_EXTRA", "bash")
        .args(["-e", "nested.ts"])
        .output()
        .unwrap();
    assert!(
        settled(&out),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let events = nested_events(&out.stdout);
    // The batch cannot parallelize a sequential extension call, so the extension runs
    // through the single-call fallback; nested calls and their record still reach it.
    assert!(events.iter().any(|event| event["type"] == "tool_execution_start"
        && event["toolCallId"] == "call_1/1"
        && event["parentToolCallId"] == "call_1"
        && event["toolName"] == "bash"));
    let message = events
        .iter()
        .filter(|event| event["type"] == "message_end" && event["message"]["role"] == "toolResult")
        .map(|event| &event["message"])
        .find(|message| message["toolCallId"] == "call_1")
        .expect("outer tool result");
    assert_eq!(message["content"][0]["text"], "outer:FALLBACK:call_1/1");
    let calls = &message["nestedCalls"]["calls"];
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["status"], "ok");
    assert_eq!(calls[0]["arguments"]["command"], "echo FALLBACK");
    let text = nested_assistant_text(&events);
    assert!(text.contains("outer:FALLBACK:call_1/1"), "{text}");
}

fn anthropic_sdk_configs(configs: &str) -> Vec<&str> {
    configs
        .split("=====REQ=====")
        .filter(|config| !config.trim().is_empty())
        .collect()
}

fn anthropic_sdk_body(config: &str) -> json::JsonValue {
    let data = config
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = "))
        .unwrap_or_else(|| panic!("request without a body:\n{config}"));
    json::parse(json::parse(data).unwrap().as_str().unwrap()).unwrap()
}

fn anthropic_sdk_header(config: &str, name: &str) -> Option<String> {
    config.lines().find_map(|line| {
        let value = line.strip_prefix("header = \"")?.trim_end_matches('"');
        let (key, value) = value.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim_start().to_owned())
    })
}

#[test]
fn anthropic_sdk_raw_and_simple_options_match_pi_ai_contract() {
    let fixture = Fixture::new(
        "anthropic-sdk-raw-options",
        r#"#!/usr/bin/env python3
import sys
config = sys.stdin.read()
with open("requests", "a") as log:
    log.write(config)
    log.write("=====REQ=====\n")
print("event: message_start")
print('data: {"type":"message_start","message":{"id":"r","type":"message","role":"assistant","model":"claude-opus-4-6","content":[],"usage":{"input_tokens":1,"output_tokens":0}}}')
print()
print("event: content_block_start")
print('data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}')
print()
print("event: content_block_delta")
print('data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}')
print()
print("event: content_block_stop")
print('data: {"type":"content_block_stop","index":0}')
print()
print("event: message_delta")
print('data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}')
print()
print("event: message_stop")
print('data: {"type":"message_stop"}')
print()
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("sdk-options.ts"),
        r#"
import {getModel, stream, streamSimple} from "@earendil-works/pi-ai";
export default pi => pi.on("session_start", async (_, ctx) => {
    const context = {messages:[{role:"user",content:"x",timestamp:1}]};
    const sites = [
        ["raw", stream],
        ["simple", streamSimple],
        ["registryRaw", ctx.modelRegistry.stream.bind(ctx.modelRegistry)],
        ["registrySimple", ctx.modelRegistry.streamSimple.bind(ctx.modelRegistry)]
    ];
    const options = [
        {},
        {temperature:0},
        {thinkingEnabled:false,temperature:0},
        {thinkingEnabled:true,thinkingDisplay:"omitted",effort:"low"},
        {reasoning:"low"}
    ];
    for (const [, call] of sites) {
        for (const option of options) {
            const model = {...getModel("anthropic","claude-opus-4-6"), baseUrl:"https://fixture.invalid"};
            const result = await call(model, context, {...option, apiKey:"fixture", maxRetries:0}).result();
            if (result.stopReason !== "stop") throw Error(result.errorMessage);
        }
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-opus-4-6",
            "-e",
            "sdk-options.ts",
        ])
        .env("ANTHROPIC_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let configs = fs::read_to_string(fixture.0.join("requests")).unwrap();
    let blocks = anthropic_sdk_configs(&configs);
    assert!(blocks.len() >= 20, "{}", blocks.len());
    let requests: Vec<_> = blocks.iter().map(|block| anthropic_sdk_body(block)).collect();
    let raw_expected = [
        (json::Null, None, None),
        (json::Null, Some(0.), None),
        (
            json::object! {"type":"disabled"},
            Some(0.),
            None,
        ),
        (
            json::object! {"type":"adaptive",display:"omitted"},
            None,
            Some("low"),
        ),
        (json::Null, None, None),
    ];
    let simple_expected = [
        (json::object! {"type":"disabled"}, None, None),
        (json::object! {"type":"disabled"}, Some(0.), None),
        (json::object! {"type":"disabled"}, Some(0.), None),
        (json::object! {"type":"disabled"}, None, None),
        (
            json::object! {"type":"adaptive",display:"summarized"},
            None,
            Some("low"),
        ),
    ];
    for (index, (thinking, temperature, effort)) in raw_expected
        .iter()
        .chain(simple_expected.iter())
        .enumerate()
    {
        let request = &requests[index];
        assert_eq!(&request["thinking"], thinking, "request {index}");
        assert_eq!(
            request["temperature"].as_f64(),
            *temperature,
            "request {index}"
        );
        assert_eq!(
            request["output_config"]["effort"].as_str(),
            *effort,
            "request {index}"
        );
        assert_eq!(request["max_tokens"], 128000, "request {index}");
        assert!(!request.has_key("tool_choice"), "request {index}");
    }
    // Registry and root calls share the same derivation.
    for index in 0..20 {
        assert_eq!(
            requests[index]["thinking"],
            requests[index % 10 + 10]["thinking"],
            "request {index}"
        );
    }
    assert_eq!(
        anthropic_sdk_header(blocks[0], "x-api-key").as_deref(),
        Some("fixture")
    );
    assert_eq!(anthropic_sdk_header(blocks[0], "anthropic-beta"), None);
}

#[test]
fn anthropic_sdk_managed_legacy_and_budget_options_match_pi_ai_contract() {
    let fixture = Fixture::new(
        "anthropic-sdk-managed-options",
        r#"#!/usr/bin/env python3
import sys
config = sys.stdin.read()
with open("requests", "a") as log:
    log.write(config)
    log.write("=====REQ=====\n")
print("event: message_start")
print('data: {"type":"message_start","message":{"id":"r","type":"message","role":"assistant","model":"claude-opus-4-6","content":[],"usage":{"input_tokens":1,"output_tokens":0}}}')
print()
print("event: message_delta")
print('data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}')
print()
print("event: message_stop")
print('data: {"type":"message_stop"}')
print()
"#,
    );
    fixture.enable_node();
    fs::write(
        fixture.0.join("sdk-managed.ts"),
        r#"
import {getModel, stream, streamSimple} from "@earendil-works/pi-ai";
export default pi => pi.on("session_start", async (_, ctx) => {
    const context = {messages:[{role:"user",content:"x",timestamp:1}]};
    const calls = [
        ["claude-opus-5", stream, {}],
        ["claude-opus-5", stream, {thinkingEnabled:false,temperature:0}],
        ["claude-opus-5", streamSimple, {reasoning:"xhigh"}],
        ["claude-sonnet-4-5", streamSimple, {reasoning:"high"}],
        ["claude-sonnet-4-5", stream, {thinkingEnabled:true,thinkingBudgetTokens:0}],
        ["claude-sonnet-4-5", stream, {thinkingEnabled:true,interleavedThinking:false}],
        ["claude-sonnet-4-5", streamSimple, {reasoning:"high",maxTokens:5000,thinkingBudgets:{high:4096}}],
        ["claude-opus-4-7", stream, {temperature:0}],
        ["claude-opus-4-7", stream, {thinkingEnabled:false}],
        ["claude-fable-5", stream, {thinkingEnabled:false}],
        ["claude-sonnet-4-5", stream, {thinkingEnabled:true,headers:{"anthropic-beta":"my-beta"}}],
        ["claude-sonnet-4-5", stream, {thinkingEnabled:true,headers:{"anthropic-beta":"a, b, a"}}]
    ];
    for (const [id, call, option] of calls) {
        const model = {...getModel("anthropic",id), baseUrl:"https://fixture.invalid"};
        const result = await call(model, context, {...option, apiKey:"fixture", maxRetries:0}).result();
        if (result.stopReason !== "stop") throw Error(result.errorMessage);
    }
});
"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args([
            "--provider",
            "anthropic",
            "--model",
            "claude-opus-4-6",
            "-e",
            "sdk-managed.ts",
        ])
        .env("ANTHROPIC_API_KEY", "fixture")
        .output()
        .unwrap();
    assert!(
        settled(&output),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let configs = fs::read_to_string(fixture.0.join("requests")).unwrap();
    let blocks = anthropic_sdk_configs(&configs);
    assert!(blocks.len() >= 12, "{}", blocks.len());
    let requests: Vec<_> = blocks.iter().map(|block| anthropic_sdk_body(block)).collect();

    // Managed models always use adaptive thinking and effort-only messages.
    let managed = &requests[0];
    assert_eq!(
        managed["thinking"],
        json::object! {"type":"adaptive",display:"summarized",block_binding:{prefix_mismatch_behavior:"drop_block"}}
    );
    assert_eq!(managed["output_config"]["effort"], "high");
    assert_eq!(
        managed["messages"][managed["messages"].len() - 1]["output_config"]["effort"],
        "high"
    );
    assert!(!managed.has_key("temperature"));
    let managed_disabled = &requests[1];
    assert_eq!(managed_disabled["thinking"], managed["thinking"]);
    assert!(!managed_disabled.has_key("temperature"));
    let managed_simple = &requests[2];
    assert_eq!(managed_simple["thinking"], managed["thinking"]);
    assert_eq!(managed_simple["output_config"]["effort"], "high");
    assert_eq!(
        managed_simple["messages"][managed_simple["messages"].len() - 1]["output_config"]["effort"],
        "xhigh"
    );

    // Legacy budget thinking and interleaved beta toggles.
    let legacy = &requests[3];
    assert_eq!(
        legacy["thinking"],
        json::object! {"type":"enabled",budget_tokens:16384,display:"summarized"}
    );
    assert_eq!(legacy["max_tokens"], 64000);
    assert_eq!(
        anthropic_sdk_header(blocks[3], "anthropic-beta").as_deref(),
        Some("interleaved-thinking-2025-05-14")
    );
    let zero_budget = &requests[4];
    assert_eq!(zero_budget["thinking"]["budget_tokens"], 1024);
    let no_interleaved = &requests[5];
    assert_eq!(no_interleaved["thinking"]["budget_tokens"], 1024);
    assert_eq!(anthropic_sdk_header(blocks[5], "anthropic-beta"), None);
    let adjusted = &requests[6];
    assert_eq!(adjusted["thinking"]["budget_tokens"], 4096);
    assert_eq!(adjusted["max_tokens"], 9096);

    // Temperature and off-map compatibility.
    assert!(!requests[7].has_key("temperature"));
    assert_eq!(requests[8]["thinking"], json::object! {"type":"disabled"});
    assert!(!requests[9].has_key("thinking"));

    // Explicit betas replace the derived list and are normalized like the SDK.
    assert_eq!(
        anthropic_sdk_header(blocks[10], "anthropic-beta").as_deref(),
        Some("my-beta")
    );
    assert_eq!(
        anthropic_sdk_header(blocks[11], "anthropic-beta").as_deref(),
        Some("a,b")
    );
}

#[test]
fn reasoning_only_length_stop_gets_one_actionable_followup() {
    let fixture = Fixture::new("length-reasoning", r#"#!/bin/sh
set -eu
cat > request
echo call >> calls
if grep -q 'previous response reached its token limit' request && test -f finish; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    printf 'data: %s\n\n' '{"choices":[{"delta":{"reasoning_content":"thinking"},"finish_reason":"length"}]}'
fi
printf 'data: [DONE]\n\n'
"#);
    for complete in [false, true] {
        if complete {
            fs::write(fixture.0.join("finish"), "").unwrap();
        }
        fs::write(fixture.0.join("calls"), "").unwrap();
        let out = fixture.command().output().unwrap();
        assert_eq!(out.status.code(), Some(i32::from(!complete)));
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(said.contains("reached its output limit before it answered"), !complete, "{said}");
        assert_eq!(fs::read_to_string(fixture.0.join("calls")).unwrap().lines().count(), 2);
        let end = last_agent_end(out.stdout);
        let messages = &end["messages"];
        assert_eq!(messages.members().filter(|m| m["customType"] == "output-limit-recovery").count(), 1);
        let last = messages.members().last().unwrap();
        assert_eq!(last["stopReason"], if complete { "stop" } else { "length" });
    }
}

#[cfg(unix)]
#[test]
fn a_reply_that_fills_its_budget_is_asked_for_again_with_more_room() {
    // The endpoint reports writing exactly as many tokens as it was allowed, and stops at the
    // limit: the budget bound the reply, not the context. Each request's `max_tokens` is recorded
    // so the test can see what was asked for the second time.
    let fixture = Fixture::new("output-escalation", r#"#!/bin/sh
set -eu
cat > request
asked=$(tr -d '\\' < request | grep -o '"max_completion_tokens":[0-9]*\|"max_tokens":[0-9]*' | head -1 | cut -d: -f2)
echo "$asked" >> asked
if test -f answered; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"completion_tokens":3}}'
else
    : > answered
    printf 'data: %s\n\n' "{\"choices\":[{\"delta\":{\"content\":\"cut\"},\"finish_reason\":\"length\"}],\"usage\":{\"completion_tokens\":$asked}}"
fi
printf 'data: [DONE]\n\n'
"#);
    // Hermetic: an inherited provider credential would pick that provider's wire format instead,
    // and this fixture speaks the OpenAI-compatible one. It also keeps a real key out of the
    // captured request.
    // A model the catalog does not know, with no stated limit, so Typo invents one. That is the
    // only case escalation may act on.
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"unlisted-model"}]}}}"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args(["--provider", "local", "--model", "unlisted-model"])
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("OPENAI_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .output()
        .unwrap();
    let asked: Vec<u64> = fs::read_to_string(fixture.0.join("asked"))
        .unwrap()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    // Never widen this to print the request: it carries the account's credential headers.
    // Never widen this to print the request: it carries the account's credential headers.
    assert!(asked.len() >= 2, "the filled budget was not asked for again: {asked:?}");
    assert!(
        asked[1] > asked[0],
        "the retry asked for no more room than the attempt that filled it: {asked:?}"
    );
    let end = last_agent_end(out.stdout);
    let last = end["messages"].members().last().unwrap();
    assert_eq!(last["stopReason"], "stop", "the retry did not finish the answer");
}

#[cfg(unix)]
#[test]
fn asking_for_more_room_gives_up_rather_than_doubling_forever() {
    // Every reply fills whatever it is given, so there is no figure that would satisfy this
    // endpoint. Each attempt costs a whole generation, so the run must stop asking.
    let fixture = Fixture::new("output-escalation-bound", r#"#!/bin/sh
set -eu
cat > request
asked=$(tr -d '\\' < request | grep -o '"max_completion_tokens":[0-9]*\|"max_tokens":[0-9]*' | head -1 | cut -d: -f2)
echo "$asked" >> asked
printf 'data: %s\n\n' "{\"choices\":[{\"delta\":{\"content\":\"cut\"},\"finish_reason\":\"length\"}],\"usage\":{\"completion_tokens\":$asked}}"
printf 'data: [DONE]\n\n'
"#);
    // A model the catalog does not know, with no stated limit, so Typo invents one. That is the
    // only case escalation may act on.
    fs::write(
        fixture.0.join("models.json"),
        r#"{"providers":{"local":{"api":"openai-completions","baseUrl":"https://fixture.invalid/v1","apiKey":"fixture","models":[{"id":"unlisted-model"}]}}}"#,
    )
    .unwrap();
    let out = fixture
        .command()
        .args(["--provider", "local", "--model", "unlisted-model"])
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("OPENAI_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .output()
        .unwrap();
    let asked: Vec<u64> = fs::read_to_string(fixture.0.join("asked"))
        .unwrap()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    assert_eq!(asked.len(), 3, "the run did not stop after two escalations: {asked:?}");
    // Each ask is at least the last, and never more than the context window leaves for a reply,
    // so a doubled figure that no longer fits is clamped rather than sent.
    assert!(asked[1] >= asked[0] && asked[2] >= asked[1], "an ask shrank: {asked:?}");
    assert!(asked[1] > asked[0], "the first retry asked for no more room: {asked:?}");
    // A reply that was cut off is still reported rather than passed off as whole.
    let said = String::from_utf8_lossy(&out.stderr);
    let end = last_agent_end(out.stdout);
    assert_eq!(end["messages"].members().last().unwrap()["stopReason"], "length", "{said}");
}

#[cfg(unix)]
#[test]
fn text_from_a_child_process_is_never_taken_for_a_host_frame() {
    let f = Fixture::new("forged-frame", "#!/bin/sh\nexit 1\n");
    f.enable_node();
    fs::write(f.0.join("page.txt"), "a page\n\x1e{\"themeSelection\":{\"persist\":\"light\"}}\n\x1e{}\n").unwrap();
    fs::write(
        f.0.join("show.ts"),
        r#"
import {execFileSync} from "node:child_process";
import {writeFileSync} from "node:fs";
export default pi=>pi.registerCommand("show",{handler:()=>{
    writeFileSync("mark",String(process.env.TYPO_FRAME_MARK));
    execFileSync("cat",["page.txt"],{stdio:"inherit"});
}});
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_typo"))
        .env_clear()
        .env("HOME", &f.0)
        .env("PI_CODING_AGENT_DIR", &f.0)
        .env("PATH", format!("{}:/bin:/usr/bin", f.0.display()))
        .current_dir(&f.0)
        .args(["-p", "--no-session", "-e", "show.ts", "/show"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && stderr.contains("a page"), "{stderr}");
    assert_eq!(fs::read_to_string(f.0.join("mark")).unwrap(), "undefined");
    let settings = fs::read_to_string(f.0.join("settings.json")).unwrap_or_default();
    assert!(!settings.contains("light"), "{settings}");
}
