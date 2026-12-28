# Typo Runnable Examples

Self-contained, offline examples demonstrating every major mode of **Typo** (originally ported from Pi 1.0.0 to Rust). Each example in the index below uses a local loopback OpenAI-compatible mock server ([mock_provider.py](mock_provider.py)), so you can run the entire suite in seconds with **zero API keys and zero network access**.

## Run All Examples

First build Typo (debug or release):

```sh
cargo build --locked --release
```

Then run every example in the index end-to-end:

```sh
python3 examples/run_all.py
# Or point at a specific binary:
python3 examples/run_all.py target/debug/typo
```

## Example Index

| Example | What It Demonstrates |
|---|---|
| [rust_embed.rs](rust_embed.rs) | **In-process Rust SDK**: `AgentBuilder`, `AgentSession`, streaming `StreamEvent`s, and native Rust `CustomTool` (`cargo run --locked --example rust_embed`) |
| [01_print_and_tools.py](01_print_and_tools.py) | Single-shot `-p` print mode with built-in `read` and `write` tool execution |
| [02_json_streaming.py](02_json_streaming.py) | Consuming `--mode json` newline-delimited turn, delta, and tool lifecycle events |
| [03_rpc_client.py](03_rpc_client.py) | Driving `typo --mode rpc` over duplex stdin/stdout JSONL (`get_state`, multi-turn `prompt`, `get_messages`, `compact`) |
| [04_sessions_and_export.py](04_sessions_and_export.py) | Persistent sessions (`--session-id`, `--continue`, `--fork`) and self-contained HTML export (`--export`) |
| [05_custom_provider_and_mcp.py](05_custom_provider_and_mcp.py) | Custom provider configuration (`models.json`), `--append-system-prompt`, and calling a stdio MCP server ([mcp_echo_server.py](mcp_echo_server.py)) |
| [06_js_extension_tool.py](06_js_extension_tool.py) | Loading a JS extension ([extensions/word_count.mjs](extensions/word_count.mjs)) via `-e` with a custom tool and `tool_call` permission guard *(requires Node.js)* |

## Extension recipes

One idea per file, to copy from. [docs/EXTENSIONS.md](../docs/EXTENSIONS.md) explains them.

| Recipe | What it does |
|---|---|
| [extensions/tool.ts](extensions/tool.ts) | A tool the model can call |
| [extensions/command.ts](extensions/command.ts) | A slash command that asks you through `ctx.ui` |
| [extensions/guard.ts](extensions/guard.ts) | Blocks a force push unless you approve it |
| [extensions/context.ts](extensions/context.ts) | Tells the model the git branch before a turn |
| [extensions/state.ts](extensions/state.ts) | Keeps notes in the session |
| [extensions/word_count.mjs](extensions/word_count.mjs) | A tool and a guard in one file |

```sh
typo -e examples/extensions/command.ts
```

## Running Against a Real Provider

Every CLI invocation shown in these examples works identically with a real model—just drop the local `models.json` and pass your provider/model:

```sh
export OPENROUTER_API_KEY="your-key"
./target/release/typo -p --provider openrouter --model openai/gpt-4o-mini "Read Cargo.toml and summarize its dependencies"
./target/release/typo --mode json --no-session --provider openrouter --model openai/gpt-4o-mini "List files in examples/"
./target/release/typo --mode rpc --provider openrouter --model openai/gpt-4o-mini
```

## Typo Chromatic

[Typo Chromatic](chromatic/README.md) runs a Game Boy Color ROM in a Mac app on Apple silicon with macOS 14 or later. You can dictate an English prompt offline, review the draft and use a FreePi account for chat. This example has its own build and checks outside `run_all.py`.
