# STORY-004 Walk Report — Switching Themes via `/theme` Direct Command, Interactive Picker & Automatic Light/Dark Pair

- **Story ID:** `STORY-004` (`TMP-01-4`)
- **Walk Mode:** `kitty-pty` (`120x36`, `COLORFGBG=15;0` + light polarity check `COLORFGBG=0;15`)
- **Verdict:** **FAIL** (1 High, 1 Medium, 1 Low findings)

## Step-by-Step Actual vs Expected

| Step | Action | Expected | Actual | Status | Evidence |
|---|---|---|---|---|---|
| 1a | Type `/theme ` | Autocomplete popup lists available themes (`system`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light`) | Autocomplete popup opened showing 5-row scrollable list containing all 7 themes (`obsidian`, `ember`, `nord`, `paper`, `system`, `dark`, `light`) with descriptions | PASS | [step-1-autocomplete.txt](screens/step-1-autocomplete.txt) |
| 1b | Finish `nord` + Kitty `Enter` | Saves `"theme": "nord"`, updates styles, redraws Welcome Card on Nord slate (`rgb(20,25,35)`) | Saved `"theme": "nord"` in `settings.json`, redrew Welcome Card (`Theme: nord`) on `rgb(20,25,35)` (4,320 cells), `issues: []` | PASS | [step-2-direct-nord.txt](screens/step-2-direct-nord.txt) |
| 2 | `/theme` + `Enter` | Opens Theme picker with `→ ✓ nord` pre-selected, all 8 entries (`system`, `automatic`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light`), footer `Enter to select · Esc to go back` | Exact layout, `→ ✓ nord` pre-selected, descriptions aligned cleanly, `issues: []` | PASS | [step-3-picker-open.txt](screens/step-3-picker-open.txt) |
| 3 | `Down` (preview `paper`), then `Esc` | Live-previews Paper (`rgb(248,246,241)`); `Esc` closes picker, reverts canvas to Nord (`rgb(20,25,35)`), keeps `"nord"` in `settings.json` | Live-previewed Paper (`rgb(248,246,241)`), `Esc` cleanly reverted to Nord (`rgb(20,25,35)`), `settings.json` stayed `"nord"` | PASS | [step-4-preview-paper.txt](screens/step-4-preview-paper.txt), [step-5-esc-revert-nord.txt](screens/step-5-esc-revert-nord.txt) |
| 4 | `/theme` → navigate to `automatic` → `Enter` | Opens 4-item Automatic Theme submenu (`Light theme nord`, `Dark theme nord`, `Apply`, `Change mode`) with footer `Enter/Space to change · Esc to cancel` | Exact 4-item submenu and footer rendered cleanly | PASS | [step-6a-highlight-automatic.txt](screens/step-6a-highlight-automatic.txt), [step-6b-automatic-submenu.txt](screens/step-6b-automatic-submenu.txt) |
| 5 | `Enter` on `Light theme` → pick `paper` → `Enter` | Opens Light Theme picker, live-previews Paper (`rgb(248,246,241)`), returns showing `Light theme  paper` | Worked cleanly; live preview and return state accurate | PASS | [step-7a-light-picker.txt](screens/step-7a-light-picker.txt), [step-7b-light-preview-paper.txt](screens/step-7b-light-preview-paper.txt), [step-7c-light-set-paper.txt](screens/step-7c-light-set-paper.txt) |
| 6 | `Down` → `Dark theme` → `Enter` → pick `obsidian` → `Enter` | Opens Dark Theme picker, live-previews Obsidian (`rgb(0,0,0)`), returns showing `Dark theme  obsidian` | Worked cleanly; live preview and return state accurate | PASS | [step-8a-dark-preview-obsidian.txt](screens/step-8a-dark-preview-obsidian.txt), [step-8b-dark-set-obsidian.txt](screens/step-8b-dark-set-obsidian.txt) |
| 7 | `Down` → `Apply` → `Enter` | Saves `"theme": "paper/obsidian"`, redraws Welcome Card (`Theme: paper/obsidian`), applies dark half (`obsidian` `rgb(0,0,0)`) under `COLORFGBG=15;0` | Saved `"theme": "paper/obsidian"`, Welcome Card updated, applied `rgb(0,0,0)` canvas | PASS | [step-9-applied-pair.txt](screens/step-9-applied-pair.txt) |
| 8 | Re-open `/theme` → test nested `Esc` → `Change mode` → `Esc` | Opens directly in Automatic Theme; nested `Esc` keeps prior value; `Change mode` opens single-theme list pre-selecting active half (`✓ obsidian`); `Esc` preserves `paper/obsidian` | All four behaviors matched spec exactly; `Space` also verified to open Light Theme picker in Automatic Theme submenu | PASS | [step-10-reopen-automatic.txt](screens/step-10-reopen-automatic.txt), [step-11-change-mode-list.txt](screens/step-11-change-mode-list.txt) |

## Edge Cases & Verification Probes

- **Live-previewing `system` from `paper` in `/theme` picker:** Navigating from `paper` (`rgb(248,246,241)`) up to `system` left **3,749/4,320 cells stuck on Paper `rgb(248,246,241)`** because `\x1b[H\x1b[2J` is emitted without first resetting SGR background (`\x1b[49m` / `\x1b[0m`). (**FAIL** — F-004-1 — [step-17-verify-system-preview.txt](screens/step-17-verify-system-preview.txt))
- **Unknown theme (`/theme nonexistent`):** Printed `Unknown theme "nonexistent". Available themes: system, obsidian, ember, nord, paper, dark, light` and left `settings.json` untouched (`"paper/obsidian"`). (`PASS` — [step-12-edge-unknown-theme.txt](screens/step-12-edge-unknown-theme.txt))
- **Malformed pairs (`/theme paper/obsidian/nord`, `/theme /obsidian`, `/theme paper/`):**
  - `/theme paper/obsidian/nord` had no autocomplete match and was properly rejected with `Unknown theme "paper/obsidian/nord"...`. (`PASS` — [step-13a-verify-malformed.txt](screens/step-13a-verify-malformed.txt))
  - **`/theme /obsidian` and `/theme paper/` FAILED:** Slash-command autocomplete remained open and fuzzy-matched `→ obsidian` / `→ paper`, so pressing `Enter` silently accepted autocomplete and applied/saved `"theme": "obsidian"` / `"theme": "paper"` instead of submitting and rejecting the malformed input! (**FAIL** — F-004-2 — [step-13b-verify-malformed.txt](screens/step-13b-verify-malformed.txt), [step-13c-verify-malformed.txt](screens/step-13c-verify-malformed.txt))
- **Case-insensitive `/theme NORD` & direct ideal path `/theme paper/obsidian`:** Both resolved and persisted cleanly (`"nord"` → `rgb(20,25,35)`, `"paper/obsidian"` → `rgb(0,0,0)`). (`PASS` — [step-14-edge-uppercase-nord.txt](screens/step-14-edge-uppercase-nord.txt), [step-15-ideal-direct-pair.txt](screens/step-15-ideal-direct-pair.txt))
- **Light polarity check (`COLORFGBG=0;15` with saved `paper/obsidian`):** Applied Paper daylight canvas (`rgb(248,246,241)` across 4,320 cells). (`PASS` — [step-16-polarity-check.txt](screens/step-16-polarity-check.txt))
- **`j`/`k` in `/theme` picker:** Confirmed ignored (unlike first-run Color Mode onboarding picker which accepts `j`/`k`). (`WARN` — F-004-3)

## Geometry Audit Summary

- All picker, submenu, and Welcome Card redraw frames passed geometry audit with `issues: []`. (Step 12's `Unmatched box borders` was simply the Welcome Card top scrolling above row 0 after printing the error transcript line, expected behavior.)

## Flow Log

- Ideal path `/theme paper/obsidian` completes in 1 command; interactive submenu path takes 11–13 keypresses with clear breadcrumbs and safe `Esc` recovery at every level.
