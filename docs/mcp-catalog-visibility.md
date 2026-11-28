# Live MCP catalog visibility

Upstream waits for a newly connected MCP server before the next prompt and
expects `pi.getAllTools()` to already contain its tools while an asynchronous
`agent_end` hook is still running
(`packages/coding-agent/test/suite/agent-session-mcp.test.ts:638`). The Rust
registry previously applied a completed handshake only at the next refresh, so
an extension hook, an idle RPC session, or a nested `ctx.executeTool()` call
could not observe the server until the hook returned.

## Behavior

A connection worker builds the same catalog entries as
`Registry::complete_connection` and publishes them to the extension host after
queueing the completion. It publishes server tools and, when the server has the
`resources` capability and is not hidden, the same resource-helper entries
`Registry::register_resources` installs (`list_mcp_resources`,
`list_mcp_resource_templates`, and `read_mcp_resource`). Resource helpers honor
the server selection and exclusion filters. A hidden resources server still
publishes no helpers, matching Pi.

The host merges early entries by name, overwriting the entry the full catalog
sent for the same tool: a replacement server reuses names its predecessor
already published, and an awaiting hook has to see the new description and
exposure. Names the replacement dropped are not deleted, because Pi keeps them
registered-but-`hidden` instead of forgetting them. Entries without a namespace
(the shared resource helpers) are owned by the full catalog once it installed
them.

Patches and the full catalog are ordered by a per-server generation, so a
handshake that was already in flight cannot overwrite a newer `list_changed`
refresh or a newer replacement. A generation is recorded only when its catalog
is actually installed, never when the connection is spawned: several registries
(a new one is built for every prompt) may spawn the same server, and a registry
that advertised a generation it had not installed made the host reject the patch
of the connection that did complete. Withdrawing a server records a fresh
generation, so a handshake that finishes after `unregisterMcpServer` cannot
bring the server back. A patch must be strictly newer than the generation the
full catalog installed: an equal-generation patch is either redundant or comes
from a discarded registry, and is ignored rather than merging its entries into a
server the current session never registered.

The initial full catalog is sent before the publisher is enabled, and each
`reload`, fork, resume, or new session builds a new extension host. Workers from
a discarded session therefore cannot add tools to the new session. Server
withdrawal joins the worker before publishing the full catalog, so a late patch
cannot resurrect a removed server.

`ctx.executeTool()` is installed only on tool-execution contexts, not on
lifecycle hooks, matching Pi's `createToolContext`/`createCommandContext`
split. If a nested call misses the extension, built-in, and currently callable
sets, the agent drains every handshake that already completed, updates the
definitions and extension catalog, and then resolves the call when the tool is
actually callable: active, `codemode`/`deferred`, or a direct tool reachable in
`codemode`'s only mode. Hidden tools stay unreachable. The callable declaration
is inserted into the nested request, so the call goes through the normal MCP
validation and batch path. Prompt bookkeeping is left to the next refresh; the
early drain does not append a system message.

## Comparison

```sh
python3 tests/reference/mcp-catalog-visibility.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
python3 tests/reference/mcp-replacement-publication.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
```

The six `mcp-catalog-visibility.py` cases cover:

- `hook`: the initialize gate is released after the first `agent_end` catalog
  dump; the hook waits for `mcp__docs__search`, and the section patch is
  asserted to appear only with the next prompt.
- `idle`: the same gate is released after `agent_end`, but the hook returns and
  an idle RPC session observes the tool before it closes stdin.
- `reload`: `/reload` runs while the old gated connection is pending; the new
  host must list each server tool exactly once.
- `resources`: a resources server publishes all three helper tools while the
  `agent_end` hook holds the completed handshake.
- `hidden_resources`: a hidden resources server publishes no helpers; both
  binaries wait the full 3 seconds and report `found=false`.
- `nested`: an extension tool waits for the early catalog patch, then calls the
  newly published MCP tool and `list_mcp_resources` through
  `ctx.executeTool()` before any prompt refresh. Both calls return the fixture
  values and the fixture records the server call.

Before the fix the hook and idle cases reported `found=false` after the 3 second
timeout while official Pi found the tool in 26-156 ms. After the fix both
binaries find it during the hook (Rust 12-59 ms in repeated runs) and expose the
same two system sections.

The ten `mcp-replacement-publication.py` cases exercise a *replacement* of an
extension-registered server (`registerMcpServer` with a different command or
URL), over both transports:

- `stdio_pending` / `http_pending`: the replacement's `initialize` is held on a
  gate file. Both binaries hide the old catalog's direct tools immediately, keep
  the old names as `hidden` entries, and publish nothing of the replacement
  until it connects.
- `stdio_completed` / `http_completed`: the gate is released inside a waiting
  `agent_end` hook. Both binaries publish `search`/`feed` from the new process
  with the new description, keep `fail`/`shot` registered-but-`hidden` with the
  old description, serve a real `tools/call` from the new process, and reject a
  call to the dropped `fail` name with "not found". The fixture's per-process
  call log proves which server ran.
- `stdio_withdraw` / `http_withdraw`: `unregisterMcpServer` after the
  replacement was published. Both binaries keep the last definition of every
  name, hidden: `search`/`feed` with the new description and the dropped
  `fail`/`shot` with the old one. The call is rejected and both call logs stay
  empty.
- `resources`: a resources server keeps all three helper tools published across
  the replacement; `list_mcp_resources` is answered by the *new* server
  (`docs://new/intro`).
- `hidden`: once its connection completes, a `hidden` server is registered as
  hidden entries in both binaries, publishes no helper, declares nothing, and
  never becomes active.
- `hidden_to_visible` / `visible_to_hidden`: the server exposure changes while
  per-tool overrides stay in force. A per-tool `direct` override keeps one tool
  callable on a hidden server, and a per-tool `hidden` override withholds one
  tool on a visible server; the other call is rejected.

The cases assert on `tools/call` replies, the declared tool names per request,
and the fixture call logs, not only on catalog introspection. The `http` cases
start with an open gate because the official CLI's HTTP client abandons a
handshake it cannot finish quickly; their observation still happens inside a
waiting hook.

## Verification

- `mcp-catalog-visibility.py`: all six cases passed in three consecutive final
  runs, and again on the binary that carries the generation fix.
- `mcp-replacement-publication.py`: all ten cases passed in consecutive full
  runs (`stdio`/`http` `pending`, `completed`, `withdraw`, plus `resources`,
  `hidden`, `hidden_to_visible`, and `visible_to_hidden`).
- The full differential suite (`agent-session-mcp-suite.py`) reports 29
  verified, 0 divergent, and 15 blocked rows, matching the recorded baseline in
  `tests/reference/upstream-suites/Sd49d3da59a.json`. The suite exposes 36
  literal and 8 generated cases. No report with the 31 verified assertions
  mentioned in the task description was found; this is recorded as a wording
  discrepancy rather than changing the oracle.
- `mcp-dynamic-batch.py` still matches Pi for stdio and HTTP publication at the
  next request boundary.
- Focused `cargo test --locked --test resources mcp` passed 22 tests, including
  extension server register, replace, and withdraw.

The upstream Vitest oracle runs from a built pinned checkout of
`a13d35a742c6ef8462812a28fbe1d8c8b7431c32` (the bare source tree has no built
`packages/ai` data): `44 passed, 0 failed`.

```sh
python3 tests/reference/run-reviewed-suites.py --candidate \
  --upstream <built pinned checkout> \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --output <log dir> Sd49d3da59a
```

That run reproduces the recorded baseline exactly (29 verified, 0 divergent, 15
blocked; 27 verified literal rows plus 2 generated) and leaves
`tests/reference/upstream-suites/Sd49d3da59a.json` untouched.
`tests/reference/mcp-lifecycle.py` still stops at its pre-existing
`http-header-auth-resource` counter assertion on both the fixed and baseline
binaries.

## Known gaps

- The patch updates the extension host catalog. Other consumers that read the
  registry directly still see the server at the next refresh, except for the
  nested-call drain described above.
- A `hidden` server's entries appear when its background connection completes,
  in official Pi and Rust alike; before that completion they are absent in both.
  An observation taken at the first `agent_end` can therefore catch Pi before
  its connection finishes. The `hidden` case waits for that connection and then
  checks that both binaries settle on the same hidden names, exposures, and
  descriptions. The earlier wording that Pi "registers no entry at all" was a
  harness artifact, not a catalog difference.
- The earlier withdraw gap was also a registry-ordering issue: the replacement
  had reached the extension host as an early patch, but the registry withdrew
  the previous catalog before draining the completed handshake. Draining first
  makes the withdrawn names carry the replacement's definitions in both
  binaries.
