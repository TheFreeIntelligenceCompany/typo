# Typo UX Paths — Phase 1 Discovery Report

> **Target codebase:** `/Users/dennison/develop/pi-port` (`typo` v0.1.0, Rust edition 2024, `unsafe_code = "forbid"`)
> **Inspected sources:** `Cargo.toml`, `README.md`, `src/main.rs`, `src/lib.rs`, `src/help.txt`, `src/sdk.rs`, `src/auth_command.rs`, `src/packages/cli.rs`, `src/package_config.rs`, `src/mcp.rs`, `src/mcp/registry.rs`, `src/startup_session.rs`, `src/interactive.rs`, `src/interactive/*.rs`, `src/interactive/settings/*.rs`, `src/turn_input.rs`, `src/editor.rs`, `src/editor_completion.rs`, `src/editor_completion/paths.rs`, `src/session_picker.rs`, `src/keybindings.rs`, `src/keyboard_protocol.rs`, `src/terminal.rs`, `src/canvas.rs`, `src/footer.rs`, `src/transcript_search.rs`, `src/resources.rs`, `src/process_env.rs`, `src/provider_names.rs`, `src/catalog.rs`, `src/agent.rs`, `src/rpc.rs`.

---

## 1. Product Overview

**Typo** is a standalone, single-binary Rust coding-agent harness (MIT licensed, originally ported from Pi 1.0.0) engineered for ~8 ms cold start, ~7–14 MiB RSS, zero async-runtime bloat, and cross-platform portability (macOS, Linux, Windows). It requires `curl` on `PATH` for HTTPS provider traffic and optionally spawns Node.js 24+ only when JS/TS extensions or QuickJS/WASM Code Mode are enabled.

### Execution & Embedding Modes

| Mode | Trigger | Transport / UI | Primary Use Case |
|---|---|---|---|
| **Interactive TUI — Fullscreen (default)** | `typo` in a TTY (`--tui-mode fullscreen` or `tuiMode: "fullscreen"` in `settings.json`) | Alternate screen (`\x1b[?1049h`), themed full-screen canvas (`obsidian` default), scrollable transcript viewport, live prompt editor during streaming, mouse wheel + selection, transcript search | Primary human interactive coding session |
| **Interactive TUI — Regular** | `typo --tui-mode regular` or `tuiMode: "regular"` | Normal terminal scrollback (inline editor frame), defaults to `system` terminal palette | Terminal scrollback workflows, tmux/screen native scrollback |
| **Print Mode** | `-p` / `--print [message]`, or non-TTY `stdin`/`stdout` without `--mode json`/`rpc` | Runs prompt(s) + piped stdin + `@file` attachments; prints final assistant text to `stdout` and exits | Scripts, pipes, CI one-shots |
| **JSON Event Stream** | `--mode json` | Writes newline-delimited JSON events (`session`, `agent_start`, `turn_start`, `message_update`, `tool_execution_*`, `compaction_*`, `agent_end`, `agent_settled`) to `stdout` and exits | Non-interactive structured automation & telemetry consumers |
| **Duplex JSONL RPC** | `--mode rpc` | Persistent bidirectional JSONL server over `stdin`/`stdout` (`src/rpc.rs`) | Orchestrators, cloud sandboxes, cross-language IDE/agent embedding |
| **Standalone CLI Subcommands** | `typo auth`, `typo mcp`, `typo config`, `typo install`, `typo remove`/`uninstall`, `typo list`, `typo update`, `typo --export`, `typo --list-models` | Headless CLI commands (plus interactive TUI for `typo config`) | Credential checks, MCP setup, package/resource management, HTML export |
| **Embeddable In-Process Rust SDK** | `use typo::{AgentBuilder, AgentSession, CustomTool, StreamEvent, PromptResponse};` (`src/sdk.rs`) | Direct Rust library API, in-memory session by default, extensions disabled by default, native Rust `CustomTool` callbacks, zero Node.js dependency | High-density in-process agent orchestration inside Rust hosts |

---

## 2. CLI Surface

> Note: CLI argument parsing lives in `src/lib.rs` (`parse_args`, `run_cli_with`, `run_args`) with help text in `src/help.txt`. There is no `src/cli.rs`.

### 2.1 Top-Level Options (`src/lib.rs`, `src/help.txt`)

**Usage:**
```text
typo [options] [@file ...] [message ...]
typo --export session.jsonl [output.html]
```
Piped stdin text and `@file` attachments are prepended to the first turn; each positional `message` starts a turn. `--` stops option parsing and treats all remaining arguments as positional messages or `@file` attachments. Unknown `--flag` / `--flag=value` options are captured in `Args.unknown_flags` (for extension CLI flags); unknown single-dash flags (`-x`) produce `Error: Unknown option: -x`.

#### Output & Modes
| Flag | Values / Default | Behavior |
|---|---|---|
| `-p`, `--print [message]` | Optional immediate message (if next token doesn't start with `@` or `-`, except `---`) | Print final assistant reply and exit |
| `--mode MODE` | `text`, `json`, `rpc` | Select output/control protocol (`--mode rpc` rejects `@file` args) |
| `--tui-mode MODE` | `regular`, `fullscreen` (default) | Choose interactive TUI layout |
| `--verbose` | boolean | Show expanded startup details (context files, skills, prompts, extensions, model scope) |
| `--offline` | boolean | Skip startup network checks, catalog refreshes, and managed tool downloads; propagates `PI_OFFLINE=1` & `PI_SKIP_VERSION_CHECK=1` to child processes |
| `-h`, `--help` | boolean | Print `src/help.txt` plus any discovered extension CLI flags |
| `-v`, `--version` | boolean | Print `CARGO_PKG_VERSION` (`0.1.0`) and exit |

#### Models & Credentials
| Flag | Values | Behavior |
|---|---|---|
| `--provider NAME` | Provider ID | Select model provider |
| `--model ID` | Model ID or `provider/model` | Select active model |
| `--models PATTERNS` | Comma-separated patterns | Set scoped model patterns for selection and `Ctrl+P` cycling |
| `--list-models [QUERY]` | Optional query | List available models (filtered if query given) and exit |
| `--thinking LEVEL` | `off`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max` | Set initial reasoning effort (invalid values emit a `Warning:` and continue) |
| `--api-key KEY` | Secret string | Override provider credential for this run |

#### Sessions & Export
| Flag | Values | Behavior |
|---|---|---|
| `-c`, `--continue` | boolean | Continue latest session for current project |
| `-r`, `--resume` | boolean | Open interactive session picker before starting |
| `--session PATH\|ID` | Path or ID prefix | Open session by path or ID prefix (prompts to fork if matched in another project) |
| `--session-id ID` | Session UUID/ID | Create or reopen session with this exact ID |
| `--session-dir DIR` | Directory path | Override session storage directory |
| `--fork PATH\|ID` | Path or ID prefix | Start a new session forked from an existing transcript |
| `-n`, `--name NAME` | Non-empty string | Set session display name (errors if empty/whitespace) |
| `--no-session` | boolean | Keep conversation strictly in memory |
| `--export FILE [OUTPUT]` | Input `.jsonl`, optional output `.html` | Export saved session to self-contained HTML and exit |
| `--use-theme NAME` | Theme name or `light/dark` pair | Select initial terminal theme or HTML export theme |

#### Tools, Prompt & Resources
| Flag | Values | Behavior |
|---|---|---|
| `-t`, `--tools NAMES` | Comma-separated: `read`, `bash`, `edit`, `write`, `grep`, `find`, `ls`, `powershell` (Windows). Default: `read,bash,edit,write` | Explicit tool allowlist |
| `-xt`, `--exclude-tools NAMES` | Comma-separated tool names | Exclude specific tools |
| `-nt`, `--no-tools` | boolean | Disable default tool set |
| `-nbt`, `--no-builtin-tools` | boolean | Disable every built-in tool |
| `--system-prompt VALUE` | Text or file path | Replace default system prompt |
| `--append-system-prompt VALUE` | Text or file path (repeatable) | Append to system prompt |
| `-nc`, `--no-context-files` | boolean | Skip `AGENTS.md` / `CLAUDE.md` project context files |
| `-e`, `--extension PATH` | Local path/source (repeatable) | Load a specific extension |
| `-ne`, `--no-extensions` | boolean | Disable automatic extension discovery (and avoid spawning Node.js) |
| `--skill PATH` | File or dir (repeatable) | Load skill(s) from path |
| `-ns`, `--no-skills` | boolean | Disable automatic skill discovery |
| `--prompt-template PATH` | File or dir (repeatable) | Load prompt template(s) |
| `-np`, `--no-prompt-templates` | boolean | Disable automatic template discovery |
| `--theme PATH` | File or dir (repeatable) | Load theme file/directory |
| `--no-themes` | boolean | Disable automatic theme discovery |
| `-a`, `--approve` | boolean | Trust project-local `.pi/` resources for this run |
| `-na`, `--no-approve` | boolean | Untrust/skip project-local `.pi/` resources for this run |

---

### 2.2 Subcommands

#### `typo auth` (`src/auth_command.rs`)
Non-interactive auth inspection and credential extraction (requires at least one of `--provider` or `--model`).
- `typo auth print-api-key [--provider <p>] [--model <m>]` — Prints stored API key to stdout (exits `1` if OAuth-only, missing, or ambiguous across multiple providers).
- `typo auth print-bearer-token [--provider <p>] [--model <m>] [--min-expiry <duration>]` — Prints OAuth bearer token, refreshing if expiring within `<duration>` (`ms`/`s`/`m`/`h`, default `30m`).
- `typo auth check [--provider <p>] [--model <m>] [--json] [--credentials] [--no-refresh]` — Checks credential readiness. Exit codes: `0` (`ready`), `1` (`not_ready`), `2` (`invalid` / usage/state error). `--no-refresh` performs strict read-only inspection without refreshing OAuth or executing `!command` keys.

#### `typo mcp` (`src/mcp.rs`)
Manage stdio and Streamable HTTP MCP servers in `~/.typo/agent/mcp.json` or `.pi/mcp.json`:
- `typo mcp add <server> [options] -- <command> [args...]` — Add/replace stdio MCP server. Options: `-l`/`--local`, `--env KEY=VALUE` (repeatable), `--cwd <dir>`, `--exposure codemode|deferred|direct|hidden` (default `codemode`), `--description <text>`.
- `typo mcp add <server> [options] --url <url>` — Add/replace Streamable HTTP MCP server. Options: `-l`/`--local`, `--header KEY=VALUE` (repeatable), `--bearer-token-env-var <NAME>`, `--oauth-client-id <id>`, `--oauth-client-secret <secret>`, `--oauth-callback-port <port>`, `--oauth-client-name <name>`, `--exposure <mode>`, `--description <text>`.
- `typo mcp remove <server> [-l|--local]` — Remove server from `mcp.json` (hints if defined in the other scope).
- `typo mcp list [--json]` — Probe configured MCP servers concurrently (up to 16 workers), report status/tools/errors; exits `1` on failure.
- `typo mcp login <server> [--timeout <seconds>]` — Browser OAuth login for HTTP MCP server (default timeout `300`s).
- `typo mcp logout <server>` — Delete stored MCP OAuth credentials.

#### `typo config` (`src/package_config.rs`)
- `typo config [-l|--local] [-a|--approve | -na|--no-approve]` — Opens interactive full-screen **Resource Configuration TUI** to toggle global or project-local extensions (including built-ins `builtin:codemode`, `builtin:llama.cpp`, `builtin:mcp`, `builtin:tool-search`), skills, prompt templates, and themes.
  - Keys: `↑`/`↓`/`PageUp`/`PageDown` navigate, type to filter, `Backspace`/`Ctrl+U` clear filter, `Space`/`Enter` toggle (`[x]`/`[ ]` globally, or cycle inherit / `[+]` project load / `[-]` project unload locally), `Tab` switch between Global and Project Local modes (when trusted), `Esc`/`Ctrl+C`/`Ctrl+D` close.

#### Package Management (`src/packages/cli.rs`)
- `typo install <source> [-l|--local] [-a|--approve | -na|--no-approve]` — Install `npm:@scope/name`, `git:...`, `https://...`, `ssh://...`, or `./local/path` package into user or `.pi/settings.json`.
- `typo remove <source> [-l|--local] [-a|--approve | -na|--no-approve]` (alias: `typo uninstall`) — Remove package from settings.
- `typo list [-a|--approve | -na|--no-approve]` — List user and trusted project packages with resolved paths.
- `typo update [source|self|pi] [--self|--extensions|--models|--all] [--extension <source>] [--force] [-a|--approve | -na|--no-approve]` — Update Typo binary (default), installed extensions/packages (`--extensions` or `--extension <src>`), model catalogs (`--models`), or both (`--all`). Rejects mutually conflicting target flags.

---

## 3. Interactive TUI Slash Commands

Sources: `src/editor_completion.rs` (`BUILTINS`), `src/interactive.rs` (`command()` & main loop), `src/turn_input.rs` (`LiveTurn::local`, `drive`), `src/agent.rs` (`handle_prompt_command`), `src/mcp.rs`, `src/interactive/provider_setup.rs`.

> **Mid-turn execution behavior (`src/turn_input.rs`):** While a model turn is streaming, submitting with `Enter` runs built-in and extension commands immediately instead of queuing them (except `/quit`/`/exit`/`/q` which abort & shut down immediately, `/session` & `/name` which answer inline from the live journal immediately, and extension commands which run concurrently on a background thread; other built-ins are queued into `pending_commands` and run as soon as the turn finishes). Submitting with `Alt+Enter` treats built-in commands as follow-up prompts, whereas extension commands still execute immediately. Prompt templates and `/skill:*` commands always queue as normal user prompts when streaming.

| Command | Aliases | Arguments | Mid-turn? | Triggered Screen / Action |
|---|---|---|---|---|
| `/provider` | `/setup` | `[key\|api\|apikey\|api-key \| custom\|add\|new \| model\|add-model \| oauth\|login\|account \| <provider-id>]` | Deferred to post-turn | Opens **Provider & Model Setup** 4-option hub, or jumps directly to API key picker, 5-step Custom Provider wizard, 4-step Add Model wizard, OAuth login, or `/login <provider-id>` |
| `/login` | — | `[provider-id-or-name]` | Deferred | Opens provider auth flow (Method picker OAuth vs API key → Provider picker → OAuth browser/device flow or credential input fields); auto-selects default model if none active |
| `/logout` | — | *(none)* | Deferred | Opens stored-credentials picker to remove a provider entry from `auth.json` |
| `/model` | — | `[provider/model \| query \| add]` | Deferred | Exact match switches immediately; `add` opens Add Model wizard; empty/partial query opens fuzzy **Model Selector** (`Ctrl+S` saves as default; falls back to `/provider` setup if 0 models exist) |
| `/scoped-models` | — | *(none)* | Deferred | Opens **Model Configuration** TUI to toggle/reorder models for `Ctrl+P` cycling (`Ctrl+S` saves `enabledModels`) |
| `/thinking` | — | `[off\|minimal\|low\|medium\|high\|xhigh\|max]` | Deferred | Direct level sets immediately; empty opens **Thinking Level** picker (`Ctrl+S` saves `defaultThinkingLevel`) |
| `/theme` | — | `[name \| light/dark]` | Deferred | Direct valid theme applies immediately; empty opens interactive **Theme Picker** with live preview & Automatic Light/Dark submenu |
| `/settings` | — | *(none)* | Deferred | Opens searchable **Settings** menu (33 settings + Warnings, Per-Model Thinking, and Theme submenus); switching `TUI mode` live-reopens editor in fullscreen/regular mode |
| `/help` | `/?` | *(none)* | Deferred | Prints categorized slash-command quick reference (yields to extension if extension registers `/help` or `/?`) |
| `/hotkeys` | — | *(none)* | Deferred | Prints formatted keyboard shortcuts (Navigation, Editing, Other, `/`, `!`, `!!`, and Extension shortcuts) reflecting `keybindings.json` overrides |
| `/new` | `/clear` | *(none)* | Deferred | Fires `session_before_switch`; creates fresh session preserving active provider/model & session dir (`--no-session` stays in-memory). `/clear` yields if overridden by an extension |
| `/resume` | — | *(none)* | Deferred | Opens **Session Picker** (search, folder scope, sort, named-only, paths, rename, delete); switches workspace & transcript |
| `/tree` | — | *(none)* | Deferred | Opens interactive **Session Tree** browser (branch navigation, folding, filtering, labeling, optional LLM branch summarization) |
| `/fork` | — | *(none)* | Deferred | Opens **Fork from Message** user-message picker; creates branched session and populates editor draft with selected message |
| `/clone` | — | *(none)* | Deferred | Duplicates current session at current leaf into a new session file |
| `/session` | — | *(none)* | **Immediate** (live journal) | Prints Session Info: name, file/In-memory, ID, message/tool counts, token breakdown (cached/uncached/written), cache warming status, cost per model & cache re-billing |
| `/name` | — | `[display name]` | **Immediate** (live journal) | Sets session display name (or prints current name / usage if omitted) |
| `/compact` | — | `[custom instructions]` | Deferred | Manually compacts conversation context via model summary; prints token reduction & compaction cost |
| `/export` | — | `[path.html \| path.jsonl]` | Deferred | Exports session to self-contained HTML (default) or JSONL if path ends with `.jsonl` |
| `/import` | — | `<path.jsonl>` | Deferred | Prompts Yes/No confirmation, imports JSONL into session directory, switches into it |
| `/share` | — | *(none)* | Deferred | Uploads branch to Radius (if Radius token stored) or creates secret GitHub Gist via `gh` CLI and prints share URL |
| `/copy` | — | *(none)* | Deferred | Copies last assistant message text to system clipboard |
| `/reload` | — | *(none)* | Deferred | Reloads `keybindings.json`, extensions, skills, prompt templates, themes, `models.json`, and context files |
| `/trust` | — | *(none)* | Deferred | Opens **Project trust** selector (`Trust`, `Trust parent folder`, `Do not trust`), saves to `trust.json` |
| `/bug` | — | `[description]` | Deferred | Launches multi-step **Bug Report** wizard (description editor → transcript consent → optional AI summary → Upload vs Export as Zip) |
| `/changelog` | — | *(none)* | Deferred | Displays formatted changelog entries |
| `/quit` | `/exit`, `/q` | *(none)* | **Immediate** (aborts & exits) | Cleanly shuts down session (`session_shutdown`), restores terminal, prints exit transcript (if configured) and resume hint |
| `/debug` | — | *(none)* (hidden from completion) | Deferred (also triggered via `EditorEvent::Debug`) | Writes rendered lines + visible widths + JSONL messages to `<agent_dir>/pi-debug.log` |
| `/mcp` | — | `[login\|logout\|reconnect [server]]` | Via `handle_prompt_command` | Built-in extension command: bare `/mcp` opens interactive MCP server management picker (enable/disable, exposure mode, login/logout, reconnect) or prints status; subcommands manage OAuth/reconnect |
| `/llama` | — | *(none)* | Deferred (only when `llama.cpp` provider enabled & not overridden) | Opens **llama.cpp models** manager (load/unload with progress + HuggingFace model download flow) |
| `/<template>` | — | `[args]` | Queued as prompt | Expands Markdown prompt template from `prompts/` |
| `/skill:<name>` | — | `[args]` | Queued as prompt | Invokes discovered skill (when `enableSkillCommands` is true) |
| `/<ext-cmd>` | — | `[args]` | **Immediate** (background thread mid-turn) | Invokes JS/TS extension-registered command (completions tagged `[u]`, `[p]`, `[t]`, `[u:npm:...]`) |
| `!<cmd>` | — | `<shell command>` | Idle prompt | Executes shell command in session workspace, streams output, and **records output in conversation context** |
| `!!<cmd>` | — | `<shell command>` | Idle prompt | Executes shell command in session workspace, streams output, **excluded from conversation context** |

---

## 4. Interactive Screens, Pickers & Overlays

1. **First-Run Color Mode Picker (`src/interactive/settings/theme.rs::onboarding_picker`, triggered in `src/interactive.rs:1601`)**
   - Shown once on a fresh fullscreen launch when `settings.theme` is unset and no session/model/provider/extension/offline/prompt CLI flags or `PI_CODING_AGENT_DIR` / `TYPO_SKIP_ONBOARDING` env vars are set.
   - Lists 5 curated modes (`Obsidian` pre-selected, `Ember`, `Nord`, `Paper`, `System`). Live-previews canvas colors on `↑`/`↓`/`j`/`k` or `1`–`5`. `Enter` saves to `settings.json`; `Esc`/`Ctrl+C`/`Ctrl+D` keeps Obsidian without saving.
2. **Welcome Card & Startup Details (`src/interactive.rs::builtin_header`, `src/interactive/startup.rs`)**
   - Full rounded box card (`╭─╮│╰─╯`) at terminal width `>= 52` cols displaying ASCII `TYPO` logo, version, subtitle, `Directory`, `Model` (`● provider/model` or warning `not set — run /provider or /login`), `Theme`, and quick-command footer bar (`/provider`, `/model`, `/theme`, `@`, `!`).
   - Compact single-line fallback when `< 52` cols.
   - Followed by `[Context]`, `[Skills]`, `[Prompts]`, `[Extensions]`, `[Skill conflicts]`, `[Prompt conflicts]`, model fallback warnings, and startup changelog notice (controlled by `quietStartup`: `true` / `header` / `false`, or `--verbose`).
3. **Interactive Prompt Editor & Footer (`src/editor.rs`, `src/footer.rs`, `src/turn_input.rs`)**
   - Bordered multi-line editor with horizontal padding (`editorPaddingX` 0–3), kill ring, undo stack, large paste collapsing into `[paste #N +X lines]` / `[paste #N X chars]` tokens, external editor (`Ctrl+G`), and live operation during streaming turns (steering queue via `Enter`, follow-up queue via `Alt+Enter`, queue restoration via `Alt+Up`, turn abort via `Esc`).
   - Built-in 2-line footer: Line 1 = cwd (`~` abbreviated) + git branch + session name; Line 2 = token stats (`↑in ↓out Rcache Wwrite $cost pct%/ctx (auto)`) left-aligned + `(provider) model • thinking` right-aligned (context % colored warning `>70%`, error `>90%`).
4. **Autocomplete Popup Menu (`src/editor_completion.rs`, `src/editor_completion/paths.rs`)**
   - Auto-triggers on leading `/` (slash commands + argument completions for `/theme`, `/thinking`, `/model`, `/login`, and extension command args) and `@` (async recursive workspace file search, 20ms debounce, `.gitignore`-aware, up to 20 ranked results, auto-quotes paths with spaces).
   - Explicit `Tab` triggers filesystem path completion (`./`, `~/`, etc.) or forces completion; auto-applies when 1 match on explicit `Tab`.
   - Navigation: `↑`/`↓`, `Enter` (applies and submits if `/` command), `Tab` (applies without submitting), `Esc` (dismisses).
5. **`/provider` & `/setup` Hub + Wizards (`src/interactive/provider_setup.rs`)**
   - **4-option Hub:** (1) Add API key, (2) Sign in with account / OAuth, (3) Add custom provider, (4) Add a model to an existing provider.
   - **Add API Key flow:** Popular-first sorted provider selector (shows `✓ saved key` badge) → masked `prompt_field` (`•`) saving to `auth.json` → auto-activates provider's default model and writes `defaultProvider`/`defaultModel`.
   - **Custom Provider 5-Step Wizard:**
     - Step 1/5: Provider ID (lowercased, sanitized to `[a-z0-9-_]`)
     - Step 2/5: Base URL (smart placeholder for `ollama` → `http://localhost:11434/v1`, `lmstudio` → `http://localhost:1234/v1`, else `https://api.example.com/v1`; requires `http://` or `https://`)
     - Step 3/5: API Protocol selector (`openai-completions`, `openai-responses`, `anthropic-messages`)
     - Step 4/5: API Key (masked, optional — blank stores `"local"` in `models.json`)
     - Step 5/5: Model ID (writes `models.json` with `contextWindow: 128000`, `maxTokens: 16384`, validates schema, switches active model)
   - **Add Model Wizard (`/model add` or `/provider model`):** Provider selector (active provider first) → Model ID → Display name (optional) → Context window tokens (optional, default `200000`) → writes `models.json` and activates if provider has credentials.
6. **`/model` Fuzzy Model Selector (`src/session_picker.rs::select_model`)**
   - Searchable preference picker (`/` and space tokenize queries; supports `re:` regex). Shows `· default` badge, optional `Scope: scoped | all` toggle (`Tab`) when scoped models are configured. `Enter` selects for session; `Ctrl+S` saves as global default (and adds to `enabledModels` if scoped).
7. **`/theme` Picker & Automatic Mode Submenu (`src/interactive/settings/theme.rs`)**
   - Single-theme list (`system`, `automatic`, `obsidian`, `ember`, `nord`, `paper`, `dark`, `light`, plus custom `.json` themes) with live preview on cursor move.
   - Selecting `automatic` opens 4-item **Automatic Theme** submenu (`Light theme`, `Dark theme`, `Apply`, `Change mode`) with nested Light/Dark theme pickers saving `"<light>/<dark>"`.
8. **`/settings` Menu & Submenus (`src/interactive/settings.rs`, `src/interactive/settings_thinking.rs`)**
   - Searchable list of 33 settings (inline image settings hidden if terminal lacks image protocol in current TUI mode). `Enter`/`Space` cycles static/dynamic choices or opens submenus:
     - **Warnings submenu:** Toggle `Anthropic extra usage` warning.
     - **Default thinking level per model (2-step submenu):** Step 1/2 fuzzy model picker (current/default first) → Step 2/2 thinking level picker + `(clear override)`. Loops back to Step 1/2 for batch editing.
     - **Theme submenu:** Opens the `/theme` live-preview picker.
9. **`/login` & `/logout` (`src/interactive/auth.rs`)**
   - Method picker (`Sign in with an account` / provider-specific label like `Sign in with ChatGPT`, `Sign in with SuperGrok or X Premium`, `Sign in with Meta` vs `Sign in with an API key`) → Provider picker (`· stored credential` badge).
   - Special multi-step credential flows: `llama.cpp` (server URL + optional API key + live reachability check), `amazon-bedrock` (Bearer token / AWS profile / Existing AWS credential chain), `google-vertex` (API key / ADC / Service account JSON path + project + location), `cloudflare-ai-gateway` & `cloudflare-workers-ai` (API key + account ID [+ gateway ID]), `github-copilot` (GitHub Enterprise domain prompt), plus OAuth flows (`anthropic`, `openrouter`, `openai`, `openai-codex`, `github-copilot`, `xai`, `meta`, `kimi-coding`, `radius`, and extension OAuth).
   - `/logout` lists stored `auth.json` entries only and clarifies env vars / `models.json` are untouched.
10. **`/resume` Session Picker (`src/session_picker.rs::select`)**
    - Header shows scope (`Current folder` / `All folders`), sort (`Threaded` / `Recent` / `Fuzzy`), named filter (`All names` / `Named`).
    - Search supports fuzzy words, `"quoted phrases"`, and `re:<regex>`.
    - Keys: `Tab` toggle folder scope, `Ctrl+S` cycle sort, `Ctrl+N` toggle named-only, `Ctrl+P` toggle file paths, `Ctrl+D` / `Ctrl+Backspace` delete session (with confirmation; prefers `trash` CLI, falls back to `fs::remove_file`; blocks deleting active session), `Ctrl+R` inline **Rename Session** input (when invoked from active session), `Enter` open, `Esc`/`Ctrl+C` cancel.
11. **`/tree` Session Tree Browser (`src/interactive/tree.rs`)**
    - Displays indented branch tree with `*` on active leaf, `⊞` on folded subtrees, `[label]` badges, and optional timestamps (`Shift+T`).
    - Filter modes: `default` (`Ctrl+D`), `no-tools` (`Ctrl+T`), `user-only` (`Ctrl+U`), `labeled-only` (`Ctrl+L`), `all` (`Ctrl+A`), cycle `Ctrl+O`/`Ctrl+Shift+O`.
    - Fold/jump parent (`Alt+←`/`Ctrl+←`), unfold/jump child (`Alt+→`/`Ctrl+→`), edit label (`Shift+L` opens input dialog), copy entry (`Ctrl+X`), live search (`Esc` clears query first, second `Esc` closes).
    - Selecting a different node opens **Summarize branch?** chooser (`No summary`, `Summarize`, `Summarize with custom prompt` → multiline editor) unless `branchSummary.skipPrompt` is true; displays live retry countdown and `Esc` cancellation during summarization.
12. **`/fork` Message Picker (`src/session_picker.rs::select_fork`)**
    - Lists user messages (`Message N of M`), pre-selects latest; `Enter` forks session and loads message text into editor draft.
13. **`/scoped-models` Model Configuration (`src/interactive/scoped_models.rs`)**
    - Searchable list with `✓` checkboxes and `[unavailable]` markers; `Enter` toggle, `Ctrl+A` enable all (or matching), `Ctrl+X` clear all (or matching), `Ctrl+P` toggle entire provider, `Alt+↑`/`Alt+↓` reorder, `Ctrl+S` persist to `settings.json`, shows `Unsaved changes` / `Model selection saved to settings`.
14. **Project Trust & Session Directory Confirmation Dialogs (`src/session_picker.rs::select_trust`, `select_dialog`, `src/interactive.rs::enter_session_directory`)**
    - **Trust prompt:** Triggered on startup in untrusted directories with `.pi/` resources (when `defaultProjectTrust == "ask"`) or via `/trust`. Options: `Trust`, `Trust parent folder (<parent>)`, `Trust (this session only)` (startup only), `Do not trust`, `Do not trust (this session only)` (startup only).
    - **Missing session cwd dialog:** Prompts `Continue`/`Cancel` (startup) or `Yes`/`No` (in-session `/resume`/`/import`) to fall back to current directory.
    - **Import confirmation dialog:** `Import session` → `Yes`/`No`.
15. **Fullscreen Transcript Search Overlay (`src/transcript_search.rs`, `src/editor.rs`)**
    - Opened with `Ctrl+Shift+F` in fullscreen mode. Builds whitespace-folded corpus across rendered transcript rows with cell-level highlighting. `Enter`/`Ctrl+G` next match, `Shift+Enter`/`Ctrl+Shift+G` previous match, `Esc` closes search.
16. **Special Built-in Sub-Wizards & Extension UI Overlays**
    - **`/bug` Wizard (`src/interactive/bug.rs`):** Multiline description editor → `Include the session transcript?` (`Yes`/`No`) → if No, `Attach a summary written by <model> instead?` → `Upload Report` / `Export as Zip` / `Cancel` (upload failure offers zip fallback).
    - **`/mcp` Manager (`src/mcp/registry.rs`):** Interactive server selector → action menu (enable/disable, exposure mode `codemode`/`deferred`/`direct`/`hidden`, login/logout, reconnect).
    - **`/llama` Manager (`src/interactive/llama.rs`):** Server model list (loaded/unloaded + context size) → Load (with live progress & `Esc` cancel confirm + optional unload-others prompt) / Unload / `Download model…` HuggingFace search.
    - **Extension Custom UI (`src/session_picker.rs::ExtensionSelector`, `src/extensions/custom_ui.rs`):** `select`, `confirm` (with optional countdown `timeout`), `input`, `editor`, custom widgets, and custom footer.

---

## 5. Platform & Keyboard Surface

Sources: `src/keybindings.rs`, `src/keyboard_protocol.rs`, `src/terminal.rs`, `src/editor.rs`, `src/canvas.rs`.

### 5.1 Keyboard Protocol & Terminal Multiplexer Handling
- **Kitty Keyboard Protocol Negotiation (`src/keyboard_protocol.rs`):**
  - On terminal entry, Typo sends `\x1b[>7u\x1b[?u\x1b[c` (push Kitty flags 7 + query flags + Primary Device Attributes sentinel).
  - If `\x1b[?<flags>u` with `flags != 0` arrives → activates Kitty mode (`is_kitty_protocol_active() == true`), disables `modifyOtherKeys`, recognizes Kitty CSI `u` press/repeat (`:1`/`:2`), ignores release events (`:3`), and disambiguates raw `ESC <byte>` legacy Alt sequences (only permitting fixed legacy Alt sequences like `Alt+↑`/`↓`/`←`/`→`/`Backspace`).
  - If `\x1b[?0u` or a Device Attributes reply arrives first → falls back to xterm `modifyOtherKeys` (`\x1b[>4;2m`).
  - Fragmented replies across reads wait up to `150ms` (`FRAGMENT_TIMEOUT`) before replaying as normal input.
  - On exit, emits `\x1b[<u` (and `\x1b[>4;0m` if `modifyOtherKeys` was enabled).
- **Terminal Modes & Multiplexers (`src/terminal.rs`):**
  - Fullscreen mode enables alternate screen (`\x1b[?1049h`) and SGR mouse tracking (`\x1b[?1006h`). Under `TMUX`, `ZELLIJ`, or `TERM` starting with `tmux`/`screen`, uses button-only mouse tracking (`\x1b[?1000h\x1b[?1006h`) rather than any-event motion (`\x1b[?1003h\x1b[?1006h`).
  - Bracketed paste (`\x1b[?2004h`) enabled across interactive modes; pastes >1000 chars or multiline collapse into `[paste #N ...]` tokens that expand on submit.
  - Queries terminal OSC 10/11 foreground/background colors on startup (`query_terminal_colors` / `wait_for_terminal_colors`) for `system` theme and automatic light/dark detection.
  - Platform overrides: On macOS, `Alt` displays as `Option` (`keybindings::format_keys`). On Windows and WSL (`WSL_DISTRO_NAME` / `WSL_INTEROP`), `app.clipboard.pasteImage` defaults to `Alt+V` instead of `Ctrl+V`.
  - Unix signals: `SIGTERM`/`SIGHUP` abort active work and unwind cleanly through `session_shutdown` and terminal restoration (print mode exits `128 + signal`; interactive exits gracefully without resume hint). `SIGWINCH` emits `Key::Resize` and redraws viewport/widgets.

### 5.2 Complete Keybindings Reference (`src/keybindings.rs`)

> **Reserved vs Non-Reserved:** Reserved actions (`RESERVED`) cannot be overridden by extension shortcuts unless the user explicitly rebinds the built-in action in `keybindings.json`. Non-reserved actions can be overridden by extensions (with a conflict warning).

#### Editor Navigation & Editing
| Action ID | Default Key(s) | Behavior |
|---|---|---|
| `tui.input.submit` *(reserved)* | `Enter` | Send prompt / execute slash command / steer mid-turn (`\` before Enter inserts newline) |
| `tui.input.newLine` | `Shift+Enter`, `Ctrl+J` | Insert newline |
| `tui.input.tab` | `Tab` | Trigger/accept autocomplete |
| `tui.editor.cursorUp` / `Down` | `Up` / `Down` | Move cursor or cycle prompt history |
| `tui.editor.historyPrevious` / `Next` | *(unbound by default)* | Dedicated history navigation |
| `tui.editor.cursorLeft` / `Right` | `Left` / `Ctrl+B`, `Right` / `Ctrl+F` | Move character left/right |
| `tui.editor.cursorWordLeft` / `Right` | `Alt+Left`, `Ctrl+Left`, `Alt+B` / `Alt+Right`, `Ctrl+Right`, `Alt+F` | Move word left/right |
| `tui.editor.cursorLineStart` / `End` | `Home`, `Ctrl+Home`, `Ctrl+A` / `End`, `Ctrl+End`, `Ctrl+E` | Start / end of line |
| `tui.editor.jumpForward` / `Backward` | `Ctrl+]` / `Ctrl+Alt+]` | Jump forward/backward to next typed character |
| `tui.editor.pageUp` / `Down` | `PageUp`, `Ctrl+PageUp` / `PageDown`, `Ctrl+PageDown` | Page scroll |
| `tui.editor.deleteCharBackward` / `Forward` | `Backspace` / `Delete`, `Ctrl+D` | Delete char backward/forward |
| `tui.editor.deleteWordBackward` / `Forward` | `Ctrl+W`, `Alt+Backspace` / `Alt+D`, `Alt+Delete` | Delete word backward/forward |
| `tui.editor.deleteToLineStart` / `End` | `Ctrl+U` / `Ctrl+K` *(reserved)* | Kill to start/end of line |
| `tui.editor.yank` / `yankPop` | `Ctrl+Y` / `Alt+Y` | Paste from kill ring / cycle kill ring |
| `tui.editor.undo` | `Ctrl+-` | Undo last edit |

#### App, Turn & Fullscreen Viewport Shortcuts
| Action ID | Default Key(s) | Behavior |
|---|---|---|
| `app.interrupt` *(reserved)* | `Escape` | Abort active turn (or retry backoff); dismiss autocomplete; clear `!` bash draft; **double-Esc within 500ms** on empty editor triggers `doubleEscapeAction` (`tree` default, `fork`, or `none`) |
| `app.clear` *(reserved)* | `Ctrl+C` | Clear editor draft; **press twice within 500ms** to exit Typo |
| `app.exit` *(reserved)* | `Ctrl+D` | Exit Typo when editor is empty |
| `app.suspend` *(reserved)* | `Ctrl+Z` | Suspend process |
| `app.thinking.cycle` *(reserved)* | `Shift+Tab` | Cycle thinking level for current model |
| `app.model.cycleForward` / `Backward` *(reserved)* | `Ctrl+P` / `Shift+Ctrl+P` | Cycle forward/backward through available or scoped models |
| `app.model.select` *(reserved)* | `Ctrl+L` | Open `/model` selector |
| `app.tools.expand` *(reserved)* | `Ctrl+O` | Toggle tool output expanded/collapsed & redraw transcript |
| `app.thinking.toggle` *(reserved)* | `Ctrl+T` | Toggle thinking block visibility (persists `hideThinkingBlock`) |
| `app.editor.external` *(reserved)* | `Ctrl+G` | Open draft in `$VISUAL`/`$EDITOR` (or `externalEditor` setting) |
| `app.message.copy` *(reserved)* | `Ctrl+X` | Copy selected text (when `fullscreenCopyOnSelect: false`) or copy last assistant message |
| `app.message.followUp` *(reserved)* | `Alt+Enter` | Queue follow-up message (runs after active turn settles) |
| `app.message.dequeue` *(reserved)* | `Alt+Up` | Restore all queued steering/follow-up messages into editor |
| `app.clipboard.pasteImage` | `Ctrl+V` (`Alt+V` on Windows/WSL) | Paste image from clipboard |
| `app.session.new` / `tree` / `fork` / `resume` | *(unbound by default)* | Configurable direct shortcuts to session commands |
| `tui.altScreen.pageUp` / `Down` | `PageUp` / `PageDown` | Fullscreen viewport page scroll |
| `tui.altScreen.top` / `bottom` | `Home` / `End` | Scroll to top/bottom of transcript |
| `tui.altScreen.previousPrompt` / `nextPrompt` | `Ctrl+Shift+Up`, `Ctrl+Up` / `Ctrl+Shift+Down`, `Ctrl+Down` | Jump between user prompts in fullscreen |
| `tui.altScreen.halfPageUp`/`Down`, `lineUp`/`Down` | *(unbound by default)* | Optional fine-grained fullscreen scrolling |
| `tui.altScreen.search` / `Next` / `Previous` / `Close` | `Ctrl+Shift+F` / `Enter`, `Ctrl+G` / `Shift+Enter`, `Ctrl+Shift+G` / `Escape` | Fullscreen transcript search |

#### Picker & Selector Navigation Keys
- **Common selectors:** `↑`/`↓` (and `j`/`k` in `ExtensionSelector`, `select_trust`, onboarding theme picker), `PageUp`/`PageDown`, `Enter` confirm, `Esc`/`Ctrl+C`/`Ctrl+D` cancel, printable typing filters, `Backspace` erases, `Ctrl+U` clears query.
- **Model/Thinking selectors:** `Ctrl+S` saves as default; `Tab` switches scoped/all in Model selector.
- **Session picker:** `Tab` folders, `Ctrl+S` sort, `Ctrl+N` named-only, `Ctrl+P` paths, `Ctrl+D`/`Ctrl+Backspace` delete, `Ctrl+R` rename, `Ctrl+W` erase word.
- **Tree selector:** `Alt+←`/`Ctrl+←` fold/parent, `Alt+→`/`Ctrl+→` unfold/child, `Shift+L` label, `Shift+T` timestamps, `Ctrl+D`/`T`/`U`/`L`/`A` filter modes, `Ctrl+O`/`Shift+Ctrl+O` cycle filters, `Ctrl+X` copy.
- **Scoped models:** `Enter` toggle, `Ctrl+A` enable all, `Ctrl+X` clear all, `Ctrl+P` toggle provider, `Alt+↑`/`Alt+↓` reorder, `Ctrl+S` save.

### 5.3 Resize & Narrow-Width Thresholds
- **Fallback dimensions:** `COLUMNS` (default `80`) × `LINES` (default `24`) when terminal size ioctl is unavailable (`src/interactive.rs:69`).
- **`< 52` columns (`src/interactive.rs:1239`):** Welcome Card drops its bordered box/ASCII art and collapses to a single line: `typo 0.1.0   provider/model` (or `No model selected`).
- **`<= 40` columns (`src/interactive/settings/theme.rs:246`):** Theme picker hides inline theme descriptions and shows names only.
- **Footer (`src/footer.rs:452,484,490`):** Left stats truncate with `...` if exceeding width; `(provider)` prefix is dropped if left+right won't fit; right model label truncates or drops entirely if `available == 0`.
- **Picker clipping & scrolling:** Every selector clips strings grapheme-safely via `session_picker::clipped` and clamps visible rows dynamically against `term.height` (e.g., `height.saturating_sub(4).max(1)`).

### 5.4 Color Themes (`src/canvas.rs`, `src/interactive/settings/theme.rs`)
- **Curated Full-Screen Canvas Themes** (paint full-screen RGB background + foreground across `clear_screen_seq()` and `paint_line()`):
  - `obsidian` *(default in fullscreen)*: `#000000` bg / `#eceae4` fg, cyan accents
  - `ember`: `#0b0908` bg / `#f3ece2` fg, amber accents
  - `nord`: `#141923` bg / `#eceff4` fg, glacier blue accents
  - `paper`: `#f8f6f1` bg / `#1a1c20` fg, cobalt accents
- **Terminal-Native Built-in Themes:**
  - `system` *(default in regular mode & Pi-compat)*: inherits terminal native palette (via OSC 10/11 / `COLORFGBG`)
  - `dark`, `light`: classic dark/light palettes on terminal background
- **Custom & Automatic Themes:** User/project JSON themes in `themes/` (or `--theme PATH`) plus automatic light/dark pairs (`"<light>/<dark>"`, e.g., `paper/obsidian`).

---

## 6. Persistence, Configuration & Integration

### 6.1 Environment Variables
| Variable | Fallback / Notes | Purpose |
|---|---|---|
| `TYPO_AGENT_DIR` | `PI_CODING_AGENT_DIR` | Global config directory (default `~/.typo/agent`) |
| `TYPO_SESSION_DIR` | `PI_CODING_AGENT_SESSION_DIR` | Default session JSONL storage directory |
| `TYPO_OFFLINE` | `PI_OFFLINE` (`1`/`true`/`yes`) | Offline mode (skip network checks/downloads) |
| `TYPO_SKIP_ONBOARDING` | — (also skipped if `PI_CODING_AGENT_DIR` is set) | Suppress first-run Color Mode Picker |
| `PI_PACKAGE_DIR` | — | Override bundled docs/examples path |
| `PI_CACHE_RETENTION` | — | Set `long` for extended prompt cache retention |
| `PI_SHARE_VIEWER_URL` | Default `https://pi.dev/session/` | Base URL for `/share` gist viewer |
| `HTTP_PROXY` / `HTTPS_PROXY` | `httpProxy` in `settings.json` (also sets `http_proxy` for `curl`) | Outbound proxy |
| `COLORFGBG`, `COLUMNS`, `LINES` | — | Terminal theme polarity & fallback dimensions |
| `VISUAL` / `EDITOR` | `externalEditor` in `settings.json` | External editor for `Ctrl+G` |
| `LLAMA_BASE_URL` | Default `src/llama.rs` | `llama.cpp` server URL |
| Child process vars set by Typo | `AI_AGENT=pi`, `PI_CODING_AGENT=true`, plus tool shell vars `PI_SESSION_ID`, `PI_SESSION_FILE`, `PI_PROVIDER`, `PI_MODEL`, `PI_REASONING_LEVEL` | Agent identity & tool context |
| **Provider API key env vars (`src/catalog.rs:252`)** | `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `OPENROUTER_API_KEY`, `GEMINI_API_KEY` (`google`), `GOOGLE_CLOUD_API_KEY` (`google-vertex`), `AZURE_OPENAI_API_KEY` (`azure-openai-responses`), `OPENCODE_API_KEY` (`opencode`/`opencode-go`), `AI_GATEWAY_API_KEY` (`vercel-ai-gateway`), `KIMI_API_KEY` (`kimi-coding`), `CLOUDFLARE_API_KEY` (`cloudflare-workers-ai`/`cloudflare-ai-gateway`), `MOONSHOT_API_KEY` (`moonshotai`/`moonshotai-cn`), `RADIUS_API_KEY`, `QWEN_TOKEN_PLAN_API_KEY`, plus `<PROVIDER_UPPER_SNAKE>_API_KEY` for all other providers (e.g. `MISTRAL_API_KEY`, `XAI_API_KEY`, `GROQ_API_KEY`, `DEEPSEEK_API_KEY`, `FIREWORKS_API_KEY`, `TOGETHER_API_KEY`, `CEREBRAS_API_KEY`, `NVIDIA_API_KEY`, `HUGGINGFACE_API_KEY`, `ZAI_API_KEY`, etc.) | Provider authentication |

### 6.2 Config Files & Storage Layout
- **Global (`~/.typo/agent/`):**
  - `settings.json` — User preferences (merged with trusted project `.pi/settings.json`; automatic legacy migration for `queueMode` → `steeringMode`, `websockets` → `transport`, legacy `skills` object, `retry.maxDelayMs`).
  - `auth.json` — API keys & OAuth tokens (file-locked concurrent access; supports `$ENV` or `!command` values; migrates legacy auth on startup).
  - `models.json` — Custom providers, endpoints, headers, model overrides (supports `//` comments & trailing commas; `$ENV` and `!cmd` expansion).
  - `mcp.json` — Global MCP server definitions (`mcpServers` object).
  - `keybindings.json` — Custom key overrides (auto-migrates legacy names like `selectUp` → `tui.select.up`).
  - `trust.json` — Saved per-directory project trust decisions (supports ancestor inheritance).
  - `models-store.json` — Cached remote model catalogs.
  - `sessions/` — Tree-structured Pi v3 JSONL session files (each entry has `id` + `parentId`, supporting branching, labels, compaction/branch summaries, model/thinking changes, custom entries).
  - `bin/` — Managed `rg`/`fd` binaries (auto-migrated from legacy `tools/`).
  - `extensions/`, `skills/`, `prompts/`, `themes/` — User-level resources.
  - `pi-debug.log` — Written by `/debug`.
- **Project-local (`<cwd>/.pi/`):** `settings.json`, `mcp.json`, `extensions/`, `skills/`, `prompts/`, `themes/`, `SYSTEM.md`, `APPEND_SYSTEM.md` — gated by project trust (`trust.json`, `--approve`/`--no-approve`, or `defaultProjectTrust`).
- **Context files:** `AGENTS.md` / `CLAUDE.md` discovered from `~/.typo/agent/` and project ancestors (`-nc` disables).

### 6.3 Extensions, Skills, Prompt Templates, MCP, RPC & Rust SDK
- **Extensions:** Built-in extensions (`builtin:codemode`, `builtin:llama.cpp`, `builtin:mcp`, `builtin:tool-search`) plus JS/TS extensions hosted in Node.js (`src/extensions/host.cjs`). Extensions can register slash commands, tools, keyboard shortcuts, custom tool renderers, lifecycle hooks (`session_start`, `session_before_switch`, `session_before_fork`, `session_before_tree`, `user_bash`, `input`, `session_shutdown`), custom UI dialogs, headers, footers, widgets, and OAuth providers.
- **Skills & Prompt Templates:** `skills/**/SKILL.md` exposed as `/skill:<name>` (when `enableSkillCommands: true`); `prompts/*.md` exposed as `/<name>` with optional argument hints. Collisions/parse errors surface in `[Skill conflicts]` / `[Prompt conflicts]` at startup.
- **MCP (`src/mcp/`):** Stdio and Streamable HTTP transports, OAuth discovery/login/refresh/token store, 4 exposure modes (`codemode`, `deferred`, `direct`, `hidden`), `tool_search` dynamic discovery, and MCP resources.
- **RPC JSONL Protocol (`src/rpc.rs`):** Full command set verified in source:
  - Session & History: `get_state`, `get_messages`, `get_entries`, `get_tree`, `get_last_assistant_text`, `get_session_stats`, `set_session_name`, `new_session`, `switch_session`, `clone`, `fork`, `get_fork_messages`, `export_html`, `compact`.
  - Prompting & Queues: `prompt`, `steer`, `follow_up`, `abort`, `abort_retry`, `set_steering_mode`, `set_follow_up_mode`, `clear_queue`.
  - Model & Settings: `get_available_models`, `set_model`, `cycle_model`, `get_available_thinking_levels`, `set_thinking_level`, `cycle_thinking_level`, `set_auto_compaction`, `set_auto_retry`.
  - Tools & Extensions: `bash`, `abort_bash`, `get_commands`, `extension_ui_response`.
- **Rust SDK (`src/sdk.rs`):**
  - `AgentBuilder::new()` → `.provider()`, `.model()`, `.api_key()`, `.custom_provider()`, `.system_prompt()`, `.append_system_prompt()`, `.working_dir()`, `.session_file()`, `.in_memory()`, `.no_builtin_tools()`, `.no_tools()`, `.extensions(bool)`, `.offline()`, `.thinking()`, `.with_tool(CustomTool)`, `.build() -> Result<AgentSession, Error>`.
  - `AgentSession` → `.register_tool()`, `.prompt()`, `.prompt_with_events(|StreamEvent| ...)`, `.messages()`, `.switch_model()`, `.compact()`, `.provider()`, `.model()`, `.session_path()`; `Drop` emits `session_shutdown`.

---

## 7. Known Edge Cases & Error States

1. **Missing API key / No model configured:**
   - Welcome Card shows `not set — run /provider or /login` and footer displays `no-model` in warning color.
   - Submitting a normal prompt returns missing-API-key error (`catalog::missing_api_key`).
   - Submitting an unknown `/foo` command when `agent.connection.is_none()` is intercepted before prompt execution and prints: `Unknown command "/foo". Type /help to see commands, /provider to add a model, or /exit to quit.` (Whereas when a model *is* active, unknown `/foo` falls through to the prompt/extension pipeline; `//foo` is not treated as a command).
   - Running `/model` with zero available models in a TTY automatically falls back to launching the `/provider` setup wizard; if cancelled, returns `No models available. Run /setup or /provider to add an API key or custom provider.`
2. **Invalid CLI arguments & subcommand conflicts:**
   - Unknown short flag (`-x`) → `Error: Unknown option: -x`.
   - Missing value for `--name`, `--mode`, `--tui-mode`, `--use-theme` or invalid choice → `Error:` and exit code `1`.
   - Invalid `--thinking` level → `Warning:` and continues with default.
   - `@file` passed with `--mode rpc` → `Error: @file arguments are not supported in RPC mode`.
   - `typo update` conflicting targets (e.g. `--all` + `--self`, `--models` + positional) → usage error.
   - `typo mcp add` mixing HTTP options with stdio command or `--env`/`--cwd` with `--url` → explicit transport error.
   - `typo auth check` with invalid state or bad `auth.json` → returns `{"status":"invalid","reason":"invalid_state"}` and exits `2`.
3. **Empty sessions & edge actions:**
   - `/tree` on empty session → `No entries in session`; selecting current leaf → `Already at this point`.
   - `/fork` with no user messages → `No messages to fork from`.
   - `/clone` with no leaf → `Nothing to clone yet`.
   - `/copy` with no assistant reply → `No agent messages to copy yet.`
   - `/logout` with no `auth.json` credentials → informative message explaining env vars / `models.json` are untouched.
   - `/resume` deleting currently active session → rejected (`Cannot delete the currently active session`).
   - `/session` with `--no-session` → prints `File: In-memory`.
4. **Missing session working directory (`enter_session_directory`):**
   - Resuming or importing a session whose recorded `cwd` no longer exists prompts the user (`Continue`/`Cancel` or `Yes`/`No`) to continue in the current directory instead of failing silently.
5. **Unreadable / corrupt configuration files:**
   - Corrupt `settings.json`: `runtime_settings()` prints `Warning: Invalid settings file ...` once and falls back to defaults/other scope so startup succeeds; however, mutating updates use the strict reader (`config()`) so a subsequent save never silently clobbers a broken file.
   - Corrupt `models.json`: surfaced at startup and `/reload` via `models.json error: ...`.
   - Corrupt/null `auth.json`: rejected by `auth_config()` and `typo auth` commands.
   - Legacy `hooks/` or custom `tools/` directories: interactive startup displays migration warnings and pauses with `Press any key to continue...`.
6. **Cancelled wizards & interrupts (`Esc` / `Ctrl+C` / `Ctrl+D`):**
   - Pressing `Esc`, `Ctrl+C`, or `Ctrl+D` in any picker/wizard (`/provider`, `/setup`, `/model`, `/theme`, `/settings`, `/login`, `/logout`, `/resume`, `/tree`, `/fork`, `/trust`, `/bug`, `/import`, first-run onboarding) cancels cleanly without mutating saved state (theme preview reverts to active theme).
   - In editor: single `Ctrl+C` clears draft; two `Ctrl+C` presses within 500ms exit. `Ctrl+D` exits only when editor is empty (otherwise deletes char forward). `Esc` while streaming aborts active turn (or cancels retry backoff without wiping draft); `Esc` with `!` draft clears draft; double-`Esc` within 500ms on empty editor invokes `doubleEscapeAction`.
7. **Network, provider, offline & tool failures:**
   - Streaming/provider errors and retry backoffs display live retry countdowns and honor `Esc` abort; failed turns render error via `editor.show_turn_error` and record `stopReason: "error" | "aborted"`.
   - Offline mode (`--offline` / `TYPO_OFFLINE=1` / `PI_OFFLINE=1`) blocks `/bug` Upload Report (instructing user to use `Export as Zip`) and skips remote catalog refreshes / tool downloads.
   - `/share` without Radius token checks `gh` binary installation and `gh auth status` before exporting HTML.
   - External editor (`Ctrl+G`) failure prints `External editor failed: ...` without losing the in-editor draft.
8. **Project trust gating:**
   - `typo install -l`, `typo remove -l`, and `typo config -l` error in untrusted projects (`Project is not trusted. Use --approve to modify local ...`).
   - `typo mcp add -l` writes `.pi/mcp.json` and warns that it is ignored until the project is trusted.
9. **Narrow terminals & non-TTY stdin/stdout:**
   - `< 52` cols collapses Welcome Card; `<= 40` cols hides theme descriptions; pickers clip to terminal width and clamp visible height.
   - Non-TTY `stdin` or `stdout` automatically switches `is_interactive()` to `false` (running print mode with piped stdin prepended to the first prompt).
   - Non-Unix/non-Windows builds fall back to a line-numbered stderr/stdin prompt implementation in `src/lib.rs`.

---

## 8. Recommended Story Topics (9 Topics for Phase 2)

These 9 topics partition 100% of Typo's user-facing and programmatic surface cleanly with zero overlap:

1. **`01-first-run-and-onboarding`** — **First-Run Launch, Onboarding & Appearance**
   - Scope: Fresh fullscreen launch & Color Mode Picker (`obsidian`/`ember`/`nord`/`paper`/`system`), `TYPO_SKIP_ONBOARDING` / `PI_CODING_AGENT_DIR` bypass, Welcome Card (normal `>= 52` cols vs narrow `< 52` cols), startup details (`--verbose`, `quietStartup`), `/theme` direct & interactive picker + live preview + Automatic Light/Dark pair submenu, `--use-theme` / `--theme`, regular vs fullscreen `--tui-mode` and live mode switching.
2. **`02-provider-auth-and-models`** — **Provider Setup, Authentication & Model Selection**
   - Scope: `/provider` & `/setup` hub, API key entry (`auth.json`), Custom Provider 5-step wizard (`models.json`), Add Model wizard (`/model add`), `/login` (OAuth flows + special multi-step Bedrock/Vertex/Cloudflare/llama.cpp/Copilot Enterprise flows) & `/logout`, `/model` fuzzy selector & `Ctrl+S` default persistence, `/scoped-models` & `Ctrl+P`/`Ctrl+Shift+P` cycling, `/thinking` & `Shift+Tab` cycling, `/llama` model manager, `--provider`/`--model`/`--models`/`--thinking`/`--api-key`/`--list-models`, and `typo auth` CLI subcommands (`check`, `print-api-key`, `print-bearer-token`).
3. **`03-interactive-conversation-and-editor`** — **Interactive TUI Editor, Streaming Turns & Shortcuts**
   - Scope: Multi-line prompt editing, cursor/word/jump movement, kill ring (`Ctrl+Y`/`Alt+Y`), undo (`Ctrl+-`), bracketed paste & `[paste #N]` markers, clipboard image paste (`Ctrl+V`/`Alt+V`), external editor (`Ctrl+G`), live streaming turns with steering (`Enter`), follow-up (`Alt+Enter`), dequeue (`Alt+Up`), turn/retry abort (`Esc`), double-`Esc`, double-`Ctrl+C` / empty `Ctrl+D`, `!`/`!!` shell execution, `@` file mention & `/` slash autocomplete, `/copy`, `/help`/`/?`, `/hotkeys`, `/debug`, `Ctrl+O` tool expansion, `Ctrl+T` thinking toggle, fullscreen scrolling/mouse selection/`Ctrl+Shift+F` transcript search, footer telemetry, and custom `keybindings.json` + `/reload`.
4. **`04-sessions-branching-and-export`** — **Sessions, Tree Navigation, Compaction & Sharing**
   - Scope: Persistent JSONL vs `--no-session`, `-c`/`--continue`, `-r`/`--resume`, `--session`, `--session-id`, `--session-dir`, `--fork`, `-n`/`--name`, `/new` & `/clear`, `/resume` session picker (scope, sort, named-only, paths, search/regex, rename, delete + active-session protection), missing session cwd fallback dialog, `/tree` (filtering, folding, labels, timestamps, branch summarization), `/fork`, `/clone`, `/session` stats, `/name`, `/compact` & auto-compaction, `/export` (`.html` & `.jsonl` + CLI `--export`), `/import`, `/share` (Radius & secret GitHub Gist).
5. **`05-settings-trust-and-configuration`** — **Settings Menu, Project Trust & Config Resilience**
   - Scope: `/settings` menu (all 33 settings across compaction, images, padding, autocomplete, queue modes, transport, HTTP idle timeout, cache warming, startup/changelog, double-escape, tree filter, fullscreen scrollbar/exit/copy/wheel), Warnings submenu, Per-Model Thinking 2-step submenu, Project Trust prompt & `/trust` (`trust.json`, parent inheritance, session-only decisions, `--approve`/`--no-approve`), `TYPO_*` / `PI_*` env vars, config file migrations, and corrupt `settings.json`/`models.json`/`auth.json` error handling.
6. **`06-tools-mcp-and-codemode`** — **Built-in Tools, MCP Servers & Code Mode**
   - Scope: Built-in coding tools (`read`, `write`, `edit`, `bash`/`powershell`, `grep`, `find`, `ls`), CLI tool filtering (`-t`, `-xt`, `-nt`, `-nbt`), `typo mcp` CLI (`add` stdio & HTTP, `remove`, `list --json`, `login`, `logout`), interactive `/mcp` manager (enable/disable, exposure modes `codemode`/`deferred`/`direct`/`hidden`, OAuth sign-in, reconnect), `tool_search`, MCP resources, and QuickJS/WASM Code Mode execution & preview rendering.
7. **`07-packages-extensions-skills-and-prompts`** — **Packages, Extensions, Skills & Prompt Templates**
   - Scope: `typo install`, `typo remove`/`uninstall`, `typo list`, `typo update` (`--self`/`--extensions`/`--models`/`--all`/`--extension`/`--force`), `typo config` resource configuration TUI (global vs project-local inherit/`+`/`-`), JS/TS extensions (`-e`, `-ne`, slash commands, custom tools, shortcuts & reserved-key conflict warnings, custom UI dialogs, lifecycle hooks), skills (`--skill`, `-ns`, `/skill:<name>`, conflict diagnostics), prompt templates (`--prompt-template`, `-np`, `/<template>`), context files (`AGENTS.md`/`CLAUDE.md`, `-nc`, `--system-prompt`, `--append-system-prompt`), and `/changelog` & `/bug` reporting wizard.
8. **`08-headless-cli-json-rpc-and-sdk`** — **Print Mode, JSON Streaming, Duplex RPC & Rust SDK**
   - Scope: Single-shot `-p`/`--print`, piped stdin & `@file` attachments, non-TTY automatic print mode, `--mode json` event stream lifecycle, `--mode rpc` bidirectional JSONL protocol (all commands, concurrent turns/steering/follow-up, abort, bash, session switching, extension UI round-trips, `--offline` sandbox mode), and the embeddable in-process Rust SDK (`AgentBuilder`, `AgentSession`, `CustomTool`, `StreamEvent`, `PromptResponse`, `.custom_provider()`).
9. **`09-terminal-compatibility-and-edge-cases`** — **Cross-Platform Terminals, Kitty/VT100/tmux & Recovery**
   - Scope: Kitty keyboard protocol negotiation vs xterm `modifyOtherKeys` fallback vs legacy VT100/rxvt sequences, tmux/screen/zellij mouse & escape compatibility, Windows/WSL keybinding differences (`Alt+V`), macOS `Option` display, narrow terminal layouts (`< 52` / `<= 40` cols) & live `SIGWINCH` resize, `SIGTERM`/`SIGHUP` graceful terminal restoration, non-TTY & non-Unix fallback pickers, offline mode constraints, and missing-key/network/unknown-command recovery flows.
