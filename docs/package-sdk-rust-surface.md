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
| `@earendil-works/pi-agent-core` | `.`, `./package.json` | `.` exports the Agent class, loop functions, tool-call helper and stream helpers |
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
| `@earendil-works/pi-agent-core`, `@mariozechner/pi-agent-core` | Agent, agentLoop, agentLoopContinue, runAgentLoop, runAgentLoopContinue, runToolCall, setDefaultStreamFn and streamProxy |
| `@earendil-works/pi-tui`, `@mariozechner/pi-tui` | Rust-backed render-component module (`Text`, `Container`, `Box`, `Spacer`, `SelectList`, `Editor`, `visibleWidth`, `truncateToWidth`, `CURSOR_MARKER`, …) |
| `@earendil-works/pi-coding-agent` | `Theme`, `theme`, `CustomEditor`, `CONFIG_DIR_NAME`, `getAgentDir`, `DynamicBorder`, key-hint helpers, tool-definition/event helpers, `parseSkillBlock`, `copyToClipboard`, `UserMessageComponent`, `SkillInvocationMessageComponent` |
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

`pi-ai/providers/all` exposes the complete upstream export set:
`builtinProviders`, `builtinModels`, `radiusProvider`, `getBuiltinModel`,
`getBuiltinImageModel`, `getBuiltinClassifierModel`, `getBuiltinProviders`,
`getBuiltinModels`, `getBuiltinImageModels`, `getBuiltinClassifierModels`,
`getAllBuiltinModels`, and `getBuiltinModelDataGeneratedAt`. The legacy
`@mariozechner/pi-ai/providers/all` alias re-exports the canonical module, so
function identity matches upstream.

The catalog is the pinned generated model data from `data/chat-models.jsonl`
and `data/additional-models.jsonl`, grouped by model type and provider at build
time by [build.rs](../build.rs) and implemented in
[builtin-catalog.mjs](../src/extensions/builtin-catalog.mjs). It does not read
the extension registry. Consequently:

- `builtinProviders()` constructs 42 fresh provider objects in the official
  order on every call, with the same names, base URLs, auth key sets, model
  counts, filter/refresh/image/classifier method presence, and Radius special
  shape as Pi 1.0.0.
- `builtinModels()` returns a new `Models` collection with those providers and
  the official static counts: 1,532 chat models and 1,604 total models across
  chat, image, and classifier catalogs. Unknown providers and models return
  the same empty/undefined values as Pi.
- Provider arrays are fresh on each `getModels()` call, while individual model
  objects are shared and stable, matching upstream identity behavior.
- The `getBuiltin*` getters and `radiusProvider()` read the same static model
  objects, so `getBuiltinModelDataGeneratedAt()` remains the official value
  `1790880788962`.
- Registering a custom provider or virtual model does not change the built-in
  provider IDs, model counts, or lookups; the static catalog deliberately
  excludes extension-owned entries.

Each call to `builtinModels()` constructs an independent mutable collection.
The root and compat extension imports expose `createModels`, `createProvider`,
`ModelsError`, `InMemoryCredentialStore`, and `InMemoryModelsStore` from the
same MIT-licensed Pi 1.0.0 bundle, and `envApiKeyAuth` is the same function
object the built-in provider auth objects use. The [models runtime comparison](../tests/reference/models-runtime-parity.py) runs all 40 upstream cases in Vitest and through both extension hosts. They exercise model listing, dynamic refresh, cancellation, credential ownership, OAuth refresh and stream dispatch using synthetic providers.

The [built-in provider comparison](../tests/reference/providers-suite.py) runs all
30 cases of the pinned `packages/ai/test/providers.test.ts` unchanged in both
hosts: catalog contents, constrained-sampling and image-limit metadata, thinking
levels, mid-conversation system messages, proxied tool changes, pricing, the
Anthropic/Bedrock/Vertex/Cloudflare auth and login matrices, `envApiKeyAuth`
ordering, `createProvider` mixed-API dispatch and deferred
fetch/cancel options, dynamic refresh supersession, and the faux streaming and
deferred-response lifecycle. The suite's five individual provider imports
(`amazonBedrockProvider`, `anthropicProvider`, `cloudflareAIGatewayProvider`,
`cloudflareWorkersAIProvider`, and `googleVertexProvider`) are not virtual
modules in either host; they bind to the real provider objects returned by
`builtinProviders()` from `@earendil-works/pi-ai/providers/all`, which the Rust
catalog constructs with the same implementations.

Extensions can use the same `EventStream` and `AssistantMessageEventStream` constructors to identify streams from the SDK factories, lazy providers, and the session model registry. The [chat route comparison](../tests/reference/chat-model-route.py) checks this on five local HTTP requests and an unknown-provider error on both binaries.
Built-in providers implement the same observable callbacks as Pi 1.0.0:

- Standard api-key auth, stored credentials, explicit api keys, environment
  fallback ordering, and each provider's login prompts.
- Provider-specific credential resolvers for Anthropic (bearer token, OAuth
  token, API key, and workload identity federation), Amazon Bedrock (bearer
  token, AWS profile, access keys, ECS and web identity), Google Vertex AI (API
  key, ADC file, stored project/location), and Cloudflare Workers AI and AI
  Gateway (per-field credential/environment merge and scoped headers).
- OAuth metadata, `toAuth` derivation (including Copilot's per-token base URL
  and enterprise-domain fallback), stored OAuth resolution, and Copilot
  available-model filtering.
- OAuth refresh through the native Rust transports. Radius and Kimi Code
  refresh are loopback-verified and OpenRouter is verified offline; Anthropic,
  GitHub Copilot, OpenAI, OpenAI Codex, xAI, and Meta reuse their existing
  native refresh transports but are not loopback-verified here.
- Radius persisted-catalog restore, legacy `gatewayConfig` import, network
  refresh at a custom gateway, abort handling, and config error messages.
- The image and classifier comparison checks successful calls through the SDK's resolved models, explicit API keys, model headers, per-call overrides and removed headers. Both binaries post to a loopback OpenRouter image endpoint, a TypeSafe classifier endpoint, and a Cloudflare Workers AI endpoint with an account placeholder. Their request contents, authentication, answers, image blocks, and usage agree. The fixture also covers unconfigured, unsupported and cancelled operations.
- SDK media transport hooks execute JavaScript `fetch`, `onPayload`, and
  `onResponse` callbacks in the extension host while Rust keeps the request,
  retry, timeout, and cancellation loop. A parallel three-provider loopback
  comparison verifies the callback order, custom authorization replacement,
  payload rewrites, option-header deletion, response status and headers, and
  one-time payload/response hooks. Retry comparisons cover an image and
  System One retry after a `retry-after-ms` response, Cloudflare
  `x-should-retry: false`, a System One maximum-delay rejection, and
  timeout-once/timeout-final classifier attempts. The same fixture checks
  abort before dispatch (no callbacks), abort while a custom fetch is waiting
  (`Request aborted`), and exact callback exception messages with no retry.
  Image fetch rejections are normalized to the OpenAI client's
  `Connection error.` just like Pi.
- The native llama classifier transport has Rust event coverage. The pinned SDK catalog has no built-in llama provider. A direct comparison using an explicitly registered classifier remains open.

Catalog OAuth login is implemented for the nine bundled OAuth providers (Anthropic, GitHub Copilot, Kimi Code, Meta, OpenAI, OpenAI Codex, OpenRouter, Radius and xAI). The package SDK now runs Pi's provider interaction contracts itself: login-method selects, text and manual-code prompts, authorisation URLs and browser pages, device-code notifications and polling, dynamic-client and device-id checks, callback state validation, credential persistence and cancellation. The native Rust CLI login flows are unchanged, so interactive terminal login still uses the existing transports. The dedicated SDK fixture compares the login surface on both executables; stored resolution and refresh remain covered by the provider-callback fixture.

To reproduce [the SDK bundle](../vendor/pi-ai/models.mjs), run esbuild from
the pinned upstream checkout's `packages/ai` directory using its installed dependencies.

```sh
../../node_modules/.bin/esbuild \
  --bundle --platform=node --format=esm \
  '--banner:js=// From earendil-works/pi v1.0.0, packages/ai/src/models.ts and dependencies. MIT license in this directory.' \
  --outfile=models.mjs <<'EOF'
export { createModels, createProvider, ModelsError } from "./src/models.ts";
export { InMemoryCredentialStore } from "./src/auth/credential-store.ts";
export { InMemoryModelsStore } from "./src/models-store.ts";
export { EventStream, AssistantMessageEventStream, createAssistantMessageEventStream } from "./src/utils/event-stream.ts";
export { lazyApi, lazyStream } from "./src/api/lazy.ts";
export * from "./src/env-api-keys.ts";
EOF
```

The [SDK credential comparison](../tests/reference/sdk-env-dispatch.py) checks environment lookup, explicit per-request keys, header-only auth, Cloudflare gateway routing, and registration through both the root and compat aliases. All fixture credentials are synthetic. The source suites for environment keys, Together model metadata and compat fallback run through the same two extension hosts.

## Verification

Provider callbacks have their own executable differential at
[tests/reference/package-sdk-provider-callbacks.py](../tests/reference/package-sdk-provider-callbacks.py).
It uses synthetic credential and model stores, fake environment readers, and
`127.0.0.1` loopback servers only (no ambient credentials or live providers).
It compares every built-in provider's auth shape and resolve matrix, Anthropic,
Bedrock, Vertex, and Cloudflare fallback branches, OAuth metadata and `toAuth`,
Copilot filtering, login prompts and cancellation, successful image and classifier requests, error
and aborted results, Radius restore/legacy/network/error/abort/OAuth refresh,
and Kimi and OpenRouter refresh. Node's abort `DOMException` wording differs
between the two runtimes, so both sides normalize it to one canonical message.

```sh
python3 tests/reference/package-sdk-provider-callbacks.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
# RESULT: PASS
```

Interactive OAuth login has its own executable differential at
[tests/reference/package-sdk-oauth-login.py](../tests/reference/package-sdk-oauth-login.py).
It replaces the extension's global `fetch` and timer functions with synthetic
responses and scaled delays, drives both browser callbacks and manual code
entry, and uses loopback listener checks for the fixed callback ports. It
compares Anthropic browser/copy-code flows, state mismatch, token errors,
callback errors and cancellation; OpenRouter permanent-key exchange and token
errors; Kimi, Meta and xAI device authorization; Kimi and Codex pending,
`slow_down` and denial poll results; ChatGPT dynamic-client callback, manual
paste, missing-scope and missing-device-id errors; GitHub Copilot device flow,
denial and model-policy fallback; and Radius discovery, browser, device and
discovery-error paths. Exact wall-clock expiry values are not compared; the
fixture records whether `expires` is present and a rounded lifetime bucket
instead.

```sh
python3 tests/reference/package-sdk-oauth-login.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
# RESULT: PASS
```

Executable differential added at
[tests/reference/package-sdk-surface.py](../tests/reference/package-sdk-surface.py).
It imports every supported alias/subpath, exercises TypeBox
compile/value/`Code`, `StringEnum`, `uuidv7`, both builtin catalog operations
and every builtin getter, custom-provider streaming, built-in factory presence,
legacy aliases, TUI/coding helpers, empty OAuth exports, RPC command discovery,
and loads the real GitLab Duo custom-provider example with `--list-models`. It
records the builtin catalog again after registering an extension provider and
virtual model. No network or credentials are used.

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
  `getBuiltinModels("anthropic")` has the same ordered model IDs and complete
  model objects for representative chat, image, classifier, and Radius rows.
- `builtinProviders()` and `builtinModels()` match Pi's provider names, base
  URLs, auth key sets, per-provider model counts, method kinds, identity
  behavior, collection keys, and unknown-provider behavior.
- `builtinModels()` reports 1,532 chat models and 1,604 total models; custom
  providers and virtual models are absent before, during, and after
  registration.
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
| `python3 tests/reference/package-sdk-provider-callbacks.py <official-pi> target/debug/pi-port` | **PASS** |
| `python3 tests/reference/package-sdk-oauth-login.py <official-pi> target/debug/pi-port` | **PASS** |
| `python3 tests/reference/providers-suite.py --upstream <built-pi> --pi <official-pi> --rust target/debug/pi-port` | 30/30 in both hosts |
| `cargo test --locked --offline --test resources` | 67 passed |
| `cargo test --locked --offline --test packages` | 9 passed |

The original Agent and agent-loop suites run through both CLI extension hosts.
All 77 cases pass, including 14 generated cases. Both package names expose the
same class and functions. New agents use the host's default compatibility stream.
[Agent comparison](../tests/reference/agent-sdk-suite.py) and [agent-loop comparison](../tests/reference/agent-core-suite.py).

## Remaining gaps (explicitly TypeScript-only or partial)

- **`createAgentSession` / `AgentSession` / managers/runtime classes**: no Rust
  or JavaScript object graph. Use CLI or RPC; the TS class identity,
  constructor options, and in-process callback subscriptions remain TS-only.
- **Broader `pi-ai` runtime**: root/`compat` provide the registry, core
  transcript/validation helpers, built-in stream factories, catalog getters,
  the faux provider, and `envApiKeyAuth`. Pi's per-provider subpath modules
  (`pi-ai/providers/anthropic` and the other 40-odd factories),
  `pi-ai/providers/faux`, `pi-ai/models`, `./api/*`, `./utils/*`,
  `./bedrock-provider`, and `./bun-oauth` are not extension virtual modules in
  Pi either, so extensions cannot rely on them here; the provider behaviour
  itself is reachable through `pi-ai/providers/all`.
- **OAuth `login` on catalog providers**: API-key login, interactive
  browser/device OAuth login, stored OAuth resolution, and OAuth refresh work.
  `auth.oauth.login` accepts Pi's interaction callbacks and returns the same
  prompts, notifications, callback outcomes, credentials and errors as Pi. The
  CLI keeps its native terminal login flows. `logout` is provided by the
  bundled collection. The C8 lane still owns the separate
  `ctx.modelRegistry` provider-authentication facade.
- SDK media transport hooks are loopback-compared for OpenRouter images,
  TypeSafe System One, and Cloudflare Workers AI, including retries,
  timeouts, cancellation, parallel calls, and callback exceptions. A direct
  `llama.cpp` package-hook comparison remains unavailable because the port's
  virtual package surface has no mutable Models/provider constructor and the
  built-in catalog has no llama provider; its native classifier path is still
  exercised by Rust event tests.
- Native OAuth refresh for Anthropic, Copilot, OpenAI, Codex, xAI and Meta still needs package-SDK verification.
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
