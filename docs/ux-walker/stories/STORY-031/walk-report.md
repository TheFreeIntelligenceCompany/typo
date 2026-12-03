# Walk Report — STORY-031 (`TMP-05-5`)

- **Story:** Corrupt Config & Legacy Migration Resilience (`settings.json`, `models.json`, `auth.json`)
- **Topic:** `05-settings-trust-and-configuration`
- **Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
- **Mode:** Kitty-protocol PTY (`120x36`) + CLI subprocesses (`typo auth check`)
- **Overall Result:** **FAIL (2 high, 2 low findings — core data safety works, but fullscreen error visibility & error formatting are broken)**

## Step-by-Step Screen & CLI Audit

1. **Malformed `settings.json` Startup & Non-Clobbering (`screens/step-01.txt`, `screens/step-02.txt`, `screens/step-03.txt`)**:
   - Startup does NOT crash; raw PTY stream contains `Warning: Invalid settings file <path>/settings.json: ...` once, and Typo launches with default settings (`editorPaddingX = 0`). **However**, in fullscreen mode (`step-01.txt`), that stderr warning is printed before `\x1b[?1049h` enters the alternate screen, so the user never sees it!
   - Opening `/settings` and pressing `Space` on `Auto-compact` (`step-02.txt`), and pressing `Ctrl+T` in the editor (`step-03.txt`), both correctly refuse to overwrite `settings.json` — the original broken bytes (`{"editorPaddingX": 2, "quietStartup": `) remain 100% untouched on disk!
   - **High-severity visual/UX failure (`step-02.txt`, `step-03.txt`)**: Pressing `Space` in `/settings` abruptly kicks the user out of `/settings`, collapses the fullscreen layout to rows 0–5 (wiping the Welcome Card), and prints the parse error with autowrap disabled so every character past column 120 overwrites column 119 into unreadable text: `.../agent-bad-settings/settings.json: UnexN`!
   - Edge cases verified: zero-byte `settings.json` and UTF-8 BOM-prefixed `settings.json` load with zero warnings; JSON primitive `42` triggers `Warning: Invalid settings file ... expected a settings object`; malformed trusted project `.pi/settings.json` emits warning while preserving valid global `settings.json` (`Editor padding = 2`).
   - `geometry_audit()`: **clean** (all defects caught by visual & raw-stream inspection).
2. **Malformed `models.json` Startup & `/reload` (`screens/step-04.txt`, `screens/step-05.txt`, `screens/step-06.txt`)**:
   - Startup (`step-04.txt`) emits `models.json error: ...` in raw stream before alternate screen, so it is hidden from the user in fullscreen mode.
   - Running `/reload` while `models.json` is still broken (`step-05.txt`) prints `models.json error: Failed to parse models.json: Unexpected character: b at (1:27)\r\n\r\nFile: ...` AND THEN immediately sends `\x1b[H\x1b[2J` (full screen clear!) and redraws ONLY `Reloaded keybindings, extensions, skills, prompts, themes, and context files`! The user gets a misleading success notice with zero error visible on screen.
   - Fixing `models.json` with JSONC (`//` comment + trailing comma) and running `/reload` (`step-06.txt`) succeeds cleanly with zero `models.json error:` in raw output.
   - `geometry_audit()`: **clean**.
3. **Malformed `auth.json` via `typo auth check` (CLI subprocesses)** — All 6 cases exact match:
   - Truncated JSON (`{"openai":`), `--json` → exit `2`, stdout `{"status":"invalid","provider":"openai","reason":"invalid_state"}`.
   - Truncated JSON, plain → exit `2`, stdout `invalid`.
   - Literal `null`, default & `--no-refresh` → exit `2`, stdout `{"status":"invalid","provider":"openai","reason":"invalid_state"}`.
   - Empty 0-byte `auth.json`: default → exit `1` (`not_ready`, `credentials_not_configured`); `--no-refresh` → exit `2` (`invalid`, `invalid_state`).
4. **Legacy Config & Directory Migrations (`screens/step-07.txt`, `screens/step-08.txt`)**:
   - `tools/rg` migrated to `bin/rg` (`Migrated managed binaries tools/ → bin/`).
   - Global `commands/review.md` migrated to `prompts/review.md` (`Migrated Global commands/ → prompts/`).
   - Project `.pi/hooks/` displayed warning (`Warning: Project hooks/ directory found. Hooks have been renamed to extensions.`) and paused cleanly at `Press any key to continue...` (`step-07.txt`). Minor note: migration URLs still point to `https://github.com/earendil-works/pi/...`.
   - After pressing a key, `/settings` confirmed legacy JSON keys migrated cleanly: `Steering mode = all`, `Transport = websocket`, `Skill commands = false` (`step-08.txt`). Verified modern `steeringMode` takes precedence when both `queueMode` and `steeringMode` are present.
   - Visual catch at 120 cols: `Steering mode` description in `/settings` hard-clips mid-word (`... 'all': deliver all at o`).
   - `geometry_audit()`: **clean**.

## Flow Log

- **Steps specified vs. actual:** All 9 story steps + 7 edge/alternate checks executed cleanly; underlying file-safety and CLI exit-code resilience is strong.
- **Hesitations / Friction:**
  - As a user in default fullscreen mode, corrupt `settings.json` and corrupt `models.json` give ZERO visible warning on startup, and `/reload` actively hides the `models.json error:` behind a false-positive `Reloaded ...` message.
  - Attempting to toggle a setting while `settings.json` is malformed produces a garbled `...settings.json: UnexN` error that cannot be diagnosed without leaving Typo to run `jq`.
