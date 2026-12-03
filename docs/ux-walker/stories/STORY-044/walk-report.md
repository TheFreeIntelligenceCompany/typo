# Walk Report — STORY-044: Structured NDJSON Event Stream Lifecycle (`--mode json`)

- **Story ID:** `STORY-044` (`TMP-08-2`)
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Overall Result:** `WARN` (Strict valid NDJSON framing & full tool lifecycle pass; 2 findings on error exit code and `thinking_end` event ordering)

## Step-by-Step Verification

| Step | Scenario | Exit Code | Result | Capture |
|------|----------|-----------|--------|---------|
| 1-2 | Tool-calling `--mode json` (`bash` running `echo STREAM_OK` + chunked final answer) | `0` | Pass — 30/30 valid NDJSON lines, 0 ANSI codes, `session` header first, paired `tool_execution_start`/`update`/`end` (`call_bash_1`), `text_delta` reconstructs `"Command output: STREAM_OK — done."` verbatim, ends with `agent_end` + `agent_settled` | [step-1.txt](screens/step-1.txt), [step-2.txt](screens/step-2.txt) |
| 3 | Persisted `--session-dir`, `--thinking medium` reasoning deltas, and `@notes.md` multi-turn | `0` | Warn — persisted JSONL file written, multi-turn streams 1 `session` + 2 turn cycles + 2 `agent_settled`; however `thinking_end` fires after `text_start`/`text_delta` (`F-STORY-044-02`) | [step-3.txt](screens/step-3.txt) |
| 4 | Edge cases: failing `bash` (`exit 7`) & provider HTTP 500 | `0` / `0` | Warn — `bash` failure emits `tool_execution_end` with `isError: true` and recovers cleanly; HTTP 500 keeps NDJSON valid across 3 retries with `stopReason: "error"`, but exits `0` (`F-STORY-044-01`) | [step-4.txt](screens/step-4.txt) |
| 5 | Follow-up: non-retriable provider HTTP 400 in `--mode json` | `0` | Warn — confirms `rc=0` and empty `stderr` even on immediate non-retriable `stopReason: "error"` (`F-STORY-044-01`) | [step-5.txt](screens/step-5.txt) |

## Rubric Assessment

- **Visual / Stream Correctness:** `pass` — 100% single-line JSON objects with string `type` fields; zero leaked startup text or ANSI codes.
- **Consistency:** `warn` — `thinking_end` is emitted after `text_start`/`text_delta` instead of before `text_start` (`F-STORY-044-02`).
- **Error Handling & Edge Cases:** `warn` — Upstream provider failures (`stopReason: "error"`) exit with status `0` in `--mode json`, unlike `-p` which exits `1` (`F-STORY-044-01`).

## Findings

- **F-STORY-044-01 (Medium):** `--mode json` exits with status `0` after terminal provider errors (HTTP 400 and exhausted-retry HTTP 500 with `stopReason: "error"`).
- **F-STORY-044-02 (Low):** `thinking_end` `assistantMessageEvent` is emitted after `text_start` and `text_delta` rather than closing the thinking block before text streaming begins.
