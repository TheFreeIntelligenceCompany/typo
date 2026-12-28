# Second fuzz and review: programs Typo runs or that extend it (0.1.41)

Branch `claude/fuzz2-plugins`, from `origin/main` at `9a4e1bb3`. Nothing was released, merged or tagged, and no pull request was opened.

Eight agents in one workflow: four fuzzers who also read the code, two refuters, two fixers. They reported 30 findings. The refuters dropped 3 and kept 27. **All 27 are fixed**, each in its own commit or sharing one with a closely related finding.

## What was fuzzed

Counts are the ones each agent reported. Runs used a new `HOME` and no real key. The servers, harnesses and extensions were small local programs.

| Target | Inputs | Result |
| --- | --- | --- |
| Extension host | 150 random `registerProvider` configs; 250 random `register*`/`on` calls through `extension check`; about 25 hostile command handlers over RPC; handlers that never settle in RPC, print and TUI | No panic. Faults in the table below |
| Harness decoders, hooks, `save_capability`, hot reload | About 20 hostile harness programs; 300,000 mutated inputs through the event parsers, ACP permission decision and hook loading (8,086 parsed as JSON); 20,000 through `write_capability`, re-exec arguments and handoff state | No panic, nothing written outside its root |
| MCP client | 1,500 seeded stdio server variants (348 got at least one successful call); 500 HTTP and SSE variants; 8 OAuth login variants against a local server; 12 stdio fault modes | No panic or hang in the fuzz loops; no control characters or escapes reached output |
| Packages, skills, templates | 200,000 random glob patterns and 6 adversarial ones (slowest 0.6 s); 60 seeds of 400 prompt templates and 400 skills; local git packages over `git daemon`; local folder packages | No panic or hang |

No fuzz loop was kept in the tests. The regression tests below are the only additions.

## Findings and fixes

"Failed before" means the fixer reported that the test fails without the fix. I re-ran that check myself only for row 3. Exceptions are noted.

### Extensions

| # | Trigger | Fix | Test |
| --- | --- | --- | --- |
| 1 | U+2028 or U+2029 in any frame to the host: no answer, and with one in a prompt template description, a hang at start (both reproduced; context events and tool results by reading) | The host splits frames at newline only | `a_line_separator_inside_a_frame_does_not_split_it` |
| 2 | `ctx.ui.setToolsExpanded()` without a boolean: "Extension host exited" for all extensions | The host sends a boolean; Rust skips unknown frames | `set_tools_expanded_without_a_boolean_leaves_the_extensions_running` |
| 3 | A `session_start` or `session_shutdown` handler that never settles: Typo unusable or unable to quit, no extension named | Limits of 30 s and 10 s, paused while a dialog is open | `a_session_shutdown_handler_that_never_returns_does_not_keep_typo_running` (checked by me against the old code: fails). `session_start` was run by hand only |
| 4 | Host gone in RPC mode: told to run `/reload`, which RPC refuses | Message says what to do per mode | `an_ended_host_tells_an_rpc_client_what_it_can_do` |
| 5 | A `pi.exec` program kept running after Typo quit | The host ends its running children on SIGTERM. Grandchildren are not covered | `a_program_started_with_pi_exec_ends_with_typo` |

### Harnesses, hooks and saved capabilities

| # | Trigger | Fix | Test |
| --- | --- | --- | --- |
| 6 | A non-UTF-8 byte on a harness's stderr: harness killed, run reported as success with empty text | Stderr drained as bytes, last 8 KiB kept | `bytes_that_are_not_utf8_on_stderr_do_not_lose_the_answer` |
| 7 | A 50 MB stderr line became a 50 MB error message | Same drain; stdout lines over 32 MB skipped | `a_huge_stderr_line_gives_a_short_error` |
| 8 | A non-UTF-8 stdout line: run ended with a bare error, harness left running until its timeout | Lines read as bytes | `a_line_that_is_not_utf8_is_skipped_and_the_run_goes_on` |
| 9 | A harness that crashed or exited non-zero was reported as a successful run | Claude needs a result, Codex a completed turn, opencode a zero exit | `a_harness_that_dies_part_way_is_reported_as_failed` |
| 10 | ACP: an agent request with the prompt's id ended the run as an empty success | A message with a method is never a response | `an_agent_request_with_the_prompt_id_does_not_end_the_prompt` |
| 11 | ACP: unsupported agent requests never answered; the run hung to its timeout | JSON-RPC error -32601 | `an_unsupported_agent_request_is_answered_with_an_error` |
| 12 | A process outside the harness's group holding stdout: timeout ignored | The reader stops after the harness is stopped. Cancel not tested | `a_process_that_left_the_group_with_the_output_does_not_outlast_the_run` |
| 13 | `typo harnesses list` waited for a background child of the probed command (20 s seen) | Rest of the group killed, reader joins bounded | `a_probe_does_not_wait_for_what_the_command_left_running` |
| 14 | Hook settings in the wrong shape dropped or changed silently, so a guard was not installed | Warnings. A non-string matcher still matches everything, but says so | `settings_in_the_wrong_shape_are_reported` |
| 15 | Hook warnings shown only under `/hooks` | Shown at start and after `/reload` | `a_hook_that_cannot_be_installed_is_reported_at_start` |
| 16 | `/reload` with a broken `settings.json` reported success | The file is named; previous settings stay | `reload_names_a_settings_file_it_cannot_read` |
| 17 | `save_capability` with `: ` in a description saved a skill or prompt that never loaded | Description quoted | `a_description_with_a_colon_is_saved_so_that_it_loads` |
| 18 | Content with CRLF frontmatter got a second one in front, dropping `mode: read_only` | CRLF and BOM frontmatter detected | `frontmatter_with_crlf_or_a_byte_order_mark_is_kept` |
| 19 | Codex: an `error` event then a completed turn still failed | A completed turn clears it. That real Codex sends such events was not verified | `a_codex_error_followed_by_a_completed_turn_is_not_a_failure` |

### MCP client

| # | Trigger | Fix | Test |
| --- | --- | --- | --- |
| 20 | An SVG or malformed image block from a server went into the history. That a provider then refuses the turn is inferred: no provider was called | Only PNG, JPEG, GIF, WebP pass; SVG as text; else a note | `only_images_a_provider_takes_reach_the_history` |
| 21 | A helper ignoring SIGTERM survived its server | The process group gets SIGKILL after a wait | `closing_kills_a_helper_that_ignores_sigterm` |
| 22 | A tool listed twice became two identical declarations | Repeats dropped with a warning | `one_tool_name_is_declared_once` (the two-server half was not checked alone) |
| 23 | After an oversized message the next call failed too, and the error named no server | Connection marked closed | `an_oversized_message_closes_the_connection_and_names_the_server` |
| 24 | HTTP `retry: 0` stream: about 150 curl starts a second while idle | At least 500 ms after a short-lived stream | `a_stream_that_ends_at_once_is_not_reopened_without_pause` (tests the new helper, so it does not compile on the old code) |

### Packages

| # | Trigger | Fix | Test |
| --- | --- | --- | --- |
| 25 | The `typo remove` command suggested for a gone package folder did not work | Full folder path, `-l` for project scope | `the_command_suggested_for_a_gone_folder_removes_the_entry` |
| 26 | An unfetchable git package stopped every start with no next step | Still stops (deliberate); the error names `--offline` and `typo remove` | `an_unfetchable_package_at_start_says_how_to_go_on` |
| 27 | A package pinned to a short commit id broke `typo update --extensions` | Resolved after a fetch | `a_package_pinned_to_a_short_commit_id_updates` |

## Rejected

- An `Error` whose `message` was replaced by an object is forwarded as an object in `extension_error`: no realistic producer.
- Token counts near 2^64 from a harness overflow (panic in debug builds only): no realistic producer.
- MCP replies to server requests queue without bound if the server floods requests and never reads: contrived, and bounded by the request timeout.

## Test run

`cargo test --locked --no-fail-fast` as root in a network-restricted container, with a stripped environment and `PI_OFFLINE=1`, on the final code and on an untouched `9a4e1bb3`:

| | Passed | Failed |
| --- | --- | --- |
| Base | 2,959 | 12 |
| This branch | 2,986 | 12 |

The 12 failing tests have the same names on both. They were not diagnosed.

An earlier full run on this branch also failed three tests (`native_http_idle_deadlines_...`, `native_router_login_catalog_...`, `skills_match_reference_expectations`). Run alone with stdin closed they passed three times out of three on both, and they passed in the second full run, reported above. Run alone with the tool's open stdin they failed on both, so they appear to depend on what stdin is.

## Two things that went wrong during the run

- **A test prompt reached an outside service.** The container had AWS credentials in its environment. One fuzzer's first terminal run, and later one run by a fixer while checking a new hooks test, inherited them. Typo sent the test prompt to what appears to be Amazon Bedrock, which refused it as an invalid token. The fuzzer's run had `--offline` set. The brief forbids test traffic to outside services. Later runs cleared the environment. Whether `--offline` should stop a model request was not investigated.
- Some existing tests and early runs tried to reach `pi.dev` and MCP hosts. The agent reported that the network proxy refused every such connection it saw.

## Not covered

- Anything needing a model reply: extension tools and `tool_call`/`tool_result` events in a real turn.
- Reload while a tool, hook or MCP call runs; process counts after repeated `/reload`; the re-exec handoff.
- The real `claude`, `codex`, `opencode` and `gemini` programs. Chunk-size variation in the harness decoders (they read by line).
- The host's SDK modules (`core-api`, `agent-core`, `resource-loader`, `package-manager`, `render-components`, `theme-api`, `builtin-oauth`) were not fuzzed. Live extension OAuth.
- Custom UI, widgets and dialogs with hostile content; the `/mcp` panel; `typo config`.
- MCP session-expiry recovery, batch calls, OAuth step-up, `bus_bridge.rs`, `mcp serve`.
- npm package sources; managed self-update (read only); a kill during install or clone. `acp_server.rs` had no change since last round and was not read.
- Seen by reading, not changed: hook output goes to scratch files with no size cap, and a `PreToolUse` hook that prints malformed JSON and exits 0 is treated as allow.
- Windows and macOS.
