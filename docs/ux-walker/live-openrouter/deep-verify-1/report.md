# Deep Live OpenRouter Verification Report — Fix Wave 2 (Verifier 1)

- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo` (`0.1.0`)
- **Provider / Models:** Live OpenRouter (`openrouter`) with `deepseek/deepseek-chat` and `deepseek/deepseek-v3.2`
- **Terminals Tested:** Kitty keyboard protocol PTY (`120×36`, incremental UTF-8 decoder) AND native `tmux` (`120×36`)
- **Isolation & Security:** Fresh temp `TYPO_AGENT_DIR`, `TYPO_SESSION_DIR`, and working dirs per test; `OPENROUTER_API_KEY` read strictly in Python memory from `/tmp/typo_or_key.txt`, never passed on command lines, and verified 100% absent from all captures and JSON traces. All `tmux` sessions killed on teardown.

---

## PASS / FAIL Summary Table

| # | Fix / Bug ID | Check | Verdict | Summary |
|---|---|---|---|---|
| 1 | `BUG-01` / `BUG-WB-01` / `F-LIVE-C-01` | P0 Live-Streaming Markdown & Thinking Duplication (`tmux` + Kitty PTY, `deepseek-chat` + `deepseek-v3.2 --thinking low`) | **PASS** | **ZERO** duplicated line prefixes, **ZERO** unclosed `**`/`` ` `` stutter, clean fenced code blocks, clean thinking + answer blocks before any redraw in both Kitty PTY and native `tmux`; `geometry_audit()` clean (`issues: []`). |
| 2 | `BUG-02` | P1 Queued Follow-Up (`Alt+Enter`) & Steering (`Enter`) User Prompts in Transcript | **PASS** | Both `FOLLOWUP_MARKER: Summarize in 1 sentence.` and `STEERING_MARKER: Stop and say STEERED_OK.` visibly rendered in transcript cleanly between turns with zero stray indentation. |
| 3 | `BUG-04` | P1 Live Streaming `Working` Spinner Visible During Streaming | **PASS** | `Working` braille spinner (`⠸ Working`, `⠇ Working`, `⠋ Working`) remained visibly rendered above the prompt editor (and above `Follow-up:` banner) after token 1 across both Kitty PTY and native `tmux`. |
| 4 | `F-LIVE-C-02` | P2 `/tree` `[label]` & `[label · timestamp]` Visible on Long Real Replies (>120 chars) | **FAIL** | **Reproduced in BOTH Kitty PTY and native `tmux`.** Typo emits literal `' [0m… [0m'` (space + `[0m`, missing `\x1b`!) inside `/tree` line 5, inflating line width and clipping `[my-label]` to `[m` and `[my-label · 2026-11-29T02:44:18Z]` to `[my-label · 2026-11-29T02:44:` at col 120. |
| 5 | `BUG-06` / `BUG-09` | P2 `/session` Deep Path, `/help` Layout & `Shift+Tab` Status Display | **PARTIAL / FAIL** | `/session` `File:` col-120 `...9pl` bug is **FIXED** when no scrollbar is active, but when scrollbar `│` is active it still overwrites col 120 (`subproject`→`sub│`+`roject`). `/help` renders all 3 sections cleanly (scrolls Welcome Card up naturally on 36-row screen). **`Shift+Tab` (`BUG-09`) STILL FAILS:** repeated presses stack unindented `Thinking level: <lvl>` lines in the transcript (`minimal`, `low`, `medium`, `high`). |
| 6 | `BUG-WB-03` | P2 Code Mode Empty-Output Hint (`--exposure codemode`, `--mode json`) | **PASS** | Bare trailing expression (`const ticket = await tools.mcp__tickets__lookup_ticket({ id: 42 }); ticket;`) returned explicit hint `(No output was printed. Call console.log(...) or return a value from the script to inspect tool results.)`, triggering live DeepSeek retry with `console.log(ticket)` and exact output `TICKET-42: Fix fullscreen canvas` with zero hallucination. |

**Overall Result:** **4 PASS, 1 PARTIAL/FAIL, 1 FAIL** (P0 and both P1s are **100% FIXED**; two P2 items need follow-up fixes).

---

## Detailed Verification Findings

### 1. P0 Live-Streaming Markdown & Thinking Duplication (`BUG-01` / `BUG-WB-01` / `F-LIVE-C-01`) — **PASS**
- **Kitty PTY `120×36` (`deepseek/deepseek-chat`):** [c1a_kitty_after_stream_live.txt](c1a_kitty_after_stream_live.txt)
  - Captured immediately upon turn completion before any redraw.
  - All 4 numbered items with bold terms and inline code rendered cleanly with zero prefix duplication and zero raw unclosed `**` or `` ` `` stutter.
  - Fenced Python block rendered cleanly; `geometry_audit()` returned `issues: []`.
- **Native `tmux` `120×36` (`deepseek/deepseek-chat`):** [c1b_tmux_after_stream_live.txt](c1b_tmux_after_stream_live.txt)
  - Captured immediately via `tmux capture-pane -p` before any redraw.
  - Identically clean 4-item numbered list and 4-line Python block with zero prefix duplication.
- **Live Thinking (`deepseek/deepseek-v3.2 --thinking low`, `"What is 37 * 43?"`):**
  - Kitty PTY: [c1c_v32_kitty_after_stream_live.txt](c1c_v32_kitty_after_stream_live.txt) (`geometry_audit().issues == []`)
  - Native `tmux`: [c1c_v32_tmux_after_stream_live.txt](c1c_v32_tmux_after_stream_live.txt)
  - Both reasoning block and final answer (`37 × 43 = 1591.`) rendered with zero duplicated prefixes.
- **Minor non-blocking observations:**
  - During active streaming on a short transcript (both Kitty PTY [c1a_kitty_stream_mid_08_3.38s.txt](c1a_kitty_stream_mid_08_3.38s.txt) and `tmux` [c1b_tmux_mid_05_2.44s.txt](c1b_tmux_mid_05_2.44s.txt)), the currently streaming partial line sits pinned at row 30 above `Working` while committed lines sit at rows 13–18, leaving a temporary blank gap until completion (at which point it snaps cleanly shut).
  - Indentation inside fenced Python blocks (`def greet(...)` body) is rendered flush-left (existing formatting behavior, unrelated to `BUG-01`).

### 2. P1 Queued Follow-Up & Steering User Prompts Render in Transcript (`BUG-02`) — **PASS**
- **Follow-Up (`Alt+Enter` while streaming):**
  - Mid-stream queued banner captured in [c2_followup_queued_midstream.txt](c2_followup_queued_midstream.txt) (`Follow-up: FOLLOWUP_MARKER: Summarize in 1 sentence.` + `↳ Alt+Up to edit all queued messages`).
  - Post-completion transcript captured in [c2_after_followup_bottom.txt](c2_after_followup_bottom.txt):
    - Line 25: `12. netcat (nc): ...`
    - Line 27: `FOLLOWUP_MARKER: Summarize in 1 sentence.`
    - Line 28–31: Turn 2 one-sentence summary.
  - Zero stray leading indentation (`BUG-05` artifact also gone!) and clean `geometry_audit()` (`issues: []`).
- **Steering (`Enter` while streaming):**
  - Mid-stream capture: [c2_steering_queued_midstream.txt](c2_steering_queued_midstream.txt)
  - Post-completion transcript: [c2_after_steering_bottom.txt](c2_after_steering_bottom.txt) — Line 30 visibly renders `STEERING_MARKER: Stop and say STEERED_OK.` right before Line 31 (`STEERED_OK. ...`).

### 3. P1 Live Streaming `Working` Spinner Visible During Streaming (`BUG-04`) — **PASS**
- Confirmed mid-stream AFTER assistant tokens have already appeared in transcript:
  - Kitty PTY (`deepseek-chat` markdown): 7 consecutive mid-stream snapshots (`c1a_kitty_stream_mid_03_1.45s.txt` through `c1a_kitty_stream_mid_09_3.78s.txt`, e.g. [c1a_kitty_stream_mid_05_2.18s.txt](c1a_kitty_stream_mid_05_2.18s.txt) row 31 `⠸ Working` with tokens visible on rows 13 and 30).
  - Kitty PTY (long 12-item list): [c3_spinner_during_tokens_01.txt](c3_spinner_during_tokens_01.txt) (row 31 `⠸ Working`) and [c2_followup_queued_midstream.txt](c2_followup_queued_midstream.txt) (row 29 `⠇ Working` above `Follow-up:` banner).
  - Native `tmux`: [c1b_tmux_mid_05_2.44s.txt](c1b_tmux_mid_05_2.44s.txt) (row 31 `⠋ Working` while item 1 and item 2 tokens are rendered).
- Spinner disappears cleanly when streaming completes.

### 4. P2 `/tree` `[label]` & `[label · timestamp]` Visible on Long Real Replies (`F-LIVE-C-02`) — **FAIL**
- **Evidence:**
  - Kitty PTY initial run: [c4_02_tree_open.txt](c4_02_tree_open.txt), [c4_04_tree_after_label.txt](c4_04_tree_after_label.txt), [c4_05_tree_after_shift_t.txt](c4_05_tree_after_shift_t.txt)
  - Kitty PTY raw ANSI diagnostic: [c4d_kitty_raw_after_label_repr.txt](c4d_kitty_raw_after_label_repr.txt), [c4d_kitty_raw_after_ts_repr.txt](c4d_kitty_raw_after_ts_repr.txt)
  - Native `tmux` cross-check (same saved session via `--continue`): [c4d_tmux_tree_with_label.txt](c4d_tmux_tree_with_label.txt), [c4d_tmux_tree_with_ts.txt](c4d_tmux_tree_with_ts.txt)
- **Exact Rendered Line 5 (120 cols, identical in Kitty PTY and `tmux`):**
  - After Kitty `Shift+L` (`\x1b[108;2:1u`) + `my-label` + Enter:
    ```text
    › assistant: TCP congestion control dynamically adjusts the rate of data transmission to prevent network con [0m… [0m [m
    ```
  - After Kitty `Shift+T` (`\x1b[116;2:1u`):
    ```text
    › assistant: TCP congestion control dynamically adjusts the rate of data transmis [0m… [0m [my-label · 2026-11-29T02:44:
    ```
- **Root Cause Smoking Gun (Raw PTY Bytes):**
  In [c4d_kitty_raw_after_label_repr.txt](c4d_kitty_raw_after_label_repr.txt) and [c4d_kitty_raw_after_ts_repr.txt](c4d_kitty_raw_after_ts_repr.txt), Typo literally emits `' [0m… [0m'` (ASCII space `0x20` followed by `[0m`, **no `\x1b`**!). Something in `/tree`'s node formatter calls `truncate_to_width` (which inserts `\x1b[0m…\x1b[0m`) and then passes the result through a control-character sanitizer that replaces `\x1b` with `' '`! Those 9 leaked visible characters (` [0m… [0m`) break the reserved suffix budget and cause the outer 120-column truncation to chop `[my-label]` down to `[m` and chop `[my-label · 2026-11-29T02:44:18Z]` right off column 120!

### 5. P2 `/session`, `/help` & `Shift+Tab` Clean Fullscreen Layout (`BUG-06`, `BUG-09`) — **PARTIAL / FAIL**
- **`/session` with deeply nested 188-char `--session-dir` (`BUG-06`):**
  - **Without scrollbar** ([c5d_02_clean_session_no_scroll.txt](c5d_02_clean_session_no_scroll.txt)): `File:` wraps cleanly across 3 lines with **ZERO col-120 overwrite** (`...9pl` bug is fixed; full path `nested-sub` + `project-beta-layer/.../83ce-8` + `09a7f15e589.jsonl` is 100% intact).
  - **With scrollbar active** (after `/help` overflows the 31-row viewport, [c5_04_session_deep_path.txt](c5_04_session_deep_path.txt)): the col-120 scrollbar `│` still overwrites the 120th character of full-width wrapped `File:` lines (`nested-sub│` + `roject-beta-layer` loses `p`; `a9f9-b│` + `769c4c22b6.jsonl` loses `5` — remaining `BUG-WB-02` scrollbar width issue).
- **`/help` layout:**
  - Clean `--offline` startup + `/help` ([c5d_03_clean_help.txt](c5d_03_clean_help.txt)): all 3 sections (`Quick Start & Appearance`, `Session & Navigation`, `Shortcuts & Utilities`) render cleanly with zero text corruption.
  - Because Welcome Card (9 rows) + `/help` (27 rows) = 36 rows > 31 transcript viewport rows at `120×36`, `/help` scrolls rows 1–7 of the Welcome Card above the viewport (leaving only `╰───╯` on row 1). Pressing `PageUp` ([c5_03_help_pageup.txt](c5_03_help_pageup.txt)) shows the complete Welcome Card intact (aside from scrollbar `┃` overwriting col-120 border `╮│╯`).
  - Note: On a non-`--offline` fresh `TYPO_AGENT_DIR`, startup auto-downloads `ripgrep`/`fd` and prints status lines at rows 33–35 ([c5_01_startup.txt](c5_01_startup.txt)), momentarily shifting the Welcome Card top row off-screen until the next command.
- **`Shift+Tab` on `deepseek/deepseek-v3.2` (`BUG-09`) — FAIL:**
  - Pressing `Shift+Tab` 4 times ([c5_05_shifttab_1.txt](c5_05_shifttab_1.txt) through [c5_05_shifttab_4.txt](c5_05_shifttab_4.txt)) correctly cycles the footer (`thinking off` → `minimal` → `low` → `medium` → `high`), **but still stacks unindented `Thinking level: <lvl>` lines** in the transcript (rows 28–31 of [c5_05_shifttab_4.txt](c5_05_shifttab_4.txt)):
    ```text
    Thinking level: minimal
    Thinking level: low
    Thinking level: medium
    Thinking level: high
    ```

### 6. P2 Code Mode Empty-Output Hint (`BUG-WB-03`) — **PASS**
- Local stdio MCP server `tickets` (`lookup_ticket(id)` → `"TICKET-42: Fix fullscreen canvas"`) configured via `typo mcp add tickets --exposure codemode` and confirmed `connected` via `typo mcp list --json` ([c6_01_mcp_add.txt](c6_01_mcp_add.txt), [c6_02_mcp_list.txt](c6_02_mcp_list.txt)).
- **Live OpenRouter `deepseek/deepseek-chat` `--mode json` trace** ([c6_06_bare_expr_retry_json_events.txt](c6_06_bare_expr_retry_json_events.txt), [part3_bare_results.json](part3_bare_results.json)):
  1. Call 1 (`codemode`): `const ticket = await tools.mcp__tickets__lookup_ticket({ id: 42 }); ticket;`
  2. Internal MCP call succeeded (`TICKET-42: Fix fullscreen canvas`), and Code Mode returned:
     ```text
     Script completed
     Wall time 0.1 seconds
     Output:
     (No output was printed. Call console.log(...) or return a value from the script to inspect tool results.)
     ```
  3. DeepSeek immediately followed the hint and made Call 2 (`codemode`): `const ticket = await tools.mcp__tickets__lookup_ticket({ id: 42 }); console.log(ticket);`
  4. Code Mode returned `{"content":[{"type":"text","text":"TICKET-42: Fix fullscreen canvas"}],"isError":false}`, and DeepSeek replied verbatim with `TICKET-42: Fix fullscreen canvas` (**zero hallucination**).
- **Minor UX observation from unguided natural run** ([c6_03_natural_json_events.txt](c6_03_natural_json_events.txt)):
  - Without prompting, DeepSeek still tried `tools.mcp__tickets.lookup_ticket` first (recovering via QuickJS's `Did you mean tools.mcp__tickets__lookup_ticket?`), and then called `return text(ticket.text)` which printed `undefined` because MCP `CallToolResult` nests text under `ticket.content[0].text`.
