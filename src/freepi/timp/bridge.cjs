/* One-request wrapper around the published FreePi TIMP E2EE proxy. */
"use strict";

const MAX_STDIN = 8 * 1024 * 1024;
const MAX_OUTPUT = 32 * 1024 * 1024;
const { once } = require("node:events");
const { request: httpRequest } = require("node:http");
const { Readable } = require("node:stream");
const ALLOWED_HEADERS = new Set([
  "x-session-id",
  "x-client-version",
  "x-freepi-subagent",
]);

function fail(code) {
  process.stderr.write(`${code}\n`);
  process.exitCode = 1;
}

async function readStdin() {
  const chunks = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    if (size > MAX_STDIN) throw new Error("INPUT_SIZE");
    chunks.push(chunk);
  }
  return JSON.parse(Buffer.concat(chunks).toString("utf8"));
}

async function readLimited(response, limit) {
  if (!response.body) return Buffer.alloc(0);
  const reader = response.body.getReader();
  const chunks = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > limit) {
        await reader.cancel();
        throw new Error("E_OUTPUT_SIZE");
      }
      chunks.push(Buffer.from(value));
    }
  } finally {
    reader.releaseLock();
  }
  return Buffer.concat(chunks, size);
}

async function writeStdout(bytes) {
  if (!process.stdout.write(bytes)) await once(process.stdout, "drain");
}

// The local proxy sends headers only with the first output. Node's fetch gives up on headers
// after 300 s; node:http has no such limit, so only the caller's signal ends the wait.
function postLoopback(url, { headers, body, signal }) {
  return new Promise((resolve, reject) => {
    httpRequest(url, { method: "POST", headers, signal }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400) {
        res.destroy();
        reject(new Error("E_PROXY"));
        return;
      }
      resolve(new Response(Readable.toWeb(res), {
        status: res.statusCode,
        statusText: res.statusMessage,
        headers: { "content-type": res.headers["content-type"] ?? "application/json; charset=utf-8" },
      }));
    }).on("error", reject).end(body);
  });
}

function emitHeaders(response, includeHeaders, contentLength, isStream) {
  if (!includeHeaders) return;
  const contentType = response.headers.get("content-type") ??
    (isStream ? "text/event-stream; charset=utf-8" : "application/json; charset=utf-8");
  const length = contentLength === undefined ? "" : `Content-Length: ${contentLength}\r\n`;
  process.stdout.write(`HTTP/1.1 ${response.status} ${response.statusText}\r\nContent-Type: ${contentType}\r\n${length}Connection: close\r\n\r\n`);
}

function safeUrl(raw, label, pathRequired) {
  if (typeof raw !== "string" || raw.length > 2048) throw new Error("INPUT_URL");
  const url = new URL(raw);
  if (url.protocol !== "https:" || url.username || url.password || url.hash || url.search) {
    throw new Error("INPUT_URL");
  }
  if (pathRequired && !url.pathname.replace(/\/+$/, "").endsWith("/v1")) {
    throw new Error("INPUT_URL");
  }
  const host = url.hostname.toLowerCase();
  if (
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host.endsWith(".local") ||
    host.endsWith(".internal") ||
    host.endsWith(".test") ||
    /^\d{1,3}(?:\.\d{1,3}){3}$/.test(host) ||
    host.includes(":")
  ) {
    throw new Error("INPUT_URL");
  }
  return url;
}

function validate(input) {
  if (!input || typeof input !== "object" || Array.isArray(input)) throw new Error("INPUT");
  const upstream = safeUrl(input.url, "url", true);
  const enclave = safeUrl(input.target?.enclaveUrl, "enclaveUrl", false);
  const target = input.target;
  const isPins = (pins) => Array.isArray(pins) && pins.length > 0 &&
    pins.every((value) => typeof value === "string" && /^[0-9a-fA-F]{96}$/.test(value.replace(/^0x/i, "")));
  const optionalPins = ["expectedRtmr0", "expectedRtmr1", "expectedRtmr2"].filter((key) => target?.[key] !== undefined);
  if (
    !target ||
    typeof target.modelId !== "string" ||
    !target.modelId ||
    target.modelId.length > 256 ||
    !["expectedMrtd", "expectedRtmr3", ...optionalPins].every((key) => isPins(target[key])) ||
    typeof target.streamSupported !== "boolean"
  ) {
    throw new Error("INPUT_POLICY");
  }
  if (!input.request || typeof input.request !== "object" || Array.isArray(input.request)) {
    throw new Error("INPUT_REQUEST");
  }
  if (input.request.model !== target.modelId || !Array.isArray(input.request.messages) || input.request.messages.length === 0) {
    throw new Error("INPUT_REQUEST");
  }
  if (typeof input.token !== "string" || input.token.length < 8 || input.token.length > 8192) {
    throw new Error("INPUT_TOKEN");
  }
  const headers = {};
  if (input.headers !== undefined && (!input.headers || typeof input.headers !== "object" || Array.isArray(input.headers))) {
    throw new Error("INPUT_HEADERS");
  }
  for (const [name, value] of Object.entries(input.headers ?? {})) {
    const normalized = name.toLowerCase();
    if (!ALLOWED_HEADERS.has(normalized) || typeof value !== "string" || /[\r\n\0]/.test(value)) {
      throw new Error("INPUT_HEADERS");
    }
    headers[normalized] = value;
  }
  if (typeof input.includeHeaders !== "boolean") throw new Error("INPUT_HEADERS_MODE");
  return {
    upstream,
    target: {
      modelId: target.modelId,
      enclaveUrl: enclave.href.replace(/\/$/, ""),
      expectedMrtd: target.expectedMrtd,
      expectedRtmr3: target.expectedRtmr3,
      ...Object.fromEntries(optionalPins.map((key) => [key, target[key]])),
      streamSupported: target.streamSupported,
    },
    token: input.token,
    headers,
    request: input.request,
    includeHeaders: input.includeHeaders,
  };
}

async function main() {
  let helper;
  try {
    const input = validate(await readStdin());
    helper = await startTimpE2eeProxy({
      upstreamBaseUrl: input.upstream.href.replace(/\/$/, ""),
      getUpstreamToken: () => input.token,
      upstreamHeaders: input.headers,
      targets: [input.target],
    });

    const abort = new AbortController();
    const timer = setTimeout(() => abort.abort(), 15 * 60 * 1000);
    let response;
    try {
      response = await postLoopback(`${helper.baseUrl}/chat/completions`, {
        headers: {
          Authorization: `Bearer ${helper.localToken}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify(input.request),
        signal: abort.signal,
      });
    } finally {
      clearTimeout(timer);
    }
    if (!response.ok) {
      const body = await readLimited(response, 1024 * 1024);
      let code = "E_PROXY";
      try {
        const errorBody = JSON.parse(body.toString("utf8"));
        const upstreamCode = errorBody?.error?.code;
        if (upstreamCode === "timp_attestation_failed") code = "E_ATTESTATION";
        else if (upstreamCode === "timp_e2ee_unencrypted_response") code = "E_UNENCRYPTED";
        else if (upstreamCode === "timp_e2ee_invalid_response") code = "E_E2EE";
        else if (upstreamCode === "timp_e2ee_incomplete") code = "E_INCOMPLETE";
        else if (response.status >= 400 && response.status < 500) code = "E_UPSTREAM";
      } catch {}
      throw new Error(code);
    }
    if (input.request.stream === true) {
      emitHeaders(response, input.includeHeaders, undefined, true);
      const reader = response.body?.getReader();
      if (!reader) throw new Error("E_RESPONSE");
      let size = 0;
      let suffix = Buffer.alloc(0);
      try {
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          size += value.byteLength;
          if (size > MAX_OUTPUT) {
            await reader.cancel();
            throw new Error("E_OUTPUT_SIZE");
          }
          const chunk = Buffer.from(value);
          suffix = Buffer.concat([suffix, chunk]).subarray(-32);
          await writeStdout(chunk);
        }
      } finally {
        reader.releaseLock();
      }
      if (!suffix.toString("utf8").endsWith("data: [DONE]\n\n")) throw new Error("E_INCOMPLETE");
    } else {
      const body = await readLimited(response, MAX_OUTPUT);
      let parsed;
      try {
        parsed = JSON.parse(body.toString("utf8"));
      } catch {
        throw new Error("E_RESPONSE");
      }
      if (!Array.isArray(parsed?.choices)) throw new Error("E_RESPONSE");
      emitHeaders(response, input.includeHeaders, body.length, false);
      await writeStdout(body);
    }
    const proofs = helper.getVerifiedProofs();
    if (proofs.length !== 1) throw new Error("E_PROOF");
    const proof = proofs[0];
    const publicProof = {
      modelId: proof.modelId,
      enclaveUrl: proof.enclaveUrl,
      mrtd: proof.mrtd,
      rtmr3: proof.rtmr3,
      tlsSpkiSha256: proof.tlsSpkiSha256,
    };
    process.stderr.write(`TIMP_PROOF ${JSON.stringify(publicProof)}\n`);
  } catch (error) {
    const code = error instanceof Error && /^[A-Z][A-Z0-9_]{1,40}$/.test(error.message)
      ? error.message
      : "E_INTERNAL";
    fail(code);
  } finally {
    if (helper) await helper.close().catch(() => {});
  }
}

void main();
