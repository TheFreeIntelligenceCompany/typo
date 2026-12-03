# Walk Report — STORY-038 (`TMP-07-2`): `typo config` Interactive Resource TUI

- **Story ID:** `STORY-038` (`TMP-07-2`)
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo` (`0.1.0`)
- **Walk Mode:** Interactive Kitty-protocol PTY (`120×22` & `120×24`, `TYPO_OFFLINE=1`)
- **Geometry Audit:** All captured screens reported `issues: []`, `alt_screen: true`, `kitty_pushed: true`, and clean restoration on exit (`alt_screen: false`, `kitty_popped: true`, exit `0`).
- **Outcome:** **PASS WITH FINDINGS** (2 medium, 1 low)

## Flow Log & Step Verification

| Step | Action | Expected | Observed | Result | Evidence |
|---|---|---|---|---|---|
| 0 | Edge cases: `typo config -l` (untrusted), `--bogus`, extra positional arg | Clean non-zero exits with usage hints | Exact expected error messages, exit `1` | Pass | `raw_results.json` |
| 1 | Untrusted `typo config` (with & without `.pi/`) | `Tab` locked when untrusted | Without `.pi/`: `Tab switch mode` is shown & unlocked! With `.pi/`: shows `Trust project folder?`, and `Esc` falls through to Global Resources (with `Tab` locked) instead of exiting (`F-038-02`) | Warn (`F-038-02`) | [step-1-untrusted.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-1-untrusted.txt), [step-1b-untrusted-global.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-1b-untrusted-global.txt) |
| 2 | Launch `typo config --approve` | Full-screen `Global Resources`, subtitle, `> ` filter, grouped list | Clean TUI (`(1/37)`), though `~/.agents/` skills sit above `Built-in` (`F-038-03`) | Warn (`F-038-03`) | [step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-1.txt) |
| 3 | `Down`/`Up`, `PageDown`/`PageUp` | Cursor moves cleanly and `(current/total)` updates | Moved smoothly `(1/37)` → `(16/37)` → back to top | Pass | [step-2a-arrows.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-2a-arrows.txt), [step-2b-pagedown.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-2b-pagedown.txt) |
| 4 | Type `llama`, press `Space` | Narrows to `Built-in → Extensions → llama.cpp`, flips `[x]` → `[ ]`, persists `-builtin:llama.cpp` | Exact match; global `settings.json` updated to `{"extensions": ["-builtin:llama.cpp"]}` | Pass | [step-3-filter-llama.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-3-filter-llama.txt), [step-4-toggle-llama.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-4-toggle-llama.txt) |
| 5 | `Ctrl+U`, empty filter `zzzzz`, `Space`, `Backspace`, `Ctrl+U` | Clears query; empty match shows `  No resources found` and `Space` is safe no-op | Exact match | Pass | [step-5a-ctrl-u.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-5a-ctrl-u.txt), [step-5b-empty-filter.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-5b-empty-filter.txt) |
| 6–10 | `Tab` → `Project Local Resources`, filter `code-review`, cycle `Space` → `Space` → `Enter` → `Space` | Cycles `[x] inherited global` → `[-] project unload` → `[+] project load` → `[x] inherited global` | UI cycle worked perfectly; however `.pi/settings.json` wrote BOTH bare path and `-/+` path on unload/load (`F-038-01`) | Warn (`F-038-01`) | [step-6-local-mode.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-6-local-mode.txt) – [step-10-back-inherit.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-10-back-inherit.txt) |
| 11–12 | `Esc` exit; direct `typo config -l --approve` + `Ctrl+C` exit | Clean exit `0` with Kitty protocol popped & alt-screen exited | Exact match (both `Esc` and `Ctrl+C` exited `0`) | Pass | [step-12-direct-local.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/screens/step-12-direct-local.txt) |

## Rubric Summary

| Criterion | Score | Notes |
|---|---|---|
| Simplicity / Layout / Visual Correctness | `pass` | Crisp full-screen selector, zero geometry issues, instant live filtering. |
| Accessibility & Keyboard Nav | `pass` | Full Kitty arrows, `PageUp`/`PageDown`, `Tab`, `Space`/`Enter`, `Ctrl+U`, `Backspace`, `Esc`/`Ctrl+C`. |
| Visual Consistency & Rhythm | `warn` | `F-038-01`: `.pi/settings.json` persists redundant bare path alongside `-/+` override. |
| Error Handling & Edge Cases | `warn` | `F-038-02`: Untrusted no-`.pi` directory unlocks `Tab`; trust prompt `Esc cancel` falls through instead of exiting. |
| Visual Hierarchy | `warn` | `F-038-03`: `~/.agents/` skills appear above `Built-in` extensions. |

## Findings
See [findings.json](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-038/findings.json): `F-038-01` (medium), `F-038-02` (medium), `F-038-03` (low).
