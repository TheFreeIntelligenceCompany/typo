# Topic 07: Packages, Extensions, Skills & Prompt Templates

> **Topic ID:** `07-packages-extensions-skills-and-prompts`
> **Primary Sources:** `src/packages/cli.rs`, `src/package_config.rs`, `src/package_config/settings.rs`, `src/skills.rs`, `src/templates.rs`, `src/system_prompt.rs`, `src/interactive/startup.rs`, `src/keybindings.rs`, `src/extensions/custom_ui.rs`, `src/interactive/changelog.rs`, `src/interactive/bug.rs`

## Story Index

| ID | Title | Type | Walk Mode | Core Surface Covered |
|---|---|---|---|---|
| `TMP-07-1` | Install, inspect, update-validate, and remove a local package via CLI | Medium | Automated CLI | `typo install`, `typo list`, `typo update` conflict validation, `typo remove`/`uninstall`, `-l` trust gating |
| `TMP-07-2` | Toggle global and project-local resources in the `typo config` TUI | Medium | Interactive PTY | `typo config`, arrows/`PageUp`/`PageDown`, live filter, `Space`/`Enter` global `[x]`/`[ ]`, `Tab` local inherit/`[+]`/`[-]`, `Esc` exit |
| `TMP-07-3` | Load, suppress, and invoke skills and prompt templates with conflict diagnostics | Long | Interactive PTY + CLI | `--skill`, `--prompt-template`, `-ns`/`-np`, `/skill:<name>`, `/<template> args`, `[Skill conflicts]`, `[Prompt conflicts]` |
| `TMP-07-4` | Inspect and override project context files and system prompts | Short | Automated CLI + Interactive PTY | `AGENTS.md`/`CLAUDE.md` discovery, `-nc`, `--system-prompt`, repeatable `--append-system-prompt`, `/reload` |
| `TMP-07-5` | Run a JS/TS extension with custom slash command, custom UI, and reserved-key handling | Long | Interactive PTY | `-e`, `-ne`, extension slash commands, custom header & dialog overlays, reserved vs non-reserved shortcut conflicts, `/hotkeys` |
| `TMP-07-6` | Review release notes with `/changelog` and file a `/bug` report with offline zip fallback | Medium | Interactive PTY | Startup changelog banner, `/changelog`, `/bug` multi-step wizard, AI summary option, offline & upload-failure zip fallback |

---

### [TMP-07-1] Install, inspect, update-validate, and remove a local package via CLI

- **Type:** Medium
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Persona:** Maya, a platform engineer maintaining an internal Typo package (`./local-pkg`) containing shared team skills and prompt templates.
- **Goal:** Install a local package into user settings, verify its resolved path with `typo list`, check `typo update` flag handling, and cleanly uninstall it.
- **Entry:** Shell prompt in a workspace directory containing `./local-pkg` (a valid package directory with a `package.json` or `skills/`/`prompts/`/`extensions/` folders).
- **Keyboard path:** Non-interactive shell commands (`typo install ./local-pkg`, `typo list`, `typo update ...`, `typo remove ./local-pkg`, `typo uninstall ./local-pkg`).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` pointing to a clean config directory (no pre-installed packages in `settings.json`).
  - `./local-pkg` exists on disk in the current working directory.
  - Project directory is initially untrusted in `trust.json`.
- **Steps:**
  1. Run `typo list` before installing anything; verify it prints `No packages installed.` and exits `0`.
  2. Run `typo install ./local-pkg`; verify stdout prints `Installing ./local-pkg...` followed by `Installed ./local-pkg`, exits `0`, and records the package source in `$TYPO_AGENT_DIR/settings.json` under `packages`.
  3. Run `typo list`; verify stdout prints a `User packages:` header, the indented source entry, and the resolved filesystem path to `./local-pkg` underneath.
  4. Run `typo update --all --self` to verify target conflict validation; verify it exits non-zero with `--all cannot be combined with --self, --extensions, --models, or --extension` and the `Usage: typo update ...` line.
  5. Run `typo update --models ./local-pkg` and `typo update --extension ./local-pkg --extensions`; verify both fail fast with their respective conflict errors (`--models cannot be combined with a positional source` and `--extension cannot be combined with --self, --extensions, or --all`) before touching settings or network.
  6. Run `typo remove ./local-pkg`; verify stdout prints `Removing ./local-pkg...` and `Removed ./local-pkg`, and removes the entry from `$TYPO_AGENT_DIR/settings.json`.
  7. Run `typo list` again; verify `No packages installed.` is printed.
- **Ideal path:** `./local-pkg` installs cleanly into user `settings.json`, appears with its resolved path in `typo list`, conflicting `typo update` target combinations are rejected immediately with usage guidance, and `typo remove` cleanly removes the package so `typo list` returns empty.
- **Alternate paths:**
  - **Uninstall alias:** Re-install `./local-pkg` and remove it with `typo uninstall ./local-pkg`; verify identical removal behavior and output (`Removing ...` / `Removed ...`).
  - **Project-local install with trust approval:** Run `typo install ./local-pkg -l --approve`; verify it writes `.pi/settings.json` and `typo list --approve` displays a `Project packages:` section below any user packages (or on its own).
  - **Filtered package display:** When a package entry in `settings.json` is an object with resource filters (e.g., created by `typo config`), `typo list` appends ` (filtered)` after the package source line.
  - **Default `typo update` notice:** Running bare `typo update` (without `--extensions` or `--all`) prints `Extensions are skipped. Run typo update --extensions to update extensions.` before running the self-updater.
  - **Single-package update offline:** With `TYPO_OFFLINE=1` and `./local-pkg` installed, `typo update --extension ./local-pkg` matches the installed local package, skips network checks, prints `Updated ./local-pkg`, and exits `0`.
- **Edge cases:**
  - **Untrusted project-local mutation:** Running `typo install ./local-pkg -l` or `typo remove ./local-pkg -l` without `--approve` in an untrusted project exits non-zero with `Project is not trusted. Use --approve to modify local package config.`.
  - **Missing source argument:** `typo install` or `typo remove` with no positional source exits non-zero with `Missing install source.` / `Missing remove source.` and usage text.
  - **Duplicate or missing `--extension` value:** `typo update --extension` (missing value or followed by another `-flag`) errors with `Missing value for --extension.`; passing `--extension a --extension b` errors with `--extension can only be provided once`.
  - **Unknown package target on update:** `typo update --extension nonexistent` exits non-zero with `Error: No matching package found for nonexistent` (and appends `. Did you mean <source>?` when a shorthand npm/git name matches an installed package).
  - **Error prefix parity:** Failed `typo install` prefixes errors with `Error: `, whereas `typo remove` prints its no-match diagnostic bare.
- **Walk mode:** Automated CLI (deterministic in a temporary workspace with `TYPO_AGENT_DIR` and `TYPO_OFFLINE=1`, zero network required).

---

### [TMP-07-2] Toggle global and project-local resources in the `typo config` TUI

- **Type:** Medium
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Persona:** Devon, a senior developer working in a monorepo who wants `builtin:llama.cpp` disabled globally but needs a project-specific skill disabled only in the current repository while keeping global skills enabled elsewhere.
- **Goal:** Use `typo config` to filter, navigate, and toggle resources globally and then switch to Project Local mode to apply per-project overrides without starting an agent session.
- **Entry:** Interactive TTY shell inside a trusted project directory running `typo config`.
- **Keyboard path:** `Down` / `Up` → `PageDown` / `PageUp` → type `llama` → `Space` → `Ctrl+U` → `Tab` → type `review` → `Space` → `Space` → `Enter` → `Esc`.
- **Preconditions:**
  - Project directory is trusted in `trust.json` (or launched with `typo config --approve`).
  - At least one user-level skill/prompt (e.g., `~/.typo/agent/skills/code-review/SKILL.md`) and enough total resources (built-ins + user + project/package items) to test scrolling and filtering.
- **Steps:**
  1. Launch `typo config` in a TTY. Verify the full-screen TUI opens with header `Global Resources   Tab switch mode · Space toggle · Esc close`, subtitle showing `<agent_dir>/settings.json`, search input `> `, and grouped sections (`Built-in` with `codemode`, `llama.cpp`, `mcp`, `tool-search`; installed packages; `User (...)` resources) organized under resource kinds (`Extensions`, `Skills`, `Prompts`, `Themes`).
  2. Press `Down` and `Up` to move the `>` pointer row by row; press `PageDown` and `PageUp` to jump a screenful of items and verify the `(current/total)` indicator updates when the list exceeds visible rows (`height - 8`, minimum `5`).
  3. Type `llama` into the live filter. Verify the search prompt updates to `> llama`, cursor resets to index `0`, and the list narrows to matching items (`llama.cpp` under `Built-in` → `Extensions`).
  4. Press `Space` (or `Enter`) on `llama.cpp`. Verify the checkbox flips from `[x]` to `[ ]` immediately and persists `-builtin:llama.cpp` to `$TYPO_AGENT_DIR/settings.json`.
  5. Press `Ctrl+U` to clear the filter query back to `> ` (full list restored).
  6. Press `Tab` to switch modes. Verify the header changes to `Project Local Resources   Tab switch mode · Space cycle inherit/+/- · Esc close`, subtitle reads `.pi/settings.json · inherited global resources are dimmed`, and inherited user items display `· inherited global` on group headers and `inherited global` beside `[x]`/`[ ]`.
  7. Type `review` to filter to the inherited user skill `code-review` (currently `[x] code-review  inherited global`).
  8. Press `Space` once: verify state changes to `[-] code-review  project unload` and writes a `-<path>` override into `.pi/settings.json`.
  9. Press `Space` a second time: verify state cycles to `[+] code-review  project load` (`+<path>` in `.pi/settings.json`).
  10. Press `Enter` (third toggle): verify state cycles back to `[x] code-review  inherited global` and cleans up the redundant override entry in `.pi/settings.json`.
  11. Press `Space` once more to leave `code-review` at `[-] code-review  project unload`, then press `Esc` to exit cleanly with code `0` and restored terminal state.
- **Ideal path:** Every toggle in Global and Project Local modes writes exact settings entries immediately, live filtering narrows by name/kind/path without lag, `Tab` switches smoothly between Global and Project Local views with inherited state kept in sync, and `Esc` exits cleanly leaving the terminal intact.
- **Alternate paths:**
  - **Direct project-local entry:** Launch `typo config -l` (or `--local`) in a trusted project to start directly in `Project Local Resources` mode.
  - **Character-by-character filter editing:** Use `Backspace` instead of `Ctrl+U` to trim characters from the query; cursor resets to `0` on each edit.
  - **Alternate exit keys:** Press `Ctrl+C` or `Ctrl+D` to exit the selector cleanly (changes already toggled remain saved because each toggle persists immediately).
  - **Global toggle propagation:** Toggling a global item in Global mode and then pressing `Tab` into Project Local mode immediately reflects the updated `[x]`/`[ ]` inherited status for any item still in `Inherit` state.
- **Edge cases:**
  - **Untrusted project with `-l`:** Running `typo config -l` in an untrusted project without `--approve` exits non-zero with `Project is not trusted. Use --approve to modify local resource config.`.
  - **Untrusted project without `-l`:** Running `typo config` opens `Global Resources` without the `Tab switch mode ·` hint in the header, and pressing `Tab` does nothing (Project Local editing stays locked).
  - **Empty filter match:** Typing a query that matches no item (e.g., `zzzzz`) renders `  No resources found`, and pressing `Space`/`Enter` is a safe no-op.
  - **Unknown option or extra arg:** Passing `typo config --bogus` prints `Unknown option --bogus for "config".`; passing a positional argument prints `Unexpected argument <arg>.`.
- **Walk mode:** Interactive PTY (requires a real TTY; fully testable offline with fixture packages/skills and isolated `TYPO_AGENT_DIR`).

---

### [TMP-07-3] Load, suppress, and invoke skills and prompt templates with conflict diagnostics

- **Type:** Long
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Persona:** Priya, a staff engineer curating reusable audit skills (`SKILL.md`) and parameterized code-review prompt templates (`prompts/*.md`) across both user and project repositories.
- **Goal:** Load explicit skills and prompt templates via CLI flags, diagnose startup collisions and malformed frontmatter, suppress auto-discovery when isolating a run, and invoke `/skill:<name>` and `/<template> args` inside an interactive session.
- **Entry:** Launch `typo --verbose --skill ./extra-skills --prompt-template ./extra-prompts` in a workspace that also has auto-discovered user/project skills and templates, including an intentional skill name collision and a malformed prompt template.
- **Keyboard path:** `/ski` → `Tab` → `Enter` (invoke skill) → `/rev` → `Tab` → type `src/lib.rs "error handling"` → `Enter` → `/quit` → `Enter`.
- **Preconditions:**
  - Active model/provider configured (or mock/faux provider for turn submission).
  - Auto-discovered skill at `~/.typo/agent/skills/sec-audit/SKILL.md` (`name: sec-audit`, valid `description`) and a colliding skill with the same `name: sec-audit` in `./extra-skills/sec-audit/SKILL.md`.
  - A broken skill `./extra-skills/bad-skill/SKILL.md` missing `description` (or with uppercase characters in `name`), and a prompt template `./extra-prompts/broken.md` with invalid YAML frontmatter.
  - A valid prompt template `./extra-prompts/review.md` containing `argument-hint: <file> <focus>` in frontmatter and body `Review $1 focusing on ${2:-general quality}. Extra context: ${@:3}`.
  - `enableSkillCommands` left at its default (`true`).
- **Steps:**
  1. Launch `typo --verbose --skill ./extra-skills --prompt-template ./extra-prompts`.
  2. Inspect the startup details below the Welcome Card:
     - `[Skills]` lists discovered skills grouped by scope (`user`, `project`, `path`) with paths expanded because `--verbose` is set.
     - `[Prompts]` lists discovered prompt templates as `/<name>` (including `/review`).
     - `[Skill conflicts]` renders the collision block:
       - `  "sec-audit" collision:`
       - `    ✓ user ~/.typo/agent/skills/sec-audit/SKILL.md` (first-loaded winner)
       - `    ✗ path ./extra-skills/sec-audit/SKILL.md (skipped)`
       - Followed by validation warnings for `./extra-skills/bad-skill/SKILL.md` (e.g., `description is required` and/or `name contains invalid characters (must be lowercase a-z, 0-9, hyphens only)`).
     - `[Prompt conflicts]` renders `./extra-prompts/broken.md` with its frontmatter parse error message.
  3. In the prompt editor, type `/skill:sec` and observe the slash autocomplete popup showing `/skill:sec-audit` with its frontmatter description. Press `Tab` to accept without submitting, append ` check auth middleware`, and press `Enter`.
  4. Verify Typo expands `/skill:sec-audit check auth middleware` into the skill's `<skill>` prompt content plus user arguments and submits the turn to the model.
  5. After the turn settles, type `/rev` in the editor; verify autocomplete lists `/review` with its description (and argument hint `<file> <focus>`). Accept with `Tab`, type `src/lib.rs "error handling" strict`, and press `Enter`.
  6. Verify single-pass parameter substitution expands `$1` → `src/lib.rs`, `${2:-general quality}` → `error handling` (quotes stripped during argument parsing), and `${@:3}` → `strict`.
  7. Exit with `/quit`, then relaunch with `typo -ns -np --skill ./extra-skills/only-one/SKILL.md --prompt-template ./extra-prompts/review.md --verbose`.
  8. Verify auto-discovered user/project skills and prompts are suppressed (`-ns` / `-np`), only the explicitly passed `--skill` and `--prompt-template` appear under `[Skills]` and `[Prompts]`, and the prior collision disappears.
- **Ideal path:** Explicit `--skill` and `--prompt-template` paths load alongside or independently of `-ns`/`-np` suppression; collisions and invalid frontmatter surface clearly at startup under `[Skill conflicts]` and `[Prompt conflicts]` without crashing startup; `/skill:<name>` and `/<template> args` autocomplete and expand accurately.
- **Alternate paths:**
  - **Default parameter fallback:** Invoke `/review src/lib.rs` omitting the second argument; verify `${2:-general quality}` substitutes `general quality` and `${@:3}` expands to empty string.
  - **Mid-turn queuing:** While a response is actively streaming, type `/review src/main.rs` or `/skill:sec-audit` and press `Enter`; verify it queues as a normal user prompt (steering/follow-up) rather than aborting or running as a local control command.
  - **Disabling skill slash commands via settings:** Set `enableSkillCommands: false` in `/settings` (or `settings.json`) and `/reload`; verify `/skill:*` entries vanish from slash autocomplete while skills without `disable-model-invocation: true` remain listed in the system prompt's `<available_skills>` section (provided `read` or `bash` tool is active).
  - **Compact startup details:** Without `--verbose` (and `quietStartup: false`), `[Skills]` and `[Prompts]` render compact comma-separated lists instead of expanded per-scope path trees, while `[Skill conflicts]` and `[Prompt conflicts]` still appear.
- **Edge cases:**
  - **Non-existent or non-markdown `--skill` path:** Passing `--skill ./missing.md` emits `skill path does not exist` under `[Skill conflicts]`; passing `--skill ./notes.txt` emits `skill path is not a markdown file`.
  - **Skill name validation rules:** Names exceeding 64 UTF-16 code units, starting/ending with `-`, or containing `--` emit specific diagnostics under `[Skill conflicts]`; descriptions exceeding 1024 characters emit `description exceeds 1024 characters (...)`.
  - **Unterminated brace defaults in templates:** A template containing `${1:-unterminated` preserves the literal text safely without swallowing subsequent `$2` substitutions.
  - **No `read` or `bash` tools active (`-nt` / `-t grep`):** `<available_skills>` is omitted from the system prompt because the model has no tool to read skill files, though explicit `/skill:<name>` expansion still works if enabled.
- **Walk mode:** Interactive PTY + CLI (startup diagnostics and `-ns`/`-np` isolation verify deterministically offline; live turn submission uses a mock/configured provider).

---

### [TMP-07-4] Inspect and override project context files and system prompts

- **Type:** Short
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Persona:** Alex, an infrastructure engineer running Typo across nested directories and CI scripts who needs strict control over which `AGENTS.md` files and system instructions reach the model.
- **Goal:** Verify automatic `AGENTS.md` context discovery, suppress it cleanly with `-nc`, and apply `--system-prompt` plus multiple `--append-system-prompt` overrides.
- **Entry:** Launch `typo --verbose` in a project subdirectory (`repo/services/billing/`) where `~/.typo/agent/AGENTS.md`, `repo/AGENTS.md`, and `repo/services/billing/AGENTS.md` exist.
- **Keyboard path:** Interactive inspection (`typo --verbose` → `/reload` → `/quit`) plus CLI verification (`typo -nc --system-prompt ... --append-system-prompt ... --append-system-prompt ...`).
- **Preconditions:**
  - `~/.typo/agent/AGENTS.md`, `repo/AGENTS.md`, and `repo/services/billing/AGENTS.md` exist on disk.
  - Optional override files `prompts/base-system.md` and `prompts/security-rules.md` exist in the workspace.
- **Steps:**
  1. Launch `typo --verbose` from `repo/services/billing/`. Verify the `[Context]` startup section lists all discovered instruction files in ancestor order (`~/.typo/agent/AGENTS.md`, `repo/AGENTS.md`, `repo/services/billing/AGENTS.md`).
  2. Edit `repo/services/billing/AGENTS.md` on disk in another terminal, then run `/reload` inside Typo. Verify the session reloads context files cleanly without restarting Typo.
  3. Quit and relaunch with `typo --verbose -nc` (or `--no-context-files`). Verify the `[Context]` section is completely absent from startup details and `<project_context>` is omitted from the system prompt.
  4. Relaunch with `typo -nc --system-prompt prompts/base-system.md --append-system-prompt prompts/security-rules.md --append-system-prompt "Always cite line numbers." -p "Acknowledge active rules"`.
  5. Verify `--system-prompt` reads the file contents of `prompts/base-system.md` to replace the default preamble/tools/docs prompt (taking precedence over any `.pi/SYSTEM.md` or `~/.typo/agent/SYSTEM.md`), and both repeatable `--append-system-prompt` values (one resolved from file path, one literal inline string) are concatenated with `\n\n` into `<addendum>` (taking precedence over any discovered `APPEND_SYSTEM.md`).
- **Ideal path:** Ancestor `AGENTS.md` files auto-discover cleanly, `-nc` eliminates all project context files, `--system-prompt` swaps the base system prompt (file path or literal text), and repeatable `--append-system-prompt` flags compose multiple addenda in exact CLI order.
- **Alternate paths:**
  - **Instruction filename precedence in a single directory:** Typo picks the first existing file per directory in priority order: `AGENTS.override.md` → `AGENTS.md` → `AGENTS.MD` → `CLAUDE.md` → `CLAUDE.MD` (at most one per directory).
  - **File-based default overrides without CLI flags:** Placing `SYSTEM.md` or `APPEND_SYSTEM.md` in trusted `.pi/` (or `~/.typo/agent/`) automatically overrides/appends the system prompt when `--system-prompt` / `--append-system-prompt` are not passed.
  - **Linked git worktree shadowing:** When running inside a nested linked git worktree that has its own `AGENTS.md`, Typo automatically skips the shadowed main-worktree `AGENTS.md` of the same filename so conflicting duplicate rules are not injected.
- **Edge cases:**
  - **Inline text vs existing file path:** Both `--system-prompt` and `--append-system-prompt` treat the value as a file path only if `<cwd>/<value>` is an existing regular file; otherwise the string is used verbatim as prompt text (so a typo'd path becomes literal text rather than crashing).
  - **`AGENTS.md` is a directory, not a file:** Ignored cleanly (`is_file()` check) without failing startup.
  - **Empty `--system-prompt ""`:** Falls back to the default Typo system prompt preamble and built-in tool sections.
- **Walk mode:** Automated CLI + Interactive PTY (context discovery and `-nc` verify offline in PTY; prompt composition verifies via SDK/RPC/print mode).

---

### [TMP-07-5] Run a JS/TS extension with custom slash command, custom UI, and reserved-key handling

- **Type:** Long
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Persona:** Sam, an extension author building a TypeScript workflow extension (`./ext/release-helper.ts`) that adds a `/release-check` command, a custom status header, a confirmation dialog, and keyboard shortcuts.
- **Goal:** Load the extension with `-e`, exercise its custom header, slash command, and interactive dialog, verify reserved vs non-reserved shortcut conflict diagnostics and `/hotkeys`, and verify `-ne` disables extensions cleanly without launching Node.js.
- **Entry:** Launch `typo --verbose -e ./ext/release-helper.ts` in a TTY with Node.js 24+ available on `PATH`.
- **Keyboard path:** Inspect custom header & warnings → `/hotkeys` → `Enter` → `/rel` → `Tab` → `Enter` → in extension dialog: `Down` → `Enter` → `Esc` (if dismissing secondary dialog) → `/reload` → `Enter` → `/quit` → `Enter`.
- **Preconditions:**
  - Node.js 24+ installed on `PATH`.
  - `./ext/release-helper.ts` uses the extension API to:
    1. Set a custom terminal header via `ctx.ui.setHeader(...)`.
    2. Register slash command `release-check` (with optional arg completion) that opens a `select` / `confirm` dialog (and supports a timed confirm dialog).
    3. Register two keyboard shortcuts: `Ctrl+P` (conflicts with reserved built-in `app.model.cycleForward`) and `Ctrl+Y` (conflicts with non-reserved built-in `tui.editor.yank`), plus a clean shortcut `Alt+R`.
- **Steps:**
  1. Launch `typo --verbose -e ./ext/release-helper.ts`.
  2. Verify the extension loads in the Node.js extension host, `[Extensions]` lists `release-helper.ts`, and the extension's custom header replaces the built-in Welcome Card.
  3. Verify the two shortcut conflict warnings appear clearly:
     - Reserved conflict (skipped): `Extension shortcut 'ctrl+p' from <path> conflicts with built-in shortcut. Skipping.`
     - Non-reserved conflict (extension wins): `Extension shortcut conflict: 'ctrl+y' is built-in shortcut for tui.editor.yank and <path>. Using <path>.`
  4. Run `/hotkeys`; verify the `Extension shortcuts` section lists `Alt+R` and `Ctrl+Y` (the accepted shortcuts) while `Ctrl+P` remains bound to built-in `app.model.cycleForward` and does NOT trigger the extension handler.
  5. Type `/rel` in the prompt editor; verify slash autocomplete lists `/release-check` with its scope tag (e.g., `[p]` / `[u]` / `[t]`). Press `Tab` then `Enter` to invoke `/release-check`.
  6. Verify the extension's interactive dialog (`ExtensionSelector` / custom UI overlay) renders cleanly over the TUI. Navigate options with `Down`/`Up` (or `j`/`k`) and press `Enter` to confirm; verify the extension receives the selected result and restores the prompt editor without visual artifacts.
  7. Run `/reload` after modifying the extension; verify Typo reloads extensions, keybindings, and custom UI registrations without exiting the session.
  8. Quit with `/quit` and relaunch with `typo -ne` (`--no-extensions`). Verify the built-in Welcome Card renders normally, `/release-check` is absent, no extension warnings appear, and Node.js is never spawned.
- **Ideal path:** `-e` loads the extension cleanly, custom header and dialogs render and return input accurately, reserved built-in keys stay protected while non-reserved conflicts warn and allow override, `/hotkeys` reflects effective bindings, and `-ne` runs pure-Rust with zero Node.js overhead.
- **Alternate paths:**
  - **Freeing a reserved key via `keybindings.json`:** Rebind `app.model.cycleForward` away from `ctrl+p` in `$TYPO_AGENT_DIR/keybindings.json` and run `/reload`; verify the extension's `ctrl+p` shortcut is now accepted without a reserved-key skip warning.
  - **Mid-turn extension command execution:** While an assistant turn is streaming, type `/release-check` and press `Enter` (or `Alt+Enter`); verify the extension command runs immediately on a background thread without waiting for the streaming turn to finish.
  - **Custom CLI flag registered by extension:** An extension registering a CLI flag (e.g., `--release-channel`) appears in `typo --help` and receives unknown `--flag` values captured in `Args.unknown_flags`.
  - **Extension-to-extension shortcut collision:** Loading two extensions via `-e ext-a.ts -e ext-b.ts` that both register `alt+r` emits `Extension shortcut conflict: 'alt+r' registered by both <ext-a> and <ext-b>. Using <ext-b>.` (last-loaded wins).
- **Edge cases:**
  - **Cancelling an extension dialog:** Pressing `Esc`, `Ctrl+C`, or `Ctrl+D` inside a custom `select`/`confirm`/`input`/`editor` overlay cancels cleanly, resolves the dialog promise with `undefined`/`false`, and returns focus to the editor (any keystrokes received while an unfocused custom UI layer is open are deferred and replayed on restore).
  - **Terminal resize (`SIGWINCH`) during custom UI:** Resizing the terminal while an extension custom UI layer is active sends a `custom_ui_event` with `kind: "resize"` and updated `columns`/`rows`, repainting cleanly.
  - **Tool or flag name collision between extensions:** Two extensions registering the same tool name or `--flag` name record an extension error (`Tool "<name>" conflicts with <owner>` / `Flag "--<name>" conflicts with <owner>`).
  - **Extension overriding `/help` or `/clear`:** Built-in `/help`, `/?`, and `/clear` yield to an extension if it explicitly registers those command names.
- **Walk mode:** Interactive PTY (requires Node.js 24+ on `PATH` and a fixture `.ts`/`.js` extension file; fully testable offline).

---

### [TMP-07-6] Review release notes with `/changelog` and file a `/bug` report with offline zip fallback

- **Type:** Medium
- **Topic:** `07-packages-extensions-skills-and-prompts`
- **Persona:** Jordan, a developer working in an air-gapped / offline environment who just updated Typo, wants to read the release notes, and then needs to package a bug report for maintainers without sending raw session files over the network.
- **Goal:** Inspect release notes via `/changelog` and walk through the `/bug` report wizard to export a local zip archive (and verify how `--offline` blocks online uploads with a clear fallback path).
- **Entry:** Interactive Typo session launched with `typo --offline` (with `lastChangelogVersion` in `settings.json` older than the bundled `CHANGELOG.md` version to also observe the startup banner).
- **Keyboard path:** `/changelog` → `Enter` → `/bug Editor flickers on resize` → `Enter` → `Ctrl+Enter` / submit dialog editor → `Down` (`No` transcript) → `Enter` → `Down` (`No` AI summary) → `Enter` → `Down` (`Export as Zip`) → `Enter`.
- **Preconditions:**
  - Bundled `CHANGELOG.md` exists in `PI_PACKAGE_DIR` (or default package directory) with versioned `## [x.y.z]` sections.
  - Typo launched with `--offline` (or `TYPO_OFFLINE=1` / `PI_OFFLINE=1`).
  - Active session exists (can have 1+ messages or be freshly started).
- **Steps:**
  1. On fresh interactive launch (not `--resume`/`--continue`) after an upgrade, observe the startup changelog notice:
     - When `collapseChangelog: true`, displays a bordered one-liner: `Updated to v<latest>. Use /changelog to view full changelog.`
     - When `collapseChangelog: false`, displays the bordered `What's New` section with formatted version headings and `• ` bullet points.
  2. Type `/changelog` and press `Enter`. Verify Typo prints the full formatted changelog under `What's New` wrapped in horizontal `─` borders matching terminal width (ordered oldest-to-newest for reading in scrollback/transcript, with relative links normalized to tag-pinned GitHub URLs).
  3. Type `/bug Editor flickers on resize` and press `Enter`.
  4. **Step 1 — Description editor:** Verify the `Report a bug` multiline dialog editor opens with the privacy disclosure text (`This independent Rust port can send a private report to the Pi developers at Earendil...`) and `Editor flickers on resize` prefilled in the editor. Edit if desired and submit.
  5. **Step 2 — Transcript consent:** Verify selector `Include the session transcript?` appears explaining that the transcript includes messages, model output, tool calls, and file contents, with options `Yes, include the transcript` and `No`. Select `No` and press `Enter`.
  6. **Step 3 — Optional AI summary:** Because transcript was declined, verify selector `Attach a summary written by <model> instead?` appears noting that the transcript is sent to `<provider>` and only the summary is attached. Select `No` and press `Enter`.
  7. **Step 4 — Delivery summary & selection:** Verify the `Bug report` selector displays:
     - `Description: Editor flickers on resize`
     - `Transcript: not included`
     - `Summary: none`
     - Options: `Upload Report`, `Export as Zip`, `Cancel`.
  8. Select `Export as Zip` and press `Enter`. Verify Typo writes the `.zip` archive into the current working directory and prints `Bug report exported to: <path>` and `Report ID: <id>`.
- **Ideal path:** `/changelog` renders clean release notes, and `/bug` guides the user through explicit consent for description, transcript, optional AI summary, and zip export, writing a self-contained report archive with a Report ID.
- **Alternate paths:**
  - **Attempting `Upload Report` in offline mode:** In Step 4 under `--offline` (or `PI_OFFLINE=1`), choosing `Upload Report` immediately rejects with `Uploading bug reports requires online mode. Use Export as Zip instead.` without attempting any network request.
  - **Online upload failure → automatic zip fallback prompt:** In online mode, if uploading fails (e.g., network/HTTP error), Typo opens a recovery selector titled `Upload failed` displaying the error and asking `Export the report as a zip archive instead?` with options `Export as Zip` and `Cancel`.
  - **AI-generated summary path (online):** Choosing `No` to raw transcript and `Yes, generate a summary` displays `Writing summary with <model>...   Esc cancel` while generating a Markdown bug summary (`What the user was doing`, `What went wrong`, `Steps to reproduce`, `Relevant details`) without attaching the raw transcript; pressing `Esc` aborts generation and cancels the bug report cleanly.
  - **Including full transcript:** Choosing `Yes, include the transcript` skips the AI summary prompt and jumps straight to the `Bug report` delivery step with `Transcript: included` and `Summary: none`.
- **Edge cases:**
  - **Cancellation at any step:** Pressing `Esc` (or `Ctrl+C`/`Ctrl+D`) in the description editor, transcript prompt, summary prompt, delivery picker, or selecting `Cancel` exits the wizard cleanly, prints `Bug report cancelled`, and writes no zip file.
  - **Blank description:** Submitting an empty description in `/bug` (with no inline args) sets `Description: none` and proceeds normally (description is marked optional).
  - **Missing `CHANGELOG.md`:** Running `/changelog` when no `CHANGELOG.md` is found prints `What's New` followed by ` No changelog entries found.` rather than crashing.
  - **Resumed session startup:** Launching with `-c`/`-r`/`--session` never shows the startup changelog banner and does not overwrite `lastChangelogVersion`.
- **Walk mode:** Interactive PTY (fully walkable offline for `/changelog`, `/bug` offline rejection, and `Export as Zip`; AI summary generation requires a configured/mock provider).
