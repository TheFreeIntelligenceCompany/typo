# Getting Started with Typo

Typo is a standalone Rust coding-agent CLI and RPC harness originally ported from [Pi 1.0.0](https://github.com/earendil-works/pi/tree/v1.0.0).

## 1. Build or Install

Requires **Rust 1.89+** and **`curl`** on `PATH`.

```sh
# Build an optimized release binary at target/release/typo
cargo build --locked --release

# Or install onto your PATH
cargo install --locked --path .
```

Verify the install:

```sh
typo --version
typo --help
```

## 2. Configure a Model Provider

Typo supports API keys, OAuth subscriptions, and custom endpoints:

| Provider | Environment Variable | Example Model Flag |
|---|---|---|
| OpenRouter | `OPENROUTER_API_KEY` | `--provider openrouter --model openai/gpt-4o-mini` |
| OpenAI | `OPENAI_API_KEY` | `--model openai/gpt-5.5` |
| Anthropic | `ANTHROPIC_API_KEY` | `--model anthropic/claude-opus-4-8` |
| Google Gemini | `GEMINI_API_KEY` | `--model google/gemini-3.1-pro-preview` |
| Mistral | `MISTRAL_API_KEY` | `--model mistral/devstral-medium-latest` |
| Azure OpenAI | `AZURE_OPENAI_API_KEY` + `AZURE_OPENAI_RESOURCE_NAME` | `--model azure-openai-responses/gpt-5.4` |
| Amazon Bedrock | `AWS_REGION` + `AWS_BEARER_TOKEN_BEDROCK` or AWS creds | `--model amazon-bedrock/us.anthropic.claude-opus-4-6-v1` |
| Cloudflare | `CLOUDFLARE_API_KEY` + `CLOUDFLARE_ACCOUNT_ID` | `--list-models cloudflare` |

Check which models are ready for your current credentials:

```sh
typo --list-models
typo auth check --provider openai --json
```

For interactive subscription/OAuth sign-in (Anthropic, OpenAI ChatGPT/Codex, GitHub Copilot, Kimi, OpenRouter, Meta, xAI, Radius), start `typo` and run `/login`.

For custom OpenAI-compatible servers (vLLM, llama.cpp, Ollama, Morph, LiteLLM, etc.), see [Configuration Reference](CONFIGURATION.md#custom-providers-modelsjson).

## 3. Running Typo

### Interactive TUI (default)

```sh
typo
```

- Uses fullscreen alternate-screen mode by default (`--tui-mode regular` stays inline in your shell).
- **Mid-turn controls:** Keep typing while the model streams — press `Enter` to steer mid-turn, `Alt+Enter` to queue a follow-up, `Esc` to abort the active turn, or `Ctrl+C` twice to exit.
- **Editor shortcuts:** `Ctrl+J` or `Shift+Enter` or `\`+`Enter` for newline, `Ctrl+G` for external `$EDITOR`, `Ctrl+L` model picker, `Ctrl+P` cycle models, `Shift+Tab` cycle thinking level, `Ctrl+O` toggle expanded tool output, `Ctrl+U`/`Ctrl+K`/`Ctrl+Y`/`Alt+Y` kill ring, `Ctrl+-` undo.
- **Quick shell commands:** Prefix with `!` to run a shell command and include its output in context, or `!!` to run it without adding it to context.
- **Common slash commands:** `/model`, `/thinking`, `/settings`, `/session`, `/name`, `/tree`, `/fork`, `/clone`, `/compact`, `/export`, `/import`, `/resume`, `/mcp`, `/reload`, `/hotkeys`, `/copy`, `/quit`.

### Print Mode (`-p`)

Runs one or more prompts to completion, executes tool calls, and prints the final assistant reply:

```sh
typo -p --no-session "Count the Rust files in src/"

# Attach files directly with @file or pipe stdin
git diff | typo -p --no-session @Cargo.toml "Review this diff"
```

### JSON Event Mode (`--mode json`)

Streams newline-delimited JSON events (`session`, `agent_start`, `turn_start`, `message_start`, `message_update`, `tool_execution_start`, `tool_execution_update`, `tool_execution_end`, `turn_end`, `agent_end`, `agent_settled`):

```sh
typo --mode json --no-session "Inspect Cargo.toml"
```

### Duplex RPC Mode (`--mode rpc`)

Keeps a persistent process open over stdin/stdout JSONL for programmatic control. See the [RPC & Embedding Guide](RPC_AND_EMBEDDING.md).

## 4. Sessions & Branching

Sessions are saved as Pi v3-compatible JSONL trees under `~/.typo/agent/sessions/` (override with `--session-dir` or `TYPO_SESSION_DIR`).

```sh
# Continue the most recent session for this directory
typo -c

# Print the last assistant message without making a model request
typo -c -p

# Create or resume a named session
typo --session-id refactor-auth "Inspect src/auth_command.rs"

# Fork an existing session into a new branch
typo --fork refactor-auth "Try an alternative design"

# Export a session tree to a self-contained HTML viewer
typo --export path/to/session.jsonl report.html
```

## 5. Selecting Built-In Tools

Default tools: `read,bash,edit,write` (`powershell` on Windows).

```sh
# Add filesystem search tools (grep, find, ls)
typo -t read,write,edit,bash,grep,find,ls

# Read-only analysis mode
typo -t read,grep,find,ls -p "Trace how sessions are saved"

# Text-only (no tools)
typo --no-tools -p "Explain Rust lifetimes in 3 bullets"
```

## 6. Try the Offline Examples

You can test every major mode immediately without any API key using the bundled mock provider:

```sh
python3 examples/run_all.py
```

See [examples/README.md](../examples/README.md) for details on each example.
