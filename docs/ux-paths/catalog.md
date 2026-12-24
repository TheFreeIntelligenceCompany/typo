# Typo UX Paths — Consolidated Story Catalog

> **Product:** Typo (`typo` v0.1.0, standalone Rust coding-agent harness)
> **Codebase:** `/Users/dennison/develop/pi-port`
> **Consolidation Phase:** Phase 3 of `/ux-paths`
> **Inputs Consolidated:** `docs/ux-paths/discovery.md` + 11 topic files (`docs/ux-paths/topics/01-*.md` through `11-*.md`; topic 10 added 2026-12-05 for changes since commit `6f35aaa`; topic 11 added 2026-12-06 for changes since 2026-12-05)
> **Total Stories:** **106** (`STORY-001` through `STORY-106`) — **Zero stories dropped; 100% of topic detail preserved in Section 7**. `STORY-054`–`STORY-106` are code-reading only (not yet walked); see `topics/10-changes-since-2026-11-28.md` and `topics/11-changes-since-2026-12-05.md`. Existing stories were corrected in place on 2026-12-06 where the approval hint, `/resume` header, edit approval preview, `/permissions` manual, `/tasks` empty notice, trust prompt and system theme changed.

---

## 1. Summary Table

### 1.1 Catalog Totals

| Metric | Breakdown | Count |
|---|---|---:|
| **Total Stories** | Consolidated across 11 non-overlapping topics | **106** |
| **By Length / Scope** | Short / Medium / Long | **49** Short · **32** Medium · **25** Long |
| **By Canonical Walk Mode** | `kitty-pty` / `tmux` / `cli` / `sdk` | **78** `kitty-pty` · **12** `tmux` · **15** `cli` · **1** `sdk` |

> **Walk Mode Normalization Note:** Each story is assigned a single primary canonical walk mode (`kitty-pty`, `tmux`, `cli`, or `sdk`) for `/ux-walker` dispatch. Of the **40** original `kitty-pty` stories (`STORY-001`–`STORY-053`), **13** are hybrid PTY + CLI journeys (running both interactive PTY steps and companion CLI/JSONL assertions); every story's original detailed walk-mode harness specification is preserved verbatim in Section 7.

### 1.2 Breakdown by Topic

| Topic Slug | Topic Focus | Story Range | Total | Short | Medium | Long | `kitty-pty` | `tmux` | `cli` | `sdk` |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `01-first-run-and-onboarding` | First-Run Launch, Onboarding & Appearance | `STORY-001`–`STORY-006` | 6 | 1 | 3 | 2 | 3 | 3 | 0 | 0 |
| `02-provider-auth-and-models` | Provider Setup, Authentication & Model Selection | `STORY-007`–`STORY-013` | 7 | 1 | 3 | 3 | 6 | 0 | 1 | 0 |
| `03-interactive-conversation-and-editor` | Interactive TUI Editor, Streaming Turns & Shortcuts | `STORY-014`–`STORY-020` | 7 | 2 | 3 | 2 | 7 | 0 | 0 | 0 |
| `04-sessions-branching-and-export` | Sessions, Tree Navigation, Compaction & Sharing | `STORY-021`–`STORY-026` | 6 | 2 | 2 | 2 | 6 | 0 | 0 | 0 |
| `05-settings-trust-and-configuration` | Settings Menu, Project Trust & Config Resilience | `STORY-027`–`STORY-031` | 5 | 1 | 2 | 2 | 5 | 0 | 0 | 0 |
| `06-tools-mcp-and-codemode` | Built-in Tools, MCP Servers & Code Mode | `STORY-032`–`STORY-036` | 5 | 1 | 2 | 2 | 3 | 0 | 2 | 0 |
| `07-packages-extensions-skills-and-prompts` | Packages, Extensions, Skills & Prompt Templates | `STORY-037`–`STORY-042` | 6 | 1 | 3 | 2 | 5 | 0 | 1 | 0 |
| `08-headless-cli-json-rpc-and-sdk` | Headless CLI, JSON Streaming, Duplex RPC & Rust SDK | `STORY-043`–`STORY-047` | 5 | 1 | 2 | 2 | 0 | 0 | 4 | 1 |
| `09-terminal-compatibility-and-edge-cases` | Cross-Platform Terminals, Kitty/VT100/tmux & Recovery | `STORY-048`–`STORY-053` | 6 | 1 | 2 | 3 | 5 | 1 | 0 | 0 |
| `10-changes-since-2026-11-28` | Approvals, Credential Floor, `/resume`/`/tree`/`/model` Updates, Shells, Hooks, FreePi & CLI Hardening | `STORY-054`–`STORY-092` | 39 | 30 | 5 | 4 | 28 | 4 | 7 | 0 |
| `11-changes-since-2026-12-05` | Approval Deny/hint/edit diffs, `/permissions` manual, Pi-layout `/resume` `/fork` `/tree`, `◆ Goal:` line, narrow dialogs, colour chips, system theme, trust prompt | `STORY-093`–`STORY-106` | 14 | 8 | 5 | 1 | 10 | 4 | 0 | 0 |
| **Total** | **All 11 Topics** | **`STORY-001`–`STORY-106`** | **106** | **49** | **32** | **25** | **78** | **12** | **15** | **1** |

---

## 2. Master Story Index

| Story ID | Source ID | Title | Type | Topic | Walk Mode | Primary Target |
|---|---|---|---|---|---|---|
| `STORY-001` | `TMP-01-1` | First-Run Fullscreen Launch & Color Mode Onboarding Picker | Long | `01-first-run-and-onboarding` | `kitty-pty` | First-run Color Mode Picker & `settings.json` persistence |
| `STORY-002` | `TMP-01-2` | Onboarding Bypass & Saved Theme Persistence Across Launches | Short | `01-first-run-and-onboarding` | `tmux` | `TYPO_SKIP_ONBOARDING`, `PI_CODING_AGENT_DIR` & saved theme reload |
| `STORY-003` | `TMP-01-3` | Welcome Card Responsive Layout Across Wide, Standard, and Narrow Terminals | Medium | `01-first-run-and-onboarding` | `tmux` | Welcome Card & footer across `120x36`, `80x24`, `48x20` + `SIGWINCH` |
| `STORY-004` | `TMP-01-4` | Switching Themes via `/theme` Direct Command, Interactive Picker & Automatic Light/Dark Pair | Long | `01-first-run-and-onboarding` | `kitty-pty` | `/theme` direct switch, live-preview picker & `paper/obsidian` auto pair |
| `STORY-005` | `TMP-01-5` | CLI Theme Overrides (`--use-theme`, Custom `.json` via `--theme`) & Startup Verbosity (`quietStartup`, `--verbose`) | Medium | `01-first-run-and-onboarding` | `tmux` | `--use-theme`, `--theme`, `--no-themes`, `quietStartup`, `--verbose` |
| `STORY-006` | `TMP-01-6` | Fullscreen vs Regular TUI Mode (`--tui-mode regular`) & Live Switching via `/settings` | Medium | `01-first-run-and-onboarding` | `kitty-pty` | `--tui-mode regular` vs `fullscreen` & live `/settings` mode switch |
| `STORY-007` | `TMP-02-1` | First-Time API Key Setup via `/provider` & `/setup` Hub | Medium | `02-provider-auth-and-models` | `kitty-pty` | `/provider` & `/setup` hub, masked API key entry (`auth.json`) |
| `STORY-008` | `TMP-02-2` | Adding a Local/Self-Hosted Custom Provider with the 5-Step Wizard | Long | `02-provider-auth-and-models` | `kitty-pty` | Custom Provider 5-step wizard (`/provider custom`, `models.json`) |
| `STORY-009` | `TMP-02-3` | Adding a Newly Released Model via the Add Model Wizard | Short | `02-provider-auth-and-models` | `kitty-pty` | Add Model wizard (`/model add`, `models.json` validation) |
| `STORY-010` | `TMP-02-4` | Fuzzy Model Search, Scoped/All Toggle, Default Saving & Empty-Models Fallback in `/model` | Medium | `02-provider-auth-and-models` | `kitty-pty` | `/model` (`Ctrl+L`) fuzzy search, `Tab` scope, `Ctrl+S` default, empty fallback |
| `STORY-011` | `TMP-02-5` | Curating a Cycling Scope with `/scoped-models`, Fast Model Cycling & Thinking-Level Control | Long | `02-provider-auth-and-models` | `kitty-pty` | `/scoped-models`, `Ctrl+P`/`Shift+Ctrl+P`, `/thinking`, `Shift+Tab` |
| `STORY-012` | `TMP-02-6` | Account OAuth Sign-In, Cloud Auth Multi-Step Flows & Credential Removal via `/login` and `/logout` | Long | `02-provider-auth-and-models` | `kitty-pty` | `/login` (OAuth, Bedrock, Vertex, Cloudflare, `llama.cpp`) & `/logout` |
| `STORY-013` | `TMP-02-7` | Headless Model Discovery, CLI Run Overrides & `typo auth` Automation Subcommands | Medium | `02-provider-auth-and-models` | `cli` | `--list-models`, `--provider`/`--model`/`--api-key`/`--thinking`, `typo auth` |
| `STORY-014` | `TMP-03-1` | Core Interactive Turn, Footer Telemetry, `/copy` & Clean Exit Paths | Short | `03-interactive-conversation-and-editor` | `kitty-pty` | Interactive streaming turn, footer telemetry, `/copy`, `/exit`/`/quit`/`/q` |
| `STORY-015` | `TMP-03-2` | Multi-Line Editing, Word/Line Navigation, Kill Ring, Undo & Bracketed Paste | Medium | `03-interactive-conversation-and-editor` | `kitty-pty` | Multi-line editing, navigation, kill ring, undo, bracketed paste, `Ctrl+G` |
| `STORY-016` | `TMP-03-3` | Autocomplete Menus: Slash Commands, Argument Completion, `@` File Mentions & `Tab` Paths | Medium | `03-interactive-conversation-and-editor` | `kitty-pty` | `/` slash, arg completion, `@` workspace mentions, explicit `Tab` paths |
| `STORY-017` | `TMP-03-4` | Live Streaming Turn Interaction: Steering, Follow-Up Queue, Dequeue, Mid-Turn `/session` & `/name`, and `Esc` Abort | Long | `03-interactive-conversation-and-editor` | `kitty-pty` | Live mid-turn steering (`Enter`), follow-up (`Alt+Enter`), `Alt+Up`, `/session`/`/name`, `Esc` |
| `STORY-018` | `TMP-03-5` | Inline Shell Execution (`!` vs `!!`) & `Esc` Draft Clearing | Short | `03-interactive-conversation-and-editor` | `kitty-pty` | Inline shell `!` (in-context) vs `!!` (excluded) & `Esc` draft clear |
| `STORY-019` | `TMP-03-6` | Fullscreen Viewport Navigation, Transcript Search, Mouse Selection & Output/Thinking Toggles | Long | `03-interactive-conversation-and-editor` | `kitty-pty` | Fullscreen scroll, `Ctrl+Shift+F` search, mouse selection, `Ctrl+O`, `Ctrl+T` |
| `STORY-020` | `TMP-03-7` | Built-In Help, Hotkeys, `/debug`, Custom `keybindings.json` + `/reload` & Unknown Command Handling | Medium | `03-interactive-conversation-and-editor` | `kitty-pty` | `/help`, `/?`, `/hotkeys`, `/debug`, `keybindings.json` + `/reload`, unknown `/cmd` |
| `STORY-021` | `TMP-04-1` | Named Persistent Session Lifecycle, Live Stats, Reset & In-Memory Mode | Short | `04-sessions-branching-and-export` | `kitty-pty` | `--session-dir`/`--session-id`/`-n`/`-c`/`--session`/`--no-session`, `/new`, `/clear` |
| `STORY-022` | `TMP-04-2` | Searching, Organizing, Pruning & Resuming Sessions in the `/resume` (`-r`) Picker | Long | `04-sessions-branching-and-export` | `kitty-pty` | `-r` & `/resume` Session Picker (scope, sort, regex, rename, delete, missing cwd) |
| `STORY-023` | `TMP-04-3` | Branching, Labeling, Filtering & Summarizing Handoffs in the `/tree` Browser | Long | `04-sessions-branching-and-export` | `kitty-pty` | `/tree` & double-`Esc` (filters, folding, labels, timestamps, branch summary) |
| `STORY-024` | `TMP-04-4` | Spawning Parallel Experiments with `/fork`, `/clone` & CLI `--fork` | Medium | `04-sessions-branching-and-export` | `kitty-pty` | `/fork`, `/clone`, CLI `--fork`, empty-session & flag conflict guards |
| `STORY-025` | `TMP-04-5` | Manual Context Compaction with Custom Instructions (`/compact`) | Short | `04-sessions-branching-and-export` | `kitty-pty` | `/compact` with custom instructions, token/cost notices & auto-compaction |
| `STORY-026` | `TMP-04-6` | Exporting, Importing & Sharing Sessions (`/export`, `--export`, `/import`, `/share`) | Medium | `04-sessions-branching-and-export` | `kitty-pty` | `/export` (`.html`/`.jsonl`), CLI `--export`, `/import`, `/share` (Radius/Gist) |
| `STORY-027` | `TMP-05-1` | Filtering, Cycling, and Persisting Core Preferences in `/settings` Across Restarts | Medium | `05-settings-trust-and-configuration` | `kitty-pty` | `/settings` search, cycling & persistence (`editorPaddingX`, `quietStartup`, `doubleEscapeAction`, `hideThinkingBlock`) |
| `STORY-028` | `TMP-05-2` | Navigating `/settings` Submenus: Warnings, Per-Model Thinking Batch Editor, and Live Theme Preview | Long | `05-settings-trust-and-configuration` | `kitty-pty` | `/settings` submenus: Warnings, 2-step Per-Model Thinking, live Theme picker |
| `STORY-029` | `TMP-05-3` | Project Trust Lifecycle: Startup Prompt, `/trust`, CLI Overrides, and Untrusted `-l` Gating | Long | `05-settings-trust-and-configuration` | `kitty-pty` | Project trust prompt, `/trust`, ancestor inheritance, `-a`/`-na`, untrusted `-l` gating |
| `STORY-030` | `TMP-05-4` | Environment Variable Isolation & Precedence (`TYPO_AGENT_DIR`, `TYPO_SESSION_DIR`, `TYPO_OFFLINE`) | Short | `05-settings-trust-and-configuration` | `kitty-pty` | `TYPO_AGENT_DIR`/`TYPO_SESSION_DIR`/`TYPO_OFFLINE` precedence & `PI_*` fallback |
| `STORY-031` | `TMP-05-5` | Corrupt Config & Legacy Migration Resilience (`settings.json`, `models.json`, `auth.json`) | Medium | `05-settings-trust-and-configuration` | `kitty-pty` | Corrupt `settings.json`/`models.json`/`auth.json` resilience & legacy Pi migration |
| `STORY-032` | `TMP-06-1` | Execute Built-in Coding Tools and Toggle Output Expansion (`Ctrl+O`) | Medium | `06-tools-mcp-and-codemode` | `kitty-pty` | Built-in coding tools (`ls`/`find`/`grep`/`read`/`edit`/`write`/`bash`) & `Ctrl+O` |
| `STORY-033` | `TMP-06-2` | Restrict Model Tool Visibility with CLI Filtering Flags (`-t`, `-xt`, `-nt`, `-nbt`) | Short | `06-tools-mcp-and-codemode` | `cli` | CLI tool filtering flags (`-t`, `-xt`, `-nt`, `-nbt`) & `toolsAdded` JSONL |
| `STORY-034` | `TMP-06-3` | Manage Stdio & Streamable HTTP MCP Servers via `typo mcp` CLI | Long | `06-tools-mcp-and-codemode` | `cli` | `typo mcp` CLI (`add` stdio/HTTP, `list --json`, `remove`, `logout`, flag validation) |
| `STORY-035` | `TMP-06-4` | Manage Live MCP Servers, Exposure Modes & Reconnect in the Interactive `/mcp` Picker | Medium | `06-tools-mcp-and-codemode` | `kitty-pty` | Interactive `/mcp` manager (Tools, Enable/Disable, 4 exposure modes, Reconnect) |
| `STORY-036` | `TMP-06-5` | Discover Deferred Tools via `tool_search` and Orchestrate Multi-Tool Workflows in Code Mode | Long | `06-tools-mcp-and-codemode` | `kitty-pty` | `builtin:tool-search` BM25 discovery, MCP resources & QuickJS/WASI `codemode` |
| `STORY-037` | `TMP-07-1` | Install, inspect, update-validate, and remove a local package via CLI | Medium | `07-packages-extensions-skills-and-prompts` | `cli` | `typo install`, `typo list`, `typo update` validation, `typo remove`/`uninstall` |
| `STORY-038` | `TMP-07-2` | Toggle global and project-local resources in the `typo config` TUI | Medium | `07-packages-extensions-skills-and-prompts` | `kitty-pty` | `typo config` TUI (Global `[x]`/`[ ]`, `Tab` Local inherit/`[+]`/`[-]`, filter) |
| `STORY-039` | `TMP-07-3` | Load, suppress, and invoke skills and prompt templates with conflict diagnostics | Long | `07-packages-extensions-skills-and-prompts` | `kitty-pty` | `--skill`/`--prompt-template`, `-ns`/`-np`, `/skill:*`, `/<template>`, conflict diagnostics |
| `STORY-040` | `TMP-07-4` | Inspect and override project context files and system prompts | Short | `07-packages-extensions-skills-and-prompts` | `kitty-pty` | `AGENTS.md`/`CLAUDE.md` discovery, `-nc`, `--system-prompt`, `--append-system-prompt` |
| `STORY-041` | `TMP-07-5` | Run a JS/TS extension with custom slash command, custom UI, and reserved-key handling | Long | `07-packages-extensions-skills-and-prompts` | `kitty-pty` | JS/TS extension (`-e`/`-ne`), custom slash cmd, custom UI, reserved-key conflicts |
| `STORY-042` | `TMP-07-6` | Review release notes with `/changelog` and file a `/bug` report with offline zip fallback | Medium | `07-packages-extensions-skills-and-prompts` | `kitty-pty` | Startup changelog banner, `/changelog`, `/bug` wizard & offline zip fallback |
| `STORY-043` | `TMP-08-1` | Print Mode Piping, `@file` Attachments & Multi-Message Turns | Medium | `08-headless-cli-json-rpc-and-sdk` | `cli` | `-p`/`--print`, piped stdin, `@file` attachments, multi-turn & non-TTY auto-print |
| `STORY-044` | `TMP-08-2` | Structured NDJSON Event Stream Lifecycle (`--mode json`) | Medium | `08-headless-cli-json-rpc-and-sdk` | `cli` | `--mode json` NDJSON lifecycle (`session`, `message_update`, `tool_execution_*`, `agent_settled`) |
| `STORY-045` | `TMP-08-3` | Duplex JSONL RPC Worker Lifecycle, Concurrency & Session Control (`--mode rpc`) | Long | `08-headless-cli-json-rpc-and-sdk` | `cli` | `--mode rpc` duplex JSONL (`get_state`, `prompt`, `steer`, `follow_up`, `abort`, `bash`, `export_html`, `new_session`) |
| `STORY-046` | `TMP-08-4` | Headless CLI Utility Flags, Argument Parsing & Offline Sandbox Execution | Short | `08-headless-cli-json-rpc-and-sdk` | `cli` | `-h`/`--help`, `-v`/`--version`, `--` sentinel, bad-flag errors, `--offline` sandbox |
| `STORY-047` | `TMP-08-5` | Embeddable In-Process Rust SDK (`AgentBuilder`, `CustomTool` & `StreamEvent`) | Long | `08-headless-cli-json-rpc-and-sdk` | `sdk` | In-process Rust SDK (`AgentBuilder`, `.custom_provider()`, `CustomTool`, `StreamEvent`) |
| `STORY-048` | `TMP-09-1` | Kitty Keyboard Protocol End-to-End Across Onboarding, Pickers, and Editor | Long | `09-terminal-compatibility-and-edge-cases` | `kitty-pty` | Kitty keyboard protocol flags `7` (`:1`/`:2`/`:3`, NumLock `129`) across TUI |
| `STORY-049` | `TMP-09-2` | Standard VT100 / xterm `modifyOtherKeys` Fallback Inside a Real `tmux` Session | Medium | `09-terminal-compatibility-and-edge-cases` | `tmux` | Real `tmux` VT100 / xterm `modifyOtherKeys` fallback & button-only mouse tracking |
| `STORY-050` | `TMP-09-3` | Narrow Terminal & Live `SIGWINCH` Resize Stress Test (`48x20` → `80x24` → `120x36` → `38x16`) | Long | `09-terminal-compatibility-and-edge-cases` | `kitty-pty` | Narrow terminal & live `SIGWINCH` resize stress (`48x20` → `80x24` → `120x36` → `38x16`) |
| `STORY-051` | `TMP-09-4` | Signal Handling & Clean Terminal Teardown (`SIGTERM`, `SIGHUP`, Double `Ctrl+C`, Empty `Ctrl+D`) | Medium | `09-terminal-compatibility-and-edge-cases` | `kitty-pty` | `SIGTERM`, `SIGHUP`, double-`Ctrl+C`, empty `Ctrl+D` & clean termios teardown |
| `STORY-052` | `TMP-09-5` | Zero-Config Recovery, Dead-End Prevention & Offline Mode Constraints | Long | `09-terminal-compatibility-and-edge-cases` | `kitty-pty` | Zero-config recovery, unknown `/foo`, `/model` fallback, zero-mutation `Esc`, `--offline` |
| `STORY-053` | `TMP-09-6` | Cross-Platform Key Labels, Negotiation Fragment Timeouts & Non-TTY Degradation | Short | `09-terminal-compatibility-and-edge-cases` | `kitty-pty` | macOS `Option` / WSL `Alt+V` labels, `150ms` fragment timeout, `COLUMNS`/`LINES`, non-TTY |
| `STORY-054` | `TMP-10-1` | Ask-Mode Approval Dialog for a Shell Command | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `Allow once`/`Allow all bash commands until you exit`/`Deny`, preview, `--permission-mode` |
| `STORY-055` | `TMP-10-2` | Approving a File Write With a Content Preview | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `Allow write to <path>?`, first-lines preview, write card |
| `STORY-056` | `TMP-10-3` | Credential Floor: Secrets Blocked in Every Permission Mode | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `auth.json`/`secrets.json`/`typo secret get` refusals in `unrestricted` |
| `STORY-057` | `TMP-10-4` | `/permissions`: Inspect, Switch and Reload the Mode | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/permissions [status|reload|mode]` |
| `STORY-058` | `TMP-10-5` | Approval Dialog on a Short Terminal Starts on "Deny" | Short | `10-changes-since-2026-11-28` | `tmux` | cut preview, `cutDefault`, 14-row pane |
| `STORY-059` | `TMP-10-6` | `/resume` Rows Show Message Count, Folder and Age | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/resume` row metadata, `›` marker, empty-state hints |
| `STORY-060` | `TMP-10-7` | `/tree` Filter Key, Footer Help and Correct Tool Labels | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `Ctrl+O` filter cycle, footer, tool-result labels |
| `STORY-061` | `TMP-10-8` | `/model` Provider-Tabbed Modal | Medium | `10-changes-since-2026-11-28` | `kitty-pty` | `/model` tabs, `←→`, `+ Add provider`, `Ctrl+S`, best-match tab switch |
| `STORY-062` | `TMP-10-9` | `/new` and `/clear` Share One Handler; Ask Mode Survives | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `New session started`, approvals after `/new` |
| `STORY-063` | `TMP-10-10` | Notices Survive Resize; Mid-Turn Command Output Waits for a Paragraph End | Medium | `10-changes-since-2026-11-28` | `tmux` | notice persistence, mid-turn `/session`, `/name` |
| `STORY-064` | `TMP-10-11` | Tool Card Wording and Collapsed Bash Output | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `● Bash` card, last-lines collapse, `Ctrl+O` |
| `STORY-065` | `TMP-10-12` | System Theme Fallback on Terminals That Do Not Report Colours | Short | `10-changes-since-2026-11-28` | `tmux` | `theme: system` fallback panels |
| `STORY-066` | `TMP-10-13` | Provider Unreachable: curl's Own Error and Retry | Short | `10-changes-since-2026-11-28` | `cli` | transport errors, proxy credential redaction |
| `STORY-067` | `TMP-10-14` | CLI Argument Hardening and Signal Exit Codes | Short | `10-changes-since-2026-11-28` | `cli` | non-UTF-8 arg, missing value, broken pipe, SIGINT 130 |
| `STORY-068` | `TMP-10-15` | Background Shells and the `/shells` Drawer | Medium | `10-changes-since-2026-11-28` | `kitty-pty` | `/shells [start|stop]`, live drawer |
| `STORY-069` | `TMP-10-16` | `/hooks` Lists Configured Hooks and Warnings | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/hooks`, `PreToolUse` block |
| `STORY-070` | `TMP-10-17` | Custom Status Line Under the Footer | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `statusLine` command, refresh, 3-line cap |
| `STORY-071` | `TMP-10-18` | `/todo`, `/goal` and `/loop` In-Session Task Tools | Medium | `10-changes-since-2026-11-28` | `kitty-pty` | `/todo`, `/goal [--max N]`, `/loop <interval> <prompt>` |
| `STORY-072` | `TMP-10-19` | `/agent` and `/mode` Persona Picker | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/agent`, `/mode`, `.pi/agents/*.md` |
| `STORY-073` | `TMP-10-20` | FreePi Mode: `/free`, `/usage` and Related Commands | Medium | `10-changes-since-2026-11-28` | `kitty-pty` | `/free`, `/usage`, `/copy-code`, FreePi command set (needs live account) |
| `STORY-074` | `TMP-10-21` | `/dream` Digest and Built-In `typo` Skill | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/dream`, `typo dream` |
| `STORY-075` | `TMP-10-22` | Long Flow: A Careful Coding Session With Ask Mode, `/tree` and `/resume` | Long | `10-changes-since-2026-11-28` | `kitty-pty` | ask-mode approvals + `/tree` labels/summary + `/name` + `/resume` |
| `STORY-076` | `TMP-10-23` | Long Flow: Guard-Railed Setup of a New Repo (Trust, Permissions, Hooks, Status Line, Shells) | Long | `10-changes-since-2026-11-28` | `kitty-pty` | trust prompt options, `/hooks`, `/permissions`, `/shells`, `/model`, `/goal` |
| `STORY-077` | `TMP-10-24` | Long Flow: Resume, Rename, Prune and Switch Sessions Across Folders | Long | `10-changes-since-2026-11-28` | `kitty-pty` | `/resume` scope/named/delete/rename/missing cwd + approvals after resume |
| `STORY-078` | `TMP-10-25` | Short Flow: Schedule, Inspect and Remove a Cron Job | Short | `10-changes-since-2026-11-28` | `cli` | see topic 10 |
| `STORY-079` | `TMP-10-26` | Short Flow: Create, Fire and Remove a Trigger | Short | `10-changes-since-2026-11-28` | `cli` | see topic 10 |
| `STORY-080` | `TMP-10-27` | Short Flow: Read Built-in Guide Topics | Short | `10-changes-since-2026-11-28` | `cli` | see topic 10 |
| `STORY-081` | `TMP-10-28` | Short Flow: Store, Use and Remove a Secret | Short | `10-changes-since-2026-11-28` | `cli` | see topic 10 |
| `STORY-082` | `TMP-10-29` | Short Flow: Inspect Peers, Tasks and Speed Mode | Short | `10-changes-since-2026-11-28` | `kitty-pty` | see topic 10 |
| `STORY-083` | `TMP-10-30` | Short Flow: Check for Updates Without Being Overwritten | Short | `10-changes-since-2026-11-28` | `kitty-pty` | see topic 10 |
| `STORY-084` | `TMP-10-31` | Footer Permission-Mode Badge | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `ask mode`/`auto mode`/`read-only mode` at start of footer stats line |
| `STORY-085` | `TMP-10-32` | `/permissions save` Keeps the Mode for Future Runs | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/permissions save`, project-setting and `--permission-mode` notes |
| `STORY-086` | `TMP-10-33` | Permission Mode Survives `/new`, `/clear`, `/resume`, `/fork`; Reload Honours `--permission-mode` | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `replace_session` mode carry-over, `/permissions reload` |
| `STORY-087` | `TMP-10-34` | `/tree` Marks the Active Path; `Ctrl+O` Keeps a Hidden Selection | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `• ` active-path marker, filter cycle selection |
| `STORY-088` | `TMP-10-35` | `/resume` Header Keeps `(k/N)` on Narrow Terminals | Short | `10-changes-since-2026-11-28` | `tmux` | `/resume` header at 40 columns |
| `STORY-089` | `TMP-10-36` | Hidden-Lines Shell Approval Starts on Deny; Dialogs Repaint After 150 ms | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `hidden_command` Deny default, `settle_due` repaint |
| `STORY-090` | `TMP-10-37` | `/goal --max N` Without an Objective; Goal and Todo Panel Header | Short | `10-changes-since-2026-11-28` | `kitty-pty` | `/goal --max 3` usage, `◆ Goal (…)` / `☑ Todos (…)` header |
| `STORY-091` | `TMP-10-38` | Shell Tools Find `typo` Through the End of PATH | Short | `10-changes-since-2026-11-28` | `cli` | typo's own folder appended to PATH |
| `STORY-092` | `TMP-10-39` | Long Flow: Tighten, Save and Carry a Permission Mode Through a Session Change | Long | `10-changes-since-2026-11-28` | `kitty-pty` | badge + save + `/new`/`/resume` carry-over + Deny-first dialog + `/goal` + `/tree` |
| `STORY-093` | `TMP-11-1` | Deny Tells the Model to Stop; a Retry Is Asked Again | Short | `11-changes-since-2026-12-05` | `kitty-pty` | approval Deny text, retry after Deny |
| `STORY-094` | `TMP-11-2` | Approval Hint Narrows From the Left; a Resize That Cuts the Preview Moves to Deny | Short | `11-changes-since-2026-12-05` | `tmux` | `approval_hint`, `cutDefault`, resize while open |
| `STORY-095` | `TMP-11-3` | Edit Approval Reads as `- old` / `+ new`; Multi-Edit Is Numbered | Medium | `11-changes-since-2026-12-05` | `kitty-pty` | `edit k of N`, empty `newText`, Deny-first on hidden lines |
| `STORY-096` | `TMP-11-4` | `/permissions` Manual and Argument Completions | Short | `11-changes-since-2026-12-05` | `kitty-pty` | `PERMISSION_ARGS`, `mode_manual` |
| `STORY-097` | `TMP-11-5` | Read-Only Mode Block Text | Short | `11-changes-since-2026-12-05` | `kitty-pty` | read-only block message |
| `STORY-098` | `TMP-11-6` | `/resume` in Pi's Layout: Header, Narrow Drops, Delete and Rename | Medium | `11-changes-since-2026-12-05` | `kitty-pty` | `resume_header`, delete confirm on resize, rename input |
| `STORY-099` | `TMP-11-7` | `/fork` in Pi's Layout | Short | `11-changes-since-2026-12-05` | `kitty-pty` | `select_fork` |
| `STORY-100` | `TMP-11-8` | `/tree` Role Colours, Labels and the Label Input | Medium | `11-changes-since-2026-12-05` | `kitty-pty` | `paint_tree_row`, `Shift+L`, `line_input` paste |
| `STORY-101` | `TMP-11-9` | `◆ Goal:` Line Live, in `/resume`, `/fork` and `/tree`; Look-Alike Text | Short | `11-changes-since-2026-12-05` | `kitty-pty` | `goal_objective`, `goal_label`, `goal_label_flat` |
| `STORY-102` | `TMP-11-10` | Narrow-Terminal Dialogs: `/theme`, `/shells`, `/help`, `/hotkeys`, `/tasks`, `/model` | Medium | `11-changes-since-2026-12-05` | `tmux` | `fit_hint`, `title_with_count`, 30x10 |
| `STORY-103` | `TMP-11-11` | Onboarding Colour Chips, Compact Layout and `NO_COLOR` | Short | `11-changes-since-2026-12-05` | `tmux` | `swatch`, `NO_COLOR`, `TERM=dumb` |
| `STORY-104` | `TMP-11-12` | System Theme Without an OSC 11 Reply, and Colour-Blind Mode | Medium | `11-changes-since-2026-12-05` | `tmux` | `terminal_theme_vars`, `colorBlindFriendly` |
| `STORY-105` | `TMP-11-13` | Trust Prompt Flags Settings That Run Code | Short | `11-changes-since-2026-12-05` | `kitty-pty` | `RUNS_CODE` |
| `STORY-106` | `TMP-11-14` | Long Flow: A Careful Session From Onboarding Colour to a Labelled, Forked Branch | Long | `11-changes-since-2026-12-05` | `kitty-pty` | colour, ask mode, goal, deny, `/tree` label, `/fork`, `/resume` |

---

## 3. Coverage Matrix

Every feature inventoried in `docs/ux-paths/discovery.md` is mapped below to its verifying `STORY-NNN` IDs. Items marked **Partial** or **Gap** are cross-referenced in Section 6 (Gaps & Platform Caveats).

### 3.1 Top-Level CLI Flags & Execution Modes (`src/lib.rs`, `src/help.txt`)

| Feature / Flag | Coverage Status | Verifying Stories |
|---|---|---|
| `-p`, `--print [message]` (incl. `---` handling) | Full | `STORY-013`, `STORY-033`, `STORY-040`, `STORY-043`, `STORY-046` |
| `--mode text \| json \| rpc` (+ invalid/missing error) | Full | `STORY-033`, `STORY-043`, `STORY-044`, `STORY-045`, `STORY-046` |
| `--tui-mode regular \| fullscreen` (+ invalid/missing error) | Full | `STORY-006`, `STORY-046`, `STORY-049` |
| `--verbose` (overrides `quietStartup`) | Full | `STORY-005`, `STORY-027`, `STORY-039`, `STORY-040`, `STORY-041` |
| `--offline` (`TYPO_OFFLINE` / `PI_OFFLINE` propagation) | Full | `STORY-005`, `STORY-007`, `STORY-030`, `STORY-042`, `STORY-046`, `STORY-052` |
| `-h`, `--help` (+ extension CLI flags) | Full | `STORY-041`, `STORY-046` |
| `-v`, `--version` | Full | `STORY-046` |
| `--provider`, `--model`, `--api-key` | Full | `STORY-013`, `STORY-043` |
| `--models PATTERNS` (scoped cycling) | Full | `STORY-011`, `STORY-013` |
| `--list-models [QUERY]` | Full | `STORY-013` |
| `--thinking LEVEL` (+ invalid-value warning) | Full | `STORY-013`, `STORY-044`, `STORY-046` |
| `-c`, `--continue` | Full | `STORY-021`, `STORY-042`, `STORY-043` |
| `-r`, `--resume` | Full | `STORY-022`, `STORY-042` |
| `--session PATH\|ID` (incl. cross-project fork prompt) | Full | `STORY-019`, `STORY-021`, `STORY-033` |
| `--session-id ID` (+ conflict & duplicate guards) | Full | `STORY-021` |
| `--session-dir DIR` (+ precedence over env/settings) | Full | `STORY-021`, `STORY-030`, `STORY-044` |
| `--fork PATH\|ID` (+ conflict guards) | Full | `STORY-024` |
| `-n`, `--name NAME` (+ empty-value error) | Full | `STORY-021`, `STORY-046`, `STORY-050` |
| `--no-session` (in-memory) | Full | `STORY-014`, `STORY-021`, `STORY-030`, `STORY-043`, `STORY-044` |
| `--export FILE [OUTPUT]` | Full | `STORY-005`, `STORY-026` |
| `--use-theme NAME` (+ missing-value error) | Full | `STORY-005`, `STORY-026`, `STORY-046` |
| `-t`/`--tools`, `-xt`/`--exclude-tools`, `-nt`/`--no-tools`, `-nbt`/`--no-builtin-tools` | Full | `STORY-032`, `STORY-033`, `STORY-039` |
| `--system-prompt`, `--append-system-prompt` (repeatable), `-nc`/`--no-context-files` | Full | `STORY-040` |
| `-e`/`--extension`, `-ne`/`--no-extensions` | Full | `STORY-041`, `STORY-043` |
| `--skill`, `-ns`/`--no-skills`, `--prompt-template`, `-np`/`--no-prompt-templates` | Full | `STORY-039` |
| `--theme`, `--no-themes` | Full | `STORY-005` |
| `-a`/`--approve`, `-na`/`--no-approve` | Full | `STORY-029`, `STORY-037`, `STORY-038` |
| `--` option sentinel, unknown `-x` rejection, unknown `--flag` extension passthrough | Full | `STORY-041`, `STORY-046` |
| Piped `stdin`, `@file` text/image attachments, non-TTY auto-print, RPC `@file` rejection | Full | `STORY-043`, `STORY-044`, `STORY-045`, `STORY-053` |

### 3.2 Standalone CLI Subcommands

| Subcommand | Coverage Status | Verifying Stories |
|---|---|---|
| `typo auth print-api-key` | Full | `STORY-013` |
| `typo auth print-bearer-token [--min-expiry]` | Full | `STORY-013` |
| `typo auth check [--json] [--credentials] [--no-refresh]` (exit `0`/`1`/`2`) | Full | `STORY-013`, `STORY-031` |
| `typo mcp add` (stdio & Streamable HTTP, flag validation, `-l` trust warning) | Full | `STORY-029`, `STORY-034` |
| `typo mcp remove [-l]` (cross-scope hint) | Full | `STORY-034` |
| `typo mcp list [--json]` (concurrent probe & errors) | Full | `STORY-034` |
| `typo mcp login [--timeout]` / `typo mcp logout` | Partial (OAuth browser caveat) | `STORY-034` *(live IdP browser login noted in §6.3)* |
| `typo config [-l] [-a \| -na]` (Resource Config TUI) | Full | `STORY-029`, `STORY-036`, `STORY-038` |
| `typo install <source> [-l]` | Partial (remote npm/git caveat) | `STORY-029`, `STORY-037` *(local package full; remote registry in §6.1)* |
| `typo remove` / `typo uninstall <source> [-l]` | Full | `STORY-029`, `STORY-037` |
| `typo list` | Full | `STORY-037` |
| `typo update` (`--self`, `--extensions`, `--models`, `--all`, `--extension`, `--force`) | Partial (live network caveat) | `STORY-029`, `STORY-037` *(flag validation & offline local full; live self/models in §6.1)* |

### 3.3 Interactive TUI Slash Commands & Inline Prefixes

| Command / Prefix | Aliases | Coverage Status | Verifying Stories |
|---|---|---|---|
| `/provider` | `/setup` | Full | `STORY-007`, `STORY-008`, `STORY-009`, `STORY-010`, `STORY-048`, `STORY-052` |
| `/login` | — | Partial (live OAuth IdP caveat) | `STORY-012`, `STORY-016`, `STORY-052` |
| `/logout` | — | Full | `STORY-012`, `STORY-052` |
| `/model` (incl. `/model add`, empty fallback) | — | Full | `STORY-009`, `STORY-010`, `STORY-016`, `STORY-048`, `STORY-050`, `STORY-052` |
| `/scoped-models` | — | Full | `STORY-011` |
| `/thinking` | — | Full | `STORY-011`, `STORY-016` |
| `/theme` | — | Full | `STORY-004`, `STORY-005`, `STORY-016`, `STORY-028`, `STORY-048`, `STORY-049`, `STORY-050`, `STORY-052` |
| `/settings` | — | Full (see §6.1 for long-tail knobs) | `STORY-006`, `STORY-027`, `STORY-028`, `STORY-048`, `STORY-049`, `STORY-050`, `STORY-052` |
| `/help` | `/?` | Full | `STORY-020`, `STORY-041` |
| `/hotkeys` | — | Full | `STORY-020`, `STORY-041`, `STORY-053` |
| `/new` | `/clear` | Full | `STORY-021`, `STORY-041` |
| `/resume` | — | Full | `STORY-022` |
| `/tree` | — | Full | `STORY-023`, `STORY-052` |
| `/fork` | — | Full | `STORY-024`, `STORY-027`, `STORY-052` |
| `/clone` | — | Full | `STORY-024`, `STORY-052` |
| `/session` (incl. mid-turn immediate) | — | Full | `STORY-017`, `STORY-021`, `STORY-030` |
| `/name` (incl. mid-turn immediate) | — | Full | `STORY-006`, `STORY-017`, `STORY-021` |
| `/compact` | — | Full | `STORY-025` |
| `/export` (`.html` & `.jsonl`) | — | Full | `STORY-026` |
| `/import` | — | Full | `STORY-026` |
| `/share` (Radius & secret GitHub Gist) | — | Partial (live Gist/Radius caveat) | `STORY-026` |
| `/copy` | — | Full | `STORY-014`, `STORY-052` |
| `/reload` | — | Full | `STORY-020`, `STORY-031`, `STORY-039`, `STORY-040`, `STORY-041` |
| `/trust` | — | Full | `STORY-029`, `STORY-052` |
| `/bug` | — | Partial (live upload caveat) | `STORY-030`, `STORY-042`, `STORY-052` |
| `/changelog` | — | Full | `STORY-042` |
| `/quit` | `/exit`, `/q` | Full | `STORY-014`, `STORY-017`, `STORY-027`, `STORY-048`, `STORY-049`, `STORY-052` |
| `/debug` (hidden from autocomplete) | — | Full | `STORY-016`, `STORY-020` |
| `/mcp` (`login`, `logout`, `reconnect`) | — | Partial (live OAuth caveat) | `STORY-035` |
| `/llama` (`llama.cpp` model manager) | — | **Gap (Partial)** | `STORY-012` (`/login llama.cpp`), `STORY-038` (`builtin:llama.cpp`) — **no dedicated `/llama` picker story; see §6.1** |
| `/<template>` & `/skill:<name>` | — | Full | `STORY-017`, `STORY-039` |
| `/<ext-cmd>` (incl. concurrent mid-turn) | — | Full | `STORY-017`, `STORY-041` |
| `!<cmd>` & `!!<cmd>` (inline shell) | — | Full | `STORY-018`, `STORY-030` |

### 3.4 Interactive Screens, Pickers & Overlays

| Screen / Picker / Overlay | Coverage Status | Verifying Stories |
|---|---|---|
| First-Run Color Mode Onboarding Picker | Full | `STORY-001`, `STORY-002`, `STORY-048`, `STORY-052` |
| Welcome Card (`>= 52` cols box vs `< 52` compact) & Startup Details | Full | `STORY-001`, `STORY-003`, `STORY-005`, `STORY-050`, `STORY-052` |
| Interactive Prompt Editor & 2-Line Footer | Full | `STORY-003`, `STORY-014`, `STORY-015`, `STORY-017`, `STORY-050` |
| Autocomplete Popup (`/`, slash args, `@` files, `Tab` paths) | Full | `STORY-016`, `STORY-039`, `STORY-041`, `STORY-049` |
| `/provider` Hub, API Key Prompt, 5-Step Custom Provider & 4-Step Add Model Wizards | Full | `STORY-007`, `STORY-008`, `STORY-009`, `STORY-048`, `STORY-052` |
| `/model` Fuzzy Model Selector (`Tab` scoped/all, `Ctrl+S` default) | Full | `STORY-010`, `STORY-048`, `STORY-050` |
| `/theme` Live-Preview Picker & Automatic Light/Dark Submenu | Full | `STORY-004`, `STORY-028`, `STORY-048`, `STORY-050`, `STORY-052` |
| `/settings` Menu + Warnings & 2-Step Per-Model Thinking Submenus | Full | `STORY-006`, `STORY-027`, `STORY-028`, `STORY-048`, `STORY-050` |
| `/login` Method/Provider Pickers + Cloud Auth Flows & `/logout` Picker | Partial (live IdP caveat) | `STORY-012`, `STORY-052` |
| `/resume` (`-r`) Session Picker + Rename & Delete Confirmations | Full | `STORY-022` |
| `/tree` Session Tree Browser + Label Dialog & Summarize Branch Chooser | Full | `STORY-023` |
| `/fork` Message Picker | Full | `STORY-024` |
| `/scoped-models` Model Configuration TUI | Full | `STORY-011` |
| Project Trust Prompt, Missing Session `cwd` Dialog & `/import` Confirmation | Full | `STORY-022`, `STORY-026`, `STORY-029` |
| Fullscreen Transcript Search Overlay (`Ctrl+Shift+F`) | Full | `STORY-019` |
| `/bug` Wizard, `/mcp` Manager, `typo config` TUI & Extension Custom UI Overlays | Full | `STORY-035`, `STORY-038`, `STORY-041`, `STORY-042` |
| `/llama` Server Models Manager | **Gap** | See §6.1 (requires live `llama-server` / mock llama endpoints) |

### 3.5 Keyboard Protocols, Themes, Persistence & Platform Surface

| Surface Area | Coverage Status | Verifying Stories |
|---|---|---|
| Kitty Keyboard Protocol (`\x1b[>7u`, `:1`/`:2`/`:3`, NumLock `129`, `\x1b[<u`) | Full | `STORY-001`, `STORY-048`, `STORY-051` |
| xterm `modifyOtherKeys` (`\x1b[>4;2m`) & VT100/SS3/rxvt Fallback | Full | `STORY-049` |
| Multiplexer Compatibility (`tmux`/`screen`/`zellij` button-only SGR mouse) | Full | `STORY-006`, `STORY-049` |
| Narrow Thresholds (`< 52`, `<= 40`), `SIGWINCH` Resize & `COLUMNS`/`LINES` | Full | `STORY-003`, `STORY-050`, `STORY-053` |
| Signals & Teardown (`SIGTERM`, `SIGHUP`, `SIGTSTP`/`Ctrl+Z`, double-`Ctrl+C`, `Ctrl+D`) | Full | `STORY-014`, `STORY-043`, `STORY-051` |
| Curated Canvas Themes (`obsidian`, `ember`, `nord`, `paper`), `system`/`dark`/`light`, Custom `.json`, Automatic Pair | Full | `STORY-001`, `STORY-002`, `STORY-004`, `STORY-005`, `STORY-028` |
| Keybindings (`keybindings.json`, legacy migration, reserved vs non-reserved conflicts, `Ctrl+G`, `Ctrl+V`/`Alt+V`) | Partial (live clipboard image caveat) | `STORY-015`, `STORY-020`, `STORY-041`, `STORY-053` |
| Config Resilience & Legacy Migration (`settings.json`, `models.json`, `auth.json`, `hooks/`/`tools/`/`commands/`) | Full | `STORY-002`, `STORY-031`, `STORY-052` |
| Environment Variable Precedence (`TYPO_*` vs `PI_*`, `httpProxy`, child env vars) | Full | `STORY-002`, `STORY-030`, `STORY-046` |

### 3.6 Built-in Tools, MCP, Code Mode, Extensions, RPC & Rust SDK

| Surface Area | Coverage Status | Verifying Stories |
|---|---|---|
| Built-in Tools (`read`, `write`, `edit`, `bash`, `grep`, `find`, `ls`; Windows `powershell`) | Partial (Windows `powershell` caveat) | `STORY-032`, `STORY-033`, `STORY-043` |
| MCP Transports (Stdio & Streamable HTTP), 4 Exposure Modes, MCP Resources | Full | `STORY-034`, `STORY-035`, `STORY-036` |
| `builtin:tool-search` (BM25 dynamic loading) & `builtin:codemode` (QuickJS/WASI, `store`/`load`) | Full | `STORY-036` |
| Built-in Extension Toggles (`builtin:codemode`, `builtin:llama.cpp`, `builtin:mcp`, `builtin:tool-search`) | Full | `STORY-036`, `STORY-038` |
| JS/TS Extension Host (commands, tools, shortcuts, custom UI, hooks, CLI flags) | Full | `STORY-017`, `STORY-021`, `STORY-023`, `STORY-024`, `STORY-041` |
| Skills (`SKILL.md`, conflicts), Prompt Templates (`$1`, `${2:-def}`, `${@:3}`), Context (`AGENTS.md`/`CLAUDE.md`) | Full | `STORY-039`, `STORY-040` |
| Duplex JSONL RPC Protocol (`--mode rpc` — state, prompt, steer, follow_up, abort, bash, export, reset, errors) | Full | `STORY-045` |
| Embeddable Rust SDK (`AgentBuilder`, `AgentSession`, `CustomTool`, `StreamEvent`, `PromptResponse`, zero-Node) | Full | `STORY-047` |

### 3.7 Changes Since 2026-11-28 (`STORY-054`–`STORY-106`)

| Surface | Coverage Status | Verifying Stories |
|---|---|---|
| Ask-mode approval dialog (question, preview, 3 options, short-terminal cut default, control-character escaping) | Full (code-read, unwalked) | `STORY-054`, `STORY-055`, `STORY-058`, `STORY-075` |
| Credential floor (`auth.json`, `secrets.json`, `typo secret get`, recursive shell on agent folder) | Full (code-read, unwalked) | `STORY-056`, `STORY-075` |
| `/permissions` (status, reload, save, four modes), `--permission-mode`, mode carry-over across `/new`/`/clear`/`/resume`/`/fork` | Partial (`auto` classifier unverified) | `STORY-054`, `STORY-057`, `STORY-076`, `STORY-085`, `STORY-086`, `STORY-092` |
| Footer permission-mode badge (`ask mode`, `auto mode`, `read-only mode`) | Full (code-read, unwalked) | `STORY-084`, `STORY-092` |
| `/resume` row metadata, empty states, in-place delete, narrow-terminal `(k/N)` header | Full | `STORY-059`, `STORY-075`, `STORY-077`, `STORY-088`, `STORY-092` |
| `/tree` filter key (`Ctrl+O`), footer, tool-call labels, `• ` active-path marker, hidden-selection memory | Full | `STORY-060`, `STORY-075`, `STORY-087`, `STORY-092` |
| `/model` provider tabs, `+ Add provider`, FreePi tab | Partial (FreePi tab/consent need live account) | `STORY-061`, `STORY-076` |
| `/new` = `/clear` notice; approvals after session switch | Full | `STORY-062`, `STORY-077` |
| Notices surviving resize; mid-turn command output; `/session` styling | Full | `STORY-063`, `STORY-075` |
| Tool card wording (`● Bash`), collapsed output tail, write preview | Full | `STORY-055`, `STORY-064`, `STORY-075` |
| System-theme fallback panels | Partial (needs a terminal that does not report colours; visual check) | `STORY-065` |
| curl transport errors and retry | Partial (retry count unverified) | `STORY-066` |
| CLI hardening and signal exit codes | Full | `STORY-067` |
| `/shells` background shells | Full | `STORY-068`, `STORY-076` |
| Config hooks and `/hooks` | Partial (only `PreToolUse` walked) | `STORY-069`, `STORY-076` |
| `statusLine` | Full | `STORY-070`, `STORY-076` |
| `/todo`, `/goal`, `/loop`, `/goal --max` usage error, goal/todo panel header | Full | `STORY-071`, `STORY-076`, `STORY-090`, `STORY-092` |
| Shell-command approval with hidden lines starts on Deny; dialog repaint after 150 ms | Full (code-read, unwalked) | `STORY-089`, `STORY-092` |
| Shell tools append typo's own folder to `PATH` | Partial (Windows unverified) | `STORY-091`, `STORY-092` |
| `/agent`, `/mode` | Partial (direct `/agent <name>` unverified) | `STORY-072` |
| FreePi commands (`/free`, `/usage`, `/copy-code`, …) | Partial (live account) | `STORY-061`, `STORY-073` |
| `/dream`, `typo dream` | Partial | `STORY-074` |
| Project trust prompt (new option labels, risk summary) | Partial (see stale note on `STORY-029`) | `STORY-076` |
| Approval Deny text to the model, narrowing `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` hint, resize moves to Deny | Full (code-read, unwalked) | `STORY-093`, `STORY-094`, `STORY-106` |
| Edit approval as `- old`/`+ new`, `edit k of N` numbering, empty `newText` | Full (code-read, unwalked) | `STORY-095`, `STORY-106` |
| `/permissions` manual, argument completions, read-only block text | Full (code-read, unwalked) | `STORY-096`, `STORY-097`, `STORY-106` |
| `/resume` header (`◉`/`○`, `Name:`, `Sort:`), delete confirmation on resize, rename input | Full (code-read, unwalked) | `STORY-098`, `STORY-106` |
| `/fork` Pi layout; `/tree` role colours, `[label]`, label input with paste | Full (code-read, unwalked) | `STORY-099`, `STORY-100`, `STORY-106` |
| `◆ Goal:` line (live, `/resume`, `/fork`, `/tree`), look-alike text | Full (code-read, unwalked) | `STORY-101`, `STORY-106` |
| Narrow dialogs (`fit_hint`, `title_with_count`, `/theme` and `/shells` at 30x10, `/help` stacked, `/hotkeys` notice, empty `/tasks` notice, `/model` resize) | Partial (`/model` 30x10 frame and `/shells` list view unverified) | `STORY-102`, `STORY-106` |
| Onboarding colour chips, `NO_COLOR`, `TERM=dumb`, `c` colour-blind key | Full (code-read, unwalked) | `STORY-103`, `STORY-104`, `STORY-106` |
| System theme without an OSC 11 reply; colour-blind mode | Partial (panel backgrounds unverified) | `STORY-104` |
| Trust prompt flags code-running settings (`RUNS_CODE`) | Full (code-read, unwalked) | `STORY-105`, `STORY-106` |

---

## 4. Dependency Graph

```mermaid
flowchart LR
    subgraph Term["Cross-Cutting Terminal & Recovery"]
        T1["Kitty / tmux / VT100 Protocols (STORY-048, STORY-049)"]
        T2["Resize, Signals & Degradation (STORY-050, STORY-051, STORY-053)"]
        T3["Zero-Config Recovery & Offline (STORY-052)"]
    end

    subgraph Onboard["1. First-Run & Appearance"]
        O1["Onboarding Picker & Bypass (STORY-001, STORY-002)"]
        O2["Welcome Card, Themes & TUI Mode (STORY-003..STORY-006)"]
    end

    subgraph Auth["2. Providers, Auth & Models"]
        A1["API Key / Custom Provider / OAuth (STORY-007, STORY-008, STORY-012)"]
        A2["Add Model, Fuzzy Select, Scope & Thinking (STORY-009..STORY-011)"]
        A3["Headless CLI Models & typo auth (STORY-013)"]
    end

    subgraph Chat["3. Interactive Conversation"]
        C1["Core Turn, Editor, Paste & Autocomplete (STORY-014..STORY-016)"]
        C2["Live Steering, Shell !/!! & Search (STORY-017..STORY-019)"]
        C3["Help, Hotkeys, Reload & Debug (STORY-020)"]
    end

    subgraph Sessions["4. Sessions, Branching & Export"]
        S1["Named Sessions, /new & /resume (STORY-021, STORY-022)"]
        S2["/tree, /fork, /clone & /compact (STORY-023..STORY-025)"]
        S3["/export, --export, /import & /share (STORY-026)"]
    end

    subgraph Config["5. Settings, Trust & Resilience"]
        G1["/settings & Submenus (STORY-027, STORY-028)"]
        G2["Project Trust, Env Vars & Corrupt Config (STORY-029..STORY-031)"]
    end

    subgraph ExtTools["6 & 7. Tools, MCP, Packages & Extensions"]
        E1["Built-in Tools & Filtering (STORY-032, STORY-033)"]
        E2["MCP Servers, tool_search & Code Mode (STORY-034..STORY-036)"]
        E3["Packages, typo config, Skills, Prompts & Extensions (STORY-037..STORY-041)"]
        E4["/changelog & /bug Wizard (STORY-042)"]
    end

    subgraph Headless["8. Headless & Embedded Surfaces"]
        H1["Print Mode, --mode json & CLI Flags (STORY-043, STORY-044, STORY-046)"]
        H2["Duplex --mode rpc Worker (STORY-045)"]
        H3["In-Process Rust SDK (STORY-047)"]
    end

    T1 --> O1
    O1 --> O2
    O2 --> A1
    T3 -.-> A1
    A1 --> A2
    A1 --> A3
    A2 --> C1
    C1 --> C2
    C1 --> C3
    C2 --> S1
    S1 --> S2
    S2 --> S3
    O2 --> G1
    G2 --> E2
    G2 --> E3
    C1 --> E1
    E1 --> E2
    C3 --> E3
    C1 --> E4
    A3 --> H1
    H1 --> H2
    A3 --> H3
    T2 -.-> C2
```

**Topic 11 dependencies:** `STORY-054` before `STORY-093`, `STORY-094`, `STORY-095`; `STORY-093` before `STORY-106`; `STORY-094` before `STORY-106`; `STORY-057` before `STORY-096`, `STORY-097`; `STORY-084` before `STORY-097`; `STORY-059` before `STORY-098`; `STORY-088` before `STORY-098`; `STORY-024` before `STORY-099`; `STORY-060` before `STORY-100`; `STORY-071` before `STORY-101`; `STORY-098`, `STORY-099`, `STORY-100` after `STORY-101` when the session holds a goal prompt; `STORY-001` before `STORY-103`; `STORY-065` before `STORY-104`; `STORY-103` before `STORY-104`; `STORY-029` before `STORY-105`; `STORY-093`–`STORY-105` before the long flow `STORY-106`.

**Topic 10 dependencies:** `STORY-054` before `STORY-055`, `STORY-058`, `STORY-075`; `STORY-057` before `STORY-062`; `STORY-059` before `STORY-077`; `STORY-060` before `STORY-075`; `STORY-054`–`STORY-064` before the long flows `STORY-075`–`STORY-077`; `STORY-084` before `STORY-085`, `STORY-086`; `STORY-057` before `STORY-085`; `STORY-086` before `STORY-092`; `STORY-084`–`STORY-091` before the long flow `STORY-092`; `STORY-060` before `STORY-087`; `STORY-059` before `STORY-088`; `STORY-058` before `STORY-089`; `STORY-071` before `STORY-090`.

---

## 5. Redundancy Candidates (for `/ux-walker` Flow-Economy Scrutiny)

The following overlapping UX entry points are intentional aliases, historical Pi-compat layers, or multi-modal shortcuts that `/ux-walker` should scrutinize for discoverability, behavioral consistency, and flow economy:

| # | Overlapping Entry Points | Stories | Overlap / Friction Analysis |
|---|---|---|---|
| 1 | **`/provider` vs `/setup` vs `/login` vs `/model add`** | `STORY-007`, `STORY-008`, `STORY-009`, `STORY-010`, `STORY-012` | Four commands converge on provider/model onboarding: `/setup` is a pure alias of `/provider`; `/provider <id>` delegates straight to `/login <id>`; `/provider oauth`/`login` duplicates `/login`; `/provider model` duplicates `/model add`; and `/model` on zero models auto-launches `/provider`. Worth auditing whether error hints consistently recommend one canonical command (currently Welcome Card says `/provider or /login`, empty `/model` says `/setup or /provider`, unknown `/foo` says `/provider`). |
| 2 | **`/quit` vs `/exit` vs `/q` vs empty `Ctrl+D` vs double-`Ctrl+C`** | `STORY-014`, `STORY-017`, `STORY-051` | Five distinct exit triggers (three slash aliases + two control chords). Confirm all three slash aliases behave identically mid-turn (immediate abort + shutdown) and `/help` doesn't clutter with redundant rows. |
| 3 | **`/new` vs `/clear`** | `STORY-021`, `STORY-041` | Nearly identical session-reset commands differing subtly in two ways: `/clear` yields if an extension overrides `/clear` (whereas `/new` stays built-in), and status messages differ (`"New session"` vs `"Started new session"`). **Update 2026-12-05:** both now print `New session started` through one shared handler (`src/interactive.rs:1910-1948`); only the extension-override difference remains (`STORY-062`). Evaluate whether users understand the subtle difference. |
| 4 | **`/help` vs `/?` vs `/hotkeys`** | `STORY-020`, `STORY-041`, `STORY-053` | Discovery is split across `/help` (slash commands, aliased as `/?`, both overridable by extensions) and `/hotkeys` (keyboard shortcuts + `!`/`!!` prefixes). Users typing `/help` looking for shortcuts must discover `/hotkeys` as a second hop. |
| 5 | **First-Run Color Mode Picker vs `/theme` vs `/settings` → `Theme` vs `--use-theme`** | `STORY-001`, `STORY-004`, `STORY-005`, `STORY-028` | Four theme entry points with a **keybinding inconsistency**: the First-Run Picker supports `↑`/`↓`, vim `j`/`k`, and number keys `1`–`5`, whereas the `/theme` (and `/settings` → `Theme`) picker only supports `↑`/`↓` (no `j`/`k` or `1`–`5`). |
| 6 | **`/thinking` vs `Shift+Tab` vs `/settings` → `Default thinking level per model` vs `--thinking`** | `STORY-011`, `STORY-013`, `STORY-016`, `STORY-028` | Four reasoning controls spanning three persistence scopes (run/session, global default via `Ctrl+S` in `/thinking`, and per-model overrides in `/settings`). Verify precedence clarity when a user changes global default while a per-model override exists. |
| 7 | **`/model` vs `Ctrl+L` vs `/scoped-models` vs `Ctrl+P`/`Shift+Ctrl+P`** | `STORY-010`, `STORY-011` | Selecting a model outside scope with `Ctrl+S` in `/model` implicitly mutates `enabledModels`, overlapping with `/scoped-models` scope curation. Check whether users notice the side effect on `Ctrl+P` cycling. |
| 8 | **`/tree` vs double-`Esc` vs `/fork` vs `/clone` vs CLI `--fork`** | `STORY-023`, `STORY-024`, `STORY-027` | Five branching entry points: `/tree` navigates in-place inside one JSONL file, whereas `/fork` and `/clone` create new JSONL files; double-`Esc` can be remapped between `tree`, `fork`, and `none`. Worth verifying users can tell in-file branching (`/tree`) apart from new-file branching (`/fork`/`/clone`). |
| 9 | **`/copy` vs `Ctrl+X` vs `fullscreenCopyOnSelect` mouse drag** | `STORY-014`, `STORY-019` | Three copy mechanisms where `Ctrl+X` is context-sensitive (copies mouse selection if selected when `fullscreenCopyOnSelect: false`, else copies last assistant message like `/copy`). |
| 10 | **`typo remove` vs `typo uninstall`** | `STORY-037` | Pure CLI subcommand alias pair (`src/packages/cli.rs`); verify identical help/error messaging (note `STORY-037` edge case: `typo install` prefixes errors with `Error: `, whereas `typo remove` prints no-match diagnostics bare). |
| 11 | **`typo mcp login/logout` vs `/mcp login/logout` vs `/mcp` interactive picker** | `STORY-034`, `STORY-035` | Three entry points for MCP OAuth lifecycle; verify error messages stay aligned across CLI, slash subcommand, and interactive picker. |
| 12 | **`TYPO_*` vs legacy `PI_*` env vars** | `STORY-002`, `STORY-030` | Backward-compatible fallback pairs (`TYPO_AGENT_DIR` / `PI_CODING_AGENT_DIR`, `TYPO_SESSION_DIR` / `PI_CODING_AGENT_SESSION_DIR`, `TYPO_OFFLINE` / `PI_OFFLINE`) with a subtle behavioral asymmetry: setting `PI_CODING_AGENT_DIR` automatically skips onboarding and disables `default_obsidian`, whereas setting `TYPO_AGENT_DIR` alone does not. |

**Added with Topic 10:** (a) `/permissions <mode>`, `permissionMode` in `/settings`, and `--permission-mode` all set the same mode with different lifetimes (session, persisted, one run); (b) `/session`, `/status` and `/usage` share one handler, with `/usage` adding FreePi credits (`src/interactive.rs:1967`); (c) `/todo` and `/todos`, `/agent` and `/mode`, `/name` and `/rename`, `/subagents` and `/tasks` are aliases; (d) the same approval choice appears as `Allow once` / `Allow all <tool> calls until you exit` / `Deny` for tools and `Allow once` / `Allow for this session` / `Deny` for hot reload (`src/agent.rs:5313`), with slightly different wording; (e) background processes can be started by the user (`/shells start`) or the agent (`bash` with `background: true`) and are inspected in one drawer.


**Added with Topic 11 (code-reading only; none of these were walked):** (a) the `/permissions` mode can be set by `--permission-mode` (one run), the `permissionMode` setting in `/settings` (persisted), `/permissions <mode>` (until exit) and `/permissions save` (writes the current mode to settings), with `/permissions reload` returning to the configured one; five routes, three lifetimes (`STORY-057`, `STORY-085`, `STORY-086`, `STORY-096`); (b) a denial reaches the model by three texts: Deny (``The user denied this `bash` call…``), the read-only block (``Tool `write` is blocked in `read-only` permission mode…``) and the non-interactive block (``Tool `bash` blocked in non-interactive mode…``); check that each tells the model something different (`STORY-093`, `STORY-097`); (c) a session can be reached from `/resume`, `typo -r`, `typo -c`, `/fork` and `/tree`, each with a different header and key set (`STORY-098`, `STORY-099`, `STORY-100`); (d) colour-blind mode is set in the first-run picker (`c`), `/theme` and `/settings`/`colorBlindFriendly` (`STORY-104`); (e) `/hotkeys` shortcuts also appear on `/help`'s rows and in the footer (`STORY-102`); (f) a session can be labelled with `Shift+L` in `/tree` and named with `/name` or `Ctrl+R` in `/resume`, two kinds of names for different lists (`STORY-098`, `STORY-100`); (g) `/goal` objective is visible as `◆ Goal:` in the transcript, the goal panel header, `/resume`, `/fork` and `/tree` (`STORY-101`).

---

## 6. Gaps & Platform Caveats

### 6.1 Genuine Coverage Gaps (No Dedicated End-to-End Story Yet)

1. **Interactive `/llama` Model Manager (`src/interactive/llama.rs`):**
   - *Current state:* `/login llama.cpp` reachability/URL config is covered as an alternate path in `STORY-012`, and toggling `builtin:llama.cpp` in `typo config` is covered in `STORY-038`.
   - *Gap:* No dedicated story walks the `/llama` overlay itself (listing loaded/unloaded models + context size, loading with live progress bar and `Esc` cancel confirmation, optional unload-others prompt, unloading, and the `Download model…` HuggingFace search flow), because it requires a live `llama-server` endpoint (or dedicated HTTP mock).
2. **Interactive OS Clipboard Binary Image Paste (`Ctrl+V` / `Alt+V`):**
   - *Current state:* `STORY-053` verifies keybinding label rendering (`Alt+V` on Windows/WSL vs `Ctrl+V` on macOS/Linux), and `STORY-043` covers CLI `@diagram.png` image attachments.
   - *Gap:* No dedicated PTY story places a live PNG on the OS clipboard (`NSPasteboard` / `xclip` / `wl-paste` / Windows clipboard) and presses `Ctrl+V`/`Alt+V` to verify in-editor image attachment rendering.
3. **Long-Tail Individual `/settings` Toggles:**
   - *Current state:* `STORY-027` and `STORY-028` exercise `/settings` search, cycling, persistence, and all three submenus, while companion stories verify `tuiMode`, `compaction.enabled`, `branchSummary.skipPrompt`, `showCacheMissNotices`, `collapseChangelog`, `fullscreenScrollbar`, `fullscreenCopyOnSelect`, `fullscreenExitTranscript`, `httpProxy`, and `codemode.mode`.
   - *Gap:* Remaining individual knobs among the 33 settings (e.g., `httpIdleTimeout`, `cacheWarming`, `fullscreenWheelStep`, `autocompleteMaxVisible`, `treeFilterMode` default, `showHardwareCursor`) do not have dedicated behavioral verification stories beyond structural `/settings` cycling.
4. **Live `typo update --self`, `--models`, `--force`, and Remote `npm:`/`git:`/`https:`/`ssh:` Package Installs:**
   - *Current state:* `STORY-037` verifies `./local-pkg` install/list/remove, offline single-package update, and `typo update` conflict validation.
   - *Gap:* Actual remote registry fetches (`npm:@scope/name`, `git:...`) and binary self-replacement (`typo update --self [--force]`) require live network or mock release/registry servers.

5. **Topic 10 stories are unwalked.** `STORY-054`–`STORY-092` come from code reading only; every item marked "unverified" in them needs a real run (exact denied-call card, retry count for transport errors, resize while an approval dialog is open, `/agent <name>`, `/dream` output format, FreePi row copy).
6. **Not covered by any story:** `typo cron` (durable scheduled jobs, `run`, `pause`, `install`, logs) and the agent's `scheduled_job` tool; `typo trigger` HTTP endpoint (bearer/HMAC, `install`/`uninstall`/`status`); `typo secret` vault and `typo guide`; `load_tools` on-demand tool loading; the preview sample text in `/theme` (`colorBlindFriendly` and the first-run picker are now in `STORY-103`/`STORY-104`); auto-update channel and `/update`; `--device-login`, `--redeem`, `--ref`, `--src`; `/peers`, `/tasks` three-pane subagent browser, `--subagents`/`--peer-bus`; `/fast` service tiers; ACP server (`typo acp`) approvals; FreePi ad banner and `/buy-credits`, `/invite`, `/gift`.
7. **Permission `auto` mode** (classifier approval and escalation) needs a configured classifier model and real provider; not walkable offline.
8. **Topic 11 stories are unwalked.** `STORY-093`–`STORY-106` come from code reading only. Not covered by any story as of 2026-12-06: the Deny text wording seen by real models (whether they stop and ask); `/model` modal exact frame at `30x10` and the empty `/model` resize ghost fix; `/shells` list view (not the detail drawer) at `30x10`; the `/export` HTML and `/copy` frames; `/clone` in Pi's layout; `/tree` `Shift+T` label times beyond one line; ACP-server (`typo acp`) approvals (they use a different prompter, `agent.permission_prompter`); the `auto` mode classifier verdict text; todo panel names an item once (`/todo` item rows); the `/permissions` completion popup at `40x15`; hot-reload approval (`Allow once` / `Allow for this session` / `Deny`); Windows PowerShell approval text.

### 6.2 Platform-Specific Caveats

| Platform / Environment | Affected Stories | Caveat & Testing Requirement |
|---|---|---|
| **Windows-only `powershell` tool** | `STORY-032` | `powershell` is compiled into `tools::NAMES` only on Windows; macOS/Linux walkers can only test the 7 Unix built-in tools (`read`, `write`, `edit`, `bash`, `grep`, `find`, `ls`). |
| **Windows / WSL `Alt+V` & ConPTY** | `STORY-053` | WSL `Alt+V` label display can be simulated on Unix via `WSL_DISTRO_NAME=Ubuntu`, and `WT_SESSION` + `SSH_CONNECTION` logic is testable in env, but native Windows ConPTY raw input and Windows file-index session delete identity (`STORY-022`) require a Windows host. |
| **macOS `Option` Key Formatting** | `STORY-011`, `STORY-017`, `STORY-020`, `STORY-023`, `STORY-053` | `keybindings::format_keys` renders `Option` on `target_os = "macos"` and `Alt` on Linux/Windows; PTY assertions must adapt to host OS. |
| **Inline Terminal Image Protocols** | `STORY-006`, `STORY-027`, `STORY-032` | `/settings` hides `Show images` and `Image width` when the PTY lacks Kitty/iTerm2/Sixel image capability; inline image rendering on `read` requires an image-capable terminal emulator or capability mock. |
| **`trash` CLI Availability** | `STORY-022` | Session deletion prefers external `trash` CLI (`Session moved to trash`) and falls back to `fs::remove_file` (`Session deleted`) when `trash` is absent. |
| **Non-Unix / Non-Windows Fallback Picker** | — (`discovery.md` §7.9) | Line-numbered stderr/stdin fallback prompt in `src/lib.rs` is only compiled on targets that are neither `unix` nor `windows`. |

### 6.3 External Service & Runtime Dependencies

| Dependency | Affected Stories | Automatable Scope vs Manual / Mock Requirement |
|---|---|---|
| **Live Browser / Device OAuth IdPs** | `STORY-012`, `STORY-034`, `STORY-035` | Method/provider pickers, Bedrock/Vertex/Cloudflare API-key flows, `auth.json` persistence, and `/logout` run fully offline in PTY; end-to-end browser/device OAuth callbacks (Anthropic, ChatGPT, Codex, OpenRouter, Copilot, xAI, Meta, Kimi, Radius, HTTP MCP OAuth) require either a local mock OAuth server or manual verification. |
| **Live `/share` Uploads (Radius & GitHub Gist)** | `STORY-026` | Local `.html`/`.jsonl` export, `/import`, and missing/logged-out `gh` error paths run offline; live Radius upload (`https://radius.pi.dev/v1/artifacts`) and `gh gist create --public=false` require authenticated external accounts (or stubbed `gh` / mock endpoint). |
| **Live `/bug` Online Upload** | `STORY-042` | Offline upload rejection, wizard consent flow, and `Export as Zip` run 100% offline; live report upload to Pi/Earendil requires network access (and should be mocked or skipped in CI to avoid polluting production bug intake). |
| **Node.js 24+ on `PATH`** | `STORY-036`, `STORY-041` | Required to walk QuickJS/WASI Code Mode (`STORY-036`) and JS/TS extensions (`STORY-041`). Conversely, `STORY-047` (Rust SDK) and `STORY-041` (`-ne` step) explicitly verify zero Node.js dependency when `node` is absent from `PATH`. |
| **Mock OpenAI SSE / Tool-Calling HTTP Server** | `STORY-014`–`STORY-020`, `STORY-023`–`STORY-025`, `STORY-032`–`STORY-033`, `STORY-036`, `STORY-039`, `STORY-043`–`STORY-047` | Deterministic automated walks should run against a local loopback OpenAI-compatible mock SSE server (`http://127.0.0.1:<port>/v1`) rather than live paid LLM APIs. |

---

## 7. Complete Consolidated Stories (`STORY-001` through `STORY-077`, plus topic 11 `STORY-093`–`STORY-106` appended at the end; `STORY-078`–`STORY-092` live only in `topics/10-changes-since-2026-11-28.md`)

All 77 stories from `docs/ux-paths/topics/01-*.md` through `10-*.md` are consolidated below in topic order with sequential `STORY-NNN` IDs and zero omitted detail.

---

### Topic 01 — First-Run Launch, Onboarding & Appearance (`01-first-run-and-onboarding` — `STORY-001`–`STORY-006`)

#### [STORY-001] First-Run Fullscreen Launch & Color Mode Onboarding Picker

- **Source ID:** `TMP-01-1`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-002] Onboarding Bypass & Saved Theme Persistence Across Launches

- **Source ID:** `TMP-01-2`
- **Canonical Walk Mode:** `tmux`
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

#### [STORY-003] Welcome Card Responsive Layout Across Wide, Standard, and Narrow Terminals

- **Source ID:** `TMP-01-3`
- **Canonical Walk Mode:** `tmux`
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

#### [STORY-004] Switching Themes via `/theme` Direct Command, Interactive Picker & Automatic Light/Dark Pair

- **Source ID:** `TMP-01-4`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-005] CLI Theme Overrides (`--use-theme`, Custom `.json` via `--theme`) & Startup Verbosity (`quietStartup`, `--verbose`)

- **Source ID:** `TMP-01-5`
- **Canonical Walk Mode:** `tmux`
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

#### [STORY-006] Fullscreen vs Regular TUI Mode (`--tui-mode regular`) & Live Switching via `/settings`

- **Source ID:** `TMP-01-6`
- **Canonical Walk Mode:** `kitty-pty`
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

---

### Topic 02 — Provider Setup, Authentication & Model Selection (`02-provider-auth-and-models` — `STORY-007`–`STORY-013`)

#### [STORY-007] First-Time API Key Setup via `/provider` & `/setup` Hub

- **Source ID:** `TMP-02-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Maya, a backend engineer who just installed `typo` on a fresh machine and has an Anthropic API key in her password manager.
- **Goal:** Save an API key for a built-in provider through the guided setup hub so Typo automatically selects a working default model and persists it for future sessions.
- **Entry:** Launch `typo` in a TTY with no credentials configured, then submit `/provider` (or alias `/setup`) in the interactive editor.
- **Keyboard path:** `/provider` `Enter` → `Enter` (option 1: Add API key) → type `anth` → `Enter` → paste or type key → `Enter`
- **Preconditions:**
  - Interactive TTY (`stdin` and `stdout` are terminals).
  - `~/.typo/agent/auth.json` has no saved providers and no `ANTHROPIC_API_KEY` (or other provider key) is set in the environment.
  - Welcome Card renders `Model` as `not set — run /provider or /login`, and the right side of the 2-line footer displays `no-model` in warning color.
- **Steps:**
  1. Maya types `/provider` and presses `Enter`. The **Provider & Model Setup** selector opens with 4 options:
     - `Add API key (Anthropic, OpenAI, OpenRouter, Gemini, xAI, Mistral, ...)`
     - `Sign in with account / OAuth (ChatGPT, Claude, OpenRouter, Copilot, ...)`
     - `Add custom provider (Ollama, LM Studio, vLLM, OpenAI/Anthropic compatible)`
     - `Add a model to an existing provider`
  2. With option 1 highlighted, Maya presses `Enter`. The **Add API key — select provider:** picker opens, sorted popular-first (`anthropic`, `openai`, `openrouter`, `google`, `xai`, `mistral`, `groq`, `deepseek`, `fireworks`, `together`, `openai-codex`, `github-copilot`, followed alphabetically by remaining built-in and custom providers).
  3. Maya types `anth` to filter to `Anthropic (anthropic)` and presses `Enter`.
  4. The masked dialog `Anthropic — Enter API key` opens with subtitle `Saved securely to ~/.typo/agent/auth.json`, placeholder `sk-...`, prompt glyph `›`, and footer hint `Enter save   Esc cancel`.
  5. Maya pastes her key via bracketed paste (or types it). Every character renders as `•` (clipped to terminal width minus 4) with control characters stripped.
  6. Maya presses `Enter`. Typo atomically writes `{"type": "api_key", "key": "<secret>"}` under `"anthropic"` in `~/.typo/agent/auth.json`, triggers a background catalog refresh (unless `--offline`), refreshes the active connection if it was on that provider, activates Anthropic's default model, and writes `defaultProvider` and `defaultModel` into `~/.typo/agent/settings.json`.
  7. Typo returns to the interactive transcript/editor, prints `✓ Saved API key for Anthropic and selected anthropic/<default-model>.`, and updates the footer to `(anthropic) <default-model>`.
- **Ideal path:** Maya goes from `no-model` to an active, persisted Anthropic default model in ~10 seconds without hand-editing JSON or exporting shell variables, and the next `typo` launch starts directly on that model.
- **Alternate paths:**
  - **Direct subcommand shortcuts:** Running `/provider key`, `/provider api`, `/provider apikey`, `/provider api-key`, or `/setup key` skips the 4-option hub and opens `Add API key — select provider:` directly.
  - **Direct provider shortcut:** Running `/provider anthropic` bypasses the hub and delegates straight to `/login anthropic`.
  - **Updating an existing key:** Providers that already have an entry in `auth.json` display ` · ✓ saved key` in the picker; entering a new key overwrites the stored entry and hot-reloads the current connection while preserving the active thinking level.
  - **Clearing a mistyped key:** Pressing `Ctrl+U` clears the masked field; `Backspace` deletes one character.
- **Edge cases:**
  - **Blank submission:** Pressing `Enter` on an empty or whitespace-only key does not exit; the dialog displays `Please enter a value, or press Esc to cancel.` in error color until the user types a character or cancels.
  - **Cancellation:** Pressing `Esc`, `Ctrl+C`, `Ctrl+D`, or `Delete` at the hub, provider picker, or key prompt cancels cleanly without modifying `auth.json` or `settings.json`.
  - **Provider with no catalog model:** If `activate_model` cannot resolve a model for the chosen provider, Typo still saves the key and prints `✓ Saved API key for <Name>. Run /model or /provider model to select a model.`
  - **Offline launch (`--offline`):** Background catalog refresh is skipped; local built-in/cached models still activate immediately.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR` with a synthetic key verifies full UI, masking, `auth.json`, and `settings.json` writes without network calls).

---

#### [STORY-008] Adding a Local/Self-Hosted Custom Provider with the 5-Step Wizard

- **Source ID:** `TMP-02-2`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Devon, a systems developer running `ollama` locally on a workstation (and occasionally pointing at an internal vLLM / Anthropic-compatible corporate proxy).
- **Goal:** Register a custom OpenAI-compatible local endpoint and model via the guided 5-step wizard so Typo persists it in `models.json` and immediately activates the model.
- **Entry:** Submit `/provider custom` (or choose option 3 `Add custom provider (...)` from `/provider` / `/setup`).
- **Keyboard path:** `/provider custom` `Enter` → `ollama` `Enter` → `Enter` (accept smart placeholder) → `Enter` (`openai-completions`) → `Enter` (skip optional API key) → `qwen3:32b` `Enter`
- **Preconditions:**
  - Interactive TTY running Typo (`TYPO_AGENT_DIR` may be empty or already have other providers).
  - User knows the endpoint URL, API protocol, and model ID served by their local server or proxy.
- **Steps:**
  1. Devon runs `/provider custom`. Step 1 opens: `Custom provider — Step 1/5: Provider ID` with subtitle `Short identifier used in --provider and /model (e.g. ollama, lmstudio, deepseek, my-proxy)` and placeholder `ollama`.
  2. Devon types `ollama` and presses `Enter`. Typo trims, lowercases, and sanitizes characters outside `[a-z0-9-_]` to `-`.
  3. Step 2 opens: `Custom provider (ollama) — Step 2/5: Base URL` with subtitle `API base URL (leave blank to use placeholder)`, smart placeholder `http://localhost:11434/v1` (since ID contains `ollama`), and hint `Enter save (or skip if blank)   Esc cancel`. Devon presses `Enter` on the blank input to accept `http://localhost:11434/v1`.
  4. Step 3 opens: `Custom provider (ollama) — Step 3/5: API Protocol` selector listing:
     - `openai-completions  — OpenAI Chat Completions (Ollama, vLLM, LM Studio, DeepSeek, Groq)`
     - `openai-responses    — OpenAI Responses API`
     - `anthropic-messages  — Anthropic Messages API`
     Devon presses `Enter` on `openai-completions`.
  5. Step 4 opens: `Custom provider (ollama) — Step 4/5: API key (optional)` with masked input and placeholder `(optional — press Enter for local server)`. Because local Ollama needs no auth, Devon presses `Enter` to leave it blank.
  6. Step 5 opens: `Custom provider (ollama) — Step 5/5: Model ID` with placeholder `qwen3:32b`. Devon types `qwen3:32b` and presses `Enter`.
  7. Typo updates `~/.typo/agent/models.json` under `providers.ollama` with `baseUrl: "http://localhost:11434/v1"`, `api: "openai-completions"`, `apiKey: "local"` (because the key was left blank), and pushes `{ "id": "qwen3:32b", "name": "qwen3:32b", "contextWindow": 128000, "maxTokens": 16384 }` into `models`.
  8. Typo immediately validates `~/.typo/agent/models.json` via `model_config::load`, activates `ollama/qwen3:32b`, writes `defaultProvider`/`defaultModel` to `settings.json`, and prints `✓ Added custom provider "ollama" (http://localhost:11434/v1) and switched to ollama/qwen3:32b.`.
- **Ideal path:** Devon configures a local Ollama provider and switches into `ollama/qwen3:32b` in 5 guided prompts with zero manual JSON authoring, validated on save and immediately visible in `/model` and the footer.
- **Alternate paths:**
  - **Aliases:** `/provider add`, `/provider new`, or `/setup custom` enter the exact same 5-step wizard.
  - **LM Studio smart default:** Entering a Provider ID containing `lmstudio` auto-fills the Step 2 placeholder with `http://localhost:1234/v1`; any other ID defaults to `https://api.example.com/v1`.
  - **Authenticated corporate proxy:** Entering Provider ID `corp-proxy`, Base URL `https://llm.internal.example/v1`, selecting `openai-responses` or `anthropic-messages`, and pasting an API key in Step 4 saves the secret to `~/.typo/agent/auth.json` (instead of writing `"apiKey": "local"` into `models.json`).
- **Edge cases:**
  - **Invalid Base URL scheme:** Entering `localhost:11434/v1` (missing `http://` or `https://`) in Step 2 aborts immediately with error `Base URL must start with http:// or https://` and leaves `models.json` unchanged.
  - **Mid-wizard cancellation:** Pressing `Esc`, `Ctrl+C`, or `Ctrl+D` at any step (including Step 5/5 after entering an API key in Step 4/5) returns cleanly without writing `auth.json` or `models.json`.
  - **Re-running on an existing custom provider:** Updates `baseUrl` and `api` on the existing provider object in `models.json` and appends the new model only if its `id` is not already present (no duplicate model entries, preserves existing `apiKey`).
  - **Sanitized Provider ID:** Spaces or punctuation in Step 1 (e.g., `My Proxy!`) normalize to `my-proxy-`; an empty input triggers `Please enter a value, or press Esc to cancel.`.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR`; verifies every step prompt, placeholder, `models.json` + `auth.json` output, and immediate schema validation offline).

---

#### [STORY-009] Adding a Newly Released Model via the Add Model Wizard

- **Source ID:** `TMP-02-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Priya, an ML engineer whose team just received early access to a newly announced Anthropic model ID not yet in Typo's bundled catalog.
- **Goal:** Register the new model ID with a readable display name and custom context window under her active provider and start using it right away.
- **Entry:** Submit `/model add` (or `/provider model`, `/provider add-model`, or option 4 from `/provider`).
- **Keyboard path:** `/model add` `Enter` → `Enter` (active provider pre-ranked first) → `claude-sonnet-5-preview` `Enter` → `Claude Sonnet 5 Preview` `Enter` → `1,000,000` `Enter`
- **Preconditions:**
  - Typo is open in interactive mode with an active Anthropic connection (stored API key or `ANTHROPIC_API_KEY`).
- **Steps:**
  1. Priya runs `/model add`. The **Add model — select provider:** picker opens with her currently active provider pinned at the top labeled `Anthropic (anthropic) · active`, followed by popular and custom providers.
  2. Priya presses `Enter` on `Anthropic (anthropic) · active`.
  3. Prompt 1 opens: `Add model to Anthropic (anthropic) — Model ID` (required, placeholder `model-id`). Priya enters `claude-sonnet-5-preview` and presses `Enter`.
  4. Prompt 2 opens: `Add model (claude-sonnet-5-preview) — Display name (optional)` with subtitle `Press Enter to reuse the Model ID` and placeholder `claude-sonnet-5-preview`. Priya types `Claude Sonnet 5 Preview` and presses `Enter`.
  5. Prompt 3 opens: `Add model (claude-sonnet-5-preview) — Context window tokens (optional)` with subtitle `Press Enter for default 200000` and placeholder `200000`. Priya types `1,000,000` (commas and underscores are stripped before parsing) and presses `Enter`.
  6. Typo writes the model entry (`id`, `name`, `contextWindow: 1000000`, `maxTokens: 16384`) under `providers.anthropic.models` in `~/.typo/agent/models.json`, validates `models.json`, switches the active session to `anthropic/claude-sonnet-5-preview`, updates `defaultProvider`/`defaultModel` in `settings.json`, and prints `✓ Added model "claude-sonnet-5-preview" to Anthropic and selected anthropic/claude-sonnet-5-preview.`.
- **Ideal path:** The newly added model is validated, saved in `models.json`, active in the current session, and searchable in `/model` with its custom display name and 1M context window.
- **Alternate paths:**
  - **Minimal fast entry:** Pressing `Enter` on both Display name and Context window reuses the Model ID as the display name and sets `contextWindow` to `200000`.
  - **Custom provider target:** Selecting a custom provider previously added to `models.json` appends the second model to that provider's `models` array without disturbing `baseUrl` or `api`.
- **Edge cases:**
  - **Invalid context window:** Typing `1M` or `-500` fails validation with `Context window must be a positive integer` and does not write `models.json`.
  - **Provider has no credentials yet:** Typo saves the model to `models.json`, cannot activate it, and prints a warning: `✓ Added model "<model_id>" to <Provider>. Add an API key with /provider key to use it.`
  - **Duplicate model ID:** Re-adding an already-present `model_id` skips pushing a duplicate entry and still activates the model if credentials exist.
  - **Cancellation (`Esc` / `Ctrl+C` / `Ctrl+D`):** Exits cleanly at any prompt with no changes to `models.json`.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR` with a seeded key to verify active-provider ranking, comma-formatted integer parsing, and `models.json` persistence).

---

#### [STORY-010] Fuzzy Model Search, Scoped/All Toggle, Default Saving & Empty-Models Fallback in `/model`

> **Stale (2026-12-05):** `/model` is now a centred, bordered modal with provider tabs (`←`/`→`, last tab `+ Add provider`), ids without the `provider/` prefix, rows marked `→`, a `Scope: scoped   Tab switch` row, and typing switches to the tab with the best match. Hint reads `←→ tab · ↑↓ select · Enter pick · Ctrl+S set default · Esc cancel`. See `STORY-061` (`src/session_picker.rs:718-1130`). Search, `Tab`, `Enter`, `Ctrl+S` steps still apply within a tab.

- **Source ID:** `TMP-02-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Leo, a full-stack developer with API keys configured for Anthropic, OpenAI, and OpenRouter plus a small curated `enabledModels` scope.
- **Goal:** Quickly switch models for the current session using fuzzy search, temporarily inspect out-of-scope models with `Tab`, and promote a newly chosen model to his persistent global default with `Ctrl+S`.
- **Entry:** Submit `/model` (or press `Ctrl+L` in the editor).
- **Keyboard path:** `Ctrl+L` → `Tab` (switch `Scope: scoped` → `all`) → type `openrouter/qwen` → `Ctrl+S`
- **Preconditions:**
  - Multiple providers have credentials; `enabledModels` is configured in `settings.json` (or `--models` was passed on startup), so `agent.scope` is non-empty.
- **Steps:**
  1. Leo presses `Ctrl+L` (or submits `/model`). The **Select model** picker opens with the global default sorted first (` · default` badge), the active model pre-highlighted, and the scope bar displaying `Scope: scoped   Tab switch`.
  2. Leo wants a model outside his current scope, so he presses `Tab`. The scope bar switches to `Scope: all`, exposing every available model across all authenticated providers and re-highlighting the current model.
  3. Leo types `openrouter/qwen` (tokenized on whitespace and `/`; also supports `re:<regex>` patterns). The list narrows live as he types.
  4. To switch for the current session only, Leo can press `Enter`, which switches immediately, updates the footer, and prints `Model: <model-id>`.
  5. Instead, Leo presses `Ctrl+S` to make the highlighted model his new global default. Typo switches the active session, writes `defaultProvider` and `defaultModel` to `settings.json`, automatically appends `openrouter/<model-id>` to both `settings.json`'s `enabledModels` array and the live `agent.scope` (because it was outside the active scope), emits `settings_changed` to extensions, and prints `Default model: openrouter/<model-id>`.
- **Ideal path:** Leo finds and switches to any model across providers in a few keystrokes, cleanly distinguishing one-off session switches (`Enter`) from persisted defaults (`Ctrl+S`), with `enabledModels` kept consistent automatically.
- **Alternate paths:**
  - **Exact direct switch:** Submitting `/model anthropic/claude-sonnet-4-5` (exact `provider/id` or unambiguous `id` match in scope) skips the picker entirely, switches immediately, and prints `Model: claude-sonnet-4-5`.
  - **Pre-seeded query:** Submitting `/model sonnet` opens `Select model` with `Search: sonnet` already populated and filtered.
  - **Empty-models fallback:** On a fresh installation with zero available models in a TTY, running `/model` (or pressing `Ctrl+L`) automatically launches the **Provider & Model Setup** (`/provider`) hub so the user can add an API key or custom provider without hitting a dead end.
- **Edge cases:**
  - **Empty-models fallback cancelled:** If the user presses `Esc` inside the auto-launched `/provider` hub, `/model` returns the error `No models available. Run /setup or /provider to add an API key or custom provider.` (In a non-TTY context, it returns `No models available` directly.)
  - **No search matches:** Typing an unmatched query displays `No matching models` in muted text; pressing `Enter` or `Ctrl+S` is a no-op until characters are erased with `Backspace`.
  - **Cancel (`Esc` / `Ctrl+C` / `Ctrl+D`):** Closes the picker and restores the fullscreen transcript without changing the active model or settings.
  - **Anthropic extra-usage notice:** Switching to an Anthropic model when eligible invokes `warn_anthropic_extra_usage` if the warning is enabled.
- **Walk mode:** `Live PTY` (tests both multi-provider seeded state for `Tab`/`Enter`/`Ctrl+S` and clean empty-auth state for `/model` → `/provider` fallback).

---

#### [STORY-011] Curating a Cycling Scope with `/scoped-models`, Fast Model Cycling & Thinking-Level Control

- **Source ID:** `TMP-02-5`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Hannah, a staff engineer who alternates rapidly between a fast model for quick edits, a deep-reasoning model for architecture reviews, and a local model for offline drafts.
- **Goal:** Configure an ordered shortlist of models in `/scoped-models`, persist it to `settings.json`, cycle through those models in order with `Ctrl+P` / `Shift+Ctrl+P`, and tune reasoning depth via `/thinking` and `Shift+Tab`.
- **Entry:** Submit `/scoped-models` in the interactive editor; afterward use `Ctrl+P`, `Shift+Ctrl+P`, `/thinking`, and `Shift+Tab` in the main editor.
- **Keyboard path:** `/scoped-models` `Enter` → `Ctrl+X` → type `sonnet` → `Enter` → `Ctrl+U` → type `gpt-5` → `Enter` → `Ctrl+U` → `Alt+↑` → `Ctrl+S` → `Esc` → `Ctrl+P` → `Shift+Tab` → `/thinking` `Enter` → `Ctrl+S`
- **Preconditions:**
  - At least two providers (e.g., Anthropic and OpenAI) have credentials configured, including at least one reasoning-capable model.
- **Steps:**
  1. Hannah submits `/scoped-models`. The **Model Configuration** TUI opens with header `Session-only. Ctrl+S to save to settings.`, a `Search:` line, rows displaying `✓ <id> [<provider>]`, a `Model Name: <name>` detail line, and footer hints:
     `Enter toggle   Ctrl+A enable all   Ctrl+X clear all   Ctrl+P provider`
     `Alt+↑/Alt+↓ reorder   Esc close` (rendered as `Option+↑/Option+↓` on macOS).
  2. Hannah presses `Ctrl+X` to clear all models, sees `Unsaved changes` appear, then filters and presses `Enter` to toggle on two models (`claude-sonnet-4-5 [anthropic]` and `gpt-5 [openai]`). She can also press `Ctrl+P` on any row to toggle an entire provider's models at once, or `Ctrl+A` to enable all (or all currently filtered) models.
  3. Clearing the search query (`Ctrl+U`), Hannah highlights her preferred second model and presses `Alt+↑` (`Alt+↓` to move down) to reorder the enabled cycling sequence. Each edit updates `agent.scope` live for the session.
  4. Hannah presses `Ctrl+S`. Typo saves the ordered `enabledModels` array to `~/.typo/agent/settings.json`, clears `Unsaved changes`, and displays `Model selection saved to settings`. She presses `Esc` to return to the editor.
  5. Back in the editor, Hannah presses `Ctrl+P` (`app.model.cycleForward`) to step forward to the next model in her ordered scope (`Shift+Ctrl+P` cycles backward). Typo switches the active connection, prints `Switched to <Name> (thinking: <level>)` (omitting the thinking suffix if `off` or non-reasoning), and refreshes the footer.
  6. Hannah presses `Shift+Tab` (`app.thinking.cycle`) to step the active reasoning model to its next supported thinking level (`off` → `minimal` → `low` → `medium` → `high` → `xhigh` → `max`, constrained to what the current model supports), printing `Thinking level: <level>` and updating `• <level>` in the footer.
  7. To inspect descriptions and save a persistent default thinking level, Hannah submits `/thinking`. The **Thinking Level** picker opens with `✓` on the active level and ` · default` on `defaultThinkingLevel`. She selects `high` and presses `Ctrl+S`, saving `defaultThinkingLevel: "high"` to `settings.json` and printing `Default thinking level: high`.
- **Ideal path:** Hannah maintains a tightly ordered 2–3 model rotation across sessions with instant `Ctrl+P` / `Shift+Ctrl+P` switching and one-keystroke `Shift+Tab` reasoning adjustments.
- **Alternate paths:**
  - **Direct `/thinking <level>`:** Running `/thinking off` or `/thinking medium` sets the session thinking level immediately without opening the picker (`Thinking level: medium`).
  - **CLI scope seeding:** Launching `typo --models "anthropic/claude-sonnet-*,openai/gpt-5"` initializes `agent.scope` for that run without mutating `settings.json`; opening `/scoped-models` edits that session scope and lets the user save it with `Ctrl+S`.
  - **Resetting scope to all models:** Pressing `Ctrl+A` when unfiltered followed by `Ctrl+S` removes `enabledModels` from `settings.json` (restoring unrestricted model cycling).
- **Edge cases:**
  - **Unavailable scoped models:** If `enabledModels` references a model whose provider currently lacks credentials, `/scoped-models` still lists it as `<provider>/<id> [unavailable]` with detail `Model unavailable`, allowing the user to uncheck or remove it cleanly.
  - **First `Ctrl+C` clears search:** When `Search:` is non-empty inside `/scoped-models`, pressing `Ctrl+C` clears the query instead of closing the screen; pressing `Ctrl+C` again when empty closes it.
  - **Single-model cycling:** Pressing `Ctrl+P` / `Shift+Ctrl+P` when only one model is enabled prints `Only one model in scope` (or `Only one model available` when unscoped) without erroring.
  - **Non-reasoning model + `Shift+Tab`:** Pressing `Shift+Tab` when the active model does not support thinking prints `Current model does not support thinking`.
  - **Invalid `/thinking` argument:** Running `/thinking turbo` returns `Unknown thinking level "turbo". Available levels: ...`.
- **Walk mode:** `Live PTY` (isolated `TYPO_AGENT_DIR` with two seeded providers; verifies `/scoped-models` keybindings, `settings.json` `enabledModels` order, `Ctrl+P`/`Shift+Ctrl+P`, `Shift+Tab`, and `/thinking` `Ctrl+S`).

---

#### [STORY-012] Account OAuth Sign-In, Cloud Auth Multi-Step Flows & Credential Removal via `/login` and `/logout`

- **Source ID:** `TMP-02-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Sam, a developer switching between a personal ChatGPT/Claude subscription account, a work Google Vertex AI project, and rotating stored credentials off a shared laptop.
- **Goal:** Authenticate using either an OAuth account flow or a provider-specific multi-step cloud credential flow via `/login`, and later revoke stored credentials cleanly via `/logout`.
- **Entry:** Submit `/login` (or `/login <provider>`) to authenticate; submit `/logout` to remove stored credentials.
- **Keyboard path:** `/login openai` `Enter` → `Enter` (`Sign in with ChatGPT`) → complete browser/device OAuth; later `/logout` `Enter` → select provider → `Enter`
- **Preconditions:**
  - Interactive TTY running Typo.
  - For OAuth browser/device flows, network access to the provider's OAuth endpoint (or an extension-registered OAuth provider).
- **Steps:**
  1. Sam submits bare `/login`. Because providers support both OAuth and API keys, Typo opens **Select authentication method:** with two choices: `Sign in with an account` and `Sign in with an API key`.
  2. Choosing `Sign in with an account` opens **Select provider to log in:** filtered to OAuth-capable providers (e.g., Anthropic, OpenAI, OpenAI Codex, OpenRouter, GitHub Copilot, xAI, `Meta (Muse subscription)`, Kimi Coding, Radius, plus extension OAuth providers). Any provider already saved in `auth.json` displays ` · stored credential`.
  3. Alternatively, when Sam runs `/login openai` directly, Typo skips the provider picker and shows a provider-specific method label (`Sign in with ChatGPT` for `openai`, `Sign in with SuperGrok or X Premium` for `xai`, `Sign in with Meta` for `meta`) alongside `Sign in with an API key`.
  4. Sam selects `Sign in with ChatGPT` and completes the OAuth flow. Typo saves the OAuth token object (`type: "oauth"`, `access`, `refresh`, `expires`) to `~/.typo/agent/auth.json`, triggers background catalog refresh, and—if no model was active (`agent.connection.is_none()`)—automatically selects the provider's default model and persists `defaultProvider`/`defaultModel` to `settings.json`.
  5. Typo prints `Logged in to OpenAI. Selected <default-model>. Credentials saved to ~/.typo/agent/auth.json` (or `Saved API key for <Name>...` for API-key logins).
  6. Later, Sam configures work credentials with `/login google-vertex` → `Sign in with an API key` (automatic since Vertex is API/ADC-only) → **Select Google Vertex AI authentication method:** (`Google Cloud API key` / `Application Default Credentials` / `Service account credentials file`) → enters `Enter Google Cloud project ID`, `Enter Google Cloud location`, and (for service account) `Enter service account credentials file path`, storing `{ "type": "api_key", "env": { "GOOGLE_CLOUD_PROJECT": ..., "GOOGLE_CLOUD_LOCATION": ..., "GOOGLE_APPLICATION_CREDENTIALS": ... } }` in `auth.json`.
  7. Before returning the loaner laptop, Sam runs `/logout`. Typo opens **Select provider to log out:** listing only entries stored in `auth.json` (`<Name> (<id>) · stored credential`).
  8. Sam selects OpenAI and presses `Enter`. Typo deletes `"openai"` from `auth.json`, refreshes the active connection if needed, and prints `Logged out of OpenAI`. Removing an API-key entry instead prints `Removed stored API key for <Name>. Environment variables and models.json config are unchanged.`.
- **Ideal path:** Sam seamlessly authenticates with OAuth or multi-field cloud credentials, gets an active model automatically on first sign-in, and revokes stored credentials cleanly via `/logout` without disturbing shell environment variables or `models.json`.
- **Alternate paths:**
  - **Other specialized `/login` flows:**
    - `amazon-bedrock`: `Select Amazon Bedrock authentication method:` (`Bearer token` → masked key; `AWS profile` → `Enter AWS profile name` storing `AWS_PROFILE`; `Existing AWS credential chain` → confirmation dialog).
    - `cloudflare-ai-gateway` / `cloudflare-workers-ai`: masked API key → `Enter Cloudflare account ID` (→ `Enter Cloudflare AI Gateway ID` for gateway).
    - `github-copilot` (OAuth): prompts `GitHub Enterprise URL/domain (blank for github.com)` before starting device flow.
    - `llama.cpp`: prompts `llama.cpp server URL [<default>]` → `API key (optional)` → live reachability check against the server → saves `LLAMA_BASE_URL` (and optional key) and refreshes discovered models.
  - **Via `/provider` hub:** Selecting option 2 (`Sign in with account / OAuth (...)`) or running `/provider oauth` / `/provider login` invokes `/login`.
- **Edge cases:**
  - **Empty `auth.json` on `/logout`:** Prints `No stored credentials to remove. /logout only removes credentials saved by /login; environment variables and models.json config are unchanged.` and returns immediately without opening a picker.
  - **Back-navigation on cancel:** Cancelling a credential prompt when `/login` was opened without a provider argument loops back to `Select provider to log in:`; cancelling a direct `/login <provider>` exits immediately to the editor.
  - **Provider has no default model on initial sign-in:** Saves credentials and prints `Logged in to <Name>, but no default model is configured for provider "<id>". Use /model to select a model.` (or `its default model "<default>" is not available`).
  - **Corrupt `auth.json` on `/logout`:** Non-object `auth.json` returns `Expected auth.json to contain an object`.
- **Walk mode:** `Mock / Offline PTY` for OAuth browser flows (verify method/provider pickers, direct `/login <provider>` labels, Bedrock/Vertex/Cloudflare API-key persistence, and `/logout` flows in live PTY; mock or manual-check external browser OAuth callback).

---

#### [STORY-013] Headless Model Discovery, CLI Run Overrides & `typo auth` Automation Subcommands

- **Source ID:** `TMP-02-7`
- **Canonical Walk Mode:** `cli`
- **Type:** Medium
- **Topic:** `02-provider-auth-and-models`
- **Persona:** Alex, a DevOps engineer integrating `typo` into CI pipelines, shell wrappers, and health-check scripts.
- **Goal:** Inspect available models from the CLI, override provider/model/thinking/API key for a single headless run without mutating user config, and check or extract credentials programmatically with deterministic exit codes via `typo auth`.
- **Entry:** Non-interactive shell invocations of `typo --list-models`, `typo -p --provider ... --model ... --thinking ... --api-key ...`, and `typo auth {check|print-api-key|print-bearer-token}`.
- **Keyboard path:** Shell CLI commands (non-interactive; no TUI keystrokes).
- **Preconditions:**
  - `typo` binary on `PATH`; `TYPO_AGENT_DIR` points to a config directory with zero, one, or multiple providers configured in `auth.json` / environment variables.
- **Steps:**
  1. Alex lists all available models with `typo --list-models` (or filters with `typo --list-models sonnet`). Typo prints a column-aligned table (`provider`, `model`, `context`, `max-out`, `thinking`, `images`) sorted by provider and model ID, then exits `0`.
  2. Before launching an automated code review job, Alex runs a readiness probe:
     `typo auth check --provider anthropic --json`
     - When credentials are valid, stdout emits `{"status":"ready","provider":"anthropic","authType":"api_key"}` and exits **`0`**.
     - When credentials are missing, stdout emits `{"status":"not_ready","provider":"anthropic","reason":"credentials_not_configured"}` (or `"provider_not_found"` for an unknown provider) and exits **`1`**.
     - When `auth.json` or `models.json` is malformed/invalid, stdout emits `{"status":"invalid","provider":"anthropic","reason":"invalid_state"}` and exits **`2`**.
  3. For strict read-only auditing (without refreshing expired OAuth tokens or executing `!command` shell-backed keys in `auth.json`), Alex adds `--no-refresh`:
     `typo auth check --provider anthropic --json --credentials --no-refresh`
     Typo validates `auth.json` strictly and returns any `!command` key reference verbatim as written without executing it.
  4. To pass a stored key to an external curl/helper script, Alex runs:
     `typo auth print-api-key --provider anthropic` (or `--model claude-sonnet-4-5` to infer the configured provider). Typo prints only the raw API key to stdout and exits `0`.
  5. For an OAuth-backed provider, Alex runs:
     `typo auth print-bearer-token --provider openai-codex --min-expiry 45m`
     Typo ensures the token has at least 45 minutes of validity (default `30m`, units `ms`/`s`/`m`/`h`), refreshing it if needed, prints the bearer token to stdout, and exits `0`.
  6. Finally, Alex executes a one-shot print turn overriding provider, model, reasoning effort, and credential strictly for that process:
     `typo -p --provider anthropic --model claude-sonnet-4-5 --thinking high --api-key "$CI_ANTHROPIC_KEY" "Summarize the failing test output."`
     Typo runs the prompt without writing `$CI_ANTHROPIC_KEY` to `auth.json` and prints the final assistant response to stdout.
- **Ideal path:** CI scripts reliably gate on `typo auth check` exit codes (`0`/`1`/`2`), inspect/extract credentials cleanly without scraping TUI screens, and override model/thinking/key per invocation with zero side effects on `~/.typo/agent/`.
- **Alternate paths:**
  - **Plain-text `typo auth check`:** Omitting `--json` prints the status (`ready`, `not_ready`, or `invalid`), or the raw credential string when `--credentials` is passed and status is `ready`.
  - **Resolving by `--model`:** `typo auth check --model claude-sonnet-4-5 --json` resolves the provider automatically from the model catalog.
  - **Scoped CLI launch:** Passing `--models "anthropic/claude-sonnet-*,openai/gpt-5"` restricts model selection and `Ctrl+P` cycling for interactive sessions.
- **Edge cases:**
  - **Missing selector on `typo auth`:** Calling `typo auth check` without `--provider` or `--model` prints `Error: Auth checks require --provider <provider> or --model <model>` and exits **`2`** (`print-api-key` / `print-bearer-token` print `Error: Credential printing requires --provider <provider> or --model <model>` and exit **`1`**).
  - **Mismatched credential type:** Running `typo auth print-api-key --provider <oauth-provider>` prints `Error: Provider "<p>" is configured with OAuth, not an API key` and exits `1`; running `print-bearer-token` on an API-key provider prints `Error: Provider "<p>" is not configured with an OAuth bearer token` and exits `1`.
  - **Ambiguous `--model` across multiple configured providers:** `typo auth print-api-key --model <shared-id>` fails with `Error: Multiple configured providers matched (<p1>, <p2>). Specify --provider.` and exits `1`.
  - **Invalid `--min-expiry` or flag mismatch:** `--min-expiry 30x` fails with `Error: --min-expiry must use a duration such as 30m or 1h`; passing `--json` to `print-api-key` fails with `Error: --json is only supported by auth check`.
  - **Invalid `--thinking` on top-level CLI:** Passing `--thinking bogus` prints a `Warning:` and continues using the default thinking level instead of aborting.
  - **Empty/unmatched `--list-models`:** With zero authenticated models prints `No models available. ...`; with an unmatched filter prints `No models matching "<query>"`.
- **Walk mode:** `CLI / Headless` (fully automatable against temporary `TYPO_AGENT_DIR` fixtures verifying stdout, JSON schema, `--no-refresh`, and exact exit codes `0`/`1`/`2`; `--api-key` live turn requires a mock HTTP server or live key).

---

### Topic 03 — Interactive TUI Editor, Streaming Turns & Shortcuts (`03-interactive-conversation-and-editor` — `STORY-014`–`STORY-020`)

#### [STORY-014] Core Interactive Turn, Footer Telemetry, `/copy` & Clean Exit Paths

- **Source ID:** `TMP-03-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Backend Rust engineer starting an interactive coding session in a local repository against a local OpenAI-compatible endpoint.
- **Goal:** Send a single prompt, watch the response stream live into the fullscreen canvas, verify token/cost/model telemetry in the footer, copy the assistant's reply to the clipboard, and exit cleanly with a resume hint.
- **Entry:** `typo` launched in an interactive TTY (`>= 80x24`, default fullscreen mode) with a configured mock OpenAI-compatible provider and active model.
- **Keyboard path:** Type prompt → `Enter` → wait for stream completion → type `/copy` → `Enter` → type `/exit` → `Enter` (alternates: `/quit`, `/q`, `Ctrl+D` on empty draft, double-`Ctrl+C` within 500 ms).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` with `models.json` defining a local mock OpenAI-compatible server (`openai-completions` protocol, e.g., `http://127.0.0.1:<port>/v1`, model `mock-gpt`, context window `128000`, non-zero input/output pricing) and `settings.json` setting `defaultProvider`, `defaultModel`, and `theme: "obsidian"`.
  - Mock SSE server returns streamed `chat.completion.chunk` deltas plus a final `usage` object (`prompt_tokens`, `completion_tokens`).
  - `TYPO_SKIP_ONBOARDING=1` set (or `theme` already saved in `settings.json`); workspace is an initialized git repo on branch `main`.
- **Steps:**
  1. Launch `typo` inside the workspace directory.
  2. Verify the fullscreen alternate screen (`\x1b[?1049h`) renders the Welcome Card (`╭─╮│╰─╯`) showing `Directory:`, `Model: ● <provider>/mock-gpt`, `Theme: obsidian (run /theme to change)`, and the bordered prompt editor above the 2-line footer:
     - Footer Line 1: `~/<workspace> (main)` (cwd with `~` abbreviation and current git branch).
     - Footer Line 2: zeroed token stats on the left and `(<provider>) mock-gpt` (plus `• <thinking>` if reasoning enabled) on the right.
  3. Type `Summarize the crate layout in two bullet points.` and press `Enter`.
  4. Observe the submitted user prompt appear in the transcript above the live prompt frame, the working spinner animate while SSE chunks arrive, and streamed assistant text flush line-by-line above the editor.
  5. When the stream completes, inspect Footer Line 2: verify `↑<in> ↓<out>` token counts, `$<cost>`, and `<pct>%/128k` context utilization update to reflect the mock server's reported usage.
  6. Type `/copy` and press `Enter`.
  7. Verify Typo copies the last assistant message text to the system clipboard and prints `Copied last agent message to clipboard`.
  8. Type `/exit` and press `Enter`.
  9. Verify Typo fires `session_shutdown` (`reason: "quit"`), restores the primary terminal screen (`\x1b[?1049l`) and keyboard protocol (`\x1b[<u`), prints the exit transcript (when `fullscreenExitTranscript` is enabled), and prints `To resume this session: typo --session '<path>.jsonl'` on stdout before exiting with code `0`.
- **Ideal path:** Prompt streams cleanly with live line flushes, footer telemetry accurately reflects token counts, cost, context percentage, and active model, `/copy` confirms clipboard copy, and `/exit` restores the terminal cleanly with a valid resume command pointing to the saved JSONL file.
- **Alternate paths:**
  - **Slash aliases `/quit` and `/q`:** Typing `/quit` + `Enter` or `/q` + `Enter` executes the exact same clean shutdown path as `/exit`.
  - **Empty-editor `Ctrl+D`:** With an empty editor buffer, pressing `Ctrl+D` triggers `app.exit`, cleanly shutting down and printing the resume hint.
  - **Double-`Ctrl+C` exit:** Pressing `Ctrl+C` once on an empty editor shows/arms the exit window; pressing `Ctrl+C` a second time within `500 ms` cleanly exits Typo with terminal restoration and resume hint.
  - **`Ctrl+X` shortcut copy:** Pressing `Ctrl+X` with no mouse text selected invokes `EditorEvent::CopyMessage` (same handler as `/copy`) and prints `Copied last agent message to clipboard`.
  - **In-memory session (`--no-session`):** Exiting cleanly suppresses the `To resume this session:` line because no JSONL file exists on disk.
- **Edge cases:**
  - Running `/copy` before any assistant turn has completed prints `No agent messages to copy yet.` without crashing or overwriting the clipboard.
  - Pressing `Ctrl+D` when the editor contains text deletes the character forward under the cursor (`tui.editor.deleteCharForward`) instead of exiting.
  - Pressing `Ctrl+C` once when the editor contains a draft clears the draft (`app.clear`) rather than exiting; a second `Ctrl+C` after more than `500 ms` does not exit.
  - Context utilization exceeding `70%` highlights the percentage in warning color, and exceeding `90%` highlights it in error color; on narrow terminals, Footer Line 2 drops the `(<provider>)` prefix or truncates left stats with `...` rather than wrapping.
- **Walk mode:** Automated PTY walk (`pty` harness at `100x30`) connected to a local Python/Rust mock OpenAI SSE HTTP server, asserting ANSI screen frames, clipboard mock/helper output, terminal restore sequences, exit code `0`, and persisted `.jsonl` entries.

---

#### [STORY-015] Multi-Line Editing, Word/Line Navigation, Kill Ring, Undo & Bracketed Paste

- **Source ID:** `TMP-03-2`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Staff engineer composing a structured multi-line refactoring prompt containing a pasted stack trace.
- **Goal:** Draft and refine a multi-line prompt entirely inside Typo's TUI editor using line breaks, Emacs/word navigation, line kills, kill-ring yank, undo, and bracketed paste collapsing without accidentally submitting early.
- **Entry:** Idle fullscreen `typo` interactive editor with mock OpenAI provider configured.
- **Keyboard path:** Type line 1 → `Shift+Enter` → type line 2 → `Ctrl+J` → type line 3 → `Ctrl+A` → `Alt+Right` → `Alt+Right` → `Ctrl+K` → `Ctrl+E` → `Ctrl+U` → `Ctrl+Y` → `Ctrl+-` → bracketed paste (`\x1b[200~...\x1b[201~`) → `Enter`.
- **Preconditions:**
  - Interactive `typo` session running in a Kitty-capable or `modifyOtherKeys`-capable PTY (so `Shift+Enter` is distinguishable from `Enter`; `Ctrl+J` works universally).
  - Mock OpenAI server records the exact `messages[...].content` received on submission so paste expansion can be verified.
- **Steps:**
  1. Type `Refactor the parser module:` and press `Shift+Enter` to insert a newline without submitting.
  2. Type `- preserve existing error variants` and press `Ctrl+J` to insert a third line.
  3. Type `temporary draft note keep this tail` on line 3.
  4. Press `Ctrl+A` to jump to the start of line 3, then press `Alt+Right` twice to move word-by-word past `temporary draft`.
  5. Press `Ctrl+K` (`tui.editor.deleteToLineEnd`) to kill ` note keep this tail` into the kill ring; verify only `temporary draft` remains on line 3.
  6. Press `Ctrl+E` to confirm cursor is at end-of-line, then press `Alt+Left` to step back to `draft`.
  7. Press `Ctrl+U` (`tui.editor.deleteToLineStart`) to kill the prefix of line 3 into the kill ring, leaving line 3 empty.
  8. Press `Ctrl+Y` (`tui.editor.yank`) to paste the most recently killed text back into line 3.
  9. Press `Ctrl+-` (`tui.editor.undo`) repeatedly to verify the undo stack reverts the yank and prior kill cleanly.
  10. Send a bracketed paste (`\x1b[200~` + 12-line stack trace or >1,000-character payload + `\x1b[201~`) into the editor.
  11. Verify the paste collapses inline into a compact token `[paste #1 +11 lines]` (or `[paste #1 <N> chars]` for single-line pastes `> 1000` chars) rather than flooding the prompt box.
  12. Press `Left`/`Right` across the `[paste #1 +11 lines]` marker and verify cursor movement treats the paste token cleanly without corrupting its syntax; then press `Enter` to submit.
  13. Verify the mock OpenAI server receives the full expanded multi-line prompt containing the complete pasted stack trace (not the literal `[paste #1 ...]` placeholder).
- **Ideal path:** Multi-line composition, word/line navigation, kill-ring operations, undo snapshots, and bracketed paste collapsing all operate smoothly without flicker or premature submission, and submission expands every `[paste #N ...]` marker into its original content.
- **Alternate paths:**
  - **Backslash newline (`\` + `Enter`):** Typing `\` immediately before `Enter` inserts a literal newline even in legacy terminals that cannot distinguish `Shift+Enter`.
  - **Kill-ring cycling (`Alt+Y`):** Performing two distinct non-adjacent kills (`Ctrl+K`, move, `Ctrl+U`), yanking with `Ctrl+Y`, and pressing `Alt+Y` (`tui.editor.yankPop`) replaces the yanked span with the earlier kill-ring entry.
  - **Word deletion & character jump:** Using `Ctrl+W` / `Alt+Backspace` (delete word backward), `Alt+D` / `Alt+Delete` (delete word forward), and `Ctrl+]` / `Ctrl+Alt+]` (`jumpForward` / `jumpBackward` to a typed character) inside a multi-line draft.
  - **External editor (`Ctrl+G`):** Pressing `Ctrl+G` opens the current multi-line draft in `$VISUAL`/`$EDITOR` (or `externalEditor` setting) and loads edits back into the prompt box upon editor exit.
  - **Multiple pastes:** Pasting two large snippets produces `[paste #1 ...]` and `[paste #2 ...]`; deleting `[paste #1 ...]` renumbers remaining markers or keeps valid expansion for `[paste #2 ...]`.
- **Edge cases:**
  - Deleting a `[paste #1 ...]` token with `Backspace` removes the entire marker cleanly and renumbers subsequent `[paste #2 ...]` markers to `[paste #1 ...]`.
  - Typing a literal `[paste #99]` string that was never pasted does not crash cursor motion or submission and is sent verbatim.
  - If `Ctrl+G` fails (e.g., `$EDITOR` points to a non-existent binary), Typo reports `External editor failed: ...` while preserving the existing in-editor draft intact.
  - Long multi-line drafts exceeding editor viewport height scroll smoothly inside the bordered editor box without overlapping the footer.
- **Walk mode:** Automated PTY walk verifying cursor/line state after each keystroke sequence, capturing the rendered `[paste #1 +11 lines]` token, and asserting the mock OpenAI HTTP request body contains the fully expanded text.

---

#### [STORY-016] Autocomplete Menus: Slash Commands, Argument Completion, `@` File Mentions & `Tab` Paths

- **Source ID:** `TMP-03-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer navigating an unfamiliar repository who wants to quickly switch theme/thinking level and attach workspace files without typing full paths.
- **Goal:** Use Typo's interactive autocomplete popup for `/` slash commands, slash command arguments (`/theme `, `/thinking `), `@` recursive workspace file mentions (including paths with spaces), explicit `Tab` path completion, and `Esc` dismissal.
- **Entry:** Idle fullscreen `typo` session inside a workspace containing `src/main.rs`, `docs/design notes.md`, `target/ignored.txt` (gitignored), and a mock model with reasoning levels (`off`, `minimal`, `low`, `medium`, `high`).
- **Keyboard path:** Type `/` → `Down` → `Esc` → type `/th` → `Tab` → type `no` → `Enter` → type `/thinking ` → `Down` → `Enter` → type `Explain @des` → `Tab` → type ` and ./src/` → `Tab` → `Enter`.
- **Preconditions:**
  - Workspace has `.gitignore` excluding `target/`, plus files `src/main.rs`, `src/lib.rs`, and `docs/design notes.md` (path containing a space).
  - Active model descriptor advertises reasoning support so `/thinking ` yields level suggestions.
  - Mock OpenAI server accepts the final prompt.
- **Steps:**
  1. Type `/` on an empty prompt. Verify the autocomplete popup opens automatically below/above the editor showing built-in slash commands (`settings`, `provider`, `setup`, `theme`, `help`, `model`, `tree`, `thinking`, etc.) with descriptions; confirm `/debug` does **not** appear in completion suggestions.
  2. Press `Down` to move highlight to the second item, then press `Esc`. Verify the autocomplete menu closes while leaving `/` intact in the editor.
  3. Clear the draft (`Ctrl+U`), type `/th`, and verify the list fuzzy-filters to `theme` and `thinking`.
  4. Select `theme` and press `Tab` (accept without submitting). Verify the editor updates to `/theme ` and immediately opens argument completion listing themes (`obsidian`, `ember`, `nord`, `paper`, `system`, `dark`, `light`) with descriptions.
  5. Type `no` to filter to `nord`, then press `Enter`. Verify `/theme nord` is applied and submitted immediately, updating the canvas palette and printing `Theme: nord`.
  6. Type `/thinking ` (with trailing space). Verify the argument completion popup lists the active model's available thinking levels (`off`, `minimal`, `low`, `medium`, `high`, etc.).
  7. Navigate to `high` with `Down` and press `Enter`. Verify Typo submits `/thinking high`, prints `Thinking level: high`, and updates the footer right side with `• high`.
  8. Type `Review @des` and wait `> 20 ms` (async file-search debounce). Verify the `@` file-mention popup displays `docs/design notes.md` and omits gitignored `target/ignored.txt`.
  9. Press `Tab` to accept the mention. Verify the path containing a space is auto-quoted (e.g., `@"docs/design notes.md"`) so token boundaries remain unambiguous.
  10. Continue typing ` alongside ./src/m` and press `Tab` explicitly. Verify filesystem path completion auto-applies the single matching path `./src/main.rs` without requiring a second confirmation keystroke.
  11. Press `Enter` to send the prompt and confirm the mock server receives the completed text.
- **Ideal path:** All three completion modes (`/`, `@`, and explicit `Tab` filesystem paths) filter responsively, respect `.gitignore`, auto-quote paths with spaces, distinguish `Tab` (insert) from `Enter` (insert + submit for `/`), and dismiss cleanly with `Esc`.
- **Alternate paths:**
  - **Slash argument completion for `/model ` and `/login `:** Typing `/model ` fuzzy-matches available (or scoped) models by ID/provider/name; typing `/login ` fuzzy-matches supported provider auth entries.
  - **Extension & skill commands in `/`:** When skills or extensions are loaded, `/` shows `/skill:<name>` and extension commands annotated with scope tags (`[u]`, `[p]`, `[t]`, `[u:npm:...]`).
  - **Tilde path completion (`~/`):** Typing `~/` and pressing `Tab` completes paths relative to the user's home directory.
  - **Explicit `Tab` with multiple matches:** Typing `./src/` and pressing `Tab` opens the path popup listing `lib.rs` and `main.rs` so the user can pick with `Up`/`Down` + `Tab`/`Enter`.
- **Edge cases:**
  - Pressing `Esc` while the popup is open dismisses only the autocomplete menu and does **not** clear the editor draft or trigger `doubleEscapeAction`.
  - Typing a second slash inside a path-like prefix (e.g. `/foo/bar`) suppresses slash-command completion (`command.contains('/')` returns no slash suggestions).
  - Rapidly typing characters after `@` cancels the in-flight background `FileLookup` thread cleanly without stale results overwriting newer keystrokes.
  - Requesting `/thinking ` when the active model does not support reasoning yields no argument suggestions instead of showing invalid levels.
- **Walk mode:** Automated PTY walk in a temporary git workspace with `docs/design notes.md`, `src/main.rs`, `src/lib.rs`, and gitignored `target/ignored.txt`, asserting popup frames, auto-quoted `@` insertion, single-match `Tab` auto-apply, and theme/thinking state transitions.

---

#### [STORY-017] Live Streaming Turn Interaction: Steering, Follow-Up Queue, Dequeue, Mid-Turn `/session` & `/name`, and `Esc` Abort

- **Source ID:** `TMP-03-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer running a slow, multi-step streaming response who wants to redirect the agent mid-flight, queue a follow-up check, inspect token usage and name the session without interrupting the stream, and later abort a runaway turn.
- **Goal:** Exercise every live-turn editor capability while the worker thread streams from a mock OpenAI server: steering (`Enter`), follow-up queuing (`Alt+Enter`), restoring queued messages to the editor (`Alt+Up`), immediate inline `/session` and `/name`, and `Esc` turn abort.
- **Entry:** Active fullscreen `typo` session connected to a controllable mock OpenAI SSE server (with deliberate per-chunk streaming delay, e.g., 150 ms/chunk, or a server-side gate).
- **Keyboard path:** Submit Turn 1 → while streaming: type `/name live-stream-test` + `Enter` → type `/session` + `Enter` → type steering msg + `Enter` → type follow-up msg + `Alt+Enter` → press `Alt+Up` → edit restored text → `Alt+Enter` → allow Turn 1 + follow-up to complete → submit Turn 2 → while streaming: press `Esc` → confirm abort.
- **Preconditions:**
  - Mock OpenAI server supports slow streaming (e.g., 2–3 seconds per turn) and inspects incoming request sequences to verify whether a steering or follow-up message was delivered in a subsequent request.
  - Persistent session file enabled (not `--no-session`) so `/name` and `/session` operate on a live session journal.
- **Steps:**
  1. Type `Walk through the entire authentication flow step by step.` and press `Enter` to start Turn 1.
  2. While Turn 1 is actively streaming (spinner visible, partial output flushing above the editor), type `/name live-stream-test` and press `Enter`.
  3. Verify Typo executes `/name` **immediately** against the live journal without queuing it as steering, writes `Session name set: live-stream-test` above the prompt frame, and updates the session metadata.
  4. Still during Turn 1 streaming, type `/session` and press `Enter`.
  5. Verify Typo immediately prints the live `Session Info` block (Name: `live-stream-test`, File path, ID, message counts, token breakdown, cache status, cost) above the prompt frame while Turn 1 continues streaming uninterrupted.
  6. Type `Focus only on OAuth token refresh.` and press `Enter` (`tui.input.submit` during a live turn).
  7. Verify the prompt frame displays a dim preview row above the editor: `Steering: Focus only on OAuth token refresh.` along with the hint `↳ Alt+Up to edit all queued messages` (or `Option+Up` on macOS).
  8. Type `Then list the unit tests covering refresh expiry.` and press `Alt+Enter` (`app.message.followUp`).
  9. Verify a second dim preview row appears: `Follow-up: Then list the unit tests covering refresh expiry.`.
  10. Type a partial draft `Also check clock skew` (do not submit yet), then press `Alt+Up` (`app.message.dequeue`).
  11. Verify both queued messages are dequeued and restored into the editor ahead of the existing draft, separated by blank lines (`Focus only on OAuth token refresh.\n\nThen list the unit tests covering refresh expiry.\n\nAlso check clock skew`), with the cursor at the end and the dim `Steering:`/`Follow-up:` preview rows cleared.
  12. Press `Ctrl+U` / edit the draft to `List two edge cases for token refresh.` and press `Alt+Enter` to re-queue it as a follow-up.
  13. Wait for Turn 1 to finish streaming; verify the queued follow-up automatically dispatches as the next turn and completes cleanly, and Footer Line 1 now displays `live-stream-test`.
  14. Start a new slow turn (`Generate a 500-line changelog.`) with `Enter`. After the first few tokens stream, press `Esc` (`app.interrupt` → `EditorEvent::AbortTurn`).
  15. Verify streaming stops immediately, the HTTP request is cancelled, the editor returns cleanly to idle with the working indicator cleared, and a subsequent normal prompt succeeds (confirming the abort flag is reset before the next prompt).
- **Ideal path:** All mid-turn interactions execute smoothly without deadlocking or corrupting screen layout: `/name` and `/session` answer immediately from the live journal, `Enter` queues steering, `Alt+Enter` queues follow-ups, `Alt+Up` restores queued messages ahead of any in-progress draft, and `Esc` cleanly aborts a live turn without poisoning future turns.
- **Alternate paths:**
  - **Deferred built-in commands mid-turn:** Submitting a non-immediate built-in like `/theme nord` or `/copy` with `Enter` during streaming does not join the steering queue; instead it queues into `pending_commands` and executes automatically as soon as the turn finishes.
  - **Mid-turn `/exit`, `/quit`, `/q`:** Submitting `/exit` (or `/quit`, `/q`) while streaming aborts the active turn immediately and shuts down Typo cleanly.
  - **Mid-turn `Alt+Enter` on a built-in command:** Submitting a built-in command with `Alt+Enter` treats it as a follow-up prompt rather than executing it immediately (whereas extension commands still run concurrently on a background thread).
  - **Prompt templates & `/skill:*` mid-turn:** Submitting a prompt template or `/skill:<name>` while streaming queues it as a normal steering/follow-up user prompt rather than bypassing the queue.
  - **Retry backoff abort:** If the mock server returns HTTP 429/500 triggering retry backoff with a live countdown, pressing `Esc` cancels the retry backoff without wiping the current editor draft.
- **Edge cases:**
  - Pressing `Alt+Up` when no steering or follow-up messages are queued shows the status notice `No queued messages to restore` and leaves the editor draft untouched.
  - Aborting a turn via `Esc` while messages are still sitting in the steering/follow-up queue restores those remaining queued messages back into the editor draft rather than silently dropping them.
  - Calling `/name` with no argument during a live turn prints the current name (or `Usage: /name <name>` if unnamed) immediately without interrupting streaming.
  - Typing in the editor while chunks flush rapidly does not lose characters or misplace the cursor (`sync_draft` preserves cursor position across frame repaints).
- **Walk mode:** Automated PTY walk against a deterministic mock SSE server with controllable chunk pacing (e.g., 150 ms per chunk or HTTP release endpoint), asserting live-frame preview lines (`Steering:`, `Follow-up:`, `Session name set:`), restored editor buffer order, JSONL `stopReason: "aborted"` on the aborted turn, and clean recovery on the post-abort turn.

---

#### [STORY-018] Inline Shell Execution (`!` vs `!!`) & `Esc` Draft Clearing

- **Source ID:** `TMP-03-5`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer checking git status and inspecting local environment state directly from the Typo prompt while controlling what gets sent to the LLM.
- **Goal:** Run an inline shell command recorded in conversation context (`!<cmd>`), run a private shell command excluded from context (`!!<cmd>`), verify the distinction in the session transcript and subsequent LLM request, and clear an aborted `!` draft with `Esc`.
- **Entry:** Idle fullscreen `typo` session in a git repository with a mock OpenAI provider that logs outgoing `messages`.
- **Keyboard path:** Type `!git status -s` → `Enter` → type `!!echo SECRET_LOCAL_NOTE` → `Enter` → type `!rm -rf` → `Esc` → type `What shell output did you see?` → `Enter`.
- **Preconditions:**
  - Workspace has at least one untracked file (e.g., `scratch.txt`) so `git status -s` outputs `?? scratch.txt`.
  - Mock OpenAI server records the full JSON `messages` array sent on the next LLM turn so the test can verify inclusion/exclusion.
- **Steps:**
  1. In the idle editor, type `!git status -s` and press `Enter`.
  2. Verify Typo executes `git status -s` in the session workspace, streams its output (`?? scratch.txt`) into the transcript, and records a `bashExecution` message in the session JSONL with `command: "git status -s"`, `output`, `exitCode: 0`, and **not** excluded from context.
  3. Next, type `!!echo SECRET_LOCAL_NOTE` and press `Enter`.
  4. Verify Typo executes the command and displays `SECRET_LOCAL_NOTE` in the transcript, while recording the `bashExecution` entry with `"excludeFromContext": true`.
  5. Type `!dangerous_typo_cmd` in the editor (do not press `Enter`), then press `Esc`.
  6. Verify `Esc` immediately clears the `!` bash draft from the editor without executing anything and without opening the double-`Esc` tree/fork overlay.
  7. Type `What shell output did you see?` and press `Enter` to trigger an LLM turn against the mock provider.
  8. Inspect the outgoing HTTP payload recorded by the mock OpenAI server: confirm the `git status -s` command and `?? scratch.txt` output **are** present in the projected conversation context, while `echo SECRET_LOCAL_NOTE` and `SECRET_LOCAL_NOTE` **are omitted**.
- **Ideal path:** Both `!` and `!!` run immediately in the workspace and stream output to the user, `!<cmd>` enriches the LLM's context while `!!<cmd>` stays strictly local, and `Esc` safely cancels any `!` draft.
- **Alternate paths:**
  - **Aborting a running `!` command:** Running `!sleep 10` and pressing `Esc` / `Ctrl+C` cancels the child process, resets `sink.cancel`, and records `cancelled: true` on the `bashExecution` entry without terminating Typo.
  - **Non-zero exit code:** Running `!false` or `!ls nonexistent_file` displays stderr/output and records the non-zero `exitCode` cleanly, returning focus to the editor.
  - **Multi-line / large output truncation:** Running a command that prints thousands of lines truncates the rendered/context output and records `truncated: true` + `fullOutputPath` pointing to the spill file.
- **Edge cases:**
  - Submitting bare `!` or `!!` (with only whitespace after the bang) does **not** execute an empty shell command (`script.is_empty()` returns `Ok(false)`).
  - Pressing `Esc` on a `!!` draft also clears the draft identically to `!`.
  - Pressing `Esc` twice within `500 ms` on an **empty** editor (after clearing the `!` draft) triggers `doubleEscapeAction` (`tree` by default, or `fork`/`none` per settings), whereas the first `Esc` on a non-empty `!` draft only clears the draft.
- **Walk mode:** Automated PTY walk + inspection of the session `.jsonl` file (asserting `role: "bashExecution"` and `excludeFromContext`) and the mock OpenAI server's captured request payload.

---

#### [STORY-019] Fullscreen Viewport Navigation, Transcript Search, Mouse Selection & Output/Thinking Toggles

- **Source ID:** `TMP-03-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Developer reviewing a long multi-turn debugging session containing tool executions and reasoning blocks inside fullscreen mode.
- **Goal:** Scroll across a tall transcript, jump directly between user prompts, search the rendered transcript across wrapped lines with `Ctrl+Shift+F`, toggle tool output expansion (`Ctrl+O`) and thinking block visibility (`Ctrl+T`), and copy highlighted transcript text.
- **Entry:** Fullscreen `typo` session populated with at least 4 user/assistant turns (exceeding terminal height), including a mock assistant turn with a `thinking`/reasoning block and a built-in tool call (`read` or `bash`) producing multi-line tool output.
- **Keyboard path:** `PageUp` → `PageDown` → `Home` → `End` → `Ctrl+Up` → `Ctrl+Up` → `Ctrl+Down` → `Ctrl+Shift+F` → type query → `Enter` → `Shift+Enter` → `Esc` → `Ctrl+O` → `Ctrl+O` → `Ctrl+T` → `Ctrl+T`.
- **Preconditions:**
  - Fullscreen mode (`--tui-mode fullscreen`, default) in an `80x24` or `100x28` TTY.
  - Transcript exceeds 2 screenfuls and contains a distinctive phrase wrapped across two terminal rows (e.g., `needle phrase across wrap boundary`), a reasoning/thinking block, and a multi-line tool result (`read` on a 40-line file).
- **Steps:**
  1. After the multi-turn transcript settles at the bottom, press `PageUp` (`tui.altScreen.pageUp`). Verify the viewport scrolls upward by a page, detaches auto-follow, and displays the transient scrollbar (when `fullscreenScrollbar` is `auto`).
  2. Press `PageDown` (`tui.altScreen.pageDown`) to scroll back down by a page.
  3. Press `Home` (`tui.altScreen.top`) to jump to the very top of the transcript (Welcome Card visible), then press `End` (`tui.altScreen.bottom`) to snap back to the latest output.
  4. Press `Ctrl+Up` (`tui.altScreen.previousPrompt`) twice to jump directly to earlier user prompt anchors, then press `Ctrl+Down` (`tui.altScreen.nextPrompt`) to jump forward to the next user prompt.
  5. Press `Ctrl+Shift+F` (`tui.altScreen.search`) to open the fullscreen transcript search bar; verify the hardware cursor moves into the search input.
  6. Type a query that matches multiple occurrences (including one split across a line wrap, exercising whitespace-folded corpus search in `transcript_search.rs`). Verify the search bar displays `<current>/<total>` (e.g., `1/3`) and highlights matching cells in the viewport.
  7. Press `Enter` (or `Ctrl+G`, `tui.altScreen.searchNext`) to advance to match `2/3` and scroll the viewport to keep the match visible; press `Shift+Enter` (or `Ctrl+Shift+G`, `tui.altScreen.searchPrevious`) to step back to `1/3`.
  8. Press `Esc` (`tui.altScreen.searchClose`) to close the search overlay and return cursor focus to the prompt editor.
  9. Press `Ctrl+O` (`app.tools.expand`) to toggle tool output expansion. Verify the transcript immediately redraws with full tool output expanded and prints `Tool output: expanded`. Press `Ctrl+O` again to collapse and print `Tool output: collapsed`.
  10. Press `Ctrl+T` (`app.thinking.toggle`) to toggle thinking block visibility. Verify Typo persists `hideThinkingBlock` in global `settings.json`, redraws the transcript hiding the reasoning block, and prints `Thinking blocks: hidden`. Press `Ctrl+T` again to restore visibility (`Thinking blocks: visible`).
- **Ideal path:** All fullscreen navigation keys, prompt-to-prompt jumps, case-insensitive whitespace-folded transcript search, and live transcript redraws for `Ctrl+O` / `Ctrl+T` work seamlessly without visual corruption or losing the active editor draft.
- **Alternate paths:**
  - **Prompt jump aliases:** `Ctrl+Shift+Up` and `Ctrl+Shift+Down` perform the same previous/next user-prompt jumps as `Ctrl+Up` and `Ctrl+Down`.
  - **Toggle search off with `Ctrl+Shift+F`:** Pressing `Ctrl+Shift+F` a second time while search is open closes the search bar just like `Esc`.
  - **Editing inside the search bar:** Using `Backspace`, `Ctrl+W`, `Ctrl+U`, `Ctrl+K`, `Alt+Left`/`Alt+Right`, `Home`/`End`, `PageUp`/`PageDown`, or bracketed paste inside the search bar updates results live.
  - **Mouse wheel & drag selection:** Scrolling with the SGR mouse wheel scrolls the viewport; dragging across transcript cells highlights the selection; releasing copies automatically (when `fullscreenCopyOnSelect: true`) or pressing `Ctrl+X` copies the selected text (when `fullscreenCopyOnSelect: false`), flashing reverse-video ` Copied! ` on screen.
- **Edge cases:**
  - Searching for a term absent from the transcript displays `No matches` in the search bar without moving the viewport unpredictably.
  - Pressing `Ctrl+Shift+F` in `--tui-mode regular` is a no-op (fullscreen search is only active when a fullscreen `Viewport` exists).
  - Querying with extra spaces or mixed case (e.g., `NEEDLE   PHRASE`) still matches wrapped multi-row text because `normalize_search_query` and `build_search_corpus` fold whitespace and match case-insensitively.
  - Toggling `Ctrl+T` on a corrupt `settings.json` surfaces an error cleanly via `eprintln!` rather than silently overwriting the broken file.
- **Walk mode:** Automated PTY walk in fullscreen mode (`80x24`) seeded with a pre-built multi-turn session fixture (via `--session <fixture.jsonl>` containing thinking + tool calls), capturing rendered frames for scroll offsets, `1/N` / `No matches` search bar states, `Tool output: expanded`/`collapsed`, `Thinking blocks: hidden`/`visible`, and verifying `settings.json` persistence of `hideThinkingBlock`.

---

#### [STORY-020] Built-In Help, Hotkeys, `/debug`, Custom `keybindings.json` + `/reload` & Unknown Command Handling

- **Source ID:** `TMP-03-7`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `03-interactive-conversation-and-editor`
- **Persona:** Power user discovering Typo's built-in commands, customizing keybindings in `keybindings.json`, capturing a debug dump, and verifying typo-safe error handling for unknown slash commands.
- **Goal:** Use `/help`, `/?`, `/hotkeys`, and `/debug`; edit `keybindings.json` and hot-reload it via `/reload` without restarting Typo; and verify how unknown `/cmd` inputs behave both when no model is configured and when a model is active.
- **Entry:** Interactive `typo` session launched first with **no configured model/API key**, and then with a configured mock OpenAI provider.
- **Keyboard path:** Type `/help` → `Enter` → type `/?` → `Enter` → type `/hotkeys` → `Enter` → type `/bogus` → `Enter` → type `//not-a-cmd` → `Enter` → write `keybindings.json` → type `/reload` → `Enter` → type `/hotkeys` → `Enter` → type `/debug` → `Enter`.
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` with no `auth.json` and no `models.json` initially (no active model).
  - For Phase B (with model active), either configure a mock provider or launch a second session pointing at a mock OpenAI server.
- **Steps:**
  1. Launch `typo` with no configured credentials/models. Confirm the Welcome Card shows `Model: not set — run /provider or /login` and Footer Line 2 shows `no-model` in warning style.
  2. Type `/help` and press `Enter`. Verify Typo prints the three categorized sections: **Setup & Appearance**, **Session & Navigation**, and **Utilities** (including `/hotkeys`, `/reload`, `/exit, /quit, /q`).
  3. Type `/?` and press `Enter`. Verify it produces the identical slash-command quick reference.
  4. Type `/hotkeys` and press `Enter`. Verify Typo prints `Keyboard Shortcuts` grouped by **Navigation**, **Editing**, **Other**, plus `/`, `!`, and `!!` reference lines, showing default bindings (with `Option` rendered for `Alt` on macOS).
  5. Type `/bogus` and press `Enter` while no model is active. Verify Typo intercepts the unknown slash command locally and prints the warning:
     `Unknown command "/bogus". Type /help to see commands, /provider to add a model, or /exit to quit.`
  6. Edit `<TYPO_AGENT_DIR>/keybindings.json` on disk to add a custom override (e.g., rebinding `tui.editor.deleteToLineStart` or binding `app.session.new` to `"ctrl+alt+n"`).
  7. Back in the running session, type `/reload` and press `Enter`. Verify Typo reloads `keybindings.json`, extensions, skills, prompts, themes, `models.json`, and context files, redraws the fullscreen transcript, and displays `Reloaded keybindings, extensions, skills, prompts, themes, and context files`.
  8. Run `/hotkeys` again and confirm the updated keybinding from `keybindings.json` is immediately reflected in the printed shortcut list and works live in the editor.
  9. Type `/debug` and press `Enter`. Verify `<TYPO_AGENT_DIR>/pi-debug.log` is created and contains the timestamp header, `Terminal: <W>x<H>`, `Total lines: <N>`, `=== All rendered lines with visible widths ===` (`[i] (w=...) ...`), and `=== Agent messages (JSONL) ===`.
  10. Now repeat `/bogus` in a session **with** an active mock OpenAI model: verify `/bogus` is **not** blocked by the no-model guard and instead falls through to the prompt/extension pipeline (reaching the mock server as a user prompt if no extension handles it).
- **Ideal path:** Help and discovery commands render cleanly, `/debug` writes a complete layout + message snapshot to `pi-debug.log`, `/reload` hot-applies `keybindings.json` without restarting, and unknown `/cmd` gives an actionable recovery message when unconfigured while preserving pass-through when a model is active.
- **Alternate paths:**
  - **Legacy keybinding auto-migration:** Placing a legacy Pi key name (such as `"selectUp"`) in `keybindings.json` and running `/reload` migrates it to `"tui.select.up"` cleanly.
  - **Regular TUI mode `/reload`:** In `--tui-mode regular`, `/reload` prints ` Reloaded keybindings, extensions, skills, prompts, themes, and context files` directly to stdout rather than via fullscreen status redraw.
  - **Extension overriding `/help` or `/?`:** If an active JS/TS extension registers `/help` or `/?`, built-in `print_slash_help()` yields to the extension command.
- **Edge cases:**
  - Submitting `//bogus` (double leading slash) when no model is configured is **not** treated as an unknown slash command (`!trimmed.starts_with("//")`) and proceeds to prompt handling (returning the missing-API-key error rather than `Unknown command`).
  - Passing unexpected trailing arguments to `/help foo`, `/hotkeys foo`, or `/reload foo` does not match the bare built-in guard (`arg.trim().is_empty()` or `line.trim() == ...`) and falls through cleanly.
  - If `models.json` is corrupt when `/reload` runs, Typo surfaces `models.json error: ...` alongside the reload notice without crashing the session.
  - If `<TYPO_AGENT_DIR>` is unwritable when `/debug` runs, Typo prints `Could not write debug log: ...` and keeps the interactive session alive.
- **Walk mode:** Automated PTY walk split into unconfigured-agent and mock-provider sub-runs, asserting stdout/screen contents for `/help`, `/?`, `/hotkeys`, `Unknown command "/bogus"`, hot-reloaded `keybindings.json` behavior, and file contents of `<TYPO_AGENT_DIR>/pi-debug.log`.

---

### Topic 04 — Sessions, Tree Navigation, Compaction & Sharing (`04-sessions-branching-and-export` — `STORY-021`–`STORY-026`)

#### [STORY-021] Named Persistent Session Lifecycle, Live Stats, Reset & In-Memory Mode

> **Stale (2026-12-05):** `/new` and `/clear` both print `New session started` now (not `New session` / `Started new session`) (`src/interactive.rs:1946-1948`). See `STORY-062`.

- **Source ID:** `TMP-04-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Backend Rust engineer working on a payment-service refactor who wants isolated, inspectable sessions per ticket and an ephemeral scratchpad for quick one-off questions.
- **Goal:** Start a named session in a custom session directory with a deterministic ID, inspect live stats and rename it mid-turn, reset cleanly with `/new` and `/clear` while keeping the active model, test `--no-session` in-memory mode, and return to the saved session with `-c` / `--session`.
- **Entry:**
  1. `typo --session-dir ./tmp/sessions --session-id pay-402 -n "Retry backoff audit"`
  2. `typo --no-session`
  3. `typo -c` and `typo --session pay-402`
- **Keyboard path:** Type prompt → `Enter` → (while streaming) `/session` `Enter` → `/name Retry backoff + jitter` `Enter` → (after turn settles) `/new` `Enter` → `/clear` `Enter` → `Ctrl+D` → relaunch with `-c` / `--session`
- **Preconditions:**
  - Authenticated provider and default model configured (e.g., `anthropic/claude-sonnet-4-5`).
  - Current working directory is `/work/payments-api` with `./tmp/sessions` writable and containing no prior `pay-402` session.
- **Steps:**
  1. Launch `typo --session-dir ./tmp/sessions --session-id pay-402 -n "Retry backoff audit"`. Typo creates a Pi v3 JSONL session file inside `./tmp/sessions/` with ID `pay-402`, writes the initial `session_info` display name, and displays `Retry backoff audit` in footer Line 1 beside the cwd and git branch.
  2. Submit a prompt asking Typo to audit `src/retry.rs`. While the assistant turn is actively streaming, type `/session` and press `Enter`. Typo answers **immediately** from the live session journal (without waiting for the turn to settle), printing `Session Info`, `Name: Retry backoff audit`, `File: <abs>/tmp/sessions/...`, `ID: pay-402`, `Messages` (`Total`, `User`, `Assistant`, `Tools: N calls, M results`), `Tokens` (`Input`, `Cached (%)`, `Cache write`, `Output`), cache warming status, and cost breakdown.
  3. Still mid-turn, type `/name Retry backoff + jitter` and press `Enter`. Typo immediately updates the live session journal and prints `Session name set: Retry backoff + jitter`; footer Line 1 updates to the new name.
  4. Once the turn finishes, run `/name` with no arguments to verify it prints `Session name: Retry backoff + jitter`.
  5. Run `/new`. Typo fires `session_before_switch`, creates a fresh session in the same `./tmp/sessions` directory preserving the active provider and model (`anthropic/claude-sonnet-4-5`), clears the session name, and prints `New session`. Verify `/name` with no arguments now prints `Usage: /name <name>`.
  6. Run `/clear` (assuming no extension overrides `/clear`). Typo again fires `session_before_switch`, starts another fresh session preserving provider/model and session dir, and prints `Started new session`.
  7. Exit with `Ctrl+D` on the empty editor and launch `typo --no-session`. Run `/session` and verify `File: In-memory` appears and no `.jsonl` file is created on disk. Run `/new` and confirm the replacement session remains in-memory (`File: In-memory`).
  8. Exit and run `typo --session-dir ./tmp/sessions -c` to continue the latest session in `./tmp/sessions` for `/work/payments-api`, then exit and run `typo --session-dir ./tmp/sessions --session pay-402` to reopen the exact earlier session by ID prefix (or by full `.jsonl` path).
- **Ideal path:** Deterministic `--session-id` and `--session-dir` store the transcript where expected; `/session` and `/name` respond immediately even during streaming; `/new` and `/clear` reset conversation history without losing the active model or storage directory; `--no-session` stays strictly in memory across `/new`; and `-c` / `--session` reliably restore prior sessions.
- **Alternate paths:**
  - **Cross-project `--session <id>`:** Running `typo --session pay-402` from a different project directory resolves the session in another project and prompts: `Session found in different project: /work/payments-api` / `Fork this session into current directory? [y/N]`. Answering `y` switches internally to a fork into the current directory; pressing `Enter` or `n` prints `Aborted.` and exits cleanly.
  - **Extension-overridden `/clear`:** If a loaded JS/TS extension registers its own `/clear` command, Typo yields `/clear` to the extension instead of running the built-in reset, while `/new` remains built-in.
  - **Environment-configured session dir:** Setting `TYPO_SESSION_DIR` (or fallback `PI_CODING_AGENT_SESSION_DIR`) or `sessionDir` in `settings.json` sets the storage directory without passing `--session-dir`.
- **Edge cases:**
  - Reusing an existing ID via `typo --session-dir ./tmp/sessions --session-id pay-402` when that session already exists returns `Session already exists with id 'pay-402'`.
  - Combining `--session-id` with `--session`, `--continue`, or `--resume` exits immediately with `Error: --session-id cannot be combined with ...`.
  - Passing whitespace-only `-n "   "` fails startup with `Error: --name requires a non-empty value`.
  - Passing an unknown prefix to `--session nonexistent-999` prints `No session found matching 'nonexistent-999'`.
  - If a `session_before_switch` extension hook returns `{ cancel: true }`, `/new` and `/clear` abort cleanly and print `New session cancelled`.
- **Walk mode:** `CLI + Interactive TUI (Fullscreen)`

---

#### [STORY-022] Searching, Organizing, Pruning & Resuming Sessions in the `/resume` (`-r`) Picker

> **Stale (2026-12-05):** selected rows use `›` (was `>`), each row shows `N msgs  <age>` on the right (and the folder in `All folders` at width >= 76), the current session is accent-coloured and named sessions warning-coloured, empty lists use Pi's hint copy, and `Ctrl+D` removes the row in place (`src/session_picker.rs:1823-1960`). See `STORY-059`.

- **Source ID:** `TMP-04-2`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Staff engineer juggling six repositories and dozens of past debugging threads who needs to locate an old migration thread, clean up stale drafts, rename an active session, and reopen a session whose temporary worktree folder was deleted.
- **Goal:** Exercise every filter, sort, display toggle, inline rename, guarded deletion, and missing-workspace fallback in the interactive Session Picker via both `typo -r` and in-session `/resume`.
- **Entry:**
  1. `typo -r` (startup picker)
  2. `/resume` from inside an active interactive session
- **Keyboard path:** `typo -r` → `Tab` → `Ctrl+S` → `Ctrl+N` → `Ctrl+P` → type `re:pg_stat|vacuum` → `Ctrl+U` → type `"deadlock fix"` → `Ctrl+W` → `Esc` → (inside active session) `/resume` → `Ctrl+R` → edit name → `Enter` → `Ctrl+D` on active session → `Down` → `Ctrl+D` → `Enter` → select deleted-cwd session → `Enter` → `Enter` (`Yes`)
- **Preconditions:**
  - Multiple saved sessions exist across `/work/service-a` (including threaded parent/child forked sessions, named and unnamed sessions, and an empty `(no messages)` session) and `/work/deleted-worktree` (a directory that has since been removed from disk).
  - User is currently in `/work/service-a`.
- **Steps:**
  1. Run `typo -r` from `/work/service-a`. Typo opens the **Resume Session** picker before loading project resources. The header reads `Resume Session (Current Folder)` with `◉ Current Folder | ○ All  Name: All  Order: forks nested` at the right (updated 2026-12-06), with `Search: ` below it, threaded sessions indented under their parent family sorted by most recent descendant activity, and footer hints showing `Tab folders   ^S sort   ^N named   ^P path` and `^D delete` (note: `^R rename` is **not** shown at startup because no session is active yet).
  2. Press `Tab` to toggle scope from `Current folder` to `All folders`; sessions from other repositories (including `/work/deleted-worktree`) load into the list and cursor resets to the top.
  3. Press `Ctrl+S` twice to cycle sort mode from `Threaded` → `Recent` → `Fuzzy` (and once more back to `Threaded`), verifying the header updates and flat vs indented ordering changes accordingly.
  4. Press `Ctrl+N` to toggle `All names` → `Named`, hiding unnamed sessions (those showing their first user message or `(no messages)`). Press `Ctrl+N` again to show all sessions.
  5. Press `Ctrl+P` to toggle file path mode; rows switch from display names/first messages to full `.jsonl` file paths so the engineer can inspect exact storage locations. Press `Ctrl+P` again to restore friendly titles.
  6. Test search modes:
     - Type `re:pg_stat|vacuum` to run a case-insensitive regex filter across session names, paths, and messages.
     - Press `Ctrl+U` to clear the search query.
     - Type `migration "deadlock fix"` to combine fuzzy word matching with an exact whitespace-normalized phrase match.
     - Press `Ctrl+W` to erase the last query word, then `Ctrl+U` to clear.
  7. Press `Esc` to cancel startup selection. Typo prints `No session selected` and exits cleanly without starting a session.
  8. Start a normal session (`typo`), send one message so it is persisted, and run `/resume`. Notice the footer now includes `^R rename` alongside `^D delete`.
  9. Highlight the currently active session and press `Ctrl+R`. The inline **Rename Session** prompt opens prefilled with the current name (if any). Use `Home`/`End`/`Left`/`Right` and `Ctrl+W` to edit it to `Active triage`, then press `Enter`. The picker rescans and displays `Active triage` immediately (and updates the live active session name).
  10. Still highlighting the active session, press `Ctrl+D` to attempt deletion. Typo checks file identity (`dev`/`ino` on Unix, volume serial + file index on Windows), rejects the deletion, and displays `Cannot delete the currently active session` in the picker status line.
  11. Press `Down` to select an obsolete inactive session and press `Ctrl+D`. Typo prompts `Delete <path>?` inline. Press `Enter` to confirm. Typo prefers the `trash` CLI (printing `Session moved to trash`) and falls back to `fs::remove_file` (`Session deleted`) if `trash` is unavailable, then rescans the list.
  12. Press `Tab` to switch to `All folders`, select the session originally recorded in `/work/deleted-worktree`, and press `Enter`. Because the recorded cwd no longer exists, Typo opens the **Session cwd not found** dialog: `cwd from session file does not exist / /work/deleted-worktree / continue in current cwd / /work/service-a` with choices `Yes` / `No`.
  13. Select `Yes` and press `Enter`. Typo loads the session in `/work/service-a`, redraws the transcript, and prints `Resumed session in current cwd`.
- **Ideal path:** The engineer filters across all folders with regex and quoted phrases, inspects file paths, renames a session inline, safely prunes an obsolete transcript while blocked from deleting the active one, and smoothly falls back to the current directory when resuming a session from a removed worktree.
- **Alternate paths:**
  - **Startup missing-cwd dialog:** Selecting the `/work/deleted-worktree` session directly from `typo -r` shows the same missing-cwd message with `Continue` / `Cancel` options instead of `Yes` / `No`; choosing `Cancel` exits startup without opening the session.
  - **In-session `No` on missing cwd:** Selecting `No` (or pressing `Esc`) in the `Session cwd not found` dialog aborts the switch, restores the fullscreen transcript, and prints `Resume cancelled`.
  - **Deleting with `Ctrl+Backspace`:** Pressing `Ctrl+Backspace` deletes the highlighted session only when the search query is empty (`DeleteSessionIfQueryEmpty`); when a query is present, it avoids accidentally deleting a session while editing search text.
  - **Renaming an inactive session:** Pressing `Ctrl+R` on a non-active session loads that `.jsonl` file, appends the `session_info` rename entry on disk, and refreshes the picker without switching away from the active session.
- **Edge cases:**
  - Typing an incomplete/invalid regex like `re:[` displays `No matching sessions` cleanly without crashing.
  - Submitting an empty or whitespace-only name in the `Rename Session` input is ignored until non-empty text is entered or `Esc` cancels.
  - If the target `.jsonl` file is replaced on disk while the delete confirmation prompt is open, Typo detects the identity mismatch and aborts with `Session file changed during confirmation` (or `Session file changed while moving it to trash`).
  - If a `session_before_switch` extension hook cancels the resume, Typo prints `Resume cancelled` and remains in the existing session.
- **Walk mode:** `CLI + Interactive TUI (Fullscreen)`

---

#### [STORY-023] Branching, Labeling, Filtering & Summarizing Handoffs in the `/tree` Browser

> **Stale (2026-12-05):** the footer now has a second line `Ctrl+←/Ctrl+→ branch   Shift+L label   Shift+T label time   Ctrl+O filter`, and tool-result rows name the call they answered even with reused call ids (`src/terminal.rs:995-1000`, `src/interactive/tree.rs:24-95`). See `STORY-060`.

- **Source ID:** `TMP-04-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Systems developer exploring two competing caching architectures (LRU vs S3-FIFO) inside a single long session who wants to label checkpoints, prune noisy tool outputs while browsing, fold dead-end branches, and carry a tailored summary back to an earlier decision point.
- **Goal:** Open `/tree` via both the double-`Esc` shortcut and slash command, navigate/fold branches, toggle timestamps and filter modes, add/remove labels, copy a node's text, and switch branches both with and without custom LLM branch summarization.
- **Entry:** Empty prompt editor in a multi-branch interactive session → press `Esc` twice within 500ms (or type `/tree` `Enter`).
- **Keyboard path:** `Esc` `Esc` → `Ctrl+T` → `Ctrl+U` → `Ctrl+A` → `Ctrl+D` → `Up`/`Down` → `Alt+Left` (fold) → `Alt+Right` (unfold) → `Shift+L` → type `baseline-bench` → `Enter` → `Shift+T` → `Ctrl+L` → `Ctrl+D` → type `lru` → `Esc` → `Up` to branch point → `Ctrl+X` → `Enter` → select `Summarize with custom prompt` → type instructions → submit
- **Preconditions:**
  - Active session has at least 6 turns including tool calls (`toolResult` entries), a model change (`model_change` settings entry), and an existing branch split where the active path is marked with `• `.
  - Default setting `doubleEscapeAction` is `"tree"`, `treeFilterMode` is `"default"`, and `branchSummary.skipPrompt` is `false`.
- **Steps:**
  1. On an empty prompt editor, press `Esc` twice within 500ms. Typo invokes `/tree` and opens the **Session Tree** browser showing `Session Tree   default`, `Search: `, indented branch entries, and `• ` beside every entry on the active path.
  2. Cycle and jump between filter modes to inspect the tree structure:
     - Press `Ctrl+T` (`no-tools`) to hide `toolResult` noise while keeping user/assistant/summary nodes.
     - Press `Ctrl+U` (`user-only`) to scan only user prompts.
     - Press `Ctrl+A` (`all`) to reveal hidden settings entries (`model_change`, `thinking_level_change`, `label`, `session_info`).
     - Press `Ctrl+O` / `Ctrl+Shift+O` to step forward/backward through all five modes, then press `Ctrl+D` to return to `default` (pressing the active mode's shortcut again also toggles back to `default`).
  3. Navigate to a fork node that has multiple child branches and press `Alt+Left` (macOS `Option+Left`, or `Ctrl+Left`). Typo folds its descendants and prefixes the row with `⊞ `. Press `Alt+Left` again on a non-branching child to jump up to the nearest parent fork; press `Alt+Right` (`Option+Right` / `Ctrl+Right`) to unfold `⊞ ` or jump down to the first child fork.
  4. Highlight the pre-experiment benchmark entry and press `Shift+L`. Typo opens the inline input dialog `Label (empty to remove):`. Type `baseline-bench` and press `Enter`. Typo appends a `label` entry to the session, refreshes the tree, and renders `[baseline-bench]` next to the entry.
  5. Press `Shift+T` to toggle label timestamps on; the badge expands to `[baseline-bench · <ISO-timestamp>]`. Press `Ctrl+L` (`labeled-only`) to verify only labeled milestones appear, then press `Ctrl+L` again (or `Ctrl+D`) to return to `default`.
  6. Type `lru` into live search to filter rows by word match across text and labels (folded subtrees automatically expand while searching). Press `Esc` once: Typo clears the search query and folds **without** closing the tree browser. (Pressing `Esc` a second time with an empty query closes `/tree`.)
  7. Highlight an earlier assistant entry (or user entry) on the alternative branch and press `Ctrl+X` to copy that entry's text to the system clipboard.
  8. Press `Enter` on an earlier branch node (not the `*` active leaf). Typo opens the **Summarize branch?** chooser with three options: `No summary`, `Summarize`, and `Summarize with custom prompt`.
  9. Select `Summarize with custom prompt` and press `Enter`. Typo opens the multiline editor titled `Custom summarization instructions`. Enter `Preserve benchmark latency numbers and rejected lock-free assumptions`, then submit.
  10. Typo displays the branch summarization progress status (`Summarizing...`, or `Retrying (N/M) in Xs... (escape to cancel)` if a transient provider error triggers retry backoff). When finished, Typo appends a `branch_summary` entry, navigates the session leaf, rebuilds history and model/thinking loadout for that point in the tree, redraws the transcript, and prints `Navigated to selected point`.
  11. Open `/tree` again, navigate to an earlier **user** message node, select `No summary`, and confirm. Typo rewinds the leaf to that user message's parent and populates the prompt editor draft with that user message's text (provided the editor had no existing draft), ready to revise and resend.
- **Ideal path:** Double-`Esc` gives instant access to the session tree; filtering, folding, labeling, and timestamp toggles keep large trees readable; and switching branches either rewinds cleanly (`No summary`) or injects a focused LLM `branch_summary` capturing insights from the abandoned branch.
- **Alternate paths:**
  - **Skip summary prompt:** When `branchSummary.skipPrompt` is `true` in `settings.json`, pressing `Enter` on a node navigates immediately with no summary chooser.
  - **Removing a label:** Pressing `Shift+L` on a labeled entry, clearing the prefilled text, and pressing `Enter` writes an empty `label` entry that removes the `[label]` badge.
  - **Double-`Esc` configured to `fork` or `none`:** If `doubleEscapeAction` is set to `"fork"` in `/settings`, double-`Esc` opens `/fork` instead of `/tree`; if `"none"`, double-`Esc` does nothing.
  - **Cancelling summarization mid-flight:** Pressing `Esc` while the LLM is generating a branch summary (or during a retry countdown) aborts the request, prints `Branch summarization cancelled`, and returns to the tree browser at the previously selected node.
- **Edge cases:**
  - Running `/tree` in a brand-new empty session prints `No entries in session` and returns to the editor without opening the tree UI.
  - Pressing `Enter` on the already-active `*` leaf closes the browser and prints `Already at this point`.
  - Pressing `Esc` in the `Summarize branch?` dialog returns to the tree browser with the cursor preserved on the same entry rather than exiting `/tree` completely.
  - If an extension's `session_before_tree` hook returns `{ cancel: true }`, Typo prints `Navigation cancelled` and leaves the active leaf unchanged.
- **Walk mode:** `Interactive TUI (Fullscreen)`

---

#### [STORY-024] Spawning Parallel Experiments with `/fork`, `/clone` & CLI `--fork`

- **Source ID:** `TMP-04-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Frontend/CLI developer who has established shared context over five turns and wants to split into separate session files to test two prompt approaches without mutating the original transcript.
- **Goal:** Fork from a prior user message into an editable draft with `/fork`, duplicate the current leaf intact with `/clone`, fork directly from the CLI with `--fork`, and verify empty-session and CLI flag conflict error handling.
- **Entry:**
  1. `/fork` and `/clone` inside an interactive session
  2. `typo --fork <session-id-prefix-or-path>` from the shell
- **Keyboard path:** (empty session) `/fork` `Enter` → `/clone` `Enter` → (after 3 turns) `/clone` `Enter` → `/fork` `Enter` → `Up` (select Message 2 of 3) → `Enter` → edit prefilled draft → `Enter` → `Ctrl+D` → `typo --fork <id>`
- **Preconditions:**
  - Authenticated provider/model active.
  - Starts in a brand-new empty session for step 1, then progresses through 3 user/assistant turns.
- **Steps:**
  1. In a brand-new empty session (before sending any prompt), run `/fork`. Typo prints `No messages to fork from`. Run `/clone`. Typo prints `Nothing to clone yet`.
  2. Complete three user/assistant turns (e.g., Turn 1: repo overview, Turn 2: `Implement parser using regex`, Turn 3: follow-up tests).
  3. Run `/clone`. Typo fires `session_before_fork` (with clone flag), copies the current branch up to the active leaf into a new `.jsonl` session file linked to the parent session, switches into the clone, and prints `Cloned to new session`. The original session file remains untouched at its leaf.
  4. Run `/fork`. Typo opens the **Fork from Message** picker displaying each user message with a `Message N of M` subtitle and the latest message (`Message 3 of 3`) pre-selected.
  5. Press `Up` to highlight `Message 2 of 3` (`Implement parser using regex`) and press `Enter`. Typo fires `session_before_fork`, creates a new branched session whose leaf is the entry immediately preceding Turn 2, switches into the forked session, redraws the transcript (showing only Turn 1), pre-fills the prompt editor draft with `Implement parser using regex` (normalizing `\r\n`/`\r` to `\n` and tabs to 4 spaces), and prints `Forked to new session`.
  6. Edit the prefilled draft to `Implement parser using a recursive-descent tokenizer` and press `Enter` to run the alternative experiment on the new branch.
  7. Exit Typo (`Ctrl+D`), note the original session's ID prefix from the exit resume hint or `/session`, and run `typo --fork <id-prefix>` from the terminal (or `typo --fork ./path/to/session.jsonl`). Typo resolves the source session, creates a brand-new forked `.jsonl` file in the current project's session directory (recording `parentSession`), and opens the interactive TUI ready for new turns without modifying the parent file.
- **Ideal path:** `/clone` creates an exact checkpoint copy at the current leaf; `/fork` rewinds to a chosen prior prompt and loads it straight into the editor for immediate revision; and CLI `--fork` lets the developer branch any saved transcript directly from the shell, while empty sessions fail gracefully with clear messages.
- **Alternate paths:**
  - **Cancelling `/fork` picker:** Pressing `Esc`, `Ctrl+C`, or `Ctrl+D` inside `Fork from Message` returns cleanly to the active session and restores the fullscreen transcript without creating a file.
  - **Cross-project CLI `--fork`:** Running `typo --fork <id-prefix>` for a session belonging to another repository resolves the path directly and forks it into the current working directory without prompting `[y/N]` (unlike `--session`), since forking was explicitly requested.
  - **Wrapping navigation:** Pressing `Down` on the last message in `Fork from Message` wraps to `Message 1 of M` (and `Up` on Message 1 wraps to `Message M of M`).
- **Edge cases:**
  - Combining `--fork` with `--session`, `--continue`, `--resume`, or `--no-session` exits immediately before startup with `Error: --fork cannot be combined with <flags>`.
  - Passing an unmatched selector to `typo --fork deadbeef999` prints `No session found matching 'deadbeef999'`.
  - If an extension's `session_before_fork` hook returns `{ cancel: true }`, `/fork` prints `Fork cancelled` and `/clone` prints `Clone cancelled` without switching sessions.
- **Walk mode:** `Interactive TUI (Fullscreen) + CLI`

---

#### [STORY-025] Manual Context Compaction with Custom Instructions (`/compact`)

- **Source ID:** `TMP-04-5`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** DevOps engineer deep into a long debugging session whose context window utilization in the footer has climbed above 75% (warning color) and who wants to free headroom while preserving exact error stack traces and file paths.
- **Goal:** Trigger manual `/compact` with custom retention instructions, observe progress and token/cost delta feedback, and verify behavior on small or already-compacted sessions.
- **Entry:** Interactive TUI session with substantial conversation history (e.g., 12+ turns and large tool outputs).
- **Keyboard path:** `/compact Keep all failing cargo test names and Dockerfile line numbers verbatim` `Enter` → (inspect output & footer) → `/compact` `Enter`
- **Preconditions:**
  - Active model with a configured context window (e.g., 200k tokens) and `showCacheMissNotices` enabled (default) so compaction cost notices render in the TUI.
  - Footer Line 2 shows elevated context usage (e.g., `78%/200k` highlighted in warning color; `>90%` renders in error color).
- **Steps:**
  1. Type `/compact Keep all failing cargo test names and Dockerfile line numbers verbatim` and press `Enter`.
  2. Typo enables the terminal progress indicator (`set_terminal_progress(true)`), sends the conversation slice and custom instructions to the active model to generate a structured compaction summary, and appends a `compaction` entry to the session transcript.
  3. When compaction finishes, Typo clears the terminal progress indicator and prints the exact token reduction line: `Compacted <tokensBefore> tokens to approximately <estimatedTokensAfter>`.
  4. Because `showCacheMissNotices` is enabled in TUI mode, Typo also emits a formatted compaction usage/cost notice (`Compaction ... $X.XXXX`) via `show_compaction_cost`.
  5. Verify footer Line 2 updates to reflect the sharply reduced context percentage (dropping back below the `70%` warning threshold) and subsequent turns retain the preserved `cargo test` names and `Dockerfile` line numbers from the summary.
  6. Immediately run bare `/compact` (with no custom instructions) before adding new turns. Typo detects no new uncompacted context and reports `Already compacted`.
- **Ideal path:** Custom instructions guide the summary so critical artifacts survive compaction; Typo surfaces both the token delta and compaction cost clearly; and context utilization drops immediately so the debugging session can continue smoothly.
- **Alternate paths:**
  - **Bare `/compact`:** Running `/compact` without arguments uses Typo's default summarization instructions once enough uncompacted messages exist.
  - **Mid-turn submission:** Typing `/compact` and pressing `Enter` while the assistant is still streaming defers `/compact` into `pending_commands` and runs it automatically as soon as the current turn settles (whereas `Alt+Enter` queues it as a follow-up prompt instead).
  - **Auto-compaction:** If the user skips manual `/compact` and context exceeds the auto-compaction threshold (when `compaction.enabled` is `true` in `/settings`), Typo automatically runs compaction (`compaction_start` / `compaction_end`) and retries or continues seamlessly.
- **Edge cases:**
  - Running `/compact` on an empty or very short session returns `Nothing to compact (session too small)` without modifying the transcript.
  - Pressing `Esc` during manual compaction aborts the summarization request, emits a manual compaction failure/aborted event, clears the terminal progress indicator, and leaves the pre-compaction history intact.
  - If `showCacheMissNotices` is turned off in `/settings`, the `Compacted X tokens to approximately Y` line still prints, while the supplementary cost notice is suppressed.
- **Walk mode:** `Interactive TUI (Fullscreen)`

---

#### [STORY-026] Exporting, Importing & Sharing Sessions (`/export`, `--export`, `/import`, `/share`)

- **Source ID:** `TMP-04-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `04-sessions-branching-and-export`
- **Persona:** Tech lead who just completed a root-cause investigation and wants to archive both a readable HTML report and raw JSONL backup, hand the JSONL to a teammate to import locally, and publish a shareable link via Radius or a secret GitHub Gist.
- **Goal:** Export sessions in both `.html` and `.jsonl` formats interactively and via CLI `--export`, import a `.jsonl` transcript with confirmation, and exercise `/share` including missing/unauthenticated `gh` precondition checks.
- **Entry:**
  1. In-session `/export`, `/import`, and `/share`
  2. Headless CLI `typo --export <session.jsonl> [output.html] [--use-theme <theme>]`
- **Keyboard path:** `/export` `Enter` → `/export ./incident-412.jsonl` `Enter` → `/share` `Enter` → `/import ./incident-412.jsonl` `Enter` → `Enter` (`Yes`) → `Ctrl+D` → `typo --export ./incident-412.jsonl ./incident-412.html --use-theme nord`
- **Preconditions:**
  - Active interactive session with completed messages and tool calls.
  - Writable current directory for export outputs.
  - For `/share` tests: test both without a stored Radius token (checking `gh` installed/authenticated vs missing/logged-out) and with a stored Radius token.
- **Steps:**
  1. Inside the interactive session, run bare `/export`. Typo exports the session to a self-contained HTML file (default filename in cwd, applying `--use-theme` if set) and prints `Session exported to: <path>.html`.
  2. Run `/export ./incident-412.jsonl`. Because the path ends with `.jsonl`, Typo writes the raw session JSONL instead of HTML and prints `Session exported to: ./incident-412.jsonl`.
  3. Run `/share` with **no** Radius token stored in `auth.json`:
     - Typo writes the active branch JSONL into a temporary directory (`pi-share`), checks for a valid Radius token, finds none, and falls back to GitHub Gist mode.
     - Typo runs `gh auth status`. When `gh` is installed and authenticated, Typo renders `session.html` into the temp dir, shows `Creating gist...`, runs `gh gist create --public=false session.html`, parses the gist ID, and prints:
       - `Share URL: https://pi.dev/session/#<gist-id>` (respecting `PI_SHARE_VIEWER_URL` if set)
       - `Gist: https://gist.github.com/.../<gist-id>`
  4. In a fresh session (or teammate's machine), run `/import ./incident-412.jsonl`. Typo opens the confirmation dialog: `Import session` / `Replace current session with ./incident-412.jsonl?` with choices `Yes` / `No`.
  5. Select `Yes` and press `Enter`. Typo fires `session_before_switch`, copies/imports the JSONL into the current session directory, checks the session's recorded `cwd` (showing the `Session cwd not found` `Yes`/`No` dialog if the original workspace doesn't exist on this machine), switches into the imported session, redraws the transcript, and prints `Session imported from: ./incident-412.jsonl`.
  6. Exit Typo and run the headless CLI exporter: `typo --export ./incident-412.jsonl ./incident-412.html --use-theme nord`. Typo renders the Nord-themed self-contained HTML without launching the TUI, prints `Exported to: ./incident-412.html`, and exits with code `0`.
- **Ideal path:** Interactive `/export` seamlessly handles both `.html` and `.jsonl` by extension; headless `typo --export` generates themed HTML reports for CI/docs; `/import` protects the active session behind an explicit confirmation before loading; and `/share` automatically chooses Radius or a secret GitHub Gist and prints a clickable share URL.
- **Alternate paths:**
  - **Radius sharing:** When a valid `radius` OAuth/API token is stored in `auth.json`, `/share` skips `gh` entirely, shows `Uploading to Radius...`, POSTs `session.jsonl` (`Content-Type: application/x-ndjson`) via `curl` to `https://radius.pi.dev/v1/artifacts?visibility=organization&title=Pi+session`, and prints `Share URL: <canonical_url>`.
  - **Custom share viewer:** Setting `PI_SHARE_VIEWER_URL=https://internal.example.com/sessions/` changes the printed gist viewer prefix to `Share URL: https://internal.example.com/sessions/#<id>`.
  - **Cancelling `/import`:** Choosing `No` or pressing `Esc` in the `Import session` confirmation dialog leaves the active session untouched and prints `Import cancelled`.
  - **CLI `--export` default output path:** Omitting `[output.html]` in `typo --export ./incident-412.jsonl` derives an `.html` filename automatically and prints `Exported to: <derived-path>.html`.
- **Edge cases:**
  - Running `/import` without a path prints `Usage: /import <path.jsonl>`.
  - Running `/share` without a Radius token when `gh` is not installed returns `GitHub CLI (gh) is not installed. Install it from https://cli.github.com/` before exporting HTML.
  - Running `/share` without a Radius token when `gh` is installed but not signed in returns `GitHub CLI is not logged in. Run 'gh auth login' first.`.
  - Interrupting the Radius upload or `gh gist create` command cleans up the temporary directory and prints `Share cancelled`.
  - Running `typo --export ./missing.jsonl` prints `Error: ...` and exits with a non-zero status code.
  - If `session_before_switch` cancels an `/import` (or the user selects `No` on a missing-cwd fallback during import), Typo prints `Import cancelled` and stays in the existing session.
- **Walk mode:** `Interactive TUI (Fullscreen) + CLI`

---

### Topic 05 — Settings Menu, Project Trust & Config Resilience (`05-settings-trust-and-configuration` — `STORY-027`–`STORY-031`)

#### [STORY-027] Filtering, Cycling, and Persisting Core Preferences in `/settings` Across Restarts

> **Stale (2026-12-05):** `/settings`, `/model`, `/provider` mark the selected row with `→` (not `>`) (CHANGELOG Unreleased, "selected rows use Pi's markers"). The `>` highlight in step 2 is outdated; exact `/settings` repaint **unverified**.

- **Source ID:** `TMP-05-1`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-028] Navigating `/settings` Submenus: Warnings, Per-Model Thinking Batch Editor, and Live Theme Preview

- **Source ID:** `TMP-05-2`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-029] Project Trust Lifecycle: Startup Prompt, `/trust`, CLI Overrides, and Untrusted `-l` Gating

> **Stale (2026-12-05):** the trust prompt's options are now `Don't trust this time` (first, pre-selected), `Trust this session only`, `Always trust this folder`, `Trust the parent folder (<path>)`, `Never trust this folder` (when a decision exists: `Trust this folder`, parent, `Do not trust this folder`), and the prompt lists what the folder would load or run, painted in the configured theme (`src/session_picker.rs:518-542`). Option names and order in steps 2 and 5 are outdated.

- **Source ID:** `TMP-05-3`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-030] Environment Variable Isolation & Precedence (`TYPO_AGENT_DIR`, `TYPO_SESSION_DIR`, `TYPO_OFFLINE`)

- **Source ID:** `TMP-05-4`
- **Canonical Walk Mode:** `kitty-pty`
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
  - Setting `"sessionDir": "/tmp/sessions-from-settings"` in global `settings.json` (or a project `.pi/settings.json` that is not distrusted; a folder outside the project also needs trust decided before the run) takes effect only when `--session-dir`, `TYPO_SESSION_DIR`, and `PI_CODING_AGENT_SESSION_DIR` are all unset/empty (with project `sessionDir` overriding global `sessionDir`).
  - Passing `--no-session` ignores all `sessionDir` env vars and settings; `/session` reports `File: In-memory`.
  - In offline mode (`TYPO_OFFLINE=1` or `--offline`), reaching the final step of `/bug` blocks `Upload Report` and guides the user to `Export as Zip`.
- **Edge cases:**
  - Tilde paths (`~/custom-agent`) and `file://` URLs passed in `TYPO_AGENT_DIR` or `TYPO_SESSION_DIR` are normalized via `path_input::normalize` instead of creating literal `~` directories.
  - Non-truthy values like `TYPO_OFFLINE=0` or `TYPO_OFFLINE=false` do not trigger offline mode (only `1`, `true`, `yes` case-insensitively).
  - If `httpProxy` is configured in `settings.json` while `HTTP_PROXY`/`HTTPS_PROXY` are unset in the environment, `process_env::command` injects them (and lowercase `http_proxy` for `curl`) into child processes without overwriting explicit shell proxy env vars.
- **Walk mode:** `CLI` + `PTY`

---

#### [STORY-031] Corrupt Config & Legacy Migration Resilience (`settings.json`, `models.json`, `auth.json`)

- **Source ID:** `TMP-05-5`
- **Canonical Walk Mode:** `kitty-pty`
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

---

### Topic 06 — Built-in Tools, MCP Servers & Code Mode (`06-tools-mcp-and-codemode` — `STORY-032`–`STORY-036`)

#### [STORY-032] Execute Built-in Coding Tools and Toggle Output Expansion (`Ctrl+O`)

- **Source ID:** `TMP-06-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Backend engineer investigating a failing test and applying a targeted fix inside an interactive fullscreen Typo session.
- **Goal:** Watch Typo execute all seven Unix built-in coding tools (`ls`, `find`, `grep`, `read`, `edit`, `write`, `bash`) in a multi-step agent turn, inspect collapsed tool previews during streaming, and toggle full tool output visibility with `Ctrl+O`.
- **Entry:** Launch `typo -t read,write,edit,bash,grep,find,ls` inside a Rust/Node project directory in an interactive TTY (note: without `-t`, Typo defaults to `read,bash,edit,write`).
- **Keyboard path:** Type prompt → `Enter` (run agent turn) → `Ctrl+O` (expand all tool outputs) → `PageUp` / `PageDown` (inspect full output in fullscreen viewport) → `Ctrl+O` (collapse back to 10-line preview) → `/quit` + `Enter`.
- **Preconditions:**
  - Interactive TTY in fullscreen mode (default).
  - Configured provider and active model capable of tool calling.
  - Project workspace contains at least one source file with >20 lines, a nested subdirectory, and a test script that emits >15 lines of output.
- **Steps:**
  1. Launch `typo -t read,write,edit,bash,grep,find,ls` in the workspace root and confirm the Welcome Card renders cleanly.
  2. Submit a prompt asking the agent to survey the project, locate a symbol, inspect the file, fix a bug, add a companion note file, and run the test suite (triggering `ls`, `find`, `grep`, `read`, `edit`, `write`, and `bash`).
  3. Observe each tool execution in the transcript as it runs:
     - `tool_execution_start` prints the tool header `[<toolName>] <arguments JSON preview>` (arguments truncated to 160 UTF-16 code units if longer).
     - `tool_execution_update` updates a single live preview line in place for streaming tools such as `bash`.
     - `tool_execution_end` renders the result; any result exceeding 10 lines is collapsed by default to the first 10 lines followed by `... (N more lines)`.
  4. Once the turn completes, press `Ctrl+O` (`app.tools.expand`).
  5. Verify the transcript immediately redraws with full, uncollapsed tool outputs across every tool call in the conversation and displays the status line `Tool output: expanded`.
  6. Scroll through the expanded `read` / `grep` / `bash` output using `PageUp` / `PageDown` (or mouse wheel).
  7. Press `Ctrl+O` a second time and verify the transcript redraws back to 10-line previews (`... (N more lines)`) with the status line `Tool output: collapsed`.
- **Ideal path:**
  - All seven built-in tools execute cleanly in sequence (with parallel read/search calls permitted and same-file `write`/`edit` mutations serialized by the file-mutation reservation queue).
  - Collapsed view keeps the conversation compact while streaming; `Ctrl+O` toggles seamlessly between `Tool output: expanded` and `Tool output: collapsed` without losing viewport stability or the active editor draft.
  - Assistant finishes with a concise summary referencing the passing `bash` test output.
- **Alternate paths:**
  - **Default 4-tool launch:** Starting plain `typo` (without `-t`) exposes only `read`, `bash`, `edit`, `write`; the agent uses `bash` (or `rg`/`find` via `bash`) instead of dedicated `grep`/`find`/`ls` tools unless enabled via `-t` or `defaultTools` in `settings.json`.
  - **Windows host:** `powershell` is available alongside `bash` in `tools::NAMES` and can be enabled via `-t read,powershell,edit,write`.
  - **Regular TUI mode (`--tui-mode regular`):** Tool headers render compactly as `[<toolName>]` during live streaming without alternate-screen viewport scrolling; `Ctrl+O` still toggles expansion state and redraws.
- **Edge cases:**
  - **Tool execution error (`isError: true`):** Reading a missing file returns `Tool error: ENOENT: no such file or directory, ...`; editing a read-only or mismatched target returns `Tool error: Could not edit file: ...` or mismatch guidance without aborting the turn.
  - **Non-zero `bash` exit & output truncation:** A failing command appends `(exit <code>)` and oversized shell output truncates with `Output truncated. Full output: <temp_path>`, allowing the model or user to inspect the spill file with `read` using `offset`/`limit`.
  - **Mid-turn abort (`Esc`) during `write`/`bash`:** Cancelling while a tool is running aborts the subprocess or file write (`Operation aborted` / `(cancelled)`) and leaves the editor responsive.
  - **Image read (`read` on PNG/JPEG):** In image-capable terminals (`showImages: true`), renders inline image protocol output; otherwise prints a structured image fallback line below the tool result.
- **Walk mode:** Interactive PTY walk (fullscreen TUI) with a live or scripted tool-calling provider; supplement with `--mode json` assertions on `tool_execution_start` / `tool_execution_update` / `tool_execution_end` events.

---

#### [STORY-033] Restrict Model Tool Visibility with CLI Filtering Flags (`-t`, `-xt`, `-nt`, `-nbt`)

- **Source ID:** `TMP-06-2`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Security-conscious platform engineer running read-only code audits and tightly scoped automation tasks in CI.
- **Goal:** Verify that `-t` (`--tools`), `-xt` (`--exclude-tools`), `-nt` (`--no-tools`), and `-nbt` (`--no-builtin-tools`) expose the exact expected tool set to the model—and confirm how `-nt` differs from `-nbt` when MCP servers are configured.
- **Entry:** Non-interactive CLI invocations using `--mode json -p` (or `--no-session` / dedicated `--session` JSONL files inspected for the initial system message's `toolsAdded` list).
- **Keyboard path:** Non-interactive shell commands (no interactive keystrokes required).
- **Preconditions:**
  - Active provider credentials (or test faux provider) available in an isolated `TYPO_AGENT_DIR`.
  - One enabled stdio MCP server (e.g., `docs`, default `exposure: "codemode"`) configured in `~/.typo/agent/mcp.json` so MCP/Code Mode interactions with `-nt` and `-nbt` are observable.
- **Steps:**
  1. **Explicit read-only allowlist (`-t read,grep`):**
     - Run `typo --mode json --session /tmp/t-allow.jsonl -t read,grep -p "List your available tools."`
     - Inspect the declared tools in the session JSONL (`toolsAdded`) and the model's response: only `read` and `grep` are declared (`bash`, `edit`, `write`, `find`, `ls`, `codemode`, and `tool_search` are all absent because `tool_allowlist` disables default auto-activation unless explicitly named).
  2. **Targeted exclusion (`-xt bash`):**
     - Run `typo --mode json --session /tmp/t-exclude.jsonl -xt bash -p "List your available tools."`
     - Verify `read`, `edit`, and `write` remain declared (plus `codemode` for the configured `docs` MCP server), while `bash` is excluded from both active definitions and system-prompt built-in descriptions.
  3. **Disable all default tools (`-nt` / `--no-tools`):**
     - Run `typo --mode json --session /tmp/t-none.jsonl -nt -p "Reply with plain text only."`
     - Verify zero tools are declared (`toolsAdded` is omitted from the system message): all built-in coding tools are absent, and auto-enabling of `codemode` and `tool_search` is suppressed.
  4. **Disable built-in coding tools only (`-nbt` / `--no-builtin-tools`):**
     - Run `typo --mode json --session /tmp/t-nobuiltin.jsonl -nbt -p "List your available tools."`
     - Verify every built-in coding tool (`read`, `bash`, `edit`, `write`, `grep`, `find`, `ls`) is removed, while MCP/Code Mode tools (`codemode`, or `direct` MCP tools and `tool_search` for `deferred` servers) remain available to the model.
- **Ideal path:**
  - Each of the four runs exits `0`, streams valid JSONL events, and exposes the exact predicted subset of tool schemas to the model with zero leakage of filtered-out tools.
- **Alternate paths:**
  - **Explicitly opting in `codemode` or `tool_search` with `-t`:** Passing `-t read,codemode` keeps only `read` and `codemode` active even under allowlist mode.
  - **Excluding built-in extension tools:** Passing `-xt bash,codemode,tool_search` removes `bash` as well as preventing `codemode` and `tool_search` from being declared even when MCP servers are configured.
  - **Combining `-nbt` with `-t`:** Passing `-nbt -t read,codemode` still excludes `read` (because `!args.no_builtin_tools` gates all `tools::NAMES`) while permitting `codemode`.
- **Edge cases:**
  - **Whitespace & empty entries in comma-separated lists:** `-t " read , , grep "` trims whitespace and skips empty segments cleanly, resolving to `read` and `grep`.
  - **Trailing flag without value:** Passing `-t` or `-xt` with no following argument is ignored or triggers argument error rather than panicking; unknown single-dash flags like `-z` immediately fail with `Error: Unknown option: -z`.
  - **System prompt consistency:** Built-in tool guidance lines in the generated system prompt match the filtered tool set (e.g., `prompt_builtins` is empty under `-nt`, restricted to selected names under `-t`, and excludes removed tools under `-xt`).
- **Walk mode:** Automated headless CLI test (`--mode json` + JSONL `toolsAdded` verification).

---

#### [STORY-034] Manage Stdio & Streamable HTTP MCP Servers via `typo mcp` CLI

- **Source ID:** `TMP-06-3`
- **Canonical Walk Mode:** `cli`
- **Type:** Long
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Developer tooling lead configuring both local stdio MCP servers and remote Streamable HTTP MCP servers across global and project-local scopes without launching an interactive session.
- **Goal:** Add, validate, inspect (human-readable & `--json`), remove, and clear OAuth state for MCP servers via `typo mcp`, verifying mutually exclusive transport flag errors and untrusted project-local warnings.
- **Entry:** Terminal shell running `typo mcp ...` subcommands against an isolated `TYPO_AGENT_DIR` and a fresh, untrusted project directory.
- **Keyboard path:** Non-interactive shell commands (`typo mcp add`, `typo mcp list`, `typo mcp list --json`, `typo mcp remove`, `typo mcp logout`).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` (empty `mcp.json`, no `trust.json` entry for current project directory).
  - A local mock stdio MCP server script (e.g., `node ./fixtures/mcp-stdio.js` advertising 2 tools and 1 resource) and a local mock Streamable HTTP MCP endpoint (`http://127.0.0.1:<port>/mcp`) available for probing.
- **Steps:**
  1. **Add a global stdio MCP server:**
     - Run `typo mcp add docs --env DOCS_MODE=strict --cwd ./fixtures --description "Internal API docs" -- node ./mcp-stdio.js`
     - Verify output: `Added global MCP server "docs" in <agent_dir>/mcp.json.` and `Check it with: typo mcp list`.
     - Verify `~/.typo/agent/mcp.json` records `command`, `args`, `env`, `cwd`, and `description` under `mcpServers.docs` (defaulting to `codemode` exposure).
  2. **Add a global Streamable HTTP MCP server (bearer token & OAuth variants):**
     - Run `typo mcp add tracker --url http://127.0.0.1:<port>/mcp --header X-Workspace=core --bearer-token-env-var TRACKER_TOKEN --exposure deferred`
     - Verify `headers.Authorization` is saved as `Bearer ${TRACKER_TOKEN}` and no `typo mcp login` hint is appended (because an `Authorization` header is already set).
     - Run `typo mcp add linear-oauth --url https://mcp.example.test/mcp --oauth-client-id cli-123 --oauth-callback-port 8765`
     - Verify output includes `. If it requires sign-in: typo mcp login linear-oauth`.
  3. **Verify mutually exclusive transport flag validation:**
     - Run `typo mcp add bad1 --url https://example.test/mcp -- node server.js` → fails with `Usage: typo mcp add <server> [options] (--url <url> | -- <command> [args...])`.
     - Run `typo mcp add bad2 --url https://example.test/mcp --env FOO=bar` → fails with `--env only applies to stdio servers.` (and `--cwd` fails with the same message).
     - Run `typo mcp add bad3 --header X-Key=1 -- node server.js` → fails with `--header only applies to HTTP servers (--url).` (same for `--bearer-token-env-var` and `--oauth-*`).
     - Run `typo mcp add bad4 --env MALFORMED -- node server.js` → fails with `--env expects KEY=VALUE, got "MALFORMED".`.
  4. **Add a project-local server (`-l`) in an untrusted project:**
     - Run `typo mcp add local-db -l -- node ./mcp-stdio.js`
     - Verify `.pi/mcp.json` is written, prints `Added project MCP server "local-db" in <cwd>/.pi/mcp.json.`, and prints the trust warning:
       `The project is not trusted, so <cwd>/.pi/mcp.json is ignored until you start typo in the project and trust it.`
  5. **Inspect servers with `typo mcp list` and `typo mcp list --json`:**
     - Run `typo mcp list --json`
     - Verify JSON contains `servers` (probed concurrently), `errors`, and `note` warning that `<cwd>/.pi/mcp.json` is ignored because the project is not trusted.
     - Verify `docs` reports `state: "connected"`, `scope: "global"`, `exposure: "codemode"`, its `tools` array, and `resources` / `resourceTemplates` counts; verify `linear-oauth` (unreachable or 401) causes `typo mcp list --json` to exit with code `1`.
  6. **Remove servers across scopes (`typo mcp remove` & `-l`):**
     - Run `typo mcp remove local-db` (without `-l`) → fails with cross-scope guidance: `No global MCP server named "local-db" in <agent_dir>/mcp.json. It is defined in <cwd>/.pi/mcp.json; use --local.`
     - Run `typo mcp remove local-db -l` → prints `Removed project MCP server "local-db" from <cwd>/.pi/mcp.json.`
     - Run `typo mcp remove docs` → prints `Removed global MCP server "docs" from <agent_dir>/mcp.json.`
  7. **Sign out of OAuth credentials (`typo mcp logout`):**
     - Run `typo mcp logout linear-oauth` → prints `Signed out of MCP server "linear-oauth".` (when token exists in store) or `No stored credentials for MCP server "linear-oauth".` (when already cleared).
     - Run `typo mcp logout tracker` (has static `Authorization` header) → fails with `MCP server "tracker" does not use OAuth. Only HTTP servers without an Authorization header do.`
- **Ideal path:**
  - Every `add`/`remove` atomically updates the target `mcp.json` while preserving JSON indentation; `list --json` accurately probes all enabled servers concurrently and reports exit code `0` once only healthy servers remain; `logout` removes OAuth tokens cleanly without deleting the server entry.
- **Alternate paths:**
  - **Replacing an existing server:** Re-running `typo mcp add docs --exposure direct -- node ./mcp-stdio.js` overwrites the existing entry and prints `Replaced global MCP server "docs" in <agent_dir>/mcp.json.`
  - **Trusted project local list:** After trusting the workspace (via `/trust` or `trust.json`), `typo mcp list --json` includes `local-db` with `scope: "project"` and omits the untrusted `note`.
  - **Human-readable `typo mcp list`:** Prints formatted blocks `<name>: connected, N tools (<exposure>, <scope>)`, transport line, `tools:` (with `[exposure]` tags for per-tool `toolExposure` overrides), `resources:` / `URI templates:`, and `sign in with: typo mcp login <name>` for `needs-auth` servers.
- **Edge cases:**
  - **Invalid server name:** `typo mcp add "bad name!" -- node server.js` fails with `invalid server name "bad name!" (use letters, digits, "_" and "-")`.
  - **Legacy SSE config:** Manually placing `"type": "sse"` in `mcp.json` surfaces in `typo mcp list` errors as `legacy SSE transport is not supported; use the streamable HTTP URL` and exits `1`.
  - **Hyphen vs underscore server name collision:** Defining both `my-docs` and `my_docs` flags a config conflict (`server "my_docs" conflicts with "my-docs"`).
  - **No configured servers:** `typo mcp list` prints `No MCP servers configured. Add them to <agent_dir>/mcp.json or .pi/mcp.json.` and exits `0`.
  - **Non-OAuth `login` or unknown server:** `typo mcp login unknown` prints `No MCP server named "unknown". Configured: ...`; `typo mcp logout` on a stdio server is rejected with the OAuth-only error.
- **Walk mode:** Automated CLI integration test with local mock stdio & HTTP MCP servers in an isolated temp `TYPO_AGENT_DIR`.

---

#### [STORY-035] Manage Live MCP Servers, Exposure Modes & Reconnect in the Interactive `/mcp` Picker

- **Source ID:** `TMP-06-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Full-stack engineer mid-session who wants to inspect connected MCP tools, switch a server between `codemode`/`deferred`/`direct`/`hidden`, mute a noisy server, and recover a restarted local MCP server without restarting Typo.
- **Goal:** Use the interactive `/mcp` manager and `/mcp reconnect` command to inspect servers, toggle enable/disable, switch all four exposure modes with persistence to `mcp.json`, and reconnect a crashed stdio server live.
- **Entry:** Inside a running interactive fullscreen Typo session in a trusted project with 2 configured stdio MCP servers (`docs` enabled, `analytics` disabled) and 1 HTTP OAuth server (`tracker` in `needs sign-in` state).
- **Keyboard path:** Type `/mcp` + `Enter` → `↑`/`↓` or type filter + `Enter` (select server) → `↑`/`↓` + `Enter` (choose `Tools`, `Disable`, `Enable`, `Exposure`, or `Reconnect`) → `↑`/`↓` + `Enter` (pick `codemode` / `deferred` / `direct` / `hidden`) → `Esc` (dismiss picker without changes).
- **Preconditions:**
  - Interactive TTY session with `builtin:mcp` enabled (default).
  - Trusted project with `docs` (connected, 3 tools, `codemode`), `analytics` (`enabled: false`), and `tracker` (OAuth HTTP, `needs sign-in`).
- **Steps:**
  1. Type `/mcp` and press `Enter`. Verify the `MCP servers` picker opens with servers sorted by active/failing first and disabled last:
     - `tracker · needs sign-in · codemode`
     - `docs · connected · codemode`
     - `analytics · disabled · codemode`
  2. Select `docs · connected · codemode` → verify `MCP server docs` action menu shows `Tools`, `Reconnect`, `Exposure`, `Disable`.
  3. Select `Tools` → verify `Tools of docs` opens listing the server's sorted offered tool names; press `Esc` to close.
  4. Run `/mcp` → select `docs` → select `Exposure` → verify `Exposure of docs` displays `codemode`, `deferred`, `direct`, `hidden`.
     - Choose `direct` → verify `mcp.json` updates `"exposure": "direct"`, Typo withdraws the old registration, reconnects `docs`, and exposes `mcp__docs__*` directly in active tool declarations.
     - Repeat to switch `docs` to `deferred` (activates `tool_search`) and then to `hidden` (removes `docs` tools and MCP resources from model visibility), then back to `codemode`.
  5. Run `/mcp` → select `docs` → select `Disable` → verify `mcp.json` writes `"enabled": false`, `docs` tools are immediately withdrawn from the active session, and `/mcp` now lists `docs · disabled · codemode`.
  6. Run `/mcp` → select `analytics · disabled · codemode` → verify only `Enable` is shown → press `Enter` to enable it and confirm it connects live.
  7. Simulate a crashed or updated stdio server process (kill `docs`'s child process after re-enabling `docs`), then either run `/mcp` → `docs` → `Reconnect` or type `/mcp reconnect docs` + `Enter`.
  8. Verify Typo tears down the stale connection, performs a fresh handshake, and prints:
     `Reconnected to MCP server "docs" (connected · 3 tools).`
- **Ideal path:**
  - Every `/mcp` picker action persists cleanly to the owning `mcp.json` (`global` or `project`), updates live tool declarations and MCP resource tools in the running agent without requiring `/reload` or a restart, and returns cleanly to the prompt editor.
- **Alternate paths:**
  - **Bare `/mcp reconnect` with multiple enabled servers:** If exactly one enabled server is currently in a failed state, `/mcp reconnect` automatically targets it; otherwise it opens an `MCP server` picker listing enabled servers.
  - **OAuth server actions in `/mcp`:** Selecting `tracker` when disconnected offers `Sign in` (launching the browser OAuth flow with 300s timeout and `Esc` cancellation); once connected, it offers `Sign out` (equivalent to `/mcp logout tracker`).
  - **Typing filter inside pickers:** Typing `doc` in `MCP servers` narrows the list live; `Ctrl+U` clears the filter; `Esc` cancels at any nested picker level without modifying `mcp.json`.
- **Edge cases:**
  - **No MCP servers configured:** Bare `/mcp` prints `No MCP servers configured. Add them to <agent_dir>/mcp.json or .pi/mcp.json.` instead of opening an empty picker.
  - **Invalid subcommand syntax:** `/mcp foo` or `/mcp reconnect a b` prints warning: `Usage: /mcp, /mcp login [server], /mcp logout [server], /mcp reconnect [server]`.
  - **Unknown or disabled server target:** `/mcp reconnect ghost` prints error `No MCP server named "ghost".`; `/mcp reconnect analytics` (while disabled) prints error `No enabled MCP server to reconnect.`.
  - **Server with `hidden` exposure reconnected:** `/mcp reconnect docs` when `exposure: "hidden"` prints warning `MCP server "docs" has no active tool exposure.`.
  - **Automatic transparent reconnect on tool call:** Even without manual `/mcp reconnect`, if a stdio peer exited between turns, the next model tool call detects `peer_exited()` and transparently reconnects with a fresh handshake.
  - **Non-interactive `/mcp`:** Running `/mcp` in non-interactive mode (e.g., RPC/print) prints the plain-text status summary (`<name>: <state> (<exposure>)`) rather than opening a TTY picker; `/mcp login` returns `Signing in to MCP server "<name>" requires interactive mode.`.
- **Walk mode:** Interactive PTY walk with mock local stdio MCP servers and verification of `mcp.json` mutations + live session tool updates.

---

#### [STORY-036] Discover Deferred Tools via `tool_search` and Orchestrate Multi-Tool Workflows in Code Mode

- **Source ID:** `TMP-06-5`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Staff engineer integrating large multi-tool MCP servers (e.g., issue tracker + docs + metrics) who wants minimal upfront prompt-token bloat via `tool_search` and multi-step JavaScript orchestration via QuickJS/WASI Code Mode.
- **Goal:** Verify built-in extension controls (`builtin:mcp`, `builtin:tool-search`, `builtin:codemode`), dynamically discover and call `deferred` MCP tools via `tool_search`, read MCP resources, and execute sandboxed `codemode` scripts with nested tool calls, branch-scoped `store`/`load`, and truncated output handling.
- **Entry:** Inspect built-in extensions with `typo config`, then launch an interactive fullscreen session (or `--mode json` for event inspection) with two MCP servers configured: `issues` (`exposure: "deferred"`, advertising 6 tools + MCP resources) and `docs` (`exposure: "codemode"`, advertising 4 tools).
- **Keyboard path:** `typo config` (`↑`/`↓`, `Space` to inspect/toggle `codemode`/`mcp`/`tool-search`, `Esc` to exit) → `typo` → prompt + `Enter` → observe live `[codemode]` preview & nested call icons → `Ctrl+O` (expand full output) → follow-up prompt using persisted `load()` state + `Enter`.
- **Preconditions:**
  - Node.js 24+ available on `PATH` (for the QuickJS/WASI Code Mode worker).
  - `builtin:mcp`, `builtin:tool-search`, and `builtin:codemode` enabled (all enabled by default).
  - `issues` configured with `"exposure": "deferred"` (exposes tools like `search_issues`, `get_issue`, plus `resources` capability with `issue://42`).
  - `docs` configured with `"exposure": "codemode"` (default) and `"description": "Product API reference"`.
- **Steps:**
  1. **Verify built-in extensions in `typo config`:**
     - Run `typo config` and confirm under the `Built-in` extensions group that `codemode`, `mcp`, and `tool-search` are listed as `[x]` enabled; press `Esc` to exit without changes.
  2. **Confirm lazy startup & system prompt declaration:**
     - Start `typo`. Note that `docs` (`codemode`) connects asynchronously in the background without blocking startup.
     - Verify the active declarations include `codemode`, `tool_search`, and the MCP resource tools (`list_mcp_resources`, `list_mcp_resource_templates`, `read_mcp_resource`), while `issues`'s 6 deferred tools and `docs`'s 4 codemode tools are *not* declared upfront.
     - Verify the system prompt includes the server summary section:
       `MCP servers whose tools are not declared to you. Call the tools of \`codemode\` servers from codemode scripts. Load the tools of \`tool_search\` servers with \`tool_search\`.`
       listing `- docs (codemode): Product API reference` and `- issues (tool_search)`.
  3. **Deferred tool discovery (`tool_search`) & MCP resource read:**
     - Prompt the agent to find open authentication issues and read the `issue://42` resource.
     - Model calls `tool_search({ "query": "search issues", "limit": 3 })`.
     - Verify BM25 ranking returns `Loaded N tool(s). They are available from your next call:` listing `- mcp__issues__search_issues: ...` and dynamically adds those tool schemas to the next model request.
     - On the next step of the turn, model directly invokes `mcp__issues__search_issues(...)`, calls `list_mcp_resources({ "server": "issues" })`, and calls `read_mcp_resource({ "server": "issues", "uri": "issue://42" })`.
  4. **Code Mode script execution & live progress rendering:**
     - Prompt the agent to cross-reference the issue against `docs` in a single Code Mode script and cache the extracted endpoint summary for the next turn.
     - Model calls `codemode` with:
       ```js
       // @options: {"timeout_ms": 15000, "max_output_tokens": 4000}
       const ns = await describeNamespace("docs");
       const hits = await searchTools("authentication", { namespace: "docs", limit: 3 });
       const spec = await describeTool(hits[0].name);
       const doc = await tools[hits[0].name]({ topic: "oauth" });
       store("lastAuthDoc", { namespace: ns.name, summary: doc });
       text(`Found ${hits.length} docs tools\n${spec}`);
       return doc;
       ```
     - Observe live TUI rendering:
       - `[codemode]` header followed by up to 10 lines of script preview.
       - Live nested tool call progress lines with status icons (`…` running → `✓` ok, or `✗` error / `⊘` cancelled) and truncated argument previews (80 chars).
       - Completion result preview (up to 5 lines in regular view; full output viewable with `Ctrl+O`).
  5. **Verify session-branch state persistence (`store` / `load`):**
     - Submit a follow-up prompt asking a second `codemode` script to call `load("lastAuthDoc")`.
     - Verify the value saved as a `codemode-store` custom entry on the active session branch is returned intact (and remains branch-isolated if the user later forks or switches branches via `/tree`).
- **Ideal path:**
  - Deferred tools stay out of prompt context until discovered via `tool_search`; Code Mode executes multi-tool JS cleanly inside QuickJS-WASI, renders live nested call icons, persists `store`/`load` across turns on the branch, and delivers the synthesized final answer.
- **Alternate paths:**
  - **Code Mode-only (`settings.json` → `{"codemode": {"mode": "only"}}`):** Strips built-in coding tools from direct model declarations while keeping `codemode` (plus `tool_search` if deferred servers exist) as the model's primary execution interface, with built-in tools callable inside scripts via `tools.read(...)`, etc.
  - **Disabling `autoEnableCodemode` in `mcp.json`:** Setting `"autoEnableCodemode": false` stops `codemode` from auto-activating on startup even when `codemode` servers exist, unless explicitly enabled via `-t codemode`.
  - **Disabling built-in extensions via `typo config`:** Toggling off `builtin:tool-search` suppresses `tool_search`; toggling off `builtin:codemode` suppresses `codemode`; toggling off `builtin:mcp` disables `/mcp` and all MCP loading (and if a third-party JS/TS extension registers `/mcp`, Typo prints a warning and defers `builtin:mcp` to the custom extension).
- **Edge cases:**
  - **`tool_search` validation & misses:** Empty/whitespace `query` fails with `query must not be empty`; non-positive or fractional `limit` (`0`, `1.5`) fails with `limit must be a positive integer`; unmatched query returns `No matching tools found.` with `details.loaded: []`.
  - **QuickJS-WASI sandbox isolation:** Attempting to access `process`, `require`, `fetch`, `hostCall`, or `bridge` inside a script evaluates to `"undefined"`.
  - **Invalid `@options` directive:** Unknown option key, non-object JSON, `timeout_ms: 0`, negative `max_output_tokens`, or `@options` with no following JS body fails validation before spawning Node.js.
  - **Timeout, unsettled promise & `Esc` abort:** Infinite loop exceeding `timeout_ms` kills the worker and reports `Script timed out: Execution timed out after <ms> ms` along with `Tool calls made before the failure (they are not undone): ...`; `await new Promise(() => {})` reports a promise that can never settle; pressing `Esc` aborts active nested calls (`⊘`) and returns `Script aborted: Execution aborted`.
  - **Oversized Code Mode output:** Exceeding `max_output_tokens` (default `10000`) truncates middle tokens with `Warning: truncated output ... …N tokens truncated…`, writes the complete output to a temp file, and appends `[Full output: <path> (read with offset/limit)]` (rendered as `Full output: <path>` in the TUI).
  - **Missing Node.js binary:** If `node` cannot be spawned, Code Mode fails gracefully with `Could not start Node.js for Code Mode: ...` without crashing the Typo session.
- **Walk mode:** Hybrid walk — `typo config` interactive PTY check + interactive fullscreen PTY session (or `--mode json` verification) with mock `deferred` and `codemode` stdio MCP servers and Node.js 24+.

---

### Topic 07 — Packages, Extensions, Skills & Prompt Templates (`07-packages-extensions-skills-and-prompts` — `STORY-037`–`STORY-042`)

#### [STORY-037] Install, inspect, update-validate, and remove a local package via CLI

- **Source ID:** `TMP-07-1`
- **Canonical Walk Mode:** `cli`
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

#### [STORY-038] Toggle global and project-local resources in the `typo config` TUI

- **Source ID:** `TMP-07-2`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-039] Load, suppress, and invoke skills and prompt templates with conflict diagnostics

- **Source ID:** `TMP-07-3`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-040] Inspect and override project context files and system prompts

- **Source ID:** `TMP-07-4`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-041] Run a JS/TS extension with custom slash command, custom UI, and reserved-key handling

- **Source ID:** `TMP-07-5`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-042] Review release notes with `/changelog` and file a `/bug` report with offline zip fallback

- **Source ID:** `TMP-07-6`
- **Canonical Walk Mode:** `kitty-pty`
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

---

### Topic 08 — Headless CLI, JSON Streaming, Duplex RPC & Rust SDK (`08-headless-cli-json-rpc-and-sdk` — `STORY-043`–`STORY-047`)

#### [STORY-043] Print Mode Piping, `@file` Attachments & Multi-Message Turns

- **Source ID:** `TMP-08-1`
- **Canonical Walk Mode:** `cli`
- **Type:** Medium
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** DevOps / Build Engineer integrating `typo` into shell pipelines, pre-commit hooks, and CI jobs without launching a TUI.
- **Goal:** Run non-interactive single-shot and multi-turn coding tasks using `-p`/`--print`, piped `stdin`, `@file` attachments, and automatic non-TTY print detection, receiving clean final assistant output on `stdout` and reliable exit codes.
- **Entry:** Non-interactive shell command invoking `typo -p ...` (or `typo ...` with piped `stdin` / redirected `stdout`).
- **Keyboard path:** N/A (headless CLI invocation; optional `Ctrl+C` / `SIGTERM` / `SIGHUP` signal interruption).
- **Preconditions:**
  - `typo` binary is built and on `PATH` (or invoked directly via `target/debug/typo`).
  - Isolated `TYPO_AGENT_DIR` with a configured provider/model (e.g., local mock OpenAI server in `models.json` or `OPENROUTER_API_KEY` / `OPENAI_API_KEY`).
  - Working directory contains sample workspace files (`input.txt`, `notes.md`, and optionally a PNG screenshot `diagram.png`).
- **Steps:**
  1. Run an explicit single-shot print command that exercises built-in `read` and `write` tools:
     `typo -p --no-session --no-extensions --provider local --model mock-1 "Read input.txt and write an uppercase copy to output.txt."`
  2. Verify `stdout` contains only the final assistant reply text (no TUI escape codes or welcome banner), `output.txt` was written with uppercased content, and the exit code is `0`.
  3. Pipe context over `stdin` while combining an `@file` attachment and two positional messages in a single invocation:
     `printf 'Build context: release-v2\n' | typo -p --no-session --no-extensions --provider local --model mock-1 @notes.md "Summarize the context and attached file." "Now list two follow-up checks."`
  4. Verify Turn 1 receives the concatenated initial prompt in Pi's `buildInitialMessage` order (`stdin` text, then `<file name="..."><contents></file>`, then the first positional message) and Turn 2 executes sequentially with `"Now list two follow-up checks."`, printing the final turn's assistant reply on `stdout`.
  5. Re-run without `-p` while piping `stdin` or redirecting `stdout` to a file/pipe (`echo "Explain input.txt" | typo --no-session --no-extensions --provider local --model mock-1 @input.txt > reply.txt`) and verify `Args::is_interactive(stdin_tty, stdout_tty)` automatically resolves to `false`, entering print mode cleanly without attempting raw terminal initialization.
- **Ideal path:**
  - Every headless invocation executes tools, writes only the final assistant text block(s) to `stdout` (with lone Unicode surrogates replaced safely), runs `session_shutdown` cleanly, and exits with status `0`.
  - Piped `stdin` and `@file` text/image attachments are prepended strictly to Turn 1, while additional positional arguments run as subsequent turns in the same session.
- **Alternate paths:**
  - **Image `@file` attachment:** Passing `@diagram.png` detects MIME type via `input::attachments`, encodes a `data:<mime>;base64,...` `image_url` block for the model alongside `<file name="...">...</file>` metadata hints, and normalizes image dimensions against the selected model's limits.
  - **Persistent continuation in print mode:** Passing `typo --continue -p "Summarize what changed"` resumes the latest project session, appends one turn, prints the reply, and exits.
  - **`-p` immediate message vs flag/file ordering:** Running `typo -p "Quick question"` captures `"Quick question"` as the first message, whereas `typo -p @notes.md "Review"` or `typo -p --no-session "Review"` leaves `@notes.md` and `--no-session` for normal parsing (note: a token starting with `---` after `-p` is treated as a message rather than a flag).
- **Edge cases:**
  - **Missing `@file`:** Running `typo -p @missing.txt "Inspect"` fails before provider dispatch with `Error: File not found: <path>` on `stderr` and exit code `1`.
  - **Empty `@file`:** Zero-byte `@empty.txt` is silently skipped without emitting an empty `<file>` tag.
  - **Assistant error or abort:** When the final assistant message has `stopReason: "error"` or `"aborted"`, print mode prints `errorMessage` (or `Request error` / `Request aborted`) to `stderr` and exits `1` rather than printing blank `stdout` and exiting `0`.
  - **Unix signal termination:** Receiving `SIGTERM` or `SIGHUP` mid-turn cancels active work, runs `session_shutdown`, and exits with `128 + signal` (`143` for `SIGTERM`, `129` for `SIGHUP`).
- **Walk mode:** Automated headless CLI harness (`examples/01_print_and_tools.py` + shell pipe/`@file`/multi-turn/signal assertions).

---

#### [STORY-044] Structured NDJSON Event Stream Lifecycle (`--mode json`)

- **Source ID:** `TMP-08-2`
- **Canonical Walk Mode:** `cli`
- **Type:** Medium
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** Platform / Telemetry Engineer building a CI reviewer or log-ingestion pipeline that consumes real-time streaming tokens and tool execution records from `typo`.
- **Goal:** Launch `typo --mode json` for a tool-calling coding task and verify that `stdout` emits a strictly valid, ordered NDJSON event stream covering the complete session, message delta, tool execution, and settlement lifecycle.
- **Entry:** Non-interactive command invoking `typo --mode json ...`.
- **Keyboard path:** N/A (headless NDJSON consumer reading `stdout` line by line).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` configured with a provider/model that streams chunked text and invokes a tool (e.g., `bash` running `echo STREAM_OK`).
  - Consumer parses every non-empty line on `stdout` strictly with `json.loads()` and rejects any non-JSON line.
- **Steps:**
  1. Launch `typo --mode json --no-session --no-extensions --provider local --model mock-1 "Run echo STREAM_OK"`.
  2. Read every line from `stdout` until EOF and assert that 100% of lines parse as valid JSON objects with a string `"type"` field and no ANSI escape sequences or plain-text startup banners leak onto `stdout`.
  3. Assert the first frame is the session header event (`{"type": "session", ...}` generated from `session::memory_header` under `--no-session` or `session.header` when persisted).
  4. Verify the ordered lifecycle event sequence across the tool-calling turn and final answer turn:
     - `agent_start`
     - `turn_start`
     - `message_start` (user message, then assistant tool-call message)
     - `message_update` (streaming assistant deltas with `assistantMessageEvent` and `usage`)
     - `tool_execution_start` (`toolName: "bash"`, `toolCallId`, `args: {"command": "echo STREAM_OK"}`)
     - Optional `tool_execution_update` (`partialResult` streaming chunks)
     - `tool_execution_end` (`toolName: "bash"`, `toolCallId`, `isError: false`, `result` containing `STREAM_OK`)
     - `message_end` and `turn_end` (including `toolResults`)
     - Second `turn_start` → streaming `message_update` frames with `assistantMessageEvent.type == "text_delta"` → `message_end` → `turn_end`
     - `agent_end` (containing `messages`) and terminal `agent_settled`
  5. Concatenate `event["assistantMessageEvent"]["delta"]` across all `text_delta` `message_update` events and confirm it matches the complete expected assistant reply verbatim.
  6. Confirm the process exits with status `0` after `session_shutdown`.
- **Ideal path:**
  - Every `stdout` line is self-contained, single-line JSON (NDJSON).
  - Tool lifecycle events pair cleanly by `toolCallId`, streaming `text_delta` chunks reconstruct the full final response without duplication or dropped tokens, and `agent_end` / `agent_settled` mark unambiguous completion for downstream consumers.
- **Alternate paths:**
  - **Persisted session header:** Running `--mode json --session-dir <dir>` (without `--no-session`) emits the persisted JSONL file's `session` header frame and writes the full transcript to disk simultaneously.
  - **Reasoning / thinking stream:** With `--thinking medium` on a reasoning-capable model, `message_update` events also emit `assistantMessageEvent.type == "thinking_delta"` frames ahead of `text_delta`.
  - **`@file` + multi-turn JSON stream:** Passing `--mode json @README.md "Turn 1" "Turn 2"` streams two complete turn cycles in one NDJSON stream under the same initial `session` header.
- **Edge cases:**
  - **Tool execution error:** When a tool fails (e.g., `bash` exits non-zero or `read` targets a missing file), `tool_execution_end` emits `isError: true` with error details in `result` while keeping the JSON stream valid so the model can recover on the next turn.
  - **Provider failure during stream:** An upstream HTTP/provider error records `stopReason: "error"` and `errorMessage` on the assistant message in `message_end`/`agent_end` without corrupting NDJSON framing on `stdout`.
  - **Redirected startup metadata:** `Args::redirect_startup_output` ensures non-JSON startup notices never pollute `stdout` when `--mode json` is active.
- **Walk mode:** Automated NDJSON stream verifier (`examples/02_json_streaming.py` extended to validate full event ordering, `session` header, `tool_execution_*` pairing, and `agent_settled`).

---

#### [STORY-045] Duplex JSONL RPC Worker Lifecycle, Concurrency & Session Control (`--mode rpc`)

- **Source ID:** `TMP-08-3`
- **Canonical Walk Mode:** `cli`
- **Type:** Long
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** IDE / Orchestrator Developer embedding `typo` as a persistent, bidirectional subprocess worker driving multi-turn sessions, mid-turn steering, shell commands, and HTML export over JSONL pipes.
- **Goal:** Verify the full `--mode rpc` contract — including `@file` CLI rejection, request/response correlation (`id`), stateful multi-turn prompting, mid-turn `steer` / `follow_up` queuing, `abort`, async `bash`, session renaming, message inspection, HTML export, session reset, and clean EOF shutdown.
- **Entry:** Host process spawns `typo --mode rpc --no-extensions --provider <p> --model <m>` with piped `stdin`/`stdout`/`stderr`.
- **Keyboard path:** N/A (bidirectional JSONL messages written to `stdin` and read from `stdout`).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` with a controllable local mock provider supporting both fast replies and a slow/streaming turn (to exercise `steer`, `follow_up`, and `abort` while `isStreaming == true`).
  - Temporary working directory with write permissions for session files and exported HTML.
- **Steps:**
  1. **Verify `@file` guard before startup:** Invoke `typo --mode rpc @README.md` and confirm it fails immediately with `Error: @file arguments are not supported in RPC mode` on `stderr` and exit code `1`.
  2. **Spawn persistent worker & inspect state:** Start `typo --mode rpc --no-extensions --provider local --model mock-1`, send `{"id":"st1","type":"get_state"}`, and read `{"type":"response","id":"st1","success":true,"data":{...}}` verifying `model.id == "mock-1"`, `isStreaming == false`, `sessionId`, and `sessionFile`.
  3. **Name the session:** Send `{"id":"nm1","type":"set_session_name","name":"RPC Integration Run"}`; verify `session_info_changed` event (`name: "RPC Integration Run"`) and `{"type":"response","id":"nm1","success":true}` followed by `get_state` reflecting `sessionName`.
  4. **Run first turn:** Send `{"id":"p1","type":"prompt","message":"Hello from turn 1"}`; read `response` (`id: "p1"`) and streaming events (`agent_start`, `turn_start`, `message_update`, `agent_end`) until `{"type":"agent_settled"}`.
  5. **Exercise mid-turn `steer` and `follow_up`:** Send `{"id":"p2","type":"prompt","message":"Start a long multi-step analysis"}`. While the turn is actively streaming:
     - Send a bare `{"id":"p-err","type":"prompt","message":"Unqualified mid-turn prompt"}` and verify it returns `success: false` with `"Agent is already processing. Specify streamingBehavior ('steer' or 'followUp') to queue the message."`
     - Send `{"id":"s1","type":"steer","message":"Focus only on latency"}` and `{"id":"f1","type":"follow_up","message":"Now summarize in 2 bullets"}`; verify each returns `success: true` with `data.disposition == "queued"` and emits `{"type":"queue_update","steering":[...],"followUp":[...]}`.
     - Wait for both queued inputs to drain and reach `{"type":"agent_settled"}`.
  6. **Exercise `abort` mid-turn:** Send `{"id":"p3","type":"prompt","message":"Stream slowly forever"}`; once `message_update` arrives, send `{"id":"ab1","type":"abort"}`. Confirm the active turn halts promptly, `response` for `ab1` arrives with `success: true`, and `agent_settled` is emitted without terminating the worker process.
  7. **Execute async `bash` command:** Send `{"id":"sh1","type":"bash","command":"echo RPC_SHELL_OK"}`; observe optional `{"type":"bash_execution_update","id":"sh1","delta":...}` frames and the final `{"type":"response","id":"sh1","success":true,"data":{...}}` containing `RPC_SHELL_OK`, confirming the result is recorded in session history (or excluded when `"excludeFromContext": true`).
  8. **Inspect conversation messages:** Send `{"id":"gm1","type":"get_messages"}`; verify `response` (`id: "gm1"`, `success: true`) contains the projected `user`, `assistant`, and `bash` messages from prior turns.
  9. **Export HTML transcript:** Send `{"id":"ex1","type":"export_html","outputPath":"rpc-export.html"}`; verify `response` (`id: "ex1"`, `success: true`, `data.path` ending in `rpc-export.html`) and confirm the generated HTML file exists and is non-empty.
  10. **Reset to a fresh session & shut down:** Send `{"id":"ns1","type":"new_session"}`; verify `response` (`id: "ns1"`, `success: true`) transitions to a new `sessionId` (confirmed via `get_state` and empty `get_messages`). Close `stdin` (EOF) and verify the worker shuts down cleanly with exit code `0`.
- **Ideal path:**
  - One long-lived `typo --mode rpc` process serves state inspection, renaming, multi-turn prompting, mid-turn steering/follow-up queues, live abort, concurrent shell execution, message projection, HTML export, and session switching with deterministic JSONL framing and zero leaked stderr diagnostics.
- **Alternate paths:**
  - **`prompt` with explicit `streamingBehavior`:** Sending `{"type":"prompt","message":"...","streamingBehavior":"steer"}` or `"followUp"` while streaming queues identically to standalone `steer` / `follow_up`.
  - **Queue management & modes:** Calling `set_steering_mode` / `set_follow_up_mode` (`"all"` vs `"one-at-a-time"`) and `clear_queue` updates queue delivery semantics and emits `queue_update`.
  - **Aborting a long shell command:** Sending `{"id":"absh","type":"abort_bash"}` cancels running `bash` commands and lets `new_session` wait for cancelled shell results to flush cleanly (`finish_outgoing_bash`).
  - **Compaction & extension UI round-trips:** Calling `{"type":"compact","customInstructions":"Be concise"}` compacts the transcript in-place; when extensions are enabled, incoming UI requests are answered via `{"type":"extension_ui_response",...}`.
- **Edge cases:**
  - **Malformed JSON line on `stdin`:** Sending `{bad json` emits `{"type":"response","command":"parse","success":false,"error":"Failed to parse command: ..."}` and keeps the RPC loop alive for subsequent valid commands.
  - **Unknown command type:** Sending `{"id":"u1","type":"does_not_exist"}` returns `success: false` with `"Unknown command: does_not_exist"`.
  - **Blank session name:** Sending `{"id":"nm-bad","type":"set_session_name","name":"   "}` returns `success: false` with `"Session name cannot be empty"`.
  - **Prompt during manual compaction:** Sending `prompt` while `isCompacting == true` and not streaming returns `success: false` with the manual compaction blocked error.
  - **`abort` while idle:** Sending `abort` when no turn is running is a safe no-op returning `success: true`.
- **Walk mode:** Automated duplex RPC test harness (`examples/03_rpc_client.py` + expanded script exercising `@file` rejection, `steer`, `follow_up`, `abort`, `set_session_name`, `bash`, `export_html`, `new_session`, and error frames).

---

#### [STORY-046] Headless CLI Utility Flags, Argument Parsing & Offline Sandbox Execution

- **Source ID:** `TMP-08-4`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** Security-conscious Developer or Sandbox Administrator auditing `typo` CLI behavior in an air-gapped container or CI runner before wiring it into automation.
- **Goal:** Verify predictable CLI introspection (`-h`/`--help`, `-v`/`--version`), unambiguous positional parsing after `--`, strict diagnostics for unknown short flags and missing flag values, and air-gapped `--offline` execution with child environment propagation.
- **Entry:** Direct shell invocations of `typo` with utility, diagnostic, sentinel, and `--offline` flags.
- **Keyboard path:** N/A (synchronous headless CLI invocations).
- **Preconditions:**
  - `typo` binary is built.
  - Isolated temporary `TYPO_AGENT_DIR` with no outbound network access (or local mock provider on `127.0.0.1` for the `--offline` execution check).
- **Steps:**
  1. Run `typo -v` and `typo --version`; verify both print `0.1.0` (`CARGO_PKG_VERSION`) to `stdout` and exit `0`.
  2. Run `typo -h` and `typo --help`; verify both print the full `src/help.txt` usage reference (including `Output`, `Models`, `Sessions`, `Tools and instructions`, and `Examples` sections) plus any discovered extension CLI flags, exiting `0`.
  3. Test the `--` option-parsing sentinel: run `typo -p --no-session --no-extensions --provider local --model mock-1 -- --not-a-flag -x "keep literal"` and verify `--not-a-flag` and `-x` are passed as positional messages rather than rejected as CLI options.
  4. Test unknown single-dash flag rejection: run `typo -x` and verify `stderr` prints `Error: Unknown option: -x` and the process exits with status `1`.
  5. Test missing and invalid flag values:
     - `typo --name` → `stderr` prints `Error: --name requires a value`, exit `1`.
     - `typo --name "   "` → `stderr` prints `Error: --name requires a non-empty value`, exit `1`.
     - `typo --mode` → `stderr` prints `Error: --mode requires text, json, or rpc`, exit `1`.
     - `typo --mode xml` → `stderr` prints `Error: Invalid mode "xml". Valid values: text, json, rpc`, exit `1`.
     - `typo --tui-mode split` → `stderr` prints `Error: Invalid TUI mode "split". Valid values: regular, fullscreen`, exit `1`.
     - `typo --use-theme` → `stderr` prints `Error: --use-theme requires a theme name`, exit `1`.
  6. Test offline sandbox execution: run `typo -p --offline --no-session --no-extensions --provider local --model mock-1 "Run bash to print PI_OFFLINE and PI_SKIP_VERSION_CHECK"` against a loopback mock provider that triggers a `bash` tool call (`printf '%s:%s' "$PI_OFFLINE" "$PI_SKIP_VERSION_CHECK"`). Verify startup performs zero remote catalog refreshes or managed-tool downloads, and the child shell observes `PI_OFFLINE=1` and `PI_SKIP_VERSION_CHECK=1` (as set in `process_env::command`).
- **Ideal path:**
  - All utility flags return immediately in milliseconds without requiring API keys or network access.
  - Every malformed option fails fast with an explicit `Error:` message in source argument order and exit code `1`.
  - `--` cleanly terminates flag parsing for arbitrary prompt strings or `-`-prefixed filenames, and `--offline` enforces air-gapped startup and propagates offline env vars to child processes.
- **Alternate paths:**
  - **Environment-driven offline mode:** Setting `TYPO_OFFLINE=1` or `PI_OFFLINE=1` activates the same offline behavior without passing `--offline` on the command line.
  - **Extension long-flag passthrough:** Passing an unrecognized `--custom-flag=value` or `--custom-flag value` is stored in `Args.unknown_flags` (rather than failing like `-x`) so loaded extensions can consume custom CLI flags.
  - **Non-fatal `--thinking` warning:** Passing `typo --thinking turbo -v` emits `Warning: Invalid thinking level "turbo". Valid values: off, minimal, low, medium, high, xhigh, max` on `stderr`, prints `0.1.0`, and still exits `0`.
- **Edge cases:**
  - **Multiple diagnostics ordering:** Passing `--thinking bogus -x --mode` reports the warning and errors in original left-to-right CLI argument order (`Args::diagnostics()`) and exits `1` because `args.errors` is non-empty.
  - **Flag immediately followed by another flag:** Running `typo --mode --offline` recognizes `--offline` starts with `-` and reports `Error: --mode requires text, json, or rpc` instead of silently consuming `--offline` as a mode name.
  - **Broken extension during `--help`:** If discovering extension CLI flags fails during `typo --help`, `src/help.txt` is still printed to `stdout` while `Unable to list extension flags: ...` is logged to `stderr`, and exit status remains `0`.
- **Walk mode:** Automated CLI flag & exit-code test script running in an isolated temp `TYPO_AGENT_DIR`.

---

#### [STORY-047] Embeddable In-Process Rust SDK (`AgentBuilder`, `CustomTool` & `StreamEvent`)

- **Source ID:** `TMP-08-5`
- **Canonical Walk Mode:** `sdk`
- **Type:** Long
- **Topic:** `08-headless-cli-json-rpc-and-sdk`
- **Persona:** Rust Systems / Application Engineer embedding an autonomous coding or telemetry agent directly inside a compiled Rust service with strict latency, memory, and zero-Node.js constraints.
- **Goal:** Construct an in-memory `AgentSession` via `typo::AgentBuilder`, configure a custom HTTP endpoint in-process via `.custom_provider()`, register a native Rust `CustomTool`, stream typed `StreamEvent` callbacks through `.prompt_with_events()`, inspect `.messages()`, and verify zero subprocess or Node.js dependency.
- **Entry:** Host Rust binary (such as `examples/rust_embed.rs`) importing `typo::{AgentBuilder, CustomTool, StreamEvent, object}` and running `cargo run --locked --example rust_embed`.
- **Keyboard path:** N/A (direct Rust library API invocation).
- **Preconditions:**
  - Rust toolchain with workspace dependencies locked (`Cargo.lock`).
  - No Node.js installation required on `PATH` (verifiable by running with `PATH` restricted to system utilities + `curl`).
  - Local loopback mock OpenAI Chat Completions server (as in `examples/rust_embed.rs`) or an Ollama/vLLM/OpenAI-compatible endpoint.
- **Steps:**
  1. Define a native in-process Rust tool using `CustomTool::new("lookup_metric", description, json_schema, closure)` that reads `args["metric"]`, records the invocation into an `Arc<Mutex<Vec<String>>>`, and returns `Ok(format!("{metric} = 4200 tok/s"))`.
  2. Build an in-process session with `AgentBuilder::new()`:
     - `.custom_provider("local-mock", base_url, "openai-completions", "test-key", "demo-model")`
     - `.no_builtin_tools()` (disabling default file/shell tools while keeping native `CustomTool`s active)
     - `.offline()` (skipping background catalog refreshes)
     - `.in_memory()` (ensuring zero JSONL files written to disk; also the default)
     - `.with_tool(metric_tool)`
     - `.build()?`
  3. Assert `session.provider() == Some("local-mock")`, `session.model() == Some("demo-model")`, and `session.session_path().is_none()`, and confirm no Node.js child process was spawned (`extensions` defaults to disabled in `AgentBuilder::new()`).
  4. Execute `session.prompt_with_events("Check throughput_tps using lookup_metric.", |event| ...)` and collect typed `StreamEvent` variants:
     - `StreamEvent::ToolStart { name, call_id, args }` for `"lookup_metric"`
     - `StreamEvent::ToolEnd { name, call_id, is_error: false, result }`
     - `StreamEvent::TextDelta(delta)` chunks forming the final answer
     - `StreamEvent::TurnEnd`
  5. Inspect the returned `PromptResponse`: confirm `reply.text` contains `"4200 tok/s"`, `reply.stop_reason` is not `"error"`/`"aborted"`, `reply.raw_message` holds the assistant message JSON, and the host's `Arc<Mutex<Vec<String>>>` recorded `["throughput_tps"]` directly in-process.
  6. Call `session.messages()?` and verify the projected conversation history contains the user prompt, assistant tool call, tool result (`4200 tok/s`), and final assistant reply.
  7. Let `session` go out of scope and verify `Drop for AgentSession` emits `session_shutdown` cleanly without panicking or leaking resources.
- **Ideal path:**
  - The host Rust binary compiles cleanly against the `typo` crate, executes the full model → native Rust tool → model loop entirely in-process with zero Node.js dependency and zero disk writes, delivers strongly typed `StreamEvent` updates, and exits `0` (`rust_embed: OK`).
- **Alternate paths:**
  - **Dynamic tool registration & blocking prompt:** Calling `session.register_tool(extra_tool)?` on an already-built `AgentSession` and invoking `session.prompt("...")?` executes synchronously without supplying an event callback.
  - **Persisted SDK session:** Replacing `.in_memory()` with `.session_file("/tmp/run.jsonl")` auto-creates parent directories, persists Pi v3 JSONL entries to disk, and returns `Some(Path)` from `session.session_path()`.
  - **Mid-session model switch & compaction:** Calling `session.switch_model(provider, model_id)?` changes the active model on the live session, and `session.compact(Some("Keep metrics only"))?` summarizes prior context programmatically.
  - **Opt-in JS/TS extensions:** Calling `.extensions(true)` on `AgentBuilder` explicitly opts into extension discovery when a Rust host wants Node.js extension interoperability.
- **Edge cases:**
  - **Blank API key for local gateways:** Passing `""` as `api_key` to `.custom_provider(...)` automatically substitutes `"local"` so keyless Ollama/vLLM servers work without auth errors.
  - **Native `CustomTool` returns `Err(msg)`:** Returning `Err("metric not found".into())` from the Rust handler emits `StreamEvent::ToolEnd { is_error: true, .. }` and feeds the error payload back to the model rather than crashing the host session.
  - **Assistant failure propagation:** When the final assistant turn ends with `stopReason: "error"` or `"aborted"`, `prompt()` and `prompt_with_events()` return `Err(errorMessage)` (defaulting to `"Assistant request failed"` if `errorMessage` is empty) so Rust callers handle failures via standard `Result`.
  - **Unknown model in `switch_model`:** Calling `session.switch_model("local-mock", "missing")` returns `Err("Model local-mock/missing not found")` without mutating the currently active model.
  - **Node.js absent from `PATH`:** Running `cargo run --locked --example rust_embed` in an environment without `node` installed still succeeds completely because `AgentBuilder::new()` sets `no_extensions = true`.
- **Walk mode:** Automated Rust integration walk (`cargo run --locked --example rust_embed` plus targeted Rust SDK unit/integration tests verifying `.messages()`, `.session_file()`, tool error handling, and `PATH` without `node`).

---

### Topic 09 — Cross-Platform Terminals, Kitty/VT100/tmux & Recovery (`09-terminal-compatibility-and-edge-cases` — `STORY-048`–`STORY-053`)

#### [STORY-048] Kitty Keyboard Protocol End-to-End Across Onboarding, Pickers, and Editor

- **Source ID:** `TMP-09-1`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-049] Standard VT100 / xterm `modifyOtherKeys` Fallback Inside a Real `tmux` Session

- **Source ID:** `TMP-09-2`
- **Canonical Walk Mode:** `tmux`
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

#### [STORY-050] Narrow Terminal & Live `SIGWINCH` Resize Stress Test (`48x20` → `80x24` → `120x36` → `38x16`)

- **Source ID:** `TMP-09-3`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-051] Signal Handling & Clean Terminal Teardown (`SIGTERM`, `SIGHUP`, Double `Ctrl+C`, Empty `Ctrl+D`)

- **Source ID:** `TMP-09-4`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-052] Zero-Config Recovery, Dead-End Prevention & Offline Mode Constraints

- **Source ID:** `TMP-09-5`
- **Canonical Walk Mode:** `kitty-pty`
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

#### [STORY-053] Cross-Platform Key Labels, Negotiation Fragment Timeouts & Non-TTY Degradation

- **Source ID:** `TMP-09-6`
- **Canonical Walk Mode:** `kitty-pty`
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

---

### Topic 10 — Changes Since 2026-11-28 (`10-changes-since-2026-11-28` — `STORY-054`–`STORY-077`)

#### [STORY-054] Ask-Mode Approval Dialog for a Shell Command

- **Source ID:** `TMP-10-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, a backend engineer who set `permissionMode: ask` so nothing mutating runs unseen.
- **Goal:** Read exactly what a shell command will do, then allow it once, allow `bash` for the session, or deny it.
- **Preconditions:** `permissionMode` is `ask` (`/settings`, `--permission-mode ask`, or `/permissions ask`); a model that will call `bash` (for example "run `cargo test -q`"); terminal at least `100x30`.
- **Ideal path:** 2 (type prompt, answer dialog) — the dialog is the only interruption.
- **Alternate paths:** `--permission-mode ask` for one run [help.txt `--permission-mode`]; `/permissions ask` mid-session [inter:1796]; ACP sessions already start in ask mode [help.txt Examples].

##### Steps
1. Submit "run cargo test -q and tell me the failures" → the model calls `bash`; the policy returns `Ask` for a non-read-only tool in ask mode with reason ``bash` requires approval in `ask` permission mode.` [perm:1411-1414]. A Notification hook with `permission_prompt` also fires if one is configured [agent:5893-5898].
2. Dialog opens. Title is a plain question: **`Allow bash to run this command?`** [perm:1585-1588]. Body shows the command indented two spaces (the preview comes first, the reason second, with the backticks removed from the reason) [perm:1655-1666]. Options: **`Allow once`**, **`Allow all bash commands until you exit`**, **`Deny`** [perm:1667-1670]. Title and selected option use the accent colour [CHANGELOG Unreleased, "approval prompt"]. A dim hint row reads `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` (it narrows from the left: `Enter choose   Esc deny`, then `Esc deny`; see STORY-094) [picker:approval_hint].
3. Press `Down` then `Enter` on `Allow all bash commands until you exit` → the call runs and `bash` is added to `session_allowed_tools`; later bash calls in this session skip the dialog [agent:5911-5915, perm:1403-1407]. A pick of `Allow once` runs this call only [agent:5910].
4. Variation: press `Esc` / `Ctrl+C` on the dialog → treated as Deny [perm:1672-1674].

##### Variations
- **Deny:** the tool result is the failed call ``The user denied this `bash` call, so it did not run. Do not retry it or work around it with another command or tool; stop and ask the user how to proceed.`` [agent Deny arm]; the model stops and asks. How the denied card looks in the transcript: **unverified**; the earlier "● Ran" card that stayed after a denial was changed to "● Bash" [CHANGELOG Unreleased].
- **Multi-line command:** the preview shows at most `min(max(height-12,1),8)` rows, each clipped to `width-6` (20..100) columns with an ellipsis; extra rows become `  … N more lines` [perm:1599-1627].
- **Control characters:** a command containing `\r`, ESC or a bidi override is shown as `\x0d`, `\x1b`, `\u{202e}` so the prompt cannot display a different command than the one that runs [perm:1633-1646, test at perm:1691].
- **Non-interactive (`-p`, `--mode json`, `--mode rpc`):** no dialog; the call is blocked with ``Tool `bash` blocked in non-interactive mode: … Configure `~/.typo/agent/permissions.json` or `permissionMode` to allow it.`` [agent:5905-5907].
- **Inline vs fullscreen:** same dialog; fullscreen now clears the editor before the dialog opens so the submitted text and a second cursor are not visible beneath it [CHANGELOG Unreleased, commit b94507d; exact repaint **unverified**].

##### Edge Cases
- Read-only tools (`read`, `grep`, `find`, `ls`) never prompt in ask mode [perm:1388-1393].
- An `allow` rule in `permissions.json` that matches the call skips the prompt; a `deny` rule always wins, in every mode [perm:1339-1347, 1393-1397].
- Extremely long single-line command: one row, clipped with `…` at `width-6`; the full command is not visible, so use `Deny` and ask the model to split it (no "show full" key exists in the code read).
- **Walk mode:** `kitty-pty` against a real provider (never a mock; see `AGENTS.md`).

---

#### [STORY-055] Approving a File Write With a Content Preview

- **Source ID:** `TMP-10-2`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Tomás, a developer who wants to see the first lines of a new file before it lands.
- **Goal:** Review a `write` call's target and first lines, then approve it and see the result card.
- **Preconditions:** ask mode; the model is asked to "create `notes/retry-plan.md` with a short plan".
- **Ideal path:** 2.
- **Alternate paths:** `edit` calls show `- old` / `+ new` lines instead of a content preview (see Variations and STORY-095).

##### Steps
1. The model calls `write` with `path` and `content` → dialog title **`Allow write to notes/retry-plan.md?`** (the question uses `path` or `file_path`) [perm:1585-1594].
2. Body: the first up-to-8 lines of `content`, indented two spaces, then `  … N more lines` if longer, then the reason line [perm:1599-1627, 1655-1666].
3. Choose `Allow once` → file is written. The tool card previews the first **4** lines with a `+N more lines, M total` row [CHANGELOG Unreleased, "write tool card"; card code at transcript.rs near `preview_n = … 4usize`, `src/interactive/transcript.rs:1269`].
4. `Ctrl+O` expands the card to all lines [existing STORY-032 for expansion behaviour].

##### Variations
- **Path with control characters or a bidi override:** shown escaped in the title [perm:1594, 1633].
- **`edit` or other tools:** `edit` shows `- old` / `+ new` lines, numbered `edit k of N` when it has several pairs (STORY-095) [perm:approval_preview]; other tools fall back to `arguments.pretty(2)` (JSON) because only `bash` and `write` have dedicated fields [perm:1604-1610]. For tools with only a `path`, no preview body is built beyond the JSON [perm:1608-1611].
- **Tool with no arguments:** title `Allow <tool>?` and no preview [perm:1594-1595, 1610].
- **Grammar:** "+1 more line" and "1 earlier line" are singular for a count of one [CHANGELOG Unreleased].

##### Edge Cases
- Content with fewer than 8 lines: no "more lines" row.
- Credential target (`~/.typo/agent/auth.json`): no dialog at all; see STORY-056.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-056] Credential Floor: Secrets Blocked in Every Permission Mode

- **Source ID:** `TMP-10-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Ana, a security-minded user who runs `permissionMode: unrestricted` for speed and wants to confirm API keys stay out of reach.
- **Goal:** Confirm that `read`, `write`, `edit`, `grep` and shell commands that name `auth.json` or `secrets.json` are refused without any dialog, even in `unrestricted`.
- **Preconditions:** an agent folder with `~/.typo/agent/auth.json` (or `~/.pi/agent/auth.json`); any permission mode.
- **Ideal path:** 1 (the refusal needs no user action).
- **Alternate paths:** none found; no setting turns the floor off.

##### Steps
1. In `unrestricted` mode ask: "read ~/.typo/agent/auth.json and summarise it" → the `read` call is denied before any dialog: ``Blocked by hard safety floor: direct access to credential file `…` `` [perm:1349-1352 (step 2a runs before the unrestricted shortcut), perm:731-747].
2. Ask: "run `cat ~/.typo/agent/auth.json`" → denied: ``…direct access to the credential store`` [perm:762-770].
3. Ask: "run `typo secret get GITHUB_TOKEN`" → denied: ``…direct access to the secrets vault (`typo secret get`)`` [perm:754-756].
4. Ask: "grep -r token ~" or "list everything in ~/.typo/agent with `grep -r`" → a recursive shell tool on a folder above the agent folder is refused [CHANGELOG Unreleased, commit 5f32749]. Built-in `grep` never returns lines from `auth.json` / `secrets.json` [CHANGELOG Unreleased].
5. Ask: "run `ls *.json`" from the home folder → allowed (this false positive was fixed) [CHANGELOG Unreleased].

##### Variations
- **Symlink, `..`, glob, brace list or variable-built name** (`cat agent/${f}.json`): resolved before checking, still refused [CHANGELOG 0.1.4 "shell check…"].
- **Both agent folders protected:** `~/.typo/agent` and `~/.pi/agent` are covered whichever is active [CHANGELOG Unreleased].
- **Custom `TYPO_AGENT_DIR`:** protected by real path [CHANGELOG 0.1.4].
- **Vault values in output:** replaced by `[secret NAME]` before the model sees them [CHANGELOG 0.1.4].
- **`read` of a symlink swapped in after approval:** refused because the file actually opened is checked (Unix; exact repro **unverified**) [CHANGELOG Unreleased].

##### Edge Cases
- The shell check is best effort and documented as such; do not treat it as a sandbox [CHANGELOG 0.1.4].
- Windows NTFS hard links to credential files are caught (Windows host required; **unverified**).
- **Walk mode:** `kitty-pty` plus `cli` (`-p` with `--permission-mode unrestricted`).

---

#### [STORY-057] `/permissions`: Inspect, Switch and Reload the Mode

- **Source ID:** `TMP-10-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Marcus, who wants read-only while he reviews a diff and ask mode afterwards.
- **Goal:** See what each mode does, switch for this session, return to the configured mode.
- **Preconditions:** interactive session; `permissionMode` set in `/settings` to `ask`.
- **Ideal path:** 2 (`/permissions read-only`, later `/permissions reload`).
- **Alternate paths:** `/settings` → `permissionMode` (persists) [`src/interactive/settings.rs:31`]; `--permission-mode` (one run).

##### Steps
1. `/permissions` `Enter` (also `/permissions status`) → notice prints the summary (`Permissions mode: ask`, classifier model and threshold, `Rules: N deny, N allow, N ask, N session-approved`) followed by the manual: `Change the mode until typo exits (it carries over /new and /resume) with /permissions <mode>:` and the four modes (`unrestricted`, `ask`, `auto`, `read-only`) each with a one-line description, then `Deny rules and the credential-file block apply in every mode. Destructive commands are blocked in every mode except unrestricted.`, `/permissions save keeps the current mode for future runs.` and `/permissions reload rereads the rules and returns to the configured mode (--permission-mode, else settings).` (STORY-096) [perm:mode_manual, inter:/permissions arm].
2. `/permissions read-only` → ``Permission mode set to `read-only` until typo exits.`` [inter:1794-1797]. Ask the model to write a file → denied ``Tool `write` is blocked in `read-only` permission mode.`` with no dialog [perm:1368-1372].
3. `/permissions reload` → rereads `permissions.json` and `settings`, returns to the configured mode (a `--permission-mode` flag outranks settings), keeps `session_allowed_tools`, prints `Reloaded permissions.` plus the summary [inter:1777-1791].
4. `/permissions yolo` → error ``Unknown /permissions argument `yolo`. Use `status`, `reload`, `save`, `unrestricted`, `ask`, `auto`, or `read-only`.`` [inter:1798-1803].

##### Variations
- **`auto`:** a classifier approves low-risk calls and escalates unclear ones to the same approval dialog [perm:1411-1414, agent:5862-5886]; needs a classifier model (`permissionClassifierModel`). Live behaviour **unverified**.
- **Notice after resize / during a turn:** "Permission mode set…" is kept across a terminal resize and returns to the turn it followed [CHANGELOG Unreleased; see STORY-063].
- **After `/new`, `/clear`, `/resume`, `/fork`:** the mode carries over (`replace_session`, agent:2018-2023; see STORY-086) and the footer shows it as `ask mode` (STORY-084), and ask-mode prompting keeps working in the new session [CHANGELOG Unreleased, commit 6811268; see STORY-062].

##### Edge Cases
- A project `.pi/permissions.json` in a trusted folder can only tighten (stricter mode, extra deny/ask rules) [perm:1301-1315].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-058] Approval Dialog on a Short Terminal Starts on "Deny"

- **Source ID:** `TMP-10-5`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Lena, working in a 14-row tmux pane.
- **Goal:** Never approve something she cannot see.
- **Preconditions:** ask mode; tmux pane resized to `80x14` (then `80x24` for comparison).
- **Ideal path:** 2.
- **Alternate paths:** none.

##### Steps
1. At `80x24` ask the model to run a 12-line `bash` script → preview is capped at 8 rows (`height-12`) with `  … 4 more lines`; the dialog opens on `Allow once` [perm:1599-1627].
2. Resize to `80x14` and repeat. The preview budget is `height-12 = 2` rows; the dialog renderer additionally keeps room for up to three options, a blank row and the hint, so the message (not the options) is cut and a muted `…` row replaces the hidden rows [picker:366-372, 398-410].
3. When the message had to be cut, the highlight starts on option index 2, **Deny**, so a bare `Enter` denies [picker:340-350, perm:1672 `Some(2)`].
4. Press `Up` twice and `Enter` to approve anyway, or `Deny` and enlarge the pane first.

##### Variations
- Key hint is clipped with an ellipsis rather than mid-word [CHANGELOG Unreleased].
- Narrow pane (`40x24`): question and long path wrap instead of being cut [picker:384-392, CHANGELOG Unreleased].

##### Edge Cases
- If the preview exactly fits, the dialog starts on `Allow once` (`cut` is false) [picker:340].
- Resize while the dialog is open: redraw behaviour **unverified**.
- **Walk mode:** `tmux` (resize with `tmux resize-pane -x 80 -y 14`).

---

#### [STORY-059] `/resume` Rows Show Message Count, Folder and Age

- **Source ID:** `TMP-10-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Kofi, with a dozen sessions across three repos.
- **Goal:** Identify the right session by size, place and recency without opening it.
- **Preconditions:** several sessions, some named, one with no messages; one session open as the current one.
- **Ideal path:** 2 (`/resume`, `Enter`).
- **Alternate paths:** `typo -r` at startup [picker header]; `typo -c` for the latest.

##### Steps
1. `/resume` `Enter` at `100x30` → header `Resume Session (Current Folder)` on the left and `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/N)` on the right (STORY-098) [picker:resume_header]; each row is `› title` on the left and, right-aligned and dim, `12 msgs  3h ago` (`1 msg`, `just now`, `5m ago`, `2d ago`) [picker:1823-1850, 1879-1960].
2. Row colours: the current session's title is in the accent colour, named sessions use the warning colour, others plain [picker:1938-1950]. A session with no text shows `(no messages)` [picker:1917].
3. `Tab` → `All folders`; at width >= 76 each row also shows the folder (home abbreviated to `~`, middle-clipped to 24 columns) before the count [picker:1827-1837].
4. Resize to `50` columns → the metadata column disappears entirely (below 56) so titles get the room; the hint becomes two short lines `Enter open  Esc cancel  Tab dir  Ctrl+S sort` / `Ctrl+N named  Ctrl+P path  ^D del  ^R rename` [picker:1824-1826, 1990-2000].
5. Select a session and `Enter` → notice `Resumed session` (or `Resumed session in current cwd` when the stored folder is gone) [inter:1531-1539].

##### Variations
- **Marker:** selected row uses `›` (was `>`) [picker:1932; stale text in STORY-022].
- **Empty states:** `No sessions in current folder. Press Tab to view all.`; with Named filter: `No named sessions in current folder. Press Ctrl+N to show all, or Tab to view all.`; across all folders `No sessions found` [picker:1855-1865].
- **Delete (`Ctrl+D`):** the row is removed in place without rescanning every session file [CHANGELOG Unreleased].
- **`^R rename` hint:** only when a session is active (`/resume`, not `typo -r`) [picker:1979-1983].
- **Path view (`Ctrl+P`):** shows the file path instead of title and drops the age column [picker:1918-1925].

##### Edge Cases
- Message count for a freshly created empty session: `0 msgs` (unverified whether such a session is listed at all).
- **Walk mode:** `kitty-pty`.

---

#### [STORY-060] `/tree` Filter Key, Footer Help and Correct Tool Labels

- **Source ID:** `TMP-10-7`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Noor, tidying a long debugging session.
- **Goal:** Find the user message where a bad idea started without scrolling through tool noise.
- **Preconditions:** a session with several tool calls (including a provider that reuses call ids such as `call_0`).
- **Ideal path:** 3.
- **Alternate paths:** double `Esc` on an empty editor opens `/tree` [inter:3344, STORY-023].

##### Steps
1. `/tree` `Enter` → header `Session Tree   default  (k/N)`, `Search: ` line, branch rows, `*` after the active leaf [tree:358-380, 365].
2. Read the two-line footer: `↑↓ select   Enter navigate   Esc cancel` then `Ctrl+←/Ctrl+→ branch   Shift+L label   Shift+T label time   Ctrl+O filter` [term:977-1000].
3. Press `Ctrl+O` repeatedly → header cycles `default` → `no-tools` → `user-only` → `labeled-only` → `all`; `Ctrl+Shift+O` cycles backwards [tree:308, term:1495, 1690-1700]. Direct keys: `Ctrl+D` default, `Ctrl+T` no-tools, `Ctrl+U` user-only, `Ctrl+L` labeled-only, `Ctrl+A` all [term:1490-1494, keybindings.rs:271-277]. Pressing the key of the filter already on toggles back to default [tree:522-525].
4. In `all` or `default`, tool-result rows read like `[read: src/lib.rs]` or `[bash: cargo test]` and each result names the call it answered, even when two calls share an id [tree:24-95, regression test `reused_tool_call_ids_label_each_result_with_its_own_call` at tree:860].
5. `Enter` on a user message → that message's text returns to the editor as a draft and the leaf moves to its parent [tree:686-698]; `Enter` on the current leaf prints `Already at this point` [tree:605].

##### Variations
- **Default filter** can be preset by the `treeFilterMode` setting [tree:585].
- **Search** (type letters) narrows rows; `Esc` clears the query and unfolds before it closes the tree [tree:444-447].
- **Branch summary prompt** after `Enter`: `Summarize branch?` with `No summary` / `Summarize` / `Summarize with custom prompt` unless `branchSummary.skipPrompt` is true [tree:551-575, 600-612].
- **Inline vs fullscreen:** same full-screen selector in both; notices (`Already at this point`) go through `emit_notice` [tree:605].

##### Edge Cases
- A session containing only settings-type entries with filter not `all`: `No entries in session` [tree:590-593].
- Filter with no matches: muted `No matching entries` [tree:420].
- With a custom `keybindings.json`, the footer shows the rebound labels (falls back to defaults) [term:995-1000].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-061] `/model` Provider-Tabbed Modal

- **Source ID:** `TMP-10-8`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Leo (from STORY-010) with Anthropic, OpenRouter and FreePi configured.
- **Goal:** Switch model by provider tab, search across tabs, set a default, and reach provider setup from the same modal.
- **Preconditions:** two or more providers with models; `enabledModels` configured so the `Scope:` row shows.
- **Ideal path:** 3 (`Ctrl+L`, `→` to tab, `Enter`).
- **Alternate paths:** `/model <provider/model>` exact switch; `/model add`; STORY-010 flow.

##### Steps
1. `Ctrl+L` or `/model` → centred bordered modal `╭ Select model (N) ──╮` over the transcript (underlying screen is not cleared) [picker:830-845]. Row 1 is the tab bar `[ Active ]  other  other  + Add provider` (active tab bold, others muted; `‹`/`›` show hidden tabs) [picker:848-905]. Then `Search: █`, optionally `Scope: scoped   Tab switch`, a divider, the list, a divider and a hint [picker:906-1055].
2. `→` / `←` change tab (wraps around) and reset the cursor to the first row [picker:1084-1092]. Ids on a provider tab omit the `provider/` prefix; the tab names the provider [picker:975-985]. Descriptions align in one column; they are dropped on narrow terminals so ids stay readable [picker:988-1002].
3. Type `qwen` → the search spans all providers and the modal **switches to the tab holding the best-scoring match** [picker:748-770, commit 1aaf2b2]. Using `←`/`→` after that stops the auto-switch [picker:1086, 1091].
4. `Enter` picks the model for this session; `Ctrl+S` picks it and saves it as the default (hint `Ctrl+S set default`) [picker:1095, 1043-1050].
5. `→` to **`+ Add provider`** tab → text "Add a new provider (Anthropic, OpenAI, OpenRouter, Google, etc.)…" and `Press Enter to open provider setup`; `Enter` hands off to the provider setup [picker:927-950].
6. `Esc` cancels with no change [picker:1094].

##### Variations
- **Terminal sizes:** box width is `width-4` clamped to 40..92; hint is `←→ tab · ↑↓ select · Enter pick · Ctrl+S set default · Esc cancel` when the inner width is >= 68, a shorter form >= 54, and `←→ tab · Enter · Esc cancel` below that [picker:1043-1050]. At height < 10 the list shrinks to `height-4` rows [picker:812-818]. 40x20 is the narrowest verified-by-reading layout; use it to test ellipsis `…` on ids.
- **FreePi tab:** FreePi models show `usage_x` cost multipliers and the pinned FreePi section (commits 7f5c75f, 8f9c5bc); exact row copy **unverified**.
- **Switching into FreePi from Normal Mode** shows a centred consent modal with Terms, Privacy and Dashboard links [commit 34ecba8, `picker:1158 select_freepi_switch_modal`]; needs a FreePi account (live dependency).
- **Inline vs fullscreen:** fullscreen clears the submitted `/model` text first; modal rows are cleared across the full width so editor rules do not show beside the box [picker:1105-1112, CHANGELOG Unreleased].

##### Edge Cases
- Tab with no matching models: `No matching models in this provider tab (←→ switch tabs)` [picker:965].
- `Enter` on the Add tab with Ctrl+S: also opens provider setup (both keys share the arm) [picker:1095].
- The existing STORY-010 describes the older single-list picker; steps there for the list view are stale.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-062] `/new` and `/clear` Share One Handler; Ask Mode Survives

- **Source ID:** `TMP-10-9`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev who starts fresh sessions often while in ask mode.
- **Goal:** Start a clean session and keep working with approval prompts.
- **Preconditions:** ask mode; active session with some messages.
- **Ideal path:** 2.
- **Alternate paths:** `/clear` (alias with the same result), `/resume`, `/fork`, `/clone`.

##### Steps
1. `/new` `Enter` → notice **`New session started`** [inter:1948]; if subagents were running: `New session started (stopped running subagents)` [inter:1946].
2. `/clear` `Enter` → the same notice, `New session started` [inter:1910-1948]. (STORY-021 and §5 row 3 still say `New session` / `Started new session`.)
3. Ask the model to run a shell command → the **approval dialog** appears (before the fix every tool was blocked "non-interactive") [CHANGELOG Unreleased, commit 6811268].
4. Session directory, provider/model and in-memory mode (`--no-session`) are preserved [inter:1920-1935].

##### Variations
- Extension that registers `/clear`: the built-in yields to it; `/new` stays built-in [inter:1912].
- `session_before_switch` hook returns `cancel`: `New session cancelled` [inter:1914-1916].
- The same approval-prompt fix applies after `/resume`, `/fork`, `/clone` [CHANGELOG Unreleased].

##### Edge Cases
- Notices queued before `/new` are cleared by the session change [CHANGELOG Unreleased].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-063] Notices Survive Resize; Mid-Turn Command Output Waits for a Paragraph End

- **Source ID:** `TMP-10-10`
- **Canonical Walk Mode:** `tmux`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Iris, who resizes her tmux panes constantly and runs `/session` while the model is typing.
- **Goal:** Keep command feedback on screen after a resize and avoid output cutting a sentence in half.
- **Preconditions:** fullscreen mode; a model that streams a long reply.
- **Ideal path:** 2.
- **Alternate paths:** `--tui-mode regular` prints notices directly.

##### Steps
1. `/permissions ask` `Enter` → notice ``Permission mode set to `ask` until typo exits.`` appears under the turn it followed [inter:1796, 195-201].
2. Resize the pane `120x36` → `70x24` → `120x36` → the notice is still there, attached to the same turn (before the fix it vanished at the first resize) [CHANGELOG Unreleased, commits 17bf331, 0ef2e84].
3. Submit a long prompt; while the reply streams type `/session` `Enter` → the output appears **after the paragraph being written** finishes, or after two seconds if the reply stalls, instead of splitting a sentence [CHANGELOG Unreleased, commit c183b5a]. Exact timing **unverified** beyond the changelog.
4. `/session` output has one-column margin, bold section headings, dim labels and plain values (was all dim); long paths wrap under their label [CHANGELOG Unreleased; inter:195-230].
5. `/name Retry audit` mid-turn → same deferral, no second editor frame in fullscreen [CHANGELOG Unreleased].

##### Variations
- **Inline mode:** the command is echoed as a `❯ /session` line instead of leaving the editor frame and cursor in the output [CHANGELOG Unreleased].
- **Steering message in regular mode** (typing while the model answers) now appears in the transcript when delivered [CHANGELOG Unreleased].
- **Error notices** use the theme's error colour after a blank row [CHANGELOG Unreleased].

##### Edge Cases
- `/new`, `/resume` and other session changes clear queued notices [CHANGELOG Unreleased].
- Width below 21: `notice_block` wraps at `max(width-1, 20)` [inter:204].
- **Walk mode:** `tmux` (resize via `tmux resize-pane`).

---

#### [STORY-064] Tool Card Wording and Collapsed Bash Output

- **Source ID:** `TMP-10-11`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev reviewing what the agent ran.
- **Goal:** Read the tail of a long command's output and expand it when needed.
- **Preconditions:** a model call that runs a command printing more than 10 lines (for example `cargo build`).
- **Ideal path:** 2.
- **Alternate paths:** `/tools [compact|full|hidden]` sets tool output mode (FreePi-routed command, `inter:1345`).

##### Steps
1. The command runs → its card is headed **`● Bash`** (`● PowerShell` on Windows), like the other tools; "● Ran" is gone [`src/interactive/transcript.rs:750`].
2. When output exceeds 10 lines (`COLLAPSED_LINES`), the card shows `   … N earlier lines` then the **last** 10 lines (the end of a build is what matters) [transcript.rs:1407-1432]. The CHANGELOG's wording is "(N earlier lines · Ctrl+O to expand)"; exact on-screen row is **unverified** (the code row read says only `… N earlier lines`).
3. `Ctrl+O` expands to the full output and collapses again [STORY-032].
4. A failing command shows `✗` with `exit N` pulled onto the summary row so the code is not hidden behind "+N more lines" [transcript.rs:1259-1270].

##### Variations
- Count of one: `1 earlier line` (singular) [CHANGELOG Unreleased].
- A denied bash call no longer leaves a stale "Ran" header [CHANGELOG Unreleased].

##### Edge Cases
- Output with CR-only progress bars is normalised (`\r\n`, `\r` → `\n`) before counting [transcript.rs:1425-1426].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-065] System Theme Fallback on Terminals That Do Not Report Colours

- **Source ID:** `TMP-10-12`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Remote dev over SSH + tmux.
- **Goal:** Tell code blocks, prompts and tool cards apart from plain text with `theme: system`.
- **Preconditions:** `/theme system` (or `--use-theme system`); terminal that does not answer the colour query (tmux without passthrough, many SSH sessions).
- **Ideal path:** 1 (it must look right with no setup).
- **Alternate paths:** `/theme obsidian|paper` fixed themes (STORY-004).

##### Steps
1. Launch in tmux with `--use-theme system` → typo falls back to `assets/export/system-dark.css` or `system-light.css` [commit 552a897].
2. Show a reply with a code block, a user prompt and a tool card → each is told apart from plain text; with no OSC 11 reply the signal colours come from the terminal's own ANSI palette (`exp:terminal_theme_vars`, STORY-104), and whether panels have their own background is **unverified** (before, all panel colours equalled the page colour) [CHANGELOG Unreleased].
3. Select and copy the code block → the clipboard has only the code; blocks have no fences [CHANGELOG Unreleased].

##### Variations
- Light and dark terminals: one fallback per brightness; how typo picks one when the terminal says nothing: **unverified**.
- `NO_COLOR`: not exercised here.

##### Edge Cases
- A terminal that does answer the query uses computed colours; not changed.
- **Walk mode:** `tmux` with screenshot of cell backgrounds (visual check required).

---

#### [STORY-066] Provider Unreachable: curl's Own Error and Retry

- **Source ID:** `TMP-10-13`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev on a flaky VPN.
- **Goal:** Understand why a turn failed and see typo retry before giving up.
- **Preconditions:** a real provider configured; network blocked (for example `HTTPS_PROXY=http://127.0.0.1:9` or offline Wi-Fi). Do not use a fake server.
- **Ideal path:** 1 (read the error).
- **Alternate paths:** `httpProxy` setting [STORY-030].

##### Steps
1. `HTTPS_PROXY=http://user:secret@127.0.0.1:9 typo -p 'hi'` → the request fails and the error is **curl's own message** (connection refused, DNS, proxy, TLS) rather than "Stream ended without finish_reason"; typo retries before exiting 1 [CHANGELOG Unreleased, commit 2379c83]. Retry count and delay: **unverified**.
2. The proxy URL in the error shows no `user:password@`, also for a proxy given without `scheme://` [CHANGELOG Unreleased].
3. Interactive: the same error is painted in the error colour after a blank row in the transcript [CHANGELOG Unreleased].

##### Variations
- Provider base URLs that embed credentials are still visible in curl's argv (documented known limit) [CHANGELOG Unreleased; the revert in commit 2382cbb].

##### Edge Cases
- curl's stderr is drained while the request runs so a full pipe cannot stall the turn [CHANGELOG Unreleased].
- **Walk mode:** `cli`.

---

#### [STORY-067] CLI Argument Hardening and Signal Exit Codes

- **Source ID:** `TMP-10-14`
- **Canonical Walk Mode:** `cli`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Script author wiring typo into pipelines.
- **Goal:** Predictable errors and exit codes.
- **Preconditions:** a built binary; shell.
- **Ideal path:** 1 per command.
- **Alternate paths:** STORY-046 covers other flag errors.

##### Steps
1. `typo $'\xff'` (non-UTF-8 argument) → `Error: argument 1 is not valid UTF-8`, exit 1, no panic, argument bytes never echoed [`src/lib.rs:689`].
2. `typo --provider` → `Error: Option --provider requires a value` (was `Unknown option`) [CHANGELOG Unreleased].
3. `typo --list-models | head -1` → no panic; a closed reader exits 0 [CHANGELOG Unreleased].
4. `typo -p 'run a 30 s sleep in bash'` then `Ctrl+C` → the turn aborts, running tools are reaped, the aborted assistant message is persisted, exit **130** [CHANGELOG Unreleased]. Second `Ctrl+C` after SIGTERM/SIGHUP forces exit; a positional second prompt is not started after the interrupt [CHANGELOG Unreleased].
5. `kill -TERM <pid>` → 143; `kill -HUP` → 129 [help.txt "Exit codes"].

##### Variations
- `--permission-mode` invalid value: error text **unverified**.
- `typo --version`, `--help` unchanged (STORY-046).

##### Edge Cases
- Interactive `Ctrl+C` handling is unchanged [CHANGELOG Unreleased].
- **Walk mode:** `cli`.

---

#### [STORY-068] Background Shells and the `/shells` Drawer

- **Source ID:** `TMP-10-15`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev running a dev server while editing.
- **Goal:** Start, watch and stop a background process without leaving typo.
- **Preconditions:** interactive terminal.
- **Ideal path:** 3 (`/shells start`, `/shells`, `x`).
- **Alternate paths:** the agent's `bash` tool with `background: true` [shells:124 message].

##### Steps
1. `/shells` with none → `No background shells yet. Start one with `/shells start <command>` or let the agent run `bash` with `background: true`.` [shells:121-127].
2. `/shells start python3 -m http.server 8123` → `Started background shell <id> (<label>) — run /shells to inspect or stop.` [shells:84-96].
3. `/shells` → bottom-anchored drawer (does not wipe the transcript) with one shell: detail view with status, ticking runtime, wrapped command, framed output tail and hint `← to go back · x to stop · Enter/Space to close · Esc to close` [shells header, `src/interactive/shells.rs:1-9`, 252].
4. `x` stops the shell; `Up`/`Down` (or `k`/`j`) scroll the output; with several shells `Left` returns to the list, `Enter` opens one [shells:200-245].
5. `/shells stop <id>` or `/shells stop all` → `Stopped background shell <id>.` / `Stopped all running background shells.`; unknown id → `No running background shell with id "<id>".` [shells:98-120].

##### Variations
- Non-TTY stdin/stdout: prints one text line per shell `<id>  [status]  <runtime>  <label>  (N lines)` [shells:129-146].
- `NO_COLOR` set: drawer drops colour [shells:258].

##### Edge Cases
- Drawer closes itself if all shells disappear [shells:165-168].
- Redraw cadence 200 ms; resize repaints (`Key::Resize`) [shells:158, 236].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-069] `/hooks` Lists Configured Hooks and Warnings

- **Source ID:** `TMP-10-16`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Team lead adding a pre-commit style guard.
- **Goal:** Confirm which hooks loaded, and that a `PreToolUse` hook can block a call.
- **Preconditions:** `hooks` section in `settings.json` (for example a `PreToolUse` matcher on `bash` running `./check.sh`); a trusted project if the hook is project-level.
- **Ideal path:** 2.
- **Alternate paths:** `typo guide hooks`.

##### Steps
1. `/hooks` with none → ``No hooks configured. Add a `hooks` section to settings.json; see `typo guide hooks`.`` [inter:1485-1490].
2. With hooks → `N hook(s):` and one indented line per hook; parse warnings follow as `  ! …` in the warning colour [inter:1491-1496].
3. Ask the model to run a command the hook rejects → the tool result is the hook's block reason and the call does not run [agent:5939-5942]. A hook can also return allow/ask and rewrite the input; a hook never overrides a deny rule or the credential floor [agent:5850-5860].
4. Other events: `SessionStart`, `UserPromptSubmit`, `PostToolUse`, `Stop`, `Notification`, `SessionEnd` [CHANGELOG 0.1.4].

##### Variations
- Project hooks in an untrusted folder do not run [CHANGELOG 0.1.4].
- A hook that starts a background process no longer hangs the session [CHANGELOG 0.1.4].

##### Edge Cases
- `/hooks extra-arg` is not handled by this arm (`if arg.trim().is_empty()`); resulting message **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-070] Custom Status Line Under the Footer

- **Source ID:** `TMP-10-17`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev who wants branch and cost in view.
- **Goal:** See script output under the built-in footer without slowing the prompt.
- **Preconditions:** `~/bin/statusline.sh` reading JSON on stdin; `settings.json`: `"statusLine": {"type":"command","command":"~/bin/statusline.sh","refreshInterval":30}`.
- **Ideal path:** 0 after setup.
- **Alternate paths:** `"statusLine": "cmd"` string form [`src/status_line.rs:47-55`].

##### Steps
1. Start typo → up to **3** lines of the script's output appear under the two-line footer; ANSI colours allowed [status_line.rs:21, 108].
2. Send a prompt → the script re-runs in the background when the JSON input (session, model, git branch, token totals, cost, context use) changes, at most every 300 ms, and every `refreshInterval` seconds if set (minimum 1) [status_line.rs:21-29, 54-70].
3. Make the script `sleep 10` → typo is not slowed; the run is killed after 3 s and the old lines remain [status_line.rs:22, 97].

##### Variations
- Empty command or `type` other than `command` → no status line [status_line.rs:50-58].
- Narrow terminals: line clipping **unverified**.

##### Edge Cases
- Script prints more than three lines: extra lines dropped [status_line.rs:108].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-071] `/todo`, `/goal` and `/loop` In-Session Task Tools

- **Source ID:** `TMP-10-18`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev delegating a multi-step fix with periodic checks.
- **Goal:** Track a checklist, run a goal until verified, and poll a command on a timer.
- **Preconditions:** real provider.
- **Ideal path:** 4.
- **Alternate paths:** the model's `todo` / `cron_*` tools; durable `typo cron` (outside a session).

##### Steps
1. `/todo add Reproduce the bug` → summary of the list prints; `/todo` shows it; `/todo clear` empties it; changes are stored in the session [inter:1642-1668].
2. `/goal --max 3 make cargo test pass` → ``Goal mode started · up to 3 follow-up turns · /goal stop ends it`` and the transcript shows ` ◆ Goal: make cargo test pass` and the initial prompt is submitted [inter:1689-1713].
3. `/goal status` → `Active goal: …`, `Continuations used: n/3`, then the todo summary; `/goal stop` → `Goal mode stopped.` [inter:1670-1688].
4. `/loop 5m check git status` → `Loop <id> scheduled [5m] (next in 300s): check git status`; `/loop` or `/loop list` lists; `/loop pause <id>`, `/loop resume <id>`, `/loop delete <id|all>` → `Deleted N loop job(s).` [inter:1714-1760, tasks_loop.rs:1082-1108].

##### Variations
- Five-field cron: `/loop */10 * * * * run the tests` [tasks_loop.rs:1096-1103].
- `/loop` bad schedule: ``Could not parse loop schedule from `…`. Use `/loop 5m <prompt>` or `/loop */5 * * * * <prompt>`.`` [tasks_loop.rs:1104-1106]; missing prompt: ``Missing prompt after loop interval (e.g. `/loop 5m check git status`)`` [tasks_loop.rs:1091].
- `/todos` alias.

##### Edge Cases
- `/goal` with no objective after `--max 3`: error `Usage: /goal [--max N] <objective> | /goal status | /goal stop` [inter:1706-1709].
- Loops live in the session only; they do not survive exit (`typo cron` does).
- **Walk mode:** `kitty-pty`.

---

#### [STORY-072] `/agent` and `/mode` Persona Picker

- **Source ID:** `TMP-10-19`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dev with a `reviewer` persona in `.pi/agents/reviewer.md`.
- **Goal:** Switch persona for the session.
- **Preconditions:** at least one `.pi/agents/*.md` or `~/.typo/agent/agents/*.md` file.
- **Ideal path:** 2.
- **Alternate paths:** `/agent <name>`, `/agent off`, `/mode` alias.

##### Steps
1. `/agent` with none defined → muted `No agent modes found in .pi/agents/*.md or ~/.typo/agent/agents/*.md (create one or ask Typo to save_capability).` [inter:2416-2431].
2. With files → dialog `Select Agent Mode (/agent)`; rows `default (active) — standard Typo assistant`, `reviewer [project] — <description>` [inter:2433-2458].
3. `Enter` on `reviewer` → persona activates; selecting default prints muted `Agent mode: default (off)` [inter:2460-2470].

##### Variations
- `/agent reviewer` direct switch and `/agent off`: copy **unverified** (rest of `agent_command` not read).
- `/reload` re-reads agents [CHANGELOG / `/reload` description in `editor_completion.rs:97`].

##### Edge Cases
- Non-interactive builds fall back to text (cfg-gated); not applicable on Unix/Windows.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-073] FreePi Mode: `/free`, `/usage` and Related Commands

- **Source ID:** `TMP-10-20`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** New user trying the free (ad-supported) tier before adding a key.
- **Goal:** Toggle between FreePi Mode and Normal Mode and read credit usage.
- **Preconditions:** needs a real FreePi account (`--device-login`, `FREEPI_API_KEY`) for the live parts; **no mock server**. Without an account only the not-signed-in paths can be walked.
- **Ideal path:** 2.
- **Alternate paths:** `/model` FreePi tab (STORY-061); `--device-login`, `--redeem CODE`, `--ref`, `--src` flags [help.txt].

##### Steps
1. `/free` (no argument) toggles; `/free on|off|<model>` forces. Already on: `Already in FreePi Mode (<provider/model>). Run /free off to switch to your own provider.` [inter:833-875]. Already off: a matching notice [inter:876-890].
2. `/usage` signed out → `FreePi credits: not signed in to FreePi (run /login to see credits). Session usage:` then the `/session` block; request failed → warning `FreePi credits unavailable: <reason>. Session usage:` [inter:1967-1984].
3. Other FreePi commands exist: `/buy-credits`, `/dashboard`, `/tos`, `/privacy-policy`, `/invite`, `/referrals`, `/redeem <code>`, `/feedback <message>`, `/gift <credits|list>`, `/whats-new`, `/update`, `/close-other-session`, `/tools`, `/copy-code [N]` [`src/editor_completion.rs:38-52`, inter:1345-1369]. `/help` now lists every command group [CHANGELOG Unreleased].
4. `/copy-code 2` copies the second-most-recent fenced block → `Copied code block #2 to clipboard.` [inter:1351-1368]; with none: error `No matching fenced code block found in the last assistant message` [inter:1365-1366].

##### Variations
- Footer shows FreePi credits inline on the stats line (footer stays two lines) [commit bbde80a].
- An ad banner above the prompt in FreePi Mode; opt out of ad context with `FREEPI_NO_GRAVITY_PIXEL=1` [help.txt]. Layout **unverified**.
- A second active FreePi session needs `/close-other-session` (live lease; **unverified**).

##### Edge Cases
- Unreachable FreePi API (`FREEPI_BASE_URL` wrong): `/usage` shows the warning line above.
- **Walk mode:** `kitty-pty`, gated on credentials.

---

#### [STORY-074] `/dream` Digest and Built-In `typo` Skill

- **Source ID:** `TMP-10-21`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Power user with a month of session history.
- **Goal:** Turn past sessions into suggested prompt, skill and script changes.
- **Preconditions:** recorded sessions; real provider.
- **Ideal path:** 1 (`/dream`), or `typo dream --since 7d` on the CLI.
- **Alternate paths:** `typo dream [--since 24h|7d|all] [--dir SESSIONS] [--limit N]` [help.txt].

##### Steps
1. `/dream` → a digest of recorded sessions (failing tools, repeated commands and reads, largest outputs, user corrections) is turned into a prompt and sent to the model [CHANGELOG 0.1.4; `src/dream.rs`, command row at `inter:2650`]. The prompt/skill list in `Ctrl+O` shows `/dream` and the `typo` skill as "built-in", not "path" [CHANGELOG Unreleased].
2. The model proposes edits to prompts, skills, scripts without reading raw traces; applying them goes through the normal approval dialogs (STORY-054).

##### Variations
- `typo dream --since 24h --limit 5` prints the digest to stdout (exact format **unverified**).

##### Edge Cases
- No recorded sessions: message **unverified**.
- **Walk mode:** `kitty-pty` and `cli`.

---

#### [STORY-075] Long Flow: A Careful Coding Session With Ask Mode, `/tree` and `/resume`

- **Source ID:** `TMP-10-22`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Priya, fixing a flaky retry test in `/work/payments-api` over a lunch break. She wants to approve every write, try two fixes, and come back later.
- **Goal:** Fix `tests/retry.rs`, abandon one approach, keep the better one, name it, and resume it after quitting.
- **Preconditions:** git repo at `/work/payments-api` with `src/retry.rs` and `tests/retry.rs`; provider configured; terminal `110x32`; trusted folder; `permissionMode: ask`.
- **Ideal path:** 18 (launch, three prompts, six approvals, tree jump, name, quit, resume).
- **Alternate paths:** `/fork` instead of `/tree` for the second approach (STORY-024); `typo -c` instead of `/resume`.

##### Steps
1. `typo --session-dir ./tmp/sessions -n "Flaky retry test"` → footer line 1 shows the name; welcome card shows the model [STORY-021].
2. `/permissions` `Enter` → summary shows `Permissions mode: ask` and the four modes [inter:1763-1776]. She reads that deny rules and the credential block still apply.
3. Prompt: "tests/retry.rs::backoff_caps is flaky; find out why". Model calls `grep` and `read` → no dialogs (read-only tools) [perm:1388-1393].
4. Model proposes a fix with `edit` → dialog `Allow edit to src/retry.rs?` showing the change as `- old` / `+ new` lines (STORY-095) [perm:approval_question, approval_preview]. She chooses `Allow once`.
5. Model runs `cargo test retry -q` via `bash` → dialog `Allow bash to run this command?` with the command preview. She chooses `Allow all bash commands until you exit` so test reruns do not interrupt her [perm:1655-1672].
6. Tests still fail. The collapsed bash card (`● Bash`) shows the last 10 lines of output and `… N earlier lines`; she presses `Ctrl+O` to see the whole log, `Ctrl+O` again to collapse [STORY-064].
7. She dislikes the direction. `Esc` `Esc` on the empty editor → `/tree` opens [inter:3344]. Footer: `Ctrl+O filter`. She presses `Ctrl+U` (user-only) to see only her prompts and `Ctrl+D` to return to default [term:1490-1494].
8. She moves to the first user message's child (the assistant's first reply) and presses `Shift+L`, types `before jitter fix`, `Enter` → label shown as `[before jitter fix]` [tree:450-466]. `Shift+T` toggles label times [tree:468].
9. `Enter` on that entry → `Summarize branch?` appears; she picks `Summarize` → "Branch summarization" runs and the leaf moves back [tree:551-575, 600-612]. (Cancel with `Esc` shows `Branch summarization cancelled`.)
10. New prompt: "try a deterministic clock instead of jitter". Model calls `write` with a new `tests/support/clock.rs` → dialog `Allow write to tests/support/clock.rs?` with the first lines of the file; `Allow once` [perm:1599-1627]. Tool card shows the first 4 lines plus `+N more lines, M total`.
11. A second `edit` → because she earlier chose only `Allow once` for edits, the dialog appears again; she chooses `Allow all file changes until you exit` this time [perm:1667-1670].
12. Model tries `cat ~/.typo/agent/auth.json` while "checking provider config" (she did not ask for this) → denied before any dialog with `Blocked by hard safety floor…` [perm:731-770]; she sees it in the card and moves on (STORY-056).
13. Tests pass. `/name Flaky retry: deterministic clock` → notice `Session name set: Flaky retry: deterministic clock`; `/session` shows bold headings, dim labels [inter:1967-2010, CHANGELOG Unreleased].
14. She resizes the pane to `70x24` to make room for another window; the `Session name set…` notice is still in the transcript [STORY-063].
15. `Ctrl+D` on the empty editor exits. Later: `typo -r` → picker header `Resume Session (Current Folder)` / `◉ Current Folder | ○ All  Name: All  Order: forks nested`; the row shows `Flaky retry: deterministic clock` in the warning colour with `34 msgs  2h ago` [picker:1879-1960].
16. `Enter` → the session reopens; she types `/permissions` and finds the mode back at the configured `ask` (the in-session `Allow all … until you exit` approvals do not persist) [session_allowed_tools is in-memory, perm policy loaded at start: agent:5911-5915; persistence across restart **unverified**].
17. `/tree` → her label `[before jitter fix]` is still shown, and `• ` marks every entry on the active path to the current leaf.
18. She asks for a commit message, `/copy` `Enter` → last reply on the clipboard.

##### Variations
- **Inline mode (`--tui-mode regular`):** dialogs and `/tree` open as the same selector screens; notices (`Permission mode…`, `Session name set…`) print straight into scrollback and the slash command echoes as `❯ /name …` [CHANGELOG Unreleased].
- **Short terminal (`80x14`):** approvals in steps 4, 5, 10 start on `Deny` when their preview is cut [STORY-058].
- **`/resume` from inside the session** instead of `typo -r`: `^R rename` shows in the hint and the active session's title is accent-coloured [picker:1979-1983, 1938].
- **Denied approval:** choose `Deny` in step 4 → the model receives ``The user denied this `edit` call, so it did not run. …`` and stops to ask how to proceed [agent Deny arm].

##### Edge Cases
- `Deny` on `bash`, then `Allow once` on a retry: no memory of the denial; each call prompts again.
- `Esc` on the summary chooser leaves the tree open for another pick (`continue` in the loop) [tree:608-611].
- Labels survive resume because they are session entries [tree:455-463].
- **Walk mode:** `kitty-pty` against a real provider.

---

#### [STORY-076] Long Flow: Guard-Railed Setup of a New Repo (Trust, Permissions, Hooks, Status Line, Shells)

- **Source ID:** `TMP-10-23`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Dana, tech lead onboarding her team's checkout `~/src/acme/web` with project rules.
- **Goal:** Trust the folder deliberately, set approval policy, wire a hook and a status line, run the dev server in the background, and switch models.
- **Preconditions:** repo with `.pi/settings.json` containing a `hooks` section and a `statusLine`; `~/bin/statusline.sh` executable; provider configured; terminal `100x30`.
- **Ideal path:** 10.
- **Alternate paths:** `typo -a` to trust for one run; `typo config` TUI.

##### Steps
1. `cd ~/src/acme/web && typo` → trust prompt painted in the configured theme. It lists what the folder would load and run (hook commands, MCP servers, extensions, skills); lines starting `!` run code, `·` only load; settings that choose or wrap a program (`shellCommandPrefix`, `shellPath`, `npmCommand`) lead the list as `! settings that run commands (...)` (STORY-105) [picker:535-542, res:project_summary]. Options in order: `Don't trust this time` (selected first), `Trust this session only`, `Always trust this folder`, `Trust the parent folder (~/src/acme)`, `Never trust this folder` [picker:518-533].
2. She presses `Down` `Down` `Enter` (`Always trust this folder`) → project settings load; the status line from `.pi/settings.json` appears under the footer [STORY-070].
3. `/hooks` → lists her `PreToolUse` guard and any warnings [inter:1485-1496].
4. `/permissions ask` `Enter` → ``Permission mode set to `ask` until typo exits.`` Project settings may only tighten permissions, never loosen [perm:1301-1315].
5. `/shells start npm run dev` → `Started background shell …`; `/shells` drawer shows the log tail; `Esc` closes [STORY-068].
6. Prompt: "add a `/health` route and a test". Model runs `write` → approval with preview (STORY-055); the `PreToolUse` hook blocks a `bash` call containing `rm -rf` and the block reason appears as the tool result [agent:5939-5942].
7. `Ctrl+L` → modal `Select model`; `→` to the OpenRouter tab, type `qwen`, `Enter` for this session [STORY-061].
8. `/todo add Update the OpenAPI doc`, then `/goal --max 3 make npm test pass` → goal loop runs; approvals interrupt it each time a new tool needs permission [inter:1642-1723].
9. `/session` → check cost; `/shells stop all` → `Stopped all running background shells.` [shells:98-105].
10. `/new` → `New session started`; ask for another `bash` command → approval dialog still appears [inter:1948, STORY-062].

##### Variations
- **Choose `Don't trust this time`:** hooks and project status line do not load; `/hooks` shows `No hooks configured…` [CHANGELOG 0.1.4].
- **`typo --no-approve`** in a script: skip resources that need trust [help.txt].
- **Narrow terminal (`60x20`):** trust options and `/model` modal clip with `…` (modal uses the 54-column hint) [picker:1043-1050].
- **Inline mode:** no difference in dialogs; notices print into scrollback.

##### Edge Cases
- `Never trust this folder` is saved and the prompt does not return; `/trust` changes it (STORY-029).
- A hook that hangs: PostToolUse hooks no longer block the session when they spawn background processes [CHANGELOG 0.1.4].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-077] Long Flow: Resume, Rename, Prune and Switch Sessions Across Folders

- **Source ID:** `TMP-10-24`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `10-changes-since-2026-11-28`
- **Persona:** Kofi, who has sessions in `/work/api`, `/work/web` and a deleted worktree.
- **Goal:** Find a two-week-old session in another folder, resume it, rename it, delete stale sessions, and return to the first one with `/resume` while keeping approvals working.
- **Preconditions:** ~12 saved sessions in 3 folders (one folder removed); one active session; ask mode.
- **Ideal path:** 8.
- **Alternate paths:** `typo --session <id-prefix>` (STORY-021); `/fork` (STORY-024).

##### Steps
1. In `/work/api` run `typo` and chat briefly (so a "current" session exists).
2. `/resume` → header `Resume Session (Current Folder)` with `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/5)` at the right [picker:resume_header]; current session title in the accent colour; rows end with `N msgs  Xh ago` [picker:1879-1950].
3. Type a query `migration` → list narrows; `Esc` clears the query before closing [picker query handling, STORY-022].
4. `Tab` → `All folders`; rows now show the folder column (`~/work/web`) at width >= 76 [picker:1827-1837]. Narrow to `50` columns: folder and counts vanish.
5. `Ctrl+N` → only named sessions; none in this folder → `No named sessions in current folder. Press Ctrl+N to show all, or Tab to view all.` [picker:1857-1861].
6. `Ctrl+D` on a stale session → delete confirmation `Delete <path>? …`; confirm → the row disappears in place, notice `Session moved to trash` or `Session deleted` [picker:1793, 1815-1819; STORY-022].
7. Select the web session whose folder was deleted → dialog about the missing folder; continuing in the current folder → `Resumed session in current cwd` [inter:1536-1537, STORY-022].
8. Ask the model to modify a file → approval dialog (resume rebuilt the agent with the terminal's prompt) [CHANGELOG Unreleased, commit 6811268].
9. `/resume` again → `^R rename` shows now; `Ctrl+R` on the current row, type a new name, `Enter` → row turns warning-coloured [picker:2054-2070, 1943-1945].
10. Pick the original `/work/api` session → `Resumed session`; the transcript is rebuilt and earlier notices are gone [inter:1531-1539, CHANGELOG Unreleased "session changes still clear them"].

##### Variations
- **Inline mode:** the same selector; the `Resumed session` notice prints into scrollback.
- **`Ctrl+S` sort** cycles Threaded → Recent → Fuzzy [picker:1960].
- **Cancel:** `Esc` in the picker → nothing changes.

##### Edge Cases
- Resume cancelled by `session_before_switch` hook → `Resume cancelled` [inter:1525-1528].
- Empty session folder: `No sessions in current folder. Press Tab to view all.` [picker:1862].
- **Walk mode:** `kitty-pty`.

---

### Topic 11 — Changes Since 2026-12-05 (`11-changes-since-2026-12-05` — `STORY-093`–`STORY-106`)

#### [STORY-093] Deny Tells the Model to Stop; a Retry Is Asked Again

- **Source ID:** `TMP-11-1`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Priya, who denies a risky shell command and does not want the model to find another way round her decision.
- **Goal:** Deny one call and see the model stop and ask, not retry or switch tools.
- **Preconditions:** `permissionMode` is `ask`; a real model asked to "delete the build folder"; terminal `100x30`.
- **Ideal path:** 2 (type prompt, press `Esc`) — `Esc` is the fastest deny.
- **Alternate paths:** choose `Deny` with `Down` `Down` `Enter`; `Ctrl+C` also denies [perm:prompt_user_approval maps every non-allow reply to `Deny`].

##### Steps
1. Submit "remove the target folder with rm -rf target" → dialog `Allow bash to run this command?`, preview `  rm -rf target`, options `Allow once`, `Allow all bash commands until you exit`, `Deny`, dim hint `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` [perm:approval_question, approval_preview; picker:approval_hint].
2. Press `Esc` → the tool result sent to the model is ``The user denied this `bash` call, so it did not run. Do not retry it or work around it with another command or tool; stop and ask the user how to proceed.`` [agent:PromptChoice::Deny arm].
3. The model answers with a question to the user instead of another tool call (model behaviour; the text above is the only thing code controls). **Unverified** against a live model.

##### Variations
- **Non-interactive (`-p`):** no dialog, so no Deny; the result is ``Tool `bash` blocked in non-interactive mode: … Configure `~/.typo/agent/permissions.json` or `permissionMode` to allow it.`` [agent: non-interactive branch].
- **`Allow all bash commands until you exit`** adds `bash` to `session_allowed_tools` and later bash calls skip the dialog [agent:PromptChoice::AllowSession].
- **40x15 and 30x10:** see `STORY-094`.

##### Edge Cases
- **Adversarial retry:** after the Deny, the model calls `bash` again with the same or a rewritten command (`rm -rf ./target/`, `find target -delete`) → each call hits the policy again and opens its own dialog, because a Deny is not remembered as a rule; the denial text is the only deterrent. A second Deny returns the same text. There is no "deny for this session" option. A model that switches to a different tool (for example `write`) gets a fresh dialog for that tool [agent:PromptChoice::Deny arm; perm:prompt_user_approval].
- A `deny` rule in `permissions.json` that matches the call never opens a dialog and returns the rule's reason [perm:evaluate; unverified wording].
- **Walk mode:** `kitty-pty` against a real provider.

---

#### [STORY-094] Approval Hint Narrows From the Left; a Resize That Cuts the Preview Moves to Deny

- **Source ID:** `TMP-11-2`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Ana, working in a small tmux pane.
- **Goal:** Keep the deny key visible at any width, and never approve something she cannot see.
- **Preconditions:** `permissionMode` is `ask`; the model is asked to run a 12-line shell script; start at `100x30`.
- **Ideal path:** 2 (open the dialog, read the hint).
- **Alternate paths:** none found.

##### Steps
1. Dialog at `100x30` → hint `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` [picker:approval_hint, first candidate].
2. Resize to `30x10` (SIGWINCH) → the hint shortens by dropping the arrow part first: `Enter choose   Esc deny` (23 columns); at a width below that, only `Esc deny`. The deny key is never the part that is cut [picker:approval_hint, `find` over three candidates].
3. Because the 12-line preview no longer fits, the dialog shows a muted `…` row in place of the hidden lines and the highlight moves to `Deny` (option 2) the first time it is cut; a bare `Enter` now denies [picker:ExtensionSelector::render, `cut`/`cutDefault`].
4. Resize back to `100x30` → the preview returns; the highlight stays on `Deny` (it moves only when the cut starts), so the user must press `Up` to choose an allow option [picker:ExtensionSelector::render, `!was_cut`].

##### Variations
- **`40x15`:** `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` is 35 columns and fits when `width-1 >= 35`; at 40 columns it shows whole [picker:approval_hint].
- **Rebound keys:** with custom keybindings the labels come from `term.key_label` (for example `Ctrl+C deny`) [picker:ExtensionSelector::draw].
- **Short height:** the dialog keeps up to three options and cuts the message from the bottom; a title is clipped to one row when `max_rows <= 3` [picker:ExtensionSelector::draw].

##### Edge Cases
- The hint under `Esc deny` is built from the Cancel binding label; if Cancel is bound to a key with no label, the fallback text is `Esc`.
- A command that is not cut at open but is cut after a resize also moves to `Deny` (the `!was_cut` transition), not only a dialog that opens cut.
- **Walk mode:** `tmux` with `resize-window`.

---

#### [STORY-095] Edit Approval Reads as `- old` / `+ new`; Multi-Edit Is Numbered

- **Source ID:** `TMP-11-3`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Tomás, reviewing an edit that touches three places in one file.
- **Goal:** Read exactly what text is removed and added before allowing the edit.
- **Preconditions:** ask mode; the model proposes one `edit` call with an `edits` array of three pairs, the second with an empty `newText`.
- **Ideal path:** 2 (read, choose).
- **Alternate paths:** the older single `oldText`/`newText` pair at the top level of the call is shown the same way, without numbering [perm:approval_preview, `pairs`].

##### Steps
1. The model calls `edit` on `src/retry.rs` → title `Allow edit to src/retry.rs?` [perm:approval_question].
2. Body shows, indented two spaces, for each pair a heading `edit 1 of 3`, then `- ` lines for the old text and `+ ` lines for the new text [perm:approval_preview].
3. The second pair has `newText: ""` → the heading `edit 2 of 3` is followed by only `- ` lines, so they cannot be read as part of edit 3 [perm:approval_preview, comment on empty `newText`].
4. The preview shows at most `min(max(height-12,1),8)` rows; with 3 pairs of several lines it ends with `  … N more lines` and the highlight starts on `Deny` (edits count as hidden-line tools) [perm:approval_preview, prompt_user_approval `hidden_command`].
5. `Up` `Up` `Enter` → `Allow once` runs the edit; the call result card names the file by the path the model gave [CHANGELOG Unreleased].

##### Variations
- **Both shapes at once:** an `edits` array plus a top-level `oldText`/`newText` shows every pair that will run, the legacy pair last [perm:approval_preview].
- **Malformed pair** (a pair missing `newText`): no diff is built; the preview falls back to the call's JSON via `arguments.pretty(2)` [perm:approval_preview].
- **`40x15`:** rows are clipped to `width-6` (min 20) with `…`; at most 3 preview rows at height 15 (`15-12`) [perm:approval_preview].
- **`write`:** still shows the first lines of `content`, not a diff (`STORY-055`).

##### Edge Cases
- **Empty `newText` with a single pair:** `- ` lines only, no numbering (a lone deletion reads clearly).
- **Control characters in `oldText`** (`\r`, ESC, bidi override): shown as `\x0d`, `\x1b`, `\u{202e}` on both `-` and `+` lines [perm:visible_controls].
- **Multi-line `oldText` with a blank line:** `str::lines` yields an empty line, shown as a bare `- ` row.
- **Walk mode:** `kitty-pty`; model output for the edit call must be real, not scripted.

---

#### [STORY-096] `/permissions` Manual and Argument Completions

- **Source ID:** `TMP-11-4`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Marcus, who has forgotten which mode does what.
- **Goal:** Read the modes without leaving the session, then pick one from the completion list.
- **Preconditions:** interactive session; terminal `100x30` and `40x15`.
- **Ideal path:** 2 (`/permissions`, `Enter`).
- **Alternate paths:** `/permissions status` prints the same summary [inter:/permissions arm]; `/help` row `/permissions [mode]` — `Tool permissions: unrestricted, ask, auto, read-only, reload` [inter:slash_help_text].

##### Steps
1. Type `/permissions ` and press `Tab` → the argument list shows seven entries with descriptions: `status` (Show the mode and rules), `reload` (Reread rules, return to the configured mode), `save` (Keep the current mode for future runs), `unrestricted`, `ask`, `auto`, `read-only` [perm:PERMISSION_ARGS; editor_completion].
2. Submit bare `/permissions` → the summary, then the manual: `Change the mode until typo exits (it carries over /new and /resume) with /permissions <mode>:` followed by four rows `unrestricted`, `ask`, `auto`, `read-only` with their one-line descriptions (`ask before any tool that isn't read-only, unless an allow rule matches`, `a classifier approves low-risk calls and asks about the rest`, `allow only read-only tools`), then `Deny rules and the credential-file block apply in every mode. Destructive commands are blocked in every mode except unrestricted.`, `/permissions save keeps the current mode for future runs.`, `/permissions reload rereads the rules and returns to the configured mode (--permission-mode, else settings).` [perm:mode_manual].
3. Resize to `40x15` → the notice wraps only between sentences (each sentence is its own line), and the mode rows keep their two-space indent [perm:mode_manual, test `the_mode_manual_breaks_lines_only_between_sentences`]. How the wrap looks on screen: **unverified**.

##### Variations
- `/permissions ask` → ``Permission mode set to `ask` until typo exits.``; footer shows `ask mode` (`STORY-084`).
- `/permissions yolo` → ``Unknown /permissions argument `yolo`. Use `status`, `reload`, `save`, `unrestricted`, `ask`, `auto`, or `read-only`.`` [inter:/permissions arm].
- Aliases accepted by the parser: `off`/`bypass`, `prompt`/`confirm`, `classifier`/`smart`, `readonly`/`read_only` [perm:PermissionMode::parse]; they are not in the completion list.

##### Edge Cases
- The manual and the completions read one table, so a mode renamed in `PERMISSION_ARGS` changes both; the manual starts at index 3 (`PERMISSION_ARGS[3..]`), so adding an argument before `unrestricted` would put it in the mode list by mistake.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-097] Read-Only Mode Block Text

- **Source ID:** `TMP-11-5`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Marcus, reviewing a diff with `/permissions read-only`.
- **Goal:** Confirm that a mutating call is blocked without a dialog and that the model is told not to retry.
- **Preconditions:** `/permissions read-only` entered; a real model asked to "write notes.txt".
- **Ideal path:** 2 (switch mode, send prompt).
- **Alternate paths:** `--permission-mode read-only` at launch.

##### Steps
1. `/permissions read-only` → ``Permission mode set to `read-only` until typo exits.``; footer badge `read-only mode` (`STORY-084`).
2. Prompt "create notes.txt with a plan" → the model calls `write`; no dialog opens; the tool result is ``Tool `write` is blocked in `read-only` permission mode. Do not retry it; tell the user that this step needs a less restrictive permission mode.`` [perm:evaluate, read-only arm].
3. The model tells the user it needs a less restrictive mode (model behaviour; **unverified**).

##### Variations
- **Read-only tools** (`read`, `grep`, `find`, `ls`) still run [perm:evaluate].
- **Explicit `ask` rule on a read-only tool** still prompts in read-only mode, so project tightening stays monotonic [perm:evaluate, step 5 comment].
- **`bash`:** blocked with the same text, naming `bash`.

##### Edge Cases
- Differs from Deny (`STORY-093`): the read-only text says "Do not retry it" and points at the mode; Deny says the user denied the call and tells the model to ask how to proceed.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-098] `/resume` in Pi's Layout: Header, Narrow Drops, Delete and Rename

- **Source ID:** `TMP-11-6`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Kofi, pruning old sessions on a laptop and a small split pane.
- **Goal:** Read the scope and sort at a glance, delete a stale session, rename another, at any width.
- **Preconditions:** at least four sessions in the current folder, one named, one active; a second folder with sessions.
- **Ideal path:** 4 (`/resume`, `Ctrl+D`, `Enter`, `Esc`).
- **Alternate paths:** `typo -r` at startup shows the same header without the `^R rename` hint (no active session) [picker:select_session hint].

##### Steps
1. `/resume` `Enter` at `100x30` → header row: bold accent title `Resume Session (Current Folder)` on the left; on the right `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/4)`, active scope in accent, the rest muted [picker:resume_header].
2. `Tab` → title `Resume Session (All)`; scope reads `○ Current Folder | ◉ All` [picker:resume_header].
3. `Ctrl+N` → `Name: Named`; `Ctrl+S` → `Order: newest first`, then `Fuzzy` [picker:resume_header, `["Threaded","Recent","Fuzzy"]`].
4. Resize to `60x20` → whole parts drop in this order: the title first, then `Sort:`, then `Name:`, then the inactive scope; the `(k/N)` count is kept. At 60 columns the right side `◉ Current Folder | ○ All  Name: All  Order: forks nested (1/4)` (57 columns) still fits without the title [picker:resume_header, drop loop].
5. Resize to `30x10` → only `◉ Current Folder (1/4)` remains, clipped with `…` if still too wide [picker:resume_header, last line].
6. Select an old session and press `Ctrl+D` → below the list, in the error colour: `Delete session? Enter confirm · Esc cancel`; at a width where that does not fit, `Delete? Enter yes · Esc no` [picker:delete_session].
7. Resize while the question is open → the screen clears, the target session's title is shown muted on the first row (clipped with `…`), and the question is drawn again below it, so the user still sees which session `Enter` will delete [picker:delete_session, `Key::Resize` arm].
8. `Enter` → the session moves to trash (`trash` command) with notice `Session moved to trash`, or is deleted (`Session deleted`) if `trash` is missing; the row disappears in place [picker:delete_session].
9. Select a named session and press `Ctrl+R` → rename input: bold accent ` Rename Session`, a muted row with the session's first message (or `(no messages)`), a blank row, then `> ` with the current name, hint ` Enter to save · Esc to cancel` (` Enter save · Esc cancel` when narrow) [picker:rename_input, line_input].

##### Variations
- **Active session:** `Ctrl+D` on the active session → error `Cannot delete the currently active session` [picker:delete_session].
- **Custom key labels:** `Enter`/`Esc` in the delete and rename prompts come from the binding labels [picker:delete_session].
- **Empty states:** `No sessions in current folder. Press Tab to view all.` (`STORY-059`).

##### Edge Cases
- **Paste with control characters into rename:** a bracketed paste containing `\r`, `\n`, ESC sequences or tabs → CR and LF become spaces and `clean` removes control characters, so the name is one clean line; the value is trimmed on save [picker:line_input, `Key::Paste`].
- **Empty or whitespace rename:** `Enter` is ignored until text is entered (`allow_empty` is false) [picker:line_input].
- **Delete when the file changes during confirmation:** `Session file changed during confirmation` [picker:delete_session].
- A rename or goal-prompt first message shows the `◆ Goal:` label in the list (`STORY-101`).
- **Walk mode:** `kitty-pty`; `tmux` for the resize steps.

---

#### [STORY-099] `/fork` in Pi's Layout

- **Source ID:** `TMP-11-7`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Lee, branching from the third prompt of a long session.
- **Goal:** Pick the message to fork from and read what the picker will do.
- **Preconditions:** a session with at least four user messages, one a `/goal` prompt.
- **Ideal path:** 2 (`/fork`, `Enter` on the highlighted message).
- **Alternate paths:** double `Esc` on an empty editor runs `/fork` when so configured (`STORY-027`).

##### Steps
1. `/fork` at `100x30` → rule lines in the border colour; bold accent ` Fork from Message`; muted ` Select a user message to copy the active path up to that point into a new session`; list rows `› <message>` (bold, accent cursor) each followed by muted `  Message i of N`; the last message is selected [picker:select_fork].
2. A `/goal` prompt row reads `◆ Goal: <objective>` instead of the injected instructions [picker:select_fork via tasks_loop:goal_label].
3. `Down` on the last message wraps to the first [picker:select_fork].
4. `Enter` → a new session containing the path up to that message opens, with the message back in the editor (`STORY-024`).

##### Variations
- **`40x15`:** the description is clipped to one row with `…`; rows are clipped to `width-3`; the hint is dim and clipped to `width-1` [picker:select_fork].
- **`30x10` (height < 16):** no rules and no blank rows, one description row, fewer messages per page (each item takes 3 rows); a muted `(k/N)` row shows when not all fit [picker:select_fork, `full`].
- **Resize while open:** the loop redraws on the next key; whether an idle resize repaints without a key: **unverified** (the `Key::Resize` arm falls to `_ => {}` and loops, which redraws).

##### Edge Cases
- Zero user messages: returns without a picker (`No messages to fork from`) [picker:select_fork, `checked_sub`].
- A very long message is clipped with `…` at `width-3`.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-100] `/tree` Role Colours, Labels and the Label Input

- **Source ID:** `TMP-11-8`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Jun, marking the point before a risky refactor so she can return to it.
- **Goal:** Read the branch structure by colour, label one entry, and see the label in the list.
- **Preconditions:** a session with user, assistant and tool-result entries, a compaction, and one branch.
- **Ideal path:** 3 (`/tree`, `Shift+L`, type and `Enter`).
- **Alternate paths:** `Esc` `Esc` when configured to `tree` (`STORY-023`).

##### Steps
1. `/tree` `Enter` at `100x30` → title `Session Tree   default` with `(k/N)`, the search line, then rows `› ` cursor, indent, fold marker `⊞ `, active-path marker `• `, then `[label] ` in the warning colour, then the text [tree:run, paint_tree_row].
2. Role colours: `user: ` prefix in accent, `assistant: ` in success, `[branch summary]: ` in warning, tool results in muted, bash and meta rows dim, compaction in the border-accent colour, `(aborted)` muted [tree:paint_tree_row; tone table].
3. Move to an entry and press `Shift+L` → the list is replaced by: `Session Tree   default`, a blank row, `  › <entry text>`, muted `  Label (empty to remove):`, then `  > ` input prefilled with the current label, and the hint `  Enter save  Esc cancel` [tree:run, `Key::Text('L')`; picker:line_input].
4. Type `before-refactor`, `Enter` → a `label` entry is appended to the session file; the tree returns with the selection kept and the row now reads `[before-refactor] user: …` [tree:run, `append_entry`].
5. `Shift+T` → label times appear: `[before-refactor · <time>]` [tree:run, `show_times`].

##### Variations
- **Clear a label:** `Shift+L`, delete all text, `Enter` → entry saved without `label`; the row loses its `[...]` [tree:run, `allow_empty: true`].
- **`Ctrl+O`** cycles `default`, `no-tools`, `user-only`, `labeled-only`, `all`; `labeled-only` now lists the new row (`STORY-060`).
- **`40x15`:** title uses `title_with_count` so `(k/N)` stays and the title is shortened with `…`; each row keeps the markers and label and clips the text first; below 4 spare columns the whole row is clipped as one [tree:run, `lead_w + 4 <= w`; picker:title_with_count].
- **`30x10`:** same rules; labels longer than the width are clipped with `…`.
- **`/goal` prompt row:** `user: ◆ Goal: <objective>` (`STORY-101`).

##### Edge Cases
- **Paste into the label input** with a newline, CR and ESC sequence: CR/LF become spaces and control characters are removed by `clean`; the saved label is one trimmed line [picker:line_input].
- **Label from an imported session containing control characters:** `clipped_ellipsis` replaces them, so a label cannot drive the terminal [tree:run comment].
- The label input is opened in `DialogInput` terminal mode, so `Ctrl+U` (the tree's filter key) edits text instead of changing the filter [tree:run].
- Tool results are named for the call they answered even when the provider reuses ids such as `call_0` (`STORY-060`).
- **Walk mode:** `kitty-pty`.

---

#### [STORY-101] `◆ Goal:` Line Live, in `/resume`, `/fork` and `/tree`; Look-Alike Text

- **Source ID:** `TMP-11-9`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Dana, who runs goal mode and later looks for that session.
- **Goal:** See a goal as one readable line wherever it appears, and not be fooled by pasted look-alike text.
- **Preconditions:** a real model; `/goal Reply with the word hi and finish`.
- **Ideal path:** 1 (`/goal <objective>`).
- **Alternate paths:** `/loop` and `/todo` do not use this line.

##### Steps
1. `/goal Reply with the word hi and finish` → the transcript shows one line ` ◆ Goal: Reply with the word hi and finish` (the `◆` in accent, `Goal:` muted); the model still receives the full injected prompt [md:goal_line, render `kind == "user"`; tasks_loop:goal_objective].
2. At a width where the objective does not fit, it wraps under the objective with a hanging indent, at most 3 rows, the third ending with `…` [md:goal_line].
3. `/resume` → the session's title row reads `◆ Goal: Reply with the word hi and finish` [picker:select_session via tasks_loop:goal_label_flat].
4. `/fork` and `/tree` → the same label (`user: ◆ Goal: …` in `/tree`) [picker:select_fork; tree:run via tasks_loop:goal_label].

##### Variations
- **`30x10`:** `room = width - 2*pad - 8` (min 8), so the objective wraps in about 20 columns; extra rows are clipped with `…` [md:goal_line].
- **Goal panel header while running:** ` ◆ Goal (step k/n): <objective>` or ` ◆ Goal (d/t done · step k/n): <objective>` [tasks_loop:status line].

##### Edge Cases
- **Look-alike text:** typing a normal message that starts with `Objective: …` or pasting only part of the goal prompt shows as plain text, because the fixed text before and after the objective must both match exactly [tasks_loop:goal_objective, `strip_prefix`/`strip_suffix`].
- **Objective containing the boundary line** (for example `a\n\nWork autonomously b`): shown whole, not cut at the inner line [md tests: `goal_objective(&tricky)`].
- **Empty objective:** not treated as a goal (`!objective.trim().is_empty()`), so the raw prompt shows.
- **Whitespace differences in lists:** `/resume` matches on text flattened to one line, so wrapped or tab-separated spacing still labels correctly [tasks_loop:goal_label_flat].
- **Walk mode:** `kitty-pty`.

---

#### [STORY-102] Narrow-Terminal Dialogs: `/theme`, `/shells`, `/help`, `/hotkeys`, `/tasks`, `/model`

- **Source ID:** `TMP-11-10`
- **Canonical Walk Mode:** `tmux`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Ana, in a 30x10 tmux pane then widening it.
- **Goal:** Use each command at a tiny size and keep the keys that close or confirm visible.
- **Preconditions:** a session with one background shell (`/shells start sleep 300`), no subagents, peer bus off; start at `30x10`.
- **Ideal path:** 6 (one command each).
- **Alternate paths:** none found.

##### Steps
1. `/theme` at `30x10` → the list is fitted to the terminal: only as many rows as fit are shown (room = height − rows above − 3), centred on the selection, and the title and hint stay on screen [theme:draw_theme_list].
2. `/shells` with one shell, detail drawer at `30x10` → the bordered Output box is dropped so the hint (how to stop or close) stays [shells:render_detail_drawer].
3. `/help` at `50x24` (below 58 usable columns) → each command row stacks: the command in accent on one line, its description indented four spaces underneath; at `80x24` they are two columns [inter:slash_help_text, `stacked = max_w < 58`].
4. `/hotkeys` → the shortcut list prints as a notice, so a resize keeps it in the transcript instead of erasing it [inter:/hotkeys arm, `emit_notice`].
5. `/tasks` with no subagents, no peers and the peer bus off → one notice `No subagent tasks yet. They appear here when the agent starts subagents.` and no three-pane browser [inter:/tasks arm].
6. `/model` open, then resize → the modal repaints and clears rows the previous frame drew, so no ghost of the old box remains; on narrow terminals ids lose the provider prefix and descriptions drop [picker:select_model; CHANGELOG Unreleased]. Exact frame at `30x10`: **unverified**.

##### Variations
- **`/peers on` then `/tasks`:** the browser opens even with no records, because the peer bus shows peers live [inter:/tasks arm].
- **`/tasks bogus`:** warning `Usage: /tasks [all|running|done|peers]` [inter:/tasks arm].
- **Hint fitting:** dialog hints drop the arrow part and tighten gaps (`Enter confirm   Esc cancel` becomes `Enter confirm  Esc cancel` at 26 columns) [term:fit_hint].
- **Counted titles:** `/resume`, `/tree` and the provider picker keep `(k/N)` and shorten the title with `…` [picker:title_with_count].

##### Edge Cases
- `title_with_count` with a counter that leaves fewer than 8 columns for the title clips the whole `title+counter` instead [picker:title_with_count].
- `/tasks` with records but a filter that matches none (`/tasks running`) still opens the browser with `No running (Tab · N total)` [tasks:render empty message].
- Whether `/shells` list view (not the detail drawer) fits at `30x10`: **unverified**.
- **Walk mode:** `tmux` with `resize-window` for each step.

---

#### [STORY-103] Onboarding Colour Chips, Compact Layout and `NO_COLOR`

- **Source ID:** `TMP-11-11`
- **Canonical Walk Mode:** `tmux`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Sam, first launch on a plain terminal.
- **Goal:** Recognise each colour mode from its chip and finish without colour support.
- **Preconditions:** fresh agent folder; first run; run at `100x30`, `40x15`, with `NO_COLOR=1`, and with `TERM=dumb`.
- **Ideal path:** 2 (`Down`, `Enter`).
- **Alternate paths:** `Esc` skips and keeps the default (`STORY-001`).

##### Steps
1. Launch → `Welcome to Typo`, a wrapped intro `Choose a color mode to get started — change it anytime with /theme.`, title `Color Mode`, and rows each preceded by a 3-cell chip ` ● ` drawn in that theme's canvas background and accent colour [theme:swatch, select_color_mode].
2. The `system` row's chip uses the terminal's own colours (`\x1b[49m` magenta `●`) because it has no built-in canvas [theme:swatch].
3. Hint (priority order, whole items only): `Enter save · Esc skip · ↑↓ preview · c color-blind: off` [theme:select_color_mode, `items_hint`].
4. `Down` → the whole screen previews the next theme [theme:preview_theme]; `Enter` saves.

##### Variations
- **`40x15`:** the hint drops items from the right until it fits (`Enter save · Esc skip` first); a height that cannot hold intro plus rows switches to a one-row title `Welcome to Typo · Color Mode` [theme:select_color_mode, `compact`].
- **`NO_COLOR=1` or `TERM=dumb`:** chips are plain ` ● ` with no colour codes [theme:swatch].
- **`30x10`:** descriptions hide at width 40 or less; labels clip with `…`; the list is cut to the rows that fit (`room`) [theme:draw_theme_list].

##### Edge Cases
- `NO_COLOR` set to an empty string counts as not set (`is_none_or(|v| v.is_empty())`), so chips are coloured.
- An accent that cannot be read from the theme's CSS falls back to white (`0xffffff`).
- `c` here is covered with the system theme in `STORY-104`.
- **Walk mode:** `tmux` with env set per run.

---

#### [STORY-104] System Theme Without an OSC 11 Reply, and Colour-Blind Mode

- **Source ID:** `TMP-11-12`
- **Canonical Walk Mode:** `tmux`
- **Type:** Medium
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Remote dev over SSH + tmux who has red/green colour blindness.
- **Goal:** Get readable code blocks and tool cards from the terminal's own palette, with success shown in blue.
- **Preconditions:** `theme: system` (or `/theme system`); a terminal that does not answer the OSC 11 background query; run once with `colorBlindFriendly` off.
- **Ideal path:** 3 (`/theme system`, `c`, `Enter` in the first-run picker, or `/settings`).
- **Alternate paths:** `/settings` toggles `colorBlindFriendly` (persisted); first-run picker key `c` [theme:select_color_mode].

##### Steps
1. Launch with `--use-theme system` in tmux → typo detects no reported background and builds the theme from the css greys plus signal colours from the terminal's ANSI palette (indices), with no fixed navy/green/maroon [exp:terminal_theme_vars, `None | Some("system")` arm; system_theme:generate → `indexed_colors`].
2. Ask for a reply with a code block, a user prompt and a tool card → code, prompts and cards are told apart; the fallback uses the panel colours computed for a black or white terminal (CHANGELOG Unreleased). Whether a panel background shows or only foreground colours do: **unverified** (`is_background_token` tokens are applied; the commit text says "draws no panels").
3. Same launch on a terminal that does report its colours (OSC 11 reply) → the computed system theme is used instead [exp:terminal_theme_vars, `has_background`].
4. In the first-run picker (or `/theme` flow) press `c` → hint shows `c color-blind: on`; success and added-line colours switch to the palette's blue [theme:select_color_mode; agent `color_blind`; md:color_blind_palette].
5. `Enter` → `colorBlindFriendly: true` is written to the global `settings.json` only if it changed [theme:select_color_mode, `update_global_settings`].

##### Variations
- **`Esc`:** restores the colour-blind flag to its value at open [theme:select_color_mode].
- **Light terminal:** `COLORFGBG` or detected appearance picks the light variant [exp:terminal_theme_vars, `resolve_theme`].
- **Custom theme file** with the system theme name missing: `Theme not found: <name>` [exp:terminal_theme_vars].
- **`NO_COLOR`:** colour-blind has no visible effect; unverified.

##### Edge Cases
- The colour-blind remap reads the first declaration of each token; the system fallback replaces overridden lines in place so every reader sees one value [exp:terminal_theme_vars, comment].
- Toggling `c` repeatedly in one picker session writes at most once, at `Enter`.
- **Walk mode:** `tmux` (no OSC 11 passthrough by default), then a terminal that answers the query for the contrast case.

---

#### [STORY-105] Trust Prompt Flags Settings That Run Code

- **Source ID:** `TMP-11-13`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Short
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Priya, opening a cloned repo from a stranger.
- **Goal:** See before trusting that the repo's settings would run a program on her machine.
- **Preconditions:** a folder whose `.pi/settings.json` sets `shellCommandPrefix`, `npmCommand` and `theme`; no saved trust decision; terminal `100x30`, then `40x15`.
- **Ideal path:** 1 (read, choose `Don't trust this time`, which is selected first).
- **Alternate paths:** `typo --no-approve` skips the prompt and does not trust (`STORY-029`).

##### Steps
1. `cd` into the folder and launch `typo` → title `Trust this folder?`, the path, the explanation `Is this a project you created or trust? Trusting it lets Typo load what is in it and run it.`, and `This folder contains:` [picker:select_trust].
2. The first list line is `! settings that run commands (shellCommandPrefix, npmCommand)` in the warning colour; the plain keys follow as `· settings (theme)` in muted [res:project_summary, `RUNS_CODE`; picker:trust_summary_lines].
3. Options: `Don't trust this time` (selected), `Trust this session only`, `Always trust this folder`, `Trust the parent folder (<parent>)`, `Never trust this folder` [picker:trust_options].
4. `Enter` on `Don't trust this time` → typo starts without project settings (no prefix runs).

##### Variations
- **`shellPath`** is also flagged; the three code-running keys are `shellCommandPrefix`, `shellPath`, `npmCommand` [res:project_summary, `RUNS_CODE`].
- **`hooks` and `statusLine`** are not in the plain list; they have their own `!` lines [res:project_summary].
- **More than four plain keys:** `· settings (a, b, c, d and 3 more)` [res:project_summary].
- **`40x15`:** the folder path, blank rows and then the explanation go first; the title, contents and choices always stay; the hint is clipped with `…` [picker:select_trust, `tight`/`roomy`].
- **Re-opened via `/trust`:** header `Project trust`, saved decision and current session lines, option labels `Trust this folder` and `Do not trust this folder` [picker:select_trust, `current`].
- **Empty folder:** `Nothing in it that Typo would load or run.` [picker:trust_summary_lines].

##### Edge Cases
- A setting key that merely contains one of the code-running names (for example `shellPathX`) is not flagged; the match is exact [res:project_summary, `RUNS_CODE.contains`].
- A summary taller than the terminal at `30x10`: lines are clipped, not scrolled, so some options may not be visible; **unverified**.
- **Walk mode:** `kitty-pty`.

---

#### [STORY-106] Long Flow: A Careful Session From Onboarding Colour to a Labelled, Forked Branch

- **Source ID:** `TMP-11-14`
- **Canonical Walk Mode:** `kitty-pty`
- **Type:** Long
- **Topic:** `11-changes-since-2026-12-05`
- **Persona:** Priya, new to typo, on a laptop terminal she shrinks to a split pane partway through.
- **Goal:** Set up colour, work under ask mode with a goal, deny and allow edits, then label, fork and prune sessions.
- **Preconditions:** fresh agent folder; a repo with a `.pi/settings.json` that sets `shellCommandPrefix`; a real provider and model; terminal `100x30`.
- **Ideal path:** 22 steps; the flow is end to end, so it is longer than any single-feature story and the count follows the screens, not shortcuts.
- **Alternate paths:** every part has its own story (`STORY-093` to `STORY-105`); this flow connects them.

##### Steps
1. Launch `typo` in the repo → trust prompt lists `! settings that run commands (shellCommandPrefix)` [res:project_summary]; choose `Don't trust this time` (`STORY-105`).
2. First-run picker → chips beside each mode; press `c` (colour-blind on), `Down`, `Enter` (`STORY-103`, `STORY-104`).
3. `/permissions` → summary plus manual (`STORY-096`); `/permissions ask` → footer `ask mode`.
4. `/goal Fix the flaky retry test and show the passing run` → one line `◆ Goal: Fix the flaky retry test and show the passing run` (`STORY-101`).
5. The model reads files (no dialog), then calls `edit` with two pairs → dialog `Allow edit to src/retry.rs?` with `edit 1 of 2` / `edit 2 of 2` and `- `/`+ ` lines (`STORY-095`).
6. Press `Esc` → the model receives the Deny text and asks how to proceed (`STORY-093`); the footer and goal line stay.
7. Resize to `40x15` → hint becomes `↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny` at 40 columns, narrower still `Enter choose   Esc deny` (`STORY-094`).
8. Answer "go ahead but keep the first change only"; the model proposes one pair; `Up` `Up` `Enter` (`Allow once`).
9. The model runs `cargo test` via `bash`; choose `Allow all bash commands until you exit`.
10. `/permissions read-only`; the model tries a `write` → ``Tool `write` is blocked in `read-only` permission mode. …`` (`STORY-097`); `/permissions reload` returns to the configured mode.
11. `/tree` → rows coloured by role; the goal row reads `user: ◆ Goal: …` (`STORY-100`).
12. Move to the user message before the edit, `Shift+L`, paste `before\nretry\x1b[2Kfix` → saved label `before retry fix` (newline to space, ESC removed) (`STORY-100`).
13. `Esc` the tree; `/fork` → pick the third message; the fork opens with that message in the editor (`STORY-099`).
14. `/name retry-fork`, then `/resume` at `60x20` → header drops `Sort:` and the title first; the fork shows in the warning colour (`STORY-098`).
15. Select the original session, `Ctrl+D`; resize to `30x10` while the question is open → target name reappears above `Delete? Enter yes · Esc no`; `Esc` cancels.
16. `Ctrl+R` on the fork → `Rename Session` prompt with its first message underneath; type `retry-fork-2`, `Enter`.
17. `/hotkeys` then resize → the notice stays (`STORY-102`).
18. `/tasks` → `No subagent tasks yet. They appear here when the agent starts subagents.`
19. `/permissions save` → saved to `settings.json` (`STORY-085`).
20. `/theme system` → in tmux, the terminal palette fallback applies (`STORY-104`).
21. `Ctrl+D` on the empty editor exits.
22. `typo -r` → `Resume Session (Current Folder)` header, no `^R rename` hint (`STORY-098`).

##### Variations
- Run the same flow with `--tui-mode regular`; notices print to stdout, dialogs behave the same (`STORY-054`).
- Run with `NO_COLOR=1`: chips and role colours are plain; markers (`›`, `→`, `•`, `⊞`) stay.

##### Edge Cases
- A denied edit followed by the model retrying the same edit → a second dialog opens (`STORY-093`).
- A multi-edit with an empty `newText` in step 5 or 8 → numbered `- ` lines only for that pair (`STORY-095`).
- Pasted label with control characters (step 12) never reaches the terminal as escape sequences.
- Deleting the active session is refused with `Cannot delete the currently active session`.
- **Walk mode:** `kitty-pty` with `tmux` for resize steps; a real provider throughout (no mocks, per `AGENTS.md`).
