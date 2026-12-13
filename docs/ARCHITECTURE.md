# Typo Architecture Overview

Typo is a standalone Rust coding-agent harness (~117k LOC across ~196 Rust modules) originally ported from [Pi 1.0.0](https://github.com/earendil-works/pi/tree/v1.0.0).

## Design Principles

- **Zero async runtime (`tokio`-free):** Uses standard OS threads, blocking I/O, `popol`/`rustix` polling on Unix, and `curl` subprocesses (with stdin `--config -` so credentials never appear in `argv`) plus `tungstenite` + `rustls` for native Codex WebSockets. This keeps binary startup around ~8 ms and idle RPC RSS around ~13–14 MiB.
- **Memory safety enforced:** `[lints.rust] unsafe_code = "forbid"` in `Cargo.toml`. Only two tiny, audited Windows FFI wrappers (`vendor/windows-pipe` and `vendor/windows-shell-job`) contain `unsafe`.
- **Self-contained offline builds:** Core utility crates are vendored in `vendor/` with upstream licenses intact for reproducible `cargo build --locked --offline` builds.

---

The interactive startup chooser in `src/startup_session.rs` records a global preference before the agent opens a connection. The catalog applies it only to automatic selection. An explicit or restored model determines the active provider. Typo registers FreePi tools only for that provider and checks the provider again before dispatch. FreePi account, ad and catalog refreshes start separately from general background model discovery.

The idle terminal editor schedules one local checkpoint after a cache-backed turn. `src/idle_compaction.rs` uses the cache warmer's model lifetime and deadline calculation, rechecks the selected session, leaf and settings, and keeps the current draft visible when a viewport is active. `src/compaction.rs` shares the normal projected cut point and extension hooks with this path. `src/idle_handoff.rs` extracts a bounded summary for the next prompt and a separate Markdown work log. The agent writes the log before appending the Pi v3 compaction entry. Failed saves leave the active projection unchanged. This timer does not run in RPC, SDK or print mode.

For the built-in HTTP transport, JSON request bodies larger than 32 KiB are passed to curl in a private temporary file. This keeps large tool histories within the configuration-line limit of older curl releases. Typo removes the file when the request ends.

For built-in provider adapters, `src/context_budget.rs` resolves a unified model-aware context policy (explicit overrides → shipped model profile → endpoint-scaled fallback) before every turn and compaction call. It measures the complete outbound request (system prompt, tool schemas, messages, images, and parallel tool outputs), shares remaining bytes across tool results with deterministic error/task retention while keeping full results verbatim in the Pi v3 session, fits summarization prompts inside small 16K–32K windows, recognizes `exceed_context_size_error` for bounded single-retry recovery, and optionally emits metadata-only `context_budget` telemetry.

In [Typo Chromatic](../examples/chromatic/README.md), the Game Boy Color ROM draws the screen and reads buttons. The Mac app exchanges commands and screen content through the Binjgb emulator's working memory. It runs Whisper locally and talks to a separate Typo SDK process over private pipes. That process keeps the FreePi credential in memory and disables tools, extensions and context-file discovery. Each prompt requires confirmation on the cartridge's credit notice.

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
| **Interactive TUI** | `interactive.rs`, `terminal.rs`, `editor.rs`, `editor_layout.rs`, `editor_viewport.rs`, `editor_completion.rs`, `stdin_buffer.rs`, `keyboard_protocol.rs`, `turn_input.rs`, `transcript_search.rs`, `footer.rs`, `system_theme.rs` | Regular & fullscreen alternate-screen TUI, Kitty/modifyOtherKeys decoding, grapheme wrapping, mid-turn live input/steering/abort, pickers, Markdown & LaTeX rendering, inline terminal images. Live redraws, including `Ctrl+O`/`Ctrl+T` toggles and header refreshes, update rows in place and go out as one write wrapped in DEC synchronized output (`?2026h` … `?2026l`). Inline live toggle and dequeue notices appear above the draft in the same frame. At turn end the editor defers erasing the draft until it has output or a replacement prompt. A final queued built-in `/help` or `/?` joins that prompt, while commands that take over the terminal still clear first. Header changes during streaming wait for the idle editor. A failed final write still hands back queued commands and releases progress ownership. After a failed frame write the view repaints and re-sends Kitty images, and frame buffers above 1 MiB are freed after use |
| **RPC & Inbound ACP** | `rpc.rs`, `acp_server.rs` | Duplex JSONL stdin/stdout server (`--mode rpc`) and inbound Agent Client Protocol (ACP) JSON-RPC 2.0 stdio server (`typo acp` / `--mode acp`) with bidirectional `session/request_permission` and inline `mcpServers` |
| **Subagents, Bus & Hot-Reload** | `subagent.rs`, `bus.rs`, `agents_mode.rs`, `hot_reload.rs` | Native streaming subagents, HMAC-SHA256 authenticated UDS Tree Bus & same-folder Peer Bus, `.pi/agents/*.md` agent modes, live resource reload & binary `exec()` hot-restart with detached subagent continuity |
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
