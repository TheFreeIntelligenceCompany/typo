# UX Walker Report — 2026-11-28

> **Execution Scope & Live LLM Caveat:** Run 1 walked **all 53 stories** (`STORY-001`–`STORY-053`) end-to-end against `typo` v0.1.0 (`3fe3304`) using **Kitty keyboard-protocol PTY** (`CSI > 7 u`), **standard VT100 / xterm `modifyOtherKeys` PTY**, a **real `tmux` 3.6a session**, **headless CLI / NDJSON / RPC / Rust SDK harnesses**, and a **local loopback mock OpenAI SSE server**. A follow-up **live OpenRouter DeepSeek pass** is queued pending `OPENROUTER_API_KEY` configuration; live OAuth IdP browser redirects (`typo mcp login`, cloud OAuth) and remote npm/git registry installs were out of scope for offline deterministic runs.

---

## Run Summary

| Metric | Value |
|--------|-------|
| **Target** | `typo` v0.1.0 — standalone Rust TUI/CLI/SDK coding-agent harness (`git 3fe3304`) |
| **Walk Harnesses** | Kitty-protocol PTY (`40`), real `tmux` / VT100 PTY (`4`), headless CLI (`8`), in-process Rust SDK (`1`), local loopback mock OpenAI SSE server |
| **Run mode** | `full` (all 9 topics) + **Fix Wave 1** immediate remediation pass |
| **Stories in catalog** | **53** (`STORY-001`–`STORY-053`) |
| **Stories walked** | **53** (100% catalog coverage) |
| **Stories skipped** | **0** |
| **Stories re-verified** | **12** via automated Kitty-protocol PTY regression suite (`tests/slash_commands.rs::ux_walker_regressions_fixed_under_kitty_protocol`); full per-story re-walk queued with live OpenRouter pass |
| **Initial walk results** | **22 Pass** (incl. 5 Pass-with-Findings) · **9 Warn** · **22 Fail** — **31/53 (58.5%)** non-failing; **22/53 (41.5%)** strict Pass |
| **Post–Fix Wave 1 impact** | **48/154 findings fixed (31.2%)** (+1 bonus regression), resolving **25/34 High findings (73.5%)** and clearing all High/primary blockers on **15/22 initially failing stories** (**45/53 = 84.9%** now free of High blockers; **5** stories at 0 open findings) |
| **Walk duration** | `42m 45s` (walk phase: `2026-11-28T21:53:15Z` → `22:36:00Z`; ~1.24 stories/min across parallel workers) |

---

## Findings Summary

### By Severity

| Severity | Total Walked | Quick Fixed (Wave 1) | Issue Filed | Deferred / Open |
|----------|-------------:|---------------------:|------------:|----------------:|
| Critical | 0 | 0 | 0 | 0 |
| High | 34 | 25 | 0 | 9 |
| Medium | 60 | 19 | 0 | 41 |
| Low | 59 | 4 | 0 | 55 |
| Suggestion | 1 | — | — | 1 |
| **Total** | **154** | **48** *(+1 bonus)* | **0** | **106** |

> *Note:* Fix Wave 1 also caught and resolved **1 bonus regression** during PTY regression testing: `/mcp` and registered prompt/skill slash commands are no longer falsely rejected by the unknown-command guard when no model is configured (`src/interactive.rs`). All 106 remaining findings are triaged as Deferred for Fix Wave 2 and the upcoming live OpenRouter DeepSeek pass (`0` GitHub issues filed yet).

### By Category

| Category | Total | Fixed (Wave 1) | Open | Representative Examples |
|----------|------:|---------------:|-----:|-------------------------|
| Error Handling (`error-handling`) | 29 | 8 | 21 | `F-STORY-008-01` (invalid URL aborts 5-step wizard — fixed), `F-STORY-014-002` (single `Ctrl+C` draft clear arms exit timer), `F-STORY-035-002` (idle MCP servers stuck in `starting`) |
| Layout (`layout`) | 28 | 14 | 14 | `F-STORY-022-03` / `F-STORY-023-02` / `F-027-001` (fullscreen overlay-exit layout collapse — fixed), `F-001-3` (40-col onboarding clip — fixed), `F-049-001` (wheel scroll dismisses `/hotkeys`) |
| Happy Path (`happy-path`) | 25 | 10 | 15 | `F-STORY-009-01` (`/model add` hijacked by fuzzy autocomplete — fixed), `F-STORY-007-01` (post-save confirmation wiped — fixed), `F-STORY-010-01` (`/model <query>` hijacked on `Enter`) |
| Visual (`visual`) | 24 | 7 | 17 | `F-001-1` / `F-004-1` (BCE stale canvas background on `system` theme — fixed), `F-STORY-014-001` (raw stdout `ripgrep`/`fd` download notices overwrite editor), `F-STORY-036-001` (`Ctrl+O` degrades `[codemode]` renderer) |
| Consistency (`consistency`) | 23 | 2 | 21 | `F-002-1` (Welcome Card `Theme: obsidian` mismatch — fixed), `F-STORY-010-03` (missing `Enter select` hint & `Ctrl+U` — fixed), `F-STORY-007-02` / `F-STORY-012-03` (initial post-setup `thinking off` vs relaunch `medium`) |
| Disclosure (`disclosure`) | 10 | 2 | 8 | `F-STORY-020-003` (`/help` omitted `/copy` — fixed), `F-053-001` (`/hotkeys` omitted image paste — fixed), `F-STORY-036-003` (MCP resource tools hidden in `deferred`/`codemode`) |
| Flow (`flow`) | 5 | 1 | 4 | `F-052-005` (`/tree` on empty session opened empty modal — fixed), `F-042-01` (`/bug` offline defaults to `Upload Report` & aborts wizard), `F-STORY-019-002` (`Ctrl+O`/`Ctrl+T` snaps scroll to bottom) |
| Hierarchy (`hierarchy`) | 4 | 0 | 4 | `F-STORY-007-03` (repeated provider name in API key dialog title), `F-041-03` (overridden `Ctrl+Y` listed twice in `/hotkeys`), `F-038-03` (`typo config` section ordering) |
| Simplicity (`simplicity`) | 3 | 1 | 2 | `F-STORY-008-03` (dangling trailing hyphen on Provider ID — fixed), `F-STORY-023-05` (empty `system:` row at top of `/tree`), `F-028-004` (non-reasoning models listed in Per-Model Thinking picker) |
| Accessibility (`a11y`) | 2 | 2 | 0 | `F-STORY-023-01` (Kitty CSI-u `Shift+L`/`Shift+T` leaked lowercase `l`/`t` — fixed), `F-STORY-035-005` (`Ctrl+U` ignored in `/mcp` search — fixed) |
| Keyboard (`keyboard`) | 1 | 1 | 0 | `F-001-2` (`Ctrl+D` ignored on onboarding picker — fixed) |
| **Total** | **154** | **48** | **106** | |

---

## Quick Fixes Applied (Fix Wave 1)

Fix Wave 1 landed **13 targeted remediation groups** covering **48 cataloged findings** (25 High, 19 Medium, 4 Low) plus **1 bonus regression**, spanning 12 source files (`+695 / -179` lines across 13 files including tests). Core fixes are covered by the new end-to-end Kitty-protocol PTY regression suite `tests/slash_commands.rs::ux_walker_regressions_fixed_under_kitty_protocol` (`181` lines).

### 1. `F-001-1`, `F-004-1`: BCE Stale Canvas Background When Switching to `system` Theme
- **Stories**: `STORY-001` ("First-Run Fullscreen Launch & Color Mode Onboarding Picker"), `STORY-004` ("Switching Themes via `/theme`")
- **What was wrong**: Previewing or selecting `system` after an opaque theme (e.g. Paper `#f8f6f1` or Obsidian `#000000`) emitted `ED 2` (`\x1b[2J`) without resetting SGR first, triggering terminal Background Color Erase (BCE) and leaving the old theme's background painted across the screen.
- **Fix**: Updated `clear_screen_seq` to emit `\x1b[0m\x1b[H\x1b[2J` when no explicit background color is active, and ensured `draw_automatic` resets SGR before clearing.
- **Files**: `src/canvas.rs`, `src/interactive/settings/theme.rs`
- **Verified**: **Yes** — automated Kitty PTY test confirms Paper (`\x1b[48;2;248;246;241m`) → System emits `\x1b[0m\x1b[H\x1b[2J`.

### 2. `F-002-1`, `F-006-1`: Welcome Card `Theme:` Mismatch & Live `regular` → `fullscreen` Canvas Paint
- **Stories**: `STORY-002` ("Onboarding Bypass & Saved Theme Persistence"), `STORY-006` ("Fullscreen vs Regular TUI Mode & Live Switching")
- **What was wrong**: Welcome Card displayed `Theme: obsidian` even when `PI_CODING_AGENT_DIR` disabled `default_obsidian`, and switching from `regular` to `fullscreen` mode showed `Theme: obsidian` without painting the `#000000` canvas background.
- **Fix**: Synchronized active theme label computation with `default_obsidian` resolution and repainted the fullscreen canvas on live `regular` → `fullscreen` transition.
- **Files**: `src/interactive.rs`
- **Verified**: **Partial** — compiled and unit/PTY suite passing; full `tmux`/`regular`-mode re-walk queued.

### 3. `F-001-2`, `F-001-3`, `F-028-001`: `Ctrl+D` Dismiss on Theme/Onboarding Pickers & Narrow-Width Ellipsis Truncation
- **Stories**: `STORY-001`, `STORY-028` ("Navigating `/settings` Submenus")
- **What was wrong**: Pressing `Ctrl+D` (`Key::Delete` / `\x1b[100;5:1u`) was ignored on onboarding and `/theme` pickers, and narrow viewports (`40x20`) hard-clipped picker subtitles and footer hints mid-word without ellipsis, hiding the `Esc` cancel hint.
- **Fix**: Wired `Key::Delete` (`Ctrl+D`) dismissal in onboarding/theme pickers and added ellipsis-aware truncation preserving key hints on narrow screens.
- **Files**: `src/interactive/settings/theme.rs`
- **Verified**: **Yes** — automated Kitty PTY test verifies `\x1b[100;5:1u` dismisses onboarding cleanly to `Welcome to Typo!`.

### 4. `F-STORY-009-01`, `F-004-2`: `/model add` & Malformed `/theme` Pair Autocomplete Hijack
- **Stories**: `STORY-009` ("Adding a Newly Released Model via the Add Model Wizard"), `STORY-004` ("Switching Themes via `/theme`")
- **What was wrong**: Typing `/model add` + `Enter` was hijacked by fuzzy model autocomplete (selecting an existing model instead of opening the Add Model wizard), and malformed theme pairs like `/theme paper/` silently autocompleted to `/theme paper` instead of returning an error.
- **Fix**: Excluded reserved subcommands (`add`) and malformed slash-pair arguments (`paper/`, `/obsidian`) from fuzzy auto-acceptance on `Enter`.
- **Files**: `src/editor_completion.rs`
- **Verified**: **Yes** — automated Kitty PTY test verifies `/theme paper/` returns `Unknown theme "paper/"` and `/model add` opens the `Add model` wizard.

### 5. `F-STORY-008-01`, `F-STORY-009-02`, `F-STORY-008-03`: Inline Retry Validation in Provider/Model Wizards & Provider ID Hyphen Trimming
- **Stories**: `STORY-008` ("Custom Provider 5-Step Wizard"), `STORY-009` ("Add Model Wizard")
- **What was wrong**: Entering an invalid Base URL (missing `http://`/`https://`) in `/provider custom` or non-integer Context Window (`1M`) in `/model add` aborted the entire wizard and discarded prior steps; Provider ID sanitization left dangling trailing hyphens (`My Proxy!` → `my-proxy-`).
- **Fix**: Added inline retry validation loops for Base URL and Context Window that preserve wizard state and show an inline error, and trimmed leading/trailing hyphens on sanitized Provider IDs (`My Proxy!` → `my-proxy`).
- **Files**: `src/interactive/provider_setup.rs`
- **Verified**: **Yes** — automated Kitty PTY test verifies `My Proxy!` → `my-proxy`, invalid URL retry without abort, and invalid `1M` context window retry without abort.

### 6. Systemic Fullscreen Overlay-Exit Redraw, Surviving Confirmation Banners, `/fork` Zombie Turns, `!`/`!!` Persistence & `Ctrl+O`/`Ctrl+T`/`Ctrl+G` (25 Findings)
- **Findings**: `F-STORY-007-01`, `F-STORY-008-02`, `F-STORY-009-03`, `F-STORY-012-01`, `F-STORY-015-001`, `F-STORY-018-001`, `F-STORY-019-001`, `F-STORY-022-03`, `F-STORY-023-02`, `F-STORY-024-01`, `F-STORY-024-02`, `F-STORY-026-01`, `F-027-001`, `F-027-002`, `F-029-002`, `F-031-001`, `F-031-002`, `F-041-02`, `F-042-02`, `F-042-03`, `F-STORY-032-001`, `F-STORY-035-001`, `F-052-001`, `F-052-003`, `F-052-004`
- **Stories**: `STORY-007`, `008`, `009`, `012`, `015`, `018`, `019`, `022`, `023`, `024`, `026`, `027`, `029`, `031`, `032`, `035`, `041`, `042`, `052` (19 stories improved!)
- **What was wrong**: Exiting any fullscreen picker/overlay or external editor (`Ctrl+G`) failed to restore the fullscreen viewport/Welcome Card cleanly, wiped confirmation/error banners immediately on the next redraw, failed to clear transcript state on `/fork` (causing pre-fork zombie turns to reappear), dropped `!`/`!!` bash blocks from fullscreen transcript redraws, and overwrote `Ctrl+O`/`Ctrl+T` toggle notices.
- **Fix**: Unified fullscreen overlay-exit redraws and persistent notification/banner rendering across interactive overlays, reset TUI transcript history on `/fork`, retained `!`/`!!` bash execution blocks in transcript history, and preserved toggle/status banners across redraw frames.
- **Files**: `src/interactive.rs`, `src/editor.rs`, `src/interactive/provider_setup.rs`, `src/interactive/auth.rs`, `src/interactive/bug.rs`, `src/interactive/tree.rs`
- **Verified**: **Yes (core paths)** — automated Kitty PTY test confirms surviving notices for `/logout`, `/provider custom`, `/model add`, and `/trust` alongside clean `Welcome to Typo!` redraw; remaining overlay re-walks queued.

### 7. `F-STORY-023-01`: Kitty CSI-u `Shift+<letter>` Uppercasing
- **Story**: `STORY-023` ("Branching, Labeling, Filtering & Summarizing Handoffs in `/tree`")
- **What was wrong**: Under Kitty keyboard protocol (`CSI > 7 u`), shifted letter events (`\x1b[108;2:1u` for `Shift+L`, `\x1b[116;2:1u` for `Shift+T`) were decoded as lowercase `l`/`t`, breaking `/tree` label & timestamp shortcuts and leaking characters into `Search:`.
- **Fix**: Applied Shift-modifier ASCII uppercasing inside `KittyKey::text_code`.
- **Files**: `src/terminal.rs`
- **Verified**: **Partial** — compiled and unit/PTY suite passing; `/tree` `Shift+L`/`Shift+T` re-walk queued.

### 8. `F-STORY-010-03`, `F-STORY-035-005`, `F-050-003`: `Ctrl+U` Filter Clear & `"Enter select"` Hint in `select_preference` Pickers
- **Stories**: `STORY-010`, `STORY-035`, `STORY-050`
- **What was wrong**: `Ctrl+U` (`Key::Clear`) did not clear the `Search:` filter inside `select_preference` pickers (`/model`, `/provider`, `/mcp`, `/login`), and footer hints omitted `Enter select`.
- **Fix**: Handled `Key::Clear` (`Ctrl+U`) to clear the search query and added `"Enter select"` to the picker hint line.
- **Files**: `src/session_picker.rs`
- **Verified**: **Yes** — automated Kitty PTY test confirms `/model` shows `select` hint and `\x1b[117;5:1u` (`Ctrl+U`) clears `zzzzzz` filter to restore `my-proxy/proxy-m2`.

### 9. `F-STORY-022-01`, `F-STORY-022-02`: Middle-Truncation for `/resume` Paths & Delete Confirmation
- **Story**: `STORY-022` ("Searching, Organizing, Pruning & Resuming Sessions in `/resume`")
- **What was wrong**: Long session paths in `/resume` (`Ctrl+P` All-scope rows) and the `Ctrl+D` delete confirmation banner clipped the rightmost project/filename segments off-screen, hiding which session was about to be deleted.
- **Fix**: Applied `clipped_middle` truncation to `/resume` `Ctrl+P` path rows and `Ctrl+D` delete confirmation prompts.
- **Files**: `src/session_picker.rs`
- **Verified**: **Partial** — compiled and suite passing; `/resume` visual re-walk queued.

### 10. `F-052-002`: Skip `/bug` AI Summary Prompt When No Model Is Configured
- **Story**: `STORY-052` ("Zero-Config Recovery, Dead-End Prevention & Offline Mode Constraints")
- **What was wrong**: Running `/bug` with zero configured models still prompted `"Attach a summary written by unknown instead?"`.
- **Fix**: Skipped the AI-summary prompt step when no active model is configured.
- **Files**: `src/interactive/bug.rs`
- **Verified**: **Partial** — compiled and suite passing; `/bug` zero-config re-walk queued.

### 11. `F-052-005`, `F-STORY-023-03`: Inline Notice for `/tree` on Fresh Empty Session
- **Stories**: `STORY-052`, `STORY-023`
- **What was wrong**: Invoking `/tree` on a brand-new empty session opened an empty modal tree browser instead of showing an inline message.
- **Fix**: Emitted an inline `"No entries in session"` notice without opening an empty modal.
- **Files**: `src/interactive/tree.rs`
- **Verified**: **Yes** — automated Kitty PTY test confirms `/tree\r` on empty session renders `No entries in session` inline.

### 12. `F-STORY-020-003`, `F-053-001`: `/help` & `/hotkeys` Documentation Completeness
- **Stories**: `STORY-020` ("Built-In Help, Hotkeys, `/debug`, Custom `keybindings.json`"), `STORY-053` ("Cross-Platform Key Labels")
- **What was wrong**: `/help` omitted the built-in `/copy` command, and `/hotkeys` omitted `Ctrl+V` / `Alt+V` clipboard image paste.
- **Fix**: Added `/copy` to `/help` and `Paste image from clipboard` (`Ctrl+V` / `Alt+V` per platform) to `/hotkeys`.
- **Files**: `src/interactive.rs`, `src/keybindings.rs`
- **Verified**: **Yes** — automated Kitty PTY test verifies `/help` contains `/copy` and `/hotkeys` contains `Paste image from clipboard`.

### 13. Bonus Fix (Caught During Regression Testing): Unknown-Command Guard False Positive on `/mcp` & Registered Prompt/Skill Commands
- **What was wrong**: When zero models were configured, the unknown-command guard falsely intercepted `/mcp` and registered prompt/skill slash commands before dispatch.
- **Fix**: Updated the zero-model unknown-command guard to recognize `/mcp` and all dynamically registered prompt/skill/extension commands.
- **Files**: `src/interactive.rs`
- **Verified**: **Yes** — verified during Kitty PTY regression suite run.

---

## Issues Filed

No GitHub issues have been filed yet (`0` filed). All **106** remaining open findings (9 High, 41 Medium, 55 Low, 1 Suggestion) are tracked in `docs/ux-walker/stories/STORY-*/findings.json` and prioritized below for Fix Wave 2 and issue filing after the live OpenRouter DeepSeek pass.

---

## Platform Surface (Native Terminal Compatibility)

Evaluated across dedicated platform stories (`STORY-001`–`STORY-006`, `STORY-048`–`STORY-053`) plus 40 Kitty-PTY and 4 real `tmux` story walks:

| Surface | Coverage & Verification | Result | Key Findings & Status |
|---------|-------------------------|--------|-----------------------|
| **Kitty Keyboard Protocol (`CSI > 7 u`)** | `STORY-048` + 40 Kitty-PTY stories (`\x1b[?7u`, press `:1` / repeat `:2` / release `:3`, NumLock `129`, CSI-u modifiers) | **Strong** (1 High fixed, 1 Med open) | Handshake cleanly suppresses `modifyOtherKeys` when Kitty responds; release events ignored and NumLock+arrows work. **`F-STORY-023-01`** (CSI-u `Shift+<letter>` uppercasing) **fixed in Wave 1**. `F-048-001` (raw stdout `ripgrep`/`fd` download lines on fresh dir) remains open. |
| **VT100 / xterm `modifyOtherKeys` & Real `tmux`** | `STORY-002`, `003`, `005`, `049` (real `tmux 3.6a`, `TERM=tmux-256color`, `ZELLIJ=0`, `STY=` screen checks) | **Strong** (1 Med open) | Clean fallback to `\x1b[>4;2m` on Primary DA without Kitty reply; multiplexer detection restricts mouse tracking to button-only SGR `\x1b[?1000h\x1b[?1006h` (no any-event motion spam); CSI & SS3 arrows and `Esc` work. `F-049-001` (mouse wheel scroll up on tall `/hotkeys` dismisses output back to Welcome Card) remains open. |
| **Narrow-Window Reflow & Live `SIGWINCH`** | `STORY-001`, `003`, `050` (`48x20` → `80x24` → `120x36` → `38x16` + `COLUMNS`/`LINES` `0x0` ioctl fallback in `STORY-053`) | **Good** (3 fixed, 1 Med + 3 Low open) | Welcome Card gracefully collapses below 52 cols (`48x20`) with exact 48-col footer; `SIGWINCH` redraws immediately with zero keypress; `72x22` env fallback passes cleanly. **`F-001-3`, `F-028-001`, `F-050-003`** fixed in Wave 1; `F-050-001` (38–41 col picker subtitle/model hard-truncation without ellipsis) and `F-003-1`/`F-003-2` remain open. |
| **Signal Handling & Clean `termios` Teardown** | `STORY-051` (`SIGTERM`, `SIGHUP`, double `Ctrl+C`, empty `Ctrl+D`, pre/post `tcgetattr`) + `STORY-014` | **Very Strong** (0 findings in `STORY-051`; 1 High in `STORY-014`) | Full teardown verified across Kitty & VT100: mouse off (`1006l/1003l/1002l/1000l`), autowrap on (`?7h`), SGR reset (`0m`), Kitty pop (`<u`), primary screen (`?1049l`), exact `ICANON`/`ECHO`/`ISIG` restoration. **Open caveat (`F-STORY-014-002`)**: pressing `Ctrl+C` on a non-empty draft clears it *and* arms the 500ms double-`Ctrl+C` exit timer. |
| **Cross-Platform Labels, Fragment Timeouts & Non-TTY** | `STORY-053` (macOS `Option` vs `WSL_DISTRO_NAME=Ubuntu` `Alt+V`, `>150ms` incomplete CSI timeout, split UTF-8 `日🚀`, piped stdin) | **Clean** (1 Med fixed → 0 open) | Fragmented `\x1b[` times out cleanly after `150ms`, split 3-/4-byte UTF-8 renders with zero `\ufffd`, macOS/WSL labels adapt properly, and **`F-053-001`** (`/hotkeys` clipboard image paste entry) is **fixed in Wave 1**. |

---

## UX Audit Summary

### Common Patterns

1. **Fullscreen Overlay Exit, Banner Survival & Redraw State Coherence** *(Primary systemic pattern — largely resolved in Fix Wave 1)*
   - **Affected stories**: `STORY-007`, `008`, `009`, `010`, `012`, `015`, `018`, `019`, `022`, `023`, `024`, `026`, `027`, `029`, `031`, `032`, `035`, `041`, `042`, `052` (**20 stories**).
   - **Root cause**: Overlay/picker exit paths and status notifications wrote directly to the terminal or triggered partial redraws without preserving persistent notification banners or re-anchoring the fullscreen canvas/editor.
   - **Status**: **25 findings fixed in Fix Wave 1** (#6). Remaining edge cases: `F-STORY-010-02` (`/model` return corrupting `[Skills]` line), `F-STORY-011-02`, `F-STORY-016-002` (floating editor after `/theme` autocomplete), and `F-049-001` (wheel scroll dismissing `/hotkeys`).

2. **Pre-Alt-Screen / Background Raw `stdout` Prints Corrupting Fullscreen Canvas**
   - **Affected stories**: `STORY-002` (`F-002-2`), `STORY-014` (`F-STORY-014-001`), `STORY-015` (`F-STORY-015-002`), `STORY-041` (`F-041-01`), `STORY-048` (`F-048-001`) (**5 stories**).
   - **Root cause**: Startup warnings (invalid `settings.json`, extension shortcut conflicts) print before `\x1b[?1049h` and vanish upon entering alternate screen, while background managed-tool downloads (`ripgrep`/`fd`) write raw lines straight to `stdout` over the active editor and footer.
   - **Recommendation**: Buffer startup warnings into the TUI startup notification channel and route background tool-bootstrap progress through the TUI status bar instead of raw `stdout`/`stderr`.

3. **Autocomplete Over-Eagerness & Incomplete Trigger Transitions**
   - **Affected stories**: `STORY-004` (`F-004-2`, fixed), `STORY-009` (`F-STORY-009-01`, fixed), `STORY-010` (`F-STORY-010-01`, open High), `STORY-016` (`F-STORY-016-001`, `F-STORY-016-003`) (**4 stories**).
   - **Root cause**: Inline argument autocomplete accepts fuzzy matches on `Enter` even when the user intends to submit a query (`/model sonnet`) to open a pre-filtered picker, while `Tab`-completing `/th` → `/theme ` does not chain into argument completion.
   - **Recommendation**: Reserve fuzzy argument auto-acceptance for `Tab` or explicit arrow selection so `Enter` submits `/model <query>` cleanly to the picker, and trigger argument completion automatically after `Tab`-accepting a command.

4. **Long-Path Clipping & Autowrap-Off Overwrites**
   - **Affected stories**: `STORY-001` (fixed), `STORY-022` (fixed), `STORY-028` (fixed), `STORY-029` (`F-029-001`), `STORY-030` (`F-030-001`), `STORY-035` (`F-STORY-035-003`), `STORY-039` (`F-039-01`), `STORY-050` (`F-050-001`) (**8 stories**).
   - **Root cause**: With terminal autowrap disabled (`\x1b[?7l`), unclipped paths in `/session`, `/trust`, slash-command notices, and narrow pickers overwrite the final column or hard-clip mid-word.
   - **Recommendation**: Standardize `clipped_middle` (for paths) and ellipsis-aware wrapping across all inline notices, `/session`, `/trust`, and narrow pickers.

5. **Mid-Turn Slash Command & State Synchronization Gaps**
   - **Affected stories**: `STORY-007` (`F-STORY-007-02`), `STORY-011` (`F-STORY-011-03`), `STORY-012` (`F-STORY-012-02`, `F-STORY-012-03`), `STORY-017` (`F-STORY-017-001`), `STORY-021` (`F-STORY-021-01/02/03`), `STORY-025` (`F-STORY-025-02`) (**6 stories**).
   - **Root cause**: Live UI chrome (Welcome Card, Footer Line 1/2, thinking level) and streaming transcript buffers do not always re-sync immediately after `/logout`, `/name`, `/compact`, model cycling, or queued follow-up auto-dispatch.
   - **Recommendation**: Funnel state mutations (`/logout`, `/name`, `/compact`, model/thinking switches) through a single `refresh_chrome()` path and queue mid-turn `/session`/`/name` rendering cleanly outside the active assistant text block.

### Visual Consistency & Flow Signal

> Recurring geometry, truncation, and flow friction signals appeared across **>15 stories** (fullscreen redraws, autowrap-off clipping, picker indicator inconsistencies in `/settings` submenus, and wizard abort flows like `/bug` offline). Fix Wave 1 eliminated the largest cluster (25 fullscreen redraw/banner findings + 3 narrow-picker/path findings). Running `/ux-flow` is recommended after Fix Wave 2 to tighten the remaining cross-screen state transitions and picker consistency (`F-028-002`, `F-038-03`, `F-042-01`).

### Systemic Issues (Still Open)

1. **Background `ripgrep`/`fd` Downloads & Pre-Alt-Screen Warnings Write to Raw `stdout`**: Overwrites the fullscreen editor/footer or vanishes into primary screen scrollback. Affects **5 stories** (`STORY-002`, `014`, `015`, `041`, `048`; includes 2 Highs: `F-STORY-014-001`, `F-041-01`).
2. **MCP Lifecycle & Exposure Mode Isolation**: Idle MCP servers stay stuck in `starting` until the first prompt (`F-STORY-035-002`, High), `Ctrl+O` degrades `[codemode]` rendering (`F-STORY-036-001`, High), `tool_search` leaks `codemode`-only tools and retains stale `tool_search` declarations (`F-STORY-035-004`, `F-STORY-036-002`), and MCP resource tools are omitted in `deferred`/`codemode` (`F-STORY-036-003`). Affects **2 stories** (2 High, 3 Medium).
3. **Inconsistent Local (`-l`) Project Trust Gating**: `typo install -l` succeeds in an untrusted directory without `.pi/` while `typo remove -l` immediately rejects it (`F-037-01`, High), and `typo config` exhibits parallel trust/override quirks (`F-038-01`, `F-038-02`). Affects **2 stories**.

---

## Top 5 Recommendations (Fix Wave 2 Priorities)

1. **Route Startup Warnings & Managed-Tool (`ripgrep`/`fd`) Download Output Through the TUI Event Channel** — Resolves **5 stories** (`STORY-002`, `014`, `015`, `041`, `048`, including **2 Highs**: `F-STORY-014-001`, `F-041-01`). Buffer pre-alt-screen warnings (invalid config, extension shortcut conflicts + ext-to-ext collisions) into the TUI startup area and suppress/redirect raw `stdout` tool-download lines while alt-screen is active.
2. **Fix Idle MCP Background Polling, `[codemode]` `Ctrl+O` Renderer & Exposure Isolation** — Resolves **2 stories** (`STORY-035`, `036`, including **2 Highs**: `F-STORY-035-002`, `F-STORY-036-001`, and **3 Mediums**). Drive MCP startup futures while the TUI is idle (and await briefly in `-p /mcp`), retain the custom `[codemode]` renderer across `Ctrl+O` re-renders, and enforce strict `codemode` vs `deferred` `tool_search` boundaries.
3. **Harden Editor `Ctrl+C` Exit Timer, `/model <query>` Submit Behavior & `/logout` Active-Model Refresh** — Resolves **3 Highs** across **3 core stories** (`STORY-010`, `012`, `014`: `F-STORY-010-01`, `F-STORY-012-02`, `F-STORY-014-002`) plus `F-STORY-014-003`. Only arm the 500ms `Ctrl+C` exit timer on an already-empty buffer (with a `"Press Ctrl+C again to exit"` hint), let `Enter` on `/model <query>` open the pre-filtered picker unless autocomplete was explicitly navigated, and clear/fallback the active model when `/logout` revokes its last credential.
4. **Unify Project Trust Gating on `-l` Mutations & Fix `/bug` Offline Delivery Flow** — Resolves **2 Highs** (`STORY-037`: `F-037-01`; `STORY-042`: `F-042-01`) plus `F-038-01`/`F-038-02`. Enforce uniform trust checks before any `-l` write even when `.pi/` does not yet exist, and default `/bug` delivery to `Export as Zip` when offline without aborting wizard state on non-fatal errors.
5. **Standardize `clipped_middle` / Ellipsis Wrapping & Mid-Turn Chrome Sync, Then Run Live OpenRouter DeepSeek Pass** — Resolves **10+ Mediums** across `STORY-011`, `017`, `021`, `025`, `029`, `030`, `035`, `039`, `050`, `043`, `044` (piped stdin separator, `--mode json` non-zero error exit code, autowrap-off path clipping, mid-turn `/session`/`/name` interleaving, post-`/compact` footer `%`), followed by configuring `OPENROUTER_API_KEY` for end-to-end live DeepSeek validation.

---

## Still Failing & Open High-Severity Blockers

After Fix Wave 1 resolved all High/primary blockers on **15 of the 22** initially failing stories, **7 initially failing stories** remain unfixed (`STORY-010`, `012`, `014`, `016`, `020`, `035`, `036`), and **3 `PASS WITH FINDINGS` stories** still carry an open High-severity finding (`STORY-037`, `041`, `042`):

| Story | Status | Open High / Blocking Finding(s) | Failure / Defect Summary | Blocked By |
|-------|--------|----------------------------------|--------------------------|------------|
| `STORY-010` | **Fail** | `F-STORY-010-01` (High), `F-STORY-010-02` (Med) | `/model <partial-query>` + `Enter` hijacked by fuzzy autocomplete instead of opening pre-filtered picker; `/model` exit corrupts `[Skills]` line | Fix Wave 2 (not yet filed) |
| `STORY-012` | **Fail** | `F-STORY-012-02` (High), `F-STORY-012-03` (Med) | `/logout` deletes active provider credentials from `auth.json` without clearing Welcome Card/footer active model (`openai/gpt-5.5`) | Fix Wave 2 (not yet filed) |
| `STORY-014` | **Fail** | `F-STORY-014-001` (High), `F-STORY-014-002` (High) | Raw stdout `ripgrep`/`fd` download notices overwrite fullscreen editor/footer; `Ctrl+C` clearing a non-empty draft also arms the 500ms exit timer | Fix Wave 2 (not yet filed) |
| `STORY-016` | **Fail** | `F-STORY-016-001` (Med), `F-STORY-016-002` (Med) | `Tab`-accepting `/th` → `/theme ` does not trigger argument completion; `/theme` autocomplete leaves editor floating 4 rows above footer | Fix Wave 2 (not yet filed) |
| `STORY-020` | **Fail** | `F-STORY-020-001` (Med), `F-STORY-020-002` (Med) | `/reload` silently succeeds on invalid `models.json`; `/reload` does not auto-migrate legacy Pi key names (`selectUp`) on disk | Fix Wave 2 (not yet filed) |
| `STORY-035` | **Fail** | `F-STORY-035-002` (High), `F-STORY-035-003/004` (Med) | Enabled MCP servers stay stuck in `starting` while TUI is idle (and in `-p /mcp`), hiding `Tools` until first prompt or manual reconnect | Fix Wave 2 (not yet filed) |
| `STORY-036` | **Fail** | `F-STORY-036-001` (High), `F-STORY-036-002/003` (Med) | Pressing `Ctrl+O` permanently degrades `[codemode]` tool blocks to raw escaped JSON and erases nested tool call traces | Fix Wave 2 (not yet filed) |
| `STORY-037` | Pass w/ High | `F-037-01` (High), `F-037-02` (Med) | `typo install ./local-pkg -l` succeeds in untrusted workspace (creating `.pi/settings.json`), while `typo remove -l` fails with untrusted error | Fix Wave 2 (not yet filed) |
| `STORY-041` | Pass w/ High | `F-041-01` (High), `F-041-03` (Med) | Extension shortcut conflict warnings (`ctrl+p`/`ctrl+y`) print before alt-screen and vanish; ext-to-ext `alt+r` collision emits no warning | Fix Wave 2 (not yet filed) |
| `STORY-042` | Pass w/ High | `F-042-01` (High) | In `--offline` mode, `/bug` Step 4 defaults to `Upload Report`, which errors and aborts the entire 4-step wizard, discarding user input | Fix Wave 2 (not yet filed) |

---

## Story Results Detail

*\* `Fail → Fixed*` indicates an initially failing story whose High-severity / primary failure findings were resolved in Fix Wave 1 (core regressions verified by `tests/slash_commands.rs::ux_walker_regressions_fixed_under_kitty_protocol`; full per-story re-walk queued).*

| Story | Title | Mode | Status | Findings | Fixed (W1) | Issues | Notes |
|-------|-------|------|--------|---------:|-----------:|-------:|-------|
| `STORY-001` | First-Run Fullscreen Launch & Color Mode Onboarding … | `kitty-pty` | Fail → Fixed* | 3 | 3 | 0 | Wave 1 fixed 3/3; 0 open |
| `STORY-002` | Onboarding Bypass & Saved Theme Persistence Across L… | `tmux` | Pass | 3 | 1 | 0 | Wave 1 fixed 1/3; 2 Low open |
| `STORY-003` | Welcome Card Responsive Layout Across Wide, Standard… | `tmux` | Pass | 2 | — | 0 | 2 Low open |
| `STORY-004` | Switching Themes via `/theme` Direct Command, Intera… | `kitty-pty` | Fail → Fixed* | 3 | 2 | 0 | Wave 1 fixed 2/3; 1 Low open |
| `STORY-005` | CLI Theme Overrides (`--use-theme`, Custom `.json` v… | `tmux` | Pass | 1 | — | 0 | 1 Low open |
| `STORY-006` | Fullscreen vs Regular TUI Mode (`--tui-mode regular`… | `kitty-pty` | Fail → Fixed* | 2 | 1 | 0 | Wave 1 fixed 1/2; 1 Low open |
| `STORY-007` | First-Time API Key Setup via `/provider` & `/setup` … | `kitty-pty` | Fail → Fixed* | 3 | 1 | 0 | Wave 1 fixed 1/3; 1 Med open; 1 Low open |
| `STORY-008` | Adding a Local/Self-Hosted Custom Provider with the … | `kitty-pty` | Fail → Fixed* | 3 | 3 | 0 | Wave 1 fixed 3/3; 0 open |
| `STORY-009` | Adding a Newly Released Model via the Add Model Wiza… | `kitty-pty` | Fail → Fixed* | 3 | 3 | 0 | Wave 1 fixed 3/3; 0 open |
| `STORY-010` | Fuzzy Model Search, Scoped/All Toggle, Default Savin… | `kitty-pty` | Fail | 3 | 1 | 0 | Wave 1 fixed 1/3; 1 High open; 1 Med open |
| `STORY-011` | Curating a Cycling Scope with `/scoped-models`, Fast… | `kitty-pty` | Warn | 4 | — | 0 | 3 Med open; 1 Low open |
| `STORY-012` | Account OAuth Sign-In, Cloud Auth Multi-Step Flows &… | `kitty-pty` | Fail | 4 | 1 | 0 | Wave 1 fixed 1/4; 1 High open; 1 Med open; 1 Low open |
| `STORY-013` | Headless Model Discovery, CLI Run Overrides & `typo … | `cli` | Warn | 2 | — | 0 | 1 Med open; 1 Low open |
| `STORY-014` | Core Interactive Turn, Footer Telemetry, `/copy` & C… | `kitty-pty` | Fail | 5 | — | 0 | 2 High open; 2 Med open; 1 Low open |
| `STORY-015` | Multi-Line Editing, Word/Line Navigation, Kill Ring,… | `kitty-pty` | Fail → Fixed* | 3 | 1 | 0 | Wave 1 fixed 1/3; 1 Med open; 1 Low open |
| `STORY-016` | Autocomplete Menus: Slash Commands, Argument Complet… | `kitty-pty` | Fail | 3 | — | 0 | 2 Med open; 1 Low open |
| `STORY-017` | Live Streaming Turn Interaction: Steering, Follow-Up… | `kitty-pty` | Warn | 2 | — | 0 | 1 Med open; 1 Low open |
| `STORY-018` | Inline Shell Execution (`!` vs `!!`) & `Esc` Draft C… | `kitty-pty` | Fail → Fixed* | 3 | 1 | 0 | Wave 1 fixed 1/3; 2 Med open |
| `STORY-019` | Fullscreen Viewport Navigation, Transcript Search, M… | `kitty-pty` | Fail → Fixed* | 3 | 1 | 0 | Wave 1 fixed 1/3; 1 Med open; 1 Low open |
| `STORY-020` | Built-In Help, Hotkeys, `/debug`, Custom `keybinding… | `kitty-pty` | Fail | 4 | 1 | 0 | Wave 1 fixed 1/4; 2 Med open; 1 Low open |
| `STORY-021` | Named Persistent Session Lifecycle, Live Stats, Rese… | `kitty-pty` | Warn | 5 | — | 0 | 3 Med open; 2 Low open |
| `STORY-022` | Searching, Organizing, Pruning & Resuming Sessions i… | `kitty-pty` | Fail → Fixed* | 5 | 3 | 0 | Wave 1 fixed 3/5; 2 Low open |
| `STORY-023` | Branching, Labeling, Filtering & Summarizing Handoff… | `kitty-pty` | Fail → Fixed* | 6 | 3 | 0 | Wave 1 fixed 3/6; 1 Med open; 2 Low open |
| `STORY-024` | Spawning Parallel Experiments with `/fork`, `/clone`… | `kitty-pty` | Fail → Fixed* | 3 | 2 | 0 | Wave 1 fixed 2/3; 1 Low open |
| `STORY-025` | Manual Context Compaction with Custom Instructions (… | `kitty-pty` | Warn | 3 | — | 0 | 2 Med open; 1 Low open |
| `STORY-026` | Exporting, Importing & Sharing Sessions (`/export`, … | `kitty-pty` | Fail → Fixed* | 2 | 1 | 0 | Wave 1 fixed 1/2; 1 Low open |
| `STORY-027` | Filtering, Cycling, and Persisting Core Preferences … | `kitty-pty` | Pass | 4 | 2 | 0 | Wave 1 fixed 2/4; 2 Low open |
| `STORY-028` | Navigating `/settings` Submenus: Warnings, Per-Model… | `kitty-pty` | Pass | 4 | 1 | 0 | Wave 1 fixed 1/4; 1 Med open; 2 Low open |
| `STORY-029` | Project Trust Lifecycle: Startup Prompt, `/trust`, C… | `kitty-pty` | Pass | 2 | 1 | 0 | Wave 1 fixed 1/2; 1 Med open |
| `STORY-030` | Environment Variable Isolation & Precedence (`TYPO_A… | `kitty-pty` | Pass | 2 | — | 0 | 1 Med open; 1 Low open |
| `STORY-031` | Corrupt Config & Legacy Migration Resilience (`setti… | `kitty-pty` | Fail → Fixed* | 4 | 2 | 0 | Wave 1 fixed 2/4; 2 Low open |
| `STORY-032` | Execute Built-in Coding Tools and Toggle Output Expa… | `kitty-pty` | Pass | 3 | 1 | 0 | Wave 1 fixed 1/3; 1 Low open; 1 Sugg open |
| `STORY-033` | Restrict Model Tool Visibility with CLI Filtering Fl… | `cli` | Pass | 1 | — | 0 | 1 Low open |
| `STORY-034` | Manage Stdio & Streamable HTTP MCP Servers via `typo… | `cli` | Pass | 1 | — | 0 | 1 Low open |
| `STORY-035` | Manage Live MCP Servers, Exposure Modes & Reconnect … | `kitty-pty` | Fail | 5 | 2 | 0 | Wave 1 fixed 2/5; 1 High open; 2 Med open |
| `STORY-036` | Discover Deferred Tools via `tool_search` and Orches… | `kitty-pty` | Fail | 4 | — | 0 | 1 High open; 2 Med open; 1 Low open |
| `STORY-037` | Install, inspect, update-validate, and remove a loca… | `cli` | Pass | 4 | — | 0 | 1 High open; 1 Med open; 2 Low open |
| `STORY-038` | Toggle global and project-local resources in the `ty… | `kitty-pty` | Pass | 3 | — | 0 | 2 Med open; 1 Low open |
| `STORY-039` | Load, suppress, and invoke skills and prompt templat… | `kitty-pty` | Pass | 4 | — | 0 | 1 Med open; 3 Low open |
| `STORY-040` | Inspect and override project context files and syste… | `kitty-pty` | Pass | 2 | — | 0 | 2 Low open |
| `STORY-041` | Run a JS/TS extension with custom slash command, cus… | `kitty-pty` | Pass | 4 | 1 | 0 | Wave 1 fixed 1/4; 1 High open; 1 Med open; 1 Low open |
| `STORY-042` | Review release notes with `/changelog` and file a `/… | `kitty-pty` | Pass | 4 | 2 | 0 | Wave 1 fixed 2/4; 1 High open; 1 Low open |
| `STORY-043` | Print Mode Piping, `@file` Attachments & Multi-Messa… | `cli` | Warn | 1 | — | 0 | 1 Med open |
| `STORY-044` | Structured NDJSON Event Stream Lifecycle (`--mode js… | `cli` | Warn | 2 | — | 0 | 1 Med open; 1 Low open |
| `STORY-045` | Duplex JSONL RPC Worker Lifecycle, Concurrency & Ses… | `cli` | Warn | 2 | — | 0 | 2 Low open |
| `STORY-046` | Headless CLI Utility Flags, Argument Parsing & Offli… | `cli` | Warn | 1 | — | 0 | 1 Low open |
| `STORY-047` | Embeddable In-Process Rust SDK (`AgentBuilder`, `Cus… | `sdk` | Pass | 1 | — | 0 | 1 Low open |
| `STORY-048` | Kitty Keyboard Protocol End-to-End Across Onboarding… | `kitty-pty` | Pass | 2 | — | 0 | 1 Med open; 1 Low open |
| `STORY-049` | Standard VT100 / xterm `modifyOtherKeys` Fallback In… | `tmux` | Pass | 1 | — | 0 | 1 Med open |
| `STORY-050` | Narrow Terminal & Live `SIGWINCH` Resize Stress Test… | `kitty-pty` | Pass | 3 | 1 | 0 | Wave 1 fixed 1/3; 1 Med open; 1 Low open |
| `STORY-051` | Signal Handling & Clean Terminal Teardown (`SIGTERM`… | `kitty-pty` | Pass | 0 | — | 0 | Clean walk (0 findings) |
| `STORY-052` | Zero-Config Recovery, Dead-End Prevention & Offline … | `kitty-pty` | Fail → Fixed* | 6 | 5 | 0 | Wave 1 fixed 5/6; 1 Low open |
| `STORY-053` | Cross-Platform Key Labels, Negotiation Fragment Time… | `kitty-pty` | Pass | 1 | 1 | 0 | Wave 1 fixed 1/1; 0 open |

---

## Run History

| Run | Date | Walked | Passed | Warned | Failed (Initial) | Fixed (Wave 1) | Issues | Notes |
|----:|------|-------:|-------:|-------:|-----------------:|---------------:|-------:|-------|
| 1 | 2026-11-28 | 53 | 22 | 9 | 22 *(15 resolved in Wave 1)* | 48 *(+1 bonus)* | 0 | Full 53-story Kitty/VT100/tmux/CLI/SDK + mock SSE walk; live OpenRouter DeepSeek pass queued |

---

*Generated by `/ux-walker` — 2026-11-28T22:47:36Z*
