# Hourly check: state

Report folder: this one. Latest findings: `REPORT-round3.md`.

## Last tested

- Main `42cbad8` (08:03 run): RPC fix verified (repository `rpc` group 4/4, both
  `rpc_during_summary.py` scenarios match; `7b781fa` still differs). Summary
  groups 50/50, history 13/13, mock suite 82/82, live suite 24/24.
  `rpc_summary_stress.py` 15/18, see the open lead. Rust tests not run on this
  revision. Logs: `evidence/round11/`.

- Main `7b781fa` (07:39 run): summary groups 46/46, history 13/13, live suite
  24/24, mock suite 81/82 (`tui_sigterm_restores_terminal` passed 4 of 4 reruns).
  Transcript search: main's `fullscreen-search-parity.py` passes;
  `scripts/search_extra.py PI RUST` (remapped key, wrap, no match, close) passes.
  RPC difference below still present. Logs: `evidence/round10/`.

- Main `f7061aa` (06:39 run): summary groups 46/46, history 13/13, mock suite
  82/82, live suite 24/24, all clean. The RPC difference below is still present.
  Logs: `evidence/round9/`.
- `fix/summary-retry-countdown` rebased to `9949128` on `f7061aa`: Rust suite
  1,193 passed, 0 failed, 14 ignored; summary `related` group 18/18.

- Main `9ad119d` (05:39 run, load average ~120): summary groups 46/46, history
  13/13, mock suite 81/82 and live suite 23/24; both failures
  (`tui_thinking_display`, `rpc_commands_abort_steer`) passed 3 of 3 reruns.
  Rust tests not run since `96eb4e7`. Logs: `evidence/round8/`.

- Main `c2d56fb` (04:39 run): summary groups 46/46, history 13/13, mock suite
  82/82, live suite 24/24. Logs: `evidence/round7/`. Main had moved to `25138fc`
  by the end of the run and is untested. Rust tests not run since `96eb4e7`.
- `scripts/summary_cancel.py`: Escape during a streaming summary and during its
  retry delay matches official Pi (session unchanged, next prompt works).

- Main `5eaebcd` (03:56, 2026-11-28): summary groups 46/46, history 12/12 (now
  with reload scenarios, also passing on official Pi), mock suite 82/82, live
  suite 22/24 then 24/24 after updating two cases for intended changes (reload
  notice now matches Pi; a bare binary shows no changelog entries). Rust tests
  not run on this revision. Logs: `evidence/round6/`.
- Main `96eb4e7` (03:00, 2026-11-28): summary groups 46/46, history 8/8, live
  suite 24/24, mock suite 81/82. The one failure was a flaky case in the suite
  (fixed since). First main with the summary fixes. Logs: `evidence/round5/`.
- Full Rust suite on `96eb4e7`: 1,108 passed, 0 failed, 10 ignored.

## Branches

`fix/summary-retry-countdown` (`9949128`) is on main as of `e6ba96e`. `e6ba96e`
itself is untested.

Earlier work is on main: summary fixes as `8ec30f3` and `7650aac`; the history
bug fixed by main's own `5f73b9b`, `ec31bd1`. The four older local branches need
no further action.

## Disk space

The disk was 99% full at 02:40 and a release build failed (`No space left on
device`) but left a 1,856-byte binary. Check `df -h` first and run the binary with
`--version` before testing. Delete the scratch `target*` folders when done.

## Commands

```sh
# build (never in the shared checkout)
git archive <rev> | tar -x -C <scratch>/src-<rev>
cargo build --release --locked --target-dir <scratch>/target   # in src-<rev>
# mock suite, no key
cd docs/dogfood-fe958d3/scripts
PI_FIXTURES=/tmp/pi-v100-tag-current/packages/coding-agent/test/fixtures \
  PYTHONDONTWRITEBYTECODE=1 python3 suite2.py <binary>
# live suite
MORPH_API_KEY="$(cat ~/.config/pi-port-dogfood/morph.key)" python3 suite.py <binary>
# in the exported source of the revision under test (both scripts are on main)
python3 tests/reference/interactive-turn-history.py <binary>
# groups summarization extensions related compaction
python3 tests/reference/branch-summaries.py /tmp/pi-v100-darwin-reference/pi/pi <binary> <group>
```

Expected on official Pi: mock suite 79/82 (`prov_idle_timeout`,
`cli_json_stdout_is_clean`, `tui_terminal_injection_is_neutralised` differ).

## Open leads

- **Three RPC differences during an extension's summary** (`42cbad8`, repeated
  twice). `scripts/rpc_summary_stress.py PI RUST plain_prompt new_session
  retry_abort_retry`:
  - `new_session`: Pi replies at once and cancels the navigation, saving nothing.
    Rust replies only after the summary ends, and saves it in the old session.
  - plain `prompt`: Pi accepts it and calls the model; Rust rejects it with the
    manual-compaction message.
  - `abort_retry` while a summary waits to retry: Pi keeps waiting; Rust fails
    the summary with the 503.
- One build (`e9fbb67`) once showed a blank screen on a second turn.
- Rust leaves fewer blank lines between transcript messages than Pi, so the same
  screen shows more history (noted in main's search comparison too).
- /tree summaries replace the whole screen; Pi keeps the conversation visible with
  the status in the editor border.
- Uncovered: inline images, git and npm package sources, MCP
  OAuth, SDK.
