# Walk Report — STORY-051 (`TMP-09-4`)

**Title:** Signal Handling & Clean Terminal Teardown (`SIGTERM`, `SIGHUP`, Double `Ctrl+C`, Empty `Ctrl+D`)
**Topic:** `09-terminal-compatibility-and-edge-cases`
**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
**Terminal Driver:** `80x24` fullscreen PTY with pre/post `termios.tcgetattr` snapshots, Kitty (`\x1b[?7u`) and VT100/`modifyOtherKeys` (`\x1b[?0u`), `MockOpenAIServer`, and direct `SIGTERM`/`SIGHUP` injection
**Result:** `pass` (0 findings)

## Step-by-Step Execution & Screen Audit

1. **Run A — Single vs Double `Ctrl+C` (Kitty Active) (`screens/step-1a-runA-draft.txt`, `screens/step-1b-runA-cleared.txt`)**
   - Completed one mock turn so a session file existed on disk, then typed `partial prompt` (`step-1a-runA-draft.txt`).
   - First `Ctrl+C` (`0x03`) cleared the draft cleanly and kept Typo running (`step-1b-runA-cleared.txt`).
   - Waited `650ms` (> 500ms window) and sent `Ctrl+C`: Typo remained running (window expired as expected).
   - Waited `600ms`, then sent two `Ctrl+C` presses `150ms` apart (< 500ms window): Typo exited cleanly with status `0` and printed `To resume this session:`.
   - Teardown stream verified: mouse off (`\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l`), autowrap on (`\x1b[?7h`), SGR reset (`\x1b[0m`), cursor visible (`\x1b[?25h`), bracketed paste off (`\x1b[?2004l`), alt screen off (`\x1b[?1049l`), Kitty stack popped exactly **once** (`\x1b[<u`), no `\x1b[>4;0m`.
   - Post-exit `tcgetattr` matched pre-launch exactly (`ICANON=True, ECHO=True, ISIG=True, raw_lflag=1483`).
   - Geometry audit: **clean**.

2. **Run B — `Ctrl+D` Non-Empty vs Empty (VT100 / `modifyOtherKeys`) (`screens/step-2a-runB-ctrld-nonempty.txt`, `screens/step-2b-runB-empty-before-ctrld.txt`)**
   - Typed `hello`, moved cursor left twice (`hel|lo`), sent `Ctrl+D` (`0x04`): forward-deleted `l` to `helo` (`step-2a-runB-ctrld-nonempty.txt`) and stayed running.
   - Cleared editor to empty (`step-2b-runB-empty-before-ctrld.txt`) and sent `Ctrl+D`: exited cleanly with status `0`, emitted full teardown including `\x1b[<u` and `\x1b[>4;0m`, and restored `termios` identically.
   - Geometry audit: **clean**.

3. **Run C — `SIGTERM` Teardown (Idle Double-Signal, Mid-Turn Stream, and Print Mode) (`screens/step-3a-runC1-before-sigterm.txt`, `screens/step-3b-runC2-mid-stream.txt`)**
   - **Run C1 (Idle + double rapid `SIGTERM`):** Sent two `SIGTERM` signals 10ms apart after a session turn. Exited cleanly with status `0`, intentionally suppressed `To resume this session:`, emitted `\x1b[<u` exactly **once** (idempotent), emitted complete mouse/paste/autowrap/cursor/alt-screen teardown, and restored `termios`.
   - **Run C2 (Mid-turn `SLOW_STREAM`):** Started streaming response (`step-3b-runC2-mid-stream.txt`, spinner `⠋ Working`), sent `SIGTERM`. Aborted HTTP stream cleanly and exited in `0.285s` with status `0`, complete teardown, and restored `termios`.
   - **Run C3 (Print mode `typo -p "SLOW_STREAM"`):** Sent `SIGTERM` mid-stream; exited with exact status `143` (`128 + 15`).

4. **Run D — `SIGHUP` Inside Nested `/settings` Picker (`screens/step-4-runD-settings-before-sighup.txt`)**
   - Opened `/settings` (`step-4-runD-settings-before-sighup.txt`), then sent `SIGHUP`.
   - Unwound the nested selector and outer fullscreen terminal cleanly, exited with status `0`, emitted the full teardown sequence (including exactly 1 `\x1b[<u`), and restored `termios` (`ICANON=True, ECHO=True`).
   - Geometry audit: **clean**.

## Flow Log
- **Steps specified vs actual:** All 4 primary runs (6 total signal/exit sub-cases) executed cleanly on first attempt with zero hangs, zero panics, zero leaked raw mode, and exact exit codes.
