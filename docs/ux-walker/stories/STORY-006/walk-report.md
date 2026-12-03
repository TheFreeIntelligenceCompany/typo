# STORY-006 Walk Report — Fullscreen vs Regular TUI Mode (`--tui-mode regular`) & Live Switching via `/settings`

- **Story ID:** `STORY-006` (`TMP-01-6`)
- **Walk Mode:** `kitty-pty` (`120x36`) + `tmux` regular-mode border verification + CLI error checks
- **Verdict:** **FAIL** (1 High, 1 Low findings)

## Step-by-Step Actual vs Expected

| Step | Action | Expected | Actual | Status | Evidence |
|---|---|---|---|---|---|
| 1 | Launch A: `--offline --tui-mode regular` (`TYPO_SKIP_ONBOARDING=1`) | Does NOT enter alt screen (`\x1b[?1049h` absent); Welcome Card prints in normal scrollback with `Theme: system (run /theme to change)` + inline editor | Alt screen NOT emitted (`alt_screen=false`), Welcome Card printed inline with `Theme: system (run /theme to change)` and native terminal bg (`""`); verified clean 120-col rounded border in tmux | PASS | [step-1-regular-launch.txt](screens/step-1-regular-launch.txt) |
| 2 | `/name mode-switch-check` + `Enter` | Updates session name inline to `mode-switch-check` | Session name updated cleanly (`~/develop/pi-port (main) • mode-switch-check`) | PASS | [step-2-session-named.txt](screens/step-2-session-named.txt) |
| 3 | `/settings` + `Enter`, type `tui` | Opens searchable Settings menu, filters to `TUI mode` showing `regular` and description `Interface layout; regular mode uses the terminal's normal scrollback` | Opened Settings menu (note: temporarily entered alt screen, F-006-2), filtered to `> TUI mode    regular` with exact description | PASS (minor note F-006-2) | [step-3-settings-open.txt](screens/step-3-settings-open.txt), [step-4-settings-filter-tui.txt](screens/step-4-settings-filter-tui.txt) |
| 4 | Press `Enter` on `TUI mode` | Toggles `regular` → `fullscreen` and writes `"tuiMode": "fullscreen"` to `settings.json` | Toggled to `fullscreen` and persisted `{"lastChangelogVersion":"1.0.0","tuiMode":"fullscreen"}` | PASS | [step-5-toggled-fullscreen.txt](screens/step-5-toggled-fullscreen.txt) |
| 5 | Press `Esc` to close `/settings` | Prints `TUI mode: fullscreen`, enters alt screen (`\x1b[?1049h`) with SGR mouse tracking, restores session name `mode-switch-check`, renders fullscreen Welcome Card on Obsidian canvas | Printed `TUI mode: fullscreen`, entered alt screen (`mouse_modes=[1003, 1006]`), preserved `mode-switch-check`, displayed `Theme: obsidian (run /theme to change)` — **HOWEVER, failed to paint the Obsidian `#000000` canvas background (`0` cells with `48;2;0;0;0`; all 4,320 cells remained empty `""`)**! | **FAIL** | [step-6-live-fullscreen.txt](screens/step-6-live-fullscreen.txt) |
| 6 | `/settings` → `tui` → `Enter` → `Esc` | Leaves alt screen (`\x1b[?1049l`), prints `TUI mode: regular`, re-opens inline editor preserving `mode-switch-check`, persists `"tuiMode": "regular"` | Left alt screen (`alt_screen=false`, `mouse_modes=[]`), printed `TUI mode: regular`, preserved `mode-switch-check` in footer, saved `"tuiMode": "regular"` in `settings.json` | PASS | [step-7-live-back-regular.txt](screens/step-7-live-back-regular.txt) |
| 7 | Exit (`Ctrl+D`), then Launch B without `--tui-mode` | Exits `0`; Launch B respects saved `"tuiMode": "regular"` and starts inline without alt screen | Exit `0`; Launch B started directly in regular inline mode (`alt_screen_seq_emitted=false`, `Theme: system`) | PASS | [step-8-persisted-regular.txt](screens/step-8-persisted-regular.txt) |

## Edge Cases & Alternate Paths Tested

- **CLI override `--tui-mode fullscreen` when `settings.json` has `"tuiMode": "regular"`:** Entered fullscreen alt screen (`\x1b[?1049h`, `mouse_modes=[1003, 1006]`) without mutating `settings.json` (still `"tuiMode": "regular"`), **but also reproduced F-006-1** (`Theme: obsidian` displayed with `""` unpainted canvas background across all 4,320 cells!). (`FAIL` bg — [step-9-override-fullscreen.txt](screens/step-9-override-fullscreen.txt))
- **Multiplexer mouse tracking (`TMUX` env set):** Correctly enabled button-only SGR mouse tracking (`\x1b[?1000h` + `\x1b[?1006h`) and did NOT enable any-event motion (`\x1b[?1003h` absent). (`PASS`)
- **Invalid CLI value (`typo --tui-mode split`):** Exited immediately with code `1` and stderr `Error: Invalid TUI mode "split". Valid values: regular, fullscreen`. (`PASS`)
- **Missing CLI value (`typo --tui-mode`):** Exited immediately with code `1` and stderr `Error: --tui-mode requires regular or fullscreen`. (`PASS`)

## Geometry Audit Summary

- All fullscreen screens (`step-3`..`step-6`, `step-9`) and live-returned regular screen (`step-7`) passed geometry audit with `issues: []`.
- (Note: `step-1-regular-launch.txt` and `step-8-persisted-regular.txt` showed a split-UTF8 `─` artifact from `PtySession`'s chunk decoder; independently verified in real `tmux` at 120x36 that the regular-mode Welcome Card renders a clean, unbroken 120-column rounded box.)

## Flow Log

- Live mode switching (`/settings` → `tui` → `Enter` → `Esc`) cleanly preserves session name and transitions between inline and fullscreen without restarting Typo, marred only by the missing Obsidian canvas repaint when transitioning into fullscreen without an explicit saved theme.
