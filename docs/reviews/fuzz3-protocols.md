# Fuzz round 3: programs that drive Typo

Scope: `--mode rpc`, `--mode json`, `typo acp`, `typo mcp serve`, local stdio MCP servers, and the bus. Run on `cloudy-cloud/11a9342e` (main plus two open PRs), debug binary, new `HOME`, no provider and no key. Window: one 29-minute turn.

**Result: no finding survived, so there are no code changes and no regression tests.**

## What I ran (real binary, generated input; seeds printed)

| Target | Input |
|---|---|
| `--mode rpc`, hand-written | 23 lines: non-JSON, `[]`, numbers, `null`, ids that are objects/null/`1.5e999`, unknown or non-string `type`, wrong field types, empty `to`, a missing `prompt` message, `bash` with a number |
| `--mode rpc`, framing | 100,000-deep `[` nesting; 5,000-deep nesting in `id`; a 50 MB `prompt` line followed by `get_state`; no trailing newline; invalid UTF-8; CRLF; NUL line |
| `--mode rpc`, client behaviour | stdout closed after 2 of 2,000 replies; stdout `/dev/full`; stdin held open then closed; reader stalled 5 s with 3,000 pending replies; `bash` running when stdin hits EOF; `kill -9` of typo mid-`bash` |
| `--mode rpc`, random commands | seed 1234, 6,000 commands over 30 command types with random field types |
| `--mode rpc`, bus commands | 28 `send_bus_message` calls with odd names (empty, 100 KB, `../`, newline, NUL, 500 emoji, `all`, `*`) plus `poll_bus_inbox` with limit -1 and 1e30 |
| `--mode json` | text on stdin; empty stdin |
| `mcp serve`, hand-written | 21 lines: batch array, wrong ids, id null, no id, non-string method, calls before `initialize`, `arguments` as a string, `session_id` `../../etc/passwd`, resource URI with `..` and a non-string, `shutdown` |
| `mcp serve`, random | seed 77, 5,000 requests over 13 methods and 9 tool names with random params |
| `acp`, hand-written | 14 lines: requests before `initialize`, bad cwd, wrong session ids, `session/load` with a path, a stray client reply |
| `acp`, random | seed 99, 3,000 requests over 13 methods |
| Local stdio MCP servers (a Python program I wrote), via `typo mcp list` | silent; 10 MB of output with no newline; 50 MB line; exits at once; starts a grandchild `sleep`; `tools/list` with odd or duplicate entries; 20,000 tools with a repeating `nextCursor`; replies with extra wrong-id and duplicate replies |
| Bus | read `verify`, `ReplayGuard`, `RateLimiter` and `route_uds_envelope`. No wire-level bus fuzz was run. |

Checks: every request id got exactly one reply (RPC 6,000/6,000, ACP 3,000/3,000, MCP 4,621 of 5,000, see below); no panic; no hang; exit codes 0 (or 1 with a clear message for a closed or full stdout); no leftover typo, MCP server, grandchild or `sleep` process after exit.

## Findings

None survived.

## Dropped, with reasons

- `mcp serve`: 379 of the random requests got no reply. All were `method: "notifications/cancelled"` with an `id`. The name marks them as notifications, so no reply is right.
- `mcp serve` answers `tools/list` and other methods before `initialize`, and answers after `shutdown` (which it reports as unknown). The server is deliberately lenient; no document says otherwise.
- `mcp serve` sent `ping` replies out of order (reply 16 before reply 1). JSON-RPC matches replies by id.
- RPC: a `prompt` reply can arrive after a later `get_state` reply. It is matched by id, and the prompt runs asynchronously.
- RPC `set_thinking_level` with a non-string level succeeds. The source comment says Pi clamps any level.
- ACP `session/load` with a file path loads that file as a session. This is the same as `--session PATH`, and the client is the user's own editor.
- ACP `session/new` with a non-string `cwd` or `mcpServers` falls back to the process directory or no servers. Lenient but harmless.
- `typo mcp list` against a silent server took 60 s. That is the documented default timeout. With `timeout: 2` it failed in 3 s, and the server and its grandchild were gone.
- Bus: `verify` runs before the replay and rate checks, so an unauthenticated sender cannot poison the sequence numbers. `ReplayGuard.last_seq` and `RateLimiter.buckets` grow with the number of distinct senders, but each sender needs the tree key, so a sender is one of Typo's own agents.

## Not done

- No real bus socket traffic: no wrong MACs, replays or oversized envelopes over `TYPO_BUS_SOCKET`; the code was read only. The bus-bridge MCP server (`typo mcp bus-bridge`) was not run.
- No successful prompt turn, because there is no provider. So these were not exercised: cancel during a running turn, permission requests in ACP, and streamed updates to a client that stops reading mid-turn.
- MCP over HTTP (`src/mcp/http*`) and OAuth were not touched.
- Local MCP servers: only the connect, list and timeout paths. Tool calls to a misbehaving server, and its progress notifications and server-initiated requests, were not tried.
- Release-speed builds and long soak runs; everything ran on a debug build for under a second per run.
