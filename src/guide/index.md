# Typo guide

Typo is a coding agent for the terminal. This guide is built into the program, so it always matches the version you are running. Read a topic with `typo guide <topic>`.

Topics:
- `settings`: read and change `settings.json` (model, theme, permissions and the rest)
- `models`: add your own provider or local server in `models.json`, and test its key
- `tools`: the built-in tools and how to choose them
- `mcp`: add MCP servers (stdio or HTTP) and control how their tools are shown
- `skills`: write or install skills, prompt templates and agents
- `extensions`: add tools, slash commands and checks on tool calls in JavaScript or TypeScript
- `extensions-reference`: every extension method, event and `ctx` member, with recipes
- `secrets`: store tokens and passwords safely (read this before asking for one)
- `subagents`: run work in parallel and the limits
- `hooks`: run your own commands before and after tools, on prompts, and when the agent stops
- `schedule`: run Typo on a schedule (`typo cron`) or when another app calls in (`typo trigger`)
- `statusline`: add your own lines under the footer
- `permissions`: when Typo asks before acting
- `automation`: scripts, editors, RPC, scheduled work

Where things live (global; `TYPO_AGENT_DIR` overrides the folder):
- `~/.typo/agent/settings.json`, `models.json`, `mcp.json`, `permissions.json`
- `~/.typo/agent/auth.json` and `secrets.json` (private, never read or edit them directly)
- `~/.typo/agent/skills/`, `prompts/`, `agents/`, `extensions/`, `themes/`
- Project overrides live in `<project>/.pi/` and only load in trusted projects.

Run `typo --help` for every flag and `typo --describe` for a machine-readable description.
