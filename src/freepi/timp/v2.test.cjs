// TIMP-E2EE-v2 and timp.attest.v2, against vectors sealed by the Python implementation.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vectors = require("./v2-vectors.json");

// The same concatenation private.rs builds, without the one-request wrapper.
const source = `const nacl = (() => { const module = { exports: {} };\n${readFileSync(join(__dirname, "../../../vendor/tweetnacl/nacl-fast.js"), "utf8")}\nreturn module.exports; })();\n${readFileSync(join(__dirname, "UPSTREAM.js"), "utf8")}`;
const timp = new Function("require", `${source}\nreturn { nacl, sealE2eeRequest, openSealedResponse, E2eeStreamDecryptor, createSealedStreamRelay, assertReportDataBinding };`)(require);

const bytes = (hex) => new Uint8Array(Buffer.from(hex.replace(/^0x/, ""), "hex"));
const clientSecretKey = bytes(vectors.clientSecretKey);
const options = { clientSecretKey, expectedEnclavePubkey: vectors.enclavePubkey, expectedRequestId: vectors.requestId };
const open = (wireText, extra) => timp.openSealedResponse({ ...options, ...extra, wireText });
const decryptor = () => new timp.E2eeStreamDecryptor(options);
const event = (content, outer = {}) => JSON.stringify({ id: "c", model: "m", choices: [{ index: 0, delta: { content }, finish_reason: null, ...outer }] });

function relayAll(events) {
  const relay = timp.createSealedStreamRelay(decryptor());
  const chunks = [];
  let done = false;
  for (const data of events) {
    const result = relay.push(data);
    chunks.push(...result.chunks);
    done = result.done;
  }
  return { chunks, done };
}

test("seals a v2 request with its type, and the settings only inside", () => {
  const clientKeyPair = timp.nacl.box.keyPair.fromSecretKey(clientSecretKey);
  const sealed = timp.sealE2eeRequest({ enclavePubkey: vectors.enclavePubkey, clientKeyPair, messages: [{ role: "user", content: "hi" }], tools: [{ type: "function" }], toolChoice: "auto" });
  const token = sealed.messages[0].content;
  assert.match(token, /^TIMP-E2EE-v2:/);
  const envelope = JSON.parse(Buffer.from(token.slice("TIMP-E2EE-v2:".length), "base64url"));
  assert.equal(envelope.v, 2);
  const ct = Buffer.from(envelope.ct, "base64url");
  const inner = JSON.parse(Buffer.from(timp.nacl.box.open(ct.subarray(24), ct.subarray(0, 24), bytes(envelope.cpk), bytes(vectors.enclaveSecretKey))));
  assert.deepEqual([inner.v, inner.type, inner.rid, inner.tool_choice, inner.tools.length], [2, "request", sealed.requestId, "auto", 1]);

  // The box key serves both directions: an echoed request must not open as an answer.
  const echo = "TIMP-E2EE-v2:" + Buffer.from(JSON.stringify({ v: 2, epk: vectors.enclavePubkey, ct: envelope.ct })).toString("base64url");
  assert.throws(() => open(echo, { expectedRequestId: sealed.requestId }), /not a response/);
});

test("opens a Python answer and refuses wrong type, rid, version and a missing finish_reason", () => {
  const answer = open(vectors.response);
  assert.equal(answer.content, "hello é \u{1F600}");
  assert.equal(answer.finish_reason, "tool_calls");
  assert.throws(() => open(vectors.chunkAsResponse), /not a response/);
  assert.throws(() => open(vectors.responseWrongRid), /request_id/);
  assert.throws(() => open(vectors.responseNoRid), /request_id/);
  assert.throws(() => open(vectors.response, { expectedRequestId: undefined }), /request_id/);
  assert.throws(() => open(vectors.responseNoFinish), /finish_reason/);
  assert.throws(() => open(vectors.v1Prefix), /not a TIMP-E2EE-v2|wireText/);
  assert.throws(() => open(vectors.v1Envelope), /version/);
});

test("takes a whole stream's finish_reason from inside the seal only", () => {
  const [first, second, final] = vectors.stream;
  const { chunks, done } = relayAll([
    event(first, { finish_reason: "length" }),
    JSON.stringify({ choices: [{ index: 0, delta: { tool_calls: [{ forged: true }] }, finish_reason: "length" }] }),
    event(second),
    JSON.stringify({ usage: { total_tokens: 3 }, choices: [{ index: 0, delta: { content: "" }, finish_reason: "length" }] }),
    event(final, { finish_reason: "stop" }),
    "[DONE]",
  ]);
  assert.equal(done, true);
  assert.deepEqual(chunks.map((c) => c.choices[0]?.finish_reason), [null, null, undefined, "tool_calls"]);
  assert.deepEqual(chunks.map((c) => c.choices[0]?.delta), [{ reasoning_content: "thought" }, { content: "hello é \u{1F600}" }, undefined, {}]);
});

test("refuses cut, reordered, padded and mistyped streams", () => {
  const [first, second, final] = vectors.stream;
  const cases = [
    [[event(first), event(second), "[DONE]"], /cut/],
    [["[DONE]"], /cut/],
    [[event(first), event(final)], /sequence/],
    [[event(first), event(second), event(vectors.finalWrongCount)], /final chunk is invalid/],
    [[event(first), event(second), event(vectors.finalNoReason)], /final chunk is invalid/],
    [[event(first), event(second), event(final), event(vectors.afterFinal)], /after the final/],
    [[event(vectors.responseAsChunk)], /not a chunk/],
    [[event(vectors.chunkWrongRid)], /request_id/],
    [[event(vectors.chunkNoRid)], /request_id/],
    [[event(vectors.v1Envelope + "\n")], /version/],
    [[event(first), event(second), event(final), event("TIMP"), "[DONE]"], /incomplete/],
  ];
  for (const [events, error] of cases) assert.throws(() => relayAll(events), error);
});

test("binds the meter, TLS key, E2EE key and nonce into report_data", () => {
  const v = vectors.reportData;
  const good = {
    scheme: "timp.attest.v2",
    reportData: Buffer.concat([Buffer.from(v.hash, "hex"), Buffer.alloc(32)]),
    meterAddress: v.meterAddress,
    tlsSpkiSha256: Buffer.from(v.tlsSpkiSha256, "hex"),
    e2eePubkey: bytes(v.e2eePubkey),
    nonce: Buffer.from(v.nonce, "hex"),
  };
  timp.assertReportDataBinding(good);
  timp.assertReportDataBinding({ ...good, scheme: undefined });
  assert.throws(() => timp.assertReportDataBinding({ ...good, scheme: "timp.attest.v1" }), /scheme/);
  assert.throws(() => timp.assertReportDataBinding({ ...good, e2eePubkey: new Uint8Array(32).fill(9) }), /does not match/);
  const upper = Buffer.from(good.reportData);
  upper[63] = 1;
  assert.throws(() => timp.assertReportDataBinding({ ...good, reportData: upper }), /does not match/);
});
