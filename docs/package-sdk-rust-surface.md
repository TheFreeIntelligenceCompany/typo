# Package SDK and public Rust surface — Pi 1.0.0 (assignment 19)

Independent Rust port of Pi 1.0.0. Upstream credit: Mario Zechner and the Pi
contributors; reference tag `v1.0.0`. Base for this note:
`9a08692` (`Record release benchmark samples from integrated macOS arm64 CLI`).

This assignment inventories the package/SDK entry points Pi documents and
imports, implements the extension-visible module surface that has a concrete
observable equivalent, and records the parts that remain TypeScript-only.
Comparison was made against the official macOS arm64 binary
`/tmp/pi-v100-darwin-reference/pi/pi`, not against source inspection alone.

## Package export maps (upstream 1.0.0)

| Package | Public exports | Extension host? |
| --- | --- | --- |
| `@earendil-works/pi-coding-agent` | `.`, `./rpc-entry`, `./client`, `./experimental/plugin` | Only `.` is a virtual module; the other subpaths are not supplied to extensions |
| `@earendil-works/pi-agent-core` | `.`, `./package.json` | `.` resolves to an empty module (types only at runtime) |
| `@earendil-works/pi-ai` | `.`, `./models`, `./compat`, `./providers/*`, `./api/*`, `./utils/*`, `./oauth`, `./bedrock-provider`, `./bun-oauth` | Root is the compat module; `./compat`, `./oauth`, and `./providers/all` are virtual; other subpaths are unavailable |
| `@earendil-works/pi-tui` | `main`/`types` only (no `exports` map) | Root only |
| `@earendil-works/chord`, `pi-client`, `pi-codemode`, `pi-durable`, `pi-evals`, `pi-mcp`, `pi-protocol`, `pi-server`, `pi-telemetry` | Internal workspace packages | Not extension virtual modules |

Pi's extension loader defines the supported set in
`packages/coding-agent/src/core/extensions/virtual-modules.ts`. The import
inventory below separates that set from internal workspace imports.

### Extension-facing import inventory

Counts are unique files containing a static/dynamic import or `require` of the
module; code fences in Markdown are included. Files under the pinned
`packages/coding-agent/examples/` and `docs/` (`.ts`, `.tsx`, `.js`, `.mjs`,
`.md`) contain:

| Module | Files importing it |
| --- | ---: |
| `@earendil-works/pi-coding-agent` | 102 |
| `@earendil-works/pi-tui` | 27 |
| `@earendil-works/pi-ai` | 16 |
| `@earendil-works/pi-agent-core` | 3 (type-only) |
| `@earendil-works/pi-ai/compat` | 3 |
| `@earendil-works/pi-coding-agent/experimental/plugin` | 1 |

Across all pinned package `src/` trees the largest in-repo imports are
`pi-ai` (89 files), `pi-tui` (87), `chord` (73), `pi-agent-core` (41),
`chord/context` (25), `pi-protocol` (18), `pi-durable` (17),
`pi-ai/compat` (14), and `chord/delta` (12). Those internal packages are not
part of the extension-author surface. `pi-ai/models`, `pi-ai/providers/faux`,
`pi-ai/providers/*`, `pi-ai/api/*`, and `pi-ai/utils/*` appear mainly in
tests/examples or Pi's own source; they are not in `VIRTUAL_MODULES`.

## Documented SDK entry points and their observable equivalents

`packages/coding-agent/docs/sdk.md` documents an **in-process TypeScript**
API: `createAgentSession()`, `AgentSession`, `SessionManager`,
`AgentSessionRuntime`, `DefaultResourceLoader`, model/settings/resource
objects, `session.prompt()`, `session.subscribe()`, `getLastAssistantText()`,
`messages`, `model`, `thinkingLevel`, `systemPrompt`,
`getActiveToolNames()`, and `dispose()`.

Pi explicitly distinguishes this from its process-boundary interfaces in
`docs/cli-integration.md`. The Rust port therefore does not expose a fake
Rust or JavaScript SDK object graph. It exposes the same observable
operation through its CLI and RPC modes:

| TypeScript SDK operation | Rust port equivalent |
| --- | --- |
| `createAgentSession()` | Start `pi-port` in print/JSON/RPC mode with the same cwd, settings, resources, and credentials |
| `session.prompt(text)` | Positional prompt, JSON-mode prompt, or RPC `prompt` |
| `session.subscribe(event => …)` | JSON event stream or RPC events (`message_update`, `agent_end`, `agent_settled`, …) |
| `getLastAssistantText()` / `session.messages` | Print-mode result, JSON events, or RPC `get_messages` |
| `SessionManager` open/continue/fork/import | `--session`, `--continue`, `--fork`, `--import`, and the corresponding RPC commands |
| `session.abort()` / idle waiting | RPC `abort` / `wait_for_idle`; process signals in interactive modes |
| Model, thinking, tool, and prompt overrides | CLI flags, `settings.json`, project resource discovery, and RPC state commands |
| `session.dispose()` | Process exit or RPC session teardown |

This is the same CLI/RPC boundary Pi documents for non-TypeScript hosts, so
the absence of a crate-level `AgentSession` is a language/runtime boundary,
not a missing observable agent feature. The TS class names, constructor
options, and object identity remain unavailable by construction.

### Rust public items are not the SDK

`src/lib.rs` publicly exposes only the CLI argument/parser surface:
`Args`, `DiagnosticIndex`, `parse_args`, `normalize_session_name`,
`ecmascript_whitespace`, and the `Args` diagnostics/interactive helpers.
These exist so the binary and integration tests share one parser. They are
not a stable upstream-compatible Rust SDK and do not model Pi's
`AgentSession`. The crate-level rustdoc now states this explicitly.

## Implemented extension-host virtual modules

`src/extensions/host.cjs` supplies the supportable subset of Pi's
`VIRTUAL_MODULES`. Both current `@earendil-works/*` and legacy
`@mariozechner/*` names resolve wherever Pi still supplies them.

| Virtual module | Rust host behavior |
| --- | --- |
| `typebox`, `@sinclair/typebox` | Vendored TypeBox root (`Type`, schemas, etc.) |
| `typebox/compile`, `@sinclair/typebox/compile` | `Compile`, `Validator`, `Code`, default export |
| `typebox/value`, `@sinclair/typebox/value` | `Value` namespace, named value helpers, default export |
| `@earendil-works/pi-agent-core`, `@mariozechner/pi-agent-core` | Empty runtime module; imports resolve, runtime classes remain TS-only |
| `@earendil-works/pi-tui`, `@mariozechner/pi-tui` | Rust-backed render-component module (`Text`, `Container`, `Box`, `Spacer`, `SelectList`, `Editor`, `visibleWidth`, `truncateToWidth`, `CURSOR_MARKER`, …) |
| `@earendil-works/pi-coding-agent` | `Theme`, `theme`, `CustomEditor`, `CONFIG_DIR_NAME`, `getAgentDir`, `DynamicBorder`, key-hint helpers, tool-definition/event helpers |
| `@mariozechner/pi-coding-agent` | Re-exports the `@earendil-works` module |
| `@earendil-works/pi-ai`, `./compat` and legacy aliases | Pi's compat surface: TypeBox re-export, transcript/validation helpers, `StringEnum`, API-provider registry, streaming/completion helpers, built-in API factories, catalog getters |
| `@earendil-works/pi-ai/oauth`, legacy alias | Empty module (Pi's OAuth entry is type-only at runtime) |
| `@earendil-works/pi-ai/providers/all`, legacy alias | Static catalog reads backed by the Rust registry snapshot |

The host only intercepts these names for imports originating from an
extension module; ordinary imports elsewhere continue through Node's normal
resolver.

### TypeBox `compile` and value entry points

`typebox/compile` uses the host's embedded `request.toolValidation` build and
an adapted TypeBox 1.3.27 `Code` generator (MIT). `Code(schema)` returns the
same `{ Code, External }` structure and text as Pi for the differential
fixture. The generated value module re-exports `Value` plus the named helpers
`Assert`, `Check`, `Clean`, `Clone`, `Convert`, `Create`, `Decode`, `Default`,
`Diff`, `Encode`, `Equal`, `Errors`, `HasCodec`, `Hash`, `Parse`, `Patch`,
`Pointer`, and `Repair` through aliases that avoid collisions inside the
vendored validation bundle.

### `pi-ai` compat registry and catalog

The compat module implements `registerApiProvider`, `getApiProvider`,
`getApiProviders`, `unregisterApiProviders`, `resetApiProviders`,
`registerBuiltInApiProviders`, `stream`, `streamSimple`, `complete`, and
`completeSimple`. Registered extension providers execute in JavaScript and
receive normalized model context. The ten built-in API factories
(`anthropicMessagesApi`, `openAICompletionsApi`, `openAIResponsesApi`,
`openAICodexResponsesApi`, `azureOpenAIResponsesApi`,
`googleGenerativeAIApi`, `googleVertexApi`, `mistralConversationsApi`,
`bedrockConverseStreamApi`, `piMessagesApi`) and the legacy
`streamAnthropic`/`streamSimpleAnthropic`-style aliases delegate to the Rust
provider stream through the host bridge.

`pi-ai/providers/all` exposes `getBuiltinModel`, `getBuiltinImageModel`,
`getBuiltinClassifierModel`, `getBuiltinProviders`, `getBuiltinModels`,
`getBuiltinImageModels`, `getBuiltinClassifierModels`, and
`getAllBuiltinModels`. The list is a static built-in provider list (sorted,
excluding dynamically registered providers); model reads come from the live
Rust catalog snapshot. `getBuiltinModelDataGeneratedAt()` returns the official
Pi binary's value, `1790880788962`. `builtinProviders()` and `builtinModels()`
throw a documented unsupported error because their generated data bundle is
not shipped; callers can use the getters or `ctx.modelRegistry`.

## Verification

Executable differential added at
[tests/reference/package-sdk-surface.py](../tests/reference/package-sdk-surface.py).
It imports every supported alias/subpath, exercises TypeBox
compile/value/`Code`, `StringEnum`, `uuidv7`, catalog reads, custom-provider
streaming, built-in factory presence, legacy aliases, TUI/coding helpers,
empty OAuth exports, RPC command discovery, and loads the real GitLab Duo
custom-provider example with `--list-models`. No network or credentials are
used.

```sh
cargo build --locked --offline
python3 tests/reference/package-sdk-surface.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
# RESULT: PASS
```

The fixture confirms, by value, rather than by symbol presence alone:

- TypeBox `Code` output and `External` object are exactly equal to Pi.
- `Compile` / `Value.Check` accept valid and reject invalid fixture data.
- The custom compat API returns `fixture-ok`, sees normalized
  `["system","user"]` roles, and unregisters by `sourceId`.
- All ten built-in API factory names and legacy stream aliases exist.
- `getBuiltinProviders()` is exactly equal to Pi's list (42 providers), and
  `getBuiltinModels("anthropic")` has the same ordered model IDs.
- `getBuiltinModelDataGeneratedAt()` is `1790880788962`.
- The Pi examples' TUI and coding-agent helper imports resolve.
- OAuth modules have the same empty runtime key set as Pi.
- The real GitLab Duo example loads without a module-resolution failure.

Focused checks run in this worktree (macOS arm64, Rust 1.92):

| Command | Result |
| --- | --- |
| `node --check src/extensions/host.cjs` | ok |
| `cargo build --locked --offline` | ok |
| `cargo check --locked --offline` | ok |
| `python3 tests/reference/package-sdk-surface.py <official-pi> target/debug/pi-port` | **PASS** |
| `cargo test --locked --offline --test resources` | 67 passed |
| `cargo test --locked --offline --test packages` | 9 passed |

## Remaining gaps (explicitly TypeScript-only or partial)

- **`createAgentSession` / `AgentSession` / managers/runtime classes**: no Rust
  or JavaScript object graph. Use CLI or RPC; the TS class identity,
  constructor options, and in-process callback subscriptions remain TS-only.
- **`@earendil-works/pi-agent-core` runtime**: imports resolve, but `Agent`,
  agent-loop classes, and their event types are not implemented at runtime.
  Only type-only imports erase safely.
- **Broader `pi-ai` runtime**: root/`compat` provide the registry, core
  transcript/validation helpers, built-in stream factories, and catalog
  getters. Pi's auth, image, faux, environment, and model-runtime registries
  are not complete. `pi-ai/models`, `./api/*`, `./utils/*`,
  `./bedrock-provider`, and `./bun-oauth` are not extension virtual modules
  in Pi either, so extensions cannot rely on them here.
- **`providers/all` generated data**: `builtinProviders()` / `builtinModels()`
  throw; the getter list excludes dynamic providers, while model contents are
  the live Rust catalog (a superset for providers extended at runtime).
- **TUI rendering**: module and argument behavior are present, but exact cell
  painting is outside this assignment. Known differences remain in
  `Text.render()` padding, ANSI-aware `truncateToWidth()`, and an extra Rust
  `CustomEditor` runtime export. The fixture deliberately asserts only module
  presence/argument behavior; PTY rendering remains covered by
  `tests/terminal.rs`.
- **`pi-coding-agent` runtime exports**: the virtual module supplies the
  helpers used by extensions in examples/docs, not Pi's full package root
  (session factories, resource loaders, built-in tool classes, MCP/codemode
  factories). Those package APIs overlap the TS SDK gap above.

## Attribution

Pi 1.0.0 is MIT-licensed work by Mario Zechner and the Pi contributors. The
TypeBox compatibility code is adapted from TypeBox 1.3.27 (MIT). The Rust port
is an independent implementation and is not affiliated with or endorsed by the
upstream project.
