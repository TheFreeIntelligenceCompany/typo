# Topic 01 — First-Run Launch, Onboarding & Appearance

> **Topic ID:** `01-first-run-and-onboarding`
> **Coverage:** First-run Color Mode Picker (`obsidian`/`ember`/`nord`/`paper`/`system`), onboarding bypass (`TYPO_SKIP_ONBOARDING`, `PI_CODING_AGENT_DIR`, CLI flags) and theme persistence, Welcome Card responsive layout (`120x36`, `80x24`, `48x20`), `/theme` direct switch, live-preview picker & Automatic Light/Dark pair submenu (`paper/obsidian`), `--use-theme` / custom `.json` via `--theme` / `quietStartup` (`true`/`header`/`false`) / `--verbose`, and fullscreen vs `--tui-mode regular` with live switching via `/settings`.

---

### [TMP-01-1] First-Run Fullscreen Launch & Color Mode Onboarding Picker
- **Type:** Long
- **Topic:** 01-first-run-and-onboarding
- **Persona:** First-time Typo user installing the binary on macOS/Linux in a modern terminal (Kitty/Ghostty/WezTerm/iTerm2) and launching it in a project repo for the very first time.
- **Goal:** Explore the curated full-screen canvas themes via live preview, save a preferred color mode (`Nord`) to `settings.json`, and arrive cleanly at the Typo Welcome Card and prompt editor.
- **Entry:** `TYPO_AGENT_DIR=/tmp/typo-fresh-01 typo` (in a TTY with `PI_CODING_AGENT_DIR` and `TYPO_SKIP_ONBOARDING` unset, and no CLI flags or positional prompts)
- **Keyboard path:** `Down` (`\x1b[B` VT100 / CSI `u` Kitty), `j`, `Up` (`\x1b[A`), `k`, `4`, `3`, `Enter` (`\r` VT100 / `\x1b[13u` Kitty), then `/quit` + `Enter` (or `Ctrl+D` `\x04` on empty editor); cancel variant uses `Esc` (`\x1b` VT100 / `\x1b[27u` Kitty)
- **Preconditions:**
  - `/tmp/typo-fresh-01` is an empty directory (no `settings.json`, so `settings.theme` is unset).
  - Terminal is an interactive TTY (`>= 80x24`) supporting truecolor ANSI SGR.
  - Neither `TYPO_SKIP_ONBOARDING` nor `PI_CODING_AGENT_DIR` is exported.
- **Steps:**
  1. Run `TYPO_AGENT_DIR=/tmp/typo-fresh-01 typo` -> Typo enters fullscreen alternate screen (`\x1b[?1049h`), negotiates Kitty keyboard protocol (`\x1b[>7u\x1b[?u\x1b[c`, falling back to xterm `modifyOtherKeys` `\x1b[>4;2m` on VT100 terminals), and opens the **Color Mode** onboarding picker instead of jumping directly to the editor.
  2. Inspect the initial onboarding screen -> Header reads `Welcome to Typo` and `Choose a color mode to get started — change it anytime with /theme.`, section title is `Color Mode`, and the 5 curated items are listed in order with `→ ● Obsidian` pre-selected on a pure black (`#000000`) canvas with off-white (`#eceae4`) text:
     - `● Obsidian` — `Pure black canvas with crisp off-white text & cyan accents (default)`
     - `● Ember` — `Deep espresso dark canvas with warm cream text & amber accents`
     - `● Nord` — `Cool polar night slate with frost white text & glacier blue`
     - `● Paper` — `Warm off-white daylight canvas with charcoal ink & cobalt blue`
     - `● System` — `Inherit your terminal's native background and color palette`
     Footer hint reads `↑↓ preview live · Enter save & continue · Esc keep Obsidian`.
  3. Press `Down` (`\x1b[B`) -> Selection moves to `→ ● Ember`; the entire screen background live-previews warm espresso (`#0b0908`) with amber accents immediately.
  4. Press `j` -> Selection moves down to `→ ● Nord`; canvas live-previews polar night slate (`#141923`) with glacier blue accents.
  5. Press `4` -> Selection jumps directly to item 4 (`→ ● Paper`); canvas live-previews warm off-white daylight (`#f8f6f1`) with charcoal ink (`#1a1c20`) and cobalt blue accents.
  6. Press `5`, then `k`, then `Up`, then `3` -> `5` previews `System` (native terminal background/palette); `k` moves back to `Paper`; `Up` moves to `Nord`; `3` keeps `Nord` highlighted and live-previewed.
  7. Press `Enter` -> Onboarding closes, writes `"theme": "nord"` into `/tmp/typo-fresh-01/settings.json`, refreshes markdown/scrollbar/search/border styles to Nord, and renders the fullscreen Welcome Card (`Theme: nord  (run /theme to change)`) above the bordered prompt editor and 2-line footer.
  8. Verify `/tmp/typo-fresh-01/settings.json` and exit via `Ctrl+D` on the empty editor -> `settings.json` contains `"theme": "nord"`, alternate screen exits cleanly (`\x1b[?1049l`), and Kitty/modifyOtherKeys protocol resets (`\x1b[<u`).
- **Ideal path:** `TYPO_AGENT_DIR=/tmp/typo-fresh-01 typo` → `3` → `Enter`.
- **Alternate paths:**
  - Press `Enter` immediately on launch to confirm the pre-selected `Obsidian` default and save `"theme": "obsidian"`.
  - Navigate exclusively with `j`/`k` (vim style) or `↑`/`↓` (arrow keys) instead of `1`–`5` number hotkeys.
  - Press `Esc` (or `Ctrl+C` / `Ctrl+D`) to skip saving and continue with `Obsidian` for this session only.
- **Edge cases:**
  - **Cancellation (`Esc` / `Ctrl+C` / `Ctrl+D`):** Reverts `theme_preview` to `None`, proceeds to the Welcome Card with default `obsidian` canvas, and does **not** write `"theme"` to `settings.json` — meaning the next fresh launch with no flags will present the Color Mode Picker again.
  - **Out-of-range digit keys (`6`–`9` or `0`):** Ignored cleanly with no crash or cursor jump.
  - **Wrap-around navigation:** Pressing `Up` / `k` on item 1 (`Obsidian`) wraps to item 5 (`System`); pressing `Down` / `j` on item 5 (`System`) wraps back to item 1 (`Obsidian`).
  - **Narrow terminal (`<= 40` cols):** Item descriptions are automatically hidden while `● Obsidian`..`● System` labels remain clipped and selectable.
- **Walk mode:** `kitty-pty`

---

### [TMP-01-2] Onboarding Bypass & Saved Theme Persistence Across Launches
- **Type:** Short
- **Topic:** 01-first-run-and-onboarding
- **Persona:** Developer automating local Typo sessions in dotfiles/test harnesses or migrating from Pi (`PI_CODING_AGENT_DIR`) who wants predictable non-interactive startup without onboarding prompts, plus verification that saved themes stick across launches.
- **Goal:** Verify `TYPO_SKIP_ONBOARDING` and `PI_CODING_AGENT_DIR` suppress the first-run Color Mode Picker (with their respective default canvas rules), and confirm subsequent launches automatically bypass onboarding and restore a saved theme.
- **Entry:**
  - Run A: `TYPO_AGENT_DIR=/tmp/typo-skip-02 TYPO_SKIP_ONBOARDING=1 typo`
  - Run B: `PI_CODING_AGENT_DIR=/tmp/typo-pi-02 typo`
  - Run C: `TYPO_AGENT_DIR=/tmp/typo-persist-02 typo` (after `"theme": "ember"` is saved in `/tmp/typo-persist-02/settings.json`)
- **Keyboard path:** `Ctrl+D` (`\x04`) or `Ctrl+C` twice within 500ms (`\x03`, `\x03`) to exit each session cleanly (identical in Kitty & VT100; Kitty may send `\x1b[100;5u` / `\x1b[99;5u`)
- **Preconditions:**
  - `/tmp/typo-skip-02` and `/tmp/typo-pi-02` are empty directories (no `settings.json`).
  - `/tmp/typo-persist-02/settings.json` exists with `{"theme": "ember"}` (e.g., saved during onboarding or `/theme ember`).
- **Steps:**
  1. Launch Run A (`TYPO_AGENT_DIR=/tmp/typo-skip-02 TYPO_SKIP_ONBOARDING=1 typo`) -> Onboarding picker is skipped completely; Typo lands directly on the fullscreen Welcome Card using the default `obsidian` canvas (`Theme: obsidian  (run /theme to change)`), and `/tmp/typo-skip-02/settings.json` is not created. Exit with `Ctrl+D`.
  2. Launch Run B (`PI_CODING_AGENT_DIR=/tmp/typo-pi-02 typo`, with `TYPO_SKIP_ONBOARDING` unset) -> Onboarding picker is skipped for Pi-compatibility; `default_obsidian` is disabled when `PI_CODING_AGENT_DIR` is set, so Typo lands directly on the Welcome Card inheriting the terminal's native palette rather than forcing an opaque `#000000` canvas. Exit with `Ctrl+D`.
  3. Launch Run C (`TYPO_AGENT_DIR=/tmp/typo-persist-02 typo`, with neither bypass env var set) -> Because `settings.theme` is already `"ember"`, Typo skips the onboarding picker and renders the Welcome Card immediately on the warm espresso `ember` canvas (`#0b0908` bg / `#f3ece2` fg) displaying `Theme: ember  (run /theme to change)`.
  4. Exit Run C with `Ctrl+D` and confirm `/tmp/typo-persist-02/settings.json` still holds `"theme": "ember"`.
- **Ideal path:** Set `TYPO_SKIP_ONBOARDING=1` for ephemeral/automated fresh runs, or save a theme once so all future launches bypass onboarding automatically.
- **Alternate paths:**
  - Any session/run-scoping CLI flag (`--tui-mode`, `--use-theme`, `--session`, `--session-dir`, `-c`, `-r`, `--no-session`, `--offline`, `-e`, `--model`, `--provider`, or an initial positional prompt) also suppresses the onboarding picker automatically on a fresh directory.
- **Edge cases:**
  - **Empty value env var (`TYPO_SKIP_ONBOARDING=""`):** Because Typo checks `std::env::var_os("TYPO_SKIP_ONBOARDING").is_none()`, exporting `TYPO_SKIP_ONBOARDING=` (even empty) still bypasses onboarding.
  - **Corrupt `settings.json`:** If `<agent_dir>/settings.json` contains malformed JSON, Typo emits `Warning: Invalid settings file ...` once, falls back to defaults without crashing, and avoids clobbering the broken file on subsequent saves.
  - **Both `TYPO_AGENT_DIR` and `PI_CODING_AGENT_DIR` set:** `TYPO_AGENT_DIR` takes precedence for the config directory, while the presence of `PI_CODING_AGENT_DIR` still suppresses onboarding and disables `default_obsidian`.
- **Walk mode:** `tmux`

---

### [TMP-01-3] Welcome Card Responsive Layout Across Wide, Standard, and Narrow Terminals
- **Type:** Medium
- **Topic:** 01-first-run-and-onboarding
- **Persona:** Developer working across a wide desktop monitor (`120x36`), a default laptop pane (`80x24`), and a cramped vertical tmux split (`48x20`).
- **Goal:** Confirm the Welcome Card, quick-command bar, and 2-line footer render cleanly without line wrapping or border corruption across wide, standard, and narrow widths, including live `SIGWINCH` resize.
- **Entry:** `TYPO_AGENT_DIR=/tmp/typo-layout-03 TYPO_SKIP_ONBOARDING=1 typo --offline` launched inside tmux panes sized to `120x36`, `80x24`, and `48x20`
- **Keyboard path:** Tmux resize commands (`resize-pane -x 120 -y 36`, `resize-pane -x 80 -y 24`, `resize-pane -x 48 -y 20`) triggering `SIGWINCH`; `Ctrl+D` (`\x04`) to exit
- **Preconditions:**
  - `/tmp/typo-layout-03` has no configured provider credentials (testing unconfigured Welcome Card state; optionally repeated with a configured model to inspect `● provider/model`).
  - Running inside `tmux` so exact pane dimensions can be verified and resized live.
- **Steps:**
  1. Create a `120x36` tmux pane and launch `TYPO_AGENT_DIR=/tmp/typo-layout-03 TYPO_SKIP_ONBOARDING=1 typo --offline` -> Full rounded box card (`╭───...───╮` / `╰───...───╯`) spans all 120 columns cleanly with no wrapped borders. Card interior displays:
     - ASCII logo (`▀█▀ █▄█ █▀█ █▀█` / ` █   █  █▀▀ █▄█`) next to `Welcome to Typo!  typo 0.1.0` and subtitle `Run /provider or /login to get started.`
     - Metadata rows: `Directory: <~-abbreviated cwd>`, `Model: not set — run /provider or /login` (warning color), `Theme: obsidian  (run /theme to change)`.
     - Quick-command bar below the box: `/provider setup  /model switch/add  /theme colors  @ files  ! shell`.
     - 2-line footer at the bottom shows cwd (+ git branch if in repo) on Line 1 and token stats + `no-model` on Line 2.
  2. Exit and launch in an `80x24` standard pane -> Rounded box card spans 80 columns cleanly; ASCII logo, metadata rows, quick-command bar, editor frame, and 2-line footer all fit within 80x24 with zero horizontal overflow or wrapped box edges.
  3. Exit and launch in a `48x20` narrow pane (`cols < 52`) -> Typo drops the bordered card, ASCII art, and quick-command bar, rendering the compact single-line header `typo 0.1.0   No model selected` (or `typo 0.1.0   provider/model` when a model is active). The 2-line footer stays intact without overflowing 48 columns (truncating left stats with `...` or dropping `(provider)` prefix if needed).
  4. Resize the live pane via `tmux resize-pane -x 90 -y 28` (`SIGWINCH`), then back to `48x20` -> Typo handles `Key::Resize` without freezing or leaving stale cursor artifacts, reflowing the viewport, editor borders, and footer to the new dimensions cleanly.
- **Ideal path:** Launch at `120x36`, `80x24`, and `48x20` and inspect each rendered frame against width bounds.
- **Alternate paths:**
  - Run with a configured model (`--provider ... --model ...` or saved credentials) to verify the configured subtitle (`Fast, lightweight Rust coding-agent harness.`) and green status dot (`● provider/model`) on wide/standard panes and `typo 0.1.0   provider/model` on narrow panes.
  - Test fallback sizing when terminal ioctl is unavailable via `COLUMNS=48 LINES=20`.
- **Edge cases:**
  - **Exact 52-column threshold:** At `52` columns, Typo renders the full rounded box card (clipping long interior rows inside `card_row`); at `51` columns (`< 52`), it switches to the compact single-line header.
  - **Very narrow terminal (`<= 40` cols):** Opening `/theme` hides inline theme descriptions so item labels stay legible; footer drops right-hand model label if `available == 0` rather than wrapping into a third line.
  - **Long working directory path:** `format_cwd` abbreviates `$HOME` to `~` and `card_row` clips to `width - 4` so right border `│` never shifts or wraps.
- **Walk mode:** `tmux`

---

### [TMP-01-4] Switching Themes via `/theme` Direct Command, Interactive Picker & Automatic Light/Dark Pair
- **Type:** Long
- **Topic:** 01-first-run-and-onboarding
- **Persona:** Developer who switches between a dark coding theme at night (`obsidian` / `nord`) and a light theme in daylight (`paper`), wanting both fast slash commands and an automatic light/dark pair.
- **Goal:** Switch themes directly via `/theme nord`, explore the interactive `/theme` picker with live preview and cancellation recovery, and configure an automatic `paper/obsidian` light/dark pair via the Automatic Theme submenu.
- **Entry:** `TYPO_AGENT_DIR=/tmp/typo-theme-04 TYPO_SKIP_ONBOARDING=1 typo --offline`
- **Keyboard path:**
  - Direct: `/theme nord` + `Enter`
  - Picker + cancel: `/theme` + `Enter`, `Down` (`\x1b[B`), `Down`, `Esc` (`\x1b` VT100 / `\x1b[27u` Kitty)
  - Automatic submenu: `/theme` + `Enter`, `Up`/`Down` to `automatic`, `Enter`, `Enter` (Light theme), `Up`/`Down` to `paper`, `Enter`, `Down` (Dark theme), `Enter`, `Up`/`Down` to `obsidian`, `Enter`, `Down` (Apply), `Enter` (or `Space`)
- **Preconditions:**
  - Interactive fullscreen TTY session at `>= 80x24` with `/tmp/typo-theme-04` clean.
  - Terminal supports ANSI truecolor SGR; optional `COLORFGBG` set (e.g., `15;0` for dark or `0;15` for light) to verify automatic polarity resolution.
- **Steps:**
  1. At the editor prompt, type `/theme ` -> Autocomplete popup appears with available theme completions (`system`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light`). Finish typing `/theme nord` and press `Enter` -> Typo saves `"theme": "nord"` to `settings.json`, prints `Theme: nord`, updates scrollbar/search/border colors, and redraws the fullscreen Welcome Card on the Nord slate canvas (`Theme: nord  (run /theme to change)`).
  2. Type `/theme` and press `Enter` -> Opens the interactive **Theme** picker (`Select a theme, or choose automatic to follow terminal appearance.`) listing `system`, `automatic`, `obsidian`, `ember`, `✓ nord` (pre-selected), `paper`, `dark`, `light` with descriptions and footer hint `Enter to select · Esc to go back`.
  3. Press `Down` (`\x1b[B`) to highlight `paper` -> Canvas live-previews Paper (`#f8f6f1` daylight background). Now press `Esc` -> Picker closes cleanly, `theme_preview` clears, canvas reverts to `nord`, and `settings.json` remains `"nord"`.
  4. Type `/theme` + `Enter` again, press `Up`/`Down` until `→   automatic` (`Use separate themes for light and dark terminal appearance`) is highlighted, and press `Enter` -> Enters the 4-item **Automatic Theme** submenu (`Choose themes for terminal light and dark appearance. / Light/dark detection requires terminal support.`) displaying:
     - `→ Light theme  nord`
     - `  Dark theme   nord`
     - `  Apply        save and go back`
     - `  Change mode  switch to single theme`
     Footer hint reads `Enter/Space to change · Esc to cancel`.
  5. With `Light theme` selected, press `Enter` -> Opens the nested **Light Theme** picker (`Select the theme to use for light terminal appearance`). Navigate with `↑`/`↓` to `paper` (live-previewing Paper), and press `Enter` -> Returns to **Automatic Theme** submenu showing `Light theme  paper`.
  6. Press `Down` to `Dark theme`, press `Enter` -> Opens nested **Dark Theme** picker. Navigate to `obsidian` (live-previewing pure black Obsidian) and press `Enter` -> Returns to **Automatic Theme** submenu showing `Light theme  paper` and `Dark theme   obsidian`.
  7. Press `Down` to `Apply` (`save and go back`) and press `Enter` (or `Space`) -> Saves `"theme": "paper/obsidian"` to `settings.json`, prints `Theme: paper/obsidian`, redraws the fullscreen Welcome Card (`Theme: paper/obsidian  (run /theme to change)`), and applies whichever half matches detected terminal polarity (OSC 10/11 or `COLORFGBG`).
  8. Re-open `/theme` -> Because `"paper/obsidian"` is active, `/theme` opens directly into the **Automatic Theme** submenu; selecting `Change mode` switches back to the single-theme list pre-selecting the currently active half. Press `Esc` to leave `paper/obsidian` unchanged.
- **Ideal path:** `/theme paper/obsidian` + `Enter` directly sets the automatic light/dark pair in one command without navigating submenus.
- **Alternate paths:**
  - Case-insensitive direct switch: `/theme NORD` resolves and saves `"nord"`.
  - Access the exact same interactive picker via `/settings` → `Theme` submenu.
  - Use `Space` instead of `Enter` on items in the **Automatic Theme** submenu.
- **Edge cases:**
  - **Unknown theme name (`/theme nonexistent`):** Prints `Unknown theme "nonexistent". Available themes: system, obsidian, ember, nord, paper, dark, light` and leaves current theme and `settings.json` untouched.
  - **Malformed automatic pair (`/theme paper/obsidian/nord`, `/theme /obsidian`, `/theme paper/`):** Rejected with the same `Unknown theme ...` error; `parse_theme_pair` requires exactly one `/` with both halves valid available themes.
  - **Cancel inside nested Light/Dark picker (`Esc`):** Returns to the Automatic Theme submenu keeping that slot's prior value intact; pressing `Esc` in the Automatic Theme submenu discards unsaved pair edits and restores the previously saved theme.
  - **Note on key differences:** Unlike the first-run onboarding picker, `/theme` single/automatic pickers use `↑`/`↓` (not `j`/`k` or `1`–`5`).
- **Walk mode:** `kitty-pty`

---

### [TMP-01-5] CLI Theme Overrides (`--use-theme`, Custom `.json` via `--theme`) & Startup Verbosity (`quietStartup`, `--verbose`)
- **Type:** Medium
- **Topic:** 01-first-run-and-onboarding
- **Persona:** Power user testing a bespoke corporate JSON theme file from a repo and tuning startup noise (`quietStartup` vs `--verbose`) across regular and scripted launches.
- **Goal:** Load a custom `.json` theme via `--theme` and activate it transiently via `--use-theme`, verify all three `quietStartup` modes (`true`, `"header"`, `false`) plus `--verbose` expansion, and confirm invalid CLI theme flags fail fast.
- **Entry:**
  - Custom theme launch: `TYPO_AGENT_DIR=/tmp/typo-cli-05 typo --offline --no-themes --theme /tmp/typo-cli-05/solar-mist.json --use-theme solar-mist`
  - Verbosity launches: `TYPO_AGENT_DIR=/tmp/typo-cli-05 typo --offline` (with `quietStartup` set to `true`, `"header"`, `"false"`) and `TYPO_AGENT_DIR=/tmp/typo-cli-05 typo --offline --verbose`
  - Error check: `typo --use-theme`
- **Keyboard path:** Shell invocations in tmux + `Ctrl+D` (`\x04`) to exit each interactive check (VT100 & Kitty compatible)
- **Preconditions:**
  - `/tmp/typo-cli-05/solar-mist.json` is a valid Pi/Typo theme JSON declaring `"name": "solar-mist"` (and color variables).
  - Workspace directory contains an `AGENTS.md` context file and at least one skill or prompt template (e.g., `/tmp/typo-cli-05/prompts/review.md`) so `[Context]` and `[Prompts]` startup sections have content to show or hide.
  - `/tmp/typo-cli-05/settings.json` initially has `{"theme": "obsidian", "quietStartup": false}`.
- **Steps:**
  1. Launch `TYPO_AGENT_DIR=/tmp/typo-cli-05 typo --offline --no-themes --theme /tmp/typo-cli-05/solar-mist.json --use-theme solar-mist` -> Onboarding is skipped, auto-discovered theme directories are ignored (`--no-themes`), `/tmp/typo-cli-05/solar-mist.json` is registered under its declared name `solar-mist`, and the Welcome Card displays `Theme: solar-mist  (run /theme to change)`.
  2. Open `/theme` inside that session -> `✓ solar-mist` appears alongside the built-in themes. Press `Esc`, exit with `Ctrl+D`, and inspect `/tmp/typo-cli-05/settings.json` -> `"theme"` is still `"obsidian"` (CLI `--use-theme` overrides for the run without mutating saved settings).
  3. Set `"quietStartup": true` in `/tmp/typo-cli-05/settings.json` and launch `TYPO_AGENT_DIR=/tmp/typo-cli-05 typo --offline` -> Both the Welcome Card (`show_startup_header: false`) and `[Context]`/`[Prompts]` resource listings (`show_startup_details: false`) are suppressed; Typo opens cleanly straight to the editor and footer. Exit with `Ctrl+D`.
  4. Set `"quietStartup": "header"` and launch again -> The Welcome Card renders (`show_startup_header: true`), while `[Context]`/`[Skills]`/`[Prompts]`/`[Extensions]` startup detail sections stay hidden (`show_startup_details: false`). Exit with `Ctrl+D`.
  5. Keep `"quietStartup": true` and launch with `--verbose` (`TYPO_AGENT_DIR=/tmp/typo-cli-05 typo --offline --verbose`) -> `--verbose` overrides `quietStartup`, forcing **both** the Welcome Card and expanded multi-line startup sections (`[Context]` with full display paths, `[Prompts]` / `[Skills]` / `[Extensions]` grouped by `user` / `project` / `path` instead of comma-joined one-liners). Exit with `Ctrl+D`.
  6. Run `typo --use-theme` (missing theme value) -> Exits immediately with status `1` and prints an error stating `--use-theme requires a theme name`.
- **Ideal path:** Combine `--theme <file.json> --use-theme <name>` for zero-mutation theme testing, and set `quietStartup: "header"` for a clean Welcome Card without startup resource lists (using `--verbose` on demand when debugging discovery).
- **Alternate paths:**
  - Toggle `Quiet startup` live via `/settings` → `Quiet startup` (cycles `true` → `header` → `false` and writes `settings.json` with bool `true`/`false` or string `"header"`).
  - Pass `--theme /path/to/dir` (directory of `.json` theme files, shallow-scanned) or drop custom `.json` files into `~/.typo/agent/themes/` for automatic discovery.
  - Pass `--export session.jsonl out.html --theme ./solar-mist.json --use-theme solar-mist` to render a headless HTML export with the custom theme.
- **Edge cases:**
  - **Non-interactive stdout/stdin (`echo hi | typo --use-theme nord`):** `initial_theme` only applies `--use-theme` when `args.is_interactive()` is true (or during `--export`), so print mode ignores terminal canvas painting.
  - **Duplicate theme names across roots:** Precedence follows CLI `--theme` → project → user → packages; first root wins collisions, and broken/unparseable JSON theme files are omitted from `/theme`'s available list rather than crashing startup.
  - **Missing value followed by another flag (`typo --use-theme --offline`):** Parser detects next token starts with `-` and rejects it with `--use-theme requires a theme name` (exit `1`).
- **Walk mode:** `tmux`

---

### [TMP-01-6] Fullscreen vs Regular TUI Mode (`--tui-mode regular`) & Live Switching via `/settings`
- **Type:** Medium
- **Topic:** 01-first-run-and-onboarding
- **Persona:** Terminal power user who normally works in fullscreen alternate-screen mode, sometimes wants native terminal scrollback (`--tui-mode regular`), and wants to switch modes mid-session without restarting Typo.
- **Goal:** Compare default fullscreen launch against `--tui-mode regular`, then live-switch between `fullscreen` and `regular` inside an active session via `/settings` while preserving the session and transcript.
- **Entry:**
  - Launch A: `TYPO_AGENT_DIR=/tmp/typo-mode-06 TYPO_SKIP_ONBOARDING=1 typo --offline --tui-mode regular`
  - Launch B: `TYPO_AGENT_DIR=/tmp/typo-mode-06 typo --offline`
- **Keyboard path:** `/settings` + `Enter`, type `tui` to filter to `TUI mode`, `Enter` (or `Space`) to toggle `regular` ↔ `fullscreen`, `Esc` (`\x1b` VT100 / `\x1b[27u` Kitty) to close `/settings`, then `Ctrl+D` (`\x04`) to exit
- **Preconditions:**
  - `/tmp/typo-mode-06` is an empty config directory.
  - Running in an interactive TTY (`>= 80x24`).
- **Steps:**
  1. Run Launch A (`TYPO_AGENT_DIR=/tmp/typo-mode-06 TYPO_SKIP_ONBOARDING=1 typo --offline --tui-mode regular`) -> Typo does **not** enter alternate screen (`\x1b[?1049h` is not emitted); Welcome Card prints directly into normal terminal scrollback with `Theme: system  (run /theme to change)` (inheriting terminal native background, since regular mode disables `default_obsidian`), followed by the inline prompt editor.
  2. Type `/name mode-switch-check` + `Enter` -> Session name updates inline (`mode-switch-check`) so session continuity can be verified across the mode transition.
  3. Type `/settings` + `Enter` -> Opens the searchable **Settings** menu. Type `tui` -> Filters list to `TUI mode` showing current value `regular` and description `Interface layout; regular mode uses the terminal's normal scrollback`.
  4. Press `Enter` (or `Space`) -> `TUI mode` toggles from `regular` to `fullscreen` and saves `"tuiMode": "fullscreen"` to `/tmp/typo-mode-06/settings.json`.
  5. Press `Esc` to close `/settings` -> Typo detects `agent.settings.fullscreen != fullscreen`, tears down the `InlineEditor`, resets image lifecycle/capabilities, prints ` TUI mode: fullscreen`, opens `FullscreenEditor` (entering alternate screen `\x1b[?1049h` with SGR mouse tracking), restores prompt history, and renders the fullscreen viewport with the Welcome Card and footer showing session name `mode-switch-check`.
  6. Type `/settings` + `Enter`, type `tui`, press `Enter` to toggle `TUI mode` back to `regular`, and press `Esc` -> Typo drops `FullscreenEditor` (leaving alternate screen), prints ` TUI mode: regular`, re-opens `InlineEditor` in normal scrollback, preserves session `mode-switch-check` and history, and persists `"tuiMode": "regular"` in `settings.json`.
  7. Exit with `Ctrl+D`, then launch `TYPO_AGENT_DIR=/tmp/typo-mode-06 typo --offline` without `--tui-mode` -> Typo respects the saved `"tuiMode": "regular"` and starts directly in regular inline mode.
- **Ideal path:** Launch with `--tui-mode regular` for one-off scrollback sessions, or use `/settings` → type `tui` → `Enter` → `Esc` to switch live and persist `tuiMode`.
- **Alternate paths:**
  - Override a saved `"tuiMode": "regular"` for a single run via `typo --tui-mode fullscreen`.
  - Use `↑`/`↓` or `PageUp`/`PageDown` inside `/settings` instead of typing `tui` to locate `TUI mode`.
- **Edge cases:**
  - **Invalid CLI value (`typo --tui-mode split`):** Exits immediately with status `1` and an error requiring `regular or fullscreen`.
  - **Missing CLI value (`typo --tui-mode`):** Exits with status `1` (`--tui-mode requires regular or fullscreen`).
  - **Multiplexer mouse tracking (`TMUX` / `ZELLIJ` / `TERM=tmux*` or `screen*`):** Switching into fullscreen under a multiplexer enables button-only SGR mouse tracking (`\x1b[?1000h\x1b[?1006h`) rather than any-event motion (`\x1b[?1003h\x1b[?1006h`).
  - **Inline image settings visibility:** Settings `show-images` and `image-width` in `/settings` automatically show or hide depending on whether the terminal's image protocol is available in the active TUI mode (`regular` vs `fullscreen`).
- **Walk mode:** `kitty-pty`
