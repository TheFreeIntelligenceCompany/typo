# Walk Report — STORY-049 (`TMP-09-2`)

**Title:** Standard VT100 / xterm `modifyOtherKeys` Fallback Inside a Real `tmux` Session
**Topic:** `09-terminal-compatibility-and-edge-cases`
**Binary:** `/Users/dennison/develop/pi-port/target/release/typo`
**Terminal Driver:** VT100/tmux PTY (`100x30`, `TERM=tmux-256color`, `TMUX=...`) + real `tmux 3.6a` session (`typo-ux-story049`, killed after run)
**Result:** `pass` (with 1 medium UX finding)

## Step-by-Step Execution & Screen Audit

1. **Steps 1–2 — Multiplexer Detection, `modifyOtherKeys` Fallback & Button-Only Mouse Tracking (`screens/step-1-vt100-tmux-startup.txt`)**
   - Startup sent `\x1b[>7u\x1b[?u\x1b[c`; PTY replied with Primary DA `\x1b[?62;4;52c` (no Kitty reply). Typo immediately emitted `\x1b[>4;2m` (`modifyOtherKeys` level 2).
   - Fullscreen entry emitted button-only SGR mouse tracking `\x1b[?1000h\x1b[?1006h` and did **not** emit any-event (`\x1b[?1003h`) or button-motion (`\x1b[?1002h`) tracking.
   - Alternate multiplexer checks confirmed identical button-only `\x1b[?1000h\x1b[?1006h` under `ZELLIJ=0` and `STY=1234.pts` / `TERM=screen-256color`; `--tui-mode regular` skipped `\x1b[?1049h` and mouse tracking altogether; `TERM=dumb` with no DA1 reply stayed immediately responsive to typing.
   - Geometry audit: **clean** (`issues: []`).

2. **Step 3 — VT100 Navigation, Autocomplete & Standalone `Esc` (`screens/step-3a..3e-*.txt`)**
   - Typed `/th`: slash autocomplete popup rendered cleanly above the footer showing `→ theme`, `thinking`, and matching skill (`step-3a-autocomplete-popup.txt`).
   - `Tab` completed `/theme` without submitting (`step-3b-after-tab.txt`); `\r` opened `/theme` (`step-3c-theme-open.txt`).
   - Both standard CSI (`\x1b[B`/`\x1b[A`) and SS3 (`\x1bOB`/`\x1bOA`) arrow sequences navigated the theme picker cleanly (`step-3d-theme-csi-ss3-down.txt`), and standalone `Esc` (`\x1b`) cancelled back to the editor with the original theme intact (`step-3e-theme-esc-cancel.txt`).
   - Geometry audit: **clean** (`issues: []`).

3. **Step 4 — Word Movement & Newlines Under `modifyOtherKeys` (`screens/step-4-editor-word-move-and-newlines.txt`)**
   - Typed `alpha beta`, jumped word-left with legacy `ESC b` (active because Kitty is disabled), inserted `X` → `alpha Xbeta`, jumped word-right with `\x1b[1;3C`, inserted newline via `Ctrl+J` (`\n`) + `line2`, and inserted newline via `modifyOtherKeys` Shift+Enter (`\x1b[27;2;13~`) + `line3`.
   - Geometry audit: **clean** (`issues: []`).

4. **Step 5 — SGR Mouse Wheel Scrolling (`screens/step-5a..5c-*.txt` + multi-turn verification)**
   - In a real multi-turn transcript (6 turns overflowing 24 rows), SGR wheel up (`\x1b[<64;20;10M`) scrolled cleanly up to the Welcome Card and SGR wheel down (`\x1b[<65;20;10M`) scrolled smoothly back down to Turn 5, with zero garbage CSI characters inserted into the editor.
   - **Observed UX issue (`F-049-001`):** After running `/hotkeys` in a 30-row terminal (`step-5a-before-wheel-scroll.txt`), the top of the `/hotkeys` output overflowed above row 1; sending SGR wheel up (`\x1b[<64;20;10M`) immediately dismissed `/hotkeys` back to the Welcome Card (`step-5b-after-wheel-up.txt`), and scrolling back down (`\x1b[<65;20;10M`) could not restore `/hotkeys` (`step-5c-after-wheel-down.txt`).

5. **Step 6 — Fullscreen Exit & Teardown Byte Stream**
   - `/quit\r` exited with status `0` and emitted the complete teardown sequence:
     - Reverse-order mouse disable: `\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l`
     - Autowrap re-enabled: `\x1b[?7h`
     - SGR reset & cursor visible: `\x1b[0m` + `\x1b[?25h`
     - Bracketed paste off & leave alt screen: `\x1b[?2004l` + `\x1b[?1049l`
     - Kitty pop & `modifyOtherKeys` off: `\x1b[<u` + `\x1b[>4;0m`

6. **Step 7 — Real `tmux 3.6a` End-to-End Session (`screens/step-7a..7g-*.txt`)**
   - Created detached `100x30` tmux session `typo-ux-story049`, printed `PRE_LAUNCH_MARKER_049` (`step-7a-real-tmux-prelaunch.txt`), launched `typo` (`step-7b-real-tmux-running.txt`), drove `/th` + `Tab` + `Enter` → `/theme` (`step-7c-real-tmux-theme.txt`), `Down`/`Up`/`Escape` back to editor (`step-7d-real-tmux-after-esc.txt`), `/settings` + `Down` + `Escape` (`step-7e-real-tmux-settings.txt`), and `/quit` + `Enter`.
   - Verified via `tmux capture-pane -p` that `PRE_LAUNCH_MARKER_049` and the shell prompt were restored cleanly (`step-7f-real-tmux-post-exit.txt`) and subsequent shell command `echo POST_EXIT_ALIVE_049` executed normally (`step-7g-real-tmux-shell-alive.txt`).
   - Killed `typo-ux-story049` cleanly (`tmux ls` confirmed no server running).

## Flow Log
- **Steps specified vs actual:** 6 VT100 PTY steps + real `tmux` session walk + 4 alternate multiplexer/mode checks. All core terminal fallback and tmux restoration paths passed cleanly.
- **Friction observed:** `/hotkeys` output cannot be scrolled upward with the mouse wheel when it overflows a 30-row terminal; scrolling up wipes `/hotkeys` back to the Welcome Card (`F-049-001`).
