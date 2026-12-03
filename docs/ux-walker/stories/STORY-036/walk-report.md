# Walk Report: STORY-036 (`TMP-06-5`) — Discover Deferred Tools via `tool_search` and Orchestrate Multi-Tool Workflows in Code Mode

- **Story ID:** `STORY-036` (`TMP-06-5`)
- **Status:** `fail` (1 high, 2 medium, 1 low finding — core `tool_search`, QuickJS/WASI Code Mode execution, `store`/`load` persistence, sandbox isolation, timeouts, and output truncation all work on Node `v24.21.0`, while `Ctrl+O` Code Mode rendering, `codemode`/`deferred` search isolation, and MCP resource discoverability have concrete bugs)
- **Walk Mode:** Hybrid walk — interactive Kitty PTY (`120×36`) for `typo config` and fullscreen session + `--mode json` verification for edge cases and settings overrides (`Node.js v24.21.0` present on `PATH`).

---

## Step-by-Step Results

### Step 1 — Verify Built-in Extensions in `typo config`
- **Action:** Launched `typo config` in isolated `TYPO_AGENT_DIR`, verified `Built-in` → `Extensions`, pressed `Esc`.
- **Screen:** [step-1-typo-config.txt](screens/step-1-typo-config.txt)
- **Visual inspection:** Under `Built-in` → `Extensions`, `[x] codemode`, `[x] llama.cpp`, `[x] mcp`, and `[x] tool-search` are clearly listed and enabled by default. `Esc` exited cleanly (`rc=0`).
- **Geometry audit:** Clean (`issues: []`, `alt_screen: true`, `kitty_pushed: true`).

### Step 2 — Startup Declarations, `tool_search` Discovery & MCP Resource Read
- **Setup:** Configured `issues` (`exposure: "deferred"`, 6 tools + resource `issue://42` + URI template `issue://{id}`) and `docs` (`exposure: "codemode"`, 4 tools, `"description": "Product API reference"`).
- **Screen:** [step-2-tool-search-and-resource.txt](screens/step-2-tool-search-and-resource.txt), [step-6-details-and-edges.txt](screens/step-6-details-and-edges.txt), [step-7-mcp-resources-exposure-check.txt](screens/step-7-mcp-resources-exposure-check.txt)
- **Observed:**
  - Initial HTTP request declared `["read", "bash", "edit", "write", "codemode", "tool_search"]` — neither `issues`'s 6 deferred tools nor `docs`'s 4 codemode tools were declared upfront.
  - System prompt `<mcp_servers>` included `MCP servers whose tools are not declared to you. Call the tools of 'codemode' servers from codemode scripts. Load the tools of 'tool_search' servers with 'tool_search'.` listing `- mcp__docs (codemode): Product API reference` and `- mcp__issues (tool_search)`.
  - Calling `tool_search({"query": "search issues", "limit": 3})` ranked and dynamically loaded 3 tools into the next HTTP request (`mcp__issues__search_issues`, `mcp__docs__search_docs`, `mcp__issues__get_issue`), and invoking `mcp__issues__search_issues` returned the mock issues JSON cleanly.
  - **Finding F-STORY-036-002 (Medium):** `tool_search` returned and promoted `mcp__docs__search_docs` from the `codemode`-only `docs` server directly into active model tool declarations, violating `exposure: "codemode"`.
  - **Finding F-STORY-036-003 (Medium):** `list_mcp_resources`, `list_mcp_resource_templates`, and `read_mcp_resource` were NOT declared upfront (so direct calls failed with `Tool list_mcp_resources not found` / `Tool read_mcp_resource not found`). Follow-up testing (`step-7-mcp-resources-exposure-check.txt`) proved they are only declared upfront for `direct` servers, whereas for `deferred` servers they must be discovered via `tool_search("mcp resource")` and for `codemode` servers they live inside `tools.*` in Code Mode — yet the `<mcp_servers>` system prompt never mentions resource tools or how to access them.
- **Geometry audit:** Clean (`issues: []`).

### Step 3 & Step 4 — Code Mode Script Execution, Live Progress & `Ctrl+O` Expand/Collapse
- **Action:** Model invoked `codemode` with `@options`, `describeNamespace("docs")`, `searchTools("authentication", { namespace: "docs", limit: 3 })`, `describeTool(...)`, `tools[...]({ topic: "oauth" })`, `store("lastAuthDoc", ...)`, `text(...)`, and `return doc`; then pressed `Ctrl+O` to expand and `Ctrl+O` to collapse.
- **Screens:** [step-3-codemode-collapsed.txt](screens/step-3-codemode-collapsed.txt), [step-4-codemode-expanded.txt](screens/step-4-codemode-expanded.txt)
- **Visual inspection:**
  - QuickJS/WASI worker executed cleanly in `0.1s` on Node `v24.21.0`, invoking `mcp__docs__auth_guide` and returning full TypeScript tool declaration + JSON result.
  - **Finding F-STORY-036-004 (Low):** In `step-3-codemode-collapsed.txt` (lines 23–24), the running nested-call line `… mcp__docs__auth_guide {"topic":"oauth"}` was NOT replaced in-place upon completion; both `…` and `✓` lines remained in the transcript.
  - **Finding F-STORY-036-001 (High):** Pressing `Ctrl+O` (`step-4-codemode-expanded.txt`) re-rendered `[codemode]` using the generic raw-JSON tool renderer (`[codemode] {"code":"// @options: {\"timeout_ms\": ..."}` truncated at 160 chars with raw escaped `\n`/`\"` and raw `Script completed / Wall time 0.1 seconds / Output:` wrapper), permanently destroying both the clean multi-line JS preview and the nested `✓ mcp__docs__auth_guide` call trace even after collapsing back with `Ctrl+O` (`step-5-store-load-sandbox.txt` lines 7–19).
- **Geometry audit:** Clean (`issues: []`).

### Step 5 — Branch-Scoped `store`/`load` Persistence & Sandbox Isolation
- **Action:** Follow-up turn invoked `codemode` calling `load("lastAuthDoc")` and inspecting `typeof process`, `typeof require`, `typeof fetch`, `typeof hostCall`, `typeof bridge`.
- **Screen:** [step-5-store-load-sandbox.txt](screens/step-5-store-load-sandbox.txt)
- **Observed:** `load("lastAuthDoc")` returned the exact object stored in the previous turn (`namespace: "mcp__docs"`, `tool: "mcp__docs__auth_guide"`, `summary: ...`). All five sandbox globals (`process`, `require`, `fetch`, `hostCall`, `bridge`) evaluated strictly to `"undefined"`.
- **Geometry audit:** Clean (`issues: []`).

### Step 6 — Edge Cases & Alternate Configurations
- **Capture:** [step-6-details-and-edges.txt](screens/step-6-details-and-edges.txt)
- **`tool_search` validation:**
  - Empty/whitespace `query`: `"query must not be empty"` ✓
  - `limit: 0` & `limit: 1.5`: `"limit must be a positive integer"` ✓
  - Unmatched query: `"No matching tools found."` ✓
- **Code Mode validation & guardrails:**
  - Invalid `@options` key (`bogus_key`): `"@options only supports \`max_output_tokens\` and \`timeout_ms\`; got \`bogus_key\`"` ✓
  - Infinite loop (`timeout_ms: 400`): `"Script timed out: Execution timed out after 400 ms"` + `"No tool calls were made."` ✓
  - Unsettled promise (`await new Promise(() => {})`): `"Error: The script is waiting on a promise that can never settle: no tool call is pending, and timers do not exist here."` ✓
  - Oversized output (`max_output_tokens: 200`): truncated middle with `Warning: truncated output (original token count: 3300) ... …3100 tokens truncated…` and wrote spill file `[Full output: /var/folders/.../typo-codemode-*.log (read with offset/limit)]` ✓
- **Alternate configs:**
  - `settings.json` → `{"codemode": {"mode": "only"}}`: stripped built-in coding tools, exposing strictly `["codemode", "tool_search"]` ✓
  - `mcp.json` → `{"autoEnableCodemode": false}`: suppressed auto-enabling `codemode`, exposing strictly `["read", "bash", "edit", "write"]` ✓

---

## UX Audit Summary

| Criterion | Score | Notes |
|-----------|-------|-------|
| Simplicity & Progressive Disclosure | warn | `tool_search` leaks `codemode` server tools (`F-STORY-036-002`); MCP resource tools are hidden without any prompt guidance when servers are `deferred`/`codemode` (`F-STORY-036-003`). |
| Visual Correctness & Consistency | fail | `Ctrl+O` permanently degrades `[codemode]` rendering to a raw escaped JSON dump and strips nested call icons (`F-STORY-036-001`); live nested `…` line duplicates above `✓` (`F-STORY-036-004`). |
| Error Handling & Sandbox Safety | pass | Every validation error, timeout, unsettled promise, output truncation, and QuickJS sandbox check worked cleanly on Node `v24.21.0`. |

---

## Flow Log
- **Planned vs. Actual Steps:** Required an extra diagnostic pass to discover why `list_mcp_resources` / `read_mcp_resource` returned `Tool not found` under `deferred`/`codemode` servers.
- **Hesitations / Friction:** Pressing `Ctrl+O` to inspect full Code Mode output unexpectedly replaced the clean JS preview with an unreadable escaped JSON string and erased the nested tool trace.
- **Duplicated Info / Re-entry:** Duplicate `…` and `✓` lines for the same nested tool call during Code Mode execution.
