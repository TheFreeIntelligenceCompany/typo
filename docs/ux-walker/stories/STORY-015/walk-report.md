# Walk Report: STORY-015 (`TMP-03-2`) — Multi-Line Editing, Word/Line Navigation, Kill Ring, Undo & Bracketed Paste

- **Status:** `fail`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Environment:** `100x30` Kitty-protocol PTY, isolated `TYPO_AGENT_DIR` + `TYPO_SKIP_ONBOARDING=1`, `MockOpenAIServer` recording submitted request bodies.

## Step-by-Step Audit

1. **Step 1 — Multi-Line Composition (`Shift+Enter` + `Ctrl+J`) ([step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-1.txt), [step-1b-clean.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-1b-clean.txt))**
   - **Visual inspection:** On immediate launch (`step-1.txt`), background `fd not found. Downloading...` / `ripgrep not found. Downloading...` raw stdout output overwrote rows 28–29 during initial typing (**F-STORY-015-002**). Once startup settles (`step-1b-clean.txt`), `Shift+Enter` and `Ctrl+J` cleanly build a 3-line draft (`Refactor the parser module:` / `- preserve existing error variants` / `temporary draft note keep this tail`) inside the bordered editor without submitting prematurely.
   - **Geometry audit:** Clean (`issues: []`) on `step-1b-clean.txt`.

2. **Step 2 — Word Navigation & Kill to Line End (`Ctrl+A`, `Alt+Right` x2, `Ctrl+K`) ([step-2b-clean.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-2b-clean.txt))**
   - **Visual inspection:** Cursor moves to line 3 start, steps forward two words past `temporary draft`, and `Ctrl+K` kills ` note keep this tail`, leaving `temporary draft`.
   - **Geometry audit:** Clean (`issues: []`).

3. **Step 3–4b — `Ctrl+E`, `Alt+Left`, `Ctrl+U`, `Ctrl+Y` (Yank) & `Alt+Y` (Yank-Pop) ([step-4b.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-4b.txt))**
   - **Visual inspection:** `Ctrl+U` kills `temporary ` leaving `draft`; `Ctrl+Y` yanks `temporary ` back; `Alt+Y` cycles the kill ring back to the earlier kill (` note keep this tail`), producing ` note keep this taildraft` cleanly.
   - **Geometry audit:** Welcome Card intact (note: transient `\ufffd` in `step-3..5` is a UTF-8 split across PTY read chunks in `AnsiScreen`, not a Typo bug).

4. **Step 5 — `Ctrl+-` Multi-Step Undo ([step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-5.txt))**
   - **Visual inspection:** Pressing `Ctrl+-` twice cleanly reverts the yank-pop and yank back to `draft` while keeping lines 1–2 intact.

5. **Step 6–7 — Bracketed Paste Collapsing, Atomic Backspace & Literal `[paste #99]` ([step-6.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-6.txt), [step-7.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-7.txt))**
   - **Visual inspection:** Pasting a 12-line stack trace collapses inline to `[paste #1 +12 lines]` (note: `+12` shows total line count rather than `+11` additional lines — **F-STORY-015-003**). Pasting a 1,200-char single-line string collapses to `[paste #2 1200 chars]`. `Left`/`Right` traverse the paste marker cleanly, a single `Backspace` deletes `[paste #2 1200 chars]` atomically, and typing literal `[paste #99]` renders cleanly beside `[paste #1 +12 lines]`.
   - **Geometry audit:** Clean (`issues: []`).

6. **Step 8 — Submission & Paste Expansion ([step-8.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-8.txt))**
   - **Visual inspection:** Pressing `Enter` expands `[paste #1 +12 lines]` into all 12 stack trace lines (`at frame_0: src/parser.rs:100` .. `at frame_11: src/parser.rs:111`), preserves literal `[paste #99]` verbatim, and sends the fully expanded payload to the mock OpenAI server.
   - **Geometry audit:** Transcript naturally scrolls Welcome Card top rows as the 15-line prompt fills the viewport (expected).

7. **Step 9 — Backslash Newline (`\` + `Enter`) ([step-9.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-9.txt))**
   - **Visual inspection:** Typing `backslash_line1\` + `Enter` + `backslash_line2` inserts a newline without submitting (`requests == 1`).

8. **Step 10 — `Ctrl+G` External Editor Failure ([step-10.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-015/screens/step-10.txt))**
   - **Visual inspection:** With `EDITOR=/nonexistent/editor/binary`, Typo displays `External editor failed: No such file or directory (os error 2)` and preserves the draft `keep_my_draft_intact`. **However**, returning from the failed `Ctrl+G` spawn collapses the entire fullscreen layout into rows 1–8 (leaving rows 9–30 blank), corrupts row 2 (`instabox-move-repo, insx`), and leaves Kitty keyboard protocol popped (`kitty_popped: true`) (**F-STORY-015-001**).
   - **Geometry audit:** `kitty_popped: true` while still in-session; layout collapsed to top 8 rows.

## Flow Log

- **Actual vs. Ideal steps:** All multi-line editing, kill-ring (`Ctrl+K`/`Ctrl+U`/`Ctrl+Y`/`Alt+Y`), undo (`Ctrl+-`), and bracketed paste flows worked in the exact ideal keystroke count.
- **Friction / Hesitations:**
  1. Failed `Ctrl+G` external editor spawn breaks fullscreen bottom-anchoring and pops Kitty keyboard mode without restoring it.
  2. Immediate post-launch typing collides with raw stdout download notices when `rg`/`fd` are missing.
