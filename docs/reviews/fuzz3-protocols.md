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

## Round 2

I focused on UDS bus framing and reconnect churn, plus real-binary transport drives. No provider or key was configured. Temporary seeded fuzz loops were removed after the runs; lasting tests cover the handshake timeout and oversized socket frame.

### What I ran

| Target | Input and observed result |
|---|---|
| UDS bus wire | Seed `0x6d5a56da91542b31`, 2,000 real socket frames: 1,980 payloads modified after signing (bad MAC), 20 valid frames, and 20 immediate replays. Every reply retained its request ID; valid frames got `send_ok`, bad MACs and replays got `send_err`. |
| UDS connection churn | Seed `0x931a6c470f22991d`, 1,000 connect-and-close clients followed by a successful authenticated client. |
| UDS size/partial input | An authenticated client sent a 288 KiB unterminated frame; the server returned `payload too large` and closed. A half-written auth frame remained open beyond 1 second before the fix; afterward it received `authentication timed out` at 2 seconds. Seed `0x4a912cc111387fb0` opened 200 simultaneous half-written handshakes; all received timeout errors and a subsequent authenticated client succeeded. |
| `--mode rpc`, `mcp serve`, ACP | Seed `0x20261229`, 1,500 random unknown RPC commands, 1,500 `ping`/unknown MCP methods, and 1,500 unknown ACP methods. Each process exited 0 with 1,500 unique replies whose IDs matched the input set. A second release-binary loop with seed `0xb0552026` sent 10,000 mixed malformed-field RPC commands, 10,000 MCP `ping`/`tools/list`/unknown methods, and 10,000 ACP unknown methods; all 30,000 got exactly one reply with each input ID. |
| Real local MCP HTTP peers | Three local Python HTTP endpoints returned a 302 redirect, valid JSON under `text/plain`, or a half-closed JSON response. `typo mcp list --json` exited 1 promptly in all cases with status 302, unexpected content type, and unexpected end of JSON respectively. |
| Local stdio MCP lifecycle | `stdio_call_after_peer_exit_reconnects_with_a_fresh_handshake` and `stdio_batch_after_peer_exit_reconnects_for_the_next_batch` passed using the real child process fixture: calls survived a peer exiting after a reply and reconnected with a new handshake. |
| RPC client disconnect | Started real `bash` command `yes | head -c 50000000`, read one 12,345-byte update and closed RPC stdout. Typo exited 1 promptly with `Broken pipe`; no lingering command process was observed. |
| Release soak | `cargo build --locked --release --bin typo`, then 200,000 unknown RPC commands on the rebuilt binary. Exit 0; 47 `/proc` samples, peak RSS 22,336 KiB, maximum 5 file descriptors. |
| Other real binary modes | `--mode json` with empty stdin emitted the session event and exited 0. A temporary integration harness started the real `typo mcp bus-bridge` executable against `LocalUdsBusServer`, initialized MCP, sent a message to the coordinator, received a coordinator message, then closed stdin; the bridge exited 0. |

### Findings

| Severity | Exact trigger | Location | Status | Regression test |
|---|---|---|---|---|
| Medium | Connect to the local Tree Bus socket and send a partial auth JSON line without closing the socket. Each connection thread retried 200 ms read timeouts forever, so repeated unauthenticated local connections could retain unbounded threads. | `src/bus.rs:1680` | Fixed: close with `auth_err` after 2 seconds. | `half_open_auth_socket_is_closed_after_timeout` |

### Dropped and not done

- Wrong MACs, replayed envelopes, oversized frames, and 1,000 connection churn cases produced the expected errors or continued service; no issue found.
- Redirects, non-JSON content types, and half-closed HTTP responses failed promptly; no issue found.
- Never-answer, wrong-ID, giant-result, exit-mid-call, notification-flood, and list-changed-during-call stdio MCP cases were not exercised. Invoking those calls through an agent turn needs a provider, and no provider/key was available. MCP HTTP was checked through `mcp list`, not an agent tool call.
- ACP and MCP received unknown methods with valid numeric IDs; random wrong ID types and deep/huge lines were not repeated because Round 1 already covered malformed protocol IDs and framing. No sustained concurrent HTTP stream soak was run.
- `cargo test --locked --lib`: 2,347 passed, 15 ignored.
