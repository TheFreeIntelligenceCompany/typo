# Direct-provider verification — inventory and live matrix

Scope: direct (non-OpenRouter) provider coverage for the Rust port against
official Pi 1.0.0 (`/tmp/pi-v100-darwin-reference/pi/pi`, `--version` = `1.0.0`).
Loopback work uses only synthetic credentials (`apiKey: "fixture"` on
127.0.0.1). No real credential was read, printed, or logged for this document.
Upstream credit: Pi by Mario Zechner and the Pi contributors (MIT).

## Loopback coverage (repeatable, no credentials)

Run: `python3 tests/reference/direct-provider-loopback.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port`

Per API — all ten advertised chat APIs (`openai-completions`,
`anthropic-messages`, `google-generative-ai`, `openai-responses`,
`azure-openai-responses`, `openai-codex-responses`, `mistral-conversations`,
`google-vertex`, `bedrock-converse-stream`, `pi-messages`) — streaming, a
`read` file-tool round trip, resume (`--continue`), normalized core event
sequence, request-0 keys / `stream` flag / tool names, and exactly 3
provider requests per CLI. Bedrock responses are binary Amazon Event
Stream frames with valid CRC32s built by the fixture; Codex uses a
synthetic unsigned JWT carrying a fixture `chatgpt_account_id` claim;
Vertex is routed on a `/vertex` base-URL suffix so its
`:streamGenerateContent` path stays distinct from `google-generative-ai`;
Azure is split from OpenAI Responses by the `api-key` header /
`api-version` query. `pi-messages` carries no tool declarations, so its
request-shape check compares keys/stream only.

RPC mode (nine SSE APIs; Bedrock excluded because Pi's AWS SDK retries
transport failures internally and request counts cannot isolate the
agent-level policy), `retry.provider.maxRetries=0` so provider/SDK
retries cannot mask the agent-level policy; `retry.maxRetries=2`,
`baseDelayMs=1` unless noted:

| Scenario | Server behaviour | Expected observable (both CLIs) |
| --- | --- | --- |
| `retryonce` | 1st request HTTP 503, 2nd success text | 2 requests; `auto_retry_start (1,2,1)`; `auto_retry_end (true,1)`; final text = marker, `stopReason=stop` |
| `always503` | every request HTTP 503 | 3 requests; starts `(1,2,1),(2,2,2)`; `auto_retry_end (false,2)` with 503 token; final `stopReason=error` |
| `perm400` | HTTP 400 `insufficient_quota` | 1 request; no `auto_retry_*`; final `stopReason=error` with quota token |
| `abort_stream` | partial SSE chunk, then held open | 1 request; `abort` after first `message_update`; final `stopReason=aborted`; settled, `isStreaming=false` |
| `abort_retry` | HTTP 503, `baseDelayMs=60000` | 1 request; `auto_retry_start (1,2,60000)`; `abort_retry` → `auto_retry_end (false,1)`, `finalError="Retry cancelled"`; settled, `isStreaming=false` |

Comparisons are Pi-vs-Rust on request count, retry start/end tuples,
`agent_end.willRetry` sequence, assistant `(text, stopReason, has-503,
has-quota)` tuples, settled state, exit code, and empty stderr. Exact error
wording is compared by token (503 / `insufficient_quota` / `Retry cancelled`),
because HTTP error phrasing is adapter-formatted in both implementations
(`src/provider.rs: native_http_error`, upstream `packages/ai/src/utils/retry.ts`).

Status in this worktree: **not executed**. This sandbox refuses
`bind(127.0.0.1)` (`PermissionError: [Errno 1] Operation not permitted`, also
recorded in [RELEASE_AUDIT.md](../RELEASE_AUDIT.md)), and the shared disk
was at 100% during this round, so no Rust binary could be built
(`cargo check --locked --lib` passes, including the new Mistral,
pi-messages, and Azure unit tests; the full test-binary link and the
loopback run remain outstanding). The reconciler must run the command
above on the integrated revision; a failure there is a real differential
and should be fixed in production only from that output. Note: on this
toolchain (Rust 1.92) the base revision already fails
`cargo check --tests` for the `pi-port` bin target
(`src/agent.rs:1953` type inference, `src/path_input.rs:249` moved value);
both are committed at `74acea4` in files this change does not touch.

## Advertised transport inventory (gap list)

Advertised = present in the bundled catalog (`data/chat-models.jsonl`,
generated into `CHAT` by [build.rs](../build.rs)) or in Pi 1.0.0
`KnownApi` (`packages/ai/src/types.ts`). Rust dispatch allows exactly the
10 chat APIs in `supported_api` ([src/catalog.rs](../src/catalog.rs)):

| API | Catalog models | Rust transport | Loopback in direct fixture | Gap |
| --- | ---: | --- | --- | --- |
| `openai-completions` | 717 | SSE via curl (`src/provider.rs`) | yes (happy + retry/cancel) | live only via matrix below |
| `anthropic-messages` | 348 | SSE via curl | yes (happy + retry/cancel) | live only via matrix below |
| `google-generative-ai` | 29 | SSE via curl | yes (happy + retry/cancel) | live only via matrix below |
| `openai-responses` | 131 | SSE via curl (`src/responses.rs`) | yes (happy + retry/cancel) | live only via matrix below |
| `azure-openai-responses` | 44 | SSE, Azure endpoint/deployment | yes (happy + retry/cancel) | live needs Azure resource + `AZURE_OPENAI_API_KEY`/OAuth |
| `openai-codex-responses` | 9 | SSE **or WebSocket** (`src/codex_responses/websocket.rs`) | yes, SSE happy + retry/cancel (WS unit fixtures only) | live needs ChatGPT OAuth |
| `bedrock-converse-stream` | 180 | AWS event-stream, SigV4/bearer (`src/bedrock.rs`) | yes, happy/tool/resume only (event-stream frames) | live needs AWS credentials/region |
| `mistral-conversations` | 32 | SSE (`src/mistral.rs`) | yes (happy + retry/cancel) | live only via matrix below |
| `google-vertex` | 14 | SSE, ADC/OAuth + project/location (`src/google.rs`, `src/vertex_auth.rs`) | yes (happy + retry/cancel, API-key path) | live needs Google Cloud ADC |
| `pi-messages` | 28 (radius) | SSE gateway (`src/pi_messages.rs`) | yes (happy + retry/cancel) | live needs Radius gateway credential |

Non-chat advertised APIs (out of scope for this chat fixture, listed so they
are not silently counted as covered): `openrouter-images` (image models in
`data/additional-models.jsonl`), and classifier APIs `typesafe-system-one`,
`cloudflare-workers-ai-system-one`, `llama-cpp-classify` (`src/classifier.rs`).

Transport setting (`sse` / `websocket` / `websocket-cached` / `auto`,
upstream `Transport` in `packages/ai/src/types.ts`): only
`openai-codex-responses` supports WebSocket in Pi 1.0.0 (WS with SSE fallback,
cached-connection reuse for `websocket-cached`/`auto`); every other API
ignores the setting and uses SSE. Rust mirrors this: the WS branch is taken
only when the API is Codex and `transport != "sse"`
([src/provider.rs](../src/provider.rs)), with fallback diagnostics in
[src/responses.rs](../src/responses.rs). Gap: no end-to-end loopback WS
provider scenario exists in the direct fixture; Rust coverage is the
socket-level unit tests with the certificates under
[tests/fixtures/websocket/](../tests/fixtures/websocket/).

Provider-level (SDK) retry is a separate layer from the agent retry above:
Rust retries only `google-*` and `openai-completions` at that layer
(`retry_provider_request` in [src/provider.rs](../src/provider.rs), settings
`retry.provider.maxRetries`, default 0), Pi retries inside each SDK /
`retryGoogleRequest`. The loopback scenarios pin it to 0 in both.

## Results record (branch `muse/20261127-125258/providers`, base `74acea4`)

Simulated traffic (deterministic loopback fixture, synthetic credentials):

| Coverage | Model | Outcome |
| --- | --- | --- |
| Happy stream + `read` tool + resume, 10 APIs | `m` (fixture) | fixture implemented; **not executed** in this worktree (loopback bind refused; disk full) |
| RPC retry/cancel/error, 9 SSE APIs | `m` (fixture) | fixture implemented; **not executed** in this worktree |
| Mistral stream/wire, pi-messages stream/diagnostics, Azure loopback URL (Rust unit tests) | — | `cargo check --locked --lib` passes; test execution blocked by disk |

Live traffic (authorized credentials, coordinator-owned): rows L1–L9 below
were **not run** in this worktree — no authorized direct-provider
credentials were presented and none were inspected. Earlier authorized
OpenRouter evidence (L9 shape) is recorded in [HANDOFF.md](../HANDOFF.md).
Record actual model and outcome per row when run; simulated `m` results
must never be reported as live results.

## Authorized-live matrix (run only with your own credentials)

Preconditions: export the named variable in your shell first (never paste
its value into a command, file, or log), use a throwaway agent dir, and run
from a scratch directory containing `marker.txt` with contents
`lumen-68453`. Replace `target/debug/pi-port` with the candidate under test;
run the identical command with `/tmp/pi-v100-darwin-reference/pi/pi` as the
oracle. Default model ids are from `DEFAULT_MODELS`
([src/catalog.rs](../src/catalog.rs)); substitute a cheaper model your
account can access where noted.

| # | Provider / API | Credential env | Command (candidate; repeat with Pi binary) | Expected success artifact |
| --- | --- | --- | --- | --- |
| L1 | `openai` / `openai-responses` | `OPENAI_API_KEY` | `PI_CODING_AGENT_DIR=$PWD/agent target/debug/pi-port --mode json --no-extensions --no-skills --no-context-files --provider openai --model gpt-5.5 "Use the read tool to read marker.txt. Reply with only the contents."` then same with `--continue "From our conversation, repeat the exact marker again. No tools."` | exit 0; stdout JSONL has `message_update`, one `tool_execution_start:read`, final assistant text `lumen-68453`; resume run shares the session `id`, has no tool start, repeats the marker; a session JSONL exists under `agent/sessions/` |
| L2 | `anthropic` / `anthropic-messages` | `ANTHROPIC_API_KEY` | as L1 with `--provider anthropic --model claude-opus-4-8` | same artifact shape as L1 |
| L3 | `google` / `google-generative-ai` | `GEMINI_API_KEY` | as L1 with `--provider google --model gemini-3.1-pro-preview` | same artifact shape as L1 |
| L4 | `google-vertex` / `google-vertex` | ADC (`gcloud auth application-default login`) or `GOOGLE_CLOUD_API_KEY` | as L1 with `--provider google-vertex --model gemini-3.1-pro-preview` | same artifact shape as L1 |
| L5 | `azure-openai-responses` / `azure-openai-responses` | `AZURE_OPENAI_API_KEY` (+ your resource in `models.json`) | as L1 with `--provider azure-openai-responses --model gpt-5.4` | same artifact shape as L1 |
| L6 | `mistral` / `mistral-conversations` | `MISTRAL_API_KEY` | as L1 with `--provider mistral --model devstral-medium-latest` | same artifact shape as L1 |
| L7 | `amazon-bedrock` / `bedrock-converse-stream` | AWS credentials / `AWS_BEARER_TOKEN_BEDROCK` | as L1 with `--provider amazon-bedrock --model us.anthropic.claude-opus-4-6-v1` | same artifact shape as L1 |
| L8 | `openai-codex` / `openai-codex-responses` (SSE + WS) | ChatGPT OAuth (`pi-port` login flow; no env key) | as L1 with `--provider openai-codex --model gpt-6.1-sol`, once with default transport and once after setting `"transport":"sse"` in `agent/settings.json` | both runs produce the L1 artifact; WS run additionally shows no `provider_transport_failure` diagnostic in the session JSONL |
| L9 | `openrouter` (regression gate, already passing) | `OPENROUTER_API_KEY` | `cargo test --locked --test openrouter_live -- --ignored` | both ignored tests pass (`PONG` text test + streaming/tool/resume test) |

Record per row: date, binary SHA (`--version` + commit), model actually
used, exit code, and the session-file path. A row is *passed* only when both
binaries produce the artifact; a candidate-only failure is a production bug,
a both-binaries failure is an account/model/endpoint problem, not parity.
Rows L4–L8 were not run here: no authorized credentials were available in
this worktree, and none were requested or accessed.


The host compared provider-level retries with agent retries disabled. A first HTTP 503 followed by success produced two requests, one successful assistant message, and zero agent retry events for Anthropic Messages, OpenAI Chat Completions, OpenAI Responses and Azure Responses. Before the Anthropic correction, Rust stopped after the first 503. The Responses session replay comparison also matched all eleven assistant items across a model switch, including legacy text signatures, reasoning visibility and fallback IDs. The fixture runs both executables against a local endpoint. [Replay comparison](../tests/reference/responses-signature-replay.py)
