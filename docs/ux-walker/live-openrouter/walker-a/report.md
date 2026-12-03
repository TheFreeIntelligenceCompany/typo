# Live OpenRouter UX Walker A — Report

- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Provider & Models:** `openrouter` (`deepseek/deepseek-chat`, `deepseek/deepseek-v3.2`)
- **Terminal:** Kitty keyboard protocol PTY (`120x36`), plus real `tmux` (`120x36`) verification for streaming markdown corruption
- **Security Check:** Zero plaintext API key appearances in any screen capture, raw PTY stream, or saved report (`73/73` characters masked as `•` during `/provider` input; `auth.json` persisted cleanly).

## Journey Summary

| Journey | Stories | Status | Key Outcome |
|---|---|---|---|
| **J1: `/provider` OpenRouter Setup + `/model`** | STORY-007, STORY-010 | **PASS** | Key masked 73/73 `•`, zero leak; `✓ Saved API key for OpenRouter...` persisted past 1.5s redraw; `auth.json` updated; `/model` -> `deepseek-chat` persisted `Model: deepseek/deepseek-chat` and updated footer. |
| **J2: Streaming Markdown, Footer Telemetry & `/copy`** | STORY-014 | **FAIL** | Live tokens/cost/context% accurate (`↑5.2k ↓73 $0.001 4.1%/128k`), `/copy` worked. **Failed** on P0 live streaming prefix duplication (confirmed in real `tmux`), stale ```` ``` ```` mid-line, clipped `/session` `File:` path, and `Messages Total: 3` mismatch. |
| **J3: Mid-Turn `/name`, `/session`, Steering, Follow-Up & `Esc` Abort** | STORY-017 | **FAIL** | Mid-turn `/name` & `/session` responded immediately; Follow-Up & Steering banners rendered; `Esc` aborted cleanly in <0.5s (`Operation aborted`, `stopReason: "aborted"`). **Failed** on mid-turn `/session` splitting streaming reply in half, invisible Follow-Up & Steering user prompts in transcript, spinner disappearing after token 1, 12-row jump with Follow-Up banner, and post-abort recovery re-answering the aborted prompt. |
| **J4: Reasoning / Thinking Blocks (`deepseek-v3.2`)** | STORY-011, STORY-019 | **PARTIAL / FAIL** | Real OpenRouter reasoning blocks streamed & saved (`reasoning: 76 + 15` tokens + real `bash` tool call); `Ctrl+T` toggled `Thinking...` / visible cleanly with persistent `Thinking blocks: hidden/visible` banners; `Shift+Tab` cycled `low → medium → high → off → minimal`; `/exit` exited `rc=0` with Kitty pop `\x1b[<u`. **Failed** on P0 streaming duplication in both thinking & text blocks (which healed only when `Ctrl+T` forced a full redraw!) and `Shift+Tab` stacking unindented lines. |

---

## Findings (Ordered by Severity)

### BUG-01 (P0 / Critical) — Live streaming text, markdown & thinking blocks progressively duplicate prefixes and corrupt fences until full transcript rebuild
- **Journeys:** J2, J3, J4
- **Evidence:** [step-2-markdown-reply.txt](step-2-markdown-reply.txt), [step-2-tmux-verify.txt](step-2-tmux-verify.txt), [step-3g-steering-done.txt](step-3g-steering-done.txt), [step-3e2-followup-after.txt](step-3e2-followup-after.txt), [step-4c-reply-v32.txt](step-4c-reply-v32.txt), [step-4e-ctrl-t-show.txt](step-4e-ctrl-t-show.txt)
- **Observed:** During real multi-chunk SSE streaming from OpenRouter, incremental rendering repeatedly appends re-rendered prefixes onto already-drawn lines and leaves them permanently garbled after the turn completes:
  - Bullets (Kitty PTY): `- Time Complexity: O(2^n) due - Time Complexity: O(2^n) due to the exponential number of recursive calls.`
  - Bullets (**real `tmux` `capture-pane`**): `- ** - Space Complexity: O(n) — Linear due to the maximum - Space Complexity: O(n) — Linear due to the maximum depth of the recursion stack.`
  - Numbered list items (repeated up to 5×): `6.   6. Mutable references (&mut) are exclusive 6. Mutable references (&mut) are exclusive— 6. Mutable references (&mut) are exclusive—no other references ...`
  - Headings & code lines: `### **19. ssh – Secure ### 19. ssh – Secure Shell`, `curl -O https://example curl -O https://example.com/file.zip`, `wget https://example.com/file wget https://example.com/file.zip`.
  - Fenced code block mid-line fence artifact: ``18:  ```           return n``.
  - Thinking & text blocks on `deepseek-v3.2`: `I I'll I'll calculate 37 * 43. Let I'll calculate 37 * 43. Let me do it ...` and `**37 × 43 37 × 43 = 1591`.
- **Proof of root cause:** Session JSONL stores clean uncorrupted text; pressing `Ctrl+T` twice in J4 ([step-4e-ctrl-t-show.txt](step-4e-ctrl-t-show.txt)) triggers a full transcript rebuild from message history and completely heals every corrupted line. Single-chunk mock SSE tests missed this because incremental line re-rendering was never exercised across multiple deltas.

### BUG-02 (P1 / High) — Queued Follow-Up (`Alt+Enter`) and Steering (`Enter`) user prompts never appear in the rendered transcript
- **Journeys:** J3
- **Evidence:** [step-3e-followup-done.txt](step-3e-followup-done.txt), [step-3e2-followup-after.txt](step-3e2-followup-after.txt), [step-3g-steering-done.txt](step-3g-steering-done.txt)
- **Observed:** Both `Follow-up: ...` and `Steering: ...` queue banners appear while queued, auto-execute cleanly, and are persisted in session JSONL as `role: "user"`. However, neither queued user message is ever drawn in the visible transcript — two assistant responses appear directly back-to-back with no user prompt between them.

### BUG-03 (P1 / High) — Mid-turn `/session` splices into the middle of an actively streaming assistant message permanently
- **Journeys:** J3
- **Evidence:** [step-3c-midturn-session.txt](step-3c-midturn-session.txt), [step-3e-followup-done.txt](step-3e-followup-done.txt)
- **Observed:** Running `/session` while tokens are streaming inserts the 22-line `Session Info` block directly inside the assistant's in-progress sentence (`I'll help create a detailed guide on Rust ownership` → `[Session Info]` → `and lifetimes. Before writing...`) and stays permanently fractured after streaming finishes.

### BUG-04 (P1 / High) — Streaming busy spinner (`⠹ Working`) and `Esc` abort affordance vanish immediately on the first streamed token
- **Journeys:** J2, J3, J4
- **Evidence:** [step-3a-streaming-started.txt](step-3a-streaming-started.txt), [step-3b-midturn-name.txt](step-3b-midturn-name.txt), [step-3h2-true-pre-abort.txt](step-3h2-true-pre-abort.txt), [step-4b-midstream-v32.txt](step-4b-midstream-v32.txt)
- **Observed:** `⠹ Working` only displays before token 1 arrives. Once streaming begins, there is zero spinner, status indicator, or `Esc to abort` hint anywhere on screen.

### BUG-05 (P2 / Medium) — Follow-Up queue banner displaces streaming line by 12 blank rows and leaves stray indentation
- **Journeys:** J3
- **Evidence:** [step-3d2-followup-queue-ui.txt](step-3d2-followup-queue-ui.txt), [step-3e2-followup-after.txt](step-3e2-followup-after.txt)
- **Observed:** While `Follow-up:` is rendered at rows 29–30, the active streaming token (`3`) jumps to row 28 leaving rows 16–27 blank; after completion, row 16 retains 4 stray leading spaces (`    3 3. Ownership...`).

### BUG-06 (P2 / Medium) — Idle `/session` clips `File:` path with col-120 overwrite (`...9pl`) and `Messages Total` counts hidden system message
- **Journeys:** J2
- **Evidence:** [step-2b-session.txt](step-2b-session.txt)
- **Observed:** Idle `/session` truncates `File:` at column 120 with the trailing `l` of `.jsonl` overwriting column 120 (`--private-var-folders-9pl`), whereas mid-turn `/session` wraps `File:` across 3 lines. Also `Messages Total: 3` while `User: 1`, `Assistant: 1`, `Tools: 0` (counting the hidden `system` entry).

### BUG-07 (P2 / Medium) — Post-abort recovery re-answers the aborted prompt and drops footer `CH%`
- **Journeys:** J3
- **Evidence:** [step-3i2-abort-settled.txt](step-3i2-abort-settled.txt), [step-3j2-recovered.txt](step-3j2-recovered.txt)
- **Observed:** `Esc` aborts mid-stream cleanly in <0.5s (`Operation aborted`, `stopReason: "aborted"`). However, sending `"Say RECOVERED"` next causes DeepSeek to reply `"Recovered."` AND count 1 to 100 all over again, because the aborted assistant turn is omitted from LLM context leaving two adjacent user turns. Also footer `CH78.0%` disappears upon the 0-usage aborted turn.

### BUG-08 (P3 / Low) — Mid-turn `/name` delays Footer Line 1 update until turn completion
- **Journeys:** J3
- **Evidence:** [step-3b-midturn-name.txt](step-3b-midturn-name.txt), [step-3e-followup-done.txt](step-3e-followup-done.txt)
- **Observed:** `Session name set: live-or-test` and `/session` `Name: live-or-test` update immediately mid-stream, but Footer Line 1 does not show `• live-or-test` until the active stream completes.

### BUG-09 (P3 / Low) — `Shift+Tab` stacks unindented `Thinking level` lines; visible thinking blocks lack header/gutter
- **Journeys:** J4
- **Evidence:** [step-4e-ctrl-t-show.txt](step-4e-ctrl-t-show.txt), [step-4f-shift-tab-2.txt](step-4f-shift-tab-2.txt), [step-4g-thinking-cmd.txt](step-4g-thinking-cmd.txt)
- **Observed:** Repeated `Shift+Tab` presses append unindented `Thinking level: <x>` lines to the transcript (stacking multiple lines), whereas `/thinking low` uses a single indented ` Thinking level: low` status notice. Visible thinking blocks lack a text label or gutter bar separating them from assistant text.

### BUG-10 (P3 / Low) — Non-fenced indented code loses leading spaces; adjacent chat turns lack vertical spacing
- **Journeys:** J2
- **Evidence:** [step-2-markdown-reply.txt](step-2-markdown-reply.txt), [step-2-tmux-verify.txt](step-2-tmux-verify.txt)
- **Observed:** When the model emitted indented Python code without triple backticks (4- and 8-space indents confirmed in JSONL), Typo stripped all leading whitespace on screen. Status notices, user prompts, and assistant replies also sit on directly adjacent lines with no blank separator or role prefix.

---

## Verified Working Live Capabilities
- **`/provider` OpenRouter API key setup:** Clean searchable picker, 100% masked input (`•`), zero key leakage, persistent confirmation banner, saved to `auth.json`.
- **`/model` picker & switch:** Instant fuzzy filter (`deepseek-chat`), persistent `Model: deepseek/deepseek-chat` notice, live welcome card & footer update.
- **Live OpenRouter telemetry & cost accounting:** Accurate real token counts, cache read (`R5.8k`), cache hit rate (`CH97.6%`), USD cost (`$0.001`–`$0.006`), and context% (`4.1%/128k`, `4.1%/131k`) matching session JSONL usage.
- **`deepseek/deepseek-v3.2` real reasoning & tool use:** Emitted real `thinking` blocks (`reasoning` tokens tracked) + executed `bash` tool call; `Ctrl+T` toggled collapsed (`Thinking...`) vs visible cleanly with persistent status notices; `Shift+Tab` cycled all 5 levels cleanly.
- **Clean exit & terminal restoration:** `/exit` returned exit code `0` with Kitty keyboard protocol pop (`\x1b[<u`) across every run.
