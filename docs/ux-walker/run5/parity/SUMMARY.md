# Typo vs Claude Code: coding parity summary (2026-12-05/06)

Setup: the same model (anthropic/claude-sonnet-5 through OpenRouter) and the same prompt for both. Each run starts from a fresh clone of the task's base commit. Every task has a hidden check written before any run.

| Task | Typo | Claude Code | Typo time / cost | Claude Code time / cost |
|---|---|---|---|---|
| t1: add `TimedSerializer.refresh` (itsdangerous) | hidden tests pass | hidden tests pass | 78 s / $0.19 | 108 s / $0.49 |
| t2: fix a thread hang in `cached` (cachetools) | 500 passed | 500 passed | 28 s / $0.06 | 45 s / $0.20 |
| t3: migrate cookiecutter from `os.path` to `pathlib` | end-to-end run passes | end-to-end run passes | 201 s / $0.82 | 528 s / $3.38 |
| t5: add `humanize(ms)` (Node) | hidden tests pass, original tests intact | the same | 45 s / $0.08 | 93 s / $0.32 |
| t4: make CLI error messages more helpful (rubric /40, n=4 each) | mean 29.75 (28, 31, 30, 30) | mean 31.75 (31, 32, 30, 34) | | |

Reading the results:
- **t1, t2, t3 and t5:** both tools met the hidden check. Typo took less time and less money in every run (one run per task per tool).
- **t4:** Claude Code scored 2 points higher on average out of 40. Every lost point on both sides is the "actionable hint" criterion. A one-sided permutation test over the 8 scores gives p = 0.10 (70 splits), so four runs each do not show a real difference. The standard deviations are 1.3 for typo and 1.7 for Claude Code.
- **What could still differ:** typo deliberately keeps Pi 1.0.0's system prompt. If a difference does exist, the prompt wording is the likely place for it. Changing the prompt would break Pi parity, so it was not tested.

## Follow-up on 2026-12-06: today's build and one extra prompt line (t4, n=4 each)

Two new arms ran on the current branch build (7e03128 and later), in parallel, from fresh clones:
- **Control:** Pi's system prompt unchanged.
- **Tweak:** the same build, with this line in the agent folder's `APPEND_SYSTEM.md`: "When you write or change text a user will read (error messages, help, prompts), make it actionable: say what went wrong and what the user can do next, with a concrete example when one helps."

| Arm | Scores | Mean |
|---|---|---|
| typo, earlier build (2026-12-05) | 28, 31, 30, 30 | 29.75 |
| typo, current build, control | 34, 30, 30, 32 | 31.5 |
| typo, current build, tweak | 34, 33, 35, 37 | 34.75 |
| Claude Code | 31, 32, 30, 34 | 31.75 |

One-sided permutation tests:
- control against Claude Code: difference 0.25, p = 0.5, so no difference;
- tweak against control: difference 3.25, p = 0.043;
- tweak against Claude Code: difference 3.0, p = 0.043.

All tweak runs kept the original tests passing. The rubric's D criterion still marks messages like "(example: --priority med)" as having no actionable hint, so the rubric undercounts both arms.

Conclusions:
- Without any change, typo is level with Claude Code on this task. The earlier gap was within run-to-run variation.
- The extra line makes typo better than Claude Code here. Shipping it by default changes typo's system prompt away from Pi 1.0.0's, so that is left to the owner. Users can already add it themselves in `~/.typo/agent/APPEND_SYSTEM.md`.
