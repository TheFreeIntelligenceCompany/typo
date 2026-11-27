# November 27 parity handoff

Resume from `4e7e15e` or a later verified descendant on `main`. The first two Muse batches have been reconciled there. The third batch started at `74acea4`, two type-check fixes behind main in a single commit. Review the fixes in `4e7e15e` when applying worker commits. Do not assume a worker's successful exit proves its claims. Each assignment and its acceptance criteria are in [the remaining work list](remaining-parity-work.md).

## Verification at the handoff

- macOS passed 734 default Cargo tests at `4e7e15e`. Two OpenRouter tests were skipped by default. Both passed separately at `d7255f7`. The provider comparison on the RPC error-reporting fix passed streaming, tools, resume, retry and cancellation for three loopback APIs. Direct live OpenAI, Anthropic and Gemini remain outstanding.
- The real-terminal editor comparison passed in fullscreen and regular mode. Up recalls the last submission with the cursor at its start. Packaged docs discovery and the mixed tool abort differential passed on the combined build.
- [Native matrix for 4e7e15e](https://github.com/dennisonbertram/pi-port/actions/runs/46045335356) supersedes the cancelled run at `b9edcc3`. Interactive Windows terminal verification is separate.
- The provisional release binary passed the macOS artifact check at `b1a7f21`, with version and Cargo repository metadata warnings. Final release measurements still need the final revision.

## Two reproducible follow-ups

1. **Concurrent MCP session expiry.** On `4e7e15e`, an expired request's sibling sometimes returned a generic HTTP 404 instead of recovering. A local change in `src/mcp/http.rs`, in `begin_session_recovery`, replaces `*self.endpoint.session.lock().unwrap() = None;` with `self.endpoint.session = Arc::new(Mutex::new(None));`. It preserves the old session identity for requests already in flight. All four scenarios in `tests/reference/mcp-http-session-recovery.py` matched official Pi with the change. One earlier reference-only run also missed fresh-session discovery. Repeat under controlled concurrency. This change is uncommitted in the main worktree and can be recreated from this paragraph.
2. **JSON compaction with a delayed follow-up.** In three paired repetitions, Pi's last provider request contained the original user message and original assistant answer. Rust additionally sent the queued user follow-up. The observed hook and settlement sequences matched. The current Rust regression expects the additional message. Inspect the saved transcript and the upstream print-mode disposal path before updating the implementation and fixture. Run `tests/reference/preprompt-compaction-followup.py` with the official Pi and Rust binaries. Synchronous JSON and all four RPC timing cases passed on the integrated build.

## Local evidence

The checkout is `/Users/dennison/develop/pi-port`. The pinned upstream source is `/tmp/pi-v100-tag-current` and the official macOS binary is `/tmp/pi-v100-darwin-reference/pi/pi`. The third-batch session manifest, prompt files, logs, and exit files are under `/Users/dennison/develop/pi-muse-20261127-125258-2csercga/`. Logs for the two discrepancies are `/tmp/pi-recovery-generation-diff.log` and `/tmp/pi-combined-json-repeat.log`. The Cargo suite log is `/tmp/pi-round-two-combined-rerun.log`. These machine-local paths may be unavailable on another host.

## Muse assignments started after this handoff

The work queue in `docs/muse-work-queue.md` now contains 20 self-contained assignments. Two separate 10-worker waves were launched, each with isolated branches/worktrees and tmux sessions. The first wave was based on `74acea4`; the second wave was based on `d026417`.

At the latest status check, the TUI assignment (A5, `372ddf8`) and release benchmark assignment (A10, `89b7c64`) had exited successfully. The other 18 sessions remained open, but their logs showed repeated `retrying meta model stream` messages rather than task progress. `muse usage` reported `no subscription allowance`; Muse's configured auth currently accepts only its Meta provider, so the OpenRouter key used for Pi provider tests cannot unblock Muse. Do not count those 18 as completed. Manifests, logs, branches, and worktrees are under `/Users/dennison/develop/pi-muse-20261127-125258-2csercga/` and `/Users/dennison/develop/pi-muse-20261127-130311-hyr24xhn/`.

There was 2.5 GiB free on the workspace volume at this check. A verification build at `3234b3f` had already failed with an LLVM output-stream `No space left on device` error, so rerun build gates only after confirming adequate space. The main worktree has one uncommitted MCP session-generation change in `src/mcp/http.rs`; its four scripted recovery scenarios matched Pi in the recorded run, but repeat them under controlled concurrency before integrating it.

## Completed worker integrations

The two successful assignments were reviewed and cherry-picked onto `main`: TUI PTY parity (`353f8d9`) and the release benchmark harness (`020ece5`). The TUI worker explicitly could not allocate a PTY in its sandbox, so its new differential and Rust coverage still needs a host run. The release worker added `benchmarks/release.py`, helper unit tests, and an artifact procedure; final measurements still require integrated binaries on a suitable host. The remaining 18 Muse sessions continue retrying because the configured Muse account has no allowance. The independent MCP change remains uncommitted.
