# Live OpenRouter UX Walker D — Headless Modes & In-Process Rust SDK Report

- **Walker:** Live OpenRouter UX Walker D (`STORY-043`, `STORY-044`, `STORY-045`, `STORY-047`)
- **Provider:** Live OpenRouter (`openrouter`)
- **Models Tested:** `deepseek/deepseek-chat`, `deepseek/deepseek-v3.2` (`--thinking low`)
- **Binary:** `target/release/typo` (`0.1.0`, HEAD `6f35aaa`)
- **Security:** API key read strictly in-memory from `/tmp/typo_or_key.txt`; all saved artifacts scrubbed and verified key-free.

## Results Summary

| Journey | Story | Mode / Surface | Model | Result | Timing | Notes / Anomalies |
|---------|-------|----------------|-------|--------|--------|-------------------|
| 1a | `STORY-043` | `-p` + piped `stdin` | `deepseek/deepseek-chat` | **PASS** | 1.75s | `rc=0`, `stdout="30\n"`, `stderr=""` |
| 1b | `STORY-043` | `-p` + `@notes.md` | `deepseek/deepseek-chat` | **PASS** | 0.65s | `rc=0`, `stdout="ALBATROSS-774\n"`, `stderr=""` |
| 1c | `STORY-043` | `-p` multi-turn positional | `deepseek/deepseek-chat` | **PASS** | 2.42s | `rc=0`, `stdout="91\n"`, `stderr=""` (only final turn printed) |
| 1d (probe) | `STORY-043` | piped `stdin` + `@file` formatting | `deepseek/deepseek-chat` | **WARN** | <1s | `LIVE-OR-D-03`: trailing `\n` stripped from stdin (`beta=20<file name=...>`) |
| 2 | `STORY-044` | `--mode json --thinking low` + `read` tool | `deepseek/deepseek-v3.2` | **WARN** | 5.04s | 58/58 valid JSON lines, 0 stderr, real usage/cost, accurate `typo` `0.1.0`, **but** `LIVE-OR-D-01`: `thinking_end` fires after `toolcall_start`/`toolcall_delta` and after `text_start`/`text_delta` |
| 2b (probe) | `STORY-044` | `--mode json` live HTTP 401 error | `deepseek/deepseek-chat` | **WARN** | <1s | `LIVE-OR-D-02`: `stopReason: "error"` emitted cleanly, but exits `rc=0` with empty `stderr` |
| 3 | `STORY-045` | `--mode rpc` full duplex lifecycle | `deepseek/deepseek-chat` | **WARN** | ~15s | All 10 commands succeeded (`rc=0`, 0 stderr, 0 invalid frames), live `compact` & 6.3ms `abort` worked; **but** `LIVE-OR-D-04` (`abort` response after `agent_settled`) & `LIVE-OR-D-05` (`export_html` relative `data.path`) |
| 4 | `STORY-047` | In-process Rust SDK (`typo::sdk`) + `CustomTool` | `deepseek/deepseek-chat` | **PASS** | 2.92s build / 3.94s run | Native Rust `get_server_status` invoked by live DeepSeek; streamed `ToolStart`, `ToolEnd`, `TextDelta`, `TurnEnd`; reply reported `42 hours`; zero Node.js (`PATH=/usr/bin:/bin`); minor ergonomics note `LIVE-OR-D-06` |

## Journey Details

### Journey 1 — Live Print Mode (`-p`), Piped `stdin`, `@file` & Multi-Turn (`STORY-043`)
Artifact: [journey1_print_mode.json](journey1_print_mode.json), [probes_summary.json](probes_summary.json)

- **Piped `stdin` (`1a`):** `printf "alpha=10\nbeta=20\n" | typo -p ...` returned `30\n` (`rc=0`, 0 stderr).
- **`@file` attachment (`1b`):** `@notes.md` resolved cleanly against live DeepSeek and returned `ALBATROSS-774\n` (`rc=0`, 0 stderr).
- **Multi-turn positional (`1c`):** `"Remember X=91. Reply OK."` followed by `"What is X? Reply with just the number."` preserved state across turns and emitted `91\n` (`rc=0`, 0 stderr).
- **Bug Confirmed Live (`LIVE-OR-D-03`, Medium):** Inspecting the serialized `user` message when combining piped `stdin` + `@notes.md` + positional prompt showed:
  `'alpha=10\nbeta=20<file name=".../notes.md">\nmagic=774\n\n</file>\nSay OK.'` — `stdin`'s trailing newline is stripped with no separator before `<file ...>`.

### Journey 2 — Live `--mode json` NDJSON Event Stream With Real Tools & Thinking (`STORY-044`)
Artifacts: [journey2_json_stream.ndjson](journey2_json_stream.ndjson), [journey2_summary.json](journey2_summary.json), [probes_summary.json](probes_summary.json)

- **Stream Purity:** 58 lines on `stdout`, **58/58 valid JSON**, `stderr=''`, `rc=0`, elapsed `5.037s`.
- **Tool & Answer Accuracy:** DeepSeek V3.2 invoked built-in `read` on `Cargo.toml` (`offset=1, limit=30`) and answered: `The package name is **typo** and version is **0.1.0**.`
- **Real OpenRouter Usage & Cost Populated:**
  - Turn 1 (`toolUse`): `input=1159`, `output=106`, `cacheRead=704`, `reasoning=27`, `totalTokens=1969`, `cost.total=$0.000388752`.
  - Turn 2 (`stop`): `input=549`, `output=47`, `cacheRead=1856`, `reasoning=24`, `totalTokens=2452`, `cost.total=$0.000225428`.
- **Bug Confirmed Live (`LIVE-OR-D-01`, Medium):** On **both** turns of real `deepseek/deepseek-v3.2 --thinking low`, `thinking_end` was NOT emitted before the next content block opened:
  - Turn 1: `thinking_start -> thinking_delta (x10) -> toolcall_start -> toolcall_delta (x2) -> thinking_end -> toolcall_end`
  - Turn 2: `thinking_start -> thinking_delta (x10) -> text_start -> text_delta (x8) -> thinking_end -> text_end`
- **Bug Confirmed Live (`LIVE-OR-D-02`, Medium):** Running `--mode json` against live OpenRouter with an invalid key produced a clean NDJSON stream ending in `stopReason: "error"` (`401: {"message":"User not found.","code":401}`) and `agent_settled`, **but exited `rc=0`** with empty `stderr`.

### Journey 3 — Live `--mode rpc` Bidirectional JSONL Session (`STORY-045`)
Artifacts: [journey3_rpc_summary.json](journey3_rpc_summary.json), [journey3_rpc_transcript.jsonl](journey3_rpc_transcript.jsonl)

- **`get_state` & `set_session_name`:** Reported `provider="openrouter"`, `model="deepseek/deepseek-chat"`, absolute `sessionFile`, `isStreaming=false`; `set_session_name("rpc-live-or")` emitted `session_info_changed` then `response`.
- **Basic `prompt`:** Streamed 14 `text_delta` events (1.72s) and settled cleanly with `agent_settled`.
- **Mid-turn `steer` + `follow_up`:** Both queued (`disposition: "queued"`) with 4 `queue_update` frames and executed sequentially across 3 turns (Turn 1 completed its 25-city text stream, Turn 2 obeyed `steer` with `STEERED_DONE`, Turn 3 obeyed `follow_up` with `FOLLOWUP_OK`). Note: on non-tool streaming turns, `steer` takes effect at turn boundary rather than interrupting the in-flight HTTP stream.
- **Mid-turn `abort` (`LIVE-OR-D-04`, Low):** Cancelled the live OpenRouter stream in **6.3 ms** (`stopReason: "aborted"`) and kept the worker healthy. However, `response(id="ab1", command="abort")` was emitted **after** `agent_settled` (`saw_settled_idx=5`, `saw_ab1_idx=6`).
- **`get_messages` & `get_session_stats`:** Returned all 11 messages (`system` + 5 user + 5 assistant) and accurate cumulative OpenRouter stats (`input=3955, output=242, cacheRead=3072, total=7269, cost=$0.001267`, `contextUsage=1940/128000 (1.52%)`).
- **`compact`:** Completed live against OpenRouter in `6.685s` (`compaction_start -> compaction_end -> response`), returning structured summary, `firstKeptEntryId`, `tokensBefore=1940`, real `usage`, and `estimatedTokensAfter`.
- **`export_html` (`LIVE-OR-D-05`, Low):** Wrote 310,108 bytes to `<work_dir>/rpc-live-or.html`, but returned unexpanded relative `data.path: "rpc-live-or.html"`.
- **Shutdown:** Closing `stdin` exited cleanly with `rc=0`, `stderr=""`, `0` invalid frames.

### Journey 4 — Live In-Process Rust SDK (`src/sdk.rs`, `STORY-047`)
Artifact: [journey4_rust_sdk.json](journey4_rust_sdk.json)

- **Compilation & Zero-Node Execution:** Compiled ephemeral example with `cargo build --locked` in `2.923s` and ran directly under `PATH=/usr/bin:/bin` (verified `command -v node` returned empty, `/usr/bin/curl` present) in `3.94s` with `rc=0`, `stderr=""`.
- **Native Tool Execution:** Live OpenRouter `deepseek/deepseek-chat` invoked the in-process Rust `CustomTool` `get_server_status` (1 invocation, `args={}`), received `{"status":"healthy","uptime_hours":42}`, and replied: `"The server status is **healthy** and has been running for **42 hours**."`
- **Typed `StreamEvent` Coverage:** Verified live `StreamEvent::ToolStart`, `StreamEvent::ToolEnd` (`is_error=false`), `StreamEvent::TextDelta` (9 deltas), and `StreamEvent::TurnEnd` (x2 turns).
- **Ergonomics Note (`LIVE-OR-D-06`, Info):** `PromptResponse.raw_message["usage"]` reflects only the final assistant turn (`840` tokens), not Turn 1's tool-call turn usage; adding an aggregated `usage` field to `PromptResponse` would simplify cost accounting for SDK consumers.

## Findings Table

| ID | Severity | Story | Summary |
|----|----------|-------|---------|
| `LIVE-OR-D-01` | Medium | `STORY-044` | `thinking_end` fires after `toolcall_start`/`toolcall_delta` and after `text_start`/`text_delta` on live `deepseek/deepseek-v3.2` |
| `LIVE-OR-D-02` | Medium | `STORY-044` | `--mode json` exits `0` (empty stderr) on live OpenRouter HTTP 401 (`stopReason: "error"`) |
| `LIVE-OR-D-03` | Medium | `STORY-043` | Piped `stdin` strips trailing newline and glues directly onto `@file` tag (`beta=20<file ...>`) |
| `LIVE-OR-D-04` | Low | `STORY-045` | RPC `abort` response frame arrives *after* `agent_settled` |
| `LIVE-OR-D-05` | Low | `STORY-045` | RPC `export_html` returns raw relative `data.path` instead of resolved absolute path |
| `LIVE-OR-D-06` | Info | `STORY-047` | SDK `PromptResponse.raw_message` only exposes final turn usage in multi-turn tool loops |
