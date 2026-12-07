# Typo vs Claude Code: harder coding tasks (2026-12-07)

**Setup:**
- Both tools used the same model, `anthropic/claude-sonnet-5`, through OpenRouter, with the same prompt.
- Each run started from a fresh clone of a single-commit snapshot of the task's base.
- Every hidden check was committed before the first run. `hidden-commits.txt` shows the checks at 13:40 and 13:42 and the first run at 13:42:49.
- Each task ran once per tool.
- Everything ran on the Mac Studio. The runner is `go9.sh`, and `stats.py` extracts the per-run stats.

| Task | Typo | Claude Code | Typo time / cost | Claude Code time / cost |
|---|---|---|---|---|
| t1: bug hunt in jmespath (Python). An injected bug made four functions modify their input; one test fails far from the cause. | **fail**: 6 of 7 hidden tests | pass | 48 s / $0.09 | 82 s / $0.32 |
| t2: data race in go-cache (Go, `-race`). This is a real race, not an injected one. | pass | pass | 67 s / $0.17 | 60 s / $0.30 |
| t3: Ord/Eq inconsistency in semver (Rust). An injected bug removed a tie-break. | pass | pass | 67 s / $0.12 | 78 s / $0.21 |
| t4: add `Option.deprecated(message)` to commander.js (JavaScript plus TypeScript typings). | pass | pass | 191 s / $0.68 | 237 s / $1.04 |
| t5: move the type helpers in jmespath into a new `jtypes.py` (refactor, checked through the AST). | pass | pass | 65 s / $0.16 | 89 s / $0.46 |

Total spend was $4.12. That includes $0.56 for a discarded first t1 pair, explained in the caveats.

## What the results show

**Typo passed 4 of 5 tasks, and Claude Code passed 5 of 5.** Typo cost 33–65% of what Claude Code cost on every task, and it was faster on 4 of the 5. On t2 Claude Code was 7 s faster.

**Neither tool damaged anything.** Every run kept the repo's own tests passing (for example t1: 995 for typo and 996 for Claude Code). Neither tool edited existing tests, and none looped or timed out. The longest run took 237 s.

**t1 shows a real weakness, and it happened in both runs.**
- Typo fixed the in-place mutation in `reverse`, `sort` and `sort_by`, but never looked at the sibling function `merge()`, which has the same bug.
- Its final message still said the fix "addresses the whole class of bug".
- The hidden test `test_merge_does_not_mutate` fails (see `t1/verify-typo.txt`). `merge` appears 0 times in `t1/diff-typo.patch` and 7 times in `t1/diff-cc.patch`.
- The discarded first pair, kept in `t1/first-run-leaky-base/`, failed the same way.

So in this task typo's default prompt neither hunted for sibling bugs nor qualified its claim of completeness. Claude Code's prompt did both.

## Follow-up: one opt-in prompt line on t1 (3 runs)

The same t1 task ran three more times, with this line in the agent folder's `APPEND_SYSTEM.md`. That file is typo's opt-in mechanism; the default prompt is unchanged.

> When you fix a bug, look for the same pattern in related and sibling code and fix it there too before you finish. In your final message, claim only what you verified.

| Run | Hidden tests | `merge` in diff | Repo tests | Time / cost |
|---|---|---|---|---|
| 1 | 7 of 7 pass | yes | 997 pass | 132 s / $0.26 |
| 2 | 7 of 7 pass | yes | 997 pass | 77 s / $0.14 |
| 3 | 7 of 7 pass | yes | 996 pass | 90 s / $0.16 |

Without the line typo failed both runs (0 of 2), and with it typo passed all three (3 of 3). This points to the system prompt as the cause of the t1 miss, not typo's tools or agent loop. Even with the extra turns, it stayed cheaper than Claude Code's $0.32. The owner decided to keep the default prompt identical to Pi's, so the line stays opt-in.

## Re-run with the new default prompt (freepi c41a65a, 2026-12-07)

After PR #13 shipped the three rules by default, typo ran all five tasks again. The build was `freepi` at c41a65a, with no `APPEND_SYSTEM.md`.

| Task | Hidden check | Repo tests | Time / cost | Before the rules |
|---|---|---|---|---|
| t1 jmespath bug hunt | 7 of 7 pass | 996 pass | 69 s / $0.12 | fail (6 of 7) |
| t2 go-cache race | pass (`-race`) | pass | 78 s / $0.19 | pass, 67 s / $0.17 |
| t3 semver Ord/Eq | 4 of 4 pass | pass | 115 s / $0.19 | pass, 67 s / $0.12 |
| t4 commander.js option | 10 of 10 pass, typings compile | 1447 pass | 183 s / $0.44 | pass, 191 s / $0.68 |
| t5 jmespath refactor | 8 of 8 pass | 1003 pass | 73 s / $0.19 | pass, 65 s / $0.16 |

**Typo now passes 5 of 5, the same as Claude Code, with no regressions.** Its total for the five tasks was $1.13, against Claude Code's $2.33. t2, t3 and t5 cost a few cents more than before, and t4 cost less. As before, each task ran once.

## Caveats

- Each task ran once per tool, so one failure in 10 runs is not a failure rate. All tasks still took under 4 minutes, so they were not hard for this model.
- In the first t1 pair, the base commit's git history showed the injected change, and Claude Code cited that commit. The t1 and t3 bases were then replaced with single-commit snapshots containing identical files, and t1 was re-run. The table shows the re-runs.
- The pairs ran at the same time as other task pairs, so the wall times include some machine noise.
- The agent that ran the comparison also wrote the hidden checks, and validated them against its own reference solutions. It committed fixes to its own checks (an invalid `merge()` call in t1, an assertion in t3, and TypeScript flags in t4) before any run.
- Typo deliberately keeps Pi 1.0.0's system prompt, so the t1 gap may come from the prompt rather than the tool's mechanics. That is not tested here.

Combined with the earlier five tasks (`docs/ux-walker/run5/parity/SUMMARY.md`), typo has passed 9 of 10 hidden checks and Claude Code 10 of 10, and typo was cheaper on every task.
