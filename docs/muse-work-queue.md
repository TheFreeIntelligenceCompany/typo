# Muse work queue for Pi 1.0 parity

Every assignment starts from the integrated main revision named in its batch manifest. Each worker owns one worktree and returns a commit, exact verification commands, results, and remaining gaps. Compare observable behavior with the official Pi 1.0.0 binary and use pinned upstream tests as the case inventory. The coordinator reviews and reconciles worker results. Never claim parity from code inspection alone when an executable comparison is possible.

## Batch A — focused compatibility gaps

| ID | Complete assignment | Acceptance evidence |
|---|---|---|
| A1 | Agent loop and compaction hooks | Compare single/multiple follow-ups, both delayed hook winners, input transformation and interception, hook errors, and cancellation in RPC and JSON. Cover request bodies, acknowledgments, hook order, boundaries, transcript and stderr. |
| A2 | Parallel tools and Code Mode | Cover mixed built-ins, extensions, MCP and nested calls under preparation failure, progress, timeout, abort and transcript publication. Include cross-batch writes through symlinks. |
| A3 | HTTP MCP session recovery | Verify stale single/parallel requests, simultaneous expiry, repeated expiry, anonymous 404, progress routing and bounded retry. Compare handshake counts and both result orders. |
| A4 | RPC, branching and malformed sessions | Map concrete upstream cases, reproduce gaps around branch checkpoints, missing parents, malformed JSONL and busy tree operations, then add reference-backed regressions. |
| A5 | TUI and editor | Run official binary and Rust executable in regular/fullscreen PTYs. Cover editing, history, paste, resize, Unicode width, key decoding, cursor placement and terminal restoration. |
| A6 | Extension and package lifecycle | Compare trust, discovery, install/update/remove, activation order, input and lifecycle hooks, session actions, errors and shutdown with identical fixture packages. |
| A7 | Provider protocol loopbacks | Compare request shape, tool streaming, resume, retry, cancellation and error handling for each advertised HTTP protocol. Keep simulated results separate from live calls. |
| A8 | Windows and migration behavior | Fix and rerun native Windows tests. Cover home lookup, sessions, prompts, credentials, extension acknowledgment, shell, drive/UNC paths and terminal controls. |
| A9 | Distribution and attribution | Build clean per-platform archives with pinned docs/examples and notices. Install into isolated directories and verify prompt lookup, token counts, help, version, hashes and license credit. |
| A10 | Release performance and provenance | On final artifacts and one host, compare Pi and Rust startup, peak memory, large-session resume and complete tool turns with repetitions and artifact hashes. Verify published SHA. |

## Batch B — upstream coverage deep dives

| ID | Complete assignment | Acceptance evidence |
|---|---|---|
| B1 | CLI argument and command behavior | Map upstream argument/help tests to Rust and compare precedence, errors, exit codes, stdin, pipes and environment overrides. |
| B2 | Session storage and migrations | Compare headers, imports, backups, lock/collision behavior, branching, exports and legacy migration on macOS/Linux/Windows fixtures. |
| B3 | Context, token estimates and compaction | Compare projection, token counting, pruning, split-turn recovery and compaction metadata at threshold boundaries using captured provider requests. |
| B4 | Built-in filesystem tools | Compare read/write/edit/list/search/glob output, encoding, errors, permissions, symlink behavior and large-file limits. |
| B5 | Shell execution | Compare command resolution, environment, cwd, stdout/stderr, exit status, timeout, cancellation, shell selection and detached child cleanup. |
| B6 | Tool scheduler stress | Use deterministic barriers to exercise many parallel calls, out-of-order completion, simultaneous errors and cancellation races. Compare event and transcript order. |
| B7 | Extension API surface | Inventory each pinned extension API and compare event payloads, context, mutations, action results and compatibility diagnostics with executable fixtures. |
| B8 | Extension rendering and TUI components | Compare custom tool/message rendering, widgets, themes, visible widths, ANSI colors, scroll and resize with PTY screenshots or captured cells. |
| B9 | MCP stdio transport | Cover startup, JSON-RPC framing, catalog refresh, progress, concurrent requests, server crash/restart, auth and shutdown against fixture servers. |
| B10 | MCP HTTP authentication and resources | Cover OAuth challenge/refresh, resource pagination, templates, read-only retries, session cursors and sign-out with a deterministic HTTP server. |
| B11 | OpenAI-compatible APIs | Deep-compare Chat Completions and Responses payloads, SSE parsing, usage, tool calls, malformed chunks, retries and resume. |
| B12 | Anthropic and Gemini APIs | Deep-compare content blocks, tool schemas, streaming finish reasons, usage accounting, errors and retries with protocol fixtures. |
| B13 | Other provider transports | Cover Vertex, Azure, Bedrock, Mistral, OpenAI Codex SSE/WS and advertised custom providers. Separate fixture evidence from authorized live results. |
| B14 | Credential and OAuth lifecycle | Compare credential migration, precedence, refresh, expiry, deletion, logout and keychain/file fallback without reading or logging real secrets. |
| B15 | Configuration and resource precedence | Compare global/project config, trust, settings merge, env overrides, resource paths and invalid configurations on native platforms. |
| B16 | Bundled resources and prompt assembly | Verify README/docs/examples, skills, themes, prompt templates, context files and selected-tool changes against installed Pi and release artifacts. |
| B17 | RPC event protocol | Assert every command's request ID handling, response count, event ordering, queue behavior, parse errors, EOF and stderr behavior. |
| B18 | Terminal and process signals | Verify Ctrl+C, SIGTERM, resize, paste, shell child termination, raw mode restoration and output flushing under PTY and native Windows console. |
| B19 | Package SDK and public Rust surface | Inventory upstream package/SDK imports and documented entry points. Implement missing supported observable surface or document precise TypeScript-only internals with evidence. |
| B20 | Full upstream test reconciliation | Walk all 520 indexed files and every test case. Link each case to a Rust assertion, official executable differential, or justified TS-only reason. Produce an auditable list of unverified cases. |

Workers should coordinate by reading this queue and the current handoff before editing. The coordinator launches independent batches in separate tmux sessions/worktrees, checks that each run is live, then reconciles and runs the integrated gates. Do not start another batch when it would duplicate an active assignment.

## Follow-up assignments from host verification

| ID | Complete assignment | Acceptance evidence |
|---|---|---|
| C1 | RPC and session case reconciliation | Read pinned assertions for branching, malformed session history and RPC input queues. Link each verified case to specific Rust assertions, run them and regenerate the reviewed index. |
| C2 | Native Windows interactive console | Exercise both CLIs on a Windows x64 pseudoconsole. Capture typing, Ctrl+C, paste, resize, exit and mode restoration. Provide a runnable native workflow and identify which observations require a physical console. |
| C3 | Concurrent compaction follow-up ordering | At 2f360a4 the host comparison observed the second extension follow-up winning in Rust where Pi ran the first. Reproduce all 13 scenarios in tests/reference/agent-loop-followups.py and delayed single follow-ups in tests/reference/preprompt-compaction-followup.py. Distinguish upstream scheduling variability from real differences using hooks and explicit barriers. Fix RPC and JSON preflight so all hooks, acknowledgments, settlements and transcript requests follow the observed ordering. Run both drivers and the regression suite. Host traces are in /tmp/pi-compaction-lane-reconciliation.log. |
| C4 | First prompt during slow MCP discovery | Delay MCP initialization beyond Pi's ten-second default startup wait. Observe the first provider catalog, prompt completion, later tool availability and recovery without replaying mutating calls. Implement and compare the bounded startup wait in Rust if it diverges. Preserve the seven established MCP lifecycle and five HTTP session-recovery comparisons. Coordinate with B9 and B10 before merging. |
| C5 | Extension model registry and native providers | Compare the six missing model registry methods named in docs/extension-api-surface.md against pinned Pi. Implement their observable results, support registration of a native provider object, and compare a loopback streaming model call, removal and errors. |
| C6 | Extension context session operations | Implement ctx.compact and the six missing command-context methods recorded in docs/extension-api-surface.md. Compare caller-visible return values, lifecycle ordering, errors and persisted session state during fork, navigation, new session, reload and switching. Coordinate compaction hooks with C3. |
| C7 | Remaining extension discovery and UI events | Compare startup resources_discover and extension ui_prompt_start/ui_prompt_end against official Pi. Cover discovery results used by a prompt, cancellation and failed UI interactions. Verify event order, payload and persistence in applicable modes. |

| ID | Assignment | Acceptance criteria |
| --- | --- | --- |
| C8 | Named provider authentication through the extension registry | Run the extended named-provider comparison in tests/reference/extension-api-surface.py. Pi supplies an apiKey auth object where Rust returns an empty object. Compare login prompts, side-effect-free availability checks, caller-supplied credentials, environment and header interpolation, checked errors, and OAuth-only provider behavior using synthetic local values. Cover named-provider model filtering and preservation across reload and failed registration. Resolve observed gaps and rerun the full extension probe. |
| C9 | Extension package built-in provider and model catalogs | Implement the extension-visible builtinProviders() and builtinModels() operations which currently throw. Inspect their pinned upstream exports, ownership, identity, filtering and static catalog behavior. Compare both official and Rust executables after registering a custom provider and virtual model. Use offline synthetic data and verify package-sdk-surface.py and extension-api-surface.py. Coordinate changes to the generated virtual modules separately from C8's runtime provider authentication. |
| C10 | Chat Completions cache hints on custom providers | Reproduce the provider_transport difference in tests/reference/extension-api-surface.py. Inspect the Pi 1.0.0 OpenAI Completions cache key/retention and compatibility logic for built-in, custom, proxied and disabled endpoints. Compare exact request fields across model compat overrides, cache-retention modes and session IDs over loopback. Fix demonstrated wire differences and rerun the extension and direct-provider probes. Keep changes independent of C8, which owns registry API authentication. |
| C11 | Default editor width, padding and cursor rendering | Reproduce the 80-column flag wrap mismatch in regular and fullscreen mode with tests/reference/tui-editor-parity.py. In the pinned editor check editorPaddingX, borders, cursor-cell reservation, visual row navigation and resize. Rust currently reserves three columns for the built-in prompt and prefixes each row. Compare actual terminal cells at several widths and nonzero padding, update the built-in editor layout and its callers, and validate existing PTY fixtures. B8 handles extension renderers and custom components. |
| C12 | Remaining CLI argument parser assertions | Compare the 55 remaining literal cases in pinned args.test.ts with the actual Rust parser tests. Run the official tests, reproduce gaps through the public CLI where observable, and fix parser behavior as needed. Commit concrete regression assertions and a title-to-assertion mapping in a dedicated handoff. Leave the central reconciliation index to the coordinator. |
| C13 | Built-in provider callbacks in SDK collections | The package SDK now uses Pi's real mutable Models collection. Complete its provider callbacks in src/extensions/builtin-catalog.mjs, including ordinary environment, stored, explicit and multi-key auth, OAuth and provider-specific credentials, Copilot model filtering, Radius refresh and image/classifier operations. Reuse pinned helpers and existing native transports where possible. Use synthetic stores, fake environment readers and loopback endpoints. Compare callback results, errors and cancellation on both executables, document any unverified paths and commit the changes. C8 owns the separate ctx.modelRegistry facade. |
