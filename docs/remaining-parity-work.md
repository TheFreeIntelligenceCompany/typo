# Remaining Pi 1.0.0 parity assignments

Start from the integrated revision containing the current Muse fixes. Give each assignment its own worktree. Each owner reproduces the reference behavior, fixes demonstrated differences, adds repeatable checks, and returns a branch SHA, test commands, results, and outstanding prerequisites. Each owner updates the case-level coverage for their area against the [pinned upstream inventory](upstream-compatibility-inventory.md). Cite the assertion or executable comparison for each observable case. Justify any TypeScript-only classification.

| Owner | Deliverable and acceptance check |
| --- | --- |
| 1. Agent loop and prompt ordering | Exercise multiple compaction follow-ups, input interception, hook errors, and cancellation before and during inference. Compare provider requests, RPC IDs and acknowledgments, JSON boundaries, terminal errors, and settlement against Pi. Include deterministic barriers for both possible winners. |
| 2. Tool scheduling and Code Mode | Complete mixed built-in, extension, MCP, and nested-script batch coverage. Verify preparation, execution, sibling failures, progress, deadlines, cancellation, file aliases, and parent/child completion. Compare both streamed events and persisted source-order results. |
| 3. MCP runtime | Verify initial discovery, authentication, catalog refresh, reconnection, session expiry with concurrent requests, and shutdown across stdio and HTTP. Drive failures with fixture servers and compare handshake counts, retry bounds, routed replies, and errors. |
| 4. RPC and saved sessions | Close the gaps in the [RPC and session map](upstream-rpc-session-parity.md), starting with forks across compaction checkpoints, missing history, and tree operations while busy. Verify saved JSONL, IDs, restored context in the next provider request, and preservation of the original branch. |
| 5. TUI and editor | Close remaining observable gaps in the [TUI map](upstream-tui-extension-parity.md), including wrapping, Unicode width, input decoding, history, paste, resize, and terminal restoration. Use real PTYs in regular and fullscreen modes and compare submitted text, rendered output, and terminal state. |
| 6. JS/TS extensions, packages, and SDK | Exercise package installation, discovery, updates, removal, trust, extension lifecycle, custom rendering, and documented SDK entry points. Run the same fixture package against both implementations and compare hooks, UI output, configuration, session effects, and errors. Record any public API that still needs implementation. |
| 7. Provider transports | Complete the [provider matrix](direct-provider-verification.md). Verify each advertised wire protocol with deterministic fixtures, including streaming, tool use, resume, retry, cancellation, and error diagnostics. Run direct OpenAI, Anthropic, Gemini, and other configured endpoints with authorized credentials. Record actual model and outcome separately for live and simulated traffic. |
| 8. Windows and migrations | Verify the native Windows fixes on CI and exercise sessions, prompts, credentials, extension acknowledgment, shell selection, drive/UNC paths and cancellation. Use an interactive Windows terminal for Ctrl+C, paste, resize, and restoration. Record host, shell, test revision, and results. |
| 9. Distribution and attribution | Produce installable artifacts for the supported OS/architecture matrix, stage pinned docs/examples and notices, and test clean installs. Verify path discovery, system prompt text, token estimate, help, version, artifact hashes, and ownership from each installed artifact. Record any intentional observable differences for owner review. |
| 10. Release performance and provenance | Prepare and validate the benchmark harness now. After integration, benchmark official Pi and the actual release artifacts on the same host with the same inputs. Measure startup, peak RSS, large-session resume, and an end-to-end tool turn. Report repetitions, spread, hashes, source SHA, and any regressions. Verify that SHA on GitHub. |

The reconciler merges compatible changes, resolves overlap, checks the inventory for orphaned cases, and reruns the Rust suite, executable comparisons, native matrix, installation checks, and release benchmarks on the final revision. Outstanding live credentials and interactive host requirements remain visible in the evidence record.

### Compaction follow-up comparisons

The [agent-loop probe](../tests/reference/agent-loop-followups.py) compares public events, RPC acknowledgments, and the ordered prompt history sent to the provider. Six two-follow-up RPC scenarios cover synchronous hooks, each possible first winner, and delayed hooks that finish during inference or after settlement. In `multi-original-wins`, the original prompt settles first, then the second follow-up runs before the first.

Multiple JSON follow-ups now match in the synchronous, post-settlement, and held-provider cases, including exit status, error text, settlements, and the persisted session. An RPC input hook that transforms both prompts remains open. The transformed seed must still report enough tokens to trigger compaction. In RPC, check the extension hook invocation order as well as the provider request. For a hook released on a rejected prompt's settlement, the active inference may still be running. Use the held-provider and post-settlement scenarios to distinguish those outcomes.

The tool-turn variants repeat the collision while the winning turn spans a second provider request. In JSON, a loser released between requests or while the second request waits in `before_provider_request` disposes the print run: the second request is never sent, the tool result is not persisted, and the process exits 1 with the concurrent-prompt error. A loser released after the tool turn settled is queued and starts its own turn. In RPC, a loser released during the winning turn is acknowledged `started` and dropped; the tool result still reaches the second request and the session ends after the winner's answer, while a loser released after settlement starts its own turn. Releasing the loser while the second response is in flight is a scheduling race in both implementations: the prompt is either rejected (dispose, exit 1) or queued behind the in-flight turn (exit 0). The probe accepts both shapes for that pair and keeps it out of the default matrix.

The [single-follow-up probe](../tests/reference/preprompt-compaction-followup.py) checks JSON and print disposal. When a follow-up finishes after shutdown, both binaries send the saved history through the original answer on subsequent provider requests. The JSONL transcript ends at that answer. The tool fixture checks the late tool-call hook, access through captured and fresh extension contexts, the absence of tool side effects, and the final text printed to stdout. Timing during an active single-shot provider request and overlap with additional CLI prompts still need comparisons.

The [Unicode provider comparison](../tests/reference/unicode-surrogate-suite.py) covers tool results passed to model SDKs. The separate [saved-session RPC comparison](../tests/reference/session-surrogate-replay.py) reproduces a remaining difference. Pi replays a user message containing a lone surrogate and an opaque extension object with three distinct keys. Rust drops both entries during load, leaving the next message pointing to a missing parent. Preserve the original JS strings during session loading, branching and extension access, and check the normalized text at the provider boundary.

The terminal input checks also exercised an extension consuming just the low surrogate of a typed emoji. Pi passes the remaining lone surrogate to the prompt input hook. The Rust editor currently supplies U+FFFD in that case. Preserve the original code unit through the editor and extension boundary alongside the saved-session string work.

## Credential storage

The [auth-storage suite](../tests/reference/upstream-suites/S3c6aa63c02.json) verifies eight literal cases for file-backed credential resolution and writes. Two additional POSIX cases cover new-file and existing-file permissions. Interactive key rotation and loopback OAuth refresh preserve an existing file's mode. The [SDK comparison](../tests/reference/package-sdk-surface.py) separately checks raw reads through `readStoredCredential`, including a BOM, command and environment references, and missing or malformed files.

The [cross-implementation interop comparison](../tests/reference/credential-interop.py) drives both binaries through one shared profile. It covers serial rotation in both orders, deterministic first-winner races in both orders, simultaneous and native races, malformed stores, stale and legacy lock files, SIGINT cancellation of a blocked waiter, and lock/temporary-file cleanup. The [lock-ownership comparison](../tests/reference/credential-lock-ownership.py) adds process-barrier takeover tests, replacement/deletion detection, heartbeat behavior, simultaneous stale reclaim, held legacy locks, and symlink aliases. It checks that a Rust owner whose lock was replaced refuses the credential write and does not remove the new owner's lock. A holder using the pinned Pi `proper-lockfile` package confirms the same compromise callback. The same interop script against `7a55983` (before the directory lock) reported 48 failures, including Pi failing after a Rust run, duplicate refresh requests, immediate failure instead of waiting, and leftover `auth.json.lock`/`oauth-refresh-*.lock` files. The ownership script against the pre-ownership build did not reach the takeover phase because the holder's lock disappeared; the fixed build preserves the takeover lock and refuses the stale write. Both scripts pass on macOS arm64.

Remaining open: native Windows and network-filesystem lock semantics, different symlink aliases refreshing concurrently (matching Pi's literal-path lock), cancellation of a live interactive login or logout while a refresh holds the lock, preservation of filesystem ACLs across replacement, and refresh against real provider endpoints. The `auth` command gives its own refresh a 15-second deadline, while a waiter may wait up to 30 seconds for the lock; a stalled holder therefore aborts and releases before the waiter's deadline. Pi's own CLI has the same 15-second deadline as its `proper-lockfile` heartbeat, so the ownership script exercises the pinned lock library directly for the Pi-owner compromise case.

A macOS run on the credential changes marked a shell command cancelled but observed the command's later `touch leaked` side effect. Three isolated replays and a full Cargo rerun with eight test threads passed. Reproduce the failure with explicit parent and child handshakes in the [shell-interception fixture](../tests/fixtures/user_bash.py).

## Faux provider SDK

The [faux-provider candidate](https://github.com/dennisonbertram/pi-port/tree/review/faux-provider) passed all 23 cases from the pinned suite through the two public extension hosts. A separate [registration-order comparison](https://github.com/dennisonbertram/pi-port/blob/f93b86b/tests/reference/faux-registration-order.py) found three differences. Pi reserves the first response and increments the call count before returning the stream, preserves that response when a callback replaces the queue, and keeps a replacement registration active when the previous handle unregisters. These failures in the original candidate were fixed at `1094c8d`. All 23 pinned cases and the registration-order comparison passed on that revision.

## Interactive dogfood regressions from fe958d3

The macOS report used the Rust binary at `fe958d3`. Direct comparisons below use the official Pi 1.0.0 executable and an isolated agent directory.

At `53b838d`, all 24 cases from the original dogfood suite passed on macOS arm64 with live Morph models. The original report recorded 17 passes. The full macOS Cargo suite passed 1,030 tests with 7 ignored. The active-input comparison produced identical results for official Pi and Rust in all 12 scenarios on macOS. The same Rust revision also reproduced those 12 results on Linux arm64. The footer comparison matched 19 screen snapshots, covering the indexed system theme and a named theme. Terminal-reported RGB palettes have a separate check. These counts describe different suites and are tracked separately from the upstream case inventory.

The same revision passed all 28 suites selected by the reviewed-suite runner, covering 918 upstream literal cases. A Windows x86-64 GNU/LLVM cargo check also passed. Running the interactive and migration tests on native Windows remains open.

At `37f60d1`, all 24 original dogfood cases passed again on macOS arm64 with live Morph models. Against official Pi, the same Rust binary matched 25 theme-menu checks, 24 settings changes, seven restart checks, nine terminal-image settings combinations and 19 footer snapshots. The full native Cargo run passed 1,053 tests with seven ignored. Terminal-reported palette handling is still under review.

| Area | Evidence and remaining work |
| --- | --- |
| Turn input | The [real-terminal comparison](../tests/reference/interactive-turn-input.py) holds a provider response while the user types. It checks visible text, Esc cancellation, draft and cursor preservation, Ctrl+C clearing, Enter steering, Alt+Enter follow-up, Alt+Up restoration and the text and order of requests. The live dogfood suite also exercises cancellation of a model-started shell tool. Extension commands entered during a live turn run immediately with live context, including `isIdle()` and `waitForIdle()` after the turn settles; `/session` and `/name` also execute immediately, while other built-in commands queue until the agent is available. The [live-command fixture](../tests/fixtures/turn_commands.py) covers regular and fullscreen terminals, marker persistence, live `/session` and `/name`, the preserved draft, follow-up queuing with Alt+Enter, and `waitForIdle` receiving the completed assistant turn. Extension commands that open a terminal dialog during a live turn are not supported yet and can leave the command waiting for input, and extension input hooks for queued submissions and the final Windows console run remain open. |
| Reload command | The [turn-history comparison](../tests/reference/interactive-turn-history.py) submits a turn before and after `/reload` in regular and fullscreen terminals, using both fresh and resumed sessions. Both CLIs show each prompt and reply exactly once and retain the same indented reload notice after the next turn. A separate project-trust difference remains when local resources change between startup and reload. Official Pi sometimes saves an implicit trust decision during reload. Rust re-evaluates the current project policy. |
| Default footer | The [footer comparison](../tests/reference/footer-parity.py) exercises startup, paid usage, model and session changes, context warnings, branch and extension statuses in real terminals. The [widget fixture](../tests/fixtures/widgets.py) exercises custom-footer replacement, resizing and restoration. RGB colors negotiated from a terminal and live branch-watcher timing still need verification. [Footer notes](default-footer.md). |
| Debug command | [Interactive debug comparison](../tests/reference/interactive-debug.py) exercises the command and two encodings of Ctrl+Shift+D. Both binaries preserve the draft and write terminal rows with cell widths and session messages to `pi-debug.log`. The Rust check also exercises recovery from an unwritable log. Typo creates the log readable by its owner only (`0600`). Differences in the underlying rendered UI remain visible in the log. |
| Settings | The selector includes theme, TUI mode, default trust, and per-model thinking levels. The [per-model comparison](../tests/reference/settings-thinking-parity.py) checks arrow navigation, the configured cycle key, live extension reads after setting or clearing a level, provider requests, and restart behavior. The [selector comparison](settings-selector-parity.md) checks displayed values, persisted settings, conditional image rows, restarts, and the theme submenu with live preview, automatic light/dark pairs, Apply, Cancel and Change mode. Controls for warnings, rendering, input and fullscreen mouse behavior remain open. |
| Example extensions | The [official example comparison](example-extensions-parity.md) checks all fourteen imports named in the dogfood report and drives nine behaviors against official Pi. Six examples still need their interactive flows checked in this fixture. Verify extension tool discovery on a clean install and ordering when extension and native tools write to the same file. |
| Managed search tools | On macOS arm64, official Pi and Rust each returned the same errors with an empty offline cache, installed ripgrep 16.0.0 and fd 10.5.2 from GitHub on first use, and returned the same search results on a subsequent offline run. [Live comparison](../tests/reference/managed-search.py). Extension-created grep and find tools use the same managed cache as native tools. The [extension comparison](../tests/reference/extension-managed-search.py) matched Pi in print and RPC modes for an empty offline cache, a populated cache, and asynchronous registration. Rust fixtures cover download and offline reuse, PATH precedence, retry limits, failed downloads and parallel interactive startup. On native Linux arm64, Rust also passed all three phases in a clean Debian container. The same phases passed on native Linux x86-64 for both executables at `7bfe479`. Native Windows download checks remain open. The [native matrix](https://github.com/dennisonbertram/pi-port/actions/runs/46097807641) at `c0b2520` could not start because of the repository’s Actions budget. |

The second dogfood run also covered subprocess identity, nested tools and retry handling. A paired shell-tool check started both CLIs with inherited agent-identity variables. Child tools and extension hosts now receive `AI_AGENT=pi` and `PI_CODING_AGENT=true` from the port. The tool check passed in both binaries alongside the existing model, reasoning and session fields.

A separate paired extension called `ctx.executeTool("bash", ...)` from inside another tool. Pi returned a child call ID ending in `/1`, `isError: false` and the shell output under `outcome.result.content`. The port now runs these calls through the tool batch and returns the same `{toolCall, result, isError}` outcome. The extensions fixture covers a built-in, an extension tool, an MCP tool with progress, a missing tool, pre-aborted and later-aborted custom signals, sequential tools (including a call made while the caller holds the queue) and the single-call fallback; the Rust events carry the child id, `parentToolCallId` and the `nestedCalls` record. Remaining limits are listed in [extension-api-surface.md](extension-api-surface.md#tool-execution-context-ctxtools-and-ctxexecutetool).

The nested-call fix shipped in `6fde3d0`. The original round-two reproduction returned the same shell output, success flag and child ID (`call_1_0/1`) in Rust and official Pi. The full macOS arm64 Cargo run on the merged source passed 1,040 tests with seven ignored.

The public extension shell tool now streams progress like Pi. The port had concatenated chunks in a `BashOutput` buffer and only set the text when the command finished, so every `onUpdate` frame was empty; it also kept no bounded tail, spooled no complete output, and read the 1 MiB structured head/tail after truncating text. `src/extensions/core-api.mjs` now carries a module-private port of upstream `output-accumulator.ts`: a streaming UTF-8 decoder, a byte- and line-bounded rolling tail, a temp-file spool for the complete output, an initial empty update, Pi's 100 ms leading-edge timer with a trailing flush, a post-finish output guard, and a Unicode-safe head/tail full-output read. The same file gained Pi's timeout bounds (`Invalid timeout: …`, maximum 2147483.647 s) and the `128 + signal` exit code. The [SDK shell progress comparison](../tests/reference/sdk-shell-progress.mjs) drives the official `dist` tool factory and the port's public factory in one process across 19 scenarios (chunked progress, empty output, split Unicode, line and byte overflow, 1 MiB head/tail, spool completion, post-finish data, abort, timeout, signal exits, invalid timeouts, real-shell truncation). All 19 match, and the three-chunk repro reports the same frames as official Pi (`""`, `"first"`, `"first second"`, `"first second third"`). The native Rust shell path already matched: `bash-updates`, `bash-throttle`, `bash-truncation` and `bash-byte-truncation` agree with official Pi across three runs.

The [abort token suite](../tests/reference/upstream-suites/Sb2a177f88c.json) records stop reasons, usage and error text for each wire transport. The token assertions pass for the exercised streams. Error wording at the point of cancellation still varies. For example, OpenAI Chat Completions returned `Request was aborted` in Pi and `Request aborted` in Rust. Compare early cancellation, mid-stream cancellation and unexpected EOF separately before changing those error messages.

The [interactive retry comparison](../tests/reference/interactive-retry.py) exercises regular and fullscreen terminals against a loopback 503. Both binaries displayed the three-to-two-second countdown, accepted Escape and the remapped interrupt key, preserved the draft and cursor, and completed the next prompt. The [retry status comparison](../tests/reference/retry-status.py) also checks recovery, exhaustion, and the final error while an extension hides the ordinary working indicator. All eight scenarios passed on macOS arm64. The native editor shows the status on a separate line. Official Pi embeds it in the default editor's top border. Border placement, resize, and custom editor rendering remain open.

The [MCP session suite](../tests/reference/upstream-suites/Sd49d3da59a.json) tracks 36 literal titles and eight generated cases. Twenty-two literal cases and two generated cases now have reviewed comparisons. Twenty remain open. Both CLIs issue the first model request while an indirect server is connecting. The [suite comparison](../tests/reference/agent-session-mcp-suite.py) holds the handshake until the loopback provider sees a request. It checks scripts that use the server, scripts that do not, the one-time ten-second direct-server deadline and its RPC notification. On a later prompt, the session records the new server instructions after the preceding assistant reply and before the next user message. [Registration checks](../tests/reference/mcp-unhandled.py) verify that when a replacement MCP extension has no connector, the CLI reports each server once, with its owning extension path and registration event. Code Mode tool samples now preserve input types, structured MCP results and resource output types across discovery methods. The [connection lifecycle comparison](../tests/reference/mcp-lifecycle.py) exercises a peer that exits between calls and a peer that exits before replying to a call. All eight stdio/HTTP lifecycle scenarios matched on a rerun. In an earlier run the official executable reported a closed connection on the second call after the first peer had exited. The next call recovered.

Two additional RPC probes reproduce a missing warning. With an indirect server configured and neither discovery tool active, official Pi emits one warning explaining that the MCP tools cannot be called. When Code Mode is available but automatic activation is disabled, the warning includes `(autoEnableCodemode is false)`. Rust reached the model with the same empty tool list in both scenarios and emitted no warning. The upstream cases covering these warnings remain open.

The same comparison captures direct tool groups arriving in both possible orders, indirect resource tools selected with `--tools`, and session resume with both request-level and mid-conversation tool declarations. Official Pi and Rust remove previously discovered deferred declarations from a resumed provider request. An extension observing the initial `session_start` event still sees a difference: in the isolated deferred-server session Pi reports an empty active-tool list, while Rust already reports `tool_search`. Both expose `tool_search` when the next prompt begins.

A macOS full-suite run also observed the two nested `tool_execution_end` events in `parallel_file_mutations_serialize_nested_calls_across_symlinks` in reverse order. The write through the real path and the edit through the symlink both succeeded, and the file contained the expected final text. Six isolated reruns passed. A subsequent full macOS arm64 run with four test threads passed 1,056 tests with seven ignored. All 24 original dogfood cases also passed on the updated MCP runtime. The reference contract for event ordering under concurrent nested calls remains under investigation.

At `3388dec`, the macOS arm64 Cargo run passed 1,058 tests with seven ignored. All 24 original live Morph dogfood cases passed on the same production source. The [orphaned tool-call comparison](../tests/reference/tool-call-without-result-suite.py) verified the original assertions for 26 literal cases and four generated cases against a loopback provider, including the message histories in all 60 requests from each CLI.

The per-model thinking change at `72e5237` passed the full macOS arm64 Cargo suite (1,058 passed, seven ignored) and all 24 original live Morph dogfood cases. The separate settings comparison matched official Pi on all 24 existing controls, seven restart checks, and nine image configurations. The [dedicated submenu comparison](../tests/reference/settings-thinking-parity.py) also matched, including the active model, another provider with the same model ID, the F4 shortcut hint, on-disk values, and live extension reads after changes.

### Model streams and Anthropic SDK requests

The [extension SDK comparison](../tests/reference/models-runtime-parity.py) executes the pinned source assertions under Vitest and in both shipped extension hosts. It covers model factories, event delivery, transcript replay, text extraction, catalog metadata, validation, and Anthropic temperature options. All six Anthropic temperature cases pass with synthetic credentials. Omitting reasoning from an Anthropic `streamSimple` call disables thinking and preserves an explicit zero temperature on Opus 4.6 and Sonnet 4.6. The raw SDK now preserves Anthropic thinking, temperature and header options. The pinned adaptive-thinking cases and seven offline thinking-disable cases pass under both hosts. The eighth thinking-disable case requires a direct Anthropic credential. Direct credentialed Anthropic inference remains open.

One validation case remains open. With JavaScript's global `Function` constructor replaced, the pinned Vitest suite and the Rust extension validate and coerce the argument. The official standalone macOS executable throws while constructing the TypeBox validator. The other eight validation cases pass in both executables.


The live Morph dogfood suite passed 24/24 on macOS arm64 at `e6b340f` with a dedicated tmux socket. A simultaneous run on the shared socket missed five terminal cases. All 1,058 Rust tests passed on this revision, with seven ignored.

OpenAI-compatible chat now honors extension-supplied fetch and response callbacks. Loopback regressions exercise custom responses, body backpressure, stream locking, and errors on both raw and registry SDK calls.

On macOS arm64, both live OpenRouter regressions passed on published revision `dc14edb` with `openai/gpt-4o-mini`. They cover a text response, streamed read-tool execution, and a resumed session returning the saved marker. The isolated 24-case live Morph suite passed on the same revision. Direct OpenAI, Anthropic, and Gemini credentials remain outstanding.

The faux provider extension replay covers all 23 pinned cases and compares registration lifetime, deferred responses, chunk boundaries, partial-message identity, and cancellation. A signal before streaming consumes zero random chunk draws. Cancelling in the first block leaves later blocks untouched. An explicitly supplied aborted message preserves its own error and timestamp. See [faux-provider-observables.py](../tests/reference/faux-provider-observables.py).

The macOS arm64 archive built from `9d8e282` passed the installed-artifact checks against official Pi 1.0.0, including the full normalized prompt, local documentation paths and attribution. The Linux arm64 run at `1094c8d` exposed an intermittent mismatch in `preprompt_compaction_followup_sync_hooks`. The hook receipt log recorded the follow-up before the original, but the provider received only the original. Track the provider requests and settlement events in addition to hook arrival. That Linux run also lacked fd and ran as root, which invalidated its missing-tool and read-only-file checks.

The full macOS arm64 suite at `5466392` passed 1,078 tests with seven ignored.
The release built from `9d8e282` also passed all 24 live Morph dogfood checks.
Only a viewport fixture and this document changed between those commits.
A second Linux arm64 run, at `9d8e282` as an unprivileged user, reproduced
the synchronous compaction ordering failure. Debian's fd 8.6.0 rejected the
`--no-require-git` option used by both implementations, causing two search
failures. The fourth failure used the older header expectation in the viewport
fixture. The native Linux gate is still open.

On macOS arm64 at `c31a129`, both CLIs abbreviate a 1,001-character paste
entered during a held provider response. When the response finishes, official
Pi keeps the paste marker and its ID. Rust expands that draft into literal
text and reuses the ID on the next paste. Both executables still sent the
original two payloads after delete and undo in this scenario. The same marker
difference affected regular and fullscreen modes. The editor now carries its
paste registry, cursor and undo history across normal settlement. When Escape
restores a queued message, Pi puts the visible paste label into the restored
draft. The paired test checks that exact provider text, undo of a paste made
during the preceding turn, and a paste requested by an extension end hook.
The paired executable check
is [turn-paste-handoff.py](../tests/reference/turn-paste-handoff.py).

The native Linux arm64 suite at `177c8d9` passed both search cases with fd
10.4.2 and passed synchronous compaction in that run. Its multi-paste editor
fixture failed during undo. The npm package test passed in isolation once npm
was placed on PATH. GitHub Actions declined to start the
[platform matrix](https://github.com/dennisonbertram/pi-port/actions/runs/46113439599)
and [Windows console checks](https://github.com/dennisonbertram/pi-port/actions/runs/46113442301)
at `c31a129` because the repository Actions budget prevented runner allocation.

The full Rust suites at `c31a129` passed on macOS arm64 and native Linux
arm64 with 1,078 passes and seven ignored tests on each. The Linux run used
fd 10.4.2, Node 24.11.1 and npm with an unprivileged account. The earlier
synchronous compaction failure remains open because it has reproduced on two
Linux runs. The macOS archive from `8c6e39a` passed the clean install and all
24 live Morph dogfood cases. Both opt-in OpenRouter tests passed on the same
production code.

### Verification at 73cd894

The published Rust revision passed 1,083 tests on macOS arm64 and Linux arm64.
Each default run ignored ten fixture-driven or credentialed tests. The macOS
coordinator separately ran all 50 approved upstream suites at the pinned Pi
1.0.0 revision. All 50 passed and exercised 1,232 reviewed literal cases.
The complete ledger, which also includes individually mapped assertions, has
1,501 reviewed cases out of 5,044. The two credentialed OpenRouter tests passed
on this revision, including a streamed tool call and session resume.

The terminal-image comparison exercised eight PTY scenarios on both arm64
platforms. Extension discovery passed 31 pinned cases and a separate CLI check
for two extensions with different private copies of the same dependency.
Skill discovery passed 28 pinned cases. A CLI comparison checked that tilde
and absolute paths discover the same real skill and preserve its source information.

### Fullscreen transcript verified at eeeec37

The first reply on 73cd894 erased the current prompt from the fullscreen
transcript. Official Pi passed seven initial history scenarios and Rust passed
the two regular-mode scenarios. At eeeec37 both executables passed eight
history scenarios on macOS arm64 and Linux arm64, including fresh and resumed
sessions, scrolling while a reply streams, error retention and persistent
`/session` output. Run [the history comparison](../tests/reference/interactive-turn-history.py)
with the two executables. Preserving earlier turns across `/reload` is a separate open check.

Fullscreen redraw now replaces the previous tool progress rows, including
multiline extension output. The integration tests check the terminal cells
during progress and after settlement, a narrow terminal's wrapped reply,
and the visible reply before the terminal progress indicator clears. Both
arm64 platforms passed the eight terminal-image comparisons and the
regular and fullscreen busy-editor paste comparisons on this production code.
The Windows x86-64 GNU LLVM build succeeded. Native Windows testing remains open.

The default Rust run passed 1,084 tests on macOS arm64 and on a repeat Linux
arm64 run. Both ignored ten tests. The initial Linux run passed 1,083 tests
and failed `json_mode_preprompt_compaction_followup_rejects_original_prompt`
because the original prompt was accepted. The compaction scheduling issue
remains open. These terminal regressions add no entries to the upstream case count.

### MCP, branch summaries and compaction summaries

The [MCP extension suite](../tests/reference/upstream-suites/Safc764f03e.json)
adds 23 reviewed literal cases and a separate POSIX tilde-expansion case.
Revision 42b1499 passed all 24 comparisons against Pi's pinned Vitest suite
on macOS arm64. The tests exercise real stdio peers and loopback HTTP servers,
including provider token delivery, OAuth rejection, reconnects and log notifications.
The CLI reports `needs-auth` without an error field on repeated HTTP 401s,
as observed on official Pi for both OAuth and provider-backed servers.

The [branch-summary comparison](../tests/reference/branch-summaries.py) adds
five reviewed literal cases. At eeeec37, `ctx.navigateTree` failed to save a
valid extension-supplied summary. At 7650aac the five pinned upstream assertions
passed, and both CLIs passed 23 end-to-end scenarios on macOS arm64 across
the four comparison groups. These include saved usage, summary output caps,
tool-call and length-stop errors, transient failures and retry events. The
provider endpoints in these comparisons are loopback fixtures.

With these 28 cases the ledger has 1,529 reviewed and 3,515 remaining.
Separately, the native Linux JSON comparison for two synchronous
compaction follow-ups still diverges. Both binaries rejected the original
prompt before inference. Official Pi ran both follow-up hooks and emitted
two settlement events. Rust ran the first follow-up hook and emitted one.
The Rust-only test for this scenario also intermittently accepts the original
under load. Reproduce with `tests/reference/agent-loop-followups.py` and
arguments `--scenario multi-sync --mode json`.

### File mutation completion and terminal handoff

On Linux arm64 at 11a13bc, a nested Code Mode write followed by an edit through
a symlink produced the right bytes but occasionally reported the edit as
finished first. The file reservation now covers delivery of the completion to
the event dispatcher. On 4484144, the [file mutation comparison](../tests/reference/mutation-queue-ordering.py)
passed all nine scenarios on both macOS and Linux arm64. The Linux nested
same-file regression also passed 32 consecutive runs. The fork and nested-picker
PTY tests now wait for the new token total in the idle editor before sending
keys that assume the turn has completed.

The full Rust run at 7f013b3 passed 1,108 tests on macOS arm64 and 1,109 on
Linux arm64, with ten explicitly ignored on each. Linux has one additional
PTY hangup regression. On production code 4484144, all 53 approved comparison
suites passed together on macOS, covering 1,260 literal upstream cases, and
the Win64 GNU/LLVM cross-build succeeded. The change from 4484144 to 7f013b3
only updated documentation and the editor fixture. Native Windows execution
and native Linux x86-64 verification remain open.

### Remaining compaction retry cancellation difference

Send RPC `compact` to a local provider that returns one HTTP 503 and then
succeeds. At `summarization_retry_scheduled`, send either `abort` or
`abort_retry`. The latter acknowledges immediately on both CLIs. Official Pi
then retries and saves a summary. Rust at 730a469 instead cancels that wait
and returns the earlier HTTP 503. A general `abort` makes one request and saves
nothing in both CLIs, but Rust also reports the stale HTTP error in this case.

| Cut point | Official Pi after abort | Official Pi after abort_retry |
| --- | --- | --- |
| Inside the last turn | Turn prefix summarization failed: The operation was aborted. | Three requests and one saved entry |
| At the start of the last user turn | Compaction cancelled | Two requests and one saved entry |

In the [branch-summary fixture](../tests/reference/branch-summaries.py), use
`keepRecentTokens = 1` on its four-message tree for the split case. Append
one user message as the child of the last assistant for the whole-turn case.
Use `maxRetries = 2` and a retry delay long enough to send the second RPC
command before the next attempt. Check the saved session and the ordering of
both command responses and all retry events.

### Public extension input and cache notices

The public TUI `Input` component passed all 36 pinned Node cases through
the official and Rust extension hosts on macOS at 9299b1c. The adapter also
checks 20 additional probes and the native input dialog independently.
[Input comparison](../tests/reference/tui-input-sdk.py)

All 11 cases in Pi's `cache-stats.test.ts` passed against Rust's session
accounting, live miss detection and persisted message lookup. A terminal
comparison checks cache notices. Deliberate difference: Typo has no Claude
subscription sign-in, so it has no subscription warning. It also replays
Anthropic thinking-drop diagnostics, summary costs after reopening a session,
and fresh compaction costs in both layouts using local fixtures.
[Terminal comparison](../tests/reference/settings-notices-parity.py)

These two suites bring the ledger to **1,576 of 5,044** reviewed, with
3,468 cases remaining. The 36 public Input cases exercise the JavaScript
extension API provided by the Rust CLI.

At `cc5906b`, the full Rust suite passed 1,124 tests on macOS arm64 and
1,125 on Linux arm64. Each run ignored ten tests. All 55 reviewed upstream
suites passed together on macOS at `14ad128`, covering 1,307 literal cases.
The subsequent changes stabilized terminal and shell test fixtures. The
Windows x86-64 GNU/LLVM build passed at `4ec029f`. Native Windows and Linux
x86-64 runs remain open.

### Built-in provider SDK suite

At `eaf589b`, all 30 cases from Pi's `packages/ai/test/providers.test.ts`
passed in both the official and Rust extension hosts. Extensions can now
import `envApiKeyAuth` from the SDK root and compatibility entry points.
The Rust package and resource tests also passed (9 and 72 tests).
All 56 suites reviewed at that revision passed together on macOS, covering 1,337 literal upstream cases.
[Provider suite comparison](../tests/reference/providers-suite.py)

### Credential locking and packaged changelogs

Published revision `fdb2b38` passed 1,146 Rust tests on macOS arm64 and 1,147 on Linux arm64. Each run ignored ten. The Windows x86-64 GNU/LLVM cross-build succeeded. Native Windows and Linux x86-64 execution remain open.

Credential printing and `auth check` were compared with Pi on macOS and Linux arm64 using fresh and stale locks. The full Linux run during integration exposed a separate contention issue when eight clients tried to migrate one legacy MCP credential. The fixed build passed the competing-accounts regression 80 consecutive times. Five additional runs held a local writer past the cross-process retry window and verified that the next local writer could finish.

The distribution includes both changelogs and records Pi's release version in shared settings. Eleven startup scenarios matched on macOS, including read-only settings. Both pinned changelog URL cases passed. All 57 reviewed suites passed together on that revision, covering 1,339 literal cases.

### Fullscreen reload and wheel scrolling

At `c912a07`, the full Rust suite passed on macOS arm64 (1,146 tests) and Linux arm64 (1,147). Ten tests were ignored on each platform. The Windows x86-64 cross-build succeeded. All 12 terminal-history scenarios passed against each CLI on each arm64 platform. Reload kept the earlier turns and showed the same notice in regular and fullscreen mode on fresh and resumed sessions. A second consecutive fullscreen reload also matched on macOS. The Linux credential interoperability comparison and all 11 changelog startup comparisons passed on the combined revision.

At `ce937f9`, **58 reviewed suites passed together on macOS, covering 1,345 literal cases**. The six pinned wheel-scroll cases called the Rust accelerator 47 times. They covered fixed line counts, acceleration, event bursts, gesture resets and fractional carry. The full reconciliation ledger records **1,614 of 5,044 cases reviewed**, with **3,430 open**. [Wheel suite](../tests/reference/upstream-suites/Seae092c96a.json)

### Built-in tools and extension tool factories

At `675ca2d`, all 85 upstream Vitest assertions in `tools.test.ts` passed in both runs. The native tools and the port's public extension factories verified **79 literal cases and two generated cases**. Four cases use upstream shell-resolution internals and remain open in the ledger. The public factory comparison exposed a race on timeout and cancellation. The port now finishes writing truncated output before returning its file path. The public factory's shell tool now also emits Pi's streaming progress frames and bounded full output (see the [SDK shell progress comparison](../tests/reference/sdk-shell-progress.mjs) and [shell execution parity](shell-execution-parity.md#public-extension-shell-tool-progress)); re-running the suite on the same pin still reports 79 literal, two generated, four TS-only and 85/85 in both the oracle and Rust runs. The ledger covers **1,693 of 5,044 cases**, with **3,351 open**. [Tools suite evidence](../tests/reference/upstream-suites/S13eeb01daf.json)

At `d2606a6`, all 59 reviewed suites ran together on macOS and passed 1,424 literal cases. The full Rust runs for the tools changes passed 1,152 tests on macOS arm64 and 1,153 on Linux arm64, with 12 ignored on each. The Windows x86-64 executable cross-built successfully.

### Model registry and the bundled plan-mode extension

At `7bfe479`, the official Pi 1.0.0 and Rust executables passed all 87 model-registry cases through the public extension SDK. The comparison exercises provider authentication, runtime registration, caller-supplied model headers, environment changes after startup and request routing to a loopback server. A separate check passed on both hosts for caller-supplied headers with a registered provider and with an unknown provider. [Model-registry evidence](../tests/reference/upstream-suites/S8d8833bcc0.json)

Both executables ran the 33 pinned plan-mode utility cases through the bundled TypeScript example. The RPC checks also toggled read-only tools, showed the todo list, executed a two-step plan and checked the persisted completion state. The package check verified the shipped example files against the pinned source. At that revision the ledger covered **1,813 of 5,044 cases**. [Plan-mode evidence](../tests/reference/upstream-suites/S8c2d7d4caf.json)

The terminal comparison now checks the exact Alt+Up status for zero, one and two queued messages in regular and fullscreen modes, including an empty queue while idle. Both executables passed those checks. Two Rust runs missed the visible draft on the first screen sample after Escape in regular mode. The draft and cursor survived and the next request contained the expected text. Six follow-up runs per executable observed the draft at first sample. [Active editor comparison](../tests/reference/interactive-turn-input.py)

At `2ec1970`, all **61 reviewed suites passed together on macOS**, exercising **1,544 literal upstream cases**. On Linux x86-64, both the official executable and the extracted Rust release passed all 87 model-registry cases and all 33 bundled plan-mode cases.

### Native Linux x86-64 and release measurements

At `2ec1970`, all 1,157 default Rust tests passed on an Ubuntu 24.04.5 x86-64 VM, with 12 ignored. The packaged binary passed the strict artifact check and all five release benchmark workloads against official Pi 1.0.0. Median RPC startup was 6.33 ms for Rust and 379.23 ms for Pi. The 20,000-message resume measured 124.49 ms and 435.61 ms. The Windows x86-64 cross-build also passed. Native Windows execution on this revision and live direct-provider gates remain open. [Results and reproduction commands](platform-verification.md#native-linux-x86-64-verification-at-2ec1970)

### Prompt arbitration and remaining ordering differences

- The [print-mode implementation](../src/agent.rs) dispatches synchronous compaction follow-ups in host order. The synchronous JSON case now invokes both follow-up hooks and settles both collisions before exiting. RPC plain, transformed and handled input match their reference request and acknowledgment order. All ten single-follow-up and disposal comparisons passed on macOS.
- A delayed original can finish either during or after a competing turn. The controlled JSON cases now match. In `multi-settled-delay-original`, both CLIs send two provider turns. In `multi-held-delay-original`, both reject the original while the first provider request is held: `agent_start` is followed by two settlements and no `agent_end`, both stderr lines carry the concurrent-prompt error, the process exits 1, and the session keeps only the follow-up user message. The run lifetime is now a single mutex-protected state machine (`PrintRun` in `src/events.rs`). A watcher publishes its outcome and decides collision in the same critical section, so the reader cannot observe a late outcome before the decision, and it cannot abort a run that has already finished. `PrintRunGuard` gives each competing invocation a new epoch and disarms it on every return path, so a hook that outlives its run becomes a no-op instead of rejecting a later RPC or interactive prompt; the watcher stops polling once its epoch is disarmed, and unarmed runs keep no lifetime state. The winner is armed when it takes the turn, which also closes the window between hook selection and the first provider call. Regressions are `json_multiple_compaction_followups_reject_original_while_turn_is_held` plus `json_original_hook_failure_before_the_winner_rejects_without_starting_a_turn`, `json_original_hook_failure_during_a_held_winner_disposes_the_run`, and `json_original_hook_failure_after_the_winner_keeps_both_turns` in `tests/events.rs`, with four `print_run_tests` unit cases. The comparison now has 25 scenarios, including original-hook failures before, during and after the winner. The remaining races are unheld: the hook completion races the provider request itself. `multi-delay-original` (JSON and RPC) and `multi-delay-followup` (RPC) stay open because official Pi varies between rejecting before the request and sending the turn then disposing it, while Rust rejects deterministically once its epoch's winner is active. Three full side-by-side runs matched 23, 22 and 21 of 25; every failure was one of those unheld races or the abort-hook race. The abort-hook RPC comparison varied in the same way: official Pi sometimes sends the follow-up turn before the abort lands and Rust does not. The later provider-boundary comparison below controls the hook-versus-request order. Run [the prompt-order comparisons](../tests/reference/agent-loop-followups.py).

The [case ledger](upstream-case-reconciliation.md) and
[remaining cases](unverified-upstream-cases.txt) identify the individual assertions.

Four additional upstream suites cover image-capable model catalogs, transcript tool changes, forced adaptive thinking and disabling thinking. Together they add 36 verified literal cases. Three generated adaptive-thinking rows also passed. Both hosts skipped the credentialed Anthropic case. This brought the ledger to 1,849 reviewed literal cases.

Alt+Up during a streaming turn now preserves fullscreen scrollback. After restoring a queued draft, the official and Rust CLIs both let the user page back to the first message. [Terminal history comparison](../tests/reference/interactive-turn-history.py)

The Anthropic mid-conversation suite exposed a discrepancy in returned assistant messages. The outgoing request used the requested effort, but the assistant stored the default level. Rust now shares the selected value between the wire marker and the assistant message used for replay. All 11 original assertions passed on both executables, including omitted effort, the five explicit levels, historical marker ordering, and beta headers. Six are literal cases, bringing the ledger to 1,855 reviewed literal cases. [Mid-conversation effort evidence](../tests/reference/upstream-suites/S2985454158.json)

The package-manager suite now accounts for 119 reviewed literal cases. Both the untouched Vitest suite and the Rust-backed adapter passed all 127 assertions. The separate official/Rust CLI comparison matched in 44 isolated npm and Git scenarios. Eight cases remain open, including progress callbacks and checking for available updates. Official Pi exposes `DefaultPackageManager` to extensions while Rust currently lacks this SDK export. [Package evidence](../tests/reference/upstream-suites/Sb23b38817c.json)

The extension runner adds 49 reviewed literal cases and six generated rows. Both shipped executables also exercised RPC fork options and pre-settlement hooks, including rejected context edits, validation error precedence, and continued dispatch after a handler fails. [Extension-runner evidence](../tests/reference/upstream-suites/S1aaa1f91e0.json)

The ledger covers **2,023 of 5,044 literal cases**, with **3,021 open**.

The terminal comparison checks visible tabs, Thai and Lao AM characters, and tabs embedded in terminal control sequences across the prompt, widgets, custom header/footer, and overlays. All eight regular/fullscreen checks passed on macOS. Fullscreen history retained its first message after a queued prompt was restored. The Kitty redraw probe observed three cropped placements in official Pi and 28 in Rust in each of the two scroll runs. Both applications reused image IDs and produced valid source crops; exact redraw frequency remains open. [Terminal normalization comparison](../tests/reference/native-terminal-normalization.py) and [Kitty redraw probe](../tests/reference/terminal-image-kitty-redraw.py).


The local mock-provider dogfood suite passed 81 of 82 checks at `bbe205e` with the pinned upstream session fixtures and an isolated tmux socket. With `NO_COLOR=1`, dark and light produced identical captured output in the Rust theme test. Official Pi passed the same case. A rerun on `37e7bc1` also reproduced the difference.


The [named-theme comparison](../tests/reference/named-theme-parity.py) reproduced this difference on the submitted user message itself. At `fb6403b`, Rust and official Pi produced the same foreground RGB values under `NO_COLOR=1`: (222, 224, 225) for dark and (59, 63, 65) for light.

## Provider SDK verification at `1cd4cab`

The full macOS run passed all 74 approved suites with 1,779 verified literal cases. The wider ledger records 2,048 of 5,044 cases reviewed, with 2,996 open. Six additional upstream files cover classifier models, sampling options, Mistral transport and stop reasons, and OpenAI Responses sign-in and usage-limit errors. Both real OpenRouter smoke tests passed. [Case ledger](upstream-case-reconciliation.md) and [public SDK comparison](../tests/reference/models-runtime-parity.py).

Rust now omits the top-level temperature on ChatGPT sign-in requests, preserves in-place changes made by SDK payload hooks, and serializes Mistral payloads after those hooks. The Mistral timeout assertion passes in Node Vitest and the Rust extension host. The standalone Pi binary aborts the same pending read but reports “The operation timed out.” Its own test expects the contiguous word “timeout”. That literal remains open.

The full default Rust suite passed 1,174 tests on macOS arm64 and 1,175 on Linux arm64, with 14 ignored on each. The Linux pass ran as the ordinary `tester` account. An earlier root run bypassed the read-only file restriction and also caught an intermittent MCP catalog refresh ordering difference. The HTTP test observed the previous tool description after a change notification. That race remains under investigation even though the unprivileged run passed.

Two additional branches have executable comparisons. `review/sdk-fetch-options` at `c52a73f` adds six upstream fetch-option assertions, image API registration, Google global fetch handling, and an OpenAI header-auth regression. `review/system-palette` at `adb35dd` includes that work and terminal-reported color handling. Before integrating the combined branch, check the full platform and upstream results and the mock dogfood suite. Both CLIs passed the focused unsolicited color reply test in regular and fullscreen modes. The Rust and official default footer matched in all 19 comparisons.

## Terminal palette and public SDK verification at `e94e363`

The ledger records 2,066 of 5,044 upstream literal cases reviewed, with 2,978 open. Six newly reviewed fetch-option cases exercise the public SDK. Twelve exercise the Cloudflare and TypeSafe System One classifiers. Both standalone CLIs reject a mismatched TypeSafe API before the raw adapter runs. The upstream assertion about the adapter error remains open. [Case ledger](upstream-case-reconciliation.md) and [SDK comparison](../tests/reference/models-runtime-parity.py).

The source at `adb35dd` is identical to the integrated Rust source at `e94e363`. It passed all 75 then-reviewed suites (1,785 literals), 1,192 macOS arm64 tests and 1,193 native Linux arm64 tests. Both platform runs skipped 14 opt-in tests. Both live OpenRouter tests and the 82-case mock CLI suite passed separately. The Windows x64 GNU/LLVM binary cross-built on macOS. Native Windows execution remains open.

The palette comparisons cover default and reported terminal colors, named themes under NO_COLOR, and OSC replies before and after the terminal handshake. The earlier `c52a73f` run had one intermittent failure in the MCP first-prompt startup wait. In the isolated repeat Pi answered at 10.84 seconds and Rust at 10.41 seconds. The full `adb35dd` run also passed that check. The cause of the earlier failure is still unknown. [Terminal color input](../tests/reference/terminal-color-input.py) and [MCP comparisons](../tests/reference/agent-session-mcp-suite.py).

## Mixed tool dispatch and MCP discovery at `5da5f3e`

The integrated scheduler starts extension tool execution in source order through its synchronous entry, then permits independent asynchronous work. The comparison suite checks nested shell outcomes, update order within each call, correlated parent IDs, and source-order transcript results. All 71 tool scenarios and six scheduler stress scenarios passed against official Pi. The raw sibling completion sequence differed in the deadline race. Its assertions preserve the initial synchronous update, the per-call update sequence, and the transcript. [Mixed tool comparison](../tests/reference/parallel-tool-comparison.py) and [scheduler stress](../tests/reference/tool-scheduler-stress.py).

The scheduler source at `77c1608` passed all 77 reviewed suites with 1,797 literals, 1,192 macOS arm64 tests, and 1,193 native Linux arm64 tests. The three additional MCP discovery assertions introduced at `dd74208` passed separately on both CLIs. They cover the exact search description and namespace aliases, active tools after discovery, and the absence of a spurious warning when either discovery tool can reach the server. The ledger records 2,069 of 5,044 cases reviewed, with 2,975 open. [MCP comparisons](../tests/reference/agent-session-mcp-suite.py) and [coverage ledger](upstream-case-reconciliation.md).
## Commands during a turn and MCP discovery at `a533cbb`

The Rust CLI preserves the active draft while an extension command runs during inference. Six real-terminal comparisons exercise command execution, dialogs, session details, and follow-up input against official Pi. The MCP comparisons cover discovery through indirect tools and nested calls with discovery disabled. The ledger now records 2,071 of 5,044 original literal cases reviewed, with 2,973 open. [Terminal fixture](../tests/fixtures/turn_commands.py) and [MCP comparisons](../tests/reference/agent-session-mcp-suite.py).

The full test runs passed 1,193 tests on macOS arm64 and 1,194 on Linux arm64, with 14 ignored on each. Both live OpenRouter checks passed and the Windows x64 GNU/LLVM binary cross-built. Native Windows execution remains outstanding. In the first run of 77 reviewed comparison suites, 76 passed. The MCP suite failed its slow-server prompt-summary check and then passed all 27 credited cases on a separate rerun of the same revision. A separate observation remains open: during a pending extension hook, Rust can delay exposing the newly discovered catalog to the extension until the hook returns.

## Package, settings, and MCP integration under review

The [combined review branch](https://github.com/dennisonbertram/pi-port/tree/4e3b12cb0ab9eeb49ebc80d8d6f90ae54a2c124e) extends the main ledger by 97 upstream cases. Of these, 39 cover resource loading, eight cover package management, and 50 cover the public settings manager. The branch ledger records 2,168 reviewed and 2,876 open. The synthetic Windows editor fallback remains open. Official Pi's macOS executable retains its compiled fallback when the test overrides `process.platform`. Rust and the pinned TypeScript source pass all 51 original settings assertions.

The package SDK passed 40 comparisons on each CLI on macOS and Linux arm64, including manifest brace expansion, zero-directory glob matches and extended exclusion patterns. The single-call MCP comparison holds an HTTP response open until the client consumes the paginated replacement catalog. Both CLIs now refresh while the call is outstanding. Six scheduler comparisons passed on both platforms with ordered releases driven by actual tool end events. [Package SDK](https://github.com/dennisonbertram/pi-port/blob/4e3b12cb0ab9eeb49ebc80d8d6f90ae54a2c124e/tests/reference/package-manager-sdk.py), [MCP catalog test](https://github.com/dennisonbertram/pi-port/blob/4e3b12cb0ab9eeb49ebc80d8d6f90ae54a2c124e/tests/reference/mcp-dynamic-batch.py), and [scheduler comparison](https://github.com/dennisonbertram/pi-port/blob/4e3b12cb0ab9eeb49ebc80d8d6f90ae54a2c124e/tests/reference/tool-scheduler-stress.py).

Candidate `a320cc3` passed 1,239 macOS tests with 14 ignored. Its first Linux run exposed a race in the scheduler test's fixed delay. The replacement test requires a tool end before releasing the next worker. A subsequent Linux run showed that the HTTP test's simulated curl process could be closed after writing its reply and before recording the resumed request. The next revision records receipt before replying and still requires the client to consume the response. In the original comparison run, 76 of 78 suites passed. Official Pi exceeded a bound measured from process launch in the MCP timeout check, and the extension-discovery oracle reported one failure without an assertion name. The updated checks time the MCP notice from a ready RPC prompt, keep the MCP server blocked through settlement, and preserve the failing extension assertion. Full reruns of the combined candidate are pending.

## Integrated package and settings SDK and MCP scheduling

The runtime at `10c0e5d` passed all 79 reviewed upstream suites in one run, covering 1,899 literal titles through those drivers. The ledger also includes individually reviewed cases, for a total of 2,168 of 5,044 reviewed and 2,876 open. Rust's native suites passed 1,239 tests on macOS arm64 at `4e3b12c` and 1,240 on Linux arm64 at `5de24b5`; 14 opt-in tests were ignored on each. These revisions share the same production source. Extension discovery passed all 31 original assertions on both sides. The MCP timeout notice arrived 10.05 seconds after submitting the prompt to official Pi and 10.00 seconds after submitting to Rust. The provider request and settled active-tool list both stayed empty of MCP tools while server initialization remained blocked through settlement.

A separate rerun at `4e3b12c` failed the slow-server summary comparison. It waits for a marker written by the test server, which can precede client acceptance of the new catalog. Delivery to an extension already inside an active hook remains under investigation. The native HTTP transport regression now records a resumed request before writing the response, since the client may close its curl subprocess as soon as the response arrives. [MCP suite](../tests/reference/agent-session-mcp-suite.py) and [HTTP transport fixture](../tests/fixtures/mcp_http_curl.py).


### Provider request boundaries, terminal drafts and the resource-loader SDK

The [prompt-order comparison](../tests/reference/agent-loop-followups.py) matched official Pi on all 25 controlled scenarios at `0844f99`. The comparisons include a held pre-send hook, an in-flight HTTP request and an extension-provided stream. They check the requested prompts, acknowledgments, settlements, exit status and saved history where applicable. Five additional scheduling races can be run individually with `--scenario`. The 25-case count excludes those uncontrolled races.

The [terminal editor comparison](../tests/reference/tui-editor-parity.py) passed on macOS in regular and fullscreen modes. It checks the seven visible multiline draft rows in an 80 by 24 terminal and verifies that an extension sees the same text in its immediate readback and the next submitted prompt. The [native editor replay](../tests/reference/editor-suite-parity.py) passed 192 upstream editor cases on macOS at `0844f99` and with the Windows x64 test executable under Wine at `e33f23e`. These cases remain candidates in the ledger. The public `@earendil-works/pi-tui` `Editor` class now has its own 192/192 candidate receipt at `a13d35a` (`S7540b12cfe`), separate from the native replay; the native Windows console still needs separate verification.

The [resource-loader comparison](../tests/reference/compare-resource-loader-suite.py) passed all 50 original cases through both public SDKs at `c4da48a`. The additional 11 verified cases bring the ledger to **2,179 of 5,044 reviewed, with 2,865 open**. The native Rust comparison retains its recorded per-case limits. The full Rust runs at `0844f99` passed 1,252 tests on macOS arm64 and 1,253 on Linux arm64, with 14 ignored on each. Both live OpenRouter checks passed at `c4da48a`, including tool use and session resumption.


### Transcript search, keyboard input and queued compaction

The [fullscreen search comparison](../tests/reference/fullscreen-search-parity.py) exercises query editing, highlighting, navigation, scrolling and mouse input. The Rust search now uses Unicode case folding and tracks terminal columns for whole graphemes, including a match that starts inside a combining sequence. The [search regressions](../src/transcript_search.rs) check the original Pi results for Cyrillic folds, combining marks, wide emoji, literal punctuation, BOM and next-line characters.

The [keyboard comparison](../tests/reference/upstream-suites/keys-suite.py) passed the original 60 tests on the pinned Pi runtime. It records 55 reviewed cases across public key helpers, native bindings and PTY input. Four cases still differ in native binding behavior, including interpretations that depend on Kitty keyboard protocol negotiation. A fifth case has a private helper return value the PTY does not expose. All five remain open.

All six cases in the [queued compaction comparison](../tests/reference/agent-session-auto-compaction-queue.py) matched on both CLIs at `6571f60`. The original Vitest suite also passed all six. An extension follow-up can continue the agent loop across compaction while the session queue stays empty. The suite checks the provider requests, compaction reasons, retries, queue updates and settlements. The [case ledger](upstream-case-reconciliation.md) now records **2,240 of 5,044 reviewed, with 2,804 open**. It still excludes the 192 native editor candidates.

### Package command paths and combined verification

The [package command comparison](../tests/reference/package-command-paths.py) adds 19 reviewed cases. Of 33 pinned titles, 11 self-update cases differ, two built-in selector tests fail in the upstream Vitest environment, and one uses an in-process extension factory. The [terminal comparison](../tests/reference/package-command-paths-config.py) drove both production executables through the three config scenarios. Both rendered the expected states, saved identical package and extension overrides, and closed on Escape. The [ledger](upstream-case-reconciliation.md) records **2,259 of 5,044 reviewed, with 2,785 open**.

The native macOS arm64 run on the combined runtime at `6571f60` passed 1,265 tests, with 15 ignored. The Linux arm64 run passed 1,265 with one failure and 15 ignored. The shell descendant test captured eight of 24 ticks. The isolated test and the full 163-test RPC group then passed. In five additional side-by-side Linux runs, official Pi and Rust each captured all 24 ticks. The cause of the first failure remains open. The Windows x64 executable passed the 192 native editor cases under Wine. Native Windows terminal verification is outstanding.

A rerun of 79 reviewed suite drivers on `c4da48a` passed 78. The [extension-runner test host](../tests/reference/extensions-runner-host.mjs) omitted the resource loader from the initialization bundle and left children running after a failed assertion. With the fixture corrected, the extension-runner comparison passed all 49 literal and six generated cases on the combined runtime.
### Extension-started RPC summaries and session context

At `7b781fa`, all 82 reviewed suite drivers passed on macOS arm64. The dogfood rerun passed 46 branch-summary comparisons, 13 interactive history checks (including `/reload`), 82 mock checks and 24 live Morph checks. The mock and live suites used separate tmux socket directories because their scripts share session names.

The [RPC regression](../tests/reference/branch-summaries.py) reproduced a separate failure on that revision. Rust accepted abort only after saving an extension-started summary. At `06df554`, official Pi and Rust both responded while the provider request was held, cancelled without writing a summary and successfully retried in the same process. The combined build includes the retry countdown from `9949128`. [Branch-summary verification](branch-summary-verification.md)

The [session context suite](../tests/reference/upstream-suites/S51d9fa8e01.json) replays all 16 original tests through the native Rust context implementation and again through the public extension SDK. They exercised 19 inputs per implementation. File operations and tree traversal through the public `SessionManager` class still need separate verification. The [case ledger](upstream-case-reconciliation.md) now counts **2,275 of 5,044 reviewed, with 2,769 open**. The dogfood and RPC comparisons above are additional checks and do not add to that total.

On the combined runtime at `06df554`, the macOS arm64 Rust suite passed 1,266 tests with 16 ignored. The four branch-summary groups passed 48 comparisons, and the new RPC group passed four. All 13 interactive history checks, 82 mock checks and 24 live Morph checks passed on the same executable. Final native Windows and Linux runs remain open.

### Native clipboard paste

At `e2bc324`, the original clipboard image and native error suites passed all 25 registered cases on macOS arm64, including 19 generated cases. Six literal cases enter the ledger. The normal terminal editor handled text, byte-identical PNG, TIFF conversion and Finder file URLs on a private AppKit pasteboard. It preserved the draft on helper failure and rejected a filename containing a newline. The comparison also checks that a clipboard helper whose descendant retains stdout returns by its deadline. [Native terminal regression](../tests/fixtures/clipboard_image.py) and [pinned case mapping](../tests/reference/upstream-suites/Scfd2f008d7.json).

The Linux command backends include Wayland, X11 and WSL. Pi's native Linux fallback when external readers are unavailable, asynchronous editor input during a delayed paste, and real Windows clipboard transfers remain open. The [case ledger](upstream-case-reconciliation.md) records **2,281 of 5,044 reviewed, with 2,763 open**.

### Assistant message frames in the public extension SDK

At `1197e8a`, the 20 pinned assistant-message-frame tests passed in Vitest. All 20 also passed through a public extension on official Pi and the Rust CLI. A separate stream delivered 20,000 deltas in one process on each CLI, emitting exactly 228,890 characters. The runtime bundle regenerates byte-for-byte across checkout directories, and the distribution includes the parser's license. The extension runner (55 cases) and session-context replay (16 cases) also passed in the same verification run. [Public SDK comparison](../tests/reference/assistant-message-frames-public-suite.py) and [case ledger](upstream-case-reconciliation.md).

The clipboard runtime at `e2bc324` passed the full Linux arm64 suite with 1,297 passed and 16 ignored. On macOS arm64, 1,295 passed, one failed and 16 were ignored. The failing terminal fixture checked the screen between an error message and its repaint. At `42cbad8` the fixture waits for the restored draft, and all 52 terminal tests passed together. All four held-summary RPC comparisons also passed, including reading messages during the provider request. Native Windows remains open.

### Codex Responses provider and cached WebSockets

At `c2868b5`, the [provider comparison](../tests/reference/direct-provider-loopback.py) passed for all ten modeled transports on loopback. Codex now sends the same platform User-Agent as official Pi on captured requests. The cache keeps an open connection across an idle ping/pong exchange, detects a closing peer, and expires idle entries. A native loopback regression reproduced the unnecessary reconnect before the fix and then checked the pong and close transitions. Additional provider tests cover account separation, socket expiry and SSE fallback. These comparisons used synthetic credentials.

Of 25 pinned literal Codex stream cases, 18 have verified Rust evidence. Seven literals and two generated variants also assert public provider debug counters. The published Pi package exports their accessor from `@earendil-works/pi-ai/api/openai-codex-responses`. The Rust tests cover the corresponding network traffic, while SDK counter parity remains open. [Case evidence](../tests/reference/upstream-suites/S807606e075.json).

### Public extension shell tools

On macOS arm64 at `3256b79`, the public shell factories matched official Pi on 16 observations, including shell selection, directory and executable errors, custom operations, and output from surviving child processes. The 19 streaming comparisons cover progress, UTF-8 chunks, cancellation, and output limits. The four reviewed suites for tools, Codex streams, assistant frames, and extension hooks reran successfully, covering 166 previously credited literals. The total remains 2,319 of 5,044. [Shell verification and commands](shell-execution-parity.md)

The full macOS arm64 Rust suite at the preceding provider revision `c2868b5` passed 1,340 tests with 16 ignored. Its Linux arm64 run exposed two timeout fixture failures: the HTTP client could time out before the fixture received a request, and the WebSocket could time out before the first stream event arrived. Windows PowerShell and real WSL execution still need native verification.

The Linux arm64 run on `c2868b5` finished with 1,339 passed, two failed and 16 ignored. At `be4f6bf` the timeout fixtures keep the response open until the client stops waiting. They verify the configured error text, a single HTTP request for the missing headers, and zero fallback requests after WebSocket streaming begins. All 43 native Codex stream tests passed on Linux arm64, and the official Codex stream suite and its Rust comparisons passed on macOS arm64. These reruns cover the same upstream cases already in the ledger.

### Colliding prompts across a tool call

On macOS arm64 at `ce9c9b5`, the 31 controlled JSON and RPC comparisons all matched official Pi 1.0.0. The test releases the competing prompt before the tool-result request, during the request hook, and after settlement. It compares provider requests, lifecycle events, persisted messages, and exit status. All nine native print-run unit tests also passed. When the provider has already received an in-flight request, Pi can either dispose the run or queue the competing prompt. That timing-dependent comparison and the other ungated races remain individually runnable. [Comparison and scenario names](../tests/reference/agent-loop-followups.py)

### Public SessionManager extension API

On macOS arm64 at `7988aeb`, all 64 original file-operations and tree-traversal tests passed in pinned Vitest. The same test bodies ran through the public SessionManager export in official Pi and the Rust extension host. Both passed 46 cases and six supplemental persistence and lifecycle checks. Eighteen cases call private helpers that the package does not export. The 46 include three generated cases. Of the 43 literal cases, 26 were newly reconciled, bringing the ledger to 2,345 of 5,044 with 2,699 open. [Fixture and reproduction commands](../tests/reference/session-manager-sdk/README.md)

The full Linux arm64 suite at `be4f6bf` passed 1,341 tests with 16 ignored after the provider timeout fixture fix. Native Windows remains open. GitHub reports that its Actions budget prevented the last Windows ConPTY job from starting. [Windows run](https://github.com/dennisonbertram/pi-port/actions/runs/46132629759)

### Keyboard negotiation and extension shortcuts

Official Pi and Rust on macOS arm64 emitted the same keyboard query, handled a fragmented Kitty reply and the xterm fallback, and restored the terminal on exit. Both extension SDK aliases read the actual negotiated state. The loopback provider received the same text for Shift+Enter, shifted letters, space and an ignored control sequence. The native binding comparisons have zero differing rows across 58,140 combinations of input, key name, environment and protocol state. This includes keypad plus and the raw control bytes whose behavior changes after negotiation. All 60 original key cases are verified, adding five previously open literals. [Keyboard case report](../tests/reference/upstream-suites/S01758e1bda.json)

On combined revision `4d65113`, the five reviewed keyboard, session context, extension runner, and SessionManager suites passed with 168 verified literals. The full macOS arm64 suite at the intermediate keyboard revision `ea38be0` passed 1,353 tests and ignored 16. The combined ledger is 2,350 of 5,044, with 2,694 remaining.

Managed self-update is still in coordinator review. Candidate `f460cfe` supports a loopback Rust release but defaults to upstream Pi's release service. Check the independent project's manifest and asset URLs, concurrent activation, archive handling, and real Windows activation before accepting the change.

## Editor and navigation verification at `9b7dbe5`

The reviewed ledger contains **2,550 of 5,044** distinct pinned cases (50.6%). This revision adds 192 editor cases and eight session-tree cases. The full macOS arm64 Rust suite passed 1,357 tests and ignored 16. All 164 RPC integration tests passed. Selecting a historical branch now controls what RPC clones and exports. Cloning from an empty branch returns Pi's error. [Case ledger](upstream-case-reconciliation.md)

Both extension hosts passed the original editor assertions and five additional probes. Both keep the wrapping helper private. Direct tests of that helper use the pinned source on Pi and a test-only export of the actual bundled code on Rust. [Editor comparison](../tests/reference/tui-editor-sdk.py)

All 30 public tree-navigation comparisons passed. The unmodified Vitest suite passed eight of ten cases with a local Anthropic transport. Lines 29 and 78 select the first node in a fresh Pi tree, which is a system message. Both expect that node to return the first user's text. The two cases remain open. The public checks exercise explicitly selected user entries. [Navigation evidence](../tests/reference/upstream-suites/Sd7b8bb35fe.json)

All 35 context-overflow scenarios matched on a loopback provider. The original suite skips these 35 registrations without credentials or local models. Those comparisons contribute zero to the reviewed total. [Overflow evidence](context-overflow-parity.md)
