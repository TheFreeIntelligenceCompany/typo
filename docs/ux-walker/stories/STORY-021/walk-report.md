# Walk Report — STORY-021 (TMP-04-1)

- **Story:** Named Persistent Session Lifecycle, Live Stats, Reset & In-Memory Mode
- **Walk Mode:** CLI + Interactive TUI (Fullscreen, Kitty keyboard protocol, 120x36)
- **Overall Status:** `warn` (core lifecycle works end-to-end; 3 medium and 2 low UX findings)

## Step-by-Step Results

| Step | Action | Expected | Actual | Screen |
|------|--------|----------|--------|--------|
| 1 | `typo --session-dir ./tmp/sessions --session-id pay-402 -n "Retry backoff audit"` | Named session in custom dir, name in footer Line 1 | Footer Line 1 shows git branch `(feat/retry)` and truncated `• Retry backoff a...`; `.jsonl` created lazily on first user turn (Pi v3 format, `id: "pay-402"`, `session_info` recorded) | [step-1.txt](screens/step-1.txt) |
| 2 | Submit `SLOW_STREAM` prompt; run `/session` mid-turn | Immediate live stats including `Name: Retry backoff audit` | Answered immediately in ~7ms before turn finished (`ID: pay-402`, `File:`, `Messages`, `Tokens`, `Cache Warming`), **but omitted `Name:`** and interleaved inside streaming chunks | [step-2.txt](screens/step-2.txt) |
| 3 | Mid-turn `/name Retry backoff + jitter` | Prints confirmation and updates footer Line 1 immediately | Printed `Session name set: Retry backoff + jitter` mid-turn, **but Footer Line 1 stayed stale (`Retry backoff a...`)** until turn settled; also split streamed reply across lines | [step-3.txt](screens/step-3.txt) |
| 4 | After turn finishes, run `/name` (no args) | Prints `Session name: Retry backoff + jitter` | Printed `Session name: Retry backoff + jitter`; Footer Line 1 now updated to `Retry backoff +...` | [step-4.txt](screens/step-4.txt) |
| 5 | Run `/new`, then `/name` (no args) | Fresh session preserving model, clears name; `/name` prints usage | Printed `New session`, kept `mock-model • medium`, cleared footer name, `/name` printed `Usage: /name <name>` | [step-5.txt](screens/step-5.txt) |
| 6 | Run `/clear` | Starts fresh session preserving model & session dir | Printed `Started new session`, preserved `mock-model • medium` | [step-6.txt](screens/step-6.txt) |
| 7 | `Ctrl+D`, launch `typo --no-session`, run `/session`, `/new`, `/session` | `File: In-memory` across `/new`, 0 `.jsonl` files created | Confirmed `File: In-memory` before and after `/new`; 0 `.jsonl` files written | [step-7.txt](screens/step-7.txt) |
| 8 | `typo --session-dir ./tmp/sessions -c` | Continues latest session in custom dir | Restored latest session with `Latest session marker msg` transcript | [step-8.txt](screens/step-8.txt) |
| 9 | `typo --session-dir ./tmp/sessions --session pay-402` | Reopens `pay-402` by ID prefix | Reopened `pay-402` with full `chunk-0..11` transcript and updated name `Retry backoff +...` | [step-9.txt](screens/step-9.txt) |
| 10 | CLI & edge cases | Collision guard, flag conflicts, whitespace `-n`, unknown `--session`, cross-project `[y/N]`, `TYPO_SESSION_DIR` | Flag conflicts (`rc=1`), `-n "   "` (`Error: --name requires a non-empty value`), unknown prefix (`No session found matching 'nonexistent-999'`), cross-project prompt (`n` -> `Aborted.`, `y` -> forks), and `TYPO_SESSION_DIR` all passed. Reusing `--session-id pay-402` reopened it (`rc=0`) rather than rejecting collision. | [step-10a-dup-id.txt](screens/step-10a-dup-id.txt), [step-10b-cross-project.txt](screens/step-10b-cross-project.txt) |

## Geometry & Visual Audit

- Welcome card borders symmetric (`╭`..`╮` / `╰`..`╯`) across all clean frames; `alt_screen: true`, `kitty_pushed: true`, `kitty_popped: true` on exit.
- Idle `/session` (verified separately) correctly renders `Name: My Audit`, proving the missing `Name:` line is specific to mid-turn `/session`.

## Flow Log

- Ideal path matched closely; friction occurred mid-turn when `/session` omitted the session name, `/name` failed to refresh Footer Line 1 immediately, and both commands split the active streamed response across lines.
