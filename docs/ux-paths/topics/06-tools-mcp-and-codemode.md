# Topic 06: Built-in Tools, MCP Servers & Code Mode

> **Topic ID:** `06-tools-mcp-and-codemode`
> **Scope:** Built-in coding tools (`read`, `write`, `edit`, `bash`/`powershell`, `grep`, `find`, `ls`) with tool call/result rendering and `Ctrl+O` expand/collapse; CLI tool filtering flags (`-t`, `-xt`, `-nt`, `-nbt`); `typo mcp` CLI lifecycle (`add` stdio & Streamable HTTP, flag validation, `list --json`, `remove` global & `-l` local with trust gating, `logout`); interactive `/mcp` manager (status, tools, enable/disable, exposure modes `codemode`/`deferred`/`direct`/`hidden`, reconnect); and `builtin:tool-search`, `builtin:codemode`, and `builtin:mcp` discovery, QuickJS/WASI execution, and MCP resource workflows.

---

### [TMP-06-1] Execute Built-in Coding Tools and Toggle Output Expansion (`Ctrl+O`)

- **Type:** Medium
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Backend engineer investigating a failing test and applying a targeted fix inside an interactive fullscreen Typo session.
- **Goal:** Watch Typo execute all seven Unix built-in coding tools (`ls`, `find`, `grep`, `read`, `edit`, `write`, `bash`) in a multi-step agent turn, inspect collapsed tool previews during streaming, and toggle full tool output visibility with `Ctrl+O`.
- **Entry:** Launch `typo -t read,write,edit,bash,grep,find,ls` inside a Rust/Node project directory in an interactive TTY (note: without `-t`, Typo defaults to `read,bash,edit,write`).
- **Keyboard path:** Type prompt → `Enter` (run agent turn) → `Ctrl+O` (expand all tool outputs) → `PageUp` / `PageDown` (inspect full output in fullscreen viewport) → `Ctrl+O` (collapse back to 10-line preview) → `/quit` + `Enter`.
- **Preconditions:**
  - Interactive TTY in fullscreen mode (default).
  - Configured provider and active model capable of tool calling.
  - Project workspace contains at least one source file with >20 lines, a nested subdirectory, and a test script that emits >15 lines of output.
- **Steps:**
  1. Launch `typo -t read,write,edit,bash,grep,find,ls` in the workspace root and confirm the Welcome Card renders cleanly.
  2. Submit a prompt asking the agent to survey the project, locate a symbol, inspect the file, fix a bug, add a companion note file, and run the test suite (triggering `ls`, `find`, `grep`, `read`, `edit`, `write`, and `bash`).
  3. Observe each tool execution in the transcript as it runs:
     - `tool_execution_start` prints the tool header `[<toolName>] <arguments JSON preview>` (arguments truncated to 160 UTF-16 code units if longer).
     - `tool_execution_update` updates a single live preview line in place for streaming tools such as `bash`.
     - `tool_execution_end` renders the result; any result exceeding 10 lines is collapsed by default to the first 10 lines followed by `... (N more lines)`.
  4. Once the turn completes, press `Ctrl+O` (`app.tools.expand`).
  5. Verify the transcript immediately redraws with full, uncollapsed tool outputs across every tool call in the conversation and displays the status line `Tool output: expanded`.
  6. Scroll through the expanded `read` / `grep` / `bash` output using `PageUp` / `PageDown` (or mouse wheel).
  7. Press `Ctrl+O` a second time and verify the transcript redraws back to 10-line previews (`... (N more lines)`) with the status line `Tool output: collapsed`.
- **Ideal path:**
  - All seven built-in tools execute cleanly in sequence (with parallel read/search calls permitted and same-file `write`/`edit` mutations serialized by the file-mutation reservation queue).
  - Collapsed view keeps the conversation compact while streaming; `Ctrl+O` toggles seamlessly between `Tool output: expanded` and `Tool output: collapsed` without losing viewport stability or the active editor draft.
  - Assistant finishes with a concise summary referencing the passing `bash` test output.
- **Alternate paths:**
  - **Default 4-tool launch:** Starting plain `typo` (without `-t`) exposes only `read`, `bash`, `edit`, `write`; the agent uses `bash` (or `rg`/`find` via `bash`) instead of dedicated `grep`/`find`/`ls` tools unless enabled via `-t` or `defaultTools` in `settings.json`.
  - **Windows host:** `powershell` is available alongside `bash` in `tools::NAMES` and can be enabled via `-t read,powershell,edit,write`.
  - **Regular TUI mode (`--tui-mode regular`):** Tool headers render compactly as `[<toolName>]` during live streaming without alternate-screen viewport scrolling; `Ctrl+O` still toggles expansion state and redraws.
- **Edge cases:**
  - **Tool execution error (`isError: true`):** Reading a missing file returns `Tool error: ENOENT: no such file or directory, ...`; editing a read-only or mismatched target returns `Tool error: Could not edit file: ...` or mismatch guidance without aborting the turn.
  - **Non-zero `bash` exit & output truncation:** A failing command appends `(exit <code>)` and oversized shell output truncates with `Output truncated. Full output: <temp_path>`, allowing the model or user to inspect the spill file with `read` using `offset`/`limit`.
  - **Mid-turn abort (`Esc`) during `write`/`bash`:** Cancelling while a tool is running aborts the subprocess or file write (`Operation aborted` / `(cancelled)`) and leaves the editor responsive.
  - **Image read (`read` on PNG/JPEG):** In image-capable terminals (`showImages: true`), renders inline image protocol output; otherwise prints a structured image fallback line below the tool result.
- **Walk mode:** Interactive PTY walk (fullscreen TUI) with a live or scripted tool-calling provider; supplement with `--mode json` assertions on `tool_execution_start` / `tool_execution_update` / `tool_execution_end` events.

---

### [TMP-06-2] Restrict Model Tool Visibility with CLI Filtering Flags (`-t`, `-xt`, `-nt`, `-nbt`)

- **Type:** Short
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Security-conscious platform engineer running read-only code audits and tightly scoped automation tasks in CI.
- **Goal:** Verify that `-t` (`--tools`), `-xt` (`--exclude-tools`), `-nt` (`--no-tools`), and `-nbt` (`--no-builtin-tools`) expose the exact expected tool set to the model—and confirm how `-nt` differs from `-nbt` when MCP servers are configured.
- **Entry:** Non-interactive CLI invocations using `--mode json -p` (or `--no-session` / dedicated `--session` JSONL files inspected for the initial system message's `toolsAdded` list).
- **Keyboard path:** Non-interactive shell commands (no interactive keystrokes required).
- **Preconditions:**
  - Active provider credentials (or test faux provider) available in an isolated `TYPO_AGENT_DIR`.
  - One enabled stdio MCP server (e.g., `docs`, default `exposure: "codemode"`) configured in `~/.typo/agent/mcp.json` so MCP/Code Mode interactions with `-nt` and `-nbt` are observable.
- **Steps:**
  1. **Explicit read-only allowlist (`-t read,grep`):**
     - Run `typo --mode json --session /tmp/t-allow.jsonl -t read,grep -p "List your available tools."`
     - Inspect the declared tools in the session JSONL (`toolsAdded`) and the model's response: only `read` and `grep` are declared (`bash`, `edit`, `write`, `find`, `ls`, `codemode`, and `tool_search` are all absent because `tool_allowlist` disables default auto-activation unless explicitly named).
  2. **Targeted exclusion (`-xt bash`):**
     - Run `typo --mode json --session /tmp/t-exclude.jsonl -xt bash -p "List your available tools."`
     - Verify `read`, `edit`, and `write` remain declared (plus `codemode` for the configured `docs` MCP server), while `bash` is excluded from both active definitions and system-prompt built-in descriptions.
  3. **Disable all default tools (`-nt` / `--no-tools`):**
     - Run `typo --mode json --session /tmp/t-none.jsonl -nt -p "Reply with plain text only."`
     - Verify zero tools are declared (`toolsAdded` is omitted from the system message): all built-in coding tools are absent, and auto-enabling of `codemode` and `tool_search` is suppressed.
  4. **Disable built-in coding tools only (`-nbt` / `--no-builtin-tools`):**
     - Run `typo --mode json --session /tmp/t-nobuiltin.jsonl -nbt -p "List your available tools."`
     - Verify every built-in coding tool (`read`, `bash`, `edit`, `write`, `grep`, `find`, `ls`) is removed, while MCP/Code Mode tools (`codemode`, or `direct` MCP tools and `tool_search` for `deferred` servers) remain available to the model.
- **Ideal path:**
  - Each of the four runs exits `0`, streams valid JSONL events, and exposes the exact predicted subset of tool schemas to the model with zero leakage of filtered-out tools.
- **Alternate paths:**
  - **Explicitly opting in `codemode` or `tool_search` with `-t`:** Passing `-t read,codemode` keeps only `read` and `codemode` active even under allowlist mode.
  - **Excluding built-in extension tools:** Passing `-xt bash,codemode,tool_search` removes `bash` as well as preventing `codemode` and `tool_search` from being declared even when MCP servers are configured.
  - **Combining `-nbt` with `-t`:** Passing `-nbt -t read,codemode` still excludes `read` (because `!args.no_builtin_tools` gates all `tools::NAMES`) while permitting `codemode`.
- **Edge cases:**
  - **Whitespace & empty entries in comma-separated lists:** `-t " read , , grep "` trims whitespace and skips empty segments cleanly, resolving to `read` and `grep`.
  - **Trailing flag without value:** Passing `-t` or `-xt` with no following argument is ignored or triggers argument error rather than panicking; unknown single-dash flags like `-z` immediately fail with `Error: Unknown option: -z`.
  - **System prompt consistency:** Built-in tool guidance lines in the generated system prompt match the filtered tool set (e.g., `prompt_builtins` is empty under `-nt`, restricted to selected names under `-t`, and excludes removed tools under `-xt`).
- **Walk mode:** Automated headless CLI test (`--mode json` + JSONL `toolsAdded` verification).

---

### [TMP-06-3] Manage Stdio & Streamable HTTP MCP Servers via `typo mcp` CLI

- **Type:** Long
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Developer tooling lead configuring both local stdio MCP servers and remote Streamable HTTP MCP servers across global and project-local scopes without launching an interactive session.
- **Goal:** Add, validate, inspect (human-readable & `--json`), remove, and clear OAuth state for MCP servers via `typo mcp`, verifying mutually exclusive transport flag errors and untrusted project-local warnings.
- **Entry:** Terminal shell running `typo mcp ...` subcommands against an isolated `TYPO_AGENT_DIR` and a fresh, untrusted project directory.
- **Keyboard path:** Non-interactive shell commands (`typo mcp add`, `typo mcp list`, `typo mcp list --json`, `typo mcp remove`, `typo mcp logout`).
- **Preconditions:**
  - Isolated `TYPO_AGENT_DIR` (empty `mcp.json`, no `trust.json` entry for current project directory).
  - A local mock stdio MCP server script (e.g., `node ./fixtures/mcp-stdio.js` advertising 2 tools and 1 resource) and a local mock Streamable HTTP MCP endpoint (`http://127.0.0.1:<port>/mcp`) available for probing.
- **Steps:**
  1. **Add a global stdio MCP server:**
     - Run `typo mcp add docs --env DOCS_MODE=strict --cwd ./fixtures --description "Internal API docs" -- node ./mcp-stdio.js`
     - Verify output: `Added global MCP server "docs" in <agent_dir>/mcp.json.` and `Check it with: typo mcp list`.
     - Verify `~/.typo/agent/mcp.json` records `command`, `args`, `env`, `cwd`, and `description` under `mcpServers.docs` (defaulting to `codemode` exposure).
  2. **Add a global Streamable HTTP MCP server (bearer token & OAuth variants):**
     - Run `typo mcp add tracker --url http://127.0.0.1:<port>/mcp --header X-Workspace=core --bearer-token-env-var TRACKER_TOKEN --exposure deferred`
     - Verify `headers.Authorization` is saved as `Bearer ${TRACKER_TOKEN}` and no `typo mcp login` hint is appended (because an `Authorization` header is already set).
     - Run `typo mcp add linear-oauth --url https://mcp.example.test/mcp --oauth-client-id cli-123 --oauth-callback-port 8765`
     - Verify output includes `. If it requires sign-in: typo mcp login linear-oauth`.
  3. **Verify mutually exclusive transport flag validation:**
     - Run `typo mcp add bad1 --url https://example.test/mcp -- node server.js` → fails with `Usage: typo mcp add <server> [options] (--url <url> | -- <command> [args...])`.
     - Run `typo mcp add bad2 --url https://example.test/mcp --env FOO=bar` → fails with `--env only applies to stdio servers.` (and `--cwd` fails with the same message).
     - Run `typo mcp add bad3 --header X-Key=1 -- node server.js` → fails with `--header only applies to HTTP servers (--url).` (same for `--bearer-token-env-var` and `--oauth-*`).
     - Run `typo mcp add bad4 --env MALFORMED -- node server.js` → fails with `--env expects KEY=VALUE, got "MALFORMED".`.
  4. **Add a project-local server (`-l`) in an untrusted project:**
     - Run `typo mcp add local-db -l -- node ./mcp-stdio.js`
     - Verify `.pi/mcp.json` is written, prints `Added project MCP server "local-db" in <cwd>/.pi/mcp.json.`, and prints the trust warning:
       `The project is not trusted, so <cwd>/.pi/mcp.json is ignored until you start typo in the project and trust it.`
  5. **Inspect servers with `typo mcp list` and `typo mcp list --json`:**
     - Run `typo mcp list --json`
     - Verify JSON contains `servers` (probed concurrently), `errors`, and `note` warning that `<cwd>/.pi/mcp.json` is ignored because the project is not trusted.
     - Verify `docs` reports `state: "connected"`, `scope: "global"`, `exposure: "codemode"`, its `tools` array, and `resources` / `resourceTemplates` counts; verify `linear-oauth` (unreachable or 401) causes `typo mcp list --json` to exit with code `1`.
  6. **Remove servers across scopes (`typo mcp remove` & `-l`):**
     - Run `typo mcp remove local-db` (without `-l`) → fails with cross-scope guidance: `No global MCP server named "local-db" in <agent_dir>/mcp.json. It is defined in <cwd>/.pi/mcp.json; use --local.`
     - Run `typo mcp remove local-db -l` → prints `Removed project MCP server "local-db" from <cwd>/.pi/mcp.json.`
     - Run `typo mcp remove docs` → prints `Removed global MCP server "docs" from <agent_dir>/mcp.json.`
  7. **Sign out of OAuth credentials (`typo mcp logout`):**
     - Run `typo mcp logout linear-oauth` → prints `Signed out of MCP server "linear-oauth".` (when token exists in store) or `No stored credentials for MCP server "linear-oauth".` (when already cleared).
     - Run `typo mcp logout tracker` (has static `Authorization` header) → fails with `MCP server "tracker" does not use OAuth. Only HTTP servers without an Authorization header do.`
- **Ideal path:**
  - Every `add`/`remove` atomically updates the target `mcp.json` while preserving JSON indentation; `list --json` accurately probes all enabled servers concurrently and reports exit code `0` once only healthy servers remain; `logout` removes OAuth tokens cleanly without deleting the server entry.
- **Alternate paths:**
  - **Replacing an existing server:** Re-running `typo mcp add docs --exposure direct -- node ./mcp-stdio.js` overwrites the existing entry and prints `Replaced global MCP server "docs" in <agent_dir>/mcp.json.`
  - **Trusted project local list:** After trusting the workspace (via `/trust` or `trust.json`), `typo mcp list --json` includes `local-db` with `scope: "project"` and omits the untrusted `note`.
  - **Human-readable `typo mcp list`:** Prints formatted blocks `<name>: connected, N tools (<exposure>, <scope>)`, transport line, `tools:` (with `[exposure]` tags for per-tool `toolExposure` overrides), `resources:` / `URI templates:`, and `sign in with: typo mcp login <name>` for `needs-auth` servers.
- **Edge cases:**
  - **Invalid server name:** `typo mcp add "bad name!" -- node server.js` fails with `invalid server name "bad name!" (use letters, digits, "_" and "-")`.
  - **Legacy SSE config:** Manually placing `"type": "sse"` in `mcp.json` surfaces in `typo mcp list` errors as `legacy SSE transport is not supported; use the streamable HTTP URL` and exits `1`.
  - **Hyphen vs underscore server name collision:** Defining both `my-docs` and `my_docs` flags a config conflict (`server "my_docs" conflicts with "my-docs"`).
  - **No configured servers:** `typo mcp list` prints `No MCP servers configured. Add them to <agent_dir>/mcp.json or .pi/mcp.json.` and exits `0`.
  - **Non-OAuth `login` or unknown server:** `typo mcp login unknown` prints `No MCP server named "unknown". Configured: ...`; `typo mcp logout` on a stdio server is rejected with the OAuth-only error.
- **Walk mode:** Automated CLI integration test with local mock stdio & HTTP MCP servers in an isolated temp `TYPO_AGENT_DIR`.

---

### [TMP-06-4] Manage Live MCP Servers, Exposure Modes & Reconnect in the Interactive `/mcp` Picker

- **Type:** Medium
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Full-stack engineer mid-session who wants to inspect connected MCP tools, switch a server between `codemode`/`deferred`/`direct`/`hidden`, mute a noisy server, and recover a restarted local MCP server without restarting Typo.
- **Goal:** Use the interactive `/mcp` manager and `/mcp reconnect` command to inspect servers, toggle enable/disable, switch all four exposure modes with persistence to `mcp.json`, and reconnect a crashed stdio server live.
- **Entry:** Inside a running interactive fullscreen Typo session in a trusted project with 2 configured stdio MCP servers (`docs` enabled, `analytics` disabled) and 1 HTTP OAuth server (`tracker` in `needs sign-in` state).
- **Keyboard path:** Type `/mcp` + `Enter` → `↑`/`↓` or type filter + `Enter` (select server) → `↑`/`↓` + `Enter` (choose `Tools`, `Disable`, `Enable`, `Exposure`, or `Reconnect`) → `↑`/`↓` + `Enter` (pick `codemode` / `deferred` / `direct` / `hidden`) → `Esc` (dismiss picker without changes).
- **Preconditions:**
  - Interactive TTY session with `builtin:mcp` enabled (default).
  - Trusted project with `docs` (connected, 3 tools, `codemode`), `analytics` (`enabled: false`), and `tracker` (OAuth HTTP, `needs sign-in`).
- **Steps:**
  1. Type `/mcp` and press `Enter`. Verify the `MCP servers` picker opens with servers sorted by active/failing first and disabled last:
     - `tracker · needs sign-in · codemode`
     - `docs · connected · codemode`
     - `analytics · disabled · codemode`
  2. Select `docs · connected · codemode` → verify `MCP server docs` action menu shows `Tools`, `Reconnect`, `Exposure`, `Disable`.
  3. Select `Tools` → verify `Tools of docs` opens listing the server's sorted offered tool names; press `Esc` to close.
  4. Run `/mcp` → select `docs` → select `Exposure` → verify `Exposure of docs` displays `codemode`, `deferred`, `direct`, `hidden`.
     - Choose `direct` → verify `mcp.json` updates `"exposure": "direct"`, Typo withdraws the old registration, reconnects `docs`, and exposes `mcp__docs__*` directly in active tool declarations.
     - Repeat to switch `docs` to `deferred` (activates `tool_search`) and then to `hidden` (removes `docs` tools and MCP resources from model visibility), then back to `codemode`.
  5. Run `/mcp` → select `docs` → select `Disable` → verify `mcp.json` writes `"enabled": false`, `docs` tools are immediately withdrawn from the active session, and `/mcp` now lists `docs · disabled · codemode`.
  6. Run `/mcp` → select `analytics · disabled · codemode` → verify only `Enable` is shown → press `Enter` to enable it and confirm it connects live.
  7. Simulate a crashed or updated stdio server process (kill `docs`'s child process after re-enabling `docs`), then either run `/mcp` → `docs` → `Reconnect` or type `/mcp reconnect docs` + `Enter`.
  8. Verify Typo tears down the stale connection, performs a fresh handshake, and prints:
     `Reconnected to MCP server "docs" (connected · 3 tools).`
- **Ideal path:**
  - Every `/mcp` picker action persists cleanly to the owning `mcp.json` (`global` or `project`), updates live tool declarations and MCP resource tools in the running agent without requiring `/reload` or a restart, and returns cleanly to the prompt editor.
- **Alternate paths:**
  - **Bare `/mcp reconnect` with multiple enabled servers:** If exactly one enabled server is currently in a failed state, `/mcp reconnect` automatically targets it; otherwise it opens an `MCP server` picker listing enabled servers.
  - **OAuth server actions in `/mcp`:** Selecting `tracker` when disconnected offers `Sign in` (launching the browser OAuth flow with 300s timeout and `Esc` cancellation); once connected, it offers `Sign out` (equivalent to `/mcp logout tracker`).
  - **Typing filter inside pickers:** Typing `doc` in `MCP servers` narrows the list live; `Ctrl+U` clears the filter; `Esc` cancels at any nested picker level without modifying `mcp.json`.
- **Edge cases:**
  - **No MCP servers configured:** Bare `/mcp` prints `No MCP servers configured. Add them to <agent_dir>/mcp.json or .pi/mcp.json.` instead of opening an empty picker.
  - **Invalid subcommand syntax:** `/mcp foo` or `/mcp reconnect a b` prints warning: `Usage: /mcp, /mcp login [server], /mcp logout [server], /mcp reconnect [server]`.
  - **Unknown or disabled server target:** `/mcp reconnect ghost` prints error `No MCP server named "ghost".`; `/mcp reconnect analytics` (while disabled) prints error `No enabled MCP server to reconnect.`.
  - **Server with `hidden` exposure reconnected:** `/mcp reconnect docs` when `exposure: "hidden"` prints warning `MCP server "docs" has no active tool exposure.`.
  - **Automatic transparent reconnect on tool call:** Even without manual `/mcp reconnect`, if a stdio peer exited between turns, the next model tool call detects `peer_exited()` and transparently reconnects with a fresh handshake.
  - **Non-interactive `/mcp`:** Running `/mcp` in non-interactive mode (e.g., RPC/print) prints the plain-text status summary (`<name>: <state> (<exposure>)`) rather than opening a TTY picker; `/mcp login` returns `Signing in to MCP server "<name>" requires interactive mode.`.
- **Walk mode:** Interactive PTY walk with mock local stdio MCP servers and verification of `mcp.json` mutations + live session tool updates.

---

### [TMP-06-5] Discover Deferred Tools via `tool_search` and Orchestrate Multi-Tool Workflows in Code Mode

- **Type:** Long
- **Topic:** `06-tools-mcp-and-codemode`
- **Persona:** Staff engineer integrating large multi-tool MCP servers (e.g., issue tracker + docs + metrics) who wants minimal upfront prompt-token bloat via `tool_search` and multi-step JavaScript orchestration via QuickJS/WASI Code Mode.
- **Goal:** Verify built-in extension controls (`builtin:mcp`, `builtin:tool-search`, `builtin:codemode`), dynamically discover and call `deferred` MCP tools via `tool_search`, read MCP resources, and execute sandboxed `codemode` scripts with nested tool calls, branch-scoped `store`/`load`, and truncated output handling.
- **Entry:** Inspect built-in extensions with `typo config`, then launch an interactive fullscreen session (or `--mode json` for event inspection) with two MCP servers configured: `issues` (`exposure: "deferred"`, advertising 6 tools + MCP resources) and `docs` (`exposure: "codemode"`, advertising 4 tools).
- **Keyboard path:** `typo config` (`↑`/`↓`, `Space` to inspect/toggle `codemode`/`mcp`/`tool-search`, `Esc` to exit) → `typo` → prompt + `Enter` → observe live `[codemode]` preview & nested call icons → `Ctrl+O` (expand full output) → follow-up prompt using persisted `load()` state + `Enter`.
- **Preconditions:**
  - Node.js 24+ available on `PATH` (for the QuickJS/WASI Code Mode worker).
  - `builtin:mcp`, `builtin:tool-search`, and `builtin:codemode` enabled (all enabled by default).
  - `issues` configured with `"exposure": "deferred"` (exposes tools like `search_issues`, `get_issue`, plus `resources` capability with `issue://42`).
  - `docs` configured with `"exposure": "codemode"` (default) and `"description": "Product API reference"`.
- **Steps:**
  1. **Verify built-in extensions in `typo config`:**
     - Run `typo config` and confirm under the `Built-in` extensions group that `codemode`, `mcp`, and `tool-search` are listed as `[x]` enabled; press `Esc` to exit without changes.
  2. **Confirm lazy startup & system prompt declaration:**
     - Start `typo`. Note that `docs` (`codemode`) connects asynchronously in the background without blocking startup.
     - Verify the active declarations include `codemode`, `tool_search`, and the MCP resource tools (`list_mcp_resources`, `list_mcp_resource_templates`, `read_mcp_resource`), while `issues`'s 6 deferred tools and `docs`'s 4 codemode tools are *not* declared upfront.
     - Verify the system prompt includes the server summary section:
       `MCP servers whose tools are not declared to you. Call the tools of \`codemode\` servers from codemode scripts. Load the tools of \`tool_search\` servers with \`tool_search\`.`
       listing `- docs (codemode): Product API reference` and `- issues (tool_search)`.
  3. **Deferred tool discovery (`tool_search`) & MCP resource read:**
     - Prompt the agent to find open authentication issues and read the `issue://42` resource.
     - Model calls `tool_search({ "query": "search issues", "limit": 3 })`.
     - Verify BM25 ranking returns `Loaded N tool(s). They are available from your next call:` listing `- mcp__issues__search_issues: ...` and dynamically adds those tool schemas to the next model request.
     - On the next step of the turn, model directly invokes `mcp__issues__search_issues(...)`, calls `list_mcp_resources({ "server": "issues" })`, and calls `read_mcp_resource({ "server": "issues", "uri": "issue://42" })`.
  4. **Code Mode script execution & live progress rendering:**
     - Prompt the agent to cross-reference the issue against `docs` in a single Code Mode script and cache the extracted endpoint summary for the next turn.
     - Model calls `codemode` with:
       ```js
       // @options: {"timeout_ms": 15000, "max_output_tokens": 4000}
       const ns = await describeNamespace("docs");
       const hits = await searchTools("authentication", { namespace: "docs", limit: 3 });
       const spec = await describeTool(hits[0].name);
       const doc = await tools[hits[0].name]({ topic: "oauth" });
       store("lastAuthDoc", { namespace: ns.name, summary: doc });
       text(`Found ${hits.length} docs tools\n${spec}`);
       return doc;
       ```
     - Observe live TUI rendering:
       - `[codemode]` header followed by up to 10 lines of script preview.
       - Live nested tool call progress lines with status icons (`…` running → `✓` ok, or `✗` error / `⊘` cancelled) and truncated argument previews (80 chars).
       - Completion result preview (up to 5 lines in regular view; full output viewable with `Ctrl+O`).
  5. **Verify session-branch state persistence (`store` / `load`):**
     - Submit a follow-up prompt asking a second `codemode` script to call `load("lastAuthDoc")`.
     - Verify the value saved as a `codemode-store` custom entry on the active session branch is returned intact (and remains branch-isolated if the user later forks or switches branches via `/tree`).
- **Ideal path:**
  - Deferred tools stay out of prompt context until discovered via `tool_search`; Code Mode executes multi-tool JS cleanly inside QuickJS-WASI, renders live nested call icons, persists `store`/`load` across turns on the branch, and delivers the synthesized final answer.
- **Alternate paths:**
  - **Code Mode-only (`settings.json` → `{"codemode": {"mode": "only"}}`):** Strips built-in coding tools from direct model declarations while keeping `codemode` (plus `tool_search` if deferred servers exist) as the model's primary execution interface, with built-in tools callable inside scripts via `tools.read(...)`, etc.
  - **Disabling `autoEnableCodemode` in `mcp.json`:** Setting `"autoEnableCodemode": false` stops `codemode` from auto-activating on startup even when `codemode` servers exist, unless explicitly enabled via `-t codemode`.
  - **Disabling built-in extensions via `typo config`:** Toggling off `builtin:tool-search` suppresses `tool_search`; toggling off `builtin:codemode` suppresses `codemode`; toggling off `builtin:mcp` disables `/mcp` and all MCP loading (and if a third-party JS/TS extension registers `/mcp`, Typo prints a warning and defers `builtin:mcp` to the custom extension).
- **Edge cases:**
  - **`tool_search` validation & misses:** Empty/whitespace `query` fails with `query must not be empty`; non-positive or fractional `limit` (`0`, `1.5`) fails with `limit must be a positive integer`; unmatched query returns `No matching tools found.` with `details.loaded: []`.
  - **QuickJS-WASI sandbox isolation:** Attempting to access `process`, `require`, `fetch`, `hostCall`, or `bridge` inside a script evaluates to `"undefined"`.
  - **Invalid `@options` directive:** Unknown option key, non-object JSON, `timeout_ms: 0`, negative `max_output_tokens`, or `@options` with no following JS body fails validation before spawning Node.js.
  - **Timeout, unsettled promise & `Esc` abort:** Infinite loop exceeding `timeout_ms` kills the worker and reports `Script timed out: Execution timed out after <ms> ms` along with `Tool calls made before the failure (they are not undone): ...`; `await new Promise(() => {})` reports a promise that can never settle; pressing `Esc` aborts active nested calls (`⊘`) and returns `Script aborted: Execution aborted`.
  - **Oversized Code Mode output:** Exceeding `max_output_tokens` (default `10000`) truncates middle tokens with `Warning: truncated output ... …N tokens truncated…`, writes the complete output to a temp file, and appends `[Full output: <path> (read with offset/limit)]` (rendered as `Full output: <path>` in the TUI).
  - **Missing Node.js binary:** If `node` cannot be spawned, Code Mode fails gracefully with `Could not start Node.js for Code Mode: ...` without crashing the Typo session.
- **Walk mode:** Hybrid walk — `typo config` interactive PTY check + interactive fullscreen PTY session (or `--mode json` verification) with mock `deferred` and `codemode` stdio MCP servers and Node.js 24+.
