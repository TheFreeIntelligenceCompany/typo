# Walk Report — STORY-053 (`TMP-09-6`)

**Title:** Cross-Platform Key Labels, Negotiation Fragment Timeouts & Non-TTY Degradation
**Topic:** `09-terminal-compatibility-and-edge-cases`
**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
**Terminal Driver:** macOS Kitty PTY (`100x45`, `100x30`), WSL-env PTY (`WSL_DISTRO_NAME=Ubuntu`), zero-ioctl PTY (`COLUMNS=72`, `LINES=22`), and non-TTY piped invocations (`subprocess.PIPE`)
**Result:** `pass` (with 1 medium discoverability finding)

## Step-by-Step Execution & Screen Audit

1. **Step 1 — Platform Shortcut Presentation (`/hotkeys`) & Legacy `keybindings.json` Migration (`screens/step-1a..1d-*.txt`)**
   - On macOS (`step-1a-hotkeys-macos-ready.txt`), `/hotkeys` rendered `Option` for every Alt-based shortcut (`Option+Left`, `Option+Right`, `Option+B`, `Option+F`, `Ctrl+Option+]`, `Option+Enter`, `Option+Up`, `Option+Backspace`, `Option+D`, `Option+Delete`, `Option+Y`) with zero raw `Alt+` labels.
   - Legacy `keybindings.json` (`{"selectUp": "alt+k", "newLine": "ctrl+j"}`) auto-migrated cleanly on disk to `{"tui.input.newLine": "ctrl+j", "tui.select.up": "alt+k"}` and `/hotkeys` immediately reflected `Ctrl+J` for `New line` (`step-1d-hotkeys-legacy-ready.txt`).
   - **Observed discoverability issue (`F-053-001`):** Across both macOS (`step-1a-hotkeys-macos-ready.txt`) and `WSL_DISTRO_NAME=Ubuntu` (`step-1c-hotkeys-wsl-ready.txt`), `/hotkeys` completely omits the clipboard image-paste shortcut (`app.clipboard.pasteImage` — `Ctrl+V` on macOS/Linux, `Alt+V` on Windows/WSL), so users cannot discover image pasting or inspect the WSL `Alt+V` binding from `/hotkeys`.
   - Geometry audit: **clean** (`issues: []`).

2. **Step 2 — Fragmented Negotiation Prefix Timeout (`>150ms`) & Split-Read Multibyte UTF-8 (`screens/step-2-fragmented-csi-and-split-utf8.txt`)**
   - Immediately after startup probe `\x1b[>7u\x1b[?u\x1b[c`, sent bare incomplete `\x1b[` and paused `280ms` (> `150ms` `FRAGMENT_TIMEOUT`). Input state machine flushed cleanly without stalling.
   - Sent normal ASCII `ok `, followed by 3-byte CJK `日` (`\xe6\x97` + 40ms + `\xa5`) and 4-byte emoji `🚀` (`\xf0\x9f` + 40ms + `\x9a\x80`) split across separate PTY writes.
   - Editor rendered exact `ok 日🚀` cleanly on row 27 with zero `\ufffd` replacement characters (`step-2-fragmented-csi-and-split-utf8.txt`).
   - Geometry audit: **clean** (`issues: []`).

3. **Step 3 — `COLUMNS`/`LINES` Fallback When `TIOCSWINSZ` Is `0x0` (`screens/step-3-columns-lines-72x22.txt`)**
   - Opened PTY with `ioctl(TIOCSWINSZ, 0, 0)` and set `COLUMNS=72`, `LINES=22`.
   - Typo honored `72x22` cleanly: Welcome Card rendered an exact 72-column rounded box (`box_span_cols: 72`), footer anchored cleanly on rows 21–22, and `/quit` exited with status `0`.
   - Geometry audit: **clean** (`issues: []`).

4. **Step 4 — Non-TTY Automatic Print Mode & `--mode rpc` `@file` Rejection (`screens/step-4a..4c-*.txt`)**
   - `printf 'hello from non-tty pipe\n' | typo --offline` (`step-4a-nontty-offline-output.txt`): exited with code `1`, printed clean plain-text error (`No API key found for the selected model...`), and emitted **zero** escape bytes (`\x1b` completely absent — no `\x1b[?1049h`, `\x1b[>7u`, `\x1b[?2004h`, or mouse sequences).
   - `printf 'Summarize README\n' | typo` against `MockOpenAIServer` (`step-4b-nontty-mock-reply.txt`): exited with code `0`, printed plain-text LLM reply (`Mock reply to: ...`), and emitted **zero** escape bytes (`\x1b` completely absent).
   - `typo --mode rpc @README.md` (`step-4c-rpc-atfile-error.txt`): exited with code `1` and exact error `Error: @file arguments are not supported in RPC mode`.

## Flow Log
- **Steps specified vs actual:** All 4 story steps + legacy keybinding migration + split UTF-8 + RPC `@file` edge cases walked cleanly.
- **Discoverability gap:** `app.clipboard.pasteImage` (`Ctrl+V` / `Alt+V`) is omitted from `/hotkeys` (`F-053-001`).
