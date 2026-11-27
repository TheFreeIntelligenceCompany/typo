# Muse work queue for Pi 1.0 parity

Every assignment starts from the integrated main revision named in its batch manifest. Each worker owns one worktree and returns a commit, exact verification commands, results, and remaining gaps. Compare observable behavior with the official Pi 1.0.0 binary and use pinned upstream tests as the case inventory. The coordinator reviews and reconciles worker results. Never claim parity from code inspection alone when an executable comparison is possible.

## Whole-suite verification

The current queue assigns one pinned upstream test file to one worker. Generate the complete queue from the checkout and the assertion ledger:

```sh
python3 scripts/upstream-suite-queue.py --upstream /path/to/pi-1.0.0
```

The inventory contains 519 suites. Its stable assignment IDs survive a dispatcher restart. Suites with remaining literal titles are prioritized after the pilot suites. Suites whose literal titles have all been reviewed still need a generated-case check.

Each worker runs the upstream suite, then reuses the original assertions on the Rust implementation or replays their inputs and expected outputs in a batched test. Return the exact suite and revision, all literal and generated case identities and source locations, per-case verdict and evidence, commands and elapsed time. Distinguish verified behavior, divergence, TypeScript-only assertions, and blocked cases. Record skips and preserve failing comparisons. For the automatic queue, save the case report under `tests/reference/upstream-suites/<assignment-id>.json` on the worker branch. The coordinator reruns the comparison and merges the evidence before updating the reviewed count.

For synchronous functions with JSON-safe inputs and outputs in `node:test` suites, reuse `tests/reference/run-node-suite.mjs`. It runs the original test file with Pi, submits all observed calls to a Rust adapter once, then runs the same original assertions with Pi's target module replaced entirely by the Rust results. The runner batches additional Rust calls if an intermediate value differs from Pi. A skipped test, unsupported operation, empty case, missing result, or failing assertion fails the run. For example, using the built pinned checkout:

```sh
node tests/reference/run-node-suite.mjs "$PI_UPSTREAM/packages/tui/test/visible-width.test.ts" \
  ../src/utils.ts visibleWidth -- cargo test --locked --bin pi-port \
  width::tests::upstream_suite_adapter -- --ignored --exact
```

For suites that use this adapter, generate the candidate report directly
from the original test registrations. This command records the exact title
and source line for each passing test. It lists generated registrations
separately and leaves any unmatched literal pending.

```sh
python3 tests/reference/record-node-suite.py --upstream "$PI_UPSTREAM" \
  --suite packages/tui/test/visible-width.test.ts --module ../src/utils.ts \
  --exports visibleWidth --test width::tests::upstream_suite_adapter \
  --evidence src/width.rs::upstream_suite_adapter \
  --output tests/reference/upstream-suites/Sfc695046b8.json
```

For Vitest suites with mapped Rust regressions, use
`tests/reference/compare-vitest-rust.py`. It runs the original suite once,
runs the Rust test module once, and checks both results for every reviewed
title. The OpenAI Chat Completions tool-choice report demonstrates the
argument format. Where the suite contains duplicate titles, include the
fully qualified Vitest name in the case record.

A worker can run its own report before reconciliation by passing
`--candidate ASSIGNMENT_ID` to the bulk runner in its worktree. Supply
`argv` as an array of arguments. The runner substitutes `{upstream}`,
`{suite}`, `{pi}`, `{rust}`, `{rust_tests}`, and `{python}` where needed.
A candidate run records its case count separately from the reviewed ledger.

Ten local worker slots are shared with the outstanding compatibility fixes. The dispatcher starts the next suite when a slot becomes available. Its workspace manifest and log are `upstream-suites.jsonl` and `whole-suite-dispatch.log` next to the worker worktrees.

A second tmux session runs `scripts/verify-suite-queue.py --queue QUEUE_DIR
--upstream BUILT_PI_CHECKOUT --pi PI_BINARY`. It watches completion markers,
builds and tests each candidate in its own worktree with a dedicated shared
Cargo target, and records results in `verification/ID/COMMIT/result.json`.
The coordinator can review a passing candidate, a failed comparison, or an
incomplete handoff from that directory. Only reviewed evidence enters the
ledger.

Each suite owns a JSON report under `tests/reference/upstream-suites/`. Use
`D1.json` as the format example. Give each literal its pinned line, exact
title, and verdict. Verified cases cite a repository path and optional
`::symbol`. Divergent, blocked, and TS-only cases include a reason. Record
generated cases separately from the literal inventory. After rerunning the
checks and inspecting their assertions, the coordinator adds the report ID to
`reviewed.txt` and regenerates the ledger. The generator rejects incomplete
literal coverage, unknown lines and missing evidence paths.

To rerun all approved suite reports, supply the built upstream checkout and
the official Pi executable. The command builds each Rust binary once, runs
suite commands concurrently, and writes a log per suite and a summary with
setup time, wall time, and the number of verified literal cases. A failed
suite exits nonzero and contributes zero to the rerun total.

```sh
python3 tests/reference/run-reviewed-suites.py --upstream "$PI_UPSTREAM" \
  --pi "$PI_EXECUTABLE" --jobs 4 --output /tmp/pi-suite-results
```

The first four reports reran 70 reviewed literal cases in 20.8 seconds on
a warm local build at Rust revision `a054b61`. That includes 14 fuzzy
matching, four terminal-width, five flag-width, and 47 model-resolution
cases. The resolver suite has four additional pending titles. This timing
measures repeat comparisons. Time spent investigating failures, writing
adapters, and reviewing evidence is measured separately from reruns.

The file mutation comparison covers all seven upstream queue cases, including
cancellation during an edit or write. The Rust fixture suspends the actual
writer at the same point as the upstream asynchronous write fixture. The
separate `tests/reference/mutation-queue-ordering.py` comparison exercises
nine CLI scenarios, including aliases, nested calls, blocked hooks and
cancellation during preparation and execution.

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
| C14 | Fullscreen transcript viewport, scrollbar and scroll indicators | The fast cell comparison now catches the temporary right-edge scrollbar in official Pi during transcript replay. Rust omits it. Run tests/reference/extension-render-parity.py in its entirety, retain the visible marker assertions, and add checks for the scrollbar before and after its one-second hide timer. Compare automatic, always and never policies, scroll track/thumb, editor/footer space, short and overflowing transcripts, page keys, follow position and resize. Fix the core viewport and verify replay as well as viewport.py. Coordinate the editor box boundary with C11. |
| C15 | Skills discovery and invocation parity | Reconcile pinned skills.test.ts and related skill/resource path cases. Exercise user, project and explicit paths, root-versus-nested precedence, collisions, ignored files, slash-command invocation, generated prompt sections and model-invocation controls through official and Rust binaries. Implement observed differences, with per-case assertions, including malformed SKILL.md diagnostics and their order. The coordinator is integrating shared frontmatter parsing and prompt-template diagnostics separately. |
| C16 | Parallel tool scheduling across batches and file aliases | Audit the remaining scheduler cases using the pinned upstream and the existing parallel-tool, scheduler-stress, and abort-preparation comparisons. Reproduce overlaps between built-in, extension, MCP and nested Code Mode tools across request batches. Exercise writes/edits to the same file under relative, absolute and symlink spellings, failure and cancellation during preparation and execution, and hook/progress/transcript order. Use controlled barriers, fix verified differences, and record precisely which cases remain dependent on upstream timing. |
| C17 | Working directories and reported paths in extension contexts | Use /tmp/pi-r11-session-paths.py and /tmp/pi-r11-transitions.py plus their logs. Compare process.cwd(), ctx.cwd, getCwd/getSessionDir/getSessionFile, pi.exec and RPC get_state in startup, commands, hooks, clone/fork and resume. Correct the demonstrated mismatches for relative directories, explicit file with a directory override, memory and cross-project sessions in RPC, JSON and TUI. Preserve physical file resolution and relative paths exactly as Pi reports them. Add a portable repeatable public CLI comparison. Reassess duplicate session_start observations separately with distinct extension identities. |
| C18 | Session labels, entry projection and branch persistence | Compare all nine pinned session-manager/labels.test.ts cases and save-entry.test.ts through extension and RPC APIs. Cover setting, clearing, timestamps, missing targets, ordering, reparenting on fork and pruning labels off the branch, including immediate reads and after reopening. Fix reproducible gaps and run pinned suites and the executable differential. Record per-title evidence in a dedicated handoff. |
| C19 | Package SDK interactive OAuth login | Complete the built-in provider auth.oauth.login callback for Pi packages and extensions. Start from the C13 provider callbacks and the pinned auth/oauth tests. Compare the official provider interaction methods, prompts, browser/device flow callbacks, return and error shapes, stored credentials and cancellation. Use synthetic interaction functions, fake clocks where appropriate and loopback servers. Reuse the existing native login logic where compatible. Keep interactive browser login through the CLI working. |
| C20 | Package SDK media transport hooks and retries | Starting from the integrated successful image and classifier callback tests, compare JavaScript fetch overrides, before-send payload rewrites, response headers/status, retries and aborts before/during requests against the pinned SDK in a real extension. Cover custom authorization, header deletion, parallel operations and callback exceptions for OpenRouter images, System One, Cloudflare and llama.cpp where supported. Preserve Code Mode catalog isolation. |
| D1 | Batch comparison of fuzzy matching and ranking | Run pinned packages/tui/test/fuzzy.test.ts, both match and filter groups. Capture each original assertion with its actual inputs and its full title. Drive production Rust scoring and filtering through a test-only adapter or replay fixtures in one process. Include case-folding, exact scores where asserted, returned items and ordering, custom text extraction and slash-separated queries. Fix demonstrated mismatches in the production caller. Report per-title coverage, elapsed time including setup and any unresolved cases. |
| D2 | Batch verification of model resolution | Run all of packages/coding-agent/test/model-resolver.test.ts with its pinned model and alias fixtures. Compare exact selectors, thinking levels, patterns, ambiguous matches and errors through the production Rust model resolver. Use a test-only adapter or one data-driven runner for all applicable cases. Keep provider transports and credentials outside this assignment. Record per-title evidence, exceptions, setup time and completed cases per hour. |
| D3 | Batch comparison of Markdown rendering | Run pinned packages/tui/test/markdown.test.ts using the built upstream checkout. Reuse the upstream inputs and assertions across Markdown parsing, tables and rendering. Compare the production Rust renderer with the same widths, Unicode, theme, visible cells and ANSI attributes the cases assert. Separate callback and xterm-only cases when evidence is incomplete. Use one batched test runner, fix mismatches, report per-title results and elapsed time including setup. Work in Markdown modules, coordinating independent status with the editor viewport assignments. |
