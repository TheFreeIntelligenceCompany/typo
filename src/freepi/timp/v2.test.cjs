// TIMP-E2EE-v2 and timp.attest.v2, against vectors sealed by the Python implementation.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { createHash, createPrivateKey, generateKeyPairSync, sign: signData, X509Certificate } = require("node:crypto");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vectors = require("./v2-vectors.json");

// The same concatenation private.rs builds, without the one-request wrapper.
const source = `const nacl = (() => { const module = { exports: {} };\n${readFileSync(join(__dirname, "../../../vendor/tweetnacl/nacl-fast.js"), "utf8")}\nreturn module.exports; })();\n${readFileSync(join(__dirname, "UPSTREAM.js"), "utf8")}`;
const timp = new Function("require", `${source}\nreturn { nacl, post, repeatSealedSend, readSealedAnswer, verifyEnclaveAttestation, sealE2eeRequest, openSealedResponse, E2eeStreamDecryptor, createSealedStreamRelay, assertReportDataBinding };`)(require);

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

test("refuses chunks of another answer or of none", () => {
  const [first] = vectors.stream;
  assert.throws(() => relayAll([event(first), event(vectors.chunkOtherAnswer)]), /another answer/);
  assert.throws(() => relayAll([event(vectors.chunkNoAid)]), /another answer/);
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

test("takes a whole sealed response sent as a one-piece stream", () => {
  const frames = [
    event(vectors.response, { finish_reason: "length" }),
    JSON.stringify({ usage: { total_tokens: 3 }, choices: [{ index: 0, delta: {}, finish_reason: "stop" }] }),
    "[DONE]",
  ];
  const { chunks, done } = relayAll(frames);
  assert.equal(done, true);
  const answer = chunks.at(-1).choices[0];
  assert.equal(answer.finish_reason, "tool_calls");
  assert.equal(answer.delta.content, "hello é \u{1F600}");
  assert.equal(answer.delta.reasoning_content, "thought");
  assert.equal(answer.delta.tool_calls[0].index, 0);
  assert.equal(chunks[0].choices.length, 0);
  assert.equal(relayAll([event(vectors.response)]).done, false);
  assert.throws(() => relayAll([event(vectors.responseNoFinish), "[DONE]"]), /finish_reason/);
  assert.throws(() => relayAll([event(vectors.chunkAsResponse.replace("-CHUNK", "")), "[DONE]"]), /not a response/);
  assert.throws(() => relayAll([event(vectors.stream[0]), event(vectors.response), "[DONE]"]), /incomplete/);
});

test("gives a tool call from a sealed chunk its position as index", () => {
  const enclave = timp.nacl.box.keyPair.fromSecretKey(bytes(vectors.enclaveSecretKey));
  const client = timp.nacl.box.keyPair.fromSecretKey(clientSecretKey);
  const nonce = timp.nacl.randomBytes(24);
  const plain = Buffer.from(JSON.stringify({ type: "chunk", rid: vectors.requestId, aid: "a1", seq: 0, tool_calls: [{ id: "a" }, { id: "b" }] }));
  const ct = Buffer.concat([nonce, timp.nacl.box(plain, nonce, client.publicKey, enclave.secretKey)]).toString("base64url");
  const wire = "TIMP-E2EE-CHUNK-v2:" + Buffer.from(JSON.stringify({ v: 2, epk: vectors.enclavePubkey, ct })).toString("base64url") + "\n";
  const [chunk] = relayAll([event(wire)]).chunks;
  assert.deepEqual(chunk.choices[0].delta.tool_calls.map((c) => [c.index, c.id]), [[0, "a"], [1, "b"]]);
});

// A TDX v4 quote signed now, because the verifier picks the nonce. Only the certificates are fixed.
const chain = require("./v2-test-chain.json");
const sha256 = (...parts) => createHash("sha256").update(Buffer.concat(parts)).digest();
const sign = (key, data) => signData("sha256", data, { key, dsaEncoding: "ieee-p1363" });
const uint = (size, value) => {
  const out = Buffer.alloc(size);
  out.writeUIntLE(value, 0, size);
  return out;
};

function makeQuote(reportData, { tdDebug, qeDebug, mrsigner = "dc9e2a7c6f948f17474e34a7fc43ed030f7c1563f1babddf6340c82e0e54a8c5", isvProdId = 2 } = {}) {
  const header = Buffer.alloc(48);
  header.writeUInt16LE(4, 0);
  header.writeUInt16LE(2, 2);
  header.writeUInt32LE(0x81, 4);
  const body = Buffer.alloc(584);
  if (tdDebug) body[120] = 1;
  body.fill(0xaa, 136, 184);
  for (const [n, offset] of [328, 376, 424, 472].entries()) body.fill(0xb0 + n, offset, offset + 48);
  reportData.copy(body, 520);
  const signed = Buffer.concat([header, body]);

  const att = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const jwk = att.publicKey.export({ format: "jwk" });
  const attPublic = Buffer.concat([Buffer.from(jwk.x, "base64url"), Buffer.from(jwk.y, "base64url")]);
  const authData = Buffer.alloc(32, 7);
  const qeReport = Buffer.alloc(384);
  if (qeDebug) qeReport[48] = 2;
  Buffer.from(mrsigner, "hex").copy(qeReport, 128);
  qeReport.writeUInt16LE(isvProdId, 256);
  sha256(attPublic, authData).copy(qeReport, 320);
  const pem = Buffer.from(chain.leafCert + chain.rootCert);
  const certData = Buffer.concat([qeReport, sign(createPrivateKey(chain.leafKey), qeReport), uint(2, authData.length), authData, uint(2, 5), uint(4, pem.length), pem]);
  const signature = Buffer.concat([sign(att.privateKey, signed), attPublic, uint(2, 6), uint(4, certData.length), certData]);
  return Buffer.concat([signed, uint(4, signature.length), signature]);
}

const pin = (byte) => byte.repeat(48);

function attest({ quote, report = {}, policy = {} } = {}) {
  const tls = Buffer.alloc(32, 0x22);
  const meter = "0x" + "11".repeat(20);
  const e2ee = Buffer.alloc(32, 0x44);
  return timp.verifyEnclaveAttestation(
    {
      enclaveUrl: "https://enclave.example",
      expectedMrtd: [pin("aa")],
      expectedRtmr0: [pin("b0")],
      expectedRtmr1: [pin("b1")],
      expectedRtmr2: [pin("b2")],
      expectedRtmr3: [pin("b3")],
      trustedRootFingerprints: [new X509Certificate(chain.rootCert).fingerprint256],
      ...policy,
    },
    async (_url, nonceHex) => {
      const hash = sha256(Buffer.from("timp.attest.v2\0"), Buffer.from(meter.slice(2), "hex"), tls, e2ee, Buffer.from(nonceHex, "hex"));
      return {
        peerTlsSpkiSha256: tls,
        report: {
          meter_address: meter,
          tls_pubkey_sha256: "0x" + tls.toString("hex"),
          e2ee_x25519_pubkey: "0x" + e2ee.toString("hex"),
          report_data_scheme: "timp.attest.v2",
          tdx_quote: makeQuote(Buffer.concat([hash, Buffer.alloc(32)]), quote).toString("hex"),
          ...report,
        },
      };
    },
  );
}

test("accepts a good quote and refuses a bad one", async () => {
  assert.equal((await attest()).e2eePubkeyHex, "0x" + "44".repeat(32));
  await assert.rejects(attest({ quote: { tdDebug: true } }), /TD in debug mode/);
  await assert.rejects(attest({ quote: { mrsigner: "00".repeat(32) } }), /quoting enclave/);
  await assert.rejects(attest({ quote: { isvProdId: 1 } }), /quoting enclave/);
  await assert.rejects(attest({ quote: { qeDebug: true } }), /quoting enclave is in debug/);
  await assert.rejects(attest({ policy: { expectedRtmr0: [pin("00")] } }), /RTMR0 mismatch/);
  await assert.rejects(attest({ report: { e2ee_x25519_pubkey: "0x" + "55".repeat(32) } }), /report_data does not match/);
});

const sse = (...events) => events.map((data) => `data: ${data}\n\n`).join("");
const reply = (body, status = 200, headers = {}) => new Response(body, { status, headers: { "content-type": "text/event-stream", ...headers } });
const whole = () => reply(sse(event(vectors.response), "[DONE]"));
// Sends the replies in turn, the last one again and again.
async function repeat(replies, { controller = new AbortController() } = {}) {
  const sent = [];
  const pauses = [];
  const output = [];
  const payload = JSON.stringify({ messages: "sealed once" });
  const promise = timp.repeatSealedSend({
    send: async () => {
      sent.push(payload);
      return replies[Math.min(sent.length, replies.length) - 1](controller);
    },
    read: (response) => timp.readSealedAnswer(response, {
      clientSecretKey,
      enclavePubkey: vectors.enclavePubkey,
      requestId: vectors.requestId,
      upstreamStream: true,
      signal: controller.signal,
      emit: (chunk) => output.push(chunk),
    }),
    pause: async (ms) => pauses.push(ms),
    signal: controller.signal,
    hasOutput: () => output.length > 0,
  });
  const [result] = await Promise.allSettled([promise]);
  return { ...result, sent, pauses, output };
}
const drop = () => {
  throw new TypeError("fetch failed");
};

test("sends the same bytes again after a network failure with no output", async () => {
  const brokenBody = () => reply(new ReadableStream({ start: (c) => c.error(new Error("reset")) }));
  const usageThenEnd = () => reply(sse(JSON.stringify({ usage: {}, choices: [] })));
  for (const failure of [drop, brokenBody, usageThenEnd, () => reply(""), () => reply("bad gateway", 502)]) {
    const run = await repeat([failure, whole]);
    assert.equal(run.status, "fulfilled");
    assert.equal(run.sent.length, 2);
    assert.equal(run.sent[0], run.sent[1]);
    assert.deepEqual(run.pauses, [1000]);
    assert.equal(run.output.at(-1).choices[0].finish_reason, "tool_calls");
  }
});

test("does not send again after output, a refusal, an unopenable answer or an abort", async () => {
  const cutAfterOutput = () => reply(sse(event(vectors.stream[0])));
  const cases = [
    [cutAfterOutput],
    [() => reply("no", 400)],
    [() => reply("no", 500)],
    [() => reply("no", 503, { "x-should-retry": "false" })],
    [() => reply(sse(event(vectors.responseNoFinish), "[DONE]"))],
    [() => reply(sse(event(vectors.chunkWrongRid)))],
    [() => reply(JSON.stringify({ choices: [{ message: { content: vectors.responseWrongRid } }] }), 200, { "content-type": "application/json" })],
    [(controller) => {
      controller.abort();
      return drop();
    }],
  ];
  for (const replies of cases) assert.equal((await repeat(replies)).sent.length, 1);
});

test("reports a part that fails verification before output as invalid, sent once", async () => {
  for (const part of [vectors.chunkWrongRid, vectors.chunkNoAid, vectors.v1Envelope + "\n"]) {
    const run = await repeat([() => reply(sse(event(part), "[DONE]"))]);
    assert.deepEqual([run.value?.kind, run.sent.length, run.output.length], ["invalid", 1, 0]);
  }
});

test("gives up after three attempts with the last error", async () => {
  const dropped = await repeat([drop]);
  assert.equal(dropped.sent.length, 3);
  assert.deepEqual(dropped.pauses, [1000, 3000]);
  assert.match(dropped.reason.message, /fetch failed/);
  const down = await repeat([() => reply("down", 503)]);
  assert.equal(down.sent.length, 3);
  assert.deepEqual([down.value.kind, down.value.status, down.value.text], ["error", 503, "down"]);
});

test("post returns the reply, refuses redirects and reports a broken body", async (t) => {
  const server = require("node:http").createServer(async (req, res) => {
    let body = "";
    for await (const part of req) body += part;
    if (req.url === "/moved") return res.writeHead(307, { location: "/ok" }).end();
    res.writeHead(req.url === "/ok" ? 200 : 503, { "content-type": "text/plain", "x-should-retry": "false" });
    if (req.url === "/cut") return res.write("part", () => res.destroy());
    res.end(body);
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  t.after(() => server.close());
  const send = (path) => timp.post(`http://127.0.0.1:${server.address().port}${path}`, { headers: {}, body: "é", signal: AbortSignal.timeout(5000) });
  const ok = await send("/ok");
  assert.deepEqual([ok.status, ok.headers.get("x-should-retry"), await ok.text()], [200, "false", "é"]);
  assert.equal((await send("/other")).status, 503);
  await assert.rejects(send("/moved"), /redirected/);
  await assert.rejects((await send("/cut")).text());
});
