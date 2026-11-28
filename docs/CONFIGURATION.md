# Typo Configuration Reference

Typo keeps global configuration in `~/.typo/agent/` by default.

> **Pi 1.0.0 compatibility:** Typo checks `TYPO_*` environment variables first and seamlessly falls back to Pi's `PI_*` variables so existing Pi workflows continue to work unchanged.

## Environment Variables

| Variable | Fallback | Purpose |
|---|---|---|
| `TYPO_AGENT_DIR` | `PI_CODING_AGENT_DIR` | Global agent config directory (default: `~/.typo/agent`) |
| `TYPO_SESSION_DIR` | `PI_CODING_AGENT_SESSION_DIR` | Default directory for session JSONL files |
| `TYPO_OFFLINE` | `PI_OFFLINE` | Set to `1`/`true` to skip startup network checks and tool downloads |
| `PI_PACKAGE_DIR` | — | Override bundled docs/examples discovery path |
| `PI_CACHE_RETENTION` | — | Set to `long` for extended prompt cache retention on supported models |
| `HTTP_PROXY` / `HTTPS_PROXY` | `httpProxy` in `settings.json` | Outbound HTTP(S) proxy |

## Directory Layout

```text
~/.typo/agent/
├── settings.json          # User preferences (model, thinking, retry, compaction, TUI)
├── models.json            # Custom providers, endpoints, headers, and model overrides
├── auth.json              # Stored API keys and OAuth tokens (mode 0600, lock-protected)
├── mcp.json               # Global MCP stdio & HTTP server definitions
├── keybindings.json       # Custom TUI editor and picker shortcuts
├── models-store.json      # Cached remote model catalogs
├── bin/                   # Managed or user-supplied binaries (e.g., rg, fd) on tool PATH
├── sessions/              # Per-project Pi v3 JSONL session transcripts
├── prompts/               # Global slash-command prompt templates
├── skills/                # Global skill directories
├── themes/                # Custom terminal & HTML export themes
└── extensions/            # Global JS/TS extensions (loaded when Node.js is available)
```

Project-local overrides live in `<project>/.pi/` (gated by project trust unless `--approve` is passed or `defaultProjectTrust` is configured).

## `settings.json`

Common settings:

```json
{
  "defaultProvider": "openrouter",
  "defaultModel": "openai/gpt-4o-mini",
  "defaultThinkingLevel": "medium",
  "defaultTools": ["read", "bash", "edit", "write", "grep", "find", "ls"],
  "tuiMode": "fullscreen",
  "fullscreenExitOutput": "transcript",
  "shellPath": "/bin/zsh",
  "shellCommandPrefix": "",
  "httpProxy": "",
  "retry": {
    "enabled": true,
    "maxRetries": 3,
    "baseDelayMs": 1000,
    "maxAgentDelayMs": 60000
  },
  "compaction": {
    "enabled": true,
    "reserveTokens": 16384,
    "keepRecentTokens": 20000
  },
  "images": {
    "autoResize": true,
    "blockImages": false
  }
}
```

`defaultTools` also supports modifiers relative to defaults, e.g. `["+grep", "+find", "-write"]`.

## Custom Providers (`models.json`)

`models.json` supports `//` line comments and trailing commas. Values prefixed with `$` read environment variables, and values prefixed with `!` execute a shell command.

```json
{
  "providers": {
    "local-vllm": {
      "baseUrl": "http://127.0.0.1:8000/v1",
      "api": "openai-completions",
      "apiKey": "$LOCAL_LLM_KEY",
      "headers": {
        "X-App": "typo"
      },
      "models": [
        {
          "id": "qwen3-coder",
          "reasoning": true,
          "contextWindow": 131072,
          "maxTokens": 16384
        }
      ]
    }
  }
}
```

Supported `api` values: `openai-completions`, `openai-responses`, `openai-codex-responses`, `anthropic-messages`, `google-generative-ai`, `google-vertex`, `bedrock-converse-stream`, `azure-openai-responses`, `mistral-conversations`, and `pi-messages`.

Header precedence (lowest to highest, case-insensitive):
1. Provider `headers`
2. `modelOverrides[id].headers`
3. Matching `models[]` entry `headers`

## MCP Servers (`mcp.json`)

Manage stdio or Streamable HTTP MCP servers via CLI or by editing `mcp.json`:

```sh
# Add a stdio MCP server
typo mcp add echo --exposure direct -- python3 examples/mcp_echo_server.py

# Add a Streamable HTTP MCP server
typo mcp add docs --url https://mcp.example.com/mcp --header "Authorization: Bearer \${DOCS_TOKEN}"

# Inspect server health, tools, and resources
typo mcp list --json

# OAuth sign-in / sign-out for protected HTTP MCP servers
typo mcp login docs
typo mcp logout docs
```

Exposure modes:
- `direct` — declared in the model tool list at startup
- `deferred` — discovered dynamically via `tool_search`
- `codemode` — exposed inside Code Mode scripts (default)
- `hidden` — disabled from model exposure

## Context Files, Templates, and Skills

- **Context files:** Loaded automatically from `~/.typo/agent/` and ancestor project directories (`AGENTS.md`, `CLAUDE.md`, etc.). Disable with `--no-context-files` (`-nc`).
- **System prompt:** Override with `--system-prompt` or extend with `--append-system-prompt` (accepts inline text or a file path), or place `SYSTEM.md` / `APPEND_SYSTEM.md` in trusted project resources.
- **Prompt templates:** Markdown files under `prompts/` become `/template-name` slash commands.
- **Skills:** Skill directories under `skills/` can be invoked with `/skill:name`.

## Keybindings (`keybindings.json`)

Override any editor or selector shortcut in `~/.typo/agent/keybindings.json` (apply live with `/reload`):

```json
{
  "tui.editor.historyPrevious": "alt+p",
  "tui.editor.historyNext": "alt+n",
  "app.models.save": "ctrl+s"
}
```
