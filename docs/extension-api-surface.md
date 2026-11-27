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

Last run in this lane used
`CARGO_TARGET_DIR=/tmp/pi-b7-target ... cargo build --locked --offline` and
`/tmp/pi-b7-target/debug/pi-port`; macOS, rustc 1.92, official Pi `1.0.0`.

`PASS` means every parity assertion matched **and every known gap below still
has the recorded shape**. Closing a gap makes the fixture fail until this
document and the fixture's expected values are updated; a gap cannot silently
disappear.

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
| `ctx.modelRegistry` | 29 methods | 23/29 | GAP: 6 methods |
| `ctx.ui` | 28 keys; same types; sampled values equal | 28/28 | MATCH |
| Tools/commands/settings | active set, command list, settings keys equal | equal | MATCH; `getAllTools()` order differs |
| Hook payloads | keys/types/values and mutations compared | equal for fired hooks | MATCH except `systemPrompt` text |
| Registration diagnostics | 40 operations | 40; 39 exact | GAP: native provider object |
| Provider request | loopback Chat Completions body | same messages/tools/marker | GAP: two cache-hint keys |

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

### 3. Six `ctx.modelRegistry` methods are missing

Pi's `ModelRegistry` has 29 public methods. Rust implements 23. Missing:

- `getProvider(provider)`
- `getRegisteredNativeProvider(provider)`
- `registerProvider(provider | name, config?)`
- `unregisterProvider(name)`
- `registerVirtualModel(definition)`
- `unregisterVirtualModel(provider, id)`

The top-level `pi.registerProvider` / `pi.unregisterProvider` /
`pi.registerVirtualModel` / `pi.unregisterVirtualModel` methods exist and are
registration-tested by the fixture. The gap is the registry-object face of
the same operations, plus native-provider lookup.

Impact: an extension that receives `ctx.modelRegistry` cannot use Pi's
registry-scoped registration/virtual-model API or inspect a native provider
object. Model lookup through `find`, `findOfType`, `getModelOfType`,
`getModelsOfType`, `getAll`, `getAvailable`, `getAvailableOfType`, auth
status/display, refresh, stream/complete/classify/image generation,
`getRegisteredProviderConfig`, and `getRegisteredProviderIds` is present.

### 4. Native provider objects are rejected

Pi accepts both forms of `pi.registerProvider`:

```ts
pi.registerProvider("name", config); // name + config
pi.registerProvider(providerObject); // native Provider API
```

Rust accepts the first and throws for the second:

```text
Expected registerProvider(name, config) with a native provider API
```

The fixture asserts `provider-object` succeeds in Pi and fails in Rust.
String-name registration, empty config, unregister, refresh callbacks, and
the `provider-no-config` error text match.

Impact: extensions that ship an in-process native `Provider` implementation
cannot load on Rust. Extensions that register provider config/models by name
work.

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

### 9. Provider transport cache hints

The loopback Chat Completions request differs by two top-level keys:

- Pi: `prompt_cache_key`, `prompt_cache_retention`
- Rust: neither

This is a provider-transport policy difference, not an extension-hook
mutation: both binaries apply the `before_provider_request` marker and send
the same messages, tools, headers, and stream shape. Rust emits cache hints
only for cache-capable endpoints. The fixture excludes these keys from the
ordinary payload comparison and asserts their exact presence/absence in
`gap.provider_transport.*`.

### 10. System-prompt `docs` section / packaging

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

The event bus was also checked for `clear`; Pi 1.0.0 exposes only `emit` and
`on`, and Rust now matches that (no extra `clear`).

## Remaining work

1. Implement or explicitly waive `ctx.compact`.
2. Decide whether command-context session actions and the six registry methods
   are in scope for the Rust extension API.
3. Native provider object support (`registerProvider(providerObject)`).
4. Emit `resources_discover` and apply returned skill/prompt/theme paths.
5. Emit `ui_prompt_start`/`ui_prompt_end` around blocking dialogs.
6. Normalize `getAllTools()` ordering if index order is intended to be stable.
7. Keep provider cache hints and packaged-docs layout under their own lanes;
   do not hide them in the extension fixture.
