# Walk Report: STORY-020 (`TMP-03-7`) — Built-In Help, Hotkeys, `/debug`, Custom `keybindings.json` + `/reload` & Unknown Commands

- **Status:** `fail`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Environment:** `100x32` (Phase A: unconfigured `TYPO_AGENT_DIR` with no `models.json`/`auth.json`) and `100x30` (Phase B: configured `MockOpenAIServer`), Kitty-protocol PTY.

## Step-by-Step Audit

1. **Step 1 — Launch With No Configured Model ([step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-1.txt))**
   - **Visual inspection:** Welcome Card clearly shows `Model: not set — run /provider or /login` and `Run /provider or /login to get started.`; Footer Line 2 shows `0.0%/0 (auto)` on the left and `no-model` on the right with zero clipping.
   - **Geometry audit:** Clean (`issues: []`).

2. **Step 2–3 — `/help` and `/?` ([step-2.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-2.txt), [step-3.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-3.txt))**
   - **Visual inspection:** Both `/help` and `/?` render identical well-structured reference tables with **Setup & Appearance**, **Session & Navigation**, and **Utilities** (including `/hotkeys`, `/reload`, `/exit, /quit, /q`). Minor omission: `/copy` is missing from Utilities (**F-STORY-020-003**).
   - **Geometry audit:** Clean (`issues: []`).

3. **Step 4 — `/hotkeys` ([step-4.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-4.txt))**
   - **Visual inspection:** Displays Editing, Other, `/`, `!`, and `!!` reference lines with macOS `Option` formatting (`Option+Enter`, `Option+Up`, `Option+Backspace`, `Option+D`, `Option+Y`). (On a 32-row terminal, the top `Keyboard Shortcuts` + `Navigation` section scrolls slightly above row 1, reachable via `PageUp`.)
   - **Geometry audit:** Clean (`issues: []`).

4. **Step 5 — Unknown `/foo` Without Active Model ([step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-5.txt))**
   - **Visual inspection:** Intercepted locally with the exact actionable warning: `Unknown command "/foo". Type /help to see commands, /provider to add a model, or /exit to quit.`. Transient bottom-frame padding pushes the top of the Welcome Card off-screen (`Unmatched box borders: top=[], bot=[3]`) (**F-STORY-020-004**).

5. **Step 6 — Double-Slash `//foo` Without Active Model ([step-6.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-6.txt))**
   - **Visual inspection:** Correctly bypasses the unknown-command guard and falls through to prompt handling, printing `No API key found for the selected model. Use /login or /provider (or /setup) to add a provider, API key, or custom model.`. Note: the redraw clears earlier `/help`/`/hotkeys` output from scrollback (**F-STORY-020-004**).
   - **Geometry audit:** Clean (`issues: []`).

6. **Step 7–8 — Custom `keybindings.json` + `/reload` + `/hotkeys` ([step-7.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-7.txt), [step-8.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-8.txt))**
   - **Visual inspection:** Writing `keybindings.json` (`tui.editor.deleteToLineStart: "ctrl+alt+u"`) and running `/reload` immediately prints `Reloaded keybindings, extensions, skills, prompts, themes, and context files`, and re-running `/hotkeys` immediately reflects `Ctrl+Option+U  Delete to start of line` (`step-8.txt` line 8) without restarting.
   - **Edge case failures (deep verify):**
     - Placing legacy Pi key name `"selectUp": "ctrl+k"` in `keybindings.json` and running `/reload` did **not** auto-migrate the file on disk to `"tui.select.up"` (**F-STORY-020-002**).
     - Corrupting `models.json` (`{ broken json`) and running `/reload` ([step-11-corrupt-reload.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-11-corrupt-reload.txt)) printed only `Reloaded keybindings, extensions, skills, prompts, themes, and context files` with **no** `models.json error: ...` warning (**F-STORY-020-001**). (Similarly, in our Batch 1 test, omitting `cost.cacheRead`/`cacheWrite` in `models.json` silently failed to load the provider with no warning.)

7. **Step 9 — `/debug` Snapshot ([step-9.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-9.txt))**
   - **Data verification:** `<TYPO_AGENT_DIR>/pi-debug.log` created cleanly (5,898 bytes) containing timestamp header, `Terminal:`, `Total lines:`, `=== All rendered lines with visible widths ===`, and `=== Agent messages (JSONL) ===`.

8. **Step 10 — Phase B: `/foo` and `//foo` With Active Model ([step-10.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-020/screens/step-10.txt))**
   - **Visual inspection:** With `mock-gpt` active, neither `/foo` nor `//foo` is blocked; both fall through cleanly to the mock OpenAI server (`requests_count: 2`, replies rendered cleanly).
   - **Geometry audit:** Clean (`issues: []`).

## Flow Log

- **Actual vs. Ideal steps:** Primary discovery (`/help`, `/?`, `/hotkeys`, `/debug`), custom `keybindings.json` hot-reload, and unknown-command pass-through/guard all matched the ideal path cleanly.
- **Friction / Hesitations:**
  1. Silent failure on invalid/corrupt `models.json` during `/reload` (and startup) is a real trap for users editing custom provider configs by hand.
  2. `/copy` is absent from `/help` quick reference.
