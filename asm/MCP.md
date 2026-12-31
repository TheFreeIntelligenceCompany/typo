# MCP in the assembly build

Sources: `src/mcp*.asm` (specification: `../src/mcp`). Tests: `tests/test_mcp.py`.

| File | Contents |
| --- | --- |
| `src/mcp.asm` | `typo mcp add`, `remove`, `list`, `logout`, `serve` |
| `src/mcp_config.asm` | `mcp.json`, global and trusted project |
| `src/mcp_client.asm` | stdio and streamable HTTP connections, `mcp.log` |
| `src/mcp_registry.asm` | a session's MCP tools, `tool_search`, resource tools, the `mcp_servers` prompt section |
| `src/mcp_result.asm` | tool results: content blocks, saved files, truncation |
| `src/mcp_serve.asm` | `typo mcp serve` |

## Differences from the Rust program

Client:

- No OAuth: `typo mcp login` fails, and no token is read, sent or refreshed. A server that
  asks for a sign-in is listed as needing one.
- `typo mcp bus-bridge` is not written.
- No codemode. A `codemode` server is reachable through `tool_search` only when a deferred
  server turns that on.
- Streamable HTTP uses POST only: no GET stream for server messages and no DELETE when a
  session ends.
- `auth.provider` credentials are not attached.
- BMP images are not converted.
- Tool arguments are not validated against the server's schema before the call.
- No `/mcp` command or panel, no servers from extensions or ACP, and the settings that turn
  off the built-in MCP part are not read.

`typo mcp serve`:

- `typo_classify` and `typo_todo` are not offered. `typo_prompt` has no `read_only` and no
  `goal_max_continuations`; a call that sends one is refused.
- Rules, modes and the safety floor decide about the direct tools as in the Rust program
  (`policy_gate.asm`, `pol_serve_check`); `mcp:serve_rules` compares both. Hooks are not run
  for direct calls, as in the Rust program. In `auto` mode there is no classifier, so a call
  that would need one is refused.
- `typo_models` lists no classifier models. `prompts/list` has `typo_goal` only, not the
  prompt templates.
- With `--no-session`, only the conversation that is open can be continued.
