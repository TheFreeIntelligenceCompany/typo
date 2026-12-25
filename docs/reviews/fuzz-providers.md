# Fuzz and review of the provider code, version 0.1.39

Branch `claude/fuzz-providers`, made from `origin/main` (8292d81), 2026-12-25. Nothing was released.

Scope: model providers and what they send back (streaming decoders, provider requests and errors, the model catalog, `models.json`, provider setup and sign-in).

Method: eight agents. Four looked for faults (streams; model lists and settings files; pasted input and sign-in; a code reader) and four tried to disprove what they found. Fixes were made afterwards, one commit at a time. No mock provider or fake server was written, and no real API key was used.

## What was fuzzed

These loops were throwaway tests with seeded generators. They are not in the repository.

| Target | Inputs run | Result |
| --- | --- | --- |
| SSE decoding (Chat Completions, Anthropic, Responses, Codex), each input whole and split into 1, 2, 3, 7 and random-size chunks | 256,000 inputs, 1,536,000 decodes, seeds 1, 11, 222, 3333 | no panic, no difference between chunk sizes |
| Non-streaming OpenAI bodies | 60,000, seed 5 | no panic |
| Argument JSON parsing, Codex errors and account ID, timestamps, retry delay | 300,000 strings each, seed 0xABCDEF123 | no panic |
| HTTP date parsing | 200,000 | no panic |
| `/models` bodies through parsing and merging (6 providers) | 60,000, seed 0x5eed1234 | no panic; 9,646 parsed |
| `models.json`, `models-store.json`, `settings.json` through the loaders | 12,000, same seed | no panic |
| Response headers and error bodies | 100,000, same seed | no panic |
| Address parser and its helpers | 300,000, seed 0x5eed0001 | no panic |
| Pasted keys | 300,000, seed 0x5eed0002 | no panic |
| Pasted sign-in codes and links | 300,000, seed 0x5eed0003 | no panic |
| xAI, Kimi, Copilot and Radius sign-in replies | 200,000 bodies each, seeds 0x5eed0004 to 0007 | no panic |
| OAuth callback request lines | 100,000, seed 0x5eed0008 | no panic |

The built program was also run by hand: 16 runs with broken or odd settings files, and about 15 pasted or typed entries in tmux at sizes from 90x30 to 30x14. Each run used an empty HOME, and runs with generated input had their proxy set to a closed port.

One small seeded loop is kept: `unicode::join_tests` (3,000 sequences, well under two seconds).

## Findings that were fixed

"Test" names the regression test. Each one was run with its fix taken out and failed.

| Finding and trigger | Fix | Test |
| --- | --- | --- |
| A key such as `<32 hex>.<16 letters>` pasted as an address was shown, saved in `models.json` as a provider and contacted as a host name | Key shapes with dots or slashes are masked and refused | `a_key_with_dots_or_slashes_is_not_taken_for_a_host_name` |
| A 1 MB HTML error page was stored and printed whole by `-p`, with its escape sequences | Bodies over 16,000 characters are cut; printed errors are stripped of control characters (the stripping itself has no test of its own) | `a_huge_error_page_is_cut_for_every_api` |
| `contextWindow: 1e6` or `200000.0` was accepted and ignored, so there was no auto-compaction | Whole numbers are normalised when read | `limits_written_as_floats_or_with_an_exponent_still_count`, `a_model_list_may_write_its_limits_as_floats` |
| Saving a Latin-1 `models.json` or `settings.json` replaced its bytes with U+FFFD for good | A `.bak` copy is kept first | `saving_a_file_that_is_not_utf8_keeps_the_original_bytes` |
| A model ID with escapes or a newline broke `--list-models` | IDs are stripped | `a_model_id_with_control_characters_stays_on_its_row` |
| A `models.json` that is a named pipe hung the start | Only regular files are read | `a_models_file_that_is_a_pipe_is_refused_not_waited_for` |
| `http://[::]:8000/v1` made a provider with an empty ID | `::` and `0.0.0.0` are named like localhost | `every_address_gets_a_provider_name` |
| On a 30x14 terminal the key field's error was cut off, so Enter seemed to do nothing | The explanation shortens instead | `a_short_screen_keeps_the_field_and_its_message` |
| `/login llama.cpp` with `127.0.0.1:8080` closed with a parser error and lost the text | The scheme is added; a failure returns to the filled field | `a_typed_host_and_port_is_an_http_address` (the return to the field was checked in tmux only) |
| A failed Copilot sign-in printed the server's whole page | Status and at most 200 characters of the message | `a_web_page_in_reply_is_not_dumped_on_the_screen` |
| A pasted key with a zero-width space or `…` was saved as is | Zero-width characters are removed, other non-ASCII refused | `invisible_and_non_ascii_characters_do_not_end_up_in_a_saved_key` |
| Denying access in the browser left ChatGPT and Codex sign-in waiting | A denial with this sign-in's state ends it | `a_denial_for_this_sign_in_is_recognised_and_others_are_not` (not the listener wiring) |
| Enter on `<abc` in a sign-in box erased it silently | The text stays, with a message | `enter_keeps_what_cannot_be_read_and_says_so` |
| A surrogate pair split over two deltas showed as marker codes | Joined and cleaned where the screen renders | `a_pair_split_across_deltas_reaches_the_screen_whole` |
| One non-UTF-8 byte in a stream failed the whole reply | It becomes U+FFFD | `a_stray_byte_does_not_lose_the_reply` |
| A JSON error with status 200 was lost, or read as an empty success | Its message is reported | `a_json_error_sent_as_success_is_reported` |
| The Codex WebSocket gave up after 180 s whatever `httpIdleTimeoutMs` said | It uses the same limit as SSE (default now 300 s) | `the_websocket_waits_as_long_as_the_idle_setting_says` |
| One lone surrogate made every later delta rescan the reply (8,000 deltas: 0.9 s became 44 s in a debug build) | Only the seam is read | `a_lone_surrogate_does_not_make_later_deltas_slow`, `joining_delta_by_delta_equals_joining_the_whole_text` |
| A refused token refresh did not say what to do | It says to run `/login` | `a_refused_refresh_names_the_command_to_run` |

## Findings that were dropped

- Tool-argument snapshots are quadratic with a `message_update` listener: measured, but under 1 ms per delta at 320 KB.
- A repeated Anthropic block index leaves a call with `{}`: needs a protocol violation, and the call cannot run.
- Surrogate scanning is quadratic for very long replies: no noticeable delay at real sizes (fixed anyway by the seam change).
- Parallel tool calls sharing index 0 are merged: deliberate, and covered by tests ported from Pi.

## Test results

`cargo test --locked`, with the sandbox's proxy variables unset: 2,772 passed and 136 failed. The same command on untouched `origin/main` here gave 2,751 passed and 136 failed, with the same failing test names. Many report `Expected HTTP response status`; one, `a_refused_credential_write_names_the_file`, expects a refused write and the container runs as root. The causes of the others were not investigated, so these paths are **not verified** in this environment.

Three tests that run Python scripts (`native_http_idle_deadlines…`, `native_router_login_catalog…`, `skills_match_reference_expectations`) timed out on some first runs after a rebuild and passed on repeated runs and in the final full run.

## Not covered

- No request reached a real provider, so nothing here was checked against live responses, including refusals of a made-up key.
- The Codex WebSocket, socket and proxy transports and `stats.rs` were read but not fuzzed. HTTP idle timers and the classifier retry loop were only read.
- Bedrock, Google, Mistral and pi-messages decoders, and Codex, Bedrock and pi-messages error formatting, were not fuzzed.
- llama.cpp and Radius catalog parsing were not fuzzed.
- Browser callback listeners and device-code screens were not fuzzed. ChatGPT, OpenRouter, FreePi, Vertex, Bedrock and Cloudflare sign-in replies were not fuzzed.
- Protection of `auth.json` and `secrets.json` was not tested, on purpose.
- A named-pipe `settings.json` still hangs `--list-models` with the final build (timed out after 8 s); not fixed.
- Windows and macOS were not tried. `cargo clippy` was not run.
