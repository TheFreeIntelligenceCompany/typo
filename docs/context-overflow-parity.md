# Context-overflow parity

Scope: the pinned `packages/ai/test/context-overflow.test.ts` suite at Pi
1.0.0 (`a13d35a742c6ef8462812a28fbe1d8c8b7431c32`), replayed through the
official Pi binary and the Rust `pi-port` extension host. Loopback work uses
only synthetic credentials (`apiKey: "fixture"` against `127.0.0.1`). No live
provider was contacted. Upstream credit: Pi by Mario Zechner and the Pi
contributors (MIT).

## Result

| Measure | Value |
| --- | --- |
| Unmodified credential-free Vitest run | 35 skipped registrations (32 literals, 3 generated OAuth rows) |
| Replayed registrations | 32 literals + 3 generated = 35 |
| Pi 1.0.0 assertions | 35/35 pass |
| Rust `pi-port` assertions | 35/35 pass |
| Provider requests | 35 Pi + 35 Rust, one per case |
| Live upstream verdicts | All 35 open pending a real provider or model daemon |
| Loopback comparisons | 35 matched, including stop reason, usage and classification |
| SDK surface | `isContextOverflow`, `isRecoverableLength`, `getOverflowPatterns` are functions; 25 patterns in both hosts |

Report: [`tests/reference/upstream-suites/S989840d020.json`](../tests/reference/upstream-suites/S989840d020.json).
The report keeps each case's provider-shaped scenario, both wire requests
(path, query, provider, API, body bytes, content encoding, prompt length and SHA-256,
status, response kind), both observed assistant messages (`stopReason`,
`errorMessage`, normalized usage, classifier result), and a separate live
status. A skip is never counted as a pass.

## Replay

```sh
python3 tests/reference/context-overflow-suite.py \
  --upstream "$PI_UPSTREAM" \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --rust target/debug/pi-port
```

Add `--write-report` to regenerate the committed report. The adapter keeps the
original test bodies and assertions, injects line-numbered registration
wrappers, and swaps only the transport. It uses real model objects from each
host's catalog, so provider API selection and context windows are the shipped
ones. `getModel`/`getModels` are wrapped to point each provider at
`127.0.0.1/<provider>`; inline Ollama, LM Studio, and llama.cpp model literals
are rewritten the same way. `complete` forces `transport: "sse"` for Codex so
the comparison stays on the HTTP path and exercises zstd request decoding.

Per-case fixtures:

| Lines | Provider / mode | Loopback response | Original assertion |
| --- | --- | --- | --- |
| 97, 109 | Anthropic API key and OAuth | 400 `prompt is too long` | error + `/prompt is too long/i` + classifier |
| 127, 143 | GitHub Copilot Google and Claude | 400 `prompt token count … exceeds the limit` | error + `/exceeds the limit of \d+/i` + classifier |
| 164 | OpenAI completions | 400 `Requested token count exceeds … maximum context length` | error + `/maximum context length/i` + classifier |
| 177 | OpenAI responses | 400 `Your input exceeds the context window` | error + `/exceeds the context window/i` + classifier |
| 189 | Azure OpenAI responses | same OpenAI response error | error + `/context|maximum/i` + classifier |
| 206 | Google | 400 `input token count … exceeds the maximum` | error + `/input token count.*exceeds the maximum/i` + classifier |
| 230 | OpenAI Codex | same OpenAI response error over SSE | error + classifier |
| 250 | Amazon Bedrock | 400 `Input is too long for requested model` | error + classifier |
| 266 | xAI | 400 `maximum prompt length is …` | error + `/maximum prompt length is \d+/i` + classifier |
| 283 | Groq | 400 `reduce the length of the messages` | error + `/reduce the length of the messages/i` + classifier |
| 300 | Cerebras | 400 with no body | error + `/4(00|13|29).*\(no body\)/i` + classifier |
| 325 | Hugging Face | 400 maximum context length | error + classifier |
| 341 | Together | 400 input longer than context length | error + classifier |
| 358 | z.ai | 200 stream, usage input 2,000,000 > 1,000,000 window | stop + usage above window + classifier |
| 388 | Mistral | 400 `too large for model with … maximum context length` | error + regex + classifier |
| 405 | MiniMax | 400 `context window exceeds limit` | error + classifier |
| 423, 435, 447, 459 | Xiaomi MiMo and token plans | 200 stream, `finish_reason: "length"`, output 0, input 2,000,000 | length + output 0 + classifier |
| 471, 483, 495 | Qwen Token Plan variants | 400 `Range of input length should be …` | error + `/input length/i` + classifier |
| 511 | Kimi For Coding | 400 `exceeded model token limit` | error + classifier |
| 526 | Vercel AI Gateway | 400 maximum context length | error + classifier |
| 543, 554, 565, 576, 587 | OpenRouter backends | 400 `maximum context length is 200000 tokens` | error + regex + classifier |
| 675 | Ollama | 400 `prompt too long; exceeded max context length` | error + classifier (silent-truncation branch remains accepted) |
| 708 | LM Studio | 400 `greater than the context length` | error + classifier |
| 749 | llama.cpp | 400 `exceeds the available context size` | error + classifier |

## Production plumbing

The official extension host resolves `@earendil-works/pi-ai` to the compat
entrypoint, which re-exports `packages/ai/src/index.ts` and therefore
`isContextOverflow`, `isRecoverableLength`, and `getOverflowPatterns`.
The Rust host previously re-exported only transcript helpers and provider
catalogs. This branch adds [`vendor/pi-ai/overflow.mjs`](../vendor/pi-ai/overflow.mjs)
(a line-for-line MIT port of `packages/ai/src/utils/overflow.ts`) to the
`transcriptHelpers` bundle in [`src/extensions/modules.json`](../src/extensions/modules.json),
so the same named imports resolve in both hosts.

Verification:

* An extension importing all three names reports `typeof === "function"` and
  25 patterns under both binaries.
* A direct comparison of the vendored port against
  `packages/ai/dist/utils/overflow.js` over 45 messages (every observed suite
  message plus boundary/non-overflow cases, both `isContextOverflow` and
  `isRecoverableLength`) found 0 mismatches and identical pattern strings:
  `node tests/reference/overflow-helper-compare.mjs --reference /tmp/pi-v100-tag-current/packages/ai/dist/utils/overflow.js`.
* [`src/compaction.rs`](../src/compaction.rs) `overflow_tests` pins the native
  detector used by `Agent::check_threshold`/`Agent::recover_overflow` to the
  same 30 provider-shaped error strings and the z.ai/Xiaomi usage vectors.
  `cargo test --bin pi-port overflow_tests` passes 24 tests.

## Still open

The loopback result verifies request construction, HTTP error extraction,
normalized usage, stop-reason mapping, and the classifier in both
implementations. It does not claim live model acceptance. The following
assertions remain open until exercised against the real providers:

* Real token counts at each provider's boundary; the fixture sends a large
  body and a fixed error/usage vector rather than relying on a tokenizer.
* z.ai returning a silent overflow stream (or a non-standard
  `model_context_window_exceeded` error) at its current rate limits.
* Xiaomi returning `finish_reason: "length"` with zero output after silently
  truncating; all four billing/token-plan endpoints share the fixture.
* Ollama's silent truncation branch versus its explicit `prompt too long`
  error; the fixture takes the error branch.
* LM Studio and llama.cpp server error text from real local daemons.
* Cerebras returning an empty `429` rather than an empty `400`; the Rust
  bodyless pattern intentionally excludes `429`, matching
  `overflow.test.ts`'s accepted `400|413|429` regex only for the statuses the
  production detector recognizes.
* Bedrock SigV4 behavior. The replay sets `AWS_BEDROCK_SKIP_AUTH=1`; the
  error body and classifier are compared, not signing.
* Azure deployment URL shape. Official Pi's Azure SDK and the Rust endpoint
  builder choose different paths (`/responses` vs a deployment path in other
  configurations); the fixture asserts the same error semantics, not an
  identical URL.
* OpenRouter's five backends are represented by one OpenRouter-shaped error
  body per case; a real Anthropic/DeepSeek/Mistral/Google/Meta backend may
  return different wording that the classifier still needs to recognize.

`tests/reference/upstream-suites/reviewed.txt` and the global ledgers were not
modified by this work.
