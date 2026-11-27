# Direct-provider verification — inventory and live matrix

Scope: direct (non-OpenRouter) provider coverage for the Rust port against
official Pi 1.0.0 (`/tmp/pi-v100-darwin-reference/pi/pi`, `--version` = `1.0.0`).
Loopback work uses only synthetic credentials (`apiKey: "fixture"` on
127.0.0.1). No real credential was read, printed, or logged for this document.
Upstream credit: Pi by Mario Zechner and the Pi contributors (MIT).

## Loopback coverage (repeatable, no credentials)

Run: `python3 tests/reference/direct-provider-loopback.py /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port`

Existing (unchanged): per API — `openai-completions`, `anthropic-messages`,
`google-generative-ai` — streaming, a `read` file-tool round trip, resume
(`--continue`), normalized core event sequence, request-0 keys / `stream`
flag / tool names, and exactly 3 provider requests per CLI.

Added in this change (RPC mode, same three APIs, `retry.provider.maxRetries=0`
so provider/SDK retries cannot mask the agent-level policy;
`retry.maxRetries=2`, `baseDelayMs=1` unless noted):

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
recorded in [RELEASE_AUDIT.md](../RELEASE_AUDIT.md)) and no Rust binary was
built (cold/release builds were out of scope for this round). The reconciler
must run the command above on the integrated revision; a failure there is a
real differential and should be fixed in production only from that output.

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
| `openai-responses` | 131 | SSE via curl (`src/responses.rs`) | **no** | only OpenRouter-live + Rust unit tests; add loopback Responses SSE or run live matrix |
| `azure-openai-responses` | 44 | SSE, Azure endpoint/deployment | **no** | needs Azure resource + `AZURE_OPENAI_API_KEY`/OAuth; live only |
| `openai-codex-responses` | 9 | SSE **or WebSocket** (`src/codex_responses/websocket.rs`) | **no** (Rust WS unit fixtures only) | ChatGPT OAuth only; live only |
| `bedrock-converse-stream` | 180 | AWS event-stream, SigV4/bearer (`src/bedrock.rs`) | **no** | needs AWS credentials/region; live only |
| `mistral-conversations` | 32 | SSE (`src/mistral.rs`) | **no** | Rust unit tests only; add loopback or live |
| `google-vertex` | 14 | SSE, ADC/OAuth + project/location (`src/google.rs`, `src/vertex_auth.rs`) | **no** | needs Google Cloud ADC; live only |
| `pi-messages` | 28 (radius) | SSE gateway (`src/pi_messages.rs`) | **no** | needs Radius gateway credential; live only |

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
