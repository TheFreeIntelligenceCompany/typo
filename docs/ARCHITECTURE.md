# Typo Architecture Overview

Typo is a standalone Rust coding-agent harness (~117k LOC across ~196 Rust modules) originally ported from [Pi 1.0.0](https://github.com/earendil-works/pi/tree/v1.0.0).

## Design Principles

- **Zero async runtime (`tokio`-free):** Uses standard OS threads, blocking I/O, `popol`/`rustix` polling on Unix, and `curl` subprocesses (with stdin `--config -` so credentials never appear in `argv`) plus `tungstenite` + `rustls` for native Codex WebSockets. This keeps binary startup around ~8 ms and idle RPC RSS around ~13–14 MiB.
- **Memory safety enforced:** `[lints.rust] unsafe_code = "forbid"` in `Cargo.toml`. Only two tiny, audited Windows FFI wrappers (`vendor/windows-pipe` and `vendor/windows-shell-job`) contain `unsafe`.
- **Self-contained offline builds:** Core utility crates are vendored in `vendor/` with upstream licenses intact for reproducible `cargo build --locked --offline` builds.

---

For the built-in HTTP transport, JSON request bodies larger than 32 KiB are passed to curl in a private temporary file. This keeps large tool histories within the configuration-line limit of older curl releases. Typo removes the file when the request ends.

For built-in provider adapters, `src/context_budget.rs` resolves a unified model-aware context policy (explicit overrides → shipped model profile → endpoint-scaled fallback) before every turn and compaction call. It measures the complete outbound request (system prompt, tool schemas, messages, images, and parallel tool outputs), shares remaining bytes across tool results with deterministic error/task retention while keeping full results verbatim in the Pi v3 session, fits summarization prompts inside small 16K–32K windows, recognizes `exceed_context_size_error` for bounded single-retry recovery, and optionally emits metadata-only `context_budget` telemetry.

## Module Map (`src/`)

| Layer | Key Modules | Responsibility |
|---|---|---|
| **CLI & Config** | `lib.rs`, `main.rs`, `resources.rs`, `model_config.rs`, `catalog.rs`, `catalog/account_models.rs`, `startup_session.rs` | Argument parsing, `TYPO_AGENT_DIR` / `settings.json` / `models.json` resolution, built-in model catalog + authenticated account model discovery (`/model refresh`), project trust |
| **Agent Loop & Scheduler** | `agent.rs`, `retry.rs`, `compaction.rs`, `context.rs`, `context_budget.rs`, `cache_warmer.rs`, `events.rs`, `system_prompt.rs`, `tasks_loop.rs` | Turn loop, parallel tool batch scheduler with per-file mutation queues (`file_mutation.rs`), steering/follow-up queues, model-aware context budgeting & overflow/threshold compaction, prompt-cache warming, session `todo` checklist, `/goal` verified completion loop, and `/loop` / `cron_*` in-session scheduler |
| **Permissions & Decision Models** | `permissions.rs`, `decision.rs`, `classifier.rs`, `model_call.rs` | 3-layer tool permission engine (`unrestricted`, `ask`, `auto`, `read-only`) with deterministic rules + fail-closed System-1 classifier auto-approve; first-class `classify` tool and `typo classify` JSONL CLI pipeline |
| **Built-in Tools** | `tools.rs`, `read_tool.rs`, `edit.rs`, `shell.rs`, `search.rs`, `tools_manager.rs` | `read` (chunked text + BMP/PNG/JPEG image resizing), `write`, `edit` (jsdiff alignment), `bash`/`powershell` (streaming updates + truncation to temp file), `grep`/`find`/`ls`, managed `rg`/`fd` lookup & SHA-256 verified download |
| **Provider Transports** | `provider.rs`, `connection.rs`, `stream.rs`, `stream_json.rs`, `unicode.rs`, `anthropic.rs`, `responses.rs`, `codex_responses.rs`, `google.rs`, `bedrock.rs`, `azure.rs`, `mistral.rs`, `pi_messages.rs`, `cloudflare.rs`, `faux.rs` | Streaming SSE/WebSocket/ConverseStream decoding, split UTF-16 surrogate recombination, cross-provider tool-call ID translation, strict tool schemas, provider-specific caching & reasoning controls |
| **Auth & OAuth** | `auth_command.rs`, `anthropic_oauth.rs`, `codex_oauth.rs`, `chatgpt_oauth.rs`, `copilot_oauth.rs`, `kimi_oauth.rs`, `meta_oauth.rs`, `openrouter_oauth.rs`, `xai_oauth.rs`, `radius.rs`, `vertex_auth.rs` | Cross-process locked `auth.json` (`0o600`), PKCE browser/device OAuth flows, token refresh, CLI `auth check` / `print-api-key` |
| **Sessions & Export** | `session.rs`, `session_message.rs`, `session_list.rs`, `export.rs` | Pi v3 append-only JSONL tree, atomic locked flush, branch traversal & labels, legacy v1/v2 migration, self-contained HTML viewer export |
| **Interactive TUI & Inline Media** | `interactive.rs`, `aside.rs`, `doc_panel.rs`, `terminal.rs`, `editor.rs`, `editor_layout.rs`, `editor_viewport.rs`, `editor_completion.rs`, `stdin_buffer.rs`, `keyboard_protocol.rs`, `turn_input.rs`, `transcript_search.rs`, `footer.rs`, `system_theme.rs`, `image_render.rs`, `image_card.rs`, `image_paste.rs`, `audio_card.rs`, `screenshot_tool.rs` | Regular & fullscreen alternate-screen TUI, Kitty/modifyOtherKeys decoding, grapheme wrapping, mid-turn live input/steering/abort, live **Aside** companion narrator & non-interrupting Q&A panel (`/aside`, `? <question>`), live scrollable/closeable **Shared Document Panel** (`share_document` tool, `/doc`, wheel/`Shift+↑↓` scroll, right-edge scrollbar, clickable `×` / `Alt+X` close, `→` block-navigation & inline comment threads answered asynchronously by the companion model with live word-level inline diffs), pickers, Markdown & LaTeX rendering, framed inline `ImageCard` / `ImageGrid` (Kitty/iTerm2 + 24-bit half-block fallback blended onto the active theme canvas; frames shrink to fit and sit indented under their result line; click-to-open), zero-dep WAV waveform `AudioCard` + local OS playback, clipboard `ImagePasteStore` (`[Image #N]` chips), `capture_screenshot` tool, and phase/stall working indicators |
| **RPC & Inbound ACP** | `rpc.rs`, `acp_server.rs` | Duplex JSONL stdin/stdout server (`--mode rpc`) and inbound Agent Client Protocol (ACP) JSON-RPC 2.0 stdio server (`typo acp` / `--mode acp`) with bidirectional `session/request_permission` and inline `mcpServers` |
| **Subagents, Bus & Hot-Reload** | `subagent.rs`, `bus.rs`, `agents_mode.rs`, `coordinator.rs`, `coordinator/audit.rs`, `hot_reload.rs` | Native streaming subagents, HMAC-SHA256 authenticated UDS Tree Bus & same-folder Peer Bus, `.pi/agents/*.md` agent modes, `/coordinator` hierarchical multi-model profiles with AI description/conflict auditing, live resource reload & binary `exec()` hot-restart with detached subagent continuity |
| **External CLI Harnesses** | `harness/mod.rs`, `harness/claude.rs`, `harness/codex.rs`, `harness/opencode.rs`, `harness/acp.rs`, `harness/process.rs` | ToS-compliant drivers for official first-party CLIs (`claude`, `codex`, `opencode`, API-key `gemini`, custom ACP) with PGID reaping and read-only enforcement |
| **MCP Client, Server & Bus Bridge** | `mcp.rs`, `mcp/stdio.rs`, `mcp/http.rs`, `mcp/client.rs`, `mcp/registry.rs`, `mcp/oauth_*.rs`, `mcp/server.rs`, `mcp/bus_bridge.rs` | Stdio and Streamable HTTP MCP clients, SSE resumption, OAuth discovery & token refresh, `tool_search`, live catalog replacement, general-purpose inbound stdio MCP server (`typo mcp serve`), and `typo mcp bus-bridge` bridging external harnesses onto the Tree Bus |
| **JS Extensions & Code Mode** *(Pi 1.0.0 compatibility layer)* | `extensions.rs`, `extensions/*.mjs`, `extensions/host.cjs`, `codemode.rs`, `codemode/*`, `vendor/pi-*`, `vendor/quickjs-wasi`, `vendor/typebox` | Persistent Node.js worker host for Pi JS/TS extensions + per-call Node/QuickJS-WASM worker for Code Mode scripts |

---

## Current Extension Boundary (Context for Future Rust Extensions)

Today, Typo embeds ~46k lines of JavaScript (`src/extensions/` + `vendor/pi-*` + `vendor/typebox` + `vendor/quickjs-wasi`) compressed into the binary by `build.rs` purely to maintain Pi 1.0.0 JS/TS extension and Code Mode compatibility:

- **When no extensions or Code Mode are loaded** (`-ne` or empty `extensions/`), Node.js is **never spawned** — Typo runs 100% natively in Rust.
- **When a JS/TS extension is loaded**, `src/extensions.rs` spawns a persistent `node` process communicating over newline-delimited JSON RPC on stdin/stdout, delegating provider calls, tools, and UI dialogs back to Rust.
- **Next evolution:** Because the extension boundary is already message-based (JSONL over stdio) rather than an in-process ABI, Typo is cleanly positioned to:
  1. Gate the embedded JS/Node extension layer behind an optional Cargo feature flag for lean cloud-sandbox builds.
  2. Introduce a first-class, versioned **native Rust extension protocol** (out-of-process Rust binaries or WASM components) that requires zero Node.js runtime.
