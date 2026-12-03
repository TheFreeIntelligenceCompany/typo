# Deep Live OpenRouter Verification 2 & New-User Clarity Audit

**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`  
**Driver:** `PtySession(protocol="kitty")` against live OpenRouter (`deepseek/deepseek-chat` and `deepseek/deepseek-v3.2`)  
**Security:** API key read strictly in Python memory; **0 API key leaks** across all screen captures, JSON files, and reports. `/provider` API key input masked every character with `•`.

---

## Summary Table

| # | Area | Status | Key Result |
|---|------|--------|------------|
| 1 | Cold-Start New-User Golden Path (`0 → productive`) | **PASS (with UX findings)** | Color Mode Picker live previews (Obsidian/Ember/Nord/Paper/System + Esc revert), Welcome Card, `/help`, `/provider` masked OpenRouter key, `/model` → `deepseek/deepseek-chat`, `@hello.py` Tab completion + live DeepSeek reply (`"Hello, World!"`), `/exit` (rc `0`). |
| 2 | `/scoped-models` + Live `Ctrl+P` / `Shift+Ctrl+P` Cycling | **PASS** | `Ctrl+X` clear all → enabled `deepseek/deepseek-chat` + `deepseek/deepseek-v3.2` → `Ctrl+S` saved `enabledModels` → `Ctrl+P` / `Shift+Ctrl+P` cycled cleanly across both live models (`MANGO`, `PAPAYA`) with footer context & thinking updates. |
| 3 | `/settings` Deep Exercise + Regular↔Fullscreen + Automatic Theme | **PASS (with bugs)** | Toggled Editor padding (`0→1→2`), Quiet startup (`true`), Double-escape (`fork`), Per-Model Thinking 2-step (`deepseek-v3.2 → medium`), Theme `automatic` (`paper/obsidian`), and live `fullscreen ↔ regular ↔ fullscreen` restoring 100% Obsidian canvas (`rgb(0,0,0)`). Found bugs in regular mode rendering & automatic theme defaults. |
| 4 | Live JS Extension Tool + Slash Command (`-e`) | **PASS (with bug)** | `get_release_code` called live by DeepSeek (`REL-909`), `/ping` registered in autocomplete, `pi.sendMessage({display:true})` persisted `PONG_EXT_MSG`. **Bug:** `ctx.ui.notify("PONG_EXT", "info")` vanished immediately from screen after command completion. |
| 5 | `typo config` TUI + `install`/`list`/`remove` + `auth check`/`print-api-key` | **PASS (with UX findings)** | `install ./local-pkg`, `list`, `config --approve` (arrows, filter, `Space` toggle, `Tab` Global↔Project Local, `Esc` exit `0`), `remove ./local-pkg`, `auth check --provider openrouter --json` (rc `0`, `"status": "ready"`), `auth print-api-key` (rc `0`, exact match in memory). |
| 6 | Narrow Terminal (`50x22`) + `Ctrl+Shift+F` Search + Resize + Error Clarity | **PARTIAL / FAIL (Error Clarity)** | `50x22` compact header, live DeepSeek streaming, `Ctrl+Shift+F` search (`ZEPHYR`, `1/2 → 2/2`, `Esc`), and `50x22 → 120x36` resize all passed cleanly. **Failed Error Clarity Audit:** `/xyz` sent to LLM instead of rejected; bad API key dumped raw JSON `401`; `/copy` & `/thinking bogus` rendered duplicated editor boxes. |

---

## Bugs Worth Fixing (Prioritized)

### 1. [HIGH] Unknown slash commands (`/xyz`, `/version`) are silently sent to the LLM as chat prompts
- **Observed:** Typing `/xyz` (`13f_err_unknown_xyz.txt`) or `/version` (`09h1_tui_mode_fullscreen_in_settings.txt`) does not produce an unknown-command error. Typo submits it as a normal user message to the provider — burning API tokens and causing the model to run shell commands (in Suite 3, DeepSeek executed `[bash] /version` → exit 127; in Suite 6, `/xyz` hit OpenRouter and returned HTTP 401).
- **Fix:** Reject unrecognized leading `/<word>` commands locally with:
  `Unknown command "/xyz". Type /help to see available commands.` (only bypassing if escaped or clearly a multi-segment filesystem path).

### 2. [HIGH] Invalid OpenRouter API key (`401`) dumps raw provider JSON with no actionable guidance
- **Observed:** Both `typo -p` and interactive mode print `401: {"message":"User not found.","code":401}` (`suite6_results.json`, `13f_err_unknown_xyz.txt`). A first-time user cannot tell this means their API key is wrong/expired or how to update it.
- **Fix:** Translate 401/403 responses into clear guidance:
  `Authentication failed for openrouter (HTTP 401). Check your API key with /provider or OPENROUTER_API_KEY.` (with the raw provider message as secondary detail).

### 3. [MEDIUM] `/copy` and `/thinking bogus` render a duplicated/stacked editor box on error
- **Observed:** Running `/copy` on an empty session (`13c_err_empty_copy.txt`) or `/thinking bogus` (`13e_err_invalid_thinking.txt`) leaves the submitted input box (`─── /copy ───`) rendered directly above the error line and above a second empty input box (`─── ───`), unlike `/fork`, `/tree`, and `/theme bogus` which clear cleanly.
- **Fix:** Clear the submitted input box before displaying inline command errors so all slash command errors share one clean layout.

### 4. [MEDIUM] `ctx.ui.notify()` from JS extension slash commands vanishes immediately
- **Observed:** When `/ping` calls `ctx.ui.notify("PONG_EXT", "info")`, `PONG_EXT` is written to the PTY stream (`raw_log`) but disappears from the screen almost immediately after command completion (`10c2_ext_ping_result.txt`, `10c3_diag_ping_notify.txt`). Calling `pi.sendMessage({ customType: "ping", content: "PONG_EXT_MSG", display: true })` persists cleanly (`10c4_diag_ping_sendmsg.txt`).
- **Fix:** Keep extension `ctx.ui.notify()` output visible (in transcript or as a persistent toast banner that survives post-command redraws).

### 5. [MEDIUM] Regular TUI mode stacks duplicate spinner/divider lines and drops Obsidian canvas in overlays
- **Observed:** After live-switching `TUI mode` from `fullscreen` → `regular` (`09g2b_regular_mode.txt`, `09h1_tui_mode_fullscreen_in_settings.txt`):
  1. During a turn in `regular` mode, the `Working` spinner stacked 8 separate lines and 5 duplicate horizontal `───` dividers instead of redrawing in place.
  2. Opening `/settings` while in `regular` mode entered alt-screen with `default` background instead of painting the active `obsidian` (`rgb(0,0,0)`) canvas (`09h2_fullscreen_restored.txt`).
- **Fix:** Repair cursor-up/erase-below redraws in regular mode and apply the active theme's canvas background inside alt-screen overlays regardless of `tuiMode`.

### 6. [MEDIUM] Automatic Theme initializes both Light & Dark slots to the current theme (`obsidian/obsidian`)
- **Observed:** Choosing `automatic` in `/settings → Theme` while using `obsidian` pre-fills both `Light theme` and `Dark theme` with `obsidian` (`09f4_theme_automatic_config.txt`). Clicking `Apply` saves `"theme": "obsidian/obsidian"` unless the user manually changes Light theme to `paper`.
- **Fix:** Default `Light theme` to `paper` and `Dark theme` to `obsidian` (keeping the current theme in whichever polarity matches it).

---

## New-User Clarity & Discoverability Improvements

1. **`/model` `Enter` vs `Ctrl+S` default-persistence surprise (S1):** Saving an OpenRouter key via `/provider` auto-persists `"defaultModel": "moonshotai/kimi-k2.6"`. When a new user runs `/model` → `deepseek/deepseek-chat` → `Enter`, `settings.json` stays `kimi-k2.6`, and the confirmation only prints `Model: deepseek/deepseek-chat` without mentioning it's session-only (`05a_model_picker.txt`, `05c_model_selected.txt`). Recommend either persisting on `Enter` or stating `(this session — press Ctrl+S in /model to save as default)`.
2. **First-run `fd`/`ripgrep` download swallows early input & scrolls Welcome Card border (S1, S4):** On an empty `TYPO_AGENT_DIR`, downloading `fd`/`ripgrep` prints raw status lines at rows 32–34 before the editor appears, scrolling the top border of the Welcome Card off-screen (`02_welcome_card.txt`, `10b_ext_ping_autocomplete.txt`) and dropping early keystrokes.
3. **`Ctrl+P` cycling leaves Welcome Card `Model:` line stale & `/scoped-models` lacks purpose copy (S2):** Pressing `Ctrl+P` updates the footer but not row 05 of the Welcome Card (`08a_ctrl_p_to_v32.txt`). Also `/scoped-models` opens with 200+ checked models and no subtitle explaining that checked models control `Ctrl+P` / `Shift+Ctrl+P` cycling, and `/scoped-models` is missing from `/help` (`03b_help_output.txt`, `07b_scoped_models_open.txt`).
4. **`typo config` ignores active theme, uses `.pi/settings.json` branding, and displays deep `../../../` paths (S5):** `typo config --approve` uses `default` background despite `theme: obsidian`, references `.pi/settings.json` in Project Local mode (and in `typo config/install/remove --help`), shows bare `>` for both filter input and selection cursor, and displays local packages as `../../../../../../../private/var/...` which clips `(user` at col 120 (`11a_config_open.txt`, `11e_config_tab_local.txt`).
5. **Copy & polish details across screens (S1–S6):**
   - Welcome Card quick-hint bar (`/provider setup  /model switch/add  /theme colors  @ files  ! shell`) omits `/help`.
   - `/help` lists `/theme [name]` modes without mentioning `automatic` or `<light>/<dark>` syntax.
   - Slash autocomplete displays unexplained `[t]` / `[u]` tags (`ping [t]`, `skill:mcp-builder [u]`).
   - Tool call header displays raw JSON with nulls: `[read] {"limit":null,"offset":null,"path":"hello.py"}`.
   - `/model` lists unexplained `~`-prefixed virtual aliases (`openrouter/~anthropic/claude-fable-latest`).
   - `Per-Model Thinking` Step 1 uses `>` instead of `Search:` directly above the `>` list cursor and lists non-reasoning models without noting `(no reasoning support)`.
   - `/tree` on an empty session says `No entries in session` (jargon; prefer `No conversation history yet`) and `/thinking bogus` on a non-reasoning model says `Available levels: off.` without noting that the current model does not support reasoning.
   - Wrapped `[Skills]` lines lose the 2-space hanging indent, and at 50 cols the footer model ID truncates without ellipsis (`deepseek/deepse`).
