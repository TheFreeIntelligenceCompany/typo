# Fuzz 3: provider answers (streams, errors, retry)

Branch `cloudy-cloud/4769a9da`, 2026-12-29. Throwaway loops were `#[cfg(test)]` code in `src/stream.rs`, deleted afterwards. No mock server, no key, no outside contact.

## What was run

| Target | Inputs | Result |
| --- | --- | --- |
| `stream::read` + `finish_message` for openai-completions, anthropic-messages, openai-responses, openai-codex-responses (seeds 0x5eed3, 11, 222, 3333) | 160,000 streams x 5 reads (whole, 1-byte, 2-byte, 3/1/7, random chunk sizes) = 1,280,000 decodes | no panic; result, error text, cut-off flag and final message identical for every chunking |
| Same, adding google-generative-ai and mistral-conversations (seeds 7, 77, 5) | 60,000 x 6 apis x 4 splits = 1,440,000 decodes | same |

Generator: random valid event sequences (text, thinking, tool calls with escaped and lone-surrogate text, usage numbers that are null, negative, `1e400`, `"7"`, 2^64-1, unknown or empty stop reasons), then half of them mutated (event dropped, repeated, swapped, cut mid-event, stream cut after an event), LF/CRLF/CR line ends, `: ping` comments, BOM, `data:` without a space, truncated final bytes and a stray 0xFF byte. Only about 4% of the outcomes were `Ok`: many generated streams are errors on purpose (unknown stop reasons, cut tool calls). The generator also produced some malformed argument JSON by accident, so those cases only tested error paths.

Read, not fuzzed: `copilot_oauth` retry-after handling (non-finite, negative and huge values are filtered by `try_from_secs_f64` and the budget check), `codex_backoff_delay`, `truncate_error_body`.

## Findings

| # | Severity | Trigger | Where | Status | Test |
| --- | --- | --- | --- | --- | --- |
| 1 | low | An error that merely contains digits such as `50000`, `15024` or `4290x3000` (for example `400: max_tokens must be at most 50000`) matched the transient pattern `500`/`429`, so a permanent 400 was repeated 3 times with back-off | `src/retry.rs` `TRANSIENT` | fixed: status codes must stand alone between non-digits | `retry::tests::a_number_that_merely_contains_a_status_is_not_a_status` (failed before the fix with `left: Some(10)`) |

## Dropped

- Anthropic `model_context_window_exceeded` gives "Unhandled stop reason": the compaction regex matches that text, so it is how overflow is detected.
- Google functionCall with non-object `args` (`0`, `3.5`) or an empty name becomes a tool call: needs a malformed server, and the tool layer rejects it. Not examined further.
- Differences between chunkings in tool-call ids: generated from the clock, not a real difference.

## Not done

- No check for lost text on clean streams beyond equality across chunkings (a stream that loses the same text at every chunking would pass).
- Bedrock and pi-messages decoders, WebSocket transport, HTML or nested error bodies through the HTTP layer, `oauth_http.rs` and `turn_input.rs` were not fuzzed.
- Key-in-error-text was not tested.
- The full test suite was not run; only `retry` tests (22 passed).
- The push to the remote was refused (HTTP 403 for the sandbox's GitHub user), so nothing here is on the remote.

## Round 2 (2026-12-29)

### Inputs run

- Seed `0x5eed20261229`: 10,000 valid Pi-messages event sequences with interleaved text and tool arguments, checked against generated final text and argument references; passed after correcting the test oracle to inspect source blocks.
- Seed `0xb3d0c20261229`: 2,000 valid Bedrock event-stream frames with text plus a tool call, decoded through a three-byte `BufReader`; final text, tool name/arguments, and stop reason matched the generated reference.
- Seed `0xbad020261229`: 20,000 random Bedrock header/frame byte inputs, each up to 95 bytes, through `Headers::parse` and `frame`; no panic observed.
- Seed `0xa0720261229`: 10,000 arbitrary byte sequences, up to 255 bytes, through `oauth_http::callback_request`; no panic or over-read observed.
- Seed `0x7e7a20261229`: 10,000 generated signed/scientific `Retry-After` values across exponents -40 through 215; results were finite or absent after the overflow fix.
- Seed `0xe77020261229`: 10,000 generated HTTP error bodies (HTML, nested JSON, empty, and arbitrary text), six API identifiers, odd provider identifiers, and periodic key echoes; no panic, oversized formatted error, or key echo observed.
- Direct HTTP error body probes: JSON 401 messages echoing the sentinel key verbatim and as a JSON Unicode escape. The raw case failed before the first fix; the escaped case failed before the follow-up and passed after it.
- A direct Pi-messages state sequence with a started tool call and terminal `done` but no `toolcall_end` failed before the fix and passed after it.
- `bedrock::stream::tests`: 6 passed. No provider key or sign-in was available; no external service was contacted.
- The real binary ran `typo --help` successfully.

### Findings

| # | Severity | Exact trigger | Where | Status | Test |
| --- | --- | --- | --- | --- | --- |
| 2 | critical | Pi-messages `toolcall_start`, partial argument delta, then `done` with reason `toolUse` and no `toolcall_end`; the reply had a runnable call and the cutoff flag remained false | `src/pi_messages.rs` | fixed: open calls now mark the reply cut off at a terminal event | `pi_messages::tests::a_terminal_event_cannot_run_a_tool_whose_end_never_arrived` |
| 3 | critical | HTTP 401 JSON message repeats the configured provider key verbatim or as `\u0070...`; parsing the JSON decodes the second form before formatting | `src/provider.rs` | fixed: redact raw text and decoded JSON string values before API-specific error parsing and diagnostics | `provider::error_body_tests::a_provider_key_echoed_by_an_http_error_is_not_shown` |
| 4 | low | `Retry-After: 1e308`; seconds parsed as finite, but converting to milliseconds overflowed to infinity | `src/provider/classifier_http.rs` | fixed: ignore a non-finite converted delay | `provider::classifier_http::tests::honors_fractional_delays_milliseconds_precedence_and_http_dates` |

### Dropped and not run

- In a direct Google parser probe, numeric, string, and array `functionCall.args` were preserved as serialized arguments. The first attempt's oracle incorrectly expected null to remain `null` instead of `{}` and was not rerun after correcting that expectation; no finding is claimed.
- The earlier round's SSE chunking/retry-status findings were not repeated.
- No WebSocket transport decoder was fuzzed: exercising the wire transport requires a live Codex account or a local server, and neither was available/allowed. No real provider request was possible without credentials.
- `turn_input.rs`, WebSocket races, very large Bedrock payload allocation, malformed UTF-8 in provider response bodies, the 40,000-line HTML case, and the full library suite were not run in Round 2.
