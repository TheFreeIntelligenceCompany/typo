# Live OpenRouter UX Walker C Report

- **Provider / Model:** `openrouter` / `deepseek/deepseek-chat` (LIVE API calls)
- **Driver:** `PtySession(protocol="kitty", cols=120, rows=36)` (+ native `tmux` verification for streaming bug)
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Captures:** `docs/ux-walker/live-openrouter/walker-c/` (all captures scrubbed; zero API key leakage)

---

## Executive Summary Table

| Journey | Stories | Status | Verified Prior Fixes | Real-LLM Bugs / UX Issues Observed |
| :--- | :--- | :--- | :--- | :--- |
| **1. Multi-Turn + `/name` + `/session` + `/fork`** | `STORY-021`, `STORY-024` | **PASS** | `F-STORY-024-01` (zero zombie turns after `/fork`) | `F-LIVE-C-04` (Low): `/session` `File:` path clips UUID/extension at col 120 |
| **2. `/tree` (Kitty `Shift+L`/`Shift+T`) + Live Branch `Summarize`** | `STORY-023` | **PASS w/ Issues** | `F-STORY-023-01` (Kitty `Shift+L` & `Shift+T` work) | `F-LIVE-C-01` (**High**): live-streaming `**bold**` markdown duplicates line prefixes (verified in native `tmux`); `F-LIVE-C-02` (**Medium**): `/tree` `[label]` & `[label · timestamp]` clipped off right edge of long real-LLM assistant rows |
| **3. `/compact` With Custom Instructions** | `STORY-025` | **PASS w/ Issues** | — | `F-LIVE-C-01` (**High**): streaming `**bold**` duplication recurred on follow-up; `F-LIVE-C-03` (Low): 4-turn ~6k-token session refused with `Nothing to compact (session too small)` (succeeded cleanly at 31.9k tokens) |
| **4. `/resume` (`Ctrl+P`/`Ctrl+D`) + `/export` + `/import`** | `STORY-022`, `STORY-026` | **PASS** | `F-STORY-022-01` (middle-truncated paths), `F-STORY-022-02` (delete confirm `.jsonl` & `?`) | None |

---

## Journey Details

### Journey 1 — Multi-Turn Session + `/name` + `/session` + `/fork` (`STORY-021`, `STORY-024`)
- **Turn 1 (`ORBIT-ALPHA`) & Turn 2 (`NEBULA-BETA`):** Completed cleanly against live DeepSeek (`↑11k ↓43 $0.003 4.4%/128k`).
- **`/name live-orbit`:** Printed `Session name set: live-orbit`, wrote `session_info` to JSONL, and updated footer to `...work • live-orbit` (`j1_04_name.txt`).
- **`/session`:** Displayed real metadata: `Name: live-orbit`, `Messages Total: 5 (User: 2, Assistant: 2, Tools: 0 calls, 0 results)`, `Tokens Input: 11,075, Output: 43, Total: 11,118`, `Cost Total: $0.003` (`j1_05_session.txt`).
- **`/fork` (Turn 2 / `Message 2 of 2`):**
  - Opened `Fork from Message` (`j1_06_fork_menu.txt`), pre-selected `Message 2 of 2`.
  - Created a child JSONL linked via `parentSession`, populated editor draft with Turn 2's text, and showed `Forked to new session` (`j1_07_after_fork_draft.txt`).
  - **Zero zombie turns (`F-STORY-024-01` verified):** Pre-fork Turn 2 user & assistant messages were completely gone from the TUI transcript (`j1_08_after_ctrl_u.txt`).
  - After clearing draft (`Ctrl+U`) and asking `"What codenames do you remember?..."`, DeepSeek replied with **ONLY `ORBIT-ALPHA`** and zero mention of `NEBULA-BETA` (`j1_09_fork_followup.txt`).

### Journey 2 — Real `/tree` Under Kitty Protocol + Real LLM Branch Summarization (`STORY-023`)
- **Turn 1 (PostgreSQL) & Turn 2 (Redis):** Completed cleanly (`j2_01_before_tree.txt`).
- **Kitty CSI-u `Shift+L` (`\x1b[108;2:1u`) (`F-STORY-023-01` verified):** Opened `Label (empty to remove):` (`j2_04_tree_shift_l_prompt.txt`) and persisted `{"type": "label", "targetId": "57b0f903", "label": "pg-choice"}` to JSONL.
- **Kitty CSI-u `Shift+T` (`\x1b[116;2:1u`):** Toggles label timestamps (`[pg-user]` ↔ `[pg-user · 2026-11-29T02:26:21.065Z]`), verified on short `user:` row (`j2_05b_short_node_label.txt` → `j2_06b_short_node_shift_t.txt`).
  - **UX Bug (`F-LIVE-C-02`):** On the longer real assistant reply (`~149` chars), `[pg-choice]` and its timestamp are appended at the end of the line and silently clipped past col 120 (`j2_05_tree_after_label.txt`, `j2_06_tree_shift_t_timestamps.txt`).
- **Live DeepSeek Branch `Summarize`:**
  - Pressing `Enter` on Turn 1's assistant reply opened `Summarize branch?` (`No summary` / `Summarize` / `Summarize with custom prompt`) (`j2_07_branch_action_menu.txt`).
  - Selecting `Summarize` completed cleanly in **5.65s**, wrote a structured `branch_summary` entry to JSONL mentioning Redis caching for session tokens, redrew the fullscreen TUI cleanly with zero layout collapse, and showed `Navigated to selected point` (`j2_09_after_branch_summarize.txt`).
  - Follow-up `"What was discussed on the abandoned branch?"` accurately recalled Redis caching for session tokens and PostgreSQL integration (`j2_10_abandoned_branch_followup.txt`).
  - **High-Severity Bug (`F-LIVE-C-01`):** The streamed follow-up reply rendered severely garbled duplicated bold/list text on screen (see Findings below).

### Journey 3 — Real `/compact` With Custom Instructions (`STORY-025`)
- **Run 3a (4 short turns + 15 dummy log lines, `~6k` tokens / `4.7%/128k`):**
  - `/compact Keep port 8443 and deadline Friday verbatim` returned `Nothing to compact (session too small)` (`j3_02_after_compact.txt`) because total conversation fell below the default `keepRecentTokens` window (`F-LIVE-C-03`).
- **Run 3b (4 turns exceeding `keepRecentTokens` via 2 dummy log files, `31.9k` tokens / `24.9%/128k`):**
  - `/compact Keep port 8443 and deadline Friday verbatim` completed cleanly in **18.48s**, visibly printed **`Compacted 31928 tokens to approximately 15353`** (`j3b_02_after_compact.txt`), and wrote a `compaction` entry to JSONL preserving `port 8443` and `Friday at 17:00 UTC` verbatim (recovering cleanly from an upstream DeepInfra 32k context overflow on Turn 4).
  - Follow-up `"What port and deadline did we agree on?"` accurately recalled both **`8443`** and **`Friday at 17:00 UTC`** from the compacted summary (`j3b_03_compact_followup.txt`, context dropped to `16.7%/128k`).
  - Note: Right after `/compact`, the footer temporarily shows `?/128k (auto)` until the next turn completes, and the follow-up again triggered `F-LIVE-C-01` streaming bold duplication.

### Journey 4 — Real `/resume` + `/export` HTML/JSONL + `/import` (`STORY-022`, `STORY-026`)
- Created two live DeepSeek sessions (`session-one` with `TITAN-1`, `session-two` with `EUROPA-2`) inside a deeply nested session directory.
- **`/resume` + `Ctrl+P` (`F-STORY-022-01` verified):** Middle-truncated paths showed **both** directory prefix and `.jsonl` filename (`j4_02_resume_ctrl_p_paths.txt`):
  ```
  > /var/folders/9p/36kvv42n3nl4p20d9c2v3pym0000gn/T/typo_walkerc_j…30-33-761Z_01a22523-d021-7c59-9743-db8c7e4f45b3.jsonl
  ```
- **`Ctrl+D` delete confirmation (`F-STORY-022-02` verified):** On inactive `session-one`, showed both `.jsonl` filename and `?` (`j4_03_resume_ctrl_d_confirm.txt`):
  ```
  Delete /var/folders/9p/36kvv42n3nl4p20d9c2v3pym0000g…2523-b684-7539-a9c2-42ef1ed25b8a.jsonl? Enter confirm   Esc cancel
  ```
- **`Esc` & `Enter`:** `Esc` cleanly cancelled deletion without removing the JSONL (`j4_04_resume_after_esc.txt`); `Enter` resumed `session-one` cleanly with `Resumed session`, `TITAN-1` visible, footer `• session-one`, and clean fullscreen geometry (`j4_05_after_resume.txt`).
- **`/export out.html` & `/export out.jsonl`:** Both succeeded (`j4_06_export_html.txt`, `j4_07_export_jsonl.txt`). `out.html` (`328,072` bytes) is a valid self-contained HTML viewer with base64-encoded `<script id="session-data">` containing `TITAN-1` and `OK (TITAN-1)`. `out.jsonl` (`20,089` bytes, 7 valid JSONL lines) contains the full session.
- **`/import out.jsonl`:** Presented confirmation dialog (`Import session / Replace current session with out.jsonl? → Yes / No`, `j4_09_import_confirm.txt`), and on `Enter` cleanly switched sessions (`Session imported from: out.jsonl`), restoring `TITAN-1`, `OK (TITAN-1)`, and `• session-one` with fullscreen intact (`j4_10_after_import_confirmed.txt`).

---

## Findings

### 1. `F-LIVE-C-01` (High) — Live-Streaming Markdown Bold (`**...**`) Causes Severe Inline Text Duplication in TUI
- **Where:** `j2_10_abandoned_branch_followup.txt`, `j3_03_compact_followup.txt`, `j3b_03_compact_followup.txt`, and independently reproduced in **native `tmux`**.
- **Observed:** Whenever live SSE chunks stream a line containing `**bold**` spans (both numbered lists and plain paragraphs), Typo's incremental TUI renderer repeatedly duplicates the line prefix and leaves raw partial `**` markers on screen:
  - In `j2_10_abandoned_branch_followup.txt`:
    ```
     3. Key Decision:
         - **Redis     - Redis was chosen for its fast,     - Redis was chosen for its fast, in-memory caching capabilities,
    complementing PostgreSQL's     - Redis was chosen for its fast, in-memory caching capabilities, complementing
    PostgreSQL's ACID transactions.

     4. **Next Steps ( 4. Next Steps (from the branch):
    ```
  - In `j3b_03_compact_followup.txt`:
    ```
     The production TLS server will listen on port **844 The production TLS server will listen on port 8443, and the hard
    release deadline is The production TLS server will listen on port 8443, and the hard release deadline is **Friday at
    17:00 UTC The production TLS server will listen on port 8443, and the hard release deadline is Friday at 17:00 UTC.
    ```
  - Confirmed in native `tmux` (`1 1. Bold Title: The quick brown fox jumps 1. Bold Title:...`), ruling out `AnsiScreen` emulation artifacts. The underlying JSONL assistant text is completely clean.
- **Likely cause / impact:** Incremental streaming line diff/cursor-repositioning breaks when closing `**` changes the rendered visual width or wraps across lines. Severely degrades readability on real multi-chunk LLM responses.

### 2. `F-LIVE-C-02` (Medium) — `/tree` Label & Timestamp Badges Clipped Off Right Edge on Typical Real-LLM Replies
- **Where:** `j2_05_tree_after_label.txt`, `j2_06_tree_shift_t_timestamps.txt` vs `j2_05b_short_node_label.txt`, `j2_06b_short_node_shift_t.txt`.
- **Observed:** Both Kitty `Shift+L` and `Shift+T` work functionally, and `[pg-user]` / `[pg-user · 2026-11-29T02:26:21.065Z]` render clearly on short `user:` rows. However, on normal-length real LLM `assistant:` rows (>100 chars), `[pg-choice]` and its timestamp are appended after the message text and clipped past column 120, making labeling and timestamp toggling invisible on assistant turns.
- **Suggested fix:** Render `[label]` / `[label · timestamp]` right after the role prefix (`assistant [pg-choice]: ...`) or reserve space on the right before truncating the message snippet.

### 3. `F-LIVE-C-03` (Low) — Manual `/compact` With Custom Instructions Refuses Short Multi-Turn Sessions Without Hint
- **Where:** `j3_02_after_compact.txt` vs `j3b_02_after_compact.txt`.
- **Observed:** Running `/compact Keep port 8443 and deadline Friday verbatim` on a 4-turn ~6k-token session returns `Nothing to compact (session too small)` without explaining the `keepRecentTokens` threshold. Once above `keepRecentTokens` (`31.9k` tokens), compaction works cleanly and respects custom instructions.

### 4. `F-LIVE-C-04` (Low) — `/session` `File:` Path Clips Filename at 120 Columns
- **Where:** `j1_05_session.txt` line 12.
- **Observed:** `File: /var/folders/9p/36kvv42n3nl4p20d9c2v3pym0000gn/T/typo_walkerc_j1_tfgr4ssz/sessions/2026-11-29T02-23-29-127Z_01a22l` — overflows 120 cols without wrapping or middle-truncation, clipping the UUID and `.jsonl` extension.
