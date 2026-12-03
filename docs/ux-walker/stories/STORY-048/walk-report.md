# Walk Report — STORY-048 (`TMP-09-1`)

**Title:** Kitty Keyboard Protocol End-to-End Across Onboarding, Pickers, and Editor
**Topic:** `09-terminal-compatibility-and-edge-cases`
**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
**Terminal Driver:** Raw Kitty-protocol PTY (`100x30`, `TERM=xterm-256color`, flags `7` `\x1b[?7u`)
**Result:** `pass` (with 2 UX findings: 1 medium, 1 low)

## Step-by-Step Execution & Screen Audit

1. **Step 1 — Handshake & Protocol Activation (`screens/step-1-onboarding-initial.txt`)**
   - Startup emitted `\x1b[?1049h` (alternate screen), `\x1b[?7l` (autowrap off), `\x1b[?2004h` (bracketed paste), and `\x1b[>7u\x1b[?u\x1b[c` (Kitty push + query + DA1).
   - Sent `\x1b[?7u` followed by `\x1b[?62;4;52c`. Typo did **not** emit `\x1b[>4;2m` (`modifyOtherKeys`) and swallowed both replies with zero leaked characters.
   - Screen shows the first-run Color Mode Picker cleanly with `→ ● Obsidian` selected on a pure black `rgb(0,0,0)` canvas and hint bar `↑↓ preview live · Enter save & continue · Esc keep Obsidian`.
   - Geometry audit: **clean** (`issues: []`).

2. **Step 2 — Onboarding Color Mode Picker (`screens/step-2a..2d-*.txt`)**
   - `\x1b[1;1:1B` + `\x1b[1;1:3B` (Down press + release): selection moved **once** to `Ember`, live-previewing espresso canvas `rgb(11,9,8)` (`step-2a-onboarding-ember.txt`). Release `:3` was ignored.
   - `\x1b[1;129:1B` + `\x1b[1;129:3B` (NumLock+Down press + release): selection moved **once** to `Nord`, live-previewing polar night slate `rgb(20,25,35)` (`step-2b-onboarding-nord-numlock.txt`).
   - `\x1b[1;1:2A` + `\x1b[1;1:3A` (Up auto-repeat + release): selection moved back up to `Ember` (`rgb(11,9,8)`) (`step-2c-onboarding-ember-repeat-up.txt`).
   - `\x1b[13;1:1u` + `\x1b[13;1:3u` (Kitty Enter press + release): persisted `{"lastChangelogVersion": "1.0.0", "theme": "ember"}` to `settings.json`, closed picker, and entered fullscreen editor without submitting an empty prompt (`step-2d-editor-after-onboarding.txt`).
   - **Observed UX issue (`F-048-001`):** On `step-2d-editor-after-onboarding.txt`, the Welcome Card rendered cleanly (`Theme: ember`), but `ripgrep not found. Downloading...` and `fd not found. Downloading...` appeared at rows 28–29 while blocking the editor box and footer from rendering with no spinner or loading hint.
   - Geometry audit: **clean** (`issues: []`).

3. **Step 3 — `/provider` Hub (`screens/step-3a..3d-*.txt`)**
   - `/provider` + `\x1b[13;1:1u` + `:3` opened the 4-option **Provider & Model Setup** hub cleanly (`step-3a-provider-open.txt`).
   - `\x1b[1;1:1B`, `\x1b[1;1:2B`, and `\x1b[1;129:1A` (each followed by `:3` release) moved selection by exactly one row per press/repeat; `\x1b[27;1:1u` + `:3` dismissed cleanly back to the editor.
   - Geometry audit: **clean** (`issues: []`).

4. **Step 4 — `/theme` Picker (`screens/step-4a..4c-*.txt`)**
   - `/theme` + `\x1b[13;1:1u` opened the theme list with `→ ✓ ember` highlighted on `rgb(11,9,8)` (`step-4a-theme-open.txt`).
   - Moving down with `:1` and `:2` presses (and ignored `:3` releases) updated live canvas preview (`rgb(33,59,73)` highlight); `\x1b[27;1:1u` + `:3` reverted the canvas back to `rgb(11,9,8)` (`ember`).
   - Geometry audit: **clean** (`issues: []`).

5. **Step 5 — `/settings` Searchable Menu (`screens/step-5a..5c-*.txt`)**
   - `/settings` + `\x1b[13;1:1u` opened the settings list; `\x1b[1;1:1B` and `\x1b[1;129:1A` navigated cleanly; typing `tui` filtered to `TUI mode` and `Output padding` (`step-5b-settings-filter-tui.txt`); 3× Kitty Backspace `\x1b[127;1:1u` erased `tui`; `\x1b[27;1:1u` closed without modifying `settings.json` (`settings_unchanged: true`).
   - Geometry audit: **clean** (`issues: []`).

6. **Step 6 — `/model` Fuzzy Selector (`screens/step-6a..6c-*.txt`)**
   - `/model` + `\x1b[13;1:1u` opened the model selector; `:1` and `129` arrows moved accurately with `:3` releases ignored; `\x1b[13;1:1u` selected `openai/gpt-5.5-pro` and updated both the Welcome Card (`Model: ● openai/gpt-5.5-pro`) and footer (`gpt-5.5-pro • medium`).
   - **Observed layout issue (`F-048-002`):** In `step-6c-model-selected.txt`, immediately after closing `/model`, the editor and footer rendered at rows 24–28 leaving 2 blank rows (29–30) at the bottom of the 30-row viewport until the next keypress re-anchored them to rows 29–30.
   - Geometry audit: **clean** (`issues: []`).

7. **Step 7 — Fullscreen Editor & Alternate Sequences (`screens/step-7a..7c-*.txt`, `step-9-alt-split-kitty-capslock-numlock.txt`)**
   - Typed `hello world`, moved left 5× (`:1`) + 1× (`:2`), moved right 1× (`:1`) + 1× (`129`), inserted `X`, sent legacy `ESC b` (ignored while Kitty is active), inserted `Y`, inserted newline via Shift+Enter (`\x1b[13;2:1u`) + `line2`, and inserted newline via Shift+Keypad Enter (`\x1b[57414;2:1u`) + `line3`. Screen rendered exact `hello wXY` / `line2` / `line3orld` (`step-7a-editor-cursor-multiline.txt`).
   - Kitty `Ctrl+C` (`\x1b[99;5:1u`) cleared the draft (`step-7b-editor-cleared.txt`); single `Esc` press+release on empty editor did not falsely double-fire (`step-7c-after-single-esc.txt`).
   - Alternate run confirmed split-chunk Kitty reply (`\x1b[?7` + 25ms + `u`) negotiated cleanly without emitting `modifyOtherKeys`, and CapsLock+NumLock Down (`\x1b[1;193:1B`) moved `Obsidian` → `Ember` (`step-9-alt-split-kitty-capslock-numlock.txt`).
   - *(Note: A single `\ufffd` in `step-7b`'s geometry audit was confirmed to be a chunk-boundary UTF-8 decode artifact in the test harness's `AnsiScreen.feed`, not emitted by Typo.)*

8. **Step 8 — Clean Kitty Teardown**
   - Submitted `/quit` with Keypad Enter (`\x1b[57414;1:1u`). Exited with status `0`.
   - Raw teardown emitted `\x1b[<u` exactly **once**, did **not** emit `\x1b[>4;0m`, and emitted `\x1b[?1049l`, `\x1b[?25h`, `\x1b[?2004l`, `\x1b[?7h`.

## Flow Log
- **Steps specified vs actual:** 8 specified / 8 executed (plus 2 alternate-path checks). Zero detours or protocol retries needed.
- **Friction observed:** First-run `ripgrep`/`fd` downloads temporarily hold back the editor/footer after onboarding without a clear progress indicator (`F-048-001`), and returning from `/model` briefly leaves a 2-row bottom gap beneath the footer (`F-048-002`).
