# November 27 parity handoff

Resume from `4e7e15e` or a later verified descendant on `main`. The first two Muse batches have been reconciled there. The third batch started at `74acea4`, two type-check fixes behind main in a single commit. Review the fixes in `4e7e15e` when applying worker commits. Do not assume a worker's successful exit proves its claims. Each assignment and its acceptance criteria are in [the remaining work list](remaining-parity-work.md).

## Verification at the handoff

- macOS passed 734 default Cargo tests at `4e7e15e`. Two OpenRouter tests were skipped by default. Both passed separately at `d7255f7`. The provider comparison on the RPC error-reporting fix passed streaming, tools, resume, retry and cancellation for three loopback APIs. Direct live OpenAI, Anthropic and Gemini remain outstanding.
- The real-terminal editor comparison passed in fullscreen and regular mode. Up recalls the last submission with the cursor at its start. Packaged docs discovery and the mixed tool abort differential passed on the combined build.
- [Native matrix for 4e7e15e](https://github.com/dennisonbertram/pi-port/actions/runs/46045335356) supersedes the cancelled run at `b9edcc3`. Interactive Windows terminal verification is separate.
- The provisional release binary passed the macOS artifact check at `b1a7f21`, with version and Cargo repository metadata warnings. Final release measurements still need the final revision.

## Two reproducible follow-ups

1. **Concurrent MCP session expiry.** Integrated in `bddbfe6`. All five scenarios in `tests/reference/mcp-http-session-recovery.py` matched official Pi on macOS. The simultaneous-expiry case uses a two-request barrier and passed again in isolation. Both calls retried on the same fresh session, the fast result finished first, and progress remained attached to the slow call.
2. **JSON compaction with a delayed follow-up.** In three paired repetitions, Pi's last provider request contained the original user message and original assistant answer. Rust additionally sent the queued user follow-up. The observed hook and settlement sequences matched. The current Rust regression expects the additional message. Inspect the saved transcript and the upstream print-mode disposal path before updating the implementation and fixture. Run `tests/reference/preprompt-compaction-followup.py` with the official Pi and Rust binaries. Synchronous JSON and all four RPC timing cases passed on the integrated build.

## Local evidence

The checkout is `/Users/dennison/develop/pi-port`. The pinned upstream source is `/tmp/pi-v100-tag-current` and the official macOS binary is `/tmp/pi-v100-darwin-reference/pi/pi`. The third-batch session manifest, prompt files, logs, and exit files are under `/Users/dennison/develop/pi-muse-20261127-125258-2csercga/`. Logs for the two discrepancies are `/tmp/pi-recovery-generation-diff.log` and `/tmp/pi-combined-json-repeat.log`. The Cargo suite log is `/tmp/pi-round-two-combined-rerun.log`. These machine-local paths may be unavailable on another host.

## Muse assignments started after this handoff

The work queue in `docs/muse-work-queue.md` now contains 20 self-contained assignments. The first wave launched ten workers from `74acea4` and the next launched eleven from `d026417`. Each assignment has its own branch and tmux session. Check each manifest and the live sessions for current status. Muse can finish work after repeated model stream retries even when `muse usage` reports `no_allowance`. The provider and Windows workers both produced commits and exited successfully after that message. Manifests, logs, branches, and worktrees are under `/Users/dennison/develop/pi-muse-20261127-125258-2csercga/` and `/Users/dennison/develop/pi-muse-20261127-130311-hyr24xhn/`.

There was 2.5 GiB free on the workspace volume at this check. A verification build at `3234b3f` had already failed with an LLVM output-stream `No space left on device` error, so rerun build gates only after confirming adequate space. The MCP recovery change has since passed the controlled comparison described above.

## Completed worker integrations

The two successful assignments were reviewed and cherry-picked onto `main`: TUI PTY parity (`353f8d9`) and the release benchmark harness (`020ece5`). The TUI worker explicitly could not allocate a PTY in its sandbox, so its new differential and Rust coverage still needs a host run. The release worker added `benchmarks/release.py`, helper unit tests, and an artifact procedure; final measurements still require integrated binaries on a suitable host. The TUI implementation accompanying the PTY comparison was integrated in `40c0066`. The standalone width regression passed on macOS after adapting the ICU map lookup to the pinned library.

## Integrated host comparisons

- The native matrix at `de10c95` passed on all four native platforms and Windows GNU cross-check. The [matrix for b44b522](https://github.com/dennisonbertram/pi-port/actions/runs/46050822119) covers the later session, terminal, extension and compaction changes.
- The local default Cargo suite after integrating the RPC protocol and upstream inventory reported 777 passed, zero failures and two ignored live OpenRouter cases. The two width tests and the inventory checks passed separately after classifying upstream title matches as review leads.
- All ten simulated provider protocols matched for streaming, tool use and resume in the host comparison after the Pi Messages cancellation fix. The nine SSE protocols also matched on the five RPC retry/error/cancellation cases. Direct live vendor endpoints still need verification. The later Anthropic and Gemini changes have focused Rust tests and need the combined loopback rerun.
- The package fixture now checks an actual persisted custom message after RPC input closes. Both executables passed. The RPC protocol driver also passed against both executables, including a queued follow-up inside the same agent run, cancellation acknowledgment, and EOF while streaming.
- The editor width difference at 80 columns is still open. The macOS terminal flags and queued-input restoration checks passed after replacing the flushing restore.


## Verification at `2f360a4`

The macOS arm64 Cargo suite passed 806 tests. Both ignored tests passed in a separate live OpenRouter run. OpenAI, Anthropic and Gemini direct credentials were absent from the coordinator environment. The combined loopback provider comparison passed on all ten protocols, including the focused Anthropic and Gemini changes. Retry and cancellation were compared on all nine SSE protocols.

Official Pi 1.0.0 and the Rust build matched on 75 filesystem scenarios, 26 configuration precedence assertions, session storage and migration fixtures, and the CLI argument comparison. Five terminal scenarios matched on macOS, including signal shutdown, child reaping and terminal restoration. The debug clean-install check found the same documentation paths after normalization and the same 656-token prompt estimate. The local package writer's two reproducibility tests passed.

All seven MCP lifecycle scenarios and five HTTP session-recovery scenarios matched in a completed host run. Rust now checks for an exited stdio peer before dispatching a new batch. Under load the upstream reference occasionally started its first prompt before an HTTP peer finished discovery. C4 covers the timing boundary explicitly.

The agent-loop comparison still found differences in nine of thirteen scenarios at this revision. These include two compaction follow-ups competing with the original prompt, JSON input transformation, and hook errors. Inspect the recorded request, event and hook sequences before counting a difference as a product defect. The single-follow-up driver also rejected an ordering emitted by the official executable in one delayed JSON case. C3 owns deterministic comparisons and implementation fixes.

The [native matrix at b44b522](https://github.com/dennisonbertram/pi-port/actions/runs/46050822119) passed on all four native platforms and the Windows GNU compile check. The [release matrix at 2f360a4](https://github.com/dennisonbertram/pi-port/actions/runs/46052788927) builds native artifacts, runs the full suite and verifies clean installation. Check the run for each platform's final result.

Worker assignments C1–C4 and their acceptance criteria are in the [work queue](muse-work-queue.md). Muse remains active for B11. Fallback workers run official Pi in individual tmux sessions against Morph DeepSeek V4.1 Flash. The local dispatcher and per-assignment branches are under `/Users/dennison/develop/pi-morph-queue-AUo9Ig`. C1 and C2 were started directly and C3 and C4 are queued. Worker success requires exit status, a committed patch and coordinator verification. The upstream index has 5,044 extracted cases and four assertion-level mappings in the first reviewed table.

## Scheduler, extension and upstream runner follow-up

The B6 scheduler differential passed all six barrier-controlled scenarios on the combined executable. The integrated event and RPC suites passed 129 and 150 tests respectively. B7's extension surface probe compares both executables and reports nine known differences after the registration and payload fixes. The verified hook behavior includes removing one of two registrations of the same callback twice and retaining the other registration. C5–C7 track missing extension operations. Parallel sibling progress ordering with uncontrolled timing still needs investigation.

The first release artifact matrix at `2f360a4` passed clean installation on macOS arm64, Linux arm64 and Linux x86-64. Windows passed its full Rust suite, release build, packaging, hashes, notices and version/help checks. The clean-install driver failed while polling for a persisted prompt with undrained stdout. The corrected driver consumes each process's JSON output and gives each executable its own session in the same working directory. On macOS the corrected driver matched the actual Pi documentation section and normalized 656-token estimate. See [release performance](release-performance.md) for the new release measurements.

At `0da3515`, 29 of the 5,044 literal upstream cases have reviewed assertion-level mappings, including 25 CLI argument cases. A separate clean checkout of the pinned Pi tag ran `npm ci --ignore-scripts` and `npm run build:offline` with the 43 generated provider data files from the published `@earendil-works/pi-ai@1.0.0` package. With Node 24 on macOS, Vitest collected 2,654 coding-agent tests, 90 agent tests and 1,232 AI tests under default offline conditions. The upstream TUI's Node runner reported 997 tests, 996 passed and one skipped. The upstream argument suite passed 87 tests and the agent suite passed all 90. Generated test titles and environment-dependent provider coverage mean runtime collection and literal source indexing give different totals. Neither count measures Rust compatibility on its own.

## Integration through `406ff5c`

The macOS full suite passed 820 tests with two live-only tests ignored on the source integrated at `ab9a949`. At `328adc3` the executable prompt comparison passed and both index consistency tests passed. The review table now links 40 of 5,044 literal upstream cases to specific assertions. The expanded package SDK comparison exercised extension imports, TypeBox, provider compatibility streaming and the GitLab Duo example.

The Responses replay comparison now matches all 11 assistant items across the legacy-signature and model-change cases. The stdio MCP reconnect tests verify publication of the new tool catalog at the next request. The expanded direct-provider comparison at `5d54a42` matched all ten loopback transports. It covers provider retries with outer agent retries disabled, Codex WebSocket continuation, Azure deployment mapping, Bedrock signing scope and pi-messages terminal errors. Direct live credentials and native board testing are separate.

Two prompt discrepancies were reproduced and fixed. The extension hook sees the project instructions loaded at startup even if the file changes during the session. Mutations made by the hook to the prefix, addendum, context files, skills and working directory flow into the provider request. Run [the prompt comparison](../tests/reference/prompt-hook-resources.py) against official Pi and the built executable. The broader extension probe reported eight observed differences, including the API-key interface on a named provider. C8 owns named-provider auth and C9 owns the extension SDK's built-in catalog accessors. Additional open work is recorded in the [worker queue](muse-work-queue.md).

All four native distribution jobs passed at `545be90`, including Windows clean installation. The distribution rerun uses `328adc3`. The Windows ConPTY workflow at `406ff5c` downloads the official Windows x64 release, checks its SHA-256 and compares both executables on the same runner. Check both results on GitHub. [Completed distribution run](https://github.com/dennisonbertram/pi-port/actions/runs/46055701810) · [Distribution rerun](https://github.com/dennisonbertram/pi-port/actions/runs/46058078211) · [Windows ConPTY comparison](https://github.com/dennisonbertram/pi-port/actions/runs/46058140763)
