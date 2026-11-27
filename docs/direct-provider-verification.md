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
sequence, request-0 keys / `stream` flag / tool names, the selected auth
header(s), and exactly 3 provider requests per CLI. The expected auth
shapes are also asserted per API (Bearer, `x-api-key`, `x-goog-api-key`,
Azure `api-key`, Codex account header), not just compared Pi-vs-Rust.
Bedrock responses are binary Amazon Event Stream frames with valid CRC32s
built by the fixture; Codex uses a synthetic unsigned JWT carrying a
fixture `chatgpt_account_id` claim; Vertex is routed on a `/vertex`
base-URL suffix so its `:streamGenerateContent` path stays distinct from
`google-generative-ai`; Azure is split from OpenAI Responses by the
`api-key` header / `api-version` query. `pi-messages` carries no tool
declarations, so its request-shape check compares keys/stream only.
Models.json custom providers (`local-*`) are the advertised custom-provider
path exercised by every row; the gateway protocol is `pi-messages`.

Fixture-only transport extras (same fixture, no network):

| Check | Setup | Assertion (Pi and Rust) |
| --- | --- | --- |
| Azure deployment + API version | `local-azure` base path `/azure`; `AZURE_OPENAI_DEPLOYMENT_NAME_MAP=m=fixture-deploy`; `AZURE_OPENAI_API_VERSION=2025-04-01-preview` | every request is `POST /azure/responses?api-version=2025-04-01-preview`; body `model=fixture-deploy`; `api-key: fixture`; no `Authorization` |
| Bedrock bearer | default fixture Bedrock key | `Authorization: Bearer fixture` on both turns |
| Bedrock SigV4 | `AWS_BEDROCK_SKIP_AUTH=1` (fixture AWS keys, `us-east-1`) | both turns carry `AWS4-HMAC-SHA256 Credential=…/<date>/us-east-1/bedrock/aws4_request` and `x-amz-date`; scope matches Pi (signature and signed-header set are not compared) |
| Codex WS transports | per-run `settings.json` `transport` = `sse`, `websocket`, `websocket-cached`; one tool turn + `--continue` | `sse`: 0 WS attempts, 3 POSTs; `websocket`: 2 attempts / 2 connections / groups `[0,0,1]`; `websocket-cached`: same connections plus `previous_response_id` `[null,"resp_1",null]`; handshake has `OpenAI-Beta: responses_websockets=2026-02-06`, `chatgpt-account-id`, Bearer, non-empty session headers |
| Codex WS fallback | WS upgrade refused with HTTP 503 | one upgrade attempt then two POSTs; one `provider_transport_failure` diagnostic with `configuredTransport=websocket`, `fallbackTransport=sse`, `phase=before_message_stream_start`, `eventsEmitted=false`, non-zero `requestBytes` |

The WS scenarios run in both CLIs and compare request counts, methods,
connection groups, `previous_response_id`, continuation delta input size,
handshake headers, fallback diagnostics, tool execution, and final text.
Rust needs the connection cache to be shared across per-message connection
clones ([src/connection.rs](../src/connection.rs)); the fixture also forces
`AWS_BEDROCK_FORCE_HTTP1=1` because Bun 1.3.14 crashes in `node:http2`
against a plain-HTTP loopback Bedrock endpoint. Both binaries honor that
documented escape hatch.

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

Status in this worktree: **executed and matched** for all ten happy-path
APIs, the new transport checks above, and the five RPC scenarios across the
nine SSE APIs. The fixture exits 0 and prints
`ALL DIRECT-PROVIDER LOOPBACK SCENARIOS MATCH`; stderr is empty. Loopback
binding works here (the earlier bind-refusal note was from a different
sandbox), and the disk has room for a debug build. Tests on the candidate:
`cargo test --locked --test rpc` (144 passed), `--test events` (126
passed), `--bins` (232 passed). Four stale provider unit assertions
(pi-messages/Mistral decoded-message shape) failed at the untouched base
revision `37e9f66` as well; they were corrected to assert the decoded
assistant shape (`content` string plus `_sourceBlocks`/`tool_calls`) and
now pass without production behavior changes.

Build isolation matters for evidence: while verifying this branch another
worktree was compiling into the shared `target/`, replacing
`target/debug/pi-port` between build and run. The passing run above used
`CARGO_TARGET_DIR=/Users/dennison/develop/pi-morph-queue-AUo9Ig/target/B13
CARGO_INCREMENTAL=0` and was re-checked from the built binary rather than
from an incremental artifact. Use a per-worktree target directory when
concurrent work is active; otherwise a green loopback run may execute a
different candidate than the source under review.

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
| `azure-openai-responses` | 44 | SSE, Azure endpoint/deployment | yes (happy + retry/cancel + deployment/API-version check) | live needs Azure resource + `AZURE_OPENAI_API_KEY`/OAuth |
| `openai-codex-responses` | 9 | SSE **or WebSocket** (`src/codex_responses/websocket.rs`) | yes, SSE happy + retry/cancel, **WS `sse`/`websocket`/`websocket-cached`/fallback** | live needs ChatGPT OAuth |
| `bedrock-converse-stream` | 180 | AWS event-stream, SigV4/bearer (`src/bedrock.rs`) | yes, happy/tool/resume + bearer/SigV4 checks (event-stream frames); excluded from RPC retry table | live needs AWS credentials/region |
| `mistral-conversations` | 32 | SSE (`src/mistral.rs`) | yes (happy + retry/cancel) | live only via matrix below |
| `google-vertex` | 14 | SSE, ADC/OAuth + project/location (`src/google.rs`, `src/vertex_auth.rs`) | yes (happy + retry/cancel, API-key path); ADC covered by injected-token tests in `--test events`, not the direct fixture | live needs Google Cloud ADC |
| `pi-messages` | 28 (radius) | SSE gateway (`src/pi_messages.rs`) | yes (happy + retry/cancel + abort/terminal-error partial-content semantics) | live needs Radius gateway credential |

Non-chat advertised APIs (out of scope for this chat fixture, listed so they
are not silently counted as covered): `openrouter-images` (image models in
`data/additional-models.jsonl`), and classifier APIs `typesafe-system-one`,
`cloudflare-workers-ai-system-one`, `llama-cpp-classify` (`src/classifier.rs`).

Transport setting (`sse` / `websocket` / `websocket-cached` / `auto`,
upstream `Transport` in `packages/ai/src/types.ts`): only
`openai-codex-responses` supports WebSocket in Pi 1.0.0 (WS with SSE
fallback, cached-connection reuse for `websocket-cached`/`auto`); every
other API ignores the setting and uses SSE. Rust mirrors this: the WS
branch is taken only when the API is Codex and `transport != "sse"`
([src/provider.rs](../src/provider.rs)), with fallback diagnostics in
[src/responses.rs](../src/responses.rs). The direct fixture now covers all
four settings end to end, including the 101 upgrade, masked frames,
`response.create` continuations, cached `previous_response_id`, and the
fallback diagnostic; the socket-level certificate tests under
[tests/fixtures/websocket/](../tests/fixtures/websocket/) remain the TLS
unit coverage. Fixture WS is cleartext (`ws://`) over loopback.

Custom providers are covered through `models.json`: the fixture declares
`local-*` providers for each API, including `local-pi` with
`"api":"pi-messages"`, and runs the same prompt/tool/resume flow as the
bundled catalog entries. Live custom-provider endpoints still need their
own credentials and are listed as a live gap below.

Provider-level (SDK) retry is a separate layer from the agent retry above:
Rust retries only `google-*` and `openai-completions` at that layer
(`retry_provider_request` in [src/provider.rs](../src/provider.rs), settings
`retry.provider.maxRetries`, default 0), Pi retries inside each SDK /
`retryGoogleRequest`. The loopback scenarios pin it to 0 in both.

## Results record (branch `pi-morph-queue-AUo9Ig/B13`, base `37e9f66`)

**Fixture evidence** (deterministic loopback, synthetic credentials; this
is not live provider evidence):

| Coverage | Model | Outcome |
| --- | --- | --- |
| Happy stream + `read` tool + resume + auth headers, 10 APIs | `m` (fixture) | Pi and Rust match; 3 requests/CLI; fixture exit 0 |
| RPC retry/cancel/error, 9 SSE APIs (Bedrock excluded) | `m` (fixture) | Pi and Rust match all five scenarios in the table above |
| Codex WS `sse`/`websocket`/`websocket-cached` + fallback | `m` (fixture) | Pi and Rust match connection groups, cached `previous_response_id`, handshake, tool turn, fallback diagnostic |
| Azure deployment map + `api-version` + `api-key` | `m` (fixture) | Pi and Rust both send `/azure/responses?api-version=2025-04-01-preview`, `model=fixture-deploy`, no `Authorization` |
| Bedrock bearer and SigV4 | `m` (fixture) | Bearer matches exactly; SigV4 credential scope matches Pi (`us-east-1`/`bedrock`/`aws4_request`) |
| pi-messages abort vs terminal error | `m` (fixture, RPC) | Both CLIs discard partial content when the stream dies before a terminal event and keep it on a terminal `error` |
| Rust provider unit tests | — | `--bins` 232 passed (after correcting four stale decoded-shape assertions); `--test rpc` 144; `--test events` 126 |

**Live traffic** (authorized credentials, coordinator-owned): rows L1–L9
below were **not run** in this worktree — no authorized direct-provider
credentials were presented, and none were read or logged. Earlier
authorized OpenRouter evidence (L9 shape) is recorded in
[HANDOFF.md](../HANDOFF.md). Record the actual model and outcome per row
when run; simulated `m` results must never be reported as live results.
Remaining live-only gaps: Vertex ADC/service-account token refresh against
Google (injected-token tests pass), Azure resource-name endpoint and OAuth
(in addition to the verified deployment map/API-version path), real AWS
SigV4 against Bedrock (only the scope is compared on loopback), Codex
WS/SSE against ChatGPT, Mistral/Vertex live model behavior, and live
custom-provider gateways.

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
