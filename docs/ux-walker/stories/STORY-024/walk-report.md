# Walk Report — STORY-024 (TMP-04-4)

- **Story:** Spawning Parallel Experiments with `/fork`, `/clone` & CLI `--fork`
- **Walk Mode:** Interactive TUI (Fullscreen, Kitty keyboard protocol, 120x36) + CLI
- **Overall Status:** `fail` (2 high bugs: zombie pre-fork turns reappearing in TUI transcript after next send, and broken fullscreen redraw after `/fork`; 1 low copy consistency note)

## Step-by-Step Results

| Step | Action | Expected | Actual | Screen |
|------|--------|----------|--------|--------|
| 1 | Empty session: `/fork`, then `/clone` | `/fork` -> `No messages to fork from`; `/clone` -> `Nothing to clone yet` | `/fork` printed `No messages to fork from`; `/clone` printed `This session has not been saved yet. Send a message before cloning or forking it.` | [step-1a-fork-empty.txt](screens/step-1a-fork-empty.txt), [step-1b-clone-empty.txt](screens/step-1b-clone-empty.txt) |
| 2 | Complete 3 turns (`Repo overview`, `Implement parser using regex`, `Follow-up tests`) | 3 turns saved to `orig-404` `.jsonl` | Passed (`orig-404` JSONL has 10 lines) | [step-2-three-turns.txt](screens/step-2-three-turns.txt) |
| 3 | Run `/clone` | Copies branch to new `.jsonl` linked via `parentSession`, prints `Cloned to new session`, original untouched | Passed; 2nd `.jsonl` created with `parentSession`, `orig-404` byte-identical | [step-3-cloned.txt](screens/step-3-cloned.txt) |
| 4 | Run `/fork`, press `Down` (wrap), press `Esc` (cancel) | Shows `Fork from Message` with `Message 3 of 3` selected; `Down` wraps to `Message 1 of 3`; `Esc` creates no file | Passed completely | [step-4a-fork-picker.txt](screens/step-4a-fork-picker.txt) |
| 5 | Run `/fork`, `Up` to `Message 2 of 3`, `Enter` | Rewinds to Turn 1, prefills editor with `Implement parser using regex`, prints `Forked to new session` | Rewound and prefilled editor accurately, **but fullscreen layout collapsed to rows 1–10** with rows 11–36 blank and `[Skills]` line 2 corrupted to `lilx` | [step-5a-select-msg2.txt](screens/step-5a-select-msg2.txt), [step-5b-forked-draft.txt](screens/step-5b-forked-draft.txt) |
| 6 | Edit prefilled draft to `Implement parser using a recursive-descent tokenizer` and press `Enter` | Runs on forked branch showing only Turn 1 + new alt Turn 2 | **FAIL (CRITICAL VISUAL/STATE BUG):** When the new turn renders, **the abandoned Turn 2 (`Implement parser using regex`) AND Turn 3 (`Follow-up tests`) resurrect in the TUI transcript!** Targeted verification (`verify_bugs.py`) confirmed the LLM request and forked `.jsonl` do NOT contain Turns 2–3, proving this is a stale TUI transcript buffer bug. | [step-6-alt-branch.txt](screens/step-6-alt-branch.txt) |
| 7 | `Ctrl+D`, run `typo --fork orig-404` | Creates new forked `.jsonl` with `parentSession`, opens TUI, leaves parent untouched | Passed; parent file byte-identical, new `.jsonl` created with `parentSession` | [step-7-cli-fork.txt](screens/step-7-cli-fork.txt) |
| 8 | CLI edge cases (`--fork` + `--session`/`--continue`/`--resume`/`--no-session`, `--fork deadbeef999`, cross-project `--fork orig-404`) | Flag conflicts exit 1 with clear error; missing ID prints `No session found matching 'deadbeef999'`; cross-project forks directly without `[y/N]` | All 6 CLI edge cases passed | [step-8-cross-proj-fork.txt](screens/step-8-cross-proj-fork.txt) |

## Geometry & Visual Audit

- `Fork from Message` picker (`step-4a`, `step-5a`) is clean, legible, and wraps properly.
- Post-`/fork` fullscreen redraw (`step-5b`) collapses to rows 1–10 and corrupts `[Skills]` wrap (`lilx`).
- Submitting a turn after `/fork` (`step-6`) re-renders abandoned pre-fork turns into the transcript.

## Flow Log

- `/clone`, `/fork` picker wrapping, and CLI `--fork` (including cross-project) are fast and intuitive.
- However, seeing abandoned turns magically reappear in the transcript right after forking (`step-6`) completely undermines user trust in `/fork`.
