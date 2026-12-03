# Walk Report — STORY-041 (`TMP-07-5`): JS/TS Extensions, Custom UI & Reserved Shortcuts

- **Story ID:** `STORY-041` (`TMP-07-5`)
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo` (`0.1.0`)
- **Runtime:** Node.js `v24.21.0` on `PATH`
- **Walk Mode:** Interactive Kitty-protocol PTY (`120×36` & `120×40`) + `MockOpenAIServer`
- **Outcome:** **PASS WITH FINDINGS** (1 high, 2 medium, 1 low)

## Flow Log & Step Verification

| Step | Action | Expected | Observed | Result | Evidence |
|---|---|---|---|---|---|
| 1–3 | Launch `typo --verbose -ns -e ./ext/release-helper.ts` | `[Extensions]` lists `release-helper.ts`; custom `setHeader` replaces Welcome Card; reserved `ctrl+p` & non-reserved `ctrl+y` conflict warnings shown | Custom header (`RELEASE HELPER CUSTOM HEADER v1`) & `[Extensions]` rendered cleanly (`geo issues: []`), **but shortcut conflict warnings were emitted before alt-screen and wiped off the visible TUI** (`F-041-01`) | **Fail (`F-041-01`)** | [step-1-ext-loaded.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-1-ext-loaded.txt) |
| 4 | Run `/hotkeys` & press `Alt+R`, `Ctrl+Y`, `Ctrl+P` | `Extensions` lists `Ctrl+Y` and `Option+R`; `Alt+R` & `Ctrl+Y` fire extension; `Ctrl+P` stays built-in model cycle | All 3 runtime key behaviors verified (`EXT_ALT_R_TRIGGERED`, `EXT_CTRL_Y_TRIGGERED`, `Ctrl+P` -> `Switched to Mock Fast`)! However `/hotkeys` lists `Ctrl+Y` under both `Editing` and `Extensions` without noting override (`F-041-03`) | Warn (`F-041-03`) | [step-2-hotkeys.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-2-hotkeys.txt), [step-2b-shortcuts-fired.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-2b-shortcuts-fired.txt) |
| 5–6 | `/rel` → `Down` → `Tab` → `Enter` (`/release-check`) → `Down` → `Enter` (`beta`) | Autocomplete shows `release-check [t]`; `ctx.ui.select` renders cleanly; `Down` + `Enter` returns `beta`; editor restores cleanly | Autocomplete and select dialog worked cleanly (`Release channel chosen: beta`), **but closing the dialog wiped prior viewport history and jumped the editor to rows 2–6** (`F-041-02`) | Fail (`F-041-02`) | [step-3-rel-autocomplete.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-3-rel-autocomplete.txt) – [step-6-dialog-confirmed.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-6-dialog-confirmed.txt) |
| 7 | Open `/release-check` again → `Esc` cancel; edit header to `v2 RELOADED` → `/reload` | `Esc` resolves `undefined` (`Release check cancelled`); `/reload` updates extension header live | Exact match (`CUSTOM HEADER v2 RELOADED` rendered after `/reload`; same post-dialog jump on `Esc`) | Pass | [step-7-dialog-cancelled.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-7-dialog-cancelled.txt), [step-8-after-reload.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-8-after-reload.txt) |
| 8 | Relaunch with `typo --verbose -ne` (with auto-discovered extension present) | Built-in Welcome Card restored, `/release-check` absent, auto-discovered extension suppressed | Exact match: `/rel` showed only `reload` | Pass | [step-9-no-extensions.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-9-no-extensions.txt) |
| 9 | Alternate: Ext-to-ext shortcut collision (`-e release-helper.ts -e second-ext.js` both registering `alt+r`) | Collision warning `Extension shortcut conflict: 'alt+r' registered by both ...` | Both extensions loaded, **no `alt+r` conflict warning appeared in raw output or on screen** (`F-041-01`) | **Fail (`F-041-01`)** | [step-10-ext-collision.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/screens/step-10-ext-collision.txt) |

## Rubric Summary

| Criterion | Score | Notes |
|---|---|---|
| Happy Path Clarity / Keyboard Nav | `pass` | Node.js v24 TS/JS extension loading, custom headers, `/release-check` dialog, shortcut routing, `/reload`, and `-ne` suppression all work reliably. |
| Error Handling & Edge Cases | `fail` | `F-041-01`: Startup shortcut conflict warnings are wiped by alt-screen and ext-to-ext `alt+r` collision emits no warning; `F-041-04`: silent fallback on invalid `setHeader` return type. |
| Layout Quality | `fail` | `F-041-02`: Dismissing extension `select` dialog wipes visible history and strands editor at rows 2–6. |
| Visual Hierarchy & Redundancy | `warn` | `F-041-03`: `/hotkeys` displays both shadowed built-in `Ctrl+Y` and extension `Ctrl+Y` without indicating override. |

## Findings
See [findings.json](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-041/findings.json): `F-041-01` (high), `F-041-02` (medium), `F-041-03` (medium), `F-041-04` (low).
