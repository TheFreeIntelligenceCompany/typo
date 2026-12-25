/* Copyright (c) 2026 DappHero Corp / Dennison Bertram. MIT License. Upstream functions from free-pi-cli 0.6.41 dist/main-0j3w064b.js:12576-13038, 13039-13112, 13113-13405.
   Changed here for TIMP-E2EE-v2 and timp.attest.v2; see README.md. */
const import_tweetnacl = { default: nacl };
const { createHash: createHash5, createPublicKey, randomBytes, timingSafeEqual, verify: cryptoVerify, X509Certificate } = require("node:crypto");
const { createServer, request: httpRequest } = require("node:http");
const { request: httpsRequest } = require("node:https");
const { Readable } = require("node:stream");
const { setTimeout: delay } = require("node:timers/promises");
const { connect: tlsConnect } = require("node:tls");
const AD_CONTEXT_HEADER = "x-ad-context";
const AD_CONTEXT_OPT_OUT = "none";
var E2EE_PREFIX = "TIMP-E2EE-v2:";
var E2EE_CHUNK_PREFIX = "TIMP-E2EE-CHUNK-v2:";
var E2EE_VERSION = 2;
var TDX_TEE_TYPE = 129;
var TDX_ATT_KEY_ECDSA_P256 = 2;
// Intel's TD quoting enclave: https://api.trustedservices.intel.com/tdx/certification/v4/qe/identity
var TD_QE_MRSIGNER = "dc9e2a7c6f948f17474e34a7fc43ed030f7c1563f1babddf6340c82e0e54a8c5";
var TD_QE_ISVPRODID = 2;
var INTEL_SGX_ROOT_CA_SHA256 = "44a0196b2b99f889b8e149e95b807a350e7424964399e885a7cbb8ccfab674d3";
var P256_SPKI_PREFIX = Buffer.from("3059301306072a8648ce3d020106082a8648ce3d03010703420004", "hex");
var MAX_LOCAL_BODY_BYTES = 8 * 1024 * 1024;
var MAX_UPSTREAM_RESPONSE_BYTES = 64 * 1024 * 1024;
var MAX_SSE_LINE_BYTES = 2 * 1024 * 1024;
function generateX25519KeyPair() {
  return import_tweetnacl.default.box.keyPair();
}
function parseX25519Pubkey(raw) {
  if (raw instanceof Uint8Array) {
    if (raw.length !== 32) {
      throw new Error(`expected 32-byte X25519 public key, got ${raw.length}`);
    }
    return raw;
  }
  const cleaned = raw.trim().replace(/^0x/i, "");
  if (!/^[0-9a-fA-F]{64}$/.test(cleaned)) {
    throw new Error(`expected 32-byte hex X25519 public key, got ${cleaned.length / 2} bytes`);
  }
  return new Uint8Array(Buffer.from(cleaned, "hex"));
}
function formatX25519Pubkey(pubkey) {
  if (pubkey.length !== 32) {
    throw new Error(`expected 32-byte X25519 public key, got ${pubkey.length}`);
  }
  return "0x" + Buffer.from(pubkey).toString("hex");
}
function b64uEncode(raw) {
  const buf = typeof raw === "string" ? Buffer.from(raw, "utf8") : Buffer.from(raw);
  return buf.toString("base64url");
}
function b64uDecode(text) {
  return Buffer.from(text.trim(), "base64url");
}
function normalizeHex(value) {
  return value.trim().toLowerCase().replace(/^0x/, "");
}
function bytesEqual(a, b) {
  if (a.length !== b.length)
    return false;
  return timingSafeEqual(a, b);
}
function sealE2eeRequest(opts) {
  const encPub = parseX25519Pubkey(opts.enclavePubkey);
  const rid = opts.requestId ?? randomBytes(16).toString("hex");
  const inner = {
    v: E2EE_VERSION,
    type: "request",
    rid,
    messages: opts.messages.map((m) => ({ ...m }))
  };
  if (opts.tools !== undefined)
    inner.tools = opts.tools.map((t) => ({ ...t }));
  if (opts.toolChoice !== undefined)
    inner.tool_choice = opts.toolChoice;
  if (opts.parallelToolCalls !== undefined)
    inner.parallel_tool_calls = Boolean(opts.parallelToolCalls);
  if (opts.temperature !== undefined)
    inner.temperature = Number(opts.temperature);
  if (opts.maxTokens !== undefined)
    inner.max_tokens = Math.trunc(Number(opts.maxTokens));
  if (opts.cacheSalt !== undefined)
    inner.cache_salt = String(opts.cacheSalt);
  const plaintext = new Uint8Array(Buffer.from(JSON.stringify(inner), "utf8"));
  const nonce = import_tweetnacl.default.randomBytes(import_tweetnacl.default.box.nonceLength);
  const cipher = import_tweetnacl.default.box(plaintext, nonce, encPub, opts.clientKeyPair.secretKey);
  const sealed = new Uint8Array(nonce.length + cipher.length);
  sealed.set(nonce, 0);
  sealed.set(cipher, nonce.length);
  const envelope = {
    v: E2EE_VERSION,
    cpk: formatX25519Pubkey(opts.clientKeyPair.publicKey),
    ct: b64uEncode(sealed)
  };
  const token = E2EE_PREFIX + b64uEncode(JSON.stringify(envelope));
  return {
    messages: [{ role: "user", content: token }],
    requestId: rid
  };
}
function openE2eePayload(opts) {
  const expectedPub = parseX25519Pubkey(opts.expectedEnclavePubkey);
  const trimmed = opts.wireText.trim();
  let encoded;
  if (trimmed.startsWith(E2EE_CHUNK_PREFIX)) {
    encoded = trimmed.slice(E2EE_CHUNK_PREFIX.length);
  } else if (trimmed.startsWith(E2EE_PREFIX)) {
    encoded = trimmed.slice(E2EE_PREFIX.length);
  } else {
    throw new Error("wireText is not a TIMP-E2EE-v2 envelope");
  }
  const envelope = JSON.parse(b64uDecode(encoded).toString("utf8"));
  if (envelope.v !== E2EE_VERSION) {
    throw new Error(`unsupported TIMP-E2EE version: ${String(envelope.v)}`);
  }
  if (typeof envelope.epk !== "string" || typeof envelope.ct !== "string") {
    throw new Error("TIMP-E2EE envelope missing epk or ct");
  }
  const senderPub = parseX25519Pubkey(envelope.epk);
  if (!bytesEqual(senderPub, expectedPub)) {
    throw new Error("TIMP-E2EE enclave public key mismatch");
  }
  const sealed = new Uint8Array(b64uDecode(envelope.ct));
  if (sealed.length <= import_tweetnacl.default.box.nonceLength) {
    throw new Error("TIMP-E2EE ciphertext truncated");
  }
  const nonce = sealed.subarray(0, import_tweetnacl.default.box.nonceLength);
  const cipher = sealed.subarray(import_tweetnacl.default.box.nonceLength);
  const plaintext = import_tweetnacl.default.box.open(cipher, nonce, expectedPub, opts.clientSecretKey);
  if (!plaintext) {
    throw new Error("TIMP-E2EE decryption failed (authentication tag mismatch)");
  }
  const opened = JSON.parse(Buffer.from(plaintext).toString("utf8"));
  // One box key serves both directions, so only the sealed type says what this is.
  const expectedType = opts.expectedType;
  if (expectedType !== "response" && expectedType !== "chunk") {
    throw new Error("TIMP-E2EE expected type is missing");
  }
  if (opened?.type !== expectedType) {
    throw new Error(`TIMP-E2EE message is not a ${expectedType}`);
  }
  if (typeof opts.expectedRequestId !== "string" || !opts.expectedRequestId || opened.rid !== opts.expectedRequestId) {
    throw new Error(`TIMP-E2EE request_id mismatch: expected ${JSON.stringify(opts.expectedRequestId)}, got ${JSON.stringify(opened.rid)}`);
  }
  if (expectedType === "chunk" && (!Number.isInteger(opts.expectedSeq) || opened.seq !== opts.expectedSeq)) {
    throw new Error(`TIMP-E2EE chunk sequence mismatch: expected ${opts.expectedSeq}, got ${JSON.stringify(opened.seq)}`);
  }
  return opened;
}

// The answer broke off before it was complete. Only this kind of failure may be asked for again.
class TimpIncompleteError extends Error {}
class RedirectError extends Error {}
function brokenRead(err) {
  throw new TimpIncompleteError(`TIMP upstream connection broke: ${err instanceof Error ? err.message : String(err)}`);
}
class E2eeStreamDecryptor {
  nextSeq = 0;
  finishReason = null;
  answerId = null;
  expectedPub;
  clientSecretKey;
  expectedRequestId;
  constructor(opts) {
    this.clientSecretKey = opts.clientSecretKey;
    this.expectedPub = parseX25519Pubkey(opts.expectedEnclavePubkey);
    this.expectedRequestId = opts.expectedRequestId;
  }
  openChunk(wireText) {
    if (this.finishReason !== null) throw new Error("TIMP-E2EE chunk after the final chunk");
    const opened = openE2eePayload({
      clientSecretKey: this.clientSecretKey,
      expectedEnclavePubkey: this.expectedPub,
      wireText,
      expectedRequestId: this.expectedRequestId,
      expectedType: "chunk",
      expectedSeq: this.nextSeq
    });
    const { aid } = opened;
    if (typeof aid !== "string" || !aid || (this.answerId !== null && aid !== this.answerId)) {
      throw new Error("TIMP-E2EE chunk belongs to another answer");
    }
    this.answerId = aid;
    if (opened.final === true) {
      if (opened.chunks !== this.nextSeq + 1 || typeof opened.finish_reason !== "string") {
        throw new Error("TIMP-E2EE final chunk is invalid");
      }
      this.finishReason = opened.finish_reason;
    }
    this.nextSeq += 1;
    return opened;
  }
  finish() {
    if (this.finishReason === null) throw new TimpIncompleteError("TIMP-E2EE stream was cut: the final chunk is missing");
    return this.finishReason;
  }
}
// The only fields taken from outside the seal. Content, tool calls and finish_reason never are.
function outerMetadata(source) {
  const meta = {};
  for (const key of ["id", "object", "created", "model", "usage"]) {
    if (source[key] !== undefined) meta[key] = source[key];
  }
  return meta;
}
function indexToolCalls(toolCalls) {
  return toolCalls.map((call, index) => ({ index, ...typeof call === "object" && call !== null ? call : {} }));
}
function plainDelta(opened) {
  const delta = {};
  if (typeof opened.content === "string") delta.content = opened.content;
  if (typeof opened.reasoning_content === "string") delta.reasoning_content = opened.reasoning_content;
  if (Array.isArray(opened.tool_calls)) delta.tool_calls = indexToolCalls(opened.tool_calls);
  return delta;
}
// Turns upstream SSE data into plaintext chunks. push() returns what may be forwarded and
// throws rather than let a cut or altered answer end normally.
function createSealedStreamRelay(decryptor) {
  let pendingEnvelope = "";
  let pendingMeta = {};
  return {
    hasPartialEnvelope: () => pendingEnvelope.length > 0,
    push(dataStr) {
      if (dataStr === "[DONE]") {
        // `timp up` answers a sealed streaming request in one piece: a whole sealed response.
        if (decryptor.nextSeq === 0 && pendingEnvelope.startsWith(E2EE_PREFIX)) {
          const opened = openSealedResponse({
            clientSecretKey: decryptor.clientSecretKey,
            expectedEnclavePubkey: decryptor.expectedPub,
            expectedRequestId: decryptor.expectedRequestId,
            wireText: pendingEnvelope
          });
          pendingEnvelope = "";
          return {
            done: true,
            chunks: [{ ...pendingMeta, choices: [{ index: 0, delta: plainDelta(opened), finish_reason: opened.finish_reason }] }]
          };
        }
        if (pendingEnvelope) throw new TimpIncompleteError("TIMP encrypted stream ended incomplete");
        decryptor.finish();
        return { done: true, chunks: [] };
      }
      let parsed;
      try {
        parsed = JSON.parse(dataStr);
      } catch {
        return { done: false, chunks: [] };
      }
      const choices = parsed?.choices;
      const wireDelta = choices?.[0]?.delta?.content;
      if (typeof wireDelta !== "string" || !wireDelta) {
        if (!parsed?.usage) return { done: false, chunks: [] };
        return { done: false, chunks: [{ ...outerMetadata(parsed), choices: [] }] };
      }
      pendingEnvelope += wireDelta;
      pendingMeta = outerMetadata(parsed);
      if (Buffer.byteLength(pendingEnvelope, "utf8") > MAX_SSE_LINE_BYTES) {
        throw new Error("TIMP encrypted chunk exceeded limit");
      }
      const envelopes = pendingEnvelope.split("\n");
      pendingEnvelope = envelopes.pop() ?? "";
      const chunks = [];
      for (const envelope of envelopes) {
        if (!envelope.trim()) continue;
        const opened = decryptor.openChunk(envelope);
        chunks.push({
          ...outerMetadata(parsed),
          choices: [{ index: 0, delta: plainDelta(opened), finish_reason: opened.final === true ? opened.finish_reason : null }]
        });
      }
      return { done: false, chunks };
    }
  };
}
// Opens a non-streamed sealed answer. finish_reason comes only from inside the seal.
function openSealedResponse(opts) {
  const opened = openE2eePayload({ ...opts, expectedType: "response" });
  if (typeof opened.finish_reason !== "string") {
    throw new Error("TIMP-E2EE response has no sealed finish_reason");
  }
  return opened;
}
function parseTdxQuoteBody(quoteBytes) {
  if (quoteBytes.length < 48) {
    throw new Error(`TDX quote too short for header (${quoteBytes.length} bytes)`);
  }
  const version = quoteBytes.readUInt16LE(0);
  const teeType = quoteBytes.readUInt32LE(4);
  if (version !== 4 && version !== 5) {
    throw new Error(`unsupported TDX quote version ${version}; expected 4 or 5`);
  }
  if (teeType !== TDX_TEE_TYPE) {
    throw new Error(`unexpected quote TEE type 0x${teeType.toString(16)}; expected Intel TDX 0x81`);
  }
  let bodyOffset;
  let bodySize;
  if (version === 4) {
    bodyOffset = 48;
    bodySize = 584;
  } else {
    if (quoteBytes.length < 54) {
      throw new Error("TDX quote v5 too short for body descriptor");
    }
    const bodyType = quoteBytes.readUInt16LE(48);
    bodySize = quoteBytes.readUInt32LE(50);
    if (bodyType !== 2 && bodyType !== 3 || bodySize < 584) {
      throw new Error(`unsupported TDX quote v5 body_type=${bodyType} body_size=${bodySize}`);
    }
    bodyOffset = 54;
  }
  const sigLenOffset = bodyOffset + bodySize;
  if (quoteBytes.length < sigLenOffset + 4) {
    throw new Error(`TDX quote truncated before signature length (${quoteBytes.length} bytes)`);
  }
  const sigLen = quoteBytes.readUInt32LE(sigLenOffset);
  if (sigLen === 0 || quoteBytes.length < sigLenOffset + 4 + sigLen) {
    throw new Error(`TDX quote signature missing or truncated (sig_len=${sigLen})`);
  }
  const body = quoteBytes.subarray(bodyOffset, bodyOffset + bodySize);
  return {
    version,
    teeType,
    mrtd: body.subarray(136, 184).toString("hex"),
    rtmr0: body.subarray(328, 376).toString("hex"),
    rtmr1: body.subarray(376, 424).toString("hex"),
    rtmr2: body.subarray(424, 472).toString("hex"),
    rtmr3: body.subarray(472, 520).toString("hex"),
    reportData: Buffer.from(body.subarray(520, 584))
  };
}
function verifyTdxQuoteSignature(quoteBytes, opts = {}) {
  parseTdxQuoteBody(quoteBytes);
  const version = quoteBytes.readUInt16LE(0);
  const attKeyType = quoteBytes.readUInt16LE(2);
  if (attKeyType !== TDX_ATT_KEY_ECDSA_P256) {
    throw new Error(`unsupported TDX attestation key type ${attKeyType}; expected ECDSA-P256 (2)`);
  }
  const bodyOffset = version === 4 ? 48 : 54;
  const bodySize = version === 4 ? 584 : quoteBytes.readUInt32LE(50);
  const sigLenOffset = bodyOffset + bodySize;
  const sigLen = quoteBytes.readUInt32LE(sigLenOffset);
  if (sigLen < 134) {
    throw new Error(`TDX quote signature data too short (${sigLen} bytes)`);
  }
  if (quoteBytes[bodyOffset + 120] & 1) {
    throw new Error("TDX quote is from a TD in debug mode");
  }
  const sigData = quoteBytes.subarray(sigLenOffset + 4, sigLenOffset + 4 + sigLen);
  const quoteSig = sigData.subarray(0, 64);
  const attPubKey = sigData.subarray(64, 128);
  const certDataType = sigData.readUInt16LE(128);
  const certDataSize = sigData.readUInt32LE(130);
  if (134 + certDataSize > sigData.length) {
    throw new Error("TDX quote certification data truncated");
  }
  const attKeyObj = createPublicKey({
    key: Buffer.concat([P256_SPKI_PREFIX, attPubKey]),
    format: "der",
    type: "spki"
  });
  const signedQuotePayload = quoteBytes.subarray(0, sigLenOffset);
  if (!cryptoVerify("sha256", signedQuotePayload, { key: attKeyObj, dsaEncoding: "ieee-p1363" }, quoteSig)) {
    throw new Error("TDX quote ECDSA signature verification failed");
  }
  if (certDataType !== 6) {
    throw new Error(`unsupported TDX certification data type ${certDataType}; expected QE Report Certification Data (6)`);
  }
  const certData = sigData.subarray(134, 134 + certDataSize);
  if (certData.length < 450) {
    throw new Error("TDX QE report certification data too short");
  }
  const qeReport = certData.subarray(0, 384);
  const qeReportSig = certData.subarray(384, 448);
  if (qeReport.subarray(128, 160).toString("hex") !== TD_QE_MRSIGNER || qeReport.readUInt16LE(256) !== TD_QE_ISVPRODID) {
    throw new Error("TDX QE report is not from Intel's TD quoting enclave");
  }
  if (qeReport[48] & 2) {
    throw new Error("TDX quoting enclave is in debug mode");
  }
  const qeAuthSize = certData.readUInt16LE(448);
  const innerOff = 450 + qeAuthSize;
  if (innerOff + 6 > certData.length) {
    throw new Error("TDX QE auth data truncated");
  }
  const qeAuthData = certData.subarray(450, innerOff);
  const expectedQeReportData = createHash5("sha256").update(attPubKey).update(qeAuthData).digest();
  if (!bytesEqual(qeReport.subarray(320, 352), expectedQeReportData)) {
    throw new Error("TDX QE report_data does not match SHA256(attestation_pubkey || qe_auth_data)");
  }
  const innerType = certData.readUInt16LE(innerOff);
  const innerSize = certData.readUInt32LE(innerOff + 2);
  if (innerType !== 5 || innerOff + 6 + innerSize > certData.length) {
    throw new Error(`unsupported or truncated TDX PCK cert data (type=${innerType})`);
  }
  const pemText = certData.subarray(innerOff + 6, innerOff + 6 + innerSize).toString("utf8");
  const pemBlocks = pemText.match(/-----BEGIN CERTIFICATE-----[\s\S]+?-----END CERTIFICATE-----/g) ?? [];
  if (pemBlocks.length < 2) {
    throw new Error(`TDX PCK certificate chain incomplete (${pemBlocks.length} certs)`);
  }
  const certs = pemBlocks.map((pem) => new X509Certificate(pem));
  const nowMs = (opts.now ?? new Date).getTime();
  for (let i = 0;i < certs.length; i++) {
    const c = certs[i];
    if (nowMs < c.validFromDate.getTime() || nowMs > c.validToDate.getTime()) {
      throw new Error(`TDX certificate chain[${i}] expired or not yet valid`);
    }
  }
  if (!cryptoVerify("sha256", qeReport, { key: certs[0].publicKey, dsaEncoding: "ieee-p1363" }, qeReportSig)) {
    throw new Error("TDX QE report signature verification failed against PCK leaf certificate");
  }
  for (let i = 0;i < certs.length - 1; i++) {
    if (!certs[i].verify(certs[i + 1].publicKey)) {
      throw new Error(`TDX certificate chain verification failed at link ${i} -> ${i + 1}`);
    }
  }
  const root = certs[certs.length - 1];
  if (!root.verify(root.publicKey)) {
    throw new Error("TDX root CA certificate self-signature verification failed");
  }
  const trustedRoots = new Set((opts.trustedRootFingerprints ?? [INTEL_SGX_ROOT_CA_SHA256]).map((fp) => fp.replace(/:/g, "").toLowerCase()));
  const rootFp = root.fingerprint256.replace(/:/g, "").toLowerCase();
  if (!trustedRoots.has(rootFp)) {
    throw new Error(`TDX root CA fingerprint untrusted: ${rootFp}`);
  }
}
function computeAttestationReportData(meterAddress, tlsSpkiSha256, e2eePubkey, nonce) {
  const meterHex = normalizeHex(meterAddress);
  if (!/^[0-9a-f]{40}$/.test(meterHex)) {
    throw new Error(`invalid meter_address: ${meterAddress}`);
  }
  if (tlsSpkiSha256.length !== 32) {
    throw new Error(`invalid tls_spki_sha256 length: ${tlsSpkiSha256.length}`);
  }
  if (e2eePubkey.length !== 32) {
    throw new Error(`invalid e2ee_x25519_pubkey length: ${e2eePubkey.length}`);
  }
  if (nonce.length !== 32) {
    throw new Error(`invalid nonce length: ${nonce.length}`);
  }
  return createHash5("sha256").update(Buffer.from("timp.attest.v2\x00", "utf8")).update(Buffer.from(meterHex, "hex")).update(tlsSpkiSha256).update(e2eePubkey).update(nonce).digest();
}
// The E2EE key is trusted only through this hash in the quote's 64-byte report_data.
function assertReportDataBinding({ scheme, reportData, meterAddress, tlsSpkiSha256, e2eePubkey, nonce }) {
  if (scheme !== undefined && scheme !== "timp.attest.v2") {
    throw new Error(`TIMP attestation uses report_data_scheme ${String(scheme)}, not timp.attest.v2`);
  }
  const expected = Buffer.concat([computeAttestationReportData(meterAddress, tlsSpkiSha256, e2eePubkey, nonce), Buffer.alloc(32)]);
  if (!bytesEqual(reportData, expected)) {
    throw new Error("TIMP TDX quote report_data does not match (meter, live TLS SPKI, E2EE key, nonce)");
  }
}
async function fetchEnclaveAttestationDirect(enclaveUrl, nonceHex, timeoutMs = 15000) {
  const base = enclaveUrl.replace(/\/+$/, "");
  const target = new URL(`${base}/v1/attestation?nonce=${encodeURIComponent(nonceHex)}`);
  if (target.protocol !== "https:") {
    throw new Error(`TIMP enclave URL must use https:// (got ${target.protocol})`);
  }
  return await new Promise((resolve, reject) => {
    const port = target.port ? Number(target.port) : 443;
    let settled = false;
    const finish = (err, result) => {
      if (settled)
        return;
      settled = true;
      socket.destroy();
      if (err)
        reject(err);
      else
        resolve(result);
    };
    const socket = tlsConnect({
      host: target.hostname,
      port,
      servername: target.hostname,
      rejectUnauthorized: false
    }, () => {
      const peer = socket.getPeerCertificate(true);
      if (!peer || !peer.raw) {
        finish(new Error("TIMP enclave TLS handshake did not present a peer certificate"));
        return;
      }
      try {
        const x509 = new X509Certificate(peer.raw);
        const spkiDer = x509.publicKey.export({ type: "spki", format: "der" });
        peerTlsSpkiSha256 = createHash5("sha256").update(spkiDer).digest();
      } catch (err) {
        finish(err instanceof Error ? err : new Error(String(err)));
        return;
      }
      const hostHeader = target.port ? `${target.hostname}:${target.port}` : target.hostname;
      const reqHead = `GET ${target.pathname}${target.search} HTTP/1.1\r
` + `Host: ${hostHeader}\r
` + `Accept: application/json\r
` + `User-Agent: free-pi-cli-timp/1.0\r
` + `Connection: close\r
\r
`;
      socket.write(reqHead);
    });
    let peerTlsSpkiSha256;
    const chunks = [];
    let total = 0;
    socket.setTimeout(timeoutMs, () => finish(new Error("TIMP /v1/attestation timed out")));
    socket.on("error", (err) => finish(err));
    socket.on("data", (chunk) => {
      total += chunk.length;
      if (total > 2 * 1024 * 1024) {
        finish(new Error("TIMP attestation response exceeded 2 MiB"));
        return;
      }
      chunks.push(chunk);
    });
    socket.on("end", () => {
      if (!peerTlsSpkiSha256) {
        finish(new Error("TIMP enclave TLS connection closed before certificate extraction"));
        return;
      }
      const raw = Buffer.concat(chunks).toString("utf8");
      const sepIdx = raw.indexOf(`\r
\r
`);
      if (sepIdx === -1) {
        finish(new Error("TIMP /v1/attestation returned malformed HTTP response"));
        return;
      }
      const head = raw.slice(0, sepIdx);
      let body = raw.slice(sepIdx + 4);
      const statusMatch = /^HTTP\/\d\.\d\s+(\d{3})/.exec(head);
      const statusCode = statusMatch ? Number(statusMatch[1]) : 0;
      if (statusCode !== 200) {
        finish(new Error(`TIMP /v1/attestation returned HTTP ${statusCode}: ${body.slice(0, 200)}`));
        return;
      }
      if (/transfer-encoding:\s*chunked/i.test(head)) {
        const decoded = [];
        let pos = 0;
        while (pos < body.length) {
          const lineEnd = body.indexOf(`\r
`, pos);
          if (lineEnd === -1)
            break;
          const size = parseInt(body.slice(pos, lineEnd).split(";")[0].trim(), 16);
          if (!Number.isFinite(size) || size <= 0)
            break;
          pos = lineEnd + 2;
          decoded.push(body.slice(pos, pos + size));
          pos += size + 2;
        }
        body = decoded.join("");
      }
      try {
        const report = JSON.parse(body);
        finish(null, { report, peerTlsSpkiSha256 });
      } catch (err) {
        finish(err instanceof Error ? err : new Error(String(err)));
      }
    });
  });
}
async function verifyEnclaveAttestation(policy, fetcher = fetchEnclaveAttestationDirect) {
  const challenge = randomBytes(32);
  const { report, peerTlsSpkiSha256 } = await fetcher(policy.enclaveUrl, challenge.toString("hex"));
  const meterAddress = report.meter_address;
  if (typeof meterAddress !== "string" || !/^0x[0-9a-fA-F]{40}$/.test(meterAddress)) {
    throw new Error("TIMP attestation missing valid meter_address");
  }
  const reportedTls = report.tls_pubkey_sha256;
  const peerTlsHex = "0x" + peerTlsSpkiSha256.toString("hex");
  if (typeof reportedTls !== "string" || normalizeHex(reportedTls) !== normalizeHex(peerTlsHex)) {
    throw new Error(`TIMP attestation tls_pubkey_sha256 mismatch (live peer ${peerTlsHex})`);
  }
  const e2eePubRaw = report.e2ee_x25519_pubkey;
  if (typeof e2eePubRaw !== "string") {
    throw new Error("TIMP attestation missing e2ee_x25519_pubkey (enclave does not support TIMP-E2EE-v2)");
  }
  const e2eePubkeyHex = formatX25519Pubkey(parseX25519Pubkey(e2eePubRaw));
  const tdxQuoteRaw = report.tdx_quote;
  if (typeof tdxQuoteRaw !== "string" || !tdxQuoteRaw.trim()) {
    throw new Error("TIMP attestation missing tdx_quote");
  }
  const quoteBytes = Buffer.from(normalizeHex(tdxQuoteRaw), "hex");
  verifyTdxQuoteSignature(quoteBytes, { trustedRootFingerprints: policy.trustedRootFingerprints });
  const parsed = parseTdxQuoteBody(quoteBytes);
  assertReportDataBinding({
    scheme: report.report_data_scheme,
    reportData: parsed.reportData,
    meterAddress,
    tlsSpkiSha256: peerTlsSpkiSha256,
    e2eePubkey: parseX25519Pubkey(e2eePubkeyHex),
    nonce: challenge
  });
  if (policy.expectedMrtd && policy.expectedMrtd.length > 0) {
    const allowed = new Set(policy.expectedMrtd.map(normalizeHex));
    if (!allowed.has(parsed.mrtd)) {
      throw new Error(`TIMP TDX MRTD mismatch: got ${parsed.mrtd}`);
    }
  }
  for (const n of [0, 1, 2]) {
    const pins = policy[`expectedRtmr${n}`];
    if (pins && !pins.map(normalizeHex).includes(parsed[`rtmr${n}`])) {
      throw new Error(`TIMP TDX RTMR${n} mismatch: got ${parsed[`rtmr${n}`]}`);
    }
  }
  if (policy.expectedRtmr3 && policy.expectedRtmr3.length > 0) {
    const allowed = new Set(policy.expectedRtmr3.map(normalizeHex));
    if (!allowed.has(parsed.rtmr3)) {
      throw new Error(`TIMP TDX RTMR3 mismatch: got ${parsed.rtmr3}`);
    }
  }
  const modelId = typeof report.model_id === "string" ? report.model_id : "";
  if (policy.expectedModelId && modelId && modelId !== policy.expectedModelId) {
    throw new Error(`TIMP enclave model_id mismatch: expected ${policy.expectedModelId}, got ${modelId}`);
  }
  const gpu = report.gpu_evidence;
  const gpuCollected = Boolean(gpu && gpu.available === true && gpu.collected === true);
  return {
    enclaveUrl: policy.enclaveUrl.replace(/\/+$/, ""),
    modelId: modelId || policy.expectedModelId || "unknown",
    meterAddress,
    tlsSpkiSha256: peerTlsHex,
    e2eePubkeyHex,
    mrtd: parsed.mrtd,
    rtmr3: parsed.rtmr3,
    gpuEvidenceCollected: gpuCollected,
    verifiedAtIso: new Date().toISOString()
  };
}
function writeSseChunk(res, payload) {
  res.write(`data: ${JSON.stringify(payload)}

`);
}
function emitSynthesizedSse(res, opts) {
  res.writeHead(200, {
    "Content-Type": "text/event-stream; charset=utf-8",
    "Cache-Control": "no-cache",
    Connection: "keep-alive"
  });
  const created = Math.floor(Date.now() / 1000);
  if (opts.reasoningContent) {
    writeSseChunk(res, {
      id: opts.id,
      object: "chat.completion.chunk",
      created,
      model: opts.model,
      choices: [{ index: 0, delta: { role: "assistant", reasoning_content: opts.reasoningContent }, finish_reason: null }]
    });
  }
  if (opts.content) {
    writeSseChunk(res, {
      id: opts.id,
      object: "chat.completion.chunk",
      created,
      model: opts.model,
      choices: [{ index: 0, delta: { role: "assistant", content: opts.content }, finish_reason: null }]
    });
  }
  if (opts.toolCalls && opts.toolCalls.length > 0) {
    const indexed = indexToolCalls(opts.toolCalls);
    writeSseChunk(res, {
      id: opts.id,
      object: "chat.completion.chunk",
      created,
      model: opts.model,
      choices: [{ index: 0, delta: { role: "assistant", tool_calls: indexed }, finish_reason: null }]
    });
  }
  writeSseChunk(res, {
    id: opts.id,
    object: "chat.completion.chunk",
    created,
    model: opts.model,
    choices: [{ index: 0, delta: {}, finish_reason: opts.finishReason }],
    ...opts.usage ? { usage: opts.usage } : {}
  });
  res.write(`data: [DONE]

`);
  res.end();
}
async function readBodyLimited(req, maxBytes) {
  const chunks = [];
  let total = 0;
  for await (const chunk of req) {
    const buf = typeof chunk === "string" ? Buffer.from(chunk, "utf8") : chunk;
    total += buf.length;
    if (total > maxBytes) {
      throw new Error(`request body exceeded ${maxBytes} bytes`);
    }
    chunks.push(buf);
  }
  return Buffer.concat(chunks).toString("utf8");
}
function sendJsonError(res, status, code, message) {
  const body = JSON.stringify({ error: { code, message, type: "timp_e2ee_error" } });
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8" });
  res.end(body);
}
// Headers may come only with the first output. Node's fetch gives up on them after 300 s;
// node:http has no such limit, so only the caller's signal ends the wait.
function post(url, { headers, body, signal }) {
  return new Promise((resolve, reject) => {
    const send = new URL(url).protocol === "https:" ? httpsRequest : httpRequest;
    send(url, { method: "POST", headers: { ...headers, "Content-Length": Buffer.byteLength(body) }, signal }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400) {
        res.destroy();
        reject(new RedirectError("TIMP request was redirected"));
        return;
      }
      const empty = res.statusCode === 204 || res.statusCode === 205;
      if (empty) res.resume();
      resolve(new Response(empty ? null : Readable.toWeb(res), {
        status: res.statusCode,
        headers: Object.entries(res.headers).filter(([, value]) => typeof value === "string")
      }));
    }).on("error", reject).end(body);
  });
}
async function readResponseLimited(response, maxBytes) {
  if (!response.body) return Buffer.alloc(0);
  const reader = response.body.getReader();
  const chunks = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read().catch(brokenRead);
      if (done) break;
      size += value.byteLength;
      if (size > maxBytes) {
        await reader.cancel();
        throw new Error("TIMP upstream response exceeded limit");
      }
      chunks.push(Buffer.from(value));
    }
  } finally {
    reader.releaseLock();
  }
  return Buffer.concat(chunks, size);
}
function writeSseHead(res) {
  res.writeHead(200, {
    "Content-Type": "text/event-stream; charset=utf-8",
    "Cache-Control": "no-cache",
    Connection: "keep-alive"
  });
}
// Reads one upstream response. Stream chunks go to emit(); metadata waits for the first of them,
// so nothing is written while the request can still be repeated.
async function readSealedAnswer(response, { clientSecretKey, enclavePubkey, requestId, upstreamStream, signal, emit }) {
  const contentType = response.headers.get("content-type") ?? "";
  if (!response.ok) {
    const text = (await readResponseLimited(response, 1024 * 1024)).toString("utf8");
    return { kind: "error", status: response.status, contentType: contentType || "application/json; charset=utf-8", text };
  }
  if (upstreamStream && contentType.includes("text/event-stream") && response.body) {
    const relay = createSealedStreamRelay(new E2eeStreamDecryptor({
      clientSecretKey,
      expectedEnclavePubkey: enclavePubkey,
      expectedRequestId: requestId
    }));
    const reader = response.body.getReader();
    const onAbort = () => {
      reader.cancel().catch(() => {});
    };
    signal.addEventListener("abort", onAbort, { once: true });
    const decoder = new TextDecoder;
    let buffer = "";
    let upstreamBytes = 0;
    let finished = false;
    let started = false;
    const held = [];
    try {
      while (!signal.aborted && !finished) {
        const { done, value } = await reader.read().catch(brokenRead);
        if (done)
          break;
        upstreamBytes += value.byteLength;
        if (upstreamBytes > MAX_UPSTREAM_RESPONSE_BYTES) throw new Error("TIMP upstream stream exceeded limit");
        buffer += decoder.decode(value, { stream: true });
        if (Buffer.byteLength(buffer, "utf8") > MAX_SSE_LINE_BYTES && !buffer.includes("\n")) {
          throw new Error("TIMP SSE line exceeded limit");
        }
        const lines = buffer.split("\n");
        buffer = lines.pop() ?? "";
        for (const rawLine of lines) {
          if (Buffer.byteLength(rawLine, "utf8") > MAX_SSE_LINE_BYTES) {
            throw new Error("TIMP SSE line exceeded limit");
          }
          const line = rawLine.trim();
          if (!line.startsWith("data:"))
            continue;
          let relayed;
          try {
            relayed = relay.push(line.slice(5).trim());
          } catch (err) {
            if (started || err instanceof TimpIncompleteError) throw err;
            return { kind: "invalid", message: err instanceof Error ? err.message : String(err) };
          }
          for (const chunk of relayed.chunks) {
            held.push(chunk);
            started ||= chunk.choices.length > 0;
          }
          if (started || relayed.done) held.splice(0).forEach((chunk) => emit(chunk));
          if (relayed.done) {
            finished = true;
            break;
          }
        }
      }
      if (!finished) throw new TimpIncompleteError("TIMP encrypted stream ended incomplete");
    } finally {
      signal.removeEventListener("abort", onAbort);
      reader.cancel().catch(() => {});
    }
    return { kind: "stream" };
  }
  const raw = (await readResponseLimited(response, MAX_UPSTREAM_RESPONSE_BYTES)).toString("utf8");
  let respJson;
  try {
    respJson = JSON.parse(raw);
  } catch {
    throw new TimpIncompleteError("TIMP upstream response ended incomplete");
  }
  const content = respJson?.choices?.[0]?.message?.content;
  if (typeof content !== "string" || !content.startsWith(E2EE_PREFIX)) return { kind: "unencrypted" };
  try {
    const opened = openSealedResponse({
      clientSecretKey,
      expectedEnclavePubkey: enclavePubkey,
      wireText: content,
      expectedRequestId: requestId
    });
    return { kind: "sealed", respJson, opened };
  } catch (err) {
    return { kind: "invalid", message: err instanceof Error ? err.message : String(err) };
  }
}
// Sends at most three times, and only again after a network failure that left no output.
// send() must post the same sealed bytes every time.
async function repeatSealedSend({ send, read, pause, signal, hasOutput }) {
  for (let attempt = 0;; attempt++) {
    const last = attempt === 2;
    let response;
    try {
      response = await send();
      const gatewayDown = [502, 503, 504].includes(response.status) && response.headers.get("x-should-retry") !== "false";
      if (!gatewayDown || last || signal.aborted) return await read(response);
      await response.body?.cancel().catch(() => {});
    } catch (err) {
      const network = response
        ? response.ok && err instanceof TimpIncompleteError
        : !(err instanceof RedirectError);
      if (!network || last || signal.aborted || hasOutput()) throw err;
    }
    await pause(attempt === 0 ? 1000 : 3000);
    if (signal.aborted) throw new TimpIncompleteError("TIMP request was aborted");
  }
}
async function startTimpE2eeProxy(opts) {
  const localToken = randomBytes(24).toString("hex");
  const expectedAuth = Buffer.from(`Bearer ${localToken}`, "utf8");
  const clientKeyPair = generateX25519KeyPair();
  const sessionSalt = randomBytes(16).toString("hex");
  const targetByModel = new Map(opts.targets.map((t) => [t.modelId, t]));
  const proofByEnclave = new Map;
  const inflightAttestation = new Map;
  const upstreamUrl = opts.upstreamBaseUrl.replace(/\/+$/, "") + "/chat/completions";
  async function ensureVerified(target) {
    const key = target.enclaveUrl.replace(/\/+$/, "");
    let pending = inflightAttestation.get(key);
    if (!pending) {
      pending = verifyEnclaveAttestation({
        enclaveUrl: key,
        expectedModelId: target.modelId,
        expectedMrtd: target.expectedMrtd,
        expectedRtmr0: target.expectedRtmr0,
        expectedRtmr1: target.expectedRtmr1,
        expectedRtmr2: target.expectedRtmr2,
        expectedRtmr3: target.expectedRtmr3
      }).then((proof) => {
        proofByEnclave.set(key, proof);
        inflightAttestation.delete(key);
        return proof;
      }, (err) => {
        inflightAttestation.delete(key);
        throw err;
      });
      inflightAttestation.set(key, pending);
    }
    return pending;
  }
  const server = createServer(async (req, res) => {
    const ac = new AbortController;
    res.on("close", () => {
      if (!res.writableEnded)
        ac.abort();
    });
    try {
      const authHeader = Buffer.from(req.headers.authorization ?? "", "utf8");
      if (authHeader.length !== expectedAuth.length || !timingSafeEqual(authHeader, expectedAuth)) {
        sendJsonError(res, 401, "unauthorized", "invalid local TIMP proxy token");
        return;
      }
      if (req.method === "GET" && req.url === "/v1/timp/proof") {
        res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
        res.end(JSON.stringify({ proofs: [...proofByEnclave.values()] }));
        return;
      }
      if (req.method !== "POST" || req.url !== "/v1/chat/completions") {
        sendJsonError(res, 404, "not_found", "unsupported route on local TIMP E2EE proxy");
        return;
      }
      const rawBody = await readBodyLimited(req, MAX_LOCAL_BODY_BYTES);
      if (ac.signal.aborted)
        return;
      const body = JSON.parse(rawBody);
      const model = typeof body.model === "string" ? body.model : "";
      const target = targetByModel.get(model) ?? (opts.targets.length === 1 ? opts.targets[0] : undefined);
      if (!target) {
        sendJsonError(res, 400, "unknown_private_model", `no TIMP enclave configured for model ${model}`);
        return;
      }
      let proof;
      try {
        proof = await ensureVerified(target);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        sendJsonError(res, 502, "timp_attestation_failed", `TIMP enclave attestation failed (fail-closed; prompt not sent): ${msg}`);
        return;
      }
      if (ac.signal.aborted)
        return;
      const rawMessages = Array.isArray(body.messages) ? body.messages : [];
      if (rawMessages.length === 0) {
        sendJsonError(res, 400, "missing_messages", "messages array is required");
        return;
      }
      const { messages: sealedMessages, requestId } = sealE2eeRequest({
        enclavePubkey: proof.e2eePubkeyHex,
        clientKeyPair,
        messages: rawMessages,
        tools: Array.isArray(body.tools) ? body.tools : undefined,
        toolChoice: body.tool_choice,
        parallelToolCalls: typeof body.parallel_tool_calls === "boolean" ? body.parallel_tool_calls : undefined,
        temperature: typeof body.temperature === "number" ? body.temperature : undefined,
        maxTokens: typeof body.max_completion_tokens === "number" ? body.max_completion_tokens : typeof body.max_tokens === "number" ? body.max_tokens : undefined,
        cacheSalt: sessionSalt
      });
      const clientWantsStream = body.stream === true;
      const upstreamStream = Boolean(clientWantsStream && target.streamSupported);
      const upstreamBody = {
        model,
        messages: sealedMessages,
        stream: upstreamStream
      };
      if (typeof body.max_tokens === "number")
        upstreamBody.max_tokens = body.max_tokens;
      if (typeof body.max_completion_tokens === "number")
        upstreamBody.max_completion_tokens = body.max_completion_tokens;
      if (typeof body.temperature === "number")
        upstreamBody.temperature = body.temperature;
      if (upstreamStream && body.stream_options)
        upstreamBody.stream_options = body.stream_options;
      const upstreamToken = opts.getUpstreamToken();
      const headers = {
        "Content-Type": "application/json",
        Accept: upstreamStream ? "text/event-stream" : "application/json",
        ...opts.upstreamHeaders ?? {},
        [AD_CONTEXT_HEADER]: AD_CONTEXT_OPT_OUT,
        ...upstreamToken ? { Authorization: `Bearer ${upstreamToken}` } : {}
      };
      // Sealed once: a repeat must carry identical bytes, so the gateway can return the paid answer.
      const payload = JSON.stringify(upstreamBody);
      const answer = await repeatSealedSend({
        send: () => post(upstreamUrl, { headers, body: payload, signal: ac.signal }),
        read: (response) => readSealedAnswer(response, {
          clientSecretKey: clientKeyPair.secretKey,
          enclavePubkey: proof.e2eePubkeyHex,
          requestId,
          upstreamStream,
          signal: ac.signal,
          emit: (chunk) => {
            if (!res.headersSent) writeSseHead(res);
            writeSseChunk(res, chunk);
          }
        }),
        pause: (ms) => delay(ms, undefined, { signal: ac.signal }).catch(() => {}),
        signal: ac.signal,
        hasOutput: () => res.headersSent
      });
      if (answer.kind === "error") {
        res.writeHead(answer.status, { "Content-Type": answer.contentType });
        res.end(answer.text);
        return;
      }
      if (answer.kind === "stream") {
        if (!res.headersSent) writeSseHead(res);
        res.end(`data: [DONE]

`);
        return;
      }
      if (answer.kind === "unencrypted") {
        sendJsonError(res, 502, "timp_e2ee_unencrypted_response", "upstream did not return a TIMP-E2EE-v2 encrypted response");
        return;
      }
      if (answer.kind === "invalid") {
        sendJsonError(res, 502, "timp_e2ee_invalid_response", answer.message);
        return;
      }
      const { respJson, opened } = answer;
      const plainContent = typeof opened.content === "string" ? opened.content : "";
      const plainReasoning = typeof opened.reasoning_content === "string" ? opened.reasoning_content : undefined;
      const plainToolCalls = Array.isArray(opened.tool_calls) ? opened.tool_calls : undefined;
      const finishReason = opened.finish_reason;
      const usage = respJson.usage;
      if (clientWantsStream) {
        emitSynthesizedSse(res, {
          id: typeof respJson.id === "string" ? respJson.id : `chatcmpl-${requestId}`,
          model: typeof respJson.model === "string" ? respJson.model : model,
          content: plainContent,
          reasoningContent: plainReasoning,
          toolCalls: plainToolCalls,
          finishReason,
          usage
        });
        return;
      }
      const decryptedResponse = {
        ...outerMetadata(respJson),
        choices: [
          {
            index: 0,
            message: {
              role: "assistant",
              content: plainContent,
              ...plainReasoning !== undefined ? { reasoning_content: plainReasoning } : {},
              ...plainToolCalls !== undefined ? { tool_calls: plainToolCalls } : {}
            },
            finish_reason: finishReason
          }
        ]
      };
      res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
      res.end(JSON.stringify(decryptedResponse));
    } catch (err) {
      if (!res.headersSent) {
        const msg = err instanceof Error ? err.message : String(err);
        const incomplete = err instanceof TimpIncompleteError;
        sendJsonError(res, incomplete ? 502 : 500, incomplete ? "timp_e2ee_incomplete" : "timp_e2ee_proxy_error", msg);
      } else if (!res.writableEnded) {
        res.end();
      }
    }
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      server.off("error", reject);
      resolve();
    });
  });
  server.unref();
  const addr = server.address();
  return {
    baseUrl: `http://127.0.0.1:${addr.port}/v1`,
    localToken,
    getVerifiedProofs: () => [...proofByEnclave.values()],
    close: () => new Promise((resolve) => {
      server.close(() => {
        clientKeyPair.secretKey.fill(0);
        resolve();
      });
    })
  };
}
