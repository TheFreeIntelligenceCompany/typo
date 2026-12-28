# Goal mode adversarial walk (run8)

Binary: typo-r5 debug build, model openrouter/openai/gpt-4.1-mini, Mac Studio, tmux 100x30 (40x15 for case 10). Spend about $0.10. No key text found in captures (key-pattern grep clean). Captures: /private/tmp/claude-501/s/838772252675/scratchpad/goal/

Note: one of my own keystrokes (Ctrl+L) switched the model to gemini-flash for case 8 and a few earlier cases; not a typo bug.

| # | Case | Result | Notes |
|---|------|--------|-------|
| 1 | /goal clear, no goal | PASS (G5) | Prints "Goal cleared." instead of "No active goal" |
| 2 | CLEAR, "  clear ", Off | PASS | All end the goal with "Goal cleared." |
| 3 | /goal clear while streaming | FAIL (G1) | Queued with no indicator; goal completes first, then "Goal cleared." |
| 4 | Esc twice quickly, Esc in tool run | PASS | One "Operation aborted" + "Goal still active"; sleep 90 child killed. Retry-wait Esc not exercised (could not trigger a retry) |
| 5 | Unrelated prompt after Esc | PASS | Answered "Paris", then the goal auto-resumed. The resume is silent, but the earlier notice says the goal stays |
| 6 | Second /goal | PASS (G6) | Replaces silently |
| 7 | --max 1 | FAIL (G2, G4) | Done goal reported as capped |
| 8 | hello.txt goal | PASS | "Goal complete: ..." |
| 9 | No API key | PASS | Start notice, then "No API key found", "Goal still active"; /goal status and /goal clear work |
| 10 | 40x15 with goal line | PASS (G8) | No overlap; objective cut to "run th..." |
| 11 | /new, /resume | PASS (G7) | Goal not carried over (no wrong carry-over); silent |

Pass 9, fail 2. Extra: "--max abc do x" gives the usage error (PASS). See findings.json.
