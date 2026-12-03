# Walk Report — STORY-045: Duplex JSONL RPC Worker Lifecycle, Concurrency & Session Control (`--mode rpc`)

- **Story ID:** `STORY-045` (`TMP-08-3`)
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Overall Result:** `WARN` (Full duplex RPC lifecycle works reliably with zero stderr noise; 2 low-severity protocol ergonomics findings)

## Step-by-Step Verification

| Step | Scenario | Result | Capture |
|------|----------|--------|---------|
| 1 | `@file` guard (`typo --mode rpc @README.md`) | Pass — `rc=1`, `stderr`: `Error: @file arguments are not supported in RPC mode` | [step-1.txt](screens/step-1.txt) |
| 2 | Persistent worker startup & `get_state` | Pass — `success: true`, `model.id == "mock-model"`, `isStreaming: false`, `sessionId` & `sessionFile` populated | [step-2.txt](screens/step-2.txt) |
| 3 | `set_session_name` + blank name rejection | Pass — emits `session_info_changed` + `response`, reflected in `get_state`; blank `"   "` returns `success: false` (`Session name cannot be empty`) | [step-3.txt](screens/step-3.txt) |
| 4 | Turn 1 `prompt` lifecycle | Pass — `response(disposition: "started")` + streaming events ending in `agent_settled` | [step-4.txt](screens/step-4.txt) |
| 5 | Mid-turn bare `prompt` error, `steer`, and `follow_up` | Pass — bare `prompt` returns `success: false` with exact guidance; `steer` & `follow_up` queue (`disposition: "queued"`), emit 4 `queue_update` frames, and drain across 3 model turns to `agent_settled` | [step-5.txt](screens/step-5.txt) |
| 6 | Mid-turn `abort` & idle `abort` | Warn — active stream aborts in 6ms (`stopReason: "aborted"`) and worker stays alive; idle `abort` succeeds, but `abort` response arrived *after* `agent_settled` (`F-STORY-045-01`) | [step-6.txt](screens/step-6.txt) |
| 7 | Async `bash`, `excludeFromContext: true`, and `abort_bash` | Pass — streams `bash_execution_update` + `response`; `abort_bash` cancels slow command (`cancelled: true`) | [step-7.txt](screens/step-7.txt) |
| 8 | `get_messages` history inspection | Pass — returns projected `system`, `user`, `assistant`, and `bashExecution` entries | [step-8.txt](screens/step-8.txt) |
| 9 | `export_html` (`outputPath: "rpc-export.html"`) | Warn — succeeds and writes HTML in worker CWD (verified in Step 12), but returns raw relative `data.path` (`F-STORY-045-02`) | [step-9.txt](screens/step-9.txt) |
| 10 | Malformed JSON (`{bad json`) & unknown command (`does_not_exist`) | Pass — emits structured error responses (`command: "parse"` / `Unknown command`) and keeps worker alive | [step-10.txt](screens/step-10.txt) |
| 11 | `new_session` reset & `stdin` EOF shutdown | Pass — transitions to fresh `sessionId`, empty `get_messages`, clean `rc=0` on EOF, 0 `stderr` lines | [step-11.txt](screens/step-11.txt) |
| 12 | Follow-up: verify `excludeFromContext` omission in LLM request & `export_html` file in worker CWD | Pass — LLM received `INCLUDED_BASH` (`True`) and did NOT receive `EXCLUDED_BASH` (`False`); `work_dir/rpc-export.html` exists (328,498 bytes) | [step-12.txt](screens/step-12.txt) |

## Rubric Assessment

- **Happy Path Clarity & Reliability:** `pass` — Single long-lived RPC process cleanly serves all 11 lifecycle operations with zero leaked `stderr`.
- **Consistency:** `warn` — `abort` response arrives after `agent_settled` unlike `prompt` and `abort_bash` (`F-STORY-045-01`).
- **Progressive Disclosure / Ergonomics:** `warn` — `export_html` returns unexpanded relative `data.path` (`F-STORY-045-02`).

## Findings

- **F-STORY-045-01 (Low):** `abort` RPC `response` is emitted after `agent_settled` instead of before, diverging from `prompt` and `abort_bash` response ordering and risking unread-response desync for clients awaiting `agent_settled`.
- **F-STORY-045-02 (Low):** `export_html` returns the caller's raw relative `outputPath` in `data.path` rather than an absolute resolved filesystem path.
