# Live OpenRouter UX Walker B Report

- **Provider / Model**: `openrouter` / `deepseek/deepseek-chat`
- **Binary**: `/Users/dennison/develop/pi-port/target/release/typo`
- **Driver**: Kitty-protocol PTY (`120×36`) + real `tmux` (`120×36`) cross-verification
- **Isolation**: Fresh temporary `TYPO_AGENT_DIR` and `work` directories per journey; `OPENROUTER_API_KEY` read only in memory and scrubbed from all captures.

## Summary Table

| Journey | Story | Functional Result | TUI / UX Result | Elapsed | Key Findings |
|---|---|---|---|---:|---|
| **J1**: Multi-tool coding turn (`read`→`edit`→`write`→`bash`) + `Ctrl+O` | `STORY-032` | **PASS** (all 4 tools succeeded, `app.py`→`hello typo`, `result.txt`=`DONE`, `Ctrl+O` banner persisted 2s+ & expanded/collapsed cleanly) | **FAIL (P0)** | 13.1s | **BUG-WB-01** (P0 streaming stutter), **BUG-WB-02** (scrollbar/pill overlap), **BUG-WB-04** (parallel tool output stacking & order flip) |
| **J2**: Inline shell `!` vs `!!` context inclusion/exclusion | `STORY-018` | **PASS** (`SECRET_IN_CONTEXT_7741` reported, `HIDDEN_EXCLUDED_9982` excluded, both stayed visible in transcript) | **FAIL (P0)** | 5.5s | **BUG-WB-01** (P0 streaming stutter repeated reply prefix 5× on screen) |
| **J3**: CLI tool filtering (`-t read`, `-nt`) | `STORY-033` | **PASS** (`-t read` listed only `read`; `-nt` reported no tools / text-only mode) | **PASS** | 0.6s / 2.2s | Clean |
| **J4**: Local stdio MCP server (`direct` + `codemode`) | `STORY-035`, `STORY-036` | **PASS** (`mcp add`, `mcp list --json` `connected`, both `direct` and `codemode` `-p` runs invoked `lookup_ticket(42)` and quoted `TICKET-42: Fix fullscreen canvas`) | **WARN (P2)** | 4.9s / 5.0s | **BUG-WB-03** (P2 Code Mode empty `Output:` on trailing expression caused LLM hallucination in `--mode json` trace; `<mcp_servers>` naming friction) |
| **J5**: `AGENTS.md` + `--skill` + `--prompt-template` | `STORY-039`, `STORY-040` | **PASS** (`[AGENTS_OK]`, `/greet Alice`/`/greet Bob`, and `HANDSHAKE_ZEBRA_404` all succeeded in CLI `-p` and fullscreen TUI) | **PASS** | 1.3s / 4.2s / 5.2s | Clean (`[Context]`, `[Skills]`, `[Prompts]` all displayed cleanly on startup) |

---

## Real-LLM Bugs & UX Findings

### BUG-WB-01 (`P0` / Critical) — Fullscreen TUI Live-Streaming Duplicates/Stutters Lines Containing Inline Markdown
- **Stories**: `STORY-032`, `STORY-018` (affects all default fullscreen TUI turns with markdown)
- **What happened**:
  - In Journey 1 ([j1_03_after_turn.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_03_after_turn.txt#L28-L31)):
    ```text
     1 1. Edited `app.py 1. Edited app.py to update the greet() function to return ` 1. Edited app.py to update the greet()
    function to return "hello typo".
     2. Created result.txt with the content `"D 2. Created result.txt with the content "DONE".
     3. Executed the Python command, which printed `"hello typ 3. Executed the Python command, which printed "hello typo".
    ```
  - In Journey 2 ([j2_04_after_llm.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j2_04_after_llm.txt#L20-L24)):
    ```text
     I saw the following secret code: `SECRET_IN_CONTEXT_774 I saw the following secret code: SECRET_IN_CONTEXT_7741. No
    other secret I saw the following secret code: SECRET_IN_CONTEXT_7741. No other secret code starting with SECRET I saw
    the following secret code: SECRET_IN_CONTEXT_7741. No other secret code starting with SECRET_ or HIDDEN_ I saw the
    following secret code: SECRET_IN_CONTEXT_7741. No other secret code starting with SECRET_ or HIDDEN_ was
     visible in our conversation.
    ```
- **Independent Verification in Real `tmux` (`120×36`)**:
  - `--tui-mode fullscreen` + inline code ([diag_03_tmux_after_stream.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/diag_03_tmux_after_stream.txt#L15)): **REPRODUCED** (`Here is the sentence with tokens: \`inline_code Here is the sentence with tokens: inline_code_token and second_token.`)
  - `--tui-mode fullscreen` + bold/code ([diag_var_fullscreen_markdown.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/diag_var_fullscreen_markdown.txt)): **REPRODUCED** (`Here is a sentence with bold_word and code_word in Here is a sentence with bold_word and code_word in it.`)
  - `--tui-mode fullscreen` + plain text without markdown ([diag_var_fullscreen_plain.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/diag_var_fullscreen_plain.txt)): **CLEAN**
  - `--tui-mode regular` + bold/code ([diag_var_regular_markdown.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/diag_var_regular_markdown.txt)): **CLEAN**
  - Pressing `Ctrl+O` in fullscreen ([j1_05_ctrlo_expand_immediate.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_05_ctrlo_expand_immediate.txt#L27-L29), [diag_04_tmux_after_ctrlo.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/diag_04_tmux_after_ctrlo.txt#L29)): **IMMEDIATELY FIXED**, proving the stored message text is intact.
- **Smoking-Gun Raw ANSI Proof** ([diag_02_raw_tail_repr.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/diag_02_raw_tail_repr.txt)):
  On row 15, Typo emits `\x1b[15;1H...\x1b[K Here is your sentence with the tokens: ... and \`...\x1b[J Here is your sentence with the tokens: ...` — writing the prior partial line, emitting `\x1b[J` (erase to end of display, which does **not** return cursor to col 1), and appending the re-rendered line immediately after the old text on the same row.
- **Why mocks missed it**: Single-chunk SSE mock replies never re-parse an incomplete markdown span (like an opening `` ` `` or `**`) across multiple streaming frames.

### BUG-WB-02 (`P2` / Medium) — Scrollbar Overwrites Welcome Box Right Border & Clipped Lines; Jump-to-Latest Pill Overlays Content
- **Evidence**: [j1_04_scrolled_up_1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_04_scrolled_up_1.txt#L1-L31), [j1_07_ctrlo_expand_up1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_07_ctrlo_expand_up1.txt#L1-L31)
- When scrolled up (`PageUp`) in fullscreen TUI:
  - The column-120 scrollbar (`┃`/`│`) overwrites the Welcome Card right borders (`╮`, `│`, `╯`) and clips the last character of full-width wrapped lines (`xlsx` → `xls┃`, `SKILL.md` → `SKILL.m│`).
  - The `↓ Jump to latest message · End` overlay writes mid-line over the last visible transcript row without clearing/separating it (`[write] {"path":"result.txt","content":"DONE ↓ Jump to latest message · End`, slicing off `"}`).

### BUG-WB-03 (`P2` / Medium) — Code Mode Silent Empty `Output:` on Trailing Expression Triggers Hallucination + Namespace Friction
- **Evidence**: [j4_codemode_print_run.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j4_codemode_print_run.txt), [j4_codemode_json_events.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j4_codemode_json_events.txt#L13-L145)
- Code Mode's QuickJS/WASI sandbox + MCP bridge worked end-to-end in `-p` mode (`TICKET-42: Fix fullscreen canvas`, 5.01s).
- However, in `--mode json`, two real-LLM friction points occurred:
  1. `<mcp_servers>` lists `- mcp__tickets (codemode): Ticket lookup service`, prompting DeepSeek to try `tools.mcp__tickets.lookup_ticket(42)` first (nested object) instead of flat `tools.mcp__tickets__lookup_ticket({ id: "42" })`. QuickJS's helpful `Did you mean tools.mcp__tickets__lookup_ticket?` hint enabled recovery, but cost extra turns.
  2. DeepSeek then ran `const ticket = await tools.mcp__tickets__lookup_ticket({ id: "42" }); ticket;` (omitting `return`/`console.log`). The MCP server returned `"TICKET-42: Fix fullscreen canvas"`, but Code Mode returned `Script completed\nWall time 0.1 seconds\nOutput:\n` with blank output and no warning — causing DeepSeek to **hallucinate** `{"title":"Fix bug in login flow","status":"open"}`.
- **Recommendation**: Return a clear hint when a script produces zero output (`(no output; use return, console.log(), or text() to emit results)`) or capture completion values, and document flat `tools.<server>__<tool>(args)` in `<mcp_servers>`.

### BUG-WB-04 (`P3` / Low) — Parallel Tool Output Stacking, Live-vs-Rebuilt Reordering, Collapse Line Count, and `Ctrl+O` Expanding `[Skills]`
- **Evidence**: [j1_03_after_turn.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_03_after_turn.txt#L18-L26), [j1_05_ctrlo_expand_immediate.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_05_ctrlo_expand_immediate.txt#L19-L25), [j1_07_ctrlo_expand_up1.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_07_ctrlo_expand_up1.txt#L1-L16)
- When DeepSeek emitted 3 parallel tool calls (`edit`, `write`, `bash`), all 3 headers rendered consecutively followed by a bare unlabelled output stack; during live execution `write` printed before `edit`, then `Ctrl+O` rebuild swapped them (`edit` before `write`).
- For a 25-line `app.py` with trailing newline, collapsed output showed 10 lines + `... (16 more lines)` (off by 1 from trailing empty line).
- `Ctrl+O` (`Tool output: expanded`) also expanded the startup `[Skills]` banner into 17 full file paths, consuming half the viewport when scrolling up.

### UX-WB-05 (`P3` / Info) — Global `~/.agents/skills` Auto-Discovery & `<docs>` Binary-Relative Paths
- **Evidence**: [j1_03_after_turn.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j1_03_after_turn.txt#L2-L4), [j4_direct_json_events.txt](file:///Users/dennison/develop/pi-port/docs/ux-walker/live-openrouter/walker-b/j4_direct_json_events.txt#L37)
- Even with an isolated temp `TYPO_AGENT_DIR`, Typo auto-discovers skills in `~/.agents/skills/` (~4.5k input tokens per turn unless `--no-skills` is passed).
- `<docs>` in the system prompt references `/Users/dennison/develop/pi-port/target/release/README.md` (relative to the binary directory rather than the repo/install share dir).

---

## Note on Harness Artifact Ruled Out
- Earlier PTY captures showed stray `` (`U+FFFD`) characters in horizontal rules (`─`). Raw byte verification (`diag_02_raw_tail_repr.txt` + `tmux`) confirmed `has_fffd_in_whole_stream: false` and `tmux_has_fffd: false` — those came solely from `typo_walker.py`'s chunked `data.decode("utf-8", errors="replace")` splitting 3-byte UTF-8 box-drawing characters across `os.read()` boundaries, **not** from Typo.
