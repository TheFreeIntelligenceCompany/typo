# Walk Report: STORY-014 (`TMP-03-1`) — Core Interactive Turn, Footer Telemetry, `/copy` & Clean Exit Paths

- **Status:** `fail`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Environment:** `100x30` (plus `60x24` narrow check) Kitty-protocol PTY, isolated `TYPO_AGENT_DIR` + `TYPO_SKIP_ONBOARDING=1`, local `MockOpenAIServer` with priced `mock-gpt` (`contextWindow: 128000`, `input: 3.0`, `output: 15.0`), fake `pbcopy` on `PATH` to verify clipboard writes non-destructively.

## Step-by-Step Audit

1. **Step 1 — Initial Launch ([step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-1.txt))**
   - **Visual inspection:** Fullscreen alternate screen (`\x1b[?1049h`) and Kitty protocol (`\x1b[>u`) activated cleanly; Welcome Card displays `Directory:`, `Model: ● mock/mock-gpt`, `Theme: obsidian (run /theme to change)` with intact rounded borders. However, on a clean `TYPO_AGENT_DIR`, background messages `ripgrep not found. Downloading...` and `fd not found. Downloading...` print raw to stdout on rows 28–29, overwriting the prompt editor frame and 2-line footer until user input forces a redraw (**F-STORY-014-001**).
   - **Geometry audit:** Clean on Welcome Card (`issues: []`), `alt_screen: true`, `kitty_pushed: true`.

2. **Step 2 — `/copy` Before Any Assistant Turn ([step-2.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-2.txt))**
   - **Visual inspection:** Displays `No agent messages to copy yet.` without crashing or writing to the clipboard. However, the transient command frame pushes the top of the Welcome Card off-screen despite 10 blank rows between `[Skills]` and the command box (**F-STORY-014-004**).
   - **Geometry audit:** `Unmatched box borders: top=[], bot=[4]`.

3. **Step 3 — Live Streaming Turn & Footer Telemetry ([step-3.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-3.txt))**
   - **Visual inspection:** User prompt and streamed two-bullet assistant reply render cleanly above the bordered editor. Footer Line 1 shows `<ws> (main)`; Footer Line 2 updates accurately to `↑1.2k ↓400 $0.010 1.2%/128k (auto)` on the left and `mock-gpt • medium` on the right (note: omits `(<provider>)` prefix at 100 cols — **F-STORY-014-005**).
   - **Geometry audit:** Clean (`issues: []`).

4. **Step 4 — `/copy` After Assistant Turn ([step-4.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-4.txt))**
   - **Visual inspection:** Prints `Copied last agent message to clipboard` and writes the exact assistant markdown reply to `pbcopy`. Same transient top-border scroll push as Step 2 (**F-STORY-014-004**).
   - **Geometry audit:** `Unmatched box borders: top=[], bot=[4]`.

5. **Step 5 — `Ctrl+X` Copy Shortcut ([step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-5.txt))**
   - **Visual inspection:** `Ctrl+X` with no selection invokes the same clipboard copy handler and writes the exact assistant message to `pbcopy`.
   - **Geometry audit:** `Unmatched box borders: top=[], bot=[3]`.

6. **Step 6 — Narrow Terminal Resize `60x24` ([step-6.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-6.txt))**
   - **Visual inspection:** Footer Line 1 truncates the long path with `...` cleanly without wrapping; Footer Line 2 fits `↑1.2k ↓400 $0.010 1.2%/128k (auto)         mock-gpt • medium` on a single row with zero right-edge clipping.
   - **Geometry audit:** Clean (`issues: []`).

7. **Step 7 — `/exit` Clean Shutdown ([step-7.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-7.txt))**
   - **Result:** Exits with code `0`, restores primary screen (`\x1b[?1049l`), pops Kitty keyboard protocol (`\x1b[<u`), and prints `To resume this session: typo --session '<path>.jsonl'` pointing to the persisted session JSONL file.

8. **Step 8 — Alternate Exit Paths & Edge Cases ([step-8.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-014/screens/step-8.txt))**
   - `/quit`, `/q`, empty `Ctrl+D`, and fast double-`Ctrl+C` (120 ms) all exit cleanly (`code 0`, `\x1b[?1049l`, `\x1b[<u`) and print `To resume this session:` after a turn (and suppress it on `--no-session` or 0-turn sessions).
   - Non-empty `Ctrl+D` deletes the character forward under the cursor (`abc` → `bc`) without exiting.
   - Single `Ctrl+C` on a non-empty draft clears the draft without exiting; slow double `Ctrl+C` (750 ms apart) does not exit.
   - **Defect 1 (F-STORY-014-003):** Pressing `Ctrl+C` once on an empty editor displays **no** visual hint (`Press Ctrl+C again to exit`) anywhere on screen (`step-8.txt`).
   - **Defect 2 (F-STORY-014-002):** Clearing a non-empty draft with `Ctrl+C` arms the 500 ms double-`Ctrl+C` exit timer, so pressing `Ctrl+C` again 250 ms later on the newly emptied editor **immediately exits Typo** instead of treating it as the first empty press.

## Flow Log

- **Actual vs. Ideal steps:** Core happy path (prompt → stream → `/copy` → `/exit`) matched the ideal 4-step path once startup finished.
- **Friction / Hesitations:**
  1. Startup stdout clobber from `ripgrep`/`fd` download notices briefly obscures the prompt editor and footer on fresh setups.
  2. Single `Ctrl+C` on an empty editor provides no hint, and a rapid double-tap starting from a non-empty draft exits unexpectedly.
