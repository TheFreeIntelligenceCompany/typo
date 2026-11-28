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

The host merges early entries only for namespaces and exact names its full
catalog has not seen. Exact-name dedupe is required for resource helpers, which
have no namespace. A full catalog remains authoritative, so a later
`list_changed` refresh cannot be overwritten by a handshake that was already in
flight.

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
```

The six cases cover:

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

## Verification

- `mcp-catalog-visibility.py`: all six cases passed in three consecutive final
  runs.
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

The upstream Vitest oracle could not run in this environment because
`/tmp/pi-v100-tag-current/packages/ai/src/providers/data/amazon-bedrock.json`
is absent. The differential rows above were executed directly from `CHECKS`.
`tests/reference/mcp-lifecycle.py` still stops at its pre-existing
`http-header-auth-resource` counter assertion on both the fixed and baseline
binaries.

## Known gaps

- The patch updates the extension host catalog. Other consumers that read the
  registry directly still see the server at the next refresh, except for the
  nested-call drain described above.
- Live replacement of an extension MCP server after its stdio connection is
  open differs from the official CLI in this harness. Both hide the old server's
  tools immediately, and both expose nothing after unregister. The official CLI
  leaves the replacement server's tools hidden after two later prompts; Rust
  publishes the replacement catalog (`direct`) once its new connection
  completes, consistent with its in-process register/replace/withdraw test. The
  audit found no stale resurrection in either binary; the remaining difference
  is whether the replacement is published at all.
