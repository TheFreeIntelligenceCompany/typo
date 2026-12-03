# Walk Report — STORY-027 (`TMP-05-1`)

- **Story:** Filtering, Cycling, and Persisting Core Preferences in `/settings` Across Restarts
- **Topic:** `05-settings-trust-and-configuration`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Mode:** Kitty-protocol PTY (`120x36`, isolated `TYPO_AGENT_DIR`, `MockOpenAIServer`)
- **Overall Result:** **PASS (with 4 findings: 2 medium, 2 low)**

## Step-by-Step Screen Audit

1. **Initial Startup (`screens/step-01.txt`)** — Welcome Card renders cleanly with `typo 0.1.0`, `mock/mock-model`, `obsidian` theme, `[Context] AGENTS.md`, and `[Skills]` list; editor padding is `0`.
   - `geometry_audit()`: **clean** (`issues: []`). Visual note: `[Skills]` wraps onto column 0 instead of preserving its 2-space indent.
2. **Open `/settings` (`screens/step-02.txt`)** — Searchable **Settings** menu opens with `Search:`, `>` cursor on `Auto-compact    true`, description below the list, and footer `↑↓ select   Enter change   Esc cancel`.
   - `geometry_audit()`: **clean** (`issues: []`). Visual note: footer says `Esc cancel` even though changes save immediately and `Esc` closes without reverting.
3. **Space Toggle on Empty Query (`screens/step-03a.txt`, `screens/step-03b.txt`)** — Pressing `Space` with empty search query cycles `Auto-compact` `true` → `false` and writes `"compaction": {"enabled": false}` to `settings.json`; pressing `Space` again restores `true`.
   - `geometry_audit()`: **clean**.
4. **Filter `editor padding` (`screens/step-04.txt`, `screens/step-05.txt`)** — Typing `editor padding` inserts a literal space into `Search:` rather than toggling; `Editor padding    0` filters to top with description `Horizontal padding for input editor (0-3)`. Pressing `Enter` twice cycles `0` → `1` → `2`.
   - `geometry_audit()`: **clean**.
5. **Cycle `quiet`, `double`, `hide` (`screens/step-06a.txt`, `screens/step-06b.txt`, `screens/step-07.txt`, `screens/step-08.txt`)** — `Ctrl+U` clears query reliably; `Quiet startup` cycles `false` → `true` → `header`, `Double-escape action` cycles `tree` → `fork`, `Hide thinking` toggles `false` → `true`.
   - `geometry_audit()`: **clean**.
6. **Empty Filter Edge Case (`screens/step-09.txt`)** — Typing `zzzzz` displays `No matching settings`; `Enter`/`Up`/`Down` do not crash or mutate `settings.json`.
   - `geometry_audit()`: **clean**.
7. **Close `/settings` & Verify `settings.json` (`screens/step-10.txt`)** — Returns cleanly to prompt. Verified `settings.json` contains exact types: `"editorPaddingX": 2`, `"quietStartup": "header"`, `"doubleEscapeAction": "fork"`, `"hideThinkingBlock": true`. Typed text check confirmed 2-space horizontal inset (`'  HELLO_PAD...'`).
   - `geometry_audit()`: **clean**.
8. **Double-`Esc` on Empty Editor (`screens/step-11.txt`)** — Pressing `Esc` twice quickly invokes `/fork` and prints `No messages to fork from` at row 29 (below 21 blank rows).
   - `geometry_audit()`: **clean** (visually shows a 21-row empty gap between Welcome Card and the notice).
9. **Thinking Block Hidden + `Ctrl+T` Toggle (`screens/step-12.txt`, `screens/step-13a.txt`, `screens/step-13b.txt`)** — Sending `THINK_TEST` renders `Thinking...` placeholder (hiding `Let me think step by step.`) and `Final reasoned answer.`, but appends below the 21-row gap and pushes the top of the Welcome Card off-screen. Pressing `Ctrl+T` reveals `Let me think step by step.`, persists `"hideThinkingBlock": false`, and snaps the transcript back under the Welcome Card; second `Ctrl+T` re-hides thinking and persists `true`. However, `Thinking blocks: visible`/`hidden` is emitted before the fullscreen clear/redraw and is never visible on screen (`CTRL_T_IN_RAW: True, IN_SCREEN: False`).
   - `geometry_audit()`: `step-12.txt` flagged **`Unmatched box borders: top=[], bot=[3]`**; `step-13a/b.txt` **clean**.
10. **Double-`Esc` With Messages (`screens/step-13c.txt`)** — Opens `Fork from Message` picker listing `› THINK_TEST` (`Message 1 of 1`).
    - `geometry_audit()`: **clean**.
11. **Post-Restart with `quietStartup: "header"` (`screens/step-14.txt`, `screens/step-15a.txt`, `screens/step-15b.txt`)** — Welcome Card renders while `[Context]`/`[Skills]` are suppressed; `/settings` displays all four persisted values (`2`, `header`, `fork`, `true`).
    - `geometry_audit()`: **clean**.
12. **Alternate Paths (`screens/step-16.txt`, `screens/step-17.txt`, `screens/step-18a.txt`, `screens/step-18b.txt`)**:
    - `quietStartup: true` suppresses both Welcome Card and `[Context]`/`[Skills]` (`step-16.txt`, **clean**).
    - `typo --verbose` overrides `quietStartup: true` without mutating `settings.json` (`step-17.txt`), displaying full paths for `[Context]` and `[Skills]`; long synced skill paths wrap to column 0 and scroll the top of the Welcome Card off-screen (`Unmatched box borders: top=[], bot=[3]`).
    - `doubleEscapeAction: "none"` makes double-`Esc` a silent no-op.
    - Toggling `TUI mode` to `regular` live-switches out of alt screen and prints `TUI mode: regular` (`step-18b.txt`, **clean**).

## Flow Log

- **Steps specified vs. actual:** Matched ideal path (14 steps + 4 alternate/edge checks) with zero retries or dead ends.
- **Hesitations / Friction:**
  - `Esc cancel` footer wording made it momentarily unclear whether pressing `Esc` would discard the four changes just made (it saves immediately and exits).
  - Pressing `Ctrl+T` gave no status toast/notice in fullscreen mode because the status text was wiped by the redraw.
- **Cross-screen notes:** `[Skills]` column-0 wrap appears on every startup screen with multiple skills.
