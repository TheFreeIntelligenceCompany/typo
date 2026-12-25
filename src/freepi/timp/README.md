# FreePi TIMP bridge

`UPSTREAM.js` started as the published `free-pi-cli@0.6.41` TIMP-E2EE-v1
implementation from `dist/main-0j3w064b.js`, spans 12576–13038, 13039–13112,
and 13113–13405. Its MIT license is recorded in
[`../../builtin_skills/freepi/LICENSE`](../../builtin_skills/freepi/LICENSE).
The bundled NaCl module binding is replaced with the caller-provided public
`tweetnacl@1.0.3` CommonJS object named `nacl`. The proxy's test-only fetch and
verifier injection points are removed, and its upstream fetch rejects redirects.

It is no longer an unmodified copy. It was changed here to speak TIMP-E2EE-v2
and `timp.attest.v2`; v1 is refused. The changes are:

- Prefixes and `v` are 2, and the sealed request has `type: "request"`.
- An opened answer must have the expected sealed `type` and `rid`, and a chunk
  also the expected `seq`.
- A stream must end with a sealed final chunk (`final`, `finish_reason`,
  `chunks`) before `[DONE]`. Every chunk carries the same nonempty `aid`. Chunks after it are refused. A stream may instead
  carry one whole sealed `response`, as `timp up` sends it.
- A tool call without an `index` gets its position in the list.
- The quote must come from a TD that is not in debug mode, with a QE report
  from Intel's TD quoting enclave that is not in debug mode.
- `expectedRtmr0`, `expectedRtmr1` and `expectedRtmr2` are optional pins,
  enforced when present. MRTD and RTMR3 pins are required.
- `finish_reason` is read only from inside the seal. Only `id`, `object`,
  `created`, `model` and `usage` are forwarded from outside it.
- The quote's `report_data` is the v2 hash, which includes the E2EE public key,
  followed by 32 zero bytes. A `report_data_scheme` other than
  `timp.attest.v2` is refused.
- After a network failure, or a 502, 503 or 504 without `x-should-retry: false`,
  the same sealed bytes are sent again, at most twice (after 1 s and 3 s), so
  the gateway can return the answer it already has. This happens only while
  nothing has been written to the caller. Nothing is sealed or verified again.
- The bridge and Typo wait up to 15 minutes for the first output of a private
  answer. The proxy's own request to the gateway keeps Node's 300 s header
  timeout, after which the same bytes are sent again as above.
- An accepted proof is never reused. Each request verifies the enclave again,
  so new enclave keys after a restart are picked up.

`v2.test.cjs` checks these against `v2-vectors.json`, which was sealed with
throwaway keys by the TIMP protocol's Python `e2ee.py`. It also runs the
attestation verifier on quotes that it signs with the throwaway certificate
chain in `v2-test-chain.json`, which is trusted only by the test. `cargo test` runs it;
`node --test src/freepi/timp/v2.test.cjs` runs it alone.

`bridge.cjs` is concatenated after `UPSTREAM.js` and invoked with Node 24. It
reads one JSON object from stdin and writes no prompts, tokens, or internal
error text to stderr. Its input contract is:

```json
{
  "url": "https://api.freepi.ai/v1",
  "token": "provided by the Rust caller",
  "headers": {"x-session-id": "...", "x-client-version": "..."},
  "target": {
    "modelId": "private/model-id",
    "enclaveUrl": "https://enclave.example",
    "expectedMrtd": ["96 hex characters"],
    "expectedRtmr3": ["96 hex characters"],
    "streamSupported": true
  },
  "request": {"model": "private/model-id", "messages": [{"role": "user", "content": "task"}], "stream": true},
  "includeHeaders": false
}
```

The caller must constrain `url` to the configured FreePi origin and construct
`headers` from its own allowlist. The bridge independently accepts only HTTPS
URLs without credentials, queries, or fragments, rejects local host names and
IP literals, requires nonempty MRTD and RTMR3 pins, and requires the request
model to match the target. It supplies `x-ad-context: none` itself and does not
accept an authorization header from `headers`.

The helper starts that proxy on an ephemeral loopback port for one
request, closes the listener, and then exits. It does not support reusable
sessions or an open-ended server. Non-stream responses are read with a 32 MiB
bound before output. Encrypted upstream bodies and errors have 64 MiB and 1 MiB
bounds; SSE lines/envelopes have 2 MiB bounds. Decrypted streams are forwarded
as they arrive and capped at 32 MiB. The helper requires the sealed final chunk
and then the `[DONE]` marker before it exits successfully. If a stream fails after output began, the
caller must discard all stdout when the helper exits nonzero. When
`includeHeaders` is true, stdout starts with an HTTP status line and minimal
headers; streamed output uses connection-close framing without Content-Length.
Stderr receives one `TIMP_PROOF` JSON line containing only `modelId`,
`enclaveUrl`, `mrtd`, `rtmr3`, and `tlsSpkiSha256`. Failure exits nonzero with a
generic code; it does not print internal errors or response bodies.

The bridge also requires the SSE `[DONE]` terminator for streaming responses
and a valid OpenAI `choices` array for non-streaming responses. Closing the
one-shot proxy clears its ephemeral client secret key from the backing buffer.

## Verification boundary

This adapter uses the published verifier with the v2 binding. It does not add Intel DCAP
collateral revocation or current TCB-status evaluation. A successful result
therefore means that verifier accepted the quote and the required
measurements, not that current Intel revocation/TCB collateral was checked.
Do not describe this as a complete current-TPM/TDX health verdict until that
collateral check is provided by a trusted verifier.

The quote's `report_data` binds the meter address, live TLS SPKI hash, E2EE
public key and fresh nonce. The optional report `model_id` is carried by the TLS response, not by
that `report_data` digest. The verifier rejects a nonempty mismatched model ID;
when it is absent, the proof display uses the requested catalog model ID. The
MRTD and RTMR3 pins remain the measured-code boundary.

The local checks cover Node parsing, rejection of a non-HTTPS gateway, and
Rust request and proof validation. A live end-to-end check requires a
currently available pinned model and a signed-in account.
