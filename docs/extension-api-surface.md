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
| Base context | 15 methods, 10 properties; `compact` present | 14/15, all 10 properties | GAP: `compact` |
| Command context | 25 keys | 18 keys | GAP: 7 keys |
| `ctx.sessionManager` | 15/15 methods | 15/15 | MATCH |
| `ctx.modelRegistry` | 29 methods | 29/29 exposed | Named provider authentication compared against Pi |
| `ctx.ui` | 28 keys; same types; sampled values equal | 28/28 | MATCH |
| Tools/commands/settings | active set, command list, settings keys equal | equal | MATCH; `getAllTools()` order differs |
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
  `session_shutdown`;
- `tool_call` input mutation, `tool_result` content/details replacement,
  `message_end` assistant-text replacement, custom message insertion;
- session name/label/custom entry persistence and the saved transcript.

`tool_execution_update`, `project_trust`, `user_bash`, session
switch/fork/tree/compact events, `model_select`, `thinking_level_select`, and
`mcp_servers_change` are implemented in the port and source-mapped, but are
not all fired by this fixture (their separate lanes cover the behavior).

## Differences found

### 1. `ctx.compact()` is missing

Pi exposes `ctx.compact(options?: {customInstructions?, onComplete?, onError?})`
in the base context and command context. Rust neither defines the key nor
provides a replacement; the fixture records `missingMethods: ["compact"]` for
the base context and includes `compact` in the command-context gap.

Impact: an extension cannot ask the runtime to compact from a hook, command,
shortcut, or tool. Pi's call is fire-and-forget and reports completion through
callbacks.

### 2. Seven command-context methods are missing

Pi's command context has 25 keys. Rust has 18. Missing in addition to
`compact`:

- `fork(entryId, options?)`
- `getSystemPromptOptions()`
- `navigateTree(targetId, options?)`
- `newSession(options?)`
- `reload()`
- `switchSession(sessionPath, options?)`

`waitForIdle()` is present in both command contexts. The six command-only
methods and `compact` are not on Pi's event/shortcut/tool contexts either;
the two binaries match there.

Impact: commands can read and mutate the current session, but cannot perform
Pi's session-replacement/tree/reload actions. `fork`/`navigateTree`/session
switching remain available through the CLI/RPC command surface, not through the
extension command API.

### 3. Registry operations and named provider authentication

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
image and classifier requests on both executables. Loopback comparisons cover OpenRouter images, TypeSafe classification and Cloudflare Workers AI classification. Catalog OAuth login and JavaScript transport callbacks remain open. Named-provider authentication through the context model registry has its own comparison above.

### 4. Native provider objects

The registration fixture accepts a provider object in both executables. The registry comparison also registers a native provider, checks its identity and streams a request to a loopback server. Both executables return the same text events, terminal message and registration state after removal.

### 5. `resources_discover` is not emitted

Pi fires one `resources_discover` event during startup:

```json
{"type":"resources_discover","cwd":"…","reason":"startup"}
```

with result shape `{skillPaths?, promptPaths?, themePaths?}`. Rust contains no
`resources_discover` dispatch and the fixture observes zero events (Pi: one).
The handler registration itself is accepted by the host, so an extension does
not fail; it just never runs.

Impact: extensions cannot add skills, prompt templates, or themes by returning
paths from this hook. Resource paths supplied through the normal package and
settings surfaces still work.

### 6. `ui_prompt_start` / `ui_prompt_end` are not emitted

Pi defines both events for the duration of a blocking extension UI prompt:

```ts
{type:"ui_prompt_start" | "ui_prompt_end", reason:"ui_prompt",
 kind:"select"|"confirm"|"input"|"editor"|"custom", title?:string}
```

Rust's source has no dispatch for either event name. `ctx.ui.*` dialogs and
their RPC `extension_ui_request` messages work; only the lifecycle hooks are
absent. This is source-inspected because the fixture does not open a blocking
UI prompt.

Impact: extensions cannot observe or bracket user-facing prompts (for example
to suppress notifications or track attention) through these hooks.

### 7. Built-in `llama.cpp` provider id

Pi's `getRegisteredProviderIds()` includes `llama.cpp`; Rust's does not. The
fixture filters that one id from the ordinary provider-list comparison and
asserts the exact difference separately (`gap.builtin_provider.*`). Built-in
model use itself is outside this fixture's loopback scenario.

### 8. `getAllTools()` ordering

Both return the same 11 tools with the same names, parameter-object type,
exposure, and source. The extension tool is inserted at a different position:

```text
Pi:   read, bash, powershell, edit, write, grep, find, ls, surface_tool, codemode, tool_search
Rust: read, bash, powershell, edit, write, grep, find, ls, codemode, tool_search, surface_tool
```

`getActiveTools()` is returned sorted in both, so active-set comparisons and
tool declarations match. Only the unsorted `getAllTools()` order differs.
Pi places extension tools before the model-only `codemode` and `tool_search`
entries; Rust appends them after. An extension that relies on array index
rather than name would see the difference.

### 9. System-prompt `docs` section / packaging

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
| `input` payload shape | `streamingBehavior` key exists with value `undefined` | Host adds the key when absent |
| `tool_result` payload shape | `usage` key exists with value `undefined` | Host adds the key when absent |
| `before_agent_start.systemPromptOptions` | `customPrompt`/`forceSystemPrompt` present as `undefined`; `appendSystemPrompt`, `contextFiles`, `skills` present with empty defaults | Host normalizes the key shape before dispatch |
| `before_provider_request` payload shape | `openai-completions` payload always has `prompt_cache_key` and `prompt_cache_retention` keys, even when the values are `undefined` | Host adds missing keys before dispatch; `JSON.stringify` still drops them from the wire body |
| Explicit cache retention | `streamSimple({cacheRetention})` controls cache keys, retention, and affinity headers on custom/proxied endpoints | Rust forwards `cacheRetention`, suppresses `prompt_cache_key` and affinity for `none`, and sends `prompt_cache_retention: "24h"` for `long` even without a session |

The event bus was also checked for `clear`; Pi 1.0.0 exposes only `emit` and
`on`, and Rust now matches that (no extra `clear`).

## Remaining work

1. Verify `ctx.compact` and the command-context session actions through C6.
2. Check built-in llama.cpp registration. The package-SDK comparison exercises built-in provider callbacks.
3. Compare discovery and blocking-dialog events through C7.
4. Match `getAllTools()` ordering.
5. Verify the packaged documentation layout against the pinned release.
