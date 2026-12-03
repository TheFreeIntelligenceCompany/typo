# STORY-001 Walk Report — First-Run Fullscreen Launch & Color Mode Onboarding Picker

- **Story ID:** `STORY-001` (`TMP-01-1`)
- **Walk Mode:** `kitty-pty` (`120x36` primary + `40x20` narrow edge case)
- **Verdict:** **FAIL** (1 High, 2 Medium findings)

## Step-by-Step Actual vs Expected

| Step | Action | Expected | Actual | Status | Evidence |
|---|---|---|---|---|---|
| 1 | Launch `TYPO_AGENT_DIR=/tmp/typo-fresh-01 typo` (clean dir, Kitty protocol) | Enters alt screen (`\x1b[?1049h`), negotiates Kitty (`\x1b[>7u`, `\x1b[?u`), opens Color Mode picker with `Obsidian` pre-selected on `#000000` canvas, 5 items in order, footer hint | Alt screen entered, Kitty pushed & queried, header `Welcome to Typo` + subtitle + `Color Mode` + 5 curated items in exact order (`→ ● Obsidian`..`● System`), `#000000` (`rgb(0,0,0)`) canvas across 4,238 cells + highlight `rgb(21,37,54)` on 82 cells, footer `↑↓ preview live · Enter save & continue · Esc keep Obsidian` | PASS | [step-1-initial-onboarding.txt](screens/step-1-initial-onboarding.txt) |
| 2 | Press Kitty `Down` (`\x1b[1;1:1B`) | Moves to `→ ● Ember`, live-previews `#0b0908` (`rgb(11,9,8)`) | Selection moved to `→ ● Ember`; canvas live-previewed `rgb(11,9,8)` (4,244 cells) | PASS | [step-2-down-ember.txt](screens/step-2-down-ember.txt) |
| 3 | Press `j` | Moves to `→ ● Nord`, live-previews `#141923` (`rgb(20,25,35)`) | Selection moved to `→ ● Nord`; canvas live-previewed `rgb(20,25,35)` (4,247 cells) | PASS | [step-3-j-nord.txt](screens/step-3-j-nord.txt) |
| 4 | Press `4` | Jumps to `→ ● Paper`, live-previews `#f8f6f1` (`rgb(248,246,241)`) | Selection jumped to `→ ● Paper`; canvas live-previewed `rgb(248,246,241)` (4,244 cells) | PASS | [step-4-4-paper.txt](screens/step-4-4-paper.txt) |
| 5a | Press `5` | Jumps to `→ ● System`, previews native terminal background | Selection moved to `→ ● System`, **but 4,186/4,320 cells stayed Paper `rgb(248,246,241)`**! Raw stream emitted `\x1b[H\x1b[2J` without resetting SGR bg (`\x1b[49m` / `\x1b[0m`) first, leaving Paper background painted across the screen | **FAIL** | [step-5a-5-system.txt](screens/step-5a-5-system.txt) |
| 5b–5d | Press `k`, Kitty `Up` (`\x1b[1;1:1A`), `3` | `k` → Paper, `Up` → Nord, `3` keeps Nord | All three transitions worked accurately; Nord `rgb(20,25,35)` restored cleanly | PASS | [step-5b-k-paper.txt](screens/step-5b-k-paper.txt), [step-5c-up-nord.txt](screens/step-5c-up-nord.txt), [step-5d-3-nord.txt](screens/step-5d-3-nord.txt) |
| 6 | Press Kitty `Enter` (`\x1b[13;1:1u`) | Closes onboarding, writes `"theme": "nord"` to `settings.json`, renders Welcome Card (`Theme: nord`) on Nord canvas | Onboarding closed, `settings.json` written with `{"lastChangelogVersion":"1.0.0","theme":"nord"}`, Welcome Card rendered cleanly on `rgb(20,25,35)` (4,320 cells) with `Theme: nord (run /theme to change)` | PASS | [step-6-welcome-nord.txt](screens/step-6-welcome-nord.txt) |
| 7 | Exit via Kitty `Ctrl+D` (`\x1b[100;5:1u`) | Exits cleanly (code 0), leaves alt screen (`\x1b[?1049l`), pops Kitty (`\x1b[<u`), preserves `settings.json` | Exit code `0`, `\x1b[?1049l` emitted (`alt_screen=false`), `\x1b[<u` emitted (`kitty_popped=true`), `settings.json` preserved | PASS | — |

## Edge Cases Tested

- **Esc cancellation (from Paper preview):** Reverted canvas cleanly from `rgb(248,246,241)` to Obsidian `rgb(0,0,0)`, arrived at Welcome Card, did NOT write `"theme"` to `settings.json` (only `lastChangelogVersion`), and re-launching presented the Color Mode picker again. (`PASS` — [step-7-edge-esc-cancel.txt](screens/step-7-edge-esc-cancel.txt))
- **Ctrl+C cancellation on picker:** Dismissed onboarding picker and arrived at Welcome Card without saving `"theme"`. (`PASS`)
- **Ctrl+D cancellation on picker:** Silently ignored in **both** Kitty (`\x1b[100;5:1u`) and VT100 (`\x04`) protocols; user remains stuck on the Color Mode picker. (`FAIL` — F-001-2)
- **Out-of-range digits (`6`, `9`, `0`) & wrap-around (`Up` 1→5, `Down` 5→1):** Digits `6`, `9`, `0` cleanly ignored; `Up` wrapped Obsidian→System (also reproducing stale `rgb(0,0,0)` canvas bg on System); `Down` wrapped System→Obsidian. (`PASS` nav / `FAIL` System bg — [step-8-edge-wrap-up.txt](screens/step-8-edge-wrap-up.txt))
- **Narrow terminal (`40x20`):** Item descriptions cleanly hidden (`→ ● Obsidian`..`● System`), **but** subtitle (`Choose a color mode to get started — cha`) and footer (`  ↑↓ preview live · Enter save & continu`) hard-clip mid-word without ellipsis, hiding `Esc keep Obsidian`. (`FAIL` — F-001-3 — [step-9-edge-narrow-40x20.txt](screens/step-9-edge-narrow-40x20.txt))

## Geometry Audit Summary

- All 120x36 onboarding and Welcome Card frames reported `issues: []`, intact rounded box borders (`╭───...───╮` / `╰───...───╯`), `alt_screen: true`, `kitty_pushed: true`, and `mouse_modes: [1003, 1006]`.
- At `40x20`, `geometry_audit()` reported `issues: []`, while manual inspection of [step-9-edge-narrow-40x20.txt](screens/step-9-edge-narrow-40x20.txt) caught mid-word clipping on lines 2 and 12.

## Flow Log

- Ideal path: launch → `3` → `Enter` (2 keypresses). Actual happy path matches ideal economy cleanly, with live previews responding immediately on every navigation key (`Down`, `Up`, `j`, `k`, `1`–`5`), except for the broken `System` canvas reset and `Ctrl+D` cancel key.
