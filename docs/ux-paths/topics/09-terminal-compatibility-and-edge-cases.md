# Topic 09 — Cross-Platform Terminals, Kitty/VT100/tmux & Recovery

> **Topic slug:** `09-terminal-compatibility-and-edge-cases`
> **Source basis:** `docs/ux-paths/discovery.md` (Sections 5, 7, Topic 9), `src/keyboard_protocol.rs`, `src/terminal.rs`, `src/keybindings.rs`, `src/editor.rs`, `src/footer.rs`, `src/interactive.rs`, `src/interactive/settings/theme.rs`, `src/interactive/provider_setup.rs`, `src/interactive/bug.rs`, `src/session_picker.rs`.
> **Stories:** 6 (`TMP-09-1` through `TMP-09-6` — 1 Short, 2 Medium, 3 Long)

---

### [TMP-09-1] Kitty Keyboard Protocol End-to-End Across Onboarding, Pickers, and Editor

- **Type:** Long
- **Topic:** `09-terminal-compatibility-and-edge-cases`
- **Persona:** Maya, a Rust engineer running Ghostty 1.1 / Kitty on macOS with Kitty progressive keyboard enhancement flags `7` (disambiguate escape codes, report event types, report alternate keys) and NumLock toggled on an external mechanical keyboard.
- **Goal:** Complete first-run onboarding and navigate `/provider`, `/theme`, `/settings`, `/model`, and the fullscreen editor seamlessly using full Kitty CSI `u` and CSI functional press/repeat/NumLock sequences, without key-release double-triggers or broken navigation.
- **Entry:** Launch `typo` in a fresh `100x30` PTY with an empty `TYPO_AGENT_DIR` (no `settings.json`, no `TYPO_SKIP_ONBOARDING`, no `PI_CODING_AGENT_DIR`), one configured provider key via `OPENAI_API_KEY` (or added during `/provider`), and a terminal emulator responding `\x1b[?7u` to Typo's startup probe.
- **Keyboard path:**
  - Startup handshake: Typo writes `\x1b[>7u\x1b[?u\x1b[c` → terminal replies `\x1b[?7u` (and later `\x1b[?62;4;52c`).
  - Onboarding Color Mode Picker: `\x1b[1;1:1B` (Down press), `\x1b[1;1:3B` (Down release — ignored), `\x1b[1;129:1B` (NumLock+Down press), `\x1b[1;129:3B` (NumLock+Down release — ignored), `\x1b[1;1:2A` (Up repeat), `\x1b[13;1:1u` (Enter press), `\x1b[13;1:3u` (Enter release — ignored).
  - Editor & Slash Pickers: type `/provider` + `\x1b[13;1:1u`, navigate with `\x1b[1;1:1B` / `\x1b[1;1:1A`, dismiss with `\x1b[27;1:1u` + `\x1b[27;1:3u`; repeat across `/theme`, `/settings`, `/model`, and multi-line editor movement (`\x1b[1;1:1D`, `\x1b[1;1:1C`, `\x1b[13;2:1u` Shift+Enter newline); exit with `/quit` + `\x1b[13;1:1u`.
- **Preconditions:**
  - Fresh `TYPO_AGENT_DIR` with no `settings.json`.
  - Terminal supports Kitty keyboard protocol flags `7` (`\x1b[?7u`) and sends explicit `:1` (press), `:2` (repeat), and `:3` (release) event types plus NumLock modifier bit (`128`, encoded as `129`).
  - `OPENAI_API_KEY` set in env (so `/model` has models to list), or unset initially and added via `/provider` in Step 3.
- **Steps:**
  1. **Handshake & protocol activation:** Launch `typo`. Verify stdout emits `\x1b[?1049h` (alternate screen), `\x1b[?7l` (disable autowrap), `\x1b[?2004h` (bracketed paste), and `\x1b[>7u\x1b[?u\x1b[c`. Send `\x1b[?7u` from the terminal emulator. Verify Typo does **not** send `\x1b[>4;2m` (`modifyOtherKeys`) and swallows `\x1b[?7u` (and the trailing DA reply `\x1b[?62;4;52c`) without leaking characters into the UI.
  2. **First-run Color Mode Picker navigation:** The Color Mode Picker renders with `Obsidian` pre-selected (`Obsidian`, `Ember`, `Nord`, `Paper`, `System`).
     - Send `\x1b[1;1:1B` (Down press) followed immediately by `\x1b[1;1:3B` (Down release). Selection moves once to `Ember` and live-previews the warm espresso canvas; the `:3` release does **not** advance selection to `Nord`.
     - Send `\x1b[1;129:1B` (NumLock + Down press) and `\x1b[1;129:3B` (release). `normalize_kitty_csi` strips the NumLock lock bit (`128`), advancing selection once to `Nord` (cool polar night slate).
     - Send `\x1b[1;1:2A` (Up auto-repeat) and `\x1b[1;1:3A` (release). Selection moves back up to `Ember`.
     - Send `\x1b[13;1:1u` (Kitty Enter press) and `\x1b[13;1:3u` (Enter release). `ember` is persisted to `settings.json`, the picker closes cleanly, and the release event does not submit an empty prompt in the editor.
  3. **`/provider` hub:** In the fullscreen editor, type `/provider` and press `\x1b[13;1:1u` (followed by `\x1b[13;1:3u`). The 4-option **Provider & Model Setup** hub opens. Press `\x1b[1;1:1B`, `\x1b[1;1:2B` (repeat), `\x1b[1;129:1A` (NumLock+Up), verifying each moves the highlight by exactly one row and `:3` releases are ignored. Send `\x1b[27;1:1u` (Kitty Esc press) and `\x1b[27;1:3u` (release) to cancel cleanly back to the editor.
  4. **`/theme` picker:** Type `/theme` + `\x1b[13;1:1u`. Move down through `system`, `automatic`, `obsidian`, `ember`, `nord`, `paper` using `\x1b[1;1:1B` and `\x1b[1;1:2B` (confirming live canvas preview updates on each press/repeat and ignores `:3` releases). Press `\x1b[27;1:1u` to cancel and verify the canvas reverts to `ember`.
  5. **`/settings` searchable menu:** Type `/settings` + `\x1b[13;1:1u`. Navigate settings with `\x1b[1;1:1B` / `\x1b[1;129:1A`, type `tui` to filter, erase with `\x1b[127;1:1u`, then press `\x1b[27;1:1u` to close without mutating `settings.json`.
  6. **`/model` fuzzy selector:** Type `/model` + `\x1b[13;1:1u`. Move through candidate models with `\x1b[1;1:1B` / `\x1b[1;1:1A` / `\x1b[1;129:1B` (release `:3` ignored), select a model with `\x1b[13;1:1u`, and verify the editor footer updates to the chosen model.
  7. **Fullscreen editor editing:** Type `hello world`, send `\x1b[1;1:1D` ×5 and `\x1b[1;1:2D` (repeat left), then `\x1b[1;1:1C` (right) and `\x1b[1;129:1C` (NumLock+right), checking cursor movement matches every press/repeat and ignores every `:3` release. Send `\x1b[13;2:1u` (Shift+Enter) and verify a newline is inserted without submitting. Clear draft with `\x1b[99;5:1u` (Ctrl+C), type `/quit`, and send `\x1b[13;1:1u`.
  8. **Clean Kitty teardown:** Verify stdout writes `\x1b[<u` (pop Kitty keyboard stack) exactly once, does **not** emit `\x1b[>4;0m`, exits alternate screen (`\x1b[?1049l`), and restores cursor visibility (`\x1b[?25h`).
- **Ideal path:** Kitty flags `7` negotiate silently on startup; every press (`:1`), repeat (`:2`), and NumLock-masked (`129`) arrow/Enter/Esc event works identically across onboarding, `/provider`, `/theme`, `/settings`, `/model`, and the editor; every release (`:3`) is discarded as `Key::Release`; exit pops the Kitty stack with `\x1b[<u`.
- **Alternate paths:**
  - **Split-chunk Kitty reply:** Terminal delivers `\x1b[?7` in read 1 and `u` 20 ms later in read 2 (within `150ms` `FRAGMENT_TIMEOUT`). Typo reassembles `\x1b[?7u` seamlessly and activates Kitty mode without forwarding stray `u`.
  - **CapsLock + NumLock active (`mods = 64 | 128`, encoded `193`):** Sending `\x1b[1;193:1B` strips both lock bits (`!(64 | 128)`) and normalizes to `Key::Down`.
  - **Keypad Enter (`\x1b[57414;1:1u`):** Decodes to `Key::Enter` identically to `\x1b[13;1:1u`; Shift+Keypad Enter (`\x1b[57414;2:1u`) inserts a newline.
- **Edge cases:**
  - Legacy raw `ESC b` / `ESC f` sent while Kitty protocol is active must be ignored (`decode_meta_key` returns `Key::Ignore` when `is_kitty_protocol_active()` is true, except unambiguous `ESC \r`, `ESC \x7f`, `ESC \x1d`) so stray ESC timing never triggers spurious word jumps.
  - A second DA reply (`\x1b[?62;4;52c`) arriving later (e.g., from terminal color probing after `pending_device_attributes` reaches `0`) must be forwarded to the color probe rather than mis-triggering `modifyOtherKeys`.
  - Pressing `\x1b[27;1:1u` + `\x1b[27;1:3u` twice rapidly (>500ms apart vs <500ms apart) on an empty editor must not falsely double-fire `doubleEscapeAction` from a single press+release pair.
- **Walk mode:** Automated PTY driver feeding raw Kitty CSI byte streams (simulating Ghostty/Kitty with `:1`/`:2`/`:3` and `129` modifiers) and asserting rendered screen states + captured stdout escape sequences.

---

### [TMP-09-2] Standard VT100 / xterm `modifyOtherKeys` Fallback Inside a Real `tmux` Session

- **Type:** Medium
- **Topic:** `09-terminal-compatibility-and-edge-cases`
- **Persona:** Devon, a backend developer SSH'd into a Linux workstation running `tmux 3.4` (`TERM=tmux-256color`, `TMUX=/tmp/tmux-1000/default,1234,0`) with default `extended-keys off`, where Kitty keyboard protocol is unsupported.
- **Goal:** Run Typo in fullscreen mode inside a real `tmux` pane, verify graceful fallback from Kitty to xterm `modifyOtherKeys` and standard VT100 navigation, confirm button-only mouse tracking doesn't break tmux, and exit with the tmux pane cleanly restored.
- **Entry:** Inside a `tmux new-session -d -s typo-ux -x 100 -y 30` pane with `TYPO_SKIP_ONBOARDING=1` (or an existing `settings.json`), run `typo`.
- **Keyboard path:**
  - Startup handshake: Typo sends `\x1b[>7u\x1b[?u\x1b[c`; tmux/VT100 replies `\x1b[?62;4;52c` (or `\x1b[?0u`) → Typo writes `\x1b[>4;2m` (`modifyOtherKeys` level 2).
  - Editor & autocomplete: type `/th` + `\t` (`Tab` accepts `/theme`), `\r` (`Enter` opens picker), `\x1b[B` / `\x1b[A` (VT100 Down/Up arrows), `\x1b` (`Esc` cancels), type `/settings` + `\r`, navigate with `\x1b[B`, `\x1b` cancel.
  - Mouse wheel scroll: send SGR wheel up/down (`\x1b[<64;10;10M`, `\x1b[<65;10;10M`) in fullscreen transcript.
  - Exit: `/quit` + `\r` (or `Ctrl+D` on empty prompt).
- **Preconditions:**
  - Real `tmux` server running (`TMUX` env var non-empty, `TERM=tmux-256color`).
  - `TYPO_AGENT_DIR` isolated with a dummy provider or env API key so editor + Welcome Card render immediately.
  - Pre-existing shell output visible in the tmux pane prior to launching `typo` (to verify alternate screen restore).
- **Steps:**
  1. **Multiplexer & fallback handshake:** Launch `typo` inside the `tmux` pane (capturing raw PTY output on the pane or via `script`/PTY wrapper). Confirm Typo sends `\x1b[>7u\x1b[?u\x1b[c`, receives Primary Device Attributes without a non-zero Kitty reply (or receives `\x1b[?0u`), and immediately writes `\x1b[>4;2m` to enable xterm `modifyOtherKeys`.
  2. **Button-only mouse tracking verification:** Inspect the fullscreen entry escape stream. Confirm Typo detects `TMUX` (or `TERM=tmux*` / `ZELLIJ` / `STY`) and emits button-only SGR mouse tracking `\x1b[?1000h\x1b[?1006h` — **not** any-event motion tracking `\x1b[?1003h\x1b[?1006h` (which causes degraded mouse translation in tmux/screen/zellij).
  3. **VT100 navigation & autocomplete:** Type `/th` in the prompt editor. Verify the slash autocomplete popup appears; press `Tab` (`0x09`) to complete `/theme` without submitting; press `Enter` (`\r`) to open `/theme`. Navigate down with standard CSI `\x1b[B` and SS3 `\x1bOB` (application cursor mode), up with `\x1b[A` / `\x1bOA`, then press plain `Esc` (`0x1b`) and wait past tmux's `escape-time` to cancel back to the editor with the original theme intact.
  4. **Editor word movement & newline under `modifyOtherKeys`:** Type `alpha beta`, use `\x1b[1;3D` / `\x1b[1;5D` (or legacy `ESC b` since Kitty is **not** active) to jump word-left, insert a newline via `Ctrl+J` (`0x0a`) or `modifyOtherKeys` Shift+Enter (`\x1b[27;2;13~`), then clear with `Ctrl+C`.
  5. **Mouse wheel scroll inside tmux:** Trigger a couple of local commands (e.g., `/help`, `/hotkeys`) so the transcript overflows the viewport, then send SGR mouse wheel events (`\x1b[<64;20;10M` up, `\x1b[<65;20;10M` down) and verify the fullscreen viewport scrolls smoothly without inserting garbage CSI characters into the editor.
  6. **Exit & fullscreen clean restore:** Type `/quit` + `\r`. Verify the teardown byte stream emits:
     - Reverse-order mouse disable: `\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l`
     - Re-enable autowrap: `\x1b[?7h`
     - Reset SGR & show cursor: `\x1b[0m\x1b[?25h`
     - Disable bracketed paste & leave alternate screen: `\x1b[?2004l\x1b[?1049l`
     - Pop Kitty stack & disable `modifyOtherKeys`: `\x1b[<u\x1b[>4;0m`
     Confirm via `tmux capture-pane -p` that the original pre-launch shell prompt and scrollback output are cleanly restored with no stray mouse codes, no inverted colors, and responsive shell typing.
- **Ideal path:** Typo seamlessly falls back to `modifyOtherKeys`, chooses button-only mouse tracking for `tmux`, handles VT100/SS3 arrows + `Enter`/`Esc`/`Tab` cleanly, and restores the tmux pane to its exact pre-launch visual and input state on exit.
- **Alternate paths:**
  - **Zellij or GNU Screen (`ZELLIJ=0` or `STY=1234.pts` or `TERM=screen-256color`):** Same button-only mouse tracking (`\x1b[?1000h\x1b[?1006h`) is selected automatically.
  - **Regular TUI mode inside tmux (`typo --tui-mode regular`):** Skips `\x1b[?1049h` and mouse tracking altogether so tmux's native scrollback (`Prefix + [`) works directly, defaulting theme to `system`.
  - **Legacy rxvt / X10 encodings:** `\x1b[[5~`/`\x1b[[6~` (rxvt PageUp/PageDown) and `\x1b[7~`/`\x1b[8~` (Home/End) decode cleanly in `decode_escape_sequence`.
- **Edge cases:**
  - `tmux` with default non-zero `escape-time` (10–50 ms): pressing standalone `Esc` must wait cleanly in `StdinBuffer` and resolve to `Key::Cancel` rather than getting swallowed or mangled with the next keypress.
  - `TERM=dumb` or pure VT100 emulator that never replies to `\x1b[c` at all: Typo must remain immediately responsive to ordinary keys while waiting (negotiation never blocks normal input).
  - Mouse click-and-drag outside tmux vs inside tmux: leaving fullscreen always writes all four mouse-disable modes (`1006l`, `1003l`, `1002l`, `1000l`) so even a previously tainted pane ends up clean.
- **Walk mode:** Real `tmux` session driven via `tmux send-keys` + `tmux capture-pane -p -e` combined with a PTY spy capturing exact escape sequences on startup and exit.

---

### [TMP-09-3] Narrow Terminal & Live `SIGWINCH` Resize Stress Test (`48x20` → `80x24` → `120x36` → `38x16`)

- **Type:** Long
- **Topic:** `09-terminal-compatibility-and-edge-cases`
- **Persona:** Priya, an SRE debugging an incident from a split-pane laptop terminal that she repeatedly docks, zooms, and shrinks while checking `/theme`, `/settings`, `/model`, and the main editor footer.
- **Goal:** Launch Typo in a narrow `48x20` pane and dynamically resize across four geometry regimes (`48x20` → `80x24` → `120x36` → `38x16`) via live `SIGWINCH`, confirming responsive layout transitions, threshold behavior (`<52`, `<=40`), grapheme-safe picker truncation, and exact right-edge footer rendering with no missing last character or accidental line wrapping.
- **Entry:** Launch `typo` in a `48x20` PTY (with `TYPO_SKIP_ONBOARDING=1` and two providers configured so `provider_count > 1` exercises the `(provider)` prefix in the footer, e.g., `(openai) gpt-4o • medium`).
- **Keyboard path:**
  - At `48x20`: inspect initial Welcome Card + footer.
  - Resize PTY to `80x24` (`ioctl TIOCSWINSZ` + `SIGWINCH`): inspect expanded Welcome Card + footer.
  - Resize PTY to `120x36`: type `/theme` + `Enter`, observe full theme descriptions.
  - Resize PTY to `38x16` while `/theme` is still open: observe live redraw hiding descriptions; press `Esc`.
  - At `38x16`: open `/settings`, type filter, press `Esc`; open `/model`, scroll with `Down`/`Up`, press `Esc`; inspect editor + 2-line footer right-edge clipping; exit with `/quit`.
- **Preconditions:**
  - `TYPO_AGENT_DIR` configured with at least 2 providers (e.g., `openai` + `anthropic` keys or custom `models.json` entries) and an active reasoning model so the footer displays both left stats (`0.0%/128k (auto)`) and right label (`(provider) model • thinking`).
  - Long working directory path (e.g., `/Users/priya/workspace/incident-response/cluster-autoscaler-service`) and session name set via `-n "prod-outage-triage"` to stress footer line 1 truncation.
- **Steps:**
  1. **Start narrow (`48x20`, `< 52` columns):** Launch `typo -n "prod-outage-triage"`.
     - Verify Welcome Card collapses below the `52`-column threshold: **no** `╭─╮│╰─╯` rounded box and **no** ASCII `TYPO` logo; renders single compact header line `typo 0.1.0   <provider>/<model>` (or `No model selected` if unset).
     - Inspect the 2-line footer at column 48: Line 1 truncates cwd/branch/session cleanly within 48 cols; Line 2 drops `(provider)` prefix when `left_width + 2 + candidate_width > 48`, truncates left stats with `...` only if needed, and aligns the right model label flush to column 48 with **no missing last character** and **no wrap onto a 3rd row** (fullscreen keeps autowrap disabled `\x1b[?7l`).
  2. **Resize to standard (`80x24`, `SIGWINCH`):** Issue `TIOCSWINSZ(80, 24)` + `SIGWINCH`.
     - Verify `Key::Resize` triggers `EditorEvent::LoadTranscript` and `rebuild_widgets()` immediately without needing a keypress.
     - Verify Welcome Card expands to the full bordered `╭─╮` box (`inner = 76`), displaying the ASCII `TYPO` badge, `Welcome to Typo!  typo 0.1.0`, `Directory:`, `Model:`, `Theme:`, and the quick-command bar (`/provider`, `/model`, `/theme`, `@`, `!`).
     - Verify footer Line 2 expands cleanly across all 80 columns and the final character of the right-aligned model/thinking string renders intact at column 80.
  3. **Resize to wide (`120x36`, `SIGWINCH`):** Issue `TIOCSWINSZ(120, 36)` + `SIGWINCH`.
     - Verify bordered Welcome Card stretches to 120 columns cleanly with no trailing artifact cells from the previous 80-col frame.
     - Verify footer Line 2 now has room to display the full `(provider) model • thinking` label on the right edge without truncation.
     - Run `/theme`. Confirm each theme row (`system`, `automatic`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light`) displays both its name and full inline description (e.g., `Pure black canvas with crisp off-white text & cyan accents`).
  4. **Live shrink inside `/theme` (`38x16`, `<= 40` columns):** While `/theme` is open, send `TIOCSWINSZ(38, 16)` + `SIGWINCH`.
     - Verify `/theme` immediately redraws for `38x16` and crosses the `term.width > 40` threshold (`src/interactive/settings/theme.rs:246`): all inline theme descriptions disappear cleanly, leaving only aligned `→ ` / `  ` theme names clipped to `max_content = 34`, with the `(X/Y)` scroll position and clipped hint line fitting within 16 rows.
     - Press `Down` / `Up` to verify selection highlighting paints cleanly to width 38 without bleeding past the right edge; press `Esc` to close.
  5. **Ultra-narrow pickers & editor at `38x16`:**
     - Run `/settings`: verify list height clamps dynamically to terminal height (`height.saturating_sub(4).max(1)`), long setting names/values clip grapheme-safely via `session_picker::clipped`, and no row wraps or panics. Press `Esc`.
     - Run `/model`: verify long `provider/model-id` rows clip cleanly to 38 cols, scrolling keeps the selected row in view, and pressing `Esc` returns cleanly to the editor.
     - Inspect the editor box and 2-line footer at `38x16`: verify Line 1 truncates cwd/session within 38 cols; Line 2 either drops `(provider)` and clips the right model label to `available = width.saturating_sub(left_width + 2)` (with its final visible character intact) or drops the right label cleanly if `available == 0` — never panicking on integer underflow, never wrapping, and never losing the final character of a fitting label.
     - Type a multi-word line exceeding 38 columns inside the prompt editor and verify soft wrapping inside the bordered editor stays within 38 cols. Exit with `/quit`.
- **Ideal path:** Every `SIGWINCH` transition redraws immediately with zero panics, zero wrapped chrome rows, exact threshold transitions (`<52` Welcome Card collapse, `<=40` theme description hiding), intact last-column characters in the footer, and clean picker clamping.
- **Alternate paths:**
  - **Boundary widths `51` vs `52` and `40` vs `41`:** Test exact off-by-one boundaries (`51` shows compact header, `52` shows full `╭─╮` box; `40` hides theme descriptions, `41` shows them when `description_width > 10`).
  - **Unicode / CJK / emoji content during shrink:** Session name or cwd containing wide graphemes (e.g., `日本語-repo` or `🚀`) clips on grapheme boundaries without splitting UTF-8 code points or miscalculating column width.
- **Edge cases:**
  - Rapid resize burst (10 `SIGWINCH` events in 100 ms from dragging a terminal window corner): coalesces/redraws cleanly without deadlocking `popol` or leaving stale half-drawn frames.
  - Extreme minimum size (e.g., `20x6` or `12x4`): `saturating_sub` prevents underflow panics in Welcome Card, footer, editor padding (`editorPaddingX`), and pickers (`max(1)` visible row).
  - Footer right-edge character verification: at exact fit `left_width + 2 + right_width == width`, confirm `padding == 2` and the last character of `right` lands on column `width` without being truncated to `width - 1` or triggering terminal auto-wrap.
- **Walk mode:** Scripted PTY driver with real `TIOCSWINSZ` ioctls + `SIGWINCH` delivery, feeding output through a VT100 screen-cell emulator (`pyte` / `vt100` crate) to assert exact cell contents at columns `0..width-1` for every geometry (`48x20`, `80x24`, `120x36`, `38x16`).

---

### [TMP-09-4] Signal Handling & Clean Terminal Teardown (`SIGTERM`, `SIGHUP`, Double `Ctrl+C`, Empty `Ctrl+D`)

- **Type:** Medium
- **Topic:** `09-terminal-compatibility-and-edge-cases`
- **Persona:** Omar, a systems engineer who closes terminal tabs mid-session (`SIGHUP`), terminates backgrounded interactive panes via scripts (`SIGTERM`), and routinely exits CLI tools via `Ctrl+C` twice or `Ctrl+D`.
- **Goal:** Verify that every exit path — interactive (`Ctrl+C` twice, `Ctrl+D` on empty prompt) and signal-driven (`SIGTERM`, `SIGHUP`, both idle and mid-turn) — unwinds cleanly through `session_shutdown`, leaves the alternate screen, pops the Kitty protocol stack, restores cursor visibility and mouse/paste/autowrap modes, and never strands the parent shell in raw mode.
- **Entry:** Launch `typo` in an `80x24` fullscreen PTY (tested both with Kitty `\x1b[?7u` active and with `modifyOtherKeys` active) across four isolated runs.
- **Keyboard path:**
  - Run A (Double `Ctrl+C`): type `draft text`, press `Ctrl+C` (`0x03`) once → draft clears; wait `700ms`, press `Ctrl+C` again → stays open; press `Ctrl+C` twice within `200ms` (`< 500ms`) → exits.
  - Run B (`Ctrl+D` non-empty vs empty): type `abc`, press `Left` (`\x1b[D`) twice, press `Ctrl+D` (`0x04`) → deletes `b` forward (does **not** exit); clear draft with `Ctrl+U`, press `Ctrl+D` on empty editor → exits.
  - Run C (`SIGTERM`): while idle at prompt (and in a variant, during an active streaming turn / `!sleep 30` shell command), send `kill -TERM <pid>`.
  - Run D (`SIGHUP`): while idle or inside an open `/settings` picker, send `kill -HUP <pid>` (simulating terminal tab close / SSH disconnect).
- **Preconditions:**
  - Saved termios snapshot captured on the PTY slave **before** launching `typo` (canonical `ICANON`, `ECHO`, `ISIG` enabled).
  - Fullscreen mode active (`\x1b[?1049h`, `\x1b[?7l`, `\x1b[?2004h`, mouse tracking enabled, Kitty `\x1b[>7u` pushed).
  - Session persistence enabled (not `--no-session`) so resume-hint differences between interactive quit and signal shutdown can be verified.
- **Steps:**
  1. **Run A — Single vs double `Ctrl+C`:**
     - Type `partial prompt` and send `0x03`. Verify draft clears to empty, Typo stays running, and `last_interrupt` timestamp is recorded.
     - Wait `600ms` (> 500ms window) and send `0x03`. Verify Typo still stays running (window expired).
     - Send `0x03` again within `200ms` (< 500ms window). Verify Typo exits with status `0`, prints `To resume this session: typo --session '...'` (if session file exists), and restores terminal completely.
  2. **Run B — `Ctrl+D` on non-empty vs empty editor:**
     - Type `hello`, move cursor left twice (`hel|lo`), send `0x04`. Verify `l` under cursor is deleted (`helo`) and Typo does **not** exit.
     - Press `Ctrl+U` to clear the line so `before.is_empty() && after.is_empty()`, then send `0x04`. Verify Typo exits cleanly with status `0` and restores terminal completely.
  3. **Run C — `SIGTERM` teardown (idle and mid-turn):**
     - Send `SIGTERM` to the running `typo` PID.
     - Verify `install_signal_handler` records `PROCESS_SIGNAL`, aborts `sink.cancel` (cancelling any in-flight HTTP/tool stream), unblocks the reader as EOF, emits `session_shutdown` hook, drops `Editor` (`Terminal::leave()`), and exits cleanly (`0` in interactive mode; `128 + 15 = 143` in print mode).
     - Verify that because `process_signal() != 0`, Typo intentionally suppresses both the optional `exit_transcript` dump and the `To resume this session:` line on stdout.
  4. **Run D — `SIGHUP` teardown (nested picker open):**
     - Open `/settings` (pushing a nested `Mode::Selector` onto `MODES`), then send `SIGHUP`.
     - Verify the selector unwinds, outer `Mode::FullscreenEditor` executes `Terminal::leave()` with `parent.is_none()`, and cleanup completes cleanly even if the PTY stdout returns `EIO`/`EPIPE` (no panic on dead stdout).
  5. **Post-exit terminal state audit (all four runs):**
     - Assert raw stdout teardown contains:
       - `\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l` (all mouse modes off)
       - `\x1b[?7h` (autowrap restored)
       - `\x1b[0m` (SGR attributes reset)
       - `\x1b[?25h` (cursor visible)
       - `\x1b[?2004l` (bracketed paste off)
       - `\x1b[?1049l` (alternate screen exited)
       - `\x1b[<u` (Kitty protocol stack popped; plus `\x1b[>4;0m` if `modifyOtherKeys` was enabled)
     - Assert `tcgetattr` on the PTY slave matches the pre-launch termios (`ICANON` and `ECHO` re-enabled — **no orphaned raw mode**).
- **Ideal path:** All four termination triggers exit deterministically without hangs or panics, emit the complete terminal-restore escape sequence, and return the PTY to canonical echoed shell mode.
- **Alternate paths:**
  - **Print mode `SIGTERM`/`SIGHUP`:** `typo -p "long prompt"` receiving `SIGTERM` aborts the stream, fires `session_shutdown`, and exits with code `128 + SIGTERM` (`143`).
  - **Suspend/Resume (`Ctrl+Z` / `SIGTSTP` + `fg`):** `Terminal::suspend` temporarily leaves alternate screen, disables bracketed paste, restores termios, and re-enters raw mode + alternate screen cleanly on resume.
  - **EOF on closed stdin pipe/PTY master:** Reader receives `NextInput::Eof`, runs identical `Terminal::leave()` teardown, and exits without panicking.
- **Edge cases:**
  - Sending `SIGTERM` twice rapidly: `set_process_signal` uses `compare_exchange(0, signal)` so only the first signal triggers abort, avoiding duplicate cleanup or double `\x1b[<u` writes (`protocol.stop()` is idempotent).
  - Dead stdout (`EPIPE`/`EIO`) during `SIGHUP` exit: `Terminal::leave()` and final resume-hint writes swallow broken-pipe errors (`let _ = write!(...)`) rather than panicking and leaving termios dirty.
  - Nested picker (`Mode::Selector`) returning to `Mode::InlineEditor` vs exiting from `Mode::FullscreenEditor`: `MODES` stack ensures `\x1b[<u` and `tcsetattr` restoration happen only when the outermost terminal leaves (`parent.is_none()`).
- **Walk mode:** PTY test runner with `rustix::termios::tcgetattr` before/after snapshots, `libc::kill` signal injection (`SIGTERM`/`SIGHUP`), and byte-stream regex assertions on the teardown escape sequence.

---

### [TMP-09-5] Zero-Config Recovery, Dead-End Prevention & Offline Mode Constraints

- **Type:** Long
- **Topic:** `09-terminal-compatibility-and-edge-cases`
- **Persona:** Sam, a first-time user evaluating Typo on a flight with no API keys set in the environment and no prior `~/.typo/agent` directory, exploring slash commands, backing out of wizards, and toggling `--offline`.
- **Goal:** Confirm that starting Typo with zero credentials never traps the user in an unrecoverable error or corrupts config files: unknown slash commands give actionable guidance, `/model` with zero models guides the user into `/provider`, pressing `Esc` in every wizard leaves disk state untouched, and `--offline` cleanly enforces network boundaries.
- **Entry:**
  - Phase A: Launch `typo` with a completely empty `TYPO_AGENT_DIR`, `TYPO_SKIP_ONBOARDING=1`, and **all** provider API key env vars unset (`env -i HOME=... PATH=... TERM=xterm-256color TYPO_AGENT_DIR=... TYPO_SKIP_ONBOARDING=1 typo`).
  - Phase B: Relaunch with `typo --offline` (or `TYPO_OFFLINE=1 typo`).
- **Keyboard path:**
  - Phase A: type `/foo` + `Enter` → type `//foo` + `Enter` → type `hello` + `Enter` → type `/model` + `Enter` → `Esc` (cancels fallback `/provider`) → open & `Esc`-cancel `/provider`, `/theme` (after moving to `paper` preview), `/settings`, `/login`, `/logout`, `/trust`, `/tree`, `/fork`, `/clone`, `/copy` → `/quit`.
  - Phase B (`--offline`): inspect startup (no onboarding picker, no network fetch), type `/bug test crash` + `Enter` → complete description → choose `No` transcript → select `Upload Report` → observe offline block → retry with `Export as Zip` (or `Cancel` with `Esc`) → `/quit`.
- **Preconditions:**
  - Clean temporary `TYPO_AGENT_DIR` with zero files (`settings.json`, `auth.json`, `models.json`, `trust.json` all absent).
  - Clean working directory with no `.pi/` folder and no provider API keys in environment.
  - Snapshot of directory tree / checksums in `TYPO_AGENT_DIR` before and after wizard cancellations.
- **Steps:**
  1. **Zero-key startup presentation:** Launch `typo`.
     - Verify Welcome Card renders `Run /provider or /login to get started.` and `Model: not set — run /provider or /login` in warning color.
     - Verify footer displays `no-model` in warning color on the right edge.
  2. **Unknown command interception vs `//` escape vs normal prompt:**
     - Type `/foo` and press `Enter`. Because `agent.connection.is_none()`, Typo intercepts `/foo` before prompt execution and prints the exact guidance warning:
       `Unknown command "/foo". Type /help to see commands, /provider to add a model, or /exit to quit.`
     - Type `hello` and press `Enter`. Verify Typo surfaces the missing-API-key error (`catalog::missing_api_key`) cleanly in the transcript and immediately returns control to an interactive prompt (no crash, no hung spinner).
     - Type `//foo` and press `Enter`. Verify `//foo` is **not** treated as an unknown slash command (falls through to normal prompt path and reports missing API key).
  3. **`/model` with zero models auto-fallback to `/provider`:**
     - Type `/model` and press `Enter` (or press `Ctrl+L`).
     - Because `models.is_empty()` in an interactive TTY, Typo automatically opens the **Provider & Model Setup** (`/provider`) 4-option hub instead of failing silently.
     - Press `Esc` to cancel out of the fallback wizard. Verify Typo returns cleanly to the editor and prints:
       `No models available. Run /setup or /provider to add an API key or custom provider.`
  4. **Zero-mutation `Esc` cancellation audit across every wizard & empty-session edge command:**
     - `/theme` → press `Down` onto `paper` (observe live light-canvas preview) → press `Esc`. Verify canvas reverts immediately to `obsidian` and `settings.json` is **not** created/mutated.
     - `/provider` → select `Add custom provider`, type `my-local` on Step 1/5, press `Enter` to Step 2/5, then press `Esc`. Verify `models.json` is **not** created.
     - `/login` → move down, press `Esc`; `/logout` → shows informative message (no stored `auth.json` credentials; env vars / `models.json` untouched); `/settings` → press `Esc`; `/trust` → press `Esc`.
     - Empty-session commands: `/tree` → `No entries in session`; `/fork` → `No messages to fork from`; `/clone` → `Nothing to clone yet`; `/copy` → `No agent messages to copy yet.`
     - Inspect `TYPO_AGENT_DIR` on disk: confirm `settings.json`, `auth.json`, `models.json`, and `trust.json` were never created or mutated by any cancelled wizard. Exit with `/quit`.
  5. **Offline mode constraints (`--offline` / `TYPO_OFFLINE=1`):**
     - Relaunch with `typo --offline` (without `TYPO_SKIP_ONBOARDING`). Verify the first-run Color Mode Picker is skipped automatically (`!args.offline` gate), startup background catalog refresh and managed tool downloads are skipped, and child shell commands (`!env`) see `PI_OFFLINE=1` and `PI_SKIP_VERSION_CHECK=1`.
     - Run `/bug offline repro`, accept the description, choose `No` for transcript inclusion, then select `Upload Report`. Verify Typo refuses the network upload with the exact message:
       `Uploading bug reports requires online mode. Use Export as Zip instead.`
     - Re-run `/bug offline repro` and choose `Export as Zip` (verifying local zip creation succeeds offline) or press `Esc` to cancel cleanly. Exit with `/quit`.
- **Ideal path:** A user with zero API keys and no network can explore every command, recover smoothly from typos (`/foo`) and empty model lists (`/model` → `/provider`), cancel any wizard at any step via `Esc` with zero unintended file writes, and operate predictably under `--offline`.
- **Alternate paths:**
  - **Cancelling with `Ctrl+C` or `Ctrl+D` inside wizards:** Identical zero-mutation cancellation behavior as `Esc` across `/provider`, `/theme`, `/settings`, `/model`, `/login`, `/trust`, `/bug`.
  - **Completing `/provider` from the `/model` fallback:** Instead of pressing `Esc` in Step 3, user adds a local custom provider (e.g., `ollama` with blank API key → `"local"` stored in `models.json`); `/model` fallback succeeds, activates the new model, and updates the Welcome Card and footer immediately.
  - **Corrupt `settings.json` resilience:** If `settings.json` contains malformed JSON, startup prints `Warning: Invalid settings file ...` once and falls back to defaults so Typo still launches, while any attempted settings write refuses to silently overwrite the broken file.
- **Edge cases:**
  - Unknown `/foo` **when a model IS active**: must NOT trigger the `agent.connection.is_none()` unknown-command warning; falls through to the prompt/extension pipeline so users can send prompts starting with `/path/to/file`.
  - `/model` with zero models in non-TTY / headless mode: does not attempt to launch interactive `/provider`; returns `No models available` directly.
  - `PI_OFFLINE=1` env var without `--offline` flag: `/bug` `Upload Report` still enforces the exact same offline error check (`offline || PI_OFFLINE` non-empty).
- **Walk mode:** Isolated sandbox PTY run (`env -i` + empty temp `TYPO_AGENT_DIR`) paired with filesystem before/after snapshots verifying zero unintended config mutations and exact warning/error strings.

---

### [TMP-09-6] Cross-Platform Key Labels, Negotiation Fragment Timeouts & Non-TTY Degradation

- **Type:** Short
- **Topic:** `09-terminal-compatibility-and-edge-cases`
- **Persona:** Alex, a cross-platform tool author testing Typo across macOS, WSL2/Windows Terminal, a flaky high-latency SSH link, and piped CI invocations.
- **Goal:** Verify platform-specific shortcut rendering (`Option` on macOS vs `Alt+V` image paste on Windows/WSL), graceful recovery from fragmented escape sequences over slow links, `COLUMNS`/`LINES` fallback when ioctl size is missing, and automatic non-TTY degradation to print mode.
- **Entry:**
  - Part A (interactive): Run `typo` and invoke `/hotkeys` (on macOS vs WSL env `WSL_DISTRO_NAME=Ubuntu`).
  - Part B (slow SSH / fragmented CSI): Feed bare `\x1b[` prefix with >`150ms` delay in PTY.
  - Part C (non-TTY pipe): Run `echo "Summarize README" | typo --offline --provider openai --model gpt-4o` (or `typo --version` / `echo hi | typo` with piped stdout).
- **Keyboard path:**
  - Part A: `/hotkeys` + `Enter`, inspect `Option` / `Alt+V` formatting, `/quit` + `Enter`.
  - Part B: send `\x1b[`, pause `200ms` (> `150ms` `FRAGMENT_TIMEOUT`), send normal text `ok`, then `/quit`.
  - Part C: non-interactive stdin pipe (no interactive keys).
- **Preconditions:**
  - Part A: Standard macOS environment (`cfg!(target_os = "macos")`) and/or `WSL_DISTRO_NAME=Ubuntu` set for WSL keybinding check.
  - Part B: PTY without Kitty reply where an incomplete `\x1b[` prefix arrives right after startup probe.
  - Part C: Piped stdin or redirected stdout (`| cat`) so `stdin.is_terminal() && stdout.is_terminal()` is `false`.
- **Steps:**
  1. **Platform shortcut presentation (`/hotkeys`):** Launch `typo` and run `/hotkeys`.
     - On macOS, confirm `Alt`-based shortcuts render with `Option` (e.g., `Option+Enter`, `Option+Up`, `Option+Left`/`Option+Right`) via `keybindings::format_keys`.
     - Under Windows or WSL (`WSL_DISTRO_NAME` or `WSL_INTEROP` set), confirm `app.clipboard.pasteImage` binds and displays as `Alt+V` instead of `Ctrl+V` (preserving Windows Terminal paste ergonomics).
  2. **Fragmented negotiation prefix timeout (`150ms`):** Immediately after startup probe `\x1b[>7u\x1b[?u\x1b[c`, feed an incomplete `\x1b[` (e.g., user hit `Esc` followed by `[` or network chunk split) and wait `200ms`. Confirm `KeyboardProtocol::flush_due` flushes the buffered prefix once `150ms` elapses instead of stalling input indefinitely, and subsequent typed text (`ok`) is delivered normally.
  3. **Fallback dimensions (`COLUMNS`/`LINES`):** When terminal ioctl size is unavailable, confirm Typo honors `COLUMNS` (default `80`) and `LINES` (default `24`) without crashing or rendering zero-width lines.
  4. **Non-TTY automatic print mode:** Run `printf 'hello\n' | typo --offline 2>&1 | cat`. Verify `is_interactive()` resolves to `false`, Typo does **not** enter raw mode or emit `\x1b[?1049h` / `\x1b[>7u` / `\x1b[?2004h`, prepends piped stdin to the prompt pipeline, and exits cleanly with plain-text output or structured error (no ANSI screen corruption in CI logs).
- **Ideal path:** Platform conventions match OS expectations (`Option` on macOS, `Alt+V` on Windows/WSL), incomplete escape prefixes never wedge the input state machine past `150ms`, and non-TTY pipelines degrade cleanly to escape-free print mode.
- **Alternate paths:**
  - **Windows Terminal over SSH (`WT_SESSION` + `SSH_CONNECTION` set):** `is_windows_terminal_session()` returns `false` over SSH so remote Unix Backspace semantics are not overridden by local Windows Terminal detection.
  - **Custom `keybindings.json` with legacy names:** Legacy keys like `selectUp` auto-migrate to `tui.select.up` and show updated bindings in `/hotkeys`.
- **Edge cases:**
  - UTF-8 multibyte character split across two PTY `read()` calls (e.g., 3-byte CJK char split 2+1 bytes): `TerminalInput::take_decoded_utf8` buffers the incomplete trailing bytes until the next chunk instead of emitting `\u{fffd}` replacement characters; on EOF with dangling invalid bytes, emits a single `\u{fffd}` cleanly.
  - Non-TTY stdin with `--mode rpc` and `@file` arg: explicitly rejected with `Error: @file arguments are not supported in RPC mode` and exit code `1`.
- **Walk mode:** Combination of targeted PTY test (fragment timeout + UTF-8 split read), env-scoped `/hotkeys` snapshot, and piped shell invocation asserting zero raw ANSI control sequences on non-TTY stdout.
