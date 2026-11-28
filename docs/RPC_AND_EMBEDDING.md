# RPC & Embedding Guide

Typo supports **two** embedding models depending on your host language and latency/isolation needs:

1. **In-Process Rust Library SDK (`use typo::...`)** — embed Typo directly inside any Rust application with zero subprocess overhead, typed streaming events (`StreamEvent`), and native in-process Rust tools (`CustomTool`).
2. **Out-of-Process JSONL (`typo --mode rpc` & `--mode json`)** — drive Typo from any language (TypeScript/JavaScript, Python, Go, Rust) over stdin/stdout (~11 ms startup, ~13–14 MiB RSS).

---

## Mode 0: In-Process Rust Library SDK

Add `typo` to your `Cargo.toml` and create an `AgentSession` via `AgentBuilder`:

```rust
use typo::{AgentBuilder, CustomTool, StreamEvent, object};

let metric_tool = CustomTool::new(
    "lookup_metric",
    "Look up a live runtime telemetry metric in-process.",
    object! {
        "type": "object",
        "properties": { "metric": { "type": "string" } },
        "required": ["metric"]
    },
    |args| Ok(format!("{} = 4200 tok/s", args["metric"])),
);

let mut session = AgentBuilder::new()
    .provider("openrouter")
    .model("openai/gpt-4o-mini")
    .in_memory()
    .with_tool(metric_tool)
    .build()?;

let reply = session.prompt_with_events("Check throughput_tps.", |event| {
    if let StreamEvent::TextDelta(chunk) = event {
        print!("{chunk}");
    }
})?;
```

To target any OpenAI-compatible or Anthropic-compatible server (Ollama, vLLM, LM Studio, or an internal gateway) without writing config files, use `.custom_provider(id, base_url, api, api_key, model_id)`.

Run the self-contained offline Rust SDK example:

```sh
cargo run --locked --example rust_embed
```

---

## Mode 1: `--mode json` (One-Shot Event Stream)

Pass one or more prompts on the command line; Typo writes newline-delimited JSON events to `stdout` and exits when done.

```sh
typo --mode json --no-session --provider local --model mock-1 "Read Cargo.toml"
```

Key event types emitted on `stdout`:
- `session` — session ID and file path
- `agent_start` / `agent_end` / `agent_settled` — top-level run lifecycle
- `turn_start` / `turn_end` — per-model-request turn boundaries
- `message_start` / `message_update` / `message_end` — streaming text, thinking, and tool call deltas
- `tool_execution_start` / `tool_execution_update` / `tool_execution_end` — live tool progress and structured results
- `compaction_start` / `compaction_end` — automatic or manual compaction checkpoints

See [examples/02_json_streaming.py](../examples/02_json_streaming.py) for a complete runnable consumer.

---

## Mode 2: `--mode rpc` (Duplex JSONL Control Protocol)

Start a persistent harness process:

```sh
typo --mode rpc --provider openrouter --model openai/gpt-4o-mini
```

Send one JSON command per line on `stdin`; read JSON responses (`{"type":"response", ...}`) and asynchronous events on `stdout`.

### Core Commands

| Command | Payload Example | Description |
|---|---|---|
| `get_state` | `{"id":"1","type":"get_state"}` | Returns active session ID, model, thinking level, streaming/compacting flags, and settings |
| `prompt` | `{"id":"2","type":"prompt","message":"List files"}` | Starts a turn; emits streaming events through `agent_end` and `agent_settled` |
| `steer` | `{"id":"3","type":"steer","message":"Focus only on src/"}` | Injects a steering message into an active turn |
| `follow_up` | `{"id":"4","type":"follow_up","message":"Now run tests"}` | Queues a follow-up turn after the active turn settles |
| `abort` | `{"id":"5","type":"abort"}` | Cancels in-flight provider streaming, running tools, or active compaction/summarization |
| `abort_retry` | `{"id":"6","type":"abort_retry"}` | Cancels a pending retry backoff delay |
| `get_messages` | `{"id":"7","type":"get_messages"}` | Returns the projected active-branch conversation history |
| `compact` | `{"id":"8","type":"compact","customInstructions":"Keep file paths"}` | Runs manual context compaction and saves a checkpoint |
| `set_model` | `{"id":"9","type":"set_model","provider":"openai","modelId":"gpt-5.5"}` | Switches active model (adapting tool-call IDs across protocols) |
| `set_thinking_level` | `{"id":"10","type":"set_thinking_level","level":"high"}` | Sets reasoning level between turns |
| `get_commands` | `{"id":"11","type":"get_commands"}` | Lists loaded prompt templates, skills, and extension commands |
| `new_session` | `{"id":"12","type":"new_session"}` | Starts a fresh session in the active workspace |
| `switch_session` | `{"id":"13","type":"switch_session","sessionPath":"/path/to/s.jsonl"}` | Switches to another saved session and restores its workspace |
| `fork` | `{"id":"14","type":"fork","entryId":"..."}` | Forks from a specific session entry |
| `bash` / `abort_bash` | `{"id":"15","type":"bash","command":"ls -la"}` | Runs or aborts a shell command in the session's workspace |
| `set_auto_compaction` | `{"id":"16","type":"set_auto_compaction","enabled":true}` | Toggles automatic compaction |
| `set_auto_retry` | `{"id":"17","type":"set_auto_retry","enabled":true}` | Toggles automatic retry |
| `extension_ui_response` | `{"type":"extension_ui_response","id":"...","value":"..."}` | Answers interactive dialog requests raised by extensions |

### Minimal Python RPC Client

```python
import json, subprocess

proc = subprocess.Popen(
    ["typo", "--mode", "rpc", "--no-session", "--offline"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
)

def send(cmd):
    proc.stdin.write(json.dumps(cmd) + "\n")
    proc.stdin.flush()

send({"id": "1", "type": "get_state"})
print(json.loads(proc.stdout.readline()))

send({"id": "2", "type": "prompt", "message": "Summarize Cargo.toml"})
for line in proc.stdout:
    event = json.loads(line)
    if event.get("type") == "agent_settled":
        break

proc.stdin.close()
proc.wait()
```

See [examples/03_rpc_client.py](../examples/03_rpc_client.py) for a full runnable multi-turn RPC demo with tool execution and message inspection.

---

## Sandbox Deployment Tips

- Pass `--offline` (`TYPO_OFFLINE=1`) inside air-gapped sandboxes so Typo skips startup catalog refreshes and tool downloads.
- Isolate each sandbox with its own `TYPO_AGENT_DIR` (or `--no-session` for ephemeral runs).
- Pass `--no-extensions` (`-ne`) when neither user JS/TS extensions nor built-in extensions (like MCP) are needed so no Node.js worker process is ever spawned.
- Restrict tool surface explicitly with `-t read,grep,find,ls` or `-xt bash`.
