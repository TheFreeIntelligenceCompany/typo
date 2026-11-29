# MCP Hot-Reload Persistence Architecture (Next Sprint Blueprint)

This document captures the design for preserving live MCP server sessions across Typo hot-reloads (`reload_harness(mode: "resources" | "exec")` and `/reload-app`) under Typo's strict `#![forbid(unsafe_code)]` invariant.

---

## 1. Problem Statement

Today Typo supports two MCP transports in `src/mcp/transport/`:

1. **Streamable HTTP (`src/mcp/transport/http.rs`)**: Holds a remote `Mcp-Session-Id` header and optional SSE stream, plus OAuth bearer tokens in `auth.json`.
2. **Stdio (`src/mcp/transport/stdio.rs`)**: Spawns a child process directly (`stdin`/`stdout` pipes owned by Typo).

During an in-place `reload_harness(mode: "resources")` or `reload_harness(mode: "exec")`:
- Closing a Streamable HTTP server sends `DELETE` to the MCP endpoint, destroying stateful remote sessions (e.g., browser sessions, DB cursors, cloud sandboxes).
- `exec()` closes all `CLOEXEC` stdio pipes, sending EOF/SIGTERM to every local stdio MCP server and losing stateful tools (Playwright pages, LSP indices, Postgres transactions).
- Because Typo forbids `unsafe` (`Cargo.toml`: `unsafe_code = "forbid"`), raw FD inheritance via `FromRawFd` is intentionally unavailable.

---

## 2. Two-Transport Solution (100% Safe Rust)

### 2.1 Streamable HTTP: Session-ID Handoff (`Http::detach_for_reload`)

1. Add `detached: AtomicBool` + `detach_for_reload(&self) -> Option<HttpSessionHandoff>` on `src/mcp/transport/http.rs`.
2. When `detach_for_reload()` is called before `exec()` (or before soft reload when the server's URL/headers are unchanged):
   - Skip sending HTTP `DELETE` on `Drop`/`close()`.
   - Record `{ serverName, url, sessionId, protocolVersion, cachedTools }` into `HandoffState.mcpHttpSessions` (schema slot already reserved in `src/hot_reload.rs`).
3. On boot after `exec()`:
   - Reconstruct `Http` with the handed-off `Mcp-Session-Id`, verify liveness with a fast `tools/list` (or `ping`), and fall back cleanly to a fresh `initialize` handshake if the remote server expired the session.

### 2.2 Stdio MCP Servers: Zero-`unsafe` Supervisor Daemon (`typo mcp proxy`)

To survive `exec()` without `unsafe` FD passing, isolate stateful stdio MCP servers behind a tiny, session-scoped Unix Domain Socket multiplexer spawned via `typo mcp proxy`:

```
  ┌─────────────────────────┐          0600 UDS + 256-bit HMAC
  │  Typo (PID P, old→new)  │ ◄─────────────────────────────────────────┐
  └─────────────────────────┘                                           │
                                                                        ▼
                                                 ┌──────────────────────────────┐
                                                 │ typo mcp proxy (own pgrp)    │
                                                 │  /tmp/typo-<uid>/mcp-<s>.sock│
                                                 ├──────────────────────────────┤
                                                 │ stdin/stdout pipes to:       │
                                                 │  • playwright-mcp            │
                                                 │  • postgres-mcp              │
                                                 │  • custom-local-mcp          │
                                                 └──────────────────────────────┘
```

#### Lifecycle & Invariants
- **Socket path**: Placed under `bus::runtime_root()` (`/tmp/typo-<uid>/mcp-<session_hash_12>.sock`) to stay well below macOS's 104-byte `SUN_LEN` limit, with `0700` dir and `0600` socket permissions.
- **Authentication**: 256-bit random capability token passed via `0600` key file / `HandoffState`, verified on every client attach (reusing `src/bus.rs` constant-time HMAC auth).
- **Process group isolation**: Spawned with safe `std::os::unix::process::CommandExt::process_group(0)` so parent `exec()` never signals the proxy or its stdio MCP children.
- **In-flight call safety**:
  - `reload_harness` runs sequentially outside `parallel_tool_batch`, so no MCP tool call is in-flight when `exec()` triggers.
  - Background server notifications (`notifications/tools/list_changed`, `notifications/resources/updated`) are buffered in a bounded ring buffer inside the proxy while Typo is replacing itself, and replayed upon re-attach.
- **Config diffing on reload**:
  - Unchanged servers stay warm in the proxy (0ms reconnect).
  - Removed or edited servers are gracefully stopped (`SIGTERM` → `SIGKILL` after 2s) and replaced.
  - Newly added servers are spawned lazily.
- **Clean shutdown (zero orphans)**:
  - On normal Typo exit (`/exit`, `SIGTERM`, `SIGHUP`), Typo sends `{"type":"shutdown"}` over the proxy UDS so all stdio MCP children terminate cleanly.
  - If Typo crashes without reconnecting within a configurable grace period (default: 30s after the parent PID disappears), the proxy self-terminates and reaps all stdio MCP children.

---

## 3. Rollout Plan (Follow-up Sprint)

1. Implement `Http::detach_for_reload()` + `HandoffState.mcpHttpSessions` wiring.
2. Implement `typo mcp proxy` subcommand + `StdioProxyTransport` behind a config flag (`mcp.persistAcrossReload: true`, default `true` on Unix).
3. Add integration tests verifying:
   - Stateful mock stdio MCP counter increments `1 → 2` across `reload_harness(mode: "exec")`.
   - Stateful mock HTTP MCP session keeps the same `Mcp-Session-Id` across `exec()` without receiving `DELETE`.
   - Normal exit and parent crash both leave zero orphan proxy/MCP processes.
