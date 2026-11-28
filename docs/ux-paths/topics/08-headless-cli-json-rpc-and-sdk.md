# Topic 08 — Headless CLI, JSON Streaming, Duplex RPC & Rust SDK

> **Topic ID:** `08-headless-cli-json-rpc-and-sdk`
> **Target codebase:** `/Users/dennison/develop/pi-port` (`typo` v0.1.0)
> **Primary sources:** `src/lib.rs`, `src/input.rs`, `src/help.txt`, `src/events.rs`, `src/rpc.rs`, `src/sdk.rs`, `src/process_env.rs`, `examples/01_print_and_tools.py`, `examples/02_json_streaming.py`, `examples/03_rpc_client.py`, `examples/rust_embed.rs`

---

### [TMP-08-1] Print Mode Piping, `@file` Attachments & Multi-Message Turns

- **Type:** Medium
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** DevOps / Build Engineer integrating `typo` into shell pipelines, pre-commit hooks, and CI jobs without launching a TUI.
- **Goal:** Run non-interactive single-shot and multi-turn coding tasks using `-p`/`--print`, piped `stdin`, `@file` attachments, and automatic non-TTY print detection, receiving clean final assistant output on `stdout` and reliable exit codes.
- **Entry:** Non-interactive shell command invoking `typo -p ...` (or `typo ...` with piped `stdin` / redirected `stdout`).
- **Keyboard path:** N/A (headless CLI invocation; optional `Ctrl+C` / `SIGTERM` / `SIGHUP` signal interruption).
- **Preconditions:**
  - `typo` binary is built and on `PATH` (or invoked directly via `target/debug/typo`).
  - Isolated `TYPO_AGENT_DIR` with a configured provider/model (e.g., local mock OpenAI server in `models.json` or `OPENROUTER_API_KEY` / `OPENAI_API_KEY`).
  - Working directory contains sample workspace files (`input.txt`, `notes.md`, and optionally a PNG screenshot `diagram.png`).
- **Steps:**
  1. Run an explicit single-shot print command that exercises built-in `read` and `write` tools:
     `typo -p --no-session --no-extensions --provider local --model mock-1 "Read input.txt and write an uppercase copy to output.txt."`
  2. Verify `stdout` contains only the final assistant reply text (no TUI escape codes or welcome banner), `output.txt` was written with uppercased content, and the exit code is `0`.
  3. Pipe context over `stdin` while combining an `@file` attachment and two positional messages in a single invocation:
     `printf 'Build context: release-v2\n' | typo -p --no-session --no-extensions --provider local --model mock-1 @notes.md "Summarize the context and attached file." "Now list two follow-up checks."`
  4. Verify Turn 1 receives the concatenated initial prompt in Pi's `buildInitialMessage` order (`stdin` text, then `<file name="..."><contents></file>`, then the first positional message) and Turn 2 executes sequentially with `"Now list two follow-up checks."`, printing the final turn's assistant reply on `stdout`.
  5. Re-run without `-p` while piping `stdin` or redirecting `stdout` to a file/pipe (`echo "Explain input.txt" | typo --no-session --no-extensions --provider local --model mock-1 @input.txt > reply.txt`) and verify `Args::is_interactive(stdin_tty, stdout_tty)` automatically resolves to `false`, entering print mode cleanly without attempting raw terminal initialization.
- **Ideal path:**
  - Every headless invocation executes tools, writes only the final assistant text block(s) to `stdout` (with lone Unicode surrogates replaced safely), runs `session_shutdown` cleanly, and exits with status `0`.
  - Piped `stdin` and `@file` text/image attachments are prepended strictly to Turn 1, while additional positional arguments run as subsequent turns in the same session.
- **Alternate paths:**
  - **Image `@file` attachment:** Passing `@diagram.png` detects MIME type via `input::attachments`, encodes a `data:<mime>;base64,...` `image_url` block for the model alongside `<file name="...">...</file>` metadata hints, and normalizes image dimensions against the selected model's limits.
  - **Persistent continuation in print mode:** Passing `typo --continue -p "Summarize what changed"` resumes the latest project session, appends one turn, prints the reply, and exits.
  - **`-p` immediate message vs flag/file ordering:** Running `typo -p "Quick question"` captures `"Quick question"` as the first message, whereas `typo -p @notes.md "Review"` or `typo -p --no-session "Review"` leaves `@notes.md` and `--no-session` for normal parsing (note: a token starting with `---` after `-p` is treated as a message rather than a flag).
- **Edge cases:**
  - **Missing `@file`:** Running `typo -p @missing.txt "Inspect"` fails before provider dispatch with `Error: File not found: <path>` on `stderr` and exit code `1`.
  - **Empty `@file`:** Zero-byte `@empty.txt` is silently skipped without emitting an empty `<file>` tag.
  - **Assistant error or abort:** When the final assistant message has `stopReason: "error"` or `"aborted"`, print mode prints `errorMessage` (or `Request error` / `Request aborted`) to `stderr` and exits `1` rather than printing blank `stdout` and exiting `0`.
  - **Unix signal termination:** Receiving `SIGTERM` or `SIGHUP` mid-turn cancels active work, runs `session_shutdown`, and exits with `128 + signal` (`143` for `SIGTERM`, `129` for `SIGHUP`).
- **Walk mode:** Automated headless CLI harness (`examples/01_print_and_tools.py` + shell pipe/`@file`/multi-turn/signal assertions).

---

### [TMP-08-2] Structured NDJSON Event Stream Lifecycle (`--mode json`)

- **Type:** Medium
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** Platform / Telemetry Engineer building a CI reviewer or log-ingestion pipeline that consumes real-time streaming tokens and tool execution records from `typo`.
- **Goal:** Launch `typo --mode json` for a tool-calling coding task and verify that `stdout` emits a strictly valid, ordered NDJSON event stream covering the complete session, message delta, tool execution, and settlement lifecycle.
- **Entry:** Non-interactive command invoking `typo --mode json ...`.
- **Keyboard path:** N/A (headless NDJSON consumer reading `stdout` line by line).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` configured with a provider/model that streams chunked text and invokes a tool (e.g., `bash` running `echo STREAM_OK`).
  - Consumer parses every non-empty line on `stdout` strictly with `json.loads()` and rejects any non-JSON line.
- **Steps:**
  1. Launch `typo --mode json --no-session --no-extensions --provider local --model mock-1 "Run echo STREAM_OK"`.
  2. Read every line from `stdout` until EOF and assert that 100% of lines parse as valid JSON objects with a string `"type"` field and no ANSI escape sequences or plain-text startup banners leak onto `stdout`.
  3. Assert the first frame is the session header event (`{"type": "session", ...}` generated from `session::memory_header` under `--no-session` or `session.header` when persisted).
  4. Verify the ordered lifecycle event sequence across the tool-calling turn and final answer turn:
     - `agent_start`
     - `turn_start`
     - `message_start` (user message, then assistant tool-call message)
     - `message_update` (streaming assistant deltas with `assistantMessageEvent` and `usage`)
     - `tool_execution_start` (`toolName: "bash"`, `toolCallId`, `args: {"command": "echo STREAM_OK"}`)
     - Optional `tool_execution_update` (`partialResult` streaming chunks)
     - `tool_execution_end` (`toolName: "bash"`, `toolCallId`, `isError: false`, `result` containing `STREAM_OK`)
     - `message_end` and `turn_end` (including `toolResults`)
     - Second `turn_start` → streaming `message_update` frames with `assistantMessageEvent.type == "text_delta"` → `message_end` → `turn_end`
     - `agent_end` (containing `messages`) and terminal `agent_settled`
  5. Concatenate `event["assistantMessageEvent"]["delta"]` across all `text_delta` `message_update` events and confirm it matches the complete expected assistant reply verbatim.
  6. Confirm the process exits with status `0` after `session_shutdown`.
- **Ideal path:**
  - Every `stdout` line is self-contained, single-line JSON (NDJSON).
  - Tool lifecycle events pair cleanly by `toolCallId`, streaming `text_delta` chunks reconstruct the full final response without duplication or dropped tokens, and `agent_end` / `agent_settled` mark unambiguous completion for downstream consumers.
- **Alternate paths:**
  - **Persisted session header:** Running `--mode json --session-dir <dir>` (without `--no-session`) emits the persisted JSONL file's `session` header frame and writes the full transcript to disk simultaneously.
  - **Reasoning / thinking stream:** With `--thinking medium` on a reasoning-capable model, `message_update` events also emit `assistantMessageEvent.type == "thinking_delta"` frames ahead of `text_delta`.
  - **`@file` + multi-turn JSON stream:** Passing `--mode json @README.md "Turn 1" "Turn 2"` streams two complete turn cycles in one NDJSON stream under the same initial `session` header.
- **Edge cases:**
  - **Tool execution error:** When a tool fails (e.g., `bash` exits non-zero or `read` targets a missing file), `tool_execution_end` emits `isError: true` with error details in `result` while keeping the JSON stream valid so the model can recover on the next turn.
  - **Provider failure during stream:** An upstream HTTP/provider error records `stopReason: "error"` and `errorMessage` on the assistant message in `message_end`/`agent_end` without corrupting NDJSON framing on `stdout`.
  - **Redirected startup metadata:** `Args::redirect_startup_output` ensures non-JSON startup notices never pollute `stdout` when `--mode json` is active.
- **Walk mode:** Automated NDJSON stream verifier (`examples/02_json_streaming.py` extended to validate full event ordering, `session` header, `tool_execution_*` pairing, and `agent_settled`).

---

### [TMP-08-3] Duplex JSONL RPC Worker Lifecycle, Concurrency & Session Control (`--mode rpc`)

- **Type:** Long
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** IDE / Orchestrator Developer embedding `typo` as a persistent, bidirectional subprocess worker driving multi-turn sessions, mid-turn steering, shell commands, and HTML export over JSONL pipes.
- **Goal:** Verify the full `--mode rpc` contract — including `@file` CLI rejection, request/response correlation (`id`), stateful multi-turn prompting, mid-turn `steer` / `follow_up` queuing, `abort`, async `bash`, session renaming, message inspection, HTML export, session reset, and clean EOF shutdown.
- **Entry:** Host process spawns `typo --mode rpc --no-extensions --provider <p> --model <m>` with piped `stdin`/`stdout`/`stderr`.
- **Keyboard path:** N/A (bidirectional JSONL messages written to `stdin` and read from `stdout`).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` with a controllable local mock provider supporting both fast replies and a slow/streaming turn (to exercise `steer`, `follow_up`, and `abort` while `isStreaming == true`).
  - Temporary working directory with write permissions for session files and exported HTML.
- **Steps:**
  1. **Verify `@file` guard before startup:** Invoke `typo --mode rpc @README.md` and confirm it fails immediately with `Error: @file arguments are not supported in RPC mode` on `stderr` and exit code `1`.
  2. **Spawn persistent worker & inspect state:** Start `typo --mode rpc --no-extensions --provider local --model mock-1`, send `{"id":"st1","type":"get_state"}`, and read `{"type":"response","id":"st1","success":true,"data":{...}}` verifying `model.id == "mock-1"`, `isStreaming == false`, `sessionId`, and `sessionFile`.
  3. **Name the session:** Send `{"id":"nm1","type":"set_session_name","name":"RPC Integration Run"}`; verify `session_info_changed` event (`name: "RPC Integration Run"`) and `{"type":"response","id":"nm1","success":true}` followed by `get_state` reflecting `sessionName`.
  4. **Run first turn:** Send `{"id":"p1","type":"prompt","message":"Hello from turn 1"}`; read `response` (`id: "p1"`) and streaming events (`agent_start`, `turn_start`, `message_update`, `agent_end`) until `{"type":"agent_settled"}`.
  5. **Exercise mid-turn `steer` and `follow_up`:** Send `{"id":"p2","type":"prompt","message":"Start a long multi-step analysis"}`. While the turn is actively streaming:
     - Send a bare `{"id":"p-err","type":"prompt","message":"Unqualified mid-turn prompt"}` and verify it returns `success: false` with `"Agent is already processing. Specify streamingBehavior ('steer' or 'followUp') to queue the message."`
     - Send `{"id":"s1","type":"steer","message":"Focus only on latency"}` and `{"id":"f1","type":"follow_up","message":"Now summarize in 2 bullets"}`; verify each returns `success: true` with `data.disposition == "queued"` and emits `{"type":"queue_update","steering":[...],"followUp":[...]}`.
     - Wait for both queued inputs to drain and reach `{"type":"agent_settled"}`.
  6. **Exercise `abort` mid-turn:** Send `{"id":"p3","type":"prompt","message":"Stream slowly forever"}`; once `message_update` arrives, send `{"id":"ab1","type":"abort"}`. Confirm the active turn halts promptly, `response` for `ab1` arrives with `success: true`, and `agent_settled` is emitted without terminating the worker process.
  7. **Execute async `bash` command:** Send `{"id":"sh1","type":"bash","command":"echo RPC_SHELL_OK"}`; observe optional `{"type":"bash_execution_update","id":"sh1","delta":...}` frames and the final `{"type":"response","id":"sh1","success":true,"data":{...}}` containing `RPC_SHELL_OK`, confirming the result is recorded in session history (or excluded when `"excludeFromContext": true`).
  8. **Inspect conversation messages:** Send `{"id":"gm1","type":"get_messages"}`; verify `response` (`id: "gm1"`, `success: true`) contains the projected `user`, `assistant`, and `bash` messages from prior turns.
  9. **Export HTML transcript:** Send `{"id":"ex1","type":"export_html","outputPath":"rpc-export.html"}`; verify `response` (`id: "ex1"`, `success: true`, `data.path` ending in `rpc-export.html`) and confirm the generated HTML file exists and is non-empty.
  10. **Reset to a fresh session & shut down:** Send `{"id":"ns1","type":"new_session"}`; verify `response` (`id: "ns1"`, `success: true`) transitions to a new `sessionId` (confirmed via `get_state` and empty `get_messages`). Close `stdin` (EOF) and verify the worker shuts down cleanly with exit code `0`.
- **Ideal path:**
  - One long-lived `typo --mode rpc` process serves state inspection, renaming, multi-turn prompting, mid-turn steering/follow-up queues, live abort, concurrent shell execution, message projection, HTML export, and session switching with deterministic JSONL framing and zero leaked stderr diagnostics.
- **Alternate paths:**
  - **`prompt` with explicit `streamingBehavior`:** Sending `{"type":"prompt","message":"...","streamingBehavior":"steer"}` or `"followUp"` while streaming queues identically to standalone `steer` / `follow_up`.
  - **Queue management & modes:** Calling `set_steering_mode` / `set_follow_up_mode` (`"all"` vs `"one-at-a-time"`) and `clear_queue` updates queue delivery semantics and emits `queue_update`.
  - **Aborting a long shell command:** Sending `{"id":"absh","type":"abort_bash"}` cancels running `bash` commands and lets `new_session` wait for cancelled shell results to flush cleanly (`finish_outgoing_bash`).
  - **Compaction & extension UI round-trips:** Calling `{"type":"compact","customInstructions":"Be concise"}` compacts the transcript in-place; when extensions are enabled, incoming UI requests are answered via `{"type":"extension_ui_response",...}`.
- **Edge cases:**
  - **Malformed JSON line on `stdin`:** Sending `{bad json` emits `{"type":"response","command":"parse","success":false,"error":"Failed to parse command: ..."}` and keeps the RPC loop alive for subsequent valid commands.
  - **Unknown command type:** Sending `{"id":"u1","type":"does_not_exist"}` returns `success: false` with `"Unknown command: does_not_exist"`.
  - **Blank session name:** Sending `{"id":"nm-bad","type":"set_session_name","name":"   "}` returns `success: false` with `"Session name cannot be empty"`.
  - **Prompt during manual compaction:** Sending `prompt` while `isCompacting == true` and not streaming returns `success: false` with the manual compaction blocked error.
  - **`abort` while idle:** Sending `abort` when no turn is running is a safe no-op returning `success: true`.
- **Walk mode:** Automated duplex RPC test harness (`examples/03_rpc_client.py` + expanded script exercising `@file` rejection, `steer`, `follow_up`, `abort`, `set_session_name`, `bash`, `export_html`, `new_session`, and error frames).

---

### [TMP-08-4] Headless CLI Utility Flags, Argument Parsing & Offline Sandbox Execution

- **Type:** Short
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** Security-conscious Developer or Sandbox Administrator auditing `typo` CLI behavior in an air-gapped container or CI runner before wiring it into automation.
- **Goal:** Verify predictable CLI introspection (`-h`/`--help`, `-v`/`--version`), unambiguous positional parsing after `--`, strict diagnostics for unknown short flags and missing flag values, and air-gapped `--offline` execution with child environment propagation.
- **Entry:** Direct shell invocations of `typo` with utility, diagnostic, sentinel, and `--offline` flags.
- **Keyboard path:** N/A (synchronous headless CLI invocations).
- **Preconditions:**
  - `typo` binary is built.
  - Isolated temporary `TYPO_AGENT_DIR` with no outbound network access (or local mock provider on `127.0.0.1` for the `--offline` execution check).
- **Steps:**
  1. Run `typo -v` and `typo --version`; verify both print `0.1.0` (`CARGO_PKG_VERSION`) to `stdout` and exit `0`.
  2. Run `typo -h` and `typo --help`; verify both print the full `src/help.txt` usage reference (including `Output`, `Models`, `Sessions`, `Tools and instructions`, and `Examples` sections) plus any discovered extension CLI flags, exiting `0`.
  3. Test the `--` option-parsing sentinel: run `typo -p --no-session --no-extensions --provider local --model mock-1 -- --not-a-flag -x "keep literal"` and verify `--not-a-flag` and `-x` are passed as positional messages rather than rejected as CLI options.
  4. Test unknown single-dash flag rejection: run `typo -x` and verify `stderr` prints `Error: Unknown option: -x` and the process exits with status `1`.
  5. Test missing and invalid flag values:
     - `typo --name` → `stderr` prints `Error: --name requires a value`, exit `1`.
     - `typo --name "   "` → `stderr` prints `Error: --name requires a non-empty value`, exit `1`.
     - `typo --mode` → `stderr` prints `Error: --mode requires text, json, or rpc`, exit `1`.
     - `typo --mode xml` → `stderr` prints `Error: Invalid mode "xml". Valid values: text, json, rpc`, exit `1`.
     - `typo --tui-mode split` → `stderr` prints `Error: Invalid TUI mode "split". Valid values: regular, fullscreen`, exit `1`.
     - `typo --use-theme` → `stderr` prints `Error: --use-theme requires a theme name`, exit `1`.
  6. Test offline sandbox execution: run `typo -p --offline --no-session --no-extensions --provider local --model mock-1 "Run bash to print PI_OFFLINE and PI_SKIP_VERSION_CHECK"` against a loopback mock provider that triggers a `bash` tool call (`printf '%s:%s' "$PI_OFFLINE" "$PI_SKIP_VERSION_CHECK"`). Verify startup performs zero remote catalog refreshes or managed-tool downloads, and the child shell observes `PI_OFFLINE=1` and `PI_SKIP_VERSION_CHECK=1` (as set in `process_env::command`).
- **Ideal path:**
  - All utility flags return immediately in milliseconds without requiring API keys or network access.
  - Every malformed option fails fast with an explicit `Error:` message in source argument order and exit code `1`.
  - `--` cleanly terminates flag parsing for arbitrary prompt strings or `-`-prefixed filenames, and `--offline` enforces air-gapped startup and propagates offline env vars to child processes.
- **Alternate paths:**
  - **Environment-driven offline mode:** Setting `TYPO_OFFLINE=1` or `PI_OFFLINE=1` activates the same offline behavior without passing `--offline` on the command line.
  - **Extension long-flag passthrough:** Passing an unrecognized `--custom-flag=value` or `--custom-flag value` is stored in `Args.unknown_flags` (rather than failing like `-x`) so loaded extensions can consume custom CLI flags.
  - **Non-fatal `--thinking` warning:** Passing `typo --thinking turbo -v` emits `Warning: Invalid thinking level "turbo". Valid values: off, minimal, low, medium, high, xhigh, max` on `stderr`, prints `0.1.0`, and still exits `0`.
- **Edge cases:**
  - **Multiple diagnostics ordering:** Passing `--thinking bogus -x --mode` reports the warning and errors in original left-to-right CLI argument order (`Args::diagnostics()`) and exits `1` because `args.errors` is non-empty.
  - **Flag immediately followed by another flag:** Running `typo --mode --offline` recognizes `--offline` starts with `-` and reports `Error: --mode requires text, json, or rpc` instead of silently consuming `--offline` as a mode name.
  - **Broken extension during `--help`:** If discovering extension CLI flags fails during `typo --help`, `src/help.txt` is still printed to `stdout` while `Unable to list extension flags: ...` is logged to `stderr`, and exit status remains `0`.
- **Walk mode:** Automated CLI flag & exit-code test script running in an isolated temp `TYPO_AGENT_DIR`.

---

### [TMP-08-5] Embeddable In-Process Rust SDK (`AgentBuilder`, `CustomTool` & `StreamEvent`)

- **Type:** Long
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** Rust Systems / Application Engineer embedding an autonomous coding or telemetry agent directly inside a compiled Rust service with strict latency, memory, and zero-Node.js constraints.
- **Goal:** Construct an in-memory `AgentSession` via `typo::AgentBuilder`, configure a custom HTTP endpoint in-process via `.custom_provider()`, register a native Rust `CustomTool`, stream typed `StreamEvent` callbacks through `.prompt_with_events()`, inspect `.messages()`, and verify zero subprocess or Node.js dependency.
- **Entry:** Host Rust binary (such as `examples/rust_embed.rs`) importing `typo::{AgentBuilder, CustomTool, StreamEvent, object}` and running `cargo run --locked --example rust_embed`.
- **Keyboard path:** N/A (direct Rust library API invocation).
- **Preconditions:**
  - Rust toolchain with workspace dependencies locked (`Cargo.lock`).
  - No Node.js installation required on `PATH` (verifiable by running with `PATH` restricted to system utilities + `curl`).
  - Local loopback mock OpenAI Chat Completions server (as in `examples/rust_embed.rs`) or an Ollama/vLLM/OpenAI-compatible endpoint.
- **Steps:**
  1. Define a native in-process Rust tool using `CustomTool::new("lookup_metric", description, json_schema, closure)` that reads `args["metric"]`, records the invocation into an `Arc<Mutex<Vec<String>>>`, and returns `Ok(format!("{metric} = 4200 tok/s"))`.
  2. Build an in-process session with `AgentBuilder::new()`:
     - `.custom_provider("local-mock", base_url, "openai-completions", "test-key", "demo-model")`
     - `.no_builtin_tools()` (disabling default file/shell tools while keeping native `CustomTool`s active)
     - `.offline()` (skipping background catalog refreshes)
     - `.in_memory()` (ensuring zero JSONL files written to disk; also the default)
     - `.with_tool(metric_tool)`
     - `.build()?`
  3. Assert `session.provider() == Some("local-mock")`, `session.model() == Some("demo-model")`, and `session.session_path().is_none()`, and confirm no Node.js child process was spawned (`extensions` defaults to disabled in `AgentBuilder::new()`).
  4. Execute `session.prompt_with_events("Check throughput_tps using lookup_metric.", |event| ...)` and collect typed `StreamEvent` variants:
     - `StreamEvent::ToolStart { name, call_id, args }` for `"lookup_metric"`
     - `StreamEvent::ToolEnd { name, call_id, is_error: false, result }`
     - `StreamEvent::TextDelta(delta)` chunks forming the final answer
     - `StreamEvent::TurnEnd`
  5. Inspect the returned `PromptResponse`: confirm `reply.text` contains `"4200 tok/s"`, `reply.stop_reason` is not `"error"`/`"aborted"`, `reply.raw_message` holds the assistant message JSON, and the host's `Arc<Mutex<Vec<String>>>` recorded `["throughput_tps"]` directly in-process.
  6. Call `session.messages()?` and verify the projected conversation history contains the user prompt, assistant tool call, tool result (`4200 tok/s`), and final assistant reply.
  7. Let `session` go out of scope and verify `Drop for AgentSession` emits `session_shutdown` cleanly without panicking or leaking resources.
- **Ideal path:**
  - The host Rust binary compiles cleanly against the `typo` crate, executes the full model → native Rust tool → model loop entirely in-process with zero Node.js dependency and zero disk writes, delivers strongly typed `StreamEvent` updates, and exits `0` (`rust_embed: OK`).
- **Alternate paths:**
  - **Dynamic tool registration & blocking prompt:** Calling `session.register_tool(extra_tool)?` on an already-built `AgentSession` and invoking `session.prompt("...")?` executes synchronously without supplying an event callback.
  - **Persisted SDK session:** Replacing `.in_memory()` with `.session_file("/tmp/run.jsonl")` auto-creates parent directories, persists Pi v3 JSONL entries to disk, and returns `Some(Path)` from `session.session_path()`.
  - **Mid-session model switch & compaction:** Calling `session.switch_model(provider, model_id)?` changes the active model on the live session, and `session.compact(Some("Keep metrics only"))?` summarizes prior context programmatically.
  - **Opt-in JS/TS extensions:** Calling `.extensions(true)` on `AgentBuilder` explicitly opts into extension discovery when a Rust host wants Node.js extension interoperability.
- **Edge cases:**
  - **Blank API key for local gateways:** Passing `""` as `api_key` to `.custom_provider(...)` automatically substitutes `"local"` so keyless Ollama/vLLM servers work without auth errors.
  - **Native `CustomTool` returns `Err(msg)`:** Returning `Err("metric not found".into())` from the Rust handler emits `StreamEvent::ToolEnd { is_error: true, .. }` and feeds the error payload back to the model rather than crashing the host session.
  - **Assistant failure propagation:** When the final assistant turn ends with `stopReason: "error"` or `"aborted"`, `prompt()` and `prompt_with_events()` return `Err(errorMessage)` (defaulting to `"Assistant request failed"` if `errorMessage` is empty) so Rust callers handle failures via standard `Result`.
  - **Unknown model in `switch_model`:** Calling `session.switch_model("local-mock", "missing")` returns `Err("Model local-mock/missing not found")` without mutating the currently active model.
  - **Node.js absent from `PATH`:** Running `cargo run --locked --example rust_embed` in an environment without `node` installed still succeeds completely because `AgentBuilder::new()` sets `no_extensions = true`.
- **Walk mode:** Automated Rust integration walk (`cargo run --locked --example rust_embed` plus targeted Rust SDK unit/integration tests verifying `.messages()`, `.session_file()`, tool error handling, and `PATH` without `node`).
