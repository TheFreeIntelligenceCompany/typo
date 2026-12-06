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
