# Dogfood round three: branch summaries, a transcript regression, official Pi

Date: 2026-11-27/28. macOS arm64.

Official Pi 1.0.0 (`/tmp/pi-v100-darwin-reference/pi/pi`, sha256 `64abe2cd…`) was
available this round, so expectations were checked by running it.

## Needs attention first: conversation vanishes in fullscreen mode

In the default fullscreen mode, every prompt, earlier reply and the startup
header disappear from the screen once a turn runs. Only the newest reply stays,
and PageUp shows nothing earlier. Regular mode is unaffected.

- Introduced by `53b838d` (live editor during turns). `90449d4` is good; `53b838d`,
  `fc996da`, `37f60d1`, `3388dec` and `3519f7b` are bad. The saved builds under
  `target/dogfood/` reproduce it.
- Cause: the editor repaints the idle transcript view during the turn. That view
  holds only the history from before the turn, and each repaint sends a screen
  clear.
- Mitigation for bases before `5466392` (see the last section): branch
  `fix/fullscreen-turn-history`, commit `d3dcf54` (base `e6b340f`),
  worktree `/Users/dennison/develop/pi-turn-history`.
- Check: `python3 tests/reference/interactive-turn-history.py <binary>...`.
  Official Pi passes all five scenarios, `37f60d1` fails three, the fix passes all.
- Full Rust suite on the fix: 1,052 passed, 6 failed, 7 ignored, with the machine's
  load average near 120. All six passed when rerun one at a time.

## Branch summary assignment (all five cases)

| Branch | Commit | Contents |
| --- | --- | --- |
| `verify/branch-summaries` | `79efb8a` | differential, two candidate suite reports, fixes |
| `verify/compaction-summary-failures` | `bbf736f` | the same fixes for compaction (stacked on the above) |

Worktree `/Users/dennison/develop/pi-branch-summaries`; details in its
`docs/branch-summary-verification.md`. Base `5c43d6f`.

| Upstream case | Pi | Original Rust | Fixed Rust |
| --- | --- | --- | --- |
| `branch-summarization.test.ts:47` | pass | pass | pass |
| `branch-summarization.test.ts:68` | pass | pass | pass |
| `branch-summarization.test.ts:88` | pass | pass | pass |
| `branch-summarization.test.ts:112` | pass | pass | pass |
| `branch-summary-extensions.test.ts:15`, `/tree` | pass | pass | pass |
| `branch-summary-extensions.test.ts:15`, `ctx.navigateTree` | pass | divergence | pass |

Compaction branch: 46 of 46 comparisons pass; Rust suite 1,056 passed, 7 ignored.

## Dogfood suites on `3519f7b`

| Run | Result | Earlier (`5bcb865`) |
| --- | --- | --- |
| Live-model suite, 24 cases | 23 pass; `kimi_reply` failed once and passed on a direct retry | 17 pass |
| Mock suite, 82 cases (corrected) | 81 pass; the one failure is the regression above | 78 pass before corrections |
| Mock suite on the history fix | 82 pass | |
| Mock suite on official Pi | 79 pass | |

The four round-two failures and the seven older gaps no longer reproduce.

## Corrections to rounds one and two

Official Pi showed these expectations were wrong or too weak. The cases are fixed.

| Case | Mistake |
| --- | --- |
| `prov_anthropic_api` | the mock ignored `?beta=true` in Pi's request path |
| `ext_execute_tool_nested` | `ctx.executeTool` returns `{result, isError}`, not the result itself. The round-two finding that it was missing was correct for `5bcb865` |
| `tool_unicode_nested_path` | write and read in one batch run in parallel |
| `session_interrupted_tool_call_resumes` | Pi dies by signal in print mode; exit 143 is not required |
| `tui_user_message_distinguished` | styling check was meaningless. It now checks that earlier messages stay visible, which catches the regression above |
| `tui_quiet_startup_and_verbose`, `tui_save_defaults_ctrl_s` | depended on Rust-only screen text |

The suites now use an empty `HOME`, so the host's skills no longer leak into cases.

## Where the Rust build differs from official Pi

The mock suite expects the documented behaviour, and the official macOS binary
fails these three while Rust passes. Decide whether to keep the difference.

| Case | Official binary |
| --- | --- |
| `prov_idle_timeout` | `httpIdleTimeoutMs: 1500` did not cut off a stalled stream; it ended after about 12 s |
| `cli_json_stdout_is_clean` | extension `console.log` output reaches JSON-mode stdout |
| `tui_terminal_injection_is_neutralised` | escape sequences in model text set the terminal title |

## Not covered

TypeScript (npm) Pi, OAuth against real providers, Windows and Linux, inline
images, mouse input.

## Check at 00:18-00:40, 2026-11-28

`dc14edb` (binary `target/dogfood/dc14edb/pi-port`, sha256 `2c817025…`):

| Run | Result |
| --- | --- |
| Live-model suite | 24 pass |
| Mock suite | 81 pass; the history regression |
| History check | 3 of 5 fail (fullscreen) |
| Branch summary groups | summarization 16/16; extensions 3/4; related 8/16; compaction 7/10, as expected without the unmerged branches |

Trial merge of `bbf736f` and `d3dcf54` onto `dc14edb` (nothing moved or pushed):
all 46 summary comparisons, 5 history checks and 82 mock cases pass. Rust tests:
1,057 passed, 1 failed, 7 ignored; the failure
(`idle_timeout_returns_none_and_eof_flushes_the_buffer`) passed when rerun alone.

### `d3dcf54` is not enough on `5466392`

Main moved to `5466392` during the check. It still has the history bug (3 of 5
fail). `d3dcf54` merges without text conflicts and fixes fresh sessions and
PageUp, but a resumed session still loses `resumed-question` after the first turn.
The new fullscreen code keeps the transcript view for mouse wheel and selection,
and dropping it at turn start probably disables both while a turn runs (code
reading, not tested). The proper fix is to keep the view and feed it the live
turn's messages. Take the test script from `d3dcf54`; treat its one-line fix as a
mitigation for older bases.

## Resolution, 02:15, 2026-11-28

| Revision | Summary groups | History | Mock suite | Live suite |
| --- | --- | --- | --- | --- |
| main `85984be` | extensions 3/4, related 8/16, compaction 7/10, summarization 16/16 | 8/8 | 82/82 | 24/24 |
| `review/mcp-and-summary-integration` `730a469` | 46/46 | 8/8 | 82/82 | 24/24 |

Main now fixes the disappearing conversation with its own change (`5f73b9b`,
`ec31bd1`), so `fix/fullscreen-turn-history` and `fix/fullscreen-live-transcript`
should not be merged. The summary fixes are on the integration branch as
`8ec30f3` and `7650aac`. The Rust test suite was not run on these two revisions.
