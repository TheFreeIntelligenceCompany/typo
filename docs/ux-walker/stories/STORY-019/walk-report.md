# Walk Report: STORY-019 (`TMP-03-6`) — Fullscreen Viewport Navigation, Transcript Search & Output/Thinking Toggles

- **Status:** `fail`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Environment:** `80x24` (plus `80x34` verification for multi-line `read` tool collapse/expand) Kitty-protocol PTY, isolated `TYPO_AGENT_DIR` + `TYPO_SKIP_ONBOARDING=1`, `MockOpenAIServer` generating 4 multi-line turns including a `THINK_TEST` reasoning block, a `read` tool call on a 35-line file (`big.txt`), and `needle phrase across wrap boundary` wrapped across column 80.

## Step-by-Step Audit

1. **Step 1–5 — Fullscreen Scroll (`PageUp`, `PageDown`, `Home`, `End`) ([step-1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-1.txt), [step-2.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-2.txt), [step-4.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-4.txt), [step-5.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-5.txt))**
   - **Visual inspection:** `PageUp` scrolls upward, detaches auto-follow, renders the transient right-edge scrollbar (`┃`/`│`) and `↓ Jump to latest message · End` pill; `PageDown` scrolls back down; `Home` jumps cleanly to the Welcome Card at row 1; `End` snaps back to Turn 4. Minor visual overlap: at `Home` (`step-4.txt`), the 1-col scrollbar overwrites the Welcome Card's right corners (`╮`/`╯`), and the floating jump pill overlays transcript text without a border (**F-STORY-019-003**).
   - **Geometry audit:** Clean (`issues: []`) across Steps 1–5.

2. **Step 6 — Prompt-to-Prompt Jump (`Ctrl+Up` x2, `Ctrl+Down`) ([step-6.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-6.txt))**
   - **Visual inspection:** Both `Ctrl+Up` presses and `Ctrl+Down` move between user prompt anchors cleanly.
   - **Geometry audit:** Clean (`issues: []`).

3. **Step 7–9 — Transcript Search (`Ctrl+Shift+F`, `Enter`, `Shift+Enter`, `No matches`, `Esc`) ([step-7.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-7.txt), [step-8.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-8.txt), [step-9.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-9.txt))**
   - **Visual inspection:** `Ctrl+Shift+F` opens a crisp bordered floating search overlay (`↑ Shift+Enter · ↓ Enter`). Querying `NEEDLE   PHRASE` (mixed case + extra spaces) matches all 4 occurrences including the one wrapped across rows 7–8 (`needle phrase` / `across wrap boundary here.`), displaying `4/4` → `Enter` wraps to `1/4` and scrolls the wrapped match right into view (`step-8.txt`), `Shift+Enter` steps back cleanly. Absent query `zzz_no_such_match_xyz` shows `No matches` (`step-9.txt`), and `Esc` dismisses the overlay and restores editor focus.
   - **Geometry audit:** Clean (`issues: []`).

4. **Step 10–11 — Tool Output Expansion Toggle (`Ctrl+O`) ([step-10.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-10.txt), [step-10c-read-collapsed.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-10c-read-collapsed.txt), [step-10d-read-expanded.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-10d-read-expanded.txt))**
   - **Visual inspection:** With a real `read` tool call on 35-line `big.txt`, default collapsed view shows lines 1–10 + `... (26 more lines)` (`step-10c`); pressing `Ctrl+O` expands all 35 lines (`BIGLINE_01..35` in `step-10d`), and pressing `Ctrl+O` again re-collapses cleanly. (Note: `ls` is not a built-in tool name in Typo; `read` is.) **However**, although Typo emits `Tool output: expanded` / `Tool output: collapsed` in the raw stream, the immediate fullscreen transcript redraw wipes the notice before the user can see it (**F-STORY-019-001**).
   - **Geometry audit:** Clean (`issues: []`).

5. **Step 12–13 — Thinking Block Toggle (`Ctrl+T`) & `settings.json` Persistence ([step-12.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-12.txt), [step-12b-ctrl-t-hidden.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-12b-ctrl-t-hidden.txt), [step-13b-ctrl-t-visible.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/stories/STORY-019/screens/step-13b-ctrl-t-visible.txt))**
   - **Visual inspection:** `Ctrl+T` hides the reasoning text (`SECRET_THOUGHT_XYZ` → `Thinking...` in `step-12b`) and persists `"hideThinkingBlock": true` in `settings.json`; pressing `Ctrl+T` again restores the reasoning text (`step-13b`) and updates `"hideThinkingBlock": false`. **Two defects:**
     1. Just like `Ctrl+O`, the `Thinking blocks: hidden` / `Thinking blocks: visible` confirmation notice is wiped immediately by the fullscreen redraw (**F-STORY-019-001**).
     2. Pressing `Ctrl+T` while scrolled up at `Home` (inspecting Turn 1's thinking block in `step-12.txt`) **snaps the viewport all the way back to the bottom of the transcript**, losing the user's scroll position (**F-STORY-019-002**).
   - **Geometry audit:** Clean (`issues: []`).

## Flow Log

- **Actual vs. Ideal steps:** Viewport scroll, prompt jumps, and wrapped transcript search worked on the first try with zero friction.
- **Friction / Hesitations:**
  1. Pressing `Ctrl+T` while scrolled up snaps to the bottom of the transcript, requiring extra `Home`/`PageUp` steps just to see whether the thinking block actually toggled.
  2. Both `Ctrl+O` and `Ctrl+T` wipe their own status confirmation on redraw, giving zero feedback when no tool/thinking block is currently in the viewport.
