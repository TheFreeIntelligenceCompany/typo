# t4 repeats: "make this CLI's error messages more helpful"

Same prompt, same model (anthropic/claude-sonnet-5 via OpenRouter), fresh clone of the base commit for every run, scored by `t4_rubric.sh` (written before any run): 10 error scenarios x 4 points (no traceback, names the bad value, states valid values, actionable hint).

| Run | typo | Claude Code |
|-----|------|-------------|
| original (2026-12-05) | 28 | 31 |
| repeat 1 | 31 | 32 |
| repeat 2 | 30 | 30 |
| repeat 3 | 30 | 34 |
| mean (n=4) | 29.75 | 31.75 |

All runs kept the existing tests passing and successful output unchanged. Every lost point on both sides is criterion D (an actionable hint such as "try" or "e.g."); typo's messages name the value and the valid values as often as Claude Code's. The ranges overlap (typo 28-31, Claude Code 30-34), but Claude Code was ahead or level in all four pairs, so a small gap of about 2/40 on this open-ended task remains. Not shown: whether it comes from the system prompt; the run-to-run spread is about as large as the gap.
