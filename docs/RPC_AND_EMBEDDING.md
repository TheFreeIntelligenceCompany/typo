# RPC & Embedding Guide

Typo supports **four** embedding & protocol models depending on your host editor, client, or orchestrator:

1. **In-Process Rust Library SDK (`use typo::...`)** — embed Typo directly inside any Rust application with zero subprocess overhead, typed streaming events (`StreamEvent`), and native in-process Rust tools (`CustomTool`).
2. **Out-of-Process JSONL (`typo --mode rpc` & `--mode json`)** — drive Typo from any language (TypeScript/JavaScript, Python, Go, Rust) over stdin/stdout (~11 ms startup, ~13–14 MiB RSS).
3. **Agent Client Protocol (`typo acp` / `typo --mode acp`)** — standard ACP JSON-RPC 2.0 over stdio for ACP editors (Zed, JetBrains, Neovim) and ACP orchestrators, with live `session/update` streaming, `session/cancel`, inline `mcpServers`, and bidirectional `session/request_permission`.
4. **Model Context Protocol Server (`typo mcp serve`)** — expose Typo's agentic turns (`typo_prompt`), System-1 decision models (`typo_classify`), task checklists (`typo_todo`), workspace tools (gated by `PermissionPolicy`), resources, and prompts to any MCP client (Claude Desktop, Cursor, Claude Code, Codex).

---

RPC and SDK clients never open the interactive startup chooser or run the terminal idle compaction timer. An explicit model takes priority over the global `freeModeAtStartup` preference. See [provider selection](CONFIGURATION.md#free-mode-at-startup). The [provider setup and sign-in dialogs](CONFIGURATION.md#provider-setup-and-credential-storage) run in the interactive terminal. Clients using the same agent directory can load the saved providers through existing model-list and selection APIs. This adds no RPC command or event.

## Mode 0: In-Process Rust Library SDK

Add the package to your `Cargo.toml` (`typo = { package = "free-typo-code", git = "https://github.com/TheFreeIntelligenceCompany/typo" }`) and create an `AgentSession` via `AgentBuilder`:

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

The [Typo Chromatic example](../examples/chromatic/README.md) uses `AgentBuilder` in a private child process with tools and extensions disabled. It calls `.no_context_files()` to skip discovery of `AGENTS.md` and `CLAUDE.md`, equivalent to the CLI's `--no-context-files`. This setting is independent of `.approve_project(false)`. The Mac window exchanges JSON lines with that process over pipes. The example adds no public RPC methods or listening ports.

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
| `new_session` | `{"id":"12","type":"new_session"}` | Starts a fresh session in the active workspace and stops the agents of the old one |
| `switch_session` | `{"id":"13","type":"switch_session","sessionPath":"/path/to/s.jsonl"}` | Switches to another saved session, restores its workspace and stops the agents of the old one |
| `fork` | `{"id":"14","type":"fork","entryId":"..."}` | Forks from a specific session entry |
| `bash` / `abort_bash` | `{"id":"15","type":"bash","command":"ls -la"}` | Runs or aborts a shell command in the session's workspace |
| `set_auto_compaction` | `{"id":"16","type":"set_auto_compaction","enabled":true}` | Toggles automatic compaction |
| `set_auto_retry` | `{"id":"17","type":"set_auto_retry","enabled":true}` | Toggles automatic retry |
| `extension_ui_response` | `{"type":"extension_ui_response","id":"...","value":"..."}` | Answers a dialog raised by an extension; `id` is the id of the request. Send `"value":"..."` for `select`, `input` and `editor`, and `"confirmed":true` or `false` for `confirm` (a `value` there counts as No). `"cancelled":true` dismisses any dialog |

**Terminal commands.** A `prompt`, `steer` or `follow_up` that starts with a built-in terminal command (`/undo`, `/new`, ...) is answered with `success: false`; the error names the RPC command for the job where there is one. ACP `session/prompt` and MCP `typo_prompt` refuse them too. Extension commands, prompt templates and skills work, and `input` hooks see the text first.

**Prompts sent back to back.** An accepted prompt counts as running while it is still being prepared: the next `prompt` is refused (`Agent is already processing...`) or queued by its `streamingBehavior`. Only while an extension dialog holds the first one does a second prompt start instead, as in Pi.

**Closed output.** When the client closes `stdout`, RPC mode stops the running commands and exits with 1, even with `stdin` still open. `typo acp` and `typo mcp serve` cancel their running calls and exit too. Both servers answer a request whose `method` is missing or not a string with error `-32600`.

**Failures after acknowledgement.** When an acknowledged prompt cannot run or be saved, `stdout` carries `message_start` and `message_end` for an assistant message with `stopReason: "error"` and `errorMessage`, then `agent_settled`. That message is not stored in the session.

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

## Mode 3: Inbound ACP Server (`typo acp` / `typo --mode acp`)

Start Typo as an Agent Client Protocol (JSON-RPC 2.0 over stdio, `protocolVersion: 1`) server:

```sh
typo acp --provider openrouter --model openai/gpt-4o-mini
```

- **Supported methods:** `initialize` (accepts integer or string `protocolVersion`), `authenticate`, `ping`, `notifications/*`, `session/new` (including inline `mcpServers` and `configOptions` for `mode`/`thinking`/`model`), `session/load` (replays the whole conversation, tool calls included, via `session/update`, also for a session already open), `session/list`, `session/prompt` (`text`, `image`, `resource` with `text` or an image `blob`, `resource_link`; any other `blob` is named to the model by URI only), `session/cancel`, `session/set_model`, `session/set_mode` (`unrestricted` | `ask` | `auto` | `read-only`), and `session/set_config_option` (returning refreshed `configOptions`). Requests are read while a turn runs: `session/list`, `session/load`, `session/cancel` and permission replies are answered, and the three `set_*` methods return error `-32000` until the turn ends.
- **Streaming `session/update` events:** `agent_message_chunk`, `agent_thought_chunk`, `tool_call`, `tool_call_update`, `plan` (from `todo` updates), `current_mode_update` and `config_option_update`. After its response, each of the three `set_*` methods sends `current_mode_update` when the permission mode changed, then `config_option_update` with all `configOptions`. `session/load` replays your images as `user_message_chunk` image blocks.
- **Inline MCP servers:** `session/new` returns without waiting for them; the first prompt waits up to 10 seconds. A server that is refused (no name, no command or URL, or a name that differs from another server's only by `-` and `_`, `mcp.json` servers included) is reported after the response, and one that fails to connect is reported before the response to a later `session/prompt`. A client that sends `clientCapabilities.session.notices` gets a `notice` update; others get an `agent_message_chunk`.
- **Default permission mode:** sessions start in `ask` unless the user configured a mode (see the [Configuration Reference](CONFIGURATION.md#tool-permissions--system-1-auto-approve-permissionsjson)). To restore the earlier behavior, set `"permissionMode": "unrestricted"` in `settings.json`.
- **Bidirectional permissions:** When Typo's 3-layer `PermissionPolicy` escalates a tool call (e.g. in `ask` mode or on uncertain `auto` classifier scores), Typo sends a server→client `session/request_permission` request (`allow_once`, `allow_always`, `reject_once`) and fails closed on cancel/error.

---

## Stopping

A `--prompt-template` or `--theme` path that does not exist, a `--use-theme` name that names no theme and an empty `--api-key` end with one sentence on stderr and exit code 1. In print mode a missing `--skill` path is a warning on stderr.

`-p`, `--mode json`, `--mode rpc`, `typo acp` and `typo mcp serve` stop on SIGINT, SIGTERM and SIGHUP (RPC on SIGQUIT too): the running command is stopped, background commands are stopped and named on stderr, and the exit code is 128 plus the signal number. A second signal ends the process at once. A client that has stopped reading cannot hold the shutdown open: after 3 seconds in which it takes nothing, RPC mode drops the remaining output and finishes shutting down, and `typo acp` and `typo mcp serve` exit. Background commands also stop when a run or a server ends normally.

## Mode 4: Inbound MCP Server (`typo mcp serve`)

Expose Typo directly to Claude Desktop, Cursor, Claude Code, Codex, or any stdio MCP client:

```sh
# Full workspace server (respects ~/.typo/agent/permissions.json)
typo mcp serve --cwd /path/to/repo --provider openrouter --model openai/gpt-4o-mini

# Read-only MCP server (hides write/edit/bash and enforces read-only policy)
typo mcp serve --read-only
```

- **Protocol coverage:** MCP `2025-11-25` / `2025-06-18` / `2025-03-26` / `2024-11-05`, including `ping`, `logging/setLevel`, `resources/templates/list`, `completion/complete`, and `notifications/*`. A batch (several requests in one array, as `2025-03-26` allows) is answered one response per line, not as an array.
- **Cancellation:** `ping` is answered while a tool call runs, and `notifications/cancelled` stops the matching `typo_prompt` or tool call (no response is sent for it). Closing stdin gives queued calls two seconds to finish, then cancels them.
- **Tools:** `typo_prompt` (multi-turn agent with persistent `session_id` and optional verified `goal_max_continuations` + `notifications/progress`); `session_id` (or `sessionId`, as results spell it) continues a saved conversation; an unknown `session_id`, `model` or `thinking` value is an error and no turn runs, `typo_classify` (System-1 batch/single classifier), `typo_todo` (with `session_id`, the list of that conversation, which its agent reads and writes with its `todo` tool; without, a list of the server's own), `typo_sessions`, `typo_models`, and permission-gated workspace tools (`read`, `grep`, `find`, `ls`, `write`, `edit`, `bash`). `bash` runs in the foreground only here: it takes no `background` argument, because this server has no tool to read or stop a background command.
- **Resources & Templates:** `typo://sessions`, `typo://models`, `typo://permissions`, `typo://session/<id>` (and template `typo://session/{session_id}`).
- **Prompts:** `typo_goal` plus discovered prompt templates from `~/.typo/agent/prompts` and trusted `.pi/prompts`.

---

## Subagent groups

`typo --describe` documents the `subagent` schema in `subagentTools`. With subagents enabled, use `task` or `tasks` per call. Workflows are the `workflow` tool, loaded with `load_tools`. See [subagent delegation](FREEPI.md#subagent-delegation) for examples and limits.

For a `subagent` group, streamed tool updates include the child's usual details plus `groupMode`. The final tool result has `details.kind` set to `freepi_subagent`, a `details.mode` of `parallel` (`subagent`) or `workflow` (the `build` workflow), and ordered `details.runs`. Each run includes `agent`, `name`, `status`, `elapsedMs` and a bounded `preview` or `error`. Check each status for partial failures. The group reports `isError` if no child succeeded. The existing single-child result stays unchanged.

For a native RPC child to succeed, Typo must receive a final `agent_end` with no retry pending, then `agent_settled`, and the process must exit successfully. If a child exits mid-reply, that child is reported as failed. Calling `SubagentManager::abort_all()` cancels running and queued members of active groups. Subsequent groups can run normally.

A native RPC child of an interactive parent asks before a call that needs approval. It writes `{"type":"permission_request","id","toolName","args","reason","modeOnly","onceOnly","batchChanges"}` to its stdout and waits for `{"type":"permission_response","id","choice","reason"?}` on stdin, where `choice` is `allow`, `session` (that child only) or `deny`. `modeOnly` is `true` only when nothing but the permission mode asked about Typo's own built-in tool: no `ask` rule matched this call, and no hook, plan step, extension, SDK or MCP tool is involved. Then the parent session's own model may answer a routine call. A missing or `false` `modeOnly` means the parent asks its user. `onceOnly` is `true` when an `ask` rule or a shared session asked: the parent offers no answer for the session, and `session` then counts as `allow`. `batchChanges` is `true` when the call was checked together with other calls of the same batch that can change files (`edit`, `write`, `bash`), all before any of them ran; the parent then asks its user about copies, moves, new folders and switches. A `deny` from that model carries a short `reason`, which the child gives its model. Any other value, or a closed stdin, denies the call. The parent enables this with `TYPO_SUBAGENT_ASK`; ordinary RPC sessions do not send these requests.

## Background shell results

A `bash` request with `background: true` returns `details.shellId`, `details.jobId` and `structuredContent.job_id` for the same command. Pass that ID as `job_id` to `bg_output` or `bg_stop`. `bg_list` lists jobs. A supplied timeout applies to the running process. The `/tools` setting affects the interactive transcript only. Clients continue to receive tool events and results.

## Media results and interactive actions

`typo --describe` lists the local `preview` subcommand and the full set of FreePi function schemas in `freepiTools`. A running agent exposes only the tools available for its provider, account, model, permissions and terminal. The enabled video model list comes from the current account's catalog.

The FreePi `find_skill` tool accepts exactly one of `query`, `id` or `resource`. A client can disable it with `--exclude-tools find_skill`. An ordinary RPC `prompt` can also start with `/skill:<id> [task]`. A matching local skill takes precedence. Hosted lookup requires an active FreePi account, provider and tool. A failed lookup applies only to that user turn. Extension messages and streaming follow-ups cannot trigger hosted command expansion. Guide releases are recorded as `freepi_skill_pins` custom entries in the current session branch. See [skill guides](FREEPI.md#skill-guides) for private model behavior.

The agent returns media through existing tool-result events. RPC and JSON clients receive data without terminal escape sequences or a new RPC method. `preview_media` accepts a single `path` or an array of up to four image `paths`. `preview_3d_model` accepts one OBJ or STL `path`. Both return text content and `details.ok` plus the path or paths. Mesh results also include `format`, `triangleCount`, and three-coordinate arrays in `bounds.min` and `bounds.max`. Model vision and screenshot tools can include an image block if the model accepts images.

The interactive transcript reconstructs preview cards from project files. Mouse actions and playback stay local to that terminal. The standalone `typo preview` subcommand prints text when stdout is redirected. It does not create a session.

The `generate_image` schema tells the model to generate one image per requested asset. Each generation counts against the daily allowance.

`create_video` requires an interactive confirmation showing the quoted amount and whether it draws on premium or purchased credits. A headless caller cannot authorize a new render. `resume_video` can poll and save a previously submitted job by ID without starting a new render. Check `details.pending` before treating a delayed job as an error.

When Secret Shield is on, requests fail before transmission if a text field exceeds 2 MiB or the scanner cannot finish. Streaming text and tool calls restore masked values separately, including across packet boundaries. Restored string values inside serialized function arguments retain their JSON escaping.

When a FreePi session file disappears during a turn, Typo can rebuild the file from its in-memory journal. RPC resumes at the first unsent entry. The restored history is not emitted a second time.

---

## Sandbox Deployment Tips

- Pass `--offline` (`TYPO_OFFLINE=1`) inside air-gapped sandboxes so Typo skips startup catalog refreshes and tool downloads.
- Isolate each sandbox with its own `TYPO_AGENT_DIR` (or `--no-session` for ephemeral runs).
- Pass `--no-extensions` (`-ne`) when neither user JS/TS extensions nor built-in extensions (like MCP) are needed so no Node.js worker process is ever spawned.
- Restrict tool surface explicitly with `-t read,grep,find,ls` or `-xt bash`.
