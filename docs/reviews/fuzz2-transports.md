# Second fuzz and review round: transports (0.1.41)

Scope: the `transports` part of the brief on `claude/fuzz2-brief`, run on `origin/main` at 9a4e1bb3. No API key was available, so no request reached a real model.

Method: one workflow of six agents. Four fuzzed and read (decoders; histories through request builders; numbers, errors and sign-in; the last round's fixes), and two others tried to disprove each finding. Of 15 findings, 13 survived and were fixed, each with a regression test.

## Fuzzed

The loops were throwaway and seeded, and none was kept in the tests. No loop ended with a panic or hang.

| Target | Inputs |
|---|---|
| Google, Mistral and pi-messages SSE bodies, mutated, whole and in 1, 2, 3 and 7 byte chunks | 30,000 each |
| Bedrock binary event stream, mutated, whole and in 1, 3, 7 and 13 byte chunks | 60,000 |
| Codex WebSocket frames over a socket pair, whole and split | 5,000 |
| Proxy CONNECT replies | 100,000 |
| Claude Code helpers (handover, model lists, tool results, errors) | 100,000 |
| Conversation histories through the builders (Anthropic, Claude Code projection, Bedrock, Google, Mistral, Chat Completions, Responses) | 63,000 |
| Classifier payloads and replies, usage and cost sums | 40,000 |
| Radius and llama.cpp model lists | 3,000 |
| Address, spend limit and retry parsing | 300,000 |
| HTTP error parsing, pi-messages events, llama classifier replies | 20,000 |
| ChatGPT and OpenRouter sign-in replies | 200,000 |
| Provider address and key checks | 400,000 |
| Stream reader across 5 APIs at 1 and 8192 bytes; error bodies; JSON string equality | 60,000; 40,000; 100,000 |

The built binary was run with a new HOME and a closed proxy port against bad spend-limit, Azure, Cloudflare, Vertex, Bedrock and llama.cpp settings. The llama.cpp, local-provider and add-by-address screens were driven in tmux.

## Fixed

| Finding and trigger | Fix | Test |
|---|---|---|
| **High.** A Codex WebSocket reply cut by a close frame or a dropped connection ended the turn without a retry, and the close code was lost. | Worded as `WebSocket closed …` or `WebSocket error: …`, which the retry rule matches. | `a_reply_cut_by_the_server_is_tried_again` |
| **High.** Bedrock or Vertex credential failures were shown as "Could not reach … Check your connection". | Only host and proxy resolution count as network failures; credential commands do not. | `a_credential_failure_is_not_called_a_network_failure` |
| A prompt blocked by Gemini read as "stream ended without a finish reason" and was sent again. | The block reason is reported and not retried. | `a_blocked_google_prompt_says_so_and_is_not_repeated` |
| A Google error inside a successful reply lost its code, so a 503 was not retried. | The code leads the message. | `a_google_stream_error_keeps_its_code` |
| A Mistral error in mid-reply read as "Invalid Mistral streaming event". | The server's message is shown. | `a_mistral_stream_error_keeps_its_message` |
| Long tool-call ids were cut into duplicates after a model switch. | A cut id ends in a hash of the whole id. | `long_ids_stay_distinct_after_switching_model` |
| Gemini below 3: images from parallel tool results split the function responses across turns. | The images go in one turn after the last result. | `every_function_response_stays_in_the_turn_after_the_calls` |
| Handing two images in a row to Claude Code added an empty text block. | Empty text is left out. | `handing_over_two_images_in_a_row_adds_no_empty_text` |
| An unreachable Vertex was named `{location}-aiplatform.googleapis.com`. | The error names the address that was asked. | `an_unreachable_vertex_names_the_host_that_was_asked` (`tests/vertex_error_address.rs`) |
| A refused or unreachable Vertex token refresh said only "Google OAuth token refresh failed". | The two are told apart, and a refusal says what to run. | `a_refused_sign_in_says_how_to_sign_in_again` |
| A damaged Vertex credentials file gave a bare parser error. | The error names the file and what to do. | `a_broken_credentials_file_is_named` |
| `AZURE_OPENAI_RESOURCE_NAME` given an address built a wrong host. | Refused, pointing to `AZURE_OPENAI_BASE_URL`. | `an_address_is_not_taken_as_a_resource_name` |
| A very large spending limit was saved as `1e21`, which Typo then refused at startup. | A saved number is read as a number. | `a_very_large_saved_limit_reads_back` |

The findings were reproduced on the unfixed code by a finder or a refuter. Of the final tests, only the Vertex address one was run again with its fix removed, where it fails.

Also corrected: `docs/ux-paths` still gave 200000 as the default context window; the code uses 128000.

The last round's fixes to the files named for this part produced no confirmed fault.

## Dropped

- pi-messages parses the whole tool arguments on every delta. The cost is quadratic, but a release build took 1.7 s of CPU in all for 136 KB, too little to notice over such a stream.
- An address whose first host label is 32 or more hex characters, typed without `https://`, is refused as a key. No realistic model server has such a name.

## Seen but not verified

These were not proved and not changed.

- `src/bedrock.rs` sends no `toolConfig` when there are no tools or the choice is `none`, even if the history holds tool calls (for example, resuming with `--no-tools`). Bedrock is documented to refuse that. This is worth checking with a real account.
- `src/claude_code.rs` keeps only the first 8 KB of the program's error output, so a late crash reason could be lost (from reading only).
- Its `plain_error` treats any text with "limit reached" as a subscription limit.
- The Responses id cleanup turns a wholly non-ASCII id into an empty one; no provider is known to send such ids.

## Tests run

`cargo test --locked --no-fail-fast` with a clean environment: 2967 passed, 16 failed. `origin/main` run the same way: 2955 passed and the same 16 failed. The run is as root, which explains at least the permission tests among them; I did not look into each. With this cloud session's own environment variables, many more tests fail on both.

## Not covered

- No live provider, no `claude` program run, no real TLS or proxy connection.
- The WebSocket reuse and continuation logic, `claude_code`'s process handling and `bedrock/auth.rs` were read, not fuzzed.
- `ollama.rs`, `llama/watch.rs`, Radius refresh over HTTP and `model_call.rs` were read only. The pi-messages request builder was read only.
- Codex and Meta sign-in replies and browser or device sign-in screens were not driven.
- Mid-conversation tool changes, custom tools, and compaction or branch summaries were not generated in histories.
