# Walk Report: STORY-016 (`TMP-03-3`) — Autocomplete Menus: `/`, Arguments, `@` Mentions & `Tab` Paths

- **Status:** `fail`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Environment:** `100x30` Kitty-protocol PTY in a temp git workspace containing `.gitignore` (`target/`), `src/main.rs`, `src/lib.rs`, `docs/design notes.md`, and `target/ignored.txt`; `MockOpenAIServer` with reasoning model `mock-gpt` and non-reasoning model `mock-fast`.

## Step-by-Step Audit

1. **Step 1 — `/` Slash Popup ([step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-1.txt))**
   - **Visual inspection:** Typing `/` opens a clean 5-row completion popup directly below the editor showing `settings`, `provider`, `setup`, `theme`, `help` with aligned descriptions; `/debug` is properly excluded.
   - **Geometry audit:** Clean (`issues: []`).

2. **Step 2 — `Down` + `Esc` Dismiss ([step-2.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-2.txt))**
   - **Visual inspection:** `Esc` cleanly closes the popup while leaving `/` intact in the editor (does not clear the draft or trigger double-Esc overlay).
   - **Geometry audit:** Clean (`issues: []`).

3. **Step 3 — `/th` Fuzzy Filter ([step-3.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-3.txt))**
   - **Visual inspection:** Fuzzy-filters to `theme`, `thinking`, plus matching skill (`skill:instabox-snapshots [u]`).
   - **Geometry audit:** Clean (`issues: []`).

4. **Step 4 — `Tab` Accepts `/theme ` ([step-4.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-4.txt), [step-4b-direct-theme-space.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-4b-direct-theme-space.txt), [step-4c-theme-no-popup.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-4c-theme-no-popup.txt))**
   - **Visual inspection:** Pressing `Tab` on `/th` inserts `/theme ` into the editor **but fails to automatically open the theme argument popup** (`step-4.txt`), even though typing `/theme ` directly opens the full 5-theme list (`obsidian`, `ember`, `nord`, `paper`, `system` in `step-4b-direct-theme-space.txt`) (**F-STORY-016-001**). Additionally, when filtering `/theme no` (`step-4c-theme-no-popup.txt`), `nord` ranks first but unrelated themes (`system`, `paper`, `obsidian`) remain listed below it (**F-STORY-016-003**).
   - **Geometry audit:** Clean (`issues: []`).

5. **Step 5 — `/theme nord` Submission ([step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-5.txt))**
   - **Visual inspection:** Pressing `Enter` applies the `nord` theme (`Theme: nord` updates in the Welcome Card), **but the editor box and 2-line footer shift upward by 4 rows leaving rows 27–30 blank at the bottom of the screen**, and no `Theme: nord` confirmation message appears (**F-STORY-016-002**).
   - **Geometry audit:** `issues: []` (checker does not flag bottom dead rows, caught visually: 4 blank rows below footer).

6. **Step 6–7 — `/thinking ` Argument Completion & Selection ([step-6.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-6.txt), [step-7.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-7.txt))**
   - **Visual inspection:** Typing `/thinking ` lists `off`, `minimal`, `low`, `medium`, `high` cleanly; selecting `high` prints `Thinking level: high` and updates Footer Line 2 to `mock-gpt • high`. Verified separately on non-reasoning `mock-fast`: `/thinking ` shows zero invalid suggestions.

7. **Step 8–9 — `@` Workspace File Mention & Auto-Quoting ([step-8.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-8.txt), [step-9.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-9.txt))**
   - **Visual inspection:** `Review @des` shows `design notes.md  docs/design notes.md` and omits gitignored `target/ignored.txt`. Pressing `Tab` inserts `@"docs/design notes.md"` with automatic quoting around the space.
   - **Geometry audit:** Clean (`issues: []`).

8. **Step 10–12 — Explicit `Tab` Path Completion & Edge Cases ([step-10.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-10.txt), [step-11.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-11.txt), [step-12.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-016/screens/step-12.txt))**
   - **Visual inspection:** `./src/m` + `Tab` auto-applies `./src/main.rs` in one keystroke; submitting sends `Review @"docs/design notes.md"  alongside ./src/main.rs` to the mock server; `./src/` + `Tab` opens multi-match popup (`lib.rs`, `main.rs`); `@ignored` respects `.gitignore`; `/foo/bar` suppresses slash completion.
   - **Geometry audit:** Clean (`issues: []`).

## Flow Log

- **Actual vs. Ideal steps:** `@` mentions, explicit `Tab` paths, and `/thinking ` matched the ideal path cleanly. `/th` + `Tab` required typing characters blindly before argument suggestions appeared.
- **Friction / Hesitations:**
  1. Tab-completing `/th` → `/theme ` left no argument popup visible until typing `no`.
  2. Submitting `/theme nord` visually dislodged the bottom-anchored editor/footer by 4 rows and omitted a confirmation status line.
