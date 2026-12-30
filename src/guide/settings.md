# Settings

Typo reads `settings.json` from the agent folder (`~/.typo/agent/`, or `TYPO_AGENT_DIR`). A trusted project can add `<project>/.pi/settings.json`, which overrides the global file for that project.

Change a setting:
1. Read the file. If it does not exist, create it as `{}`.
2. Change only the key you need. Keep the file valid JSON: a syntax error makes Typo ignore the whole file and print a warning.
3. Tell the user to type `/reload` (or restart) so Typo reads it. A value Typo cannot use is named then. `permissionMode` is the exception: `/reload` keeps the session's mode, so also type `/permissions <mode>` (or restart). Changes made in the `/settings` menu apply at once and are written to the same file.

The user can see and change every user-facing setting in `/settings`. Do not edit `auth.json` or `secrets.json`: they hold credentials (use `typo guide secrets`).

Common keys:
- `defaultProvider`, `defaultModel`, `defaultThinkingLevel`: the model to start with (`/model` changes it for the session). `claude-code/opus` and the other `claude-code` models use an installed Claude Code and its sign-in (a Claude subscription, an API key or a cloud account), with Typo's own prompt, tools and permissions.
- `claudeCodeUseApiKey`: `true` lets Claude Code use an `ANTHROPIC_API_KEY` or `ANTHROPIC_AUTH_TOKEN` from the terminal, `false` keeps it on its own sign-in. Absent, Typo asks once.
- `defaultTools`: tools on at start. `["+grep", "-write"]` adds or removes from the defaults and keeps the subagent tools (removing one, such as `"-subagent"`, turns them all off). A plain list replaces the defaults, subagent tools included.
- `permissionMode`: `unrestricted`, `ask`, `auto` or `read-only` (`typo guide permissions`).
- `sessionSpendLimit`: a number of dollars, or absent for no limit (the default). Typo pauses and asks once a session has spent that much on models billed per token. `--spend-limit 5` or `--spend-limit off` sets it for one run.
- `theme`: `obsidian`, `freepi`, `freepi-day`, `ember`, `nord`, `paper`, `dark`, `light`, `system`, a theme from `themes/`, or a light/dark pair such as `paper/obsidian`. A theme file that does not load is named at start. `colorBlindFriendly: true` shows success in blue instead of green.
- `tuiMode`, `editorPaddingX`, `outputPad`, `fullscreenBottomMargin`, `showResponseStats`: how the terminal screen looks.
- `statusLine`: lines under the footer (`typo guide statusline`). `hooks`: commands around tools (`typo guide hooks`).
- `autoUpdate`: `"install"` (the default), `"notify"` (say when a new version exists) or `"off"`.
- `defaultProjectTrust`: how untrusted project folders are treated.
- `enableSkillCommands`: type `/skill:name` to run a skill.
- `maxSubagentDepth`: how deeply subagents may start subagents.
- `maxSubagents`: how many subagents a session runs at the same time (100). `maxSubagentsTotal`: how many it may start in all (1000). Each takes about 25 MB of memory.
- `maxRequests`: the most requests each key of a provider may have running at once, by provider: `{"openrouter": 20}`. Without it Typo finds the limit by itself when the provider says to slow down.
- `shellPath`, `shellCommandPrefix`, `shellToolTimeoutSeconds`, `httpProxy`: how commands and requests run.
- `idleCompaction` defaults to true globally. In the terminal, **Idle compaction** saves a local Markdown work log in the agent folder under `handoffs/` and shortens large idle contexts before a known cache expiry. It requires **Auto-compact**.
- `freeModeAtStartup` defaults to true globally. **Free Mode at startup** allows automatic FreePi selection when no personal default is set. Explicit models and restored sessions take priority. Use `/free` to switch a live session.
- `retry`, `compaction`, `images`: objects of related options.

Other files in the folder: `models.json` (custom providers, `typo guide models`), `mcp.json` (`typo guide mcp`), `permissions.json`, `keybindings.json`, and the `skills/`, `prompts/`, `agents/`, `extensions/` and `themes/` folders.

- `journal`: periodic & on-demand session summaries (`{"enabled": true, "intervalMinutes": 15, "model": "openrouter/anthropic/claude-haiku-4.5"}`). Periodic journals are off by default. Enable with `/journal on` (every 15 minutes). They can use billable tokens on the active provider and cover only that provider in the current saved session. The local idle checkpoint works independently. Manage interactively via `/journal [now|on|off|15m|model <p/m>|html]` or CLI `typo journal [--since 15m|1h|24h] [--html]`.
- `sound`: subtle interface audio cues (`"off"`, `"on"`, or `"max"`). Defaults to `"on"` on macOS (startup, turn end, error, cancel, attention) and `"off"` on other platforms. Silent in non-interactive runs (`-p`, RPC, JSON) and under `CI`. Toggle interactively with `/sound [on|off|max]` (bare `/sound` toggles on/off) or override with `TYPO_SOUND`.

Set one-off values for a single run with command-line flags instead (`typo --help`).
