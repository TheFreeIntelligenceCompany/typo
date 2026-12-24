# Extension API surface — Pi 1.0.0 vs Rust (B7)

Executable inventory of the pinned extension API: top-level `pi.*` methods,
`ExtensionContext` and command context, session/model/UI surfaces, lifecycle
and turn event payloads, hook mutations and action results, saved-session
entries, registration diagnostics, and the provider request that the hooks
produce.

This lane complements [upstream-compatibility-inventory.md](upstream-compatibility-inventory.md),
[upstream-tui-extension-parity.md](upstream-tui-extension-parity.md), and
[extension-package-sdk-parity.md](extension-package-sdk-parity.md). It replaces
the earlier name-level claim that every extension entry point was present.
The official examples that previously failed at module import are covered
separately in [example-extensions-parity.md](example-extensions-parity.md).

Upstream credit: Pi is by Mario Zechner and the Pi contributors; this is an
independent Rust CLI owned by dennisonbertram (see [README.md](../README.md)).

## Reproduce

```sh
cargo build --locked --offline
python3 tests/reference/extension-api-surface.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
# RESULT: PASS
```

The surface comparison uses the official Pi 1.0.0 binary as its reference. The default run lists the observed differences and fails on unexpected ones. Add `--strict` to require zero differences.

The fixture:

- builds the same extension, loaded with `-e ./ext.ts`, into each binary;
- runs RPC commands and a real prompt against a loopback
  `openai-completions` server (no network/credentials);
- records `Object.keys`, types, values, hook order, mutations, action
  results, RPC events, saved-session entries, and provider requests;
- normalizes temp paths and a few timestamps, then compares Pi to Rust one
  field at a time.

## Surface result

| Area | Pi 1.0.0 | Rust port | Status |
| --- | --- | --- | --- |
| Top-level `pi.*` | 32/32 documented methods; same `typeof` | 32/32 | MATCH |
| `pi.events` | `emit`, `on`; unsubscribe returned; idempotent | same | MATCH |
| Base context | 15 methods, 10 properties; `compact` present | 15/15, all 10 properties | MATCH |
| Command context | 25 keys; all six session actions | 25 keys | MATCH |
| `ctx.sessionManager` | 15/15 methods | 15/15 | MATCH |
| `ctx.modelRegistry` | 29 methods | 29/29 exposed | Named provider authentication compared against Pi |
| `ctx.ui` | 28 keys; same types; sampled values equal | 28/28 | MATCH |
| Tools/commands/settings | active set, command list, settings keys equal | equal | MATCH, including `getAllTools()` order |
| Hook payloads | keys/types/values and mutations compared | equal for fired hooks | MATCH except `systemPrompt` text |
| Registration diagnostics | 40 operations | 40 | Native provider object registration now matches |
| Provider request | loopback Chat Completions body | same messages/tools/cache hints/marker | MATCH |

Hook and action parity exercised in both binaries:

- prompt input transform; `before_agent_start` system-prompt and custom-message
  override; `context` / `context_with_system` transforms;
- `before_provider_request` payload replacement, `before_provider_headers`
  mutation, `after_provider_response`, `provider_stream_event`;
- `agent_start`, `turn_start`, `message_start/update/end`, `tool_call`,
  `tool_execution_start/end`, `tool_result`, `turn_end`,
  `agent_before_settle`, `agent_settled`, `agent_end`, `session_start`,
  `session_shutdown`, `resources_discover`, `ui_prompt_start` /
  `ui_prompt_end`;
- `tool_call` input mutation, `tool_result` content/details replacement,
  `message_end` assistant-text replacement, custom message insertion;
- session name/label/custom entry persistence and the saved transcript;
- startup `resources_discover` paths applied to a prompt template and skill,
  including `getCommands()` and the system prompt. The [terminal theme fixture](../tests/fixtures/theme_resources.py) checks the discovered theme name and path through `ctx.ui.getAllThemes()`;
- UI prompt lifecycle through select, confirm (cancelled), input, editor and
  custom dialogs, including the returned values and event order.

`tool_execution_update`, `project_trust`, `user_bash`, `model_select`,
`thinking_level_select`, and `mcp_servers_change` are implemented in the port
and source-mapped, but are not all fired by this fixture (their separate lanes
cover the behavior).

Session replacement/navigation/compaction has its own fixture:

```sh
python3 tests/reference/extension-session-operations.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
# PASS: 23 session-operation cases match Pi and the Rust port
```

It compares `newSession`, `fork` (`before`/`at`/default), `navigateTree`
(entries, user messages, current leaf, missing entry, label), `switchSession`
(existing and missing files), `reload`, each replacement's `withSession`
context, the before-operation cancellation hooks, the exact stale-context
error, persisted session branches, successful and failed `ctx.compact`
callback/event ordering and result keys, and the successful compaction entry.
The calls return Pi's shapes (`{cancelled}`; `reload()` returns `undefined`),
old command contexts become stale after a successful replacement/reload, and
the new context remains usable inside `withSession`.

## Comparison results

### Registry operations and named provider authentication

Extensions can call `getProvider`, `getRegisteredNativeProvider`, `registerProvider`, `unregisterProvider`, `registerVirtualModel` and `unregisterVirtualModel` through the context registry. The differential checks returned objects, model lookup and removal. The fixture compares:

- `auth` keys and the `apiKey`/`oauth` sub-objects, including `name`,
  `isSubscription`, and callback/result types;
- the API-key login prompt (`{type:"secret", message:"Enter API key"}`) and
  caller-supplied credentials, including `credential.env`;
- `check`/`resolve` for configured, caller-supplied, environment, literal,
  shell-command, and missing credentials;
- `headers` and `authHeader`, including `$ENV`/`${ENV}` templates, `$$`/`$!`
  escapes, per-model headers, and Pi's exact missing-env/shell-command errors;
- status sources: `fallback`, `models_json_command`, `environment`,
  `OAuth`/stored credentials, and `{configured:false}` when unresolved;
- `getProviderAuth`, `getApiKeyForProvider`, and `getApiKeyAndHeaders`,
  including the `API key auth failed for provider …` wrapper;
- OAuth-only providers: no fabricated API-key login, callback adaptation,
  refresh, and `toAuth` header/auth-header merging;
- registration validation messages for missing model/provider `api` and
  `baseUrl`;
- failed re-registration preserving the prior config, merge/reload behavior,
  and named-provider model filtering through `getModels`, `getAvailable`, and
  `getAvailableOfType`.

The separate package-owned static catalog (`builtinProviders`/`builtinModels`
from `pi-ai/providers/all`) is checked by
[package-sdk-surface.py](../tests/reference/package-sdk-surface.py). After the
fixture registers a named provider and virtual model, both operations remain
the 42-provider, 1,532-chat-model (1,604 total) static catalog and contain no
extension-owned provider or model. Extensions can then modify their own
collection and supply provider authentication callbacks.

Built-in catalog callbacks are checked separately by
[package-sdk-provider-callbacks.py](../tests/reference/package-sdk-provider-callbacks.py)
(C13). It compares ordinary, stored, explicit and multi-key auth, provider-
specific Anthropic/Bedrock/Vertex/Cloudflare resolvers, OAuth `toAuth` and
Copilot filtering, login prompts and cancellation, Radius refresh, and
image and classifier requests on both executables. Loopback comparisons cover OpenRouter images, TypeSafe classification and Cloudflare Workers AI classification. Catalog OAuth login is covered separately by [package-sdk-oauth-login.py](../tests/reference/package-sdk-oauth-login.py), which drives the bundled browser, manual-code and device flows through synthetic interaction callbacks and stubbed fetch. Named-provider authentication through the context model registry has its own comparison above.

Chat transport callbacks are compared by
[package-sdk-chat-hooks.py](../tests/reference/package-sdk-chat-hooks.py) through
both the package SDK and the context model registry. The fixture supplies a
custom `fetch`, `onPayload`, `onResponse` and `onProviderStreamEvent` to a
synthetic loopback server, then checks success and HTTP errors, retry counts,
timeout, cancellation before headers/after headers/after the first chunk,
incremental slow streams, callback failures, repeated handles and concurrent
streams. The custom response body stays unlocked during the response hook and
after consumption. The Rust reader requests the next JavaScript chunk on demand.
The fixture also checks custom-fetch response headers and status, native SSE
event names, and HTTP-error callbacks for Anthropic Messages, Codex SSE,
Google Generative AI, Mistral Conversations, pi-messages and OpenAI Responses.
Custom fetch reaches Anthropic, Codex SSE, Mistral, pi-messages and OpenAI
Responses. Upstream SDK-backed Anthropic/OpenAI requests do not call
`onResponse` for rejected HTTP statuses, while direct-fetch Mistral,
pi-messages and Codex SSE do; the fixture checks those distinctions. Google
Generative AI and Google Vertex reject custom fetch with the upstream messages
before `onPayload`; Google's native request still invokes
`onProviderStreamEvent` and, like upstream, does not invoke `onResponse`.

Bedrock and Codex WebSocket keep their own transports. Upstream Bedrock ignores
custom `fetch` (AWS SDK signing/client construction), and Codex custom `fetch`
and `onResponse` apply only to its SSE transport. Bedrock `onResponse` and
`onProviderStreamEvent` are wired through the native EventStream path, including
the source-aligned error-response status/header callback, but this fixture does
not claim an end-to-end loopback comparison for signed Bedrock EventStream
framing. Codex WebSocket receives `onProviderStreamEvent` per native message but
has no custom fetch or `onResponse`; its WebSocket framing/error sequence is
also not exercised here. Those two wire-level callback comparisons remain
pending transport-specific loopback coverage.

### Native provider objects

The registration fixture accepts a provider object in both executables. The registry comparison also registers a native provider, checks its identity and streams a request to a loopback server. Both executables return the same text events, terminal message and registration state after removal.

### Extension resource discovery

Pi and Rust emit `resources_discover` at startup and on reload. Extensions can return skill, prompt-template and theme paths. The comparison checks paths and source information through the public extension API.

### Blocking extension dialogs

The extension comparison exercises `ui_prompt_start` and `ui_prompt_end` through select, confirm, input and editor dialogs, including cancellation and a nested prompt.

### Built-in `llama.cpp` provider id

Pi's `getRegisteredProviderIds()` includes `llama.cpp`; Rust's does not. The
fixture filters that one id from the ordinary provider-list comparison and
asserts the exact difference separately (`gap.builtin_provider.*`). Built-in
model use itself is outside this fixture's loopback scenario.

### Tool registry order

The fixture compares the complete ordered list returned by `pi.getAllTools()`. Extension tools follow the base registry and precede Code Mode and Tool Search. An extension replacing a base tool keeps that tool’s original position.

### System-prompt `docs` section / packaging

`before_agent_start` has the same five keys, `systemPromptOptions` now has the
same 11 keys and types, and the prompt override succeeds in both. The
`systemPrompt` text length differs because Pi's official binary finds its
packaged `README.md`/`docs/`/`examples/` and prints absolute local paths,
while the debug Rust binary next to no packaged files falls back to the pinned
online documentation URL. This changes roughly 1 KB of prompt text and the
length; the fixture asserts only that both are non-empty and that the lengths
differ in this layout.

This is a deployment/layout difference, not an API shape gap. HANDOFF's
packaged-layout comparison with a shared `PI_PACKAGE_DIR` matched Pi after
normalizing the install path; the release archives must retain that layout.
See [package-docs.md](package-docs.md).

## Tool execution context: `ctx.tools` and `ctx.executeTool`

A tool's fifth `execute` argument now carries the documented nested-call API.
The fixture checks, for an extension tool called by the model:

| Behavior | Pi 1.0.0 | Rust |
| --- | --- | --- |
| `ctx.tools` | Live tool objects of the extension host plus declarations of the built-in and MCP tools | Same names; extension tools are live host objects, built-in and MCP tools are declarations (`name`, `label`, `description`, `parameters`) without `execute` |
| `ctx.executeTool(name, args, {signal, onUpdate})` | Runs the call through the tool pipeline; resolves `{toolCall, result, isError}` and never rejects for tool failures | Same outcome shape, validation, hooks, permissions and `tool_execution_start/update/end` events with `parentToolCallId` |
| Call ids | `<caller>/<n>`, counted per caller, shared by calls of nested tools | Same, including a third level (`call_1/1/1`) |
| `onUpdate` / progress | Partial results of the nested call | Same, including MCP progress notifications |
| Cancellation | `options.signal` defaults to the calling tool's signal; a custom aborted signal is reported and cancelling later stops the call | Same |
| Sequential tools | Nested calls of an `executionMode: "sequential"` tool wait for each other, and a call made by a tool that holds that queue runs immediately | Same |
| Transcript | Nested results are not saved; the model-issued result carries `nestedCalls` (`id`, `name`, `status`, `arguments`, `durationMs`, `error`, `argumentsBytes`, `complete`) and the summed `usage` | Same, measured with `message_end` events |

Known limits: `ctx.tools` exposes no `execute` for built-in and MCP tools, so a
tool must call them through `ctx.executeTool`. The port has no session-wide
sequential tool-execution mode, so only `executionMode: "sequential"` tools
serialize nested calls. `ctx.tools` is snapshotted per request, so it does not
reflect an extension that is activated or reloaded while a tool runs.

## Fixes made while comparing

These were differences in the Rust host at the start of the lane and now match
Pi in the fixture:

| Behavior | Pi 1.0.0 | Rust fix |
| --- | --- | --- |
| `pi.on` return value | Returns an idempotent unsubscribe function, including for non-function handlers | Host stores the registration and returns the same idempotent unsubscribe |
| `registerTool` validation | Rejects non-object/array/null/missing `parameters` with `Tool "…" registered by extension "…" must define an object parameter schema.` | Same check and message |
| `registerCommand` validation | Empty/non-string name and missing handler have specific messages | Same checks and messages |
| `registerShortcut` | Does not validate handler at registration | Validation removed |
| Action methods during extension load | `appendEntry`, `setSessionName`, `setLabel`, `sendMessage`, `setThinkingLevel` throw `Extension runtime not initialized…` | `requireRuntime()` guard added; same message |
| `appendEntry` after the handler returned | Works at any time, e.g. from a timer or an unawaited fetch; written to the session file at once | No longer throws `Extension context is no longer active` from a callback of a handler that can write entries (commands, shortcuts, input, tools, and events such as `session_start`, `before_agent_start`, `turn_start`, `message_end`, `agent_end`); callbacks of notification-only events such as `message_start` and tool-execution updates still throw `Session entries are unavailable in this extension callback`. The entry is in the extension's session view at once; the host sends the write, in call order, through the newest running request that can write entries, or else at the start of the next one (Rust parents it to the leaf at that moment). `session_shutdown` is always sent to the host and `/reload-app` sends `flush_entries`, so waiting entries are written to the outgoing session. Each late write carries the session id the extension saw; Rust refuses it in another session, and the refusal is reported as an extension error and removed from the extension's view. An entry left waiting while nothing runs is written to the branch current at that moment. `appendEntry` is also accepted after an abort. `setSessionName` and `setLabel` share the path. A process killed without `session_shutdown` loses waiting entries; a captured `pi` after session replacement or reload still throws the stale-context error |
| `input` payload shape | `streamingBehavior` key exists with value `undefined` | Host adds the key when absent |
| `tool_result` payload shape | `usage` key exists with value `undefined` | Host adds the key when absent |
| `before_agent_start.systemPromptOptions` | `customPrompt`/`forceSystemPrompt` present as `undefined`; `appendSystemPrompt`, `contextFiles`, `skills` present with empty defaults | Host normalizes the key shape before dispatch |
| `before_provider_request` payload shape | `openai-completions` payload always has `prompt_cache_key` and `prompt_cache_retention` keys, even when the values are `undefined` | Host adds missing keys before dispatch; `JSON.stringify` still drops them from the wire body |
| Explicit cache retention | `streamSimple({cacheRetention})` controls cache keys, retention, and affinity headers on custom/proxied endpoints | Rust forwards `cacheRetention`, suppresses `prompt_cache_key` and affinity for `none`, and sends `prompt_cache_retention: "24h"` for `long` even without a session |

The event bus was also checked for `clear`; Pi 1.0.0 exposes only `emit` and
`on`, and Rust now matches that (no extra `clear`).

### Session-operation gaps

The session fixture covers extension-provided summaries and labels. The
package's standalone `SessionManager` export is implemented and differentially
exercised by `tests/reference/session-manager-sdk.py`; the 15-method
`ctx.sessionManager` snapshot is intentionally unchanged. A few corners remain:

- `navigateTree(..., {summarize: true})` without an extension-provided summary
  needs the provider-backed branch summarizer. The port returns the explicit
  `Branch summarization is unavailable for this extension navigation` error;
  extension summaries via `session_before_tree` work.
- `newSession({setup})` runs the callback on the new command context, but the
  host's `sessionManager` exposes the 15 read/label methods compared by the
  surface fixture rather than Pi's full mutation surface, and the port does not
  refresh the finalized context after `setup` appends an entry. Prefer
  `withSession` when appending through `pi.*` methods.
- `parentSession` metadata and the provider/model carry-over across `newSession`
  are not exercised by the fixture.
- `ctx.compact` from a `session_before_tree` handler is unavailable in the RPC
  `ctx.navigateTree` path. That hook is dispatched through the agent lifecycle
  without session actions, so the host reports `Session selection is
  unavailable in this extension callback`. Pi starts the compaction (which
  then reports the small-session error). Command contexts and
  `session_start`, `session_before_switch`, and `session_before_fork` handlers
  support hook compaction.

## SDK module exports

Beyond `pi.*`, the `@earendil-works/pi-coding-agent` replacement module (and
the `@mariozechner` alias, which re-exports it) also exports these helpers and
components that Pi 1.0.0 publishes through `dist/index.js`:

- `parseSkillBlock(text)` parses a `<skill name="…" location="…">…</skill>`
  block (the `/skill:` expansion format) into `{name, location, content,
  userMessage}` and returns `null` for non-matching text.
- `copyToClipboard(text)` copies through `pbcopy` on macOS;
  `termux-clipboard-set`, `wl-copy`, `xclip` or `xsel` on Linux, then
  `powershell.exe` under WSL; and PowerShell `Set-Clipboard`, then `clip.exe`,
  on Windows — text on stdin, 5 s per command, and the first command that
  takes all the text and exits 0 wins. It throws Pi's `Clipboard unavailable…`
  errors when nothing works. The Windows tools are run by absolute path under
  `%SystemRoot%\System32`, so a `clip.exe` in the project directory is never
  run. Extensions cannot emit OSC 52 themselves: the host's stdout is the
  newline-delimited JSON protocol pipe, so SSH/Mosh clipboard is unavailable
  to extension code.
- `UserMessageComponent(text, markdownTheme?, outputPad?)` renders a prompt as
  a user message: Markdown on the `userMessageBg` background in
  `userMessageText`, with one blank row above and below, and no rows for
  blank text. Pi's fourth argument, `markdownTransformers`, is ignored.
- `SkillInvocationMessageComponent(skillBlock, markdownTheme?)` renders a
  parsed skill block on the `customMessageBg` background, collapsed to
  `[skill] name (key to expand)` until `setExpanded(true)`.

Both components are built on typo's `Box` and `Markdown`. Unlike Pi's, they
have no click-to-expand (typo's `pi-tui` module has no `MouseRegion`) and emit
no OSC 133 zone marks.

## Remaining work

2. Check built-in llama.cpp registration. The package-SDK comparison exercises built-in provider callbacks.
5. Verify the packaged documentation layout against the pinned release.
5. Close the provider-backed branch-summary and `setup`/`ctx.sessionManager`
   gaps in the session-operations section above.
6. Route the RPC `navigateTree` `session_before_tree` hook through session
   actions so hook `ctx.compact` matches Pi.
