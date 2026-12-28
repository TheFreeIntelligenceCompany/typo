//! Regression for Pi's in-place `prepareArguments` contract on tool-call history.
//!
//! Pi's edit tool normalizes legacy and string-encoded `edits` while the live
//! assistant message is still shared with the agent context. The raw shape is
//! persisted and announced (`message_end`, `tool_execution_start`), but the
//! next provider request, `turn_end`, `agent_end` and the in-memory history
//! carry the prepared shape. Upstream fixtures:
//! `packages/coding-agent/test/edit-tool-legacy-input.test.ts`.
#![cfg(unix)]

#[path = "fixtures/chat_sse.rs"]
mod chat_sse;

use json::{JsonValue, object};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "typo-history-args-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let script = r#"#!/bin/sh
set -eu
n=$(cat count 2>/dev/null || echo 0)
n=$((n+1))
printf '%s' "$n" > count
cat > "request$n"
if [ "$n" -eq 1 ]; then
    cat calls
else
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
fi
"#;
        let curl = dir.join("curl");
        fs::write(&curl, script).unwrap();
        fs::set_permissions(curl, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }

    fn write(&self, rel: &str, content: impl AsRef<[u8]>) {
        fs::write(self.0.join(rel), content).unwrap();
    }

    fn execute(&self, args: &[&str]) -> Vec<JsonValue> {
        let out = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.0.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            // Hermetic, like `Fixture::command` in tests/events.rs: an inherited provider key makes
            // Typo pick a provider whose wire format this fixture does not speak, and an inherited
            // `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below. `PATH` is put back
            // because the binary needs a shell and `curl`; a chain setting its own overrides this.
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", &self.0)
            .env("OPENROUTER_API_KEY", "fixture")
            .current_dir(&self.0)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "binary failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with('{'))
            .map(|line| json::parse(line).unwrap())
            .collect()
    }

    fn run(&self, calls: Vec<JsonValue>) -> Vec<JsonValue> {
        self.write("calls", chat_sse::tool_calls(calls));
        self.execute(&[
            "--mode",
            "json",
            "--session-id",
            "history-args",
            "--tools",
            "edit",
            "hello",
        ])
    }

    fn run_continue(&self) -> Vec<JsonValue> {
        self.execute(&["--mode", "json", "--continue", "--tools", "edit", "again"])
    }

    fn request(&self, index: usize) -> JsonValue {
        let config = fs::read_to_string(self.0.join(format!("request{index}"))).unwrap();
        let body = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = "))
            .expect("request body");
        json::parse(json::parse(body).unwrap().as_str().unwrap()).unwrap()
    }

    fn session_entries(&self) -> Vec<JsonValue> {
        fn jsonl(dir: &Path) -> Option<PathBuf> {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    if let Some(found) = jsonl(&path) {
                        return Some(found);
                    }
                } else if path.extension().is_some_and(|ext| ext == "jsonl") {
                    return Some(path);
                }
            }
            None
        }
        let path = jsonl(&self.0.join("sessions")).expect("session file");
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(id: &str, args: JsonValue) -> JsonValue {
    object! {
        id: id,
        "type": "function",
        function: {name: "edit", arguments: args.dump()}
    }
}

fn tool_call_arguments(message: &JsonValue) -> Vec<JsonValue> {
    message["content"]
        .members()
        .filter(|block| block["type"] == "toolCall")
        .map(|block| object! {id: block["id"].clone(), arguments: block["arguments"].clone()})
        .collect()
}

fn event_arguments(events: &[JsonValue], kind: &str) -> Vec<Vec<JsonValue>> {
    events
        .iter()
        .filter(|event| event["type"] == kind)
        .flat_map(|event| {
            let messages = if event["messages"].is_array() {
                event["messages"].members().collect::<Vec<_>>()
            } else {
                vec![&event["message"]]
            };
            messages
                .into_iter()
                .filter(|message| message["role"] == "assistant")
                .map(tool_call_arguments)
                .filter(|arguments| !arguments.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn prepared_edit_arguments_reach_live_history_but_not_persisted_raw_payloads() {
    let f = Fixture::new();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        f.write(name, "alpha\nbeta\ngamma\n");
    }
    let events = f.run(vec![
        // JSON string and single-object forms are rewritten in place. The legacy
        // top-level form is folded into a replacement object, so history keeps it raw.
        call(
            "json-string",
            object! {path: "a.txt", edits: r#"[{"oldText":"alpha","newText":"beta"}]"#},
        ),
        call(
            "single-object",
            object! {path: "b.txt", edits: {oldText: "alpha", newText: "beta"}},
        ),
        call(
            "legacy-top",
            object! {path: "c.txt", oldText: "alpha", newText: "beta"},
        ),
        // A parseable JSON string is prepared before validation rejects its items.
        call("invalid-items", object! {path: "d.txt", edits: "[1]"}),
    ]);

    for name in ["a.txt", "b.txt", "c.txt"] {
        assert_eq!(
            fs::read_to_string(f.0.join(name)).unwrap(),
            "beta\nbeta\ngamma\n",
            "{name}"
        );
    }
    assert_eq!(
        fs::read_to_string(f.0.join("d.txt")).unwrap(),
        "alpha\nbeta\ngamma\n"
    );

    let raw = vec![
        object! {id: "json-string", arguments: object! {path: "a.txt", edits: r#"[{"oldText":"alpha","newText":"beta"}]"#}},
        object! {id: "single-object", arguments: object! {path: "b.txt", edits: {oldText: "alpha", newText: "beta"}}},
        object! {id: "legacy-top", arguments: object! {path: "c.txt", oldText: "alpha", newText: "beta"}},
        object! {id: "invalid-items", arguments: object! {path: "d.txt", edits: "[1]"}},
    ];
    let prepared = vec![
        object! {id: "json-string", arguments: object! {path: "a.txt", edits: [{oldText: "alpha", newText: "beta"}]}},
        object! {id: "single-object", arguments: object! {path: "b.txt", edits: [{oldText: "alpha", newText: "beta"}]}},
        object! {id: "legacy-top", arguments: object! {path: "c.txt", oldText: "alpha", newText: "beta"}},
        object! {id: "invalid-items", arguments: object! {path: "d.txt", edits: [1]}},
    ];

    // Raw shapes reach `message_end` and `tool_execution_start`.
    assert_eq!(event_arguments(&events, "message_end").first(), Some(&raw));
    let mut starts: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "tool_execution_start")
        .map(|event| object! {id: event["toolCallId"].clone(), arguments: event["args"].clone()})
        .collect();
    starts.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut expected_raw = raw.clone();
    expected_raw.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    assert_eq!(starts, expected_raw);

    // Boundary events carry the prepared shape.
    assert_eq!(event_arguments(&events, "turn_end").first(), Some(&prepared));
    assert_eq!(event_arguments(&events, "agent_end").first(), Some(&prepared));

    // The next provider request replays the prepared assistant message.
    let request = f.request(2);
    let assistant = request["messages"]
        .members()
        .find(|message| message["role"] == "assistant" && message.has_key("tool_calls"))
        .expect("assistant tool call in replay");
    let replayed: Vec<_> = assistant["tool_calls"]
        .members()
        .map(|call| {
            assert_eq!(call["function"]["name"], "edit");
            object! {
                id: call["id"].clone(),
                arguments: json::parse(call["function"]["arguments"].as_str().unwrap()).unwrap()
            }
        })
        .collect();
    assert_eq!(replayed, prepared);

    // The persisted session keeps the raw model output, so resuming replays it.
    let stored = f
        .session_entries()
        .into_iter()
        .find(|entry| entry["message"]["role"] == "assistant")
        .expect("stored assistant");
    assert_eq!(tool_call_arguments(&stored["message"]), raw);

    let resumed = f.run_continue();
    let request = f.request(3);
    let assistant = request["messages"]
        .members()
        .find(|message| message["role"] == "assistant" && message.has_key("tool_calls"))
        .expect("assistant tool call in resumed replay");
    let replayed: Vec<_> = assistant["tool_calls"]
        .members()
        .map(|call| {
            object! {
                id: call["id"].clone(),
                arguments: json::parse(call["function"]["arguments"].as_str().unwrap()).unwrap()
            }
        })
        .collect();
    assert_eq!(replayed, raw);
    assert!(resumed.iter().any(|event| event["type"] == "agent_end"));
}
