# Topic 05 — Settings Menu, Project Trust & Config Resilience

> **Topic ID:** `05-settings-trust-and-configuration`
> **Primary sources:** `src/interactive/settings.rs`, `src/interactive/settings_thinking.rs`, `src/interactive/settings/theme.rs`, `src/session_picker.rs` (`settings_menu`, `select_trust`), `src/resources.rs`, `src/process_env.rs`, `src/startup_session.rs`, `src/auth_command.rs`, `src/packages/cli.rs`, `src/package_config.rs`, `src/mcp.rs`, `src/interactive.rs`, `src/lib.rs`

---

### [TMP-05-1] Filtering, Cycling, and Persisting Core Preferences in `/settings` Across Restarts

- **Type:** Medium
- **Topic:** `05-settings-trust-and-configuration`
- **Persona:** Regular Typo developer customizing workspace density, startup noise, escape behavior, and thinking-block visibility to match their daily terminal workflow.
- **Goal:** Open `/settings`, filter and cycle `editorPaddingX`, `quietStartup`, `doubleEscapeAction`, and `hideThinkingBlock`, confirm they persist to global `settings.json`, and verify their live and post-restart effects.
- **Entry:** Interactive TUI session (`typo` in a TTY, fullscreen mode) with an active model and a clean isolated `TYPO_AGENT_DIR`.
- **Keyboard path:** `/settings` `Enter` → type `editor` → `Enter` (cycles `Editor padding`) → `Ctrl+U` → type `quiet` → `Enter` (cycles `Quiet startup`) → `Ctrl+U` → type `double` → `Enter` (cycles `Double-escape action`) → `Ctrl+U` → type `hide` → `Enter` (cycles `Hide thinking`) → `Esc` → verify in-session behavior (`Esc` `Esc`, `Ctrl+T`) → `/quit` `Enter` → relaunch `typo`.
- **Preconditions:**
  - `TYPO_AGENT_DIR` points to a fresh temporary directory with `TYPO_SKIP_ONBOARDING=1` and a valid provider credential (e.g., `OPENAI_API_KEY` or `auth.json`), plus at least one `AGENTS.md` context file so startup details are observable before `quietStartup` is changed.
  - Default `settings.json` has no overrides (`editorPaddingX`: `0`, `quietStartup`: `"header"`, `doubleEscapeAction`: `tree`, `hideThinkingBlock`: `false`).
- **Steps:**
  1. Launch `typo` in a TTY (`>= 80x24`). Confirm the Welcome Card and `[Context]` startup details appear, and note the input editor's horizontal padding (`0`).
  2. Type `/settings` and press `Enter`. Confirm the searchable **Settings** menu opens with `Search: `, row highlight `>`, current values in accent color, the active row's description below the list, and the footer hint.
  3. With the search query still empty, press `Space` on the first setting (`Auto-compact`) and verify it cycles `true` → `false`, then press `Space` again to restore `true`.
  4. Type `editor padding` into the search filter. Notice that pressing `Space` while the query is non-empty appends a space to the search string rather than cycling the highlighted row. Confirm `Editor padding    0` is filtered to the top and its description reads `Horizontal padding for input editor (0-3)`.
  5. Press `Enter` twice to cycle `Editor padding` (`0` → `1` → `2`).
  6. Press `Ctrl+U` to clear the search query, type `quiet`, and press `Enter` to cycle `Quiet startup` from `false` to `true`, then `Enter` again to `header` (note: choices are `["true", "header", "false"]`).
  7. Press `Ctrl+U`, type `double`, and press `Enter` once to cycle `Double-escape action` from `tree` to `fork`.
  8. Press `Ctrl+U`, type `hide`, and press `Enter` once to toggle `Hide thinking` from `false` to `true`.
  9. Press `Esc` to close `/settings` and return to the interactive prompt editor.
  10. Observe that the prompt editor immediately reflects `editorPaddingX = 2` (visible left/right inset inside the editor border) and fullscreen redraws the transcript with thinking blocks hidden.
  11. With an empty editor, press `Esc` twice within 500ms. Confirm it invokes `/fork` (showing `No messages to fork from` on an empty session, or opening **Fork from Message** if user messages exist) instead of `/tree`.
  12. Inspect `$TYPO_AGENT_DIR/settings.json` (via `!!cat "$TYPO_AGENT_DIR/settings.json"` or in another shell) and confirm exact keys/types: `"editorPaddingX": 2`, `"quietStartup": "header"`, `"doubleEscapeAction": "fork"`, `"hideThinkingBlock": true`.
  13. Quit with `/quit` and relaunch `typo` in the same directory.
  14. Verify on restart that:
      - The Welcome Card still renders (`quietStartup: "header"` keeps the header) while `[Context]`/`[Skills]`/`[Extensions]` startup detail sections are suppressed.
      - Editor horizontal padding remains `2`.
      - Opening `/settings` shows all four persisted values intact (`2`, `header`, `fork`, `true`).
- **Ideal path:** Every filtered setting cycles immediately via `Enter`, persists atomically to `settings.json` under its file lock, updates live editor/transcript state upon closing `/settings`, and reproduces identical behavior after restarting Typo.
- **Alternate paths:**
  - Setting `Quiet startup` to `true` (stored as JSON boolean `true`) suppresses both startup details and the Welcome Card on restart; launching with `typo --verbose` temporarily overrides `quietStartup` to display both the header and full startup details without modifying `settings.json`.
  - Pressing `Ctrl+T` in the main editor toggles `hideThinkingBlock` directly, writes it to `settings.json`, and prints `Thinking blocks: visible` / `Thinking blocks: hidden`; reopening `/settings` reflects the updated value.
  - Cycling `Double-escape action` to `none` makes double-`Esc` on an empty editor a silent no-op.
  - Cycling `TUI mode` between `fullscreen` and `regular` inside `/settings` live-reopens the editor in the target mode upon closing `/settings` and prints ` TUI mode: regular` / ` TUI mode: fullscreen`.
- **Edge cases:**
  - Typing a query that matches no setting label (e.g., `zzzzz`) displays `No matching settings` in the description line; pressing `Enter`, `Up`, or `Down` does not panic or mutate any setting.
  - `Show images` and `Image width` rows are automatically omitted from `/settings` when the terminal does not support an inline image protocol in the active TUI mode.
  - Pressing `Space` while `Search:` is non-empty inserts a literal space into the filter (`Key::Enter | Key::Text(' ') if key == Key::Enter || query.is_empty()`), so multi-word filters like `double escape` work cleanly without accidentally toggling the top result.
  - If a trusted project `.pi/settings.json` overrides a setting (e.g., `compaction.enabled`), global changes write to `$TYPO_AGENT_DIR/settings.json` while effective runtime behavior honors project precedence.
- **Walk mode:** `PTY`

---

### [TMP-05-2] Navigating `/settings` Submenus: Warnings, Per-Model Thinking Batch Editor, and Live Theme Preview

- **Type:** Long
- **Topic:** `05-settings-trust-and-configuration`
- **Persona:** Power user running multiple reasoning models across dark and light macOS terminal profiles who wants fine-grained thinking defaults, quiet billing warnings, and an automatic light/dark theme pair.
- **Goal:** Use all three `/settings` submenus (`Warnings`, `Default thinking level per model`, and `Theme`), verify batch editing and `(clear override)` in the 2-step thinking editor, verify live theme preview and `Esc` rollback, and confirm persisted JSON state.
- **Entry:** Interactive fullscreen TUI (`typo`) with at least two available reasoning-capable models (e.g., an active model and a secondary model from the same or another configured provider).
- **Keyboard path:** `/settings` `Enter` → type `warn` `Enter` → `Enter`/`Space` → `Esc` → `Ctrl+U` → type `thinking` `Enter` → `Enter` (model 1) → `↓` `Enter` (set level, loops back to Step 1/2) → type `<model2>` `Enter` → `↓` `Enter` → select model 1 `Enter` → navigate to `(clear override)` `Enter` → `Esc` → `Ctrl+U` → type `theme` `Enter` → `↓` `↓` (live preview) → `Esc` (verify revert) → `Enter` → select `automatic` `Enter` → configure `Light theme` / `Dark theme` → `Apply` `Enter` → `Esc`.
- **Preconditions:**
  - `TYPO_AGENT_DIR` configured with at least one provider whose catalog includes multiple reasoning-capable models (e.g., Anthropic or OpenAI).
  - Global `settings.json` has no `warnings`, `modelThinkingLevels`, or custom `theme` overrides yet (default fullscreen theme is `obsidian`, global `defaultThinkingLevel` defaults to `medium`).
- **Steps:**
  1. Open `/settings`. Locate `Warnings    configure`, `Default thinking level per model    none`, and `Theme    obsidian`.
  2. **Warnings submenu:** Filter by `warn` and press `Enter` to open the Warnings submenu. Confirm the bordered single-option screen shows `→ Anthropic extra usage  true` with description `Warn when Anthropic subscription auth may use paid extra usage`.
  3. Press `Space` (or `Enter`). Confirm the row updates to `→ Anthropic extra usage  false` and `$TYPO_AGENT_DIR/settings.json` records `{"warnings": {"anthropicExtraUsage": false}}`.
  4. Press `Esc` to return to the main `/settings` list.
  5. **Per-Model Thinking 2-step batch editor:** Press `Ctrl+U`, type `thinking`, and press `Enter` on `Default thinking level per model`.
  6. Confirm **Step 1/2** renders: `Per-Model Thinking Level` / `Step 1/2 · Select a model to configure` with the currently active model sorted at the top (followed by the saved default model, then remaining models by provider).
  7. Press `Enter` on the active model (`<id> [<provider>]`). Confirm **Step 2/2** renders: `Thinking Level for <id> [<provider>]` / `Step 2/2 · Select default thinking level for this model`, listing only the levels supported by that model, with no `(clear override)` row yet.
  8. Move with `↓` to `high` and press `Enter`. Confirm:
     - `modelThinkingLevels["<provider>/<id>"] = "high"` is saved to `settings.json`.
     - Because this is the currently active model, the live session immediately switches its thinking level to `high` (emitting a thinking-level session event).
     - The submenu automatically loops back to **Step 1/2** with an empty filter and shows `high` beside the configured model.
  9. Type part of a second model's name to fuzzy-filter Step 1/2, press `Enter`, select `low`, and press `Enter`. Confirm Step 1/2 returns with both overrides visible.
  10. Re-select the first (active) model and press `Enter`. Confirm the active override has a `✓` checkmark beside `high` and a new bottom row appears: `(clear override)  Revert to global default (medium)`.
  11. Move to `(clear override)` and press `Enter`. Confirm the first model's entry is removed from `modelThinkingLevels`, the active session reverts to the global default (`medium`), and Step 1/2 shows only the second model with an override.
  12. Press `Esc` from Step 1/2 to return to `/settings`. Confirm the row value updated dynamically from `none` to `1 configured`.
  13. **Theme submenu live preview & cancel rollback:** Press `Ctrl+U`, type `theme`, and press `Enter`. Confirm the **Theme** picker opens listing `system`, `automatic`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light` (with `✓` on `obsidian` and inline descriptions when width `> 40`).
  14. Press `↓` repeatedly across `ember`, `nord`, and `paper`. Observe the full-screen canvas background, text foreground, and accent colors live-preview on every cursor movement.
  15. Press `Esc` without pressing `Enter`. Confirm `theme_preview` clears immediately, the canvas snaps back to `obsidian`, and `settings.json` has no `theme` change.
  16. Press `Enter` on `Theme` again, move to `automatic`, and press `Enter`. Confirm the 4-item **Automatic Theme** submenu opens (`Light theme`, `Dark theme`, `Apply`, `Change mode`).
  17. Press `Enter` on `Light theme`, preview and select `paper` (`Enter`). Then move to `Dark theme`, press `Enter`, preview and select `nord` (`Enter`).
  18. Move to `Apply` (`save and go back`) and press `Enter`. Confirm `/settings` now shows `Theme    paper/nord`, `settings.json` stores `"theme": "paper/nord"`, and pressing `Esc` exits `/settings` with the redraw matching the terminal's light/dark polarity.
- **Ideal path:** All three submenus reuse the active terminal cleanly without leaving alternate-screen artifacts, return updated summary values to `/settings` (`1 configured`, `paper/nord`), persist valid JSON, and immediately update active session thinking and theme rendering.
- **Alternate paths:**
  - From the **Automatic Theme** submenu, selecting `Change mode` (`switch to single theme`) returns to the single-theme list pre-selecting whichever half of the pair matches the current terminal polarity (`light` or `dark`).
  - Inside Step 2/2 of Per-Model Thinking, pressing `Esc` returns to Step 1/2 (clearing the filter) without modifying `settings.json`; pressing `Esc` again exits to `/settings`.
  - Clearing the *last* remaining override in `modelThinkingLevels` deletes the empty `modelThinkingLevels` key completely from `settings.json` and updates the `/settings` row back to `none`.
- **Edge cases:**
  - Opening `Default thinking level per model` when zero models are available (no API keys / no providers) renders `No models available` / `Log in to a provider or configure an API key first` and cleanly exits on `Esc`, `Ctrl+C`, or `Ctrl+D`.
  - Narrow terminal (`<= 40` columns) in the Theme submenu hides inline theme descriptions and shows names only without wrapping/corrupting rows.
  - Pressing `Esc` inside nested `Light Theme` or `Dark Theme` pickers reverts the preview to the current automatic pair without changing `state.light` or `state.dark`.
- **Walk mode:** `PTY`

---

### [TMP-05-3] Project Trust Lifecycle: Startup Prompt, `/trust`, CLI Overrides, and Untrusted `-l` Gating

- **Type:** Long
- **Topic:** `05-settings-trust-and-configuration`
- **Persona:** Security-conscious engineer cloning an unfamiliar repository that ships `.pi/settings.json`, `.pi/extensions/`, and `.pi/mcp.json`, who wants strict control over when project-local code and config execute.
- **Goal:** Exercise the full project trust lifecycle: startup trust prompt (`Trust`, `Trust parent folder`, `Trust (this session only)`, `Do not trust`), untrusted `-l` CLI subcommand gating, `--approve`/`--no-approve` one-off overrides, and in-session `/trust` management with ancestor inheritance.
- **Entry:** Shell in a newly created parent workspace `/tmp/typo-trust-test/org/repo` containing `.pi/settings.json` (e.g., `{"editorPaddingX": 3}`) and a second sibling repo `/tmp/typo-trust-test/org/repo-b` with `.pi/settings.json`, using an isolated `TYPO_AGENT_DIR`.
- **Keyboard path:**
  - Startup prompt 1: `↓` `↓` (`Trust (this session only)`) `Enter` → verify → `/quit` `Enter`
  - Startup prompt 2: `↓` `↓` `↓` (`Do not trust`) `Enter` → verify → `/trust` `Enter` → `↓` (`Trust parent folder (...)`) `Enter` → `/quit` `Enter`
- **Preconditions:**
  - Clean `TYPO_AGENT_DIR` with `TYPO_SKIP_ONBOARDING=1` and `defaultProjectTrust` at its default (`"ask"`). No `trust.json` exists yet.
  - `/tmp/typo-trust-test/org/repo/.pi/settings.json` contains `{"editorPaddingX": 3}` (distinct from global `0`).
  - `/tmp/typo-trust-test/org/repo-b/.pi/settings.json` contains `{"editorPaddingX": 2}`.
- **Steps:**
  1. **Untrusted `-l` CLI gating (before trusting):** From `org/repo`, run non-interactive/local CLI commands with `--no-approve` (or in non-TTY / after declining trust):
     - Run `typo install ./dummy-pkg -l --no-approve` → exits non-zero with `Project is not trusted. Use --approve to modify local package config.`
     - Run `typo remove ./dummy-pkg -l --no-approve` → exits non-zero with `Project is not trusted. Use --approve to modify local package config.`
     - Run `typo config -l --no-approve` → exits non-zero with `Project is not trusted. Use --approve to modify local resource config.`
     - Run `typo mcp add demo -l -- echo ok` → writes `.pi/mcp.json` and emits warning: `The project is not trusted, so <path>/.pi/mcp.json is ignored until you start typo in the project and trust it.`
  2. **Startup trust prompt (`Trust (this session only)`):** Launch `typo` interactively in `org/repo`. Confirm the **Trust project folder?** screen appears showing the canonicalized path, explanatory subtitle (`Trust allows typo to load project settings and execute project extensions.`), and 5 options:
     - `Trust`
     - `Trust parent folder (<parent>)`
     - `Trust (this session only)`
     - `Do not trust`
     - `Do not trust (this session only)`
  3. Navigate with `↓` (or `j`) to `Trust (this session only)` and press `Enter`. Confirm:
     - Project `.pi/settings.json` is loaded for this session (`Editor padding` in `/settings` shows `3`).
     - `$TYPO_AGENT_DIR/trust.json` is **not** written with a persistent entry for `org/repo`.
  4. Exit with `/quit` and relaunch `typo` in `org/repo`. Confirm **Trust project folder?** appears again (because the previous decision was session-only).
  5. **Startup trust prompt (`Do not trust`):** Select `Do not trust` and press `Enter`. Confirm:
     - `$TYPO_AGENT_DIR/trust.json` persists `{"<canonical>/org/repo": false}`.
     - `.pi/settings.json` is ignored (`Editor padding` stays `0`).
     - Running `typo config -l` or `typo install ./dummy -l` in another shell now fails immediately without prompting (`Project is not trusted. Use --approve to modify local ...`).
  6. **CLI overrides (`--approve` / `--no-approve`):** Exit and run `typo --approve` (or `-a`) in `org/repo`. Confirm Typo skips the trust prompt, loads `.pi/settings.json` (`editorPaddingX = 3`), and leaves `trust.json` unchanged (`false`). Similarly, confirm `typo config -l --approve` bypasses the untrusted error for that command.
  7. **In-session `/trust` & parent folder inheritance:** Launch `typo` normally in `org/repo` (starts untrusted via saved `false`). Run `/trust`.
  8. Confirm the **Project trust** selector displays:
     - `Saved decision: untrusted (<canonical>/org/repo)`
     - `Current session: untrusted`
     - Only the 3 persistent options (`Trust`, `Trust parent folder (<canonical>/org)`, `Do not trust`) — no `(this session only)` choices — with `✓` beside `Do not trust`.
  9. Select `Trust parent folder (<canonical>/org)` and press `Enter`. Confirm Typo prints: `Saved trust decision: trusted. Restart typo for this to take effect.`
  10. Inspect `$TYPO_AGENT_DIR/trust.json`: confirm the child entry `<canonical>/org/repo` was removed and `<canonical>/org` is saved as `true`.
  11. Exit and launch `typo` in sibling directory `org/repo-b`. Confirm no startup trust prompt appears, `.pi/settings.json` (`editorPaddingX = 2`) loads automatically via ancestor inheritance, and `/trust` displays `Saved decision: trusted (inherited from <canonical>/org)` and `Current session: trusted`.
  12. Finally, launch `typo --no-approve` (`-na`) in `org/repo-b` and confirm it overrides inherited trust for that single run (`Current session: untrusted`, `.pi/settings.json` ignored) without mutating `trust.json`.
- **Ideal path:** Untrusted `.pi/` resources are never loaded automatically; session-only choices stay ephemeral; persistent decisions write canonical paths to `trust.json`; parent trust cleans up redundant child entries and cascades cleanly to sibling subdirectories; `--approve`/`--no-approve` override per invocation.
- **Alternate paths:**
  - Setting `Default project trust` in `/settings` to `Always trust` (`"always"`) or `Never trust` (`"never"`) changes the fallback when no saved `trust.json` entry or CLI flag applies.
  - Pressing `Esc`/`Ctrl+C`/`Ctrl+D` on the startup **Trust project folder?** prompt treats the project as untrusted for that session without writing `trust.json`; pressing `Esc` in `/trust` cancels without printing a save message or changing `trust.json`.
  - Opening a workspace with *no* `.pi/` resources (and no project `.agents/skills` outside `$HOME`) skips the startup trust prompt entirely.
- **Edge cases:**
  - Launching Typo via a symlinked directory path canonicalizes `cwd` (`cwd.canonicalize()`) before matching `trust.json`, so symlink aliases cannot bypass a saved `false` decision or duplicate entries.
  - Non-interactive modes (`-p`, `--mode json`, `--mode rpc`, or non-TTY stdin/stdout) never block on an interactive trust prompt — when undecided and `defaultProjectTrust` is `"ask"`, they default to untrusted unless `--approve` is passed or `trust.json` already trusts the path/ancestor.
  - `typo update` without `--approve`/`--no-approve` checks `trust.json` non-interactively and only updates trusted project packages.
- **Walk mode:** `PTY` + `CLI`

---

### [TMP-05-4] Environment Variable Isolation & Precedence (`TYPO_AGENT_DIR`, `TYPO_SESSION_DIR`, `TYPO_OFFLINE`)

- **Type:** Short
- **Topic:** `05-settings-trust-and-configuration`
- **Persona:** Developer maintaining side-by-side Pi and Typo configurations, running sandboxed CI/air-gapped tests with isolated agent and session directories.
- **Goal:** Verify environment variable precedence between `TYPO_*` and legacy `PI_*` variables for agent config, session storage, and offline execution, including child-process environment propagation.
- **Entry:** Shell commands invoking `typo` in print/interactive modes with explicit temporary directories and environment variables.
- **Keyboard path:** CLI invocations + interactive `/session` `Enter`, `!!env | grep -E 'AI_AGENT|PI_|TYPO_'` `Enter`, `/bug` `Enter` (offline upload check), `/quit` `Enter`.
- **Preconditions:**
  - Three empty temporary directories: `/tmp/agent-typo`, `/tmp/agent-pi`, `/tmp/sessions-typo`, `/tmp/sessions-pi`, `/tmp/sessions-cli`.
  - `/tmp/agent-typo/settings.json` contains `{"editorPaddingX": 3}` and `/tmp/agent-pi/settings.json` contains `{"editorPaddingX": 1}`.
  - `TYPO_SKIP_ONBOARDING=1` set for interactive checks (or verify `PI_CODING_AGENT_DIR` alone also suppresses onboarding).
- **Steps:**
  1. **Agent dir precedence (`TYPO_AGENT_DIR` > `PI_CODING_AGENT_DIR`):**
     - Launch `TYPO_AGENT_DIR=/tmp/agent-typo PI_CODING_AGENT_DIR=/tmp/agent-pi TYPO_SKIP_ONBOARDING=1 typo`.
     - Open `/settings` and verify `Editor padding` is `3` (loaded from `/tmp/agent-typo/settings.json`, proving `TYPO_AGENT_DIR` overrides `PI_CODING_AGENT_DIR`).
     - Relaunch with `TYPO_AGENT_DIR="" PI_CODING_AGENT_DIR=/tmp/agent-pi typo` (empty `TYPO_AGENT_DIR` falls back to `PI_CODING_AGENT_DIR`, and `PI_CODING_AGENT_DIR` suppresses the first-run Color Mode Picker). Verify `Editor padding` is `1`.
  2. **Session dir precedence (`--session-dir` > `TYPO_SESSION_DIR` > `PI_CODING_AGENT_SESSION_DIR` > `settings.json`):**
     - Launch `TYPO_AGENT_DIR=/tmp/agent-typo TYPO_SESSION_DIR=/tmp/sessions-typo PI_CODING_AGENT_SESSION_DIR=/tmp/sessions-pi TYPO_SKIP_ONBOARDING=1 typo` and run `/session`. Confirm `File:` starts with `/tmp/sessions-typo/`.
     - Relaunch with `--session-dir /tmp/sessions-cli` alongside `TYPO_SESSION_DIR=/tmp/sessions-typo`, and run `/session`. Confirm `File:` starts with `/tmp/sessions-cli/` (CLI flag wins over env var).
     - Relaunch with only `PI_CODING_AGENT_SESSION_DIR=/tmp/sessions-pi` (and no `TYPO_SESSION_DIR`/`--session-dir`) and run `/session`. Confirm `File:` starts with `/tmp/sessions-pi/`.
  3. **Offline mode & child-process propagation (`TYPO_OFFLINE` / `PI_OFFLINE`):**
     - Launch `TYPO_AGENT_DIR=/tmp/agent-typo TYPO_OFFLINE=1 TYPO_SKIP_ONBOARDING=1 typo`.
     - Run `!!env | grep -E '^(AI_AGENT|PI_CODING_AGENT|PI_OFFLINE|PI_SKIP_VERSION_CHECK)='` inside Typo. Confirm child shell processes receive `AI_AGENT=pi`, `PI_CODING_AGENT=true`, `PI_OFFLINE=1`, and `PI_SKIP_VERSION_CHECK=1`.
     - Verify `TYPO_OFFLINE=true` and `PI_OFFLINE=yes` enable the same offline mode, and confirm startup completes without remote catalog refresh or managed tool download attempts.
- **Ideal path:** Every `TYPO_*` variable takes strict precedence over its `PI_*` fallback, CLI `--session-dir` overrides all session env vars, empty-string env vars are ignored cleanly, and `TYPO_OFFLINE` propagates offline flags into child processes without leaking mutations to the parent shell.
- **Alternate paths:**
  - Setting `"sessionDir": "/tmp/sessions-from-settings"` in global `settings.json` (or project `.pi/settings.json`, only when trust was already decided by `--approve`, a saved decision or `defaultProjectTrust: "always"`) takes effect only when `--session-dir`, `TYPO_SESSION_DIR`, and `PI_CODING_AGENT_SESSION_DIR` are all unset/empty (with project `sessionDir` overriding global `sessionDir`).
  - Passing `--no-session` ignores all `sessionDir` env vars and settings; `/session` reports `File: In-memory`.
  - In offline mode (`TYPO_OFFLINE=1` or `--offline`), reaching the final step of `/bug` blocks `Upload Report` and guides the user to `Export as Zip`.
- **Edge cases:**
  - Tilde paths (`~/custom-agent`) and `file://` URLs passed in `TYPO_AGENT_DIR` or `TYPO_SESSION_DIR` are normalized via `path_input::normalize` instead of creating literal `~` directories.
  - Non-truthy values like `TYPO_OFFLINE=0` or `TYPO_OFFLINE=false` do not trigger offline mode (only `1`, `true`, `yes` case-insensitively).
  - If `httpProxy` is configured in `settings.json` while `HTTP_PROXY`/`HTTPS_PROXY` are unset in the environment, `process_env::command` injects them (and lowercase `http_proxy` for `curl`) into child processes without overwriting explicit shell proxy env vars.
- **Walk mode:** `CLI` + `PTY`

---

### [TMP-05-5] Corrupt Config & Legacy Migration Resilience (`settings.json`, `models.json`, `auth.json`)

- **Type:** Medium
- **Topic:** `05-settings-trust-and-configuration`
- **Persona:** Developer who hand-edited JSON config files with a syntax mistake or is migrating an existing Pi setup with legacy keys and `hooks/`/`tools/`/`commands/` directories.
- **Goal:** Verify that Typo handles malformed `settings.json`, `models.json`, and `auth.json` gracefully without crashing or destroying broken user files, surfaces actionable diagnostics on startup/`/reload`/`typo auth check`, and migrates legacy configuration cleanly.
- **Entry:** Isolated `TYPO_AGENT_DIR` fixtures containing intentionally corrupted `settings.json`, `models.json`, and `auth.json`, plus a separate legacy fixture directory for migration checks.
- **Keyboard path:** Launch `typo` → inspect stderr warnings → `/settings` `Enter` → try cycling a setting `Enter` → verify file preserved → fix `models.json` → `/reload` `Enter` → `/quit` `Enter` → run `typo auth check --provider openai --json`.
- **Preconditions:**
  - Fixture A (`$TYPO_AGENT_DIR`):
    - `settings.json` contains broken JSON: `{"editorPaddingX": 2, "quietStartup": ` (truncated).
    - `models.json` contains broken JSON: `{"providers": {"custom": {bad}}}`.
    - `auth.json` contains broken JSON (or literal `null`).
  - Fixture B (legacy migration workspace + agent dir):
    - `settings.json` contains legacy keys: `{"queueMode": "all", "websockets": true, "skills": {"enableSkillCommands": false, "customDirectories": ["./extra-skills"]}, "retry": {"maxDelayMs": 5000}}`.
    - Global `commands/review.md` exists (with no `prompts/` directory yet), and project `.pi/hooks/` exists.
- **Steps:**
  1. **Malformed `settings.json` non-clobbering resilience:** With Fixture A's broken `settings.json` (and valid/absent `models.json` & `auth.json`), launch `typo` in a TTY.
  2. Confirm Typo does **not** crash: stderr prints `Warning: Invalid settings file <path>/settings.json: ...` once, and Typo enters the interactive TUI using default settings (`editorPaddingX = 0`).
  3. Open `/settings` and attempt to cycle `Auto-compact` (or press `Ctrl+T` in the editor). Confirm the strict writer (`config()` via `update_global_settings`) rejects the mutation with a parse error instead of overwriting `settings.json`, and verify the original broken bytes in `settings.json` remain untouched on disk for the user to repair.
  4. **Malformed `models.json` at startup and `/reload`:** Introduce Fixture A's broken `models.json` (with valid `settings.json`) and launch `typo`. Confirm stderr prints `models.json error: ...` on startup while the TUI still opens cleanly.
  5. Run `/reload` while `models.json` is still broken. Confirm `models.json error: ...` is reported again.
  6. Fix `models.json` to valid JSON (e.g., `{"providers": {}}` — noting `models.json` also accepts `//` comments and trailing commas) and run `/reload` again. Confirm no `models.json error:` is emitted and the reload notice completes cleanly.
  7. **Malformed `auth.json` via `typo auth check`:** Write truncated JSON (`{"openai":`) into `$TYPO_AGENT_DIR/auth.json` and run:
     `typo auth check --provider openai --json; echo "exit=$?"`
     Confirm stdout prints `{"status":"invalid","provider":"openai","reason":"invalid_state"}` and the process exits with code `2`.
  8. Replace `auth.json` with literal `null` and re-run `typo auth check --provider openai --json` (both default and with `--no-refresh`). Confirm both report `status: "invalid"`, `reason: "invalid_state"`, and exit code `2`.
  9. **Legacy config & directory migrations:** Launch `typo` against Fixture B. Confirm:
     - `commands/` is migrated to `prompts/` (`Migrated Global commands/ → prompts/`).
     - Legacy `.pi/hooks/` triggers `Warning: Project hooks/ directory found. Hooks have been renamed to extensions.` followed by migration guidance and pauses interactive startup at `Press any key to continue...`.
     - Press any key to enter the TUI. Open `/settings` and verify legacy `settings.json` keys migrated transparently: `Steering mode` is `all` (from `queueMode`), `Transport` is `websocket` (from `websockets: true`), and `Skill commands` is `false` (from `skills.enableSkillCommands`).
- **Ideal path:** Corrupt files never cause panics or silent data loss; startup warnings clearly pinpoint the broken file path; `typo auth check` reliably signals invalid credential store state with exit code `2`; legacy Pi layouts migrate smoothly with clear interactive acknowledgment where manual action is required.
- **Alternate paths:**
  - If global `settings.json` is valid while a trusted project `.pi/settings.json` is malformed, Typo prints `Warning: Invalid settings file <cwd>/.pi/settings.json: ...` and still applies valid global settings.
  - Running `typo auth check --provider openai` (without `--json`) on corrupt `auth.json` prints `invalid` to stdout and still exits with code `2`.
  - If managed `rg`/`fd` binaries exist under `$TYPO_AGENT_DIR/tools/`, startup automatically moves them to `$TYPO_AGENT_DIR/bin/` (`Migrated managed binaries tools/ → bin/`); any *other* custom files in `tools/` trigger the deprecated custom tools warning instead.
- **Edge cases:**
  - A zero-byte (empty) `settings.json` or UTF-8 BOM-prefixed `settings.json` is accepted as an empty `{}` object without warnings.
  - A JSON primitive (e.g., `true` or `42`) or `null` in `settings.json` fails validation with `<path>: expected a settings object` and triggers the same non-clobbering fallback.
  - An empty `auth.json` is accepted as an empty store in normal read-write mode, whereas `typo auth check --no-refresh` uses the strict read-only reader (`config()`) and flags malformed/invalid structures with exit code `2`.
  - If both legacy (`queueMode`) and modern (`steeringMode`) keys exist in `settings.json`, migration preserves the explicit modern key without overwriting it.
- **Walk mode:** `CLI` + `PTY`
