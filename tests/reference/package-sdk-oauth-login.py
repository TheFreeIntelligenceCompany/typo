#!/usr/bin/env python3
"""Built-in OAuth login parity against Pi 1.0.0 and the port.

Usage: python3 tests/reference/package-sdk-oauth-login.py <pi> <rust>

Drives `Models.login()` for every bundled built-in OAuth provider through
synthetic interaction callbacks, a stubbed global fetch and loopback callback
servers. No real credentials, ambient environment or provider hosts are used.
Device polling uses scaled timers so the fixture stays fast.
"""
import json, os, re, shutil, socket, subprocess, sys, tempfile, time
from pathlib import Path

PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]
FAIL = []

EXT = r'''
import * as fs from "node:fs";
import * as providersAll from "@earendil-works/pi-ai/providers/all";

const nativeFetch = globalThis.fetch;
const realSetTimeout = globalThis.setTimeout;
const realClearTimeout = globalThis.clearTimeout;

function b64url(text) {
  return Buffer.from(text).toString("base64url");
}

function jwt(payload) {
  return [b64url(JSON.stringify({ alg: "none" })), b64url(JSON.stringify(payload)), "sig"].join(".");
}

function jsonResponse(body, status = 200, headers = {}) {
  return new Response(typeof body === "string" ? body : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });
}

function errorData(error) {
  if (!error) return null;
  return { name: error.name, message: String(error.message ?? error), code: error.code };
}

function normalizeText(text) {
  return String(text)
    .replace(/https?:\/\/(?:127\.0\.0\.1|localhost):\d+/g, "http://127.0.0.1:<PORT>")
    .replace(/(?:127\.0\.0\.1|localhost):\d+/g, "127.0.0.1:<PORT>")
    .replace(/This operation was aborted\.?/g, "Operation aborted")
    .replace(/The operation was aborted\.?/g, "Operation aborted")
    .replace(/Operation was aborted\.?/g, "Operation aborted")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, "<UUID>");
}

function normalizeAuthUrl(raw) {
  const url = new URL(raw);
  const params = {};
  for (const [key, value] of [...url.searchParams].sort(([a], [b]) => a.localeCompare(b))) {
    if (key === "state") params[key] = "<STATE>";
    else if (key === "code_challenge") params[key] = "<CHALLENGE>";
    else if (key === "nonce") params[key] = "<NONCE>";
    else if (key === "redirect_uri" || key === "callback_url") params[key] = normalizeText(value);
    else params[key] = value;
  }
  return { origin: url.origin, pathname: url.pathname, params };
}

function normalizePrompt(prompt) {
  return {
    type: prompt.type,
    message: normalizeText(prompt.message),
    placeholder: prompt.placeholder === undefined ? undefined : normalizeText(prompt.placeholder),
    options: prompt.options ? prompt.options.map(option => ({ id: option.id, label: option.label })) : undefined,
    hasSignal: Boolean(prompt.signal),
  };
}

function normalizeEvent(event) {
  if (event.type === "auth_url") {
    return {
      type: event.type,
      url: normalizeAuthUrl(event.url),
      instructions: event.instructions === undefined ? undefined : normalizeText(event.instructions),
    };
  }
  const out = { type: event.type };
  for (const [key, value] of Object.entries(event)) {
    if (key === "type") continue;
    out[key] = typeof value === "string" ? normalizeText(value) : value;
  }
  return out;
}

function normalizeJson(value) {
  if (Array.isArray(value)) return value.map(normalizeJson);
  if (value && typeof value === "object") {
    const out = {};
    for (const [key, entry] of Object.entries(value)) {
      if (key === "code_verifier" || key === "code" || key === "state" || key === "nonce" || key === "code_challenge") {
        out[key] = "<" + (key === "code_verifier" ? "CODE_VERIFIER" : key.toUpperCase()) + ">";
      } else {
        out[key] = normalizeJson(entry);
      }
    }
    return out;
  }
  return value;
}

function normalizeForm(body, contentType) {
  if (body === undefined || body === null) return null;
  const text = typeof body === "string" ? body : String(body);
  if (text.trim().startsWith("{")) {
    try {
      return { kind: "json", value: normalizeJson(JSON.parse(text)) };
    } catch {}
  }
  if ((contentType ?? "").includes("urlencoded") || text.includes("=")) {
    try {
      const params = new URLSearchParams(text);
      const out = {};
      for (const [key, value] of [...params].sort(([a], [b]) => a.localeCompare(b))) {
        if (key === "code_verifier" || key === "code") out[key] = "<" + key.toUpperCase() + ">";
        else if (key === "state") out[key] = "<STATE>";
        else out[key] = value;
      }
      return { kind: "form", value: out };
    } catch {}
  }
  return { kind: "text", value: text };
}

function requestLog(url, init = {}) {
  const headers = init.headers ?? {};
  const pick = name => headers[name] ?? headers[name.toLowerCase()] ?? null;
  return {
    url: normalizeText(String(url)),
    method: (init.method ?? "GET").toUpperCase(),
    contentType: pick("content-type"),
    authorization: pick("authorization"),
    accept: pick("accept"),
    userAgent: pick("user-agent"),
    apiVersion: pick("x-github-api-version"),
    body: normalizeForm(init.body, pick("content-type")),
  };
}

function stubFetch(handler) {
  const requests = [];
  globalThis.fetch = async (input, init = {}) => {
    const url = input instanceof Request ? input.url : String(input);
    requests.push(requestLog(url, init));
    const response = await handler(url, init);
    if (response instanceof Response) return response;
    if (response && (response.__response || (typeof response.status === "number" && "body" in response))) {
      return jsonResponse(response.body, response.status ?? 200);
    }
    return jsonResponse(response);
  };
  return requests;
}

function restoreFetch() {
  globalThis.fetch = nativeFetch;
}

function fastTimers() {
  globalThis.setTimeout = (fn, ms, ...args) => realSetTimeout(fn, Math.min(Math.max(Number(ms) || 0, 1), 15), ...args);
  globalThis.clearTimeout = realClearTimeout;
}

function restoreTimers() {
  globalThis.setTimeout = realSetTimeout;
  globalThis.clearTimeout = realClearTimeout;
}

function memoryCredentials(initial = {}) {
  const entries = new Map(Object.entries(initial).map(([id, value]) => [id, structuredClone(value)]));
  const guard = options => options?.signal?.throwIfAborted();
  return {
    async read(providerId, options) {
      guard(options);
      const value = entries.get(providerId);
      return value === undefined ? undefined : structuredClone(value);
    },
    async list() {
      return [...entries].map(([providerId, credential]) => ({ providerId, type: credential.type }));
    },
    async modify(providerId, update, options) {
      guard(options);
      const current = entries.get(providerId);
      const next = await update(current === undefined ? undefined : structuredClone(current));
      guard(options);
      if (next !== undefined) entries.set(providerId, structuredClone(next));
      const result = next ?? current;
      return result === undefined ? undefined : structuredClone(result);
    },
    async delete(providerId, options) {
      guard(options);
      entries.delete(providerId);
    },
    dump() {
      return Object.fromEntries([...entries].map(([id, value]) => [id, structuredClone(value)]));
    },
  };
}

function memoryModels() {
  const entries = new Map();
  return {
    async read(providerId) {
      const value = entries.get(providerId);
      return value === undefined ? undefined : structuredClone(value);
    },
    async write(providerId, entry) { entries.set(providerId, structuredClone(entry)); },
    async delete(providerId) { entries.delete(providerId); },
  };
}

function authContext() {
  return { env: async () => undefined, fileExists: async () => false };
}

function collection(credentials) {
  return providersAll.builtinModels({ credentials, modelsStore: memoryModels(), authContext: authContext() });
}

function interaction(options = {}) {
  const events = [];
  const prompts = [];
  const controller = options.controller ?? new AbortController();
  let manualAbort;
  const result = {
    events,
    prompts,
    controller,
    interaction: {
      signal: controller.signal,
      notify(event) {
        events.push(normalizeEvent(event));
        if (event.type === "auth_url") options.onAuthUrl?.(event.url, result);
      },
      async prompt(prompt) {
        prompts.push(normalizePrompt(prompt));
        if (prompt.type === "select") return options.select ?? "browser";
        if (prompt.type === "text") return options.text ?? "";
        if (prompt.type === "manual_code") {
          if (options.manual === "hang") {
            return new Promise((_, reject) => {
              const fail = () => reject(new Error("aborted"));
              prompt.signal?.addEventListener("abort", fail, { once: true });
              controller.signal.addEventListener("abort", fail, { once: true });
            });
          }
          if (typeof options.manual === "function") return options.manual(prompt, result);
          return options.manual ?? "code";
        }
        throw new Error("Unexpected prompt type: " + prompt.type);
      },
    },
  };
  return result;
}

function scrubCredential(credential) {
  if (!credential) return credential;
  const out = { ...credential };
  if (typeof credential.expires === "number") {
    const minutes = (credential.expires - Date.now()) / 60_000;
    out.expiresBucket = credential.expires === Number.MAX_SAFE_INTEGER
      ? "MAX"
      : minutes > 1_440
        ? `~${Math.round(minutes / 1_440)}d`
        : Math.round(minutes);
  }
  delete out.expires;
  return out;
}

async function runLogin(id, setup, options = {}) {
  const credentials = memoryCredentials();
  const models = collection(credentials);
  if (options.provider) models.setProvider(options.provider);
  const controller = new AbortController();
  const harness = interaction({ controller, ...options });
  if (options.abortBefore) controller.abort();
  if (options.abortAfter) options.abortAfter(harness);
  let result = null;
  let error = null;
  try {
    const credential = await models.login(id, "oauth", harness.interaction, options.loginOptions);
    result = {
      credential: scrubCredential(credential),
      stored: scrubCredential(credentials.dump()[id]),
    };
  } catch (caught) {
    error = normalizeError(caught);
  } finally {
    restoreFetch();
    restoreTimers();
  }
  return {
    result,
    error,
    events: harness.events,
    prompts: harness.prompts,
    aborted: controller.signal.aborted,
    callback: options.callbackResult,
  };
}

function normalizeError(error) {
  const data = errorData(error);
  if (!data) return null;
  data.message = normalizeText(data.message)
    .replace(/https?:\/\/[^\s;]+/g, match => normalizeText(match))
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, "<UUID>")
    .replace(/\n\s+at [\s\S]*$/, "\n    at <STACK>");
  return data;
}
'''

EXT += r'''
export default function (pi) {
  pi.registerCommand("oauth-login", { description: "Built-in OAuth login fixture", handler: async () => {
    const log = process.env.PI_FIXTURE_LOG;
    const record = (key, data) => fs.appendFileSync(log, JSON.stringify({ key, data }) + "\n");
    const groups = {
      base: ["anthropicManual", "anthropicCopyCode", "anthropicStateMismatch", "anthropicTokenHttpError",
        "anthropicCallback", "anthropicCallbackError", "anthropicCancelPrompt", "openrouterManual",
        "openrouterTokenHttpError", "kimiHttpError", "kimiDevice", "kimiDenied", "metaDevice", "xaiDevice",
        "xaiUntrustedUri"],
      codex: ["codexCallback", "codexManual", "codexDevice", "codexDeviceDenied"],
      chatgpt: ["chatgptCallback", "chatgptMissingScope", "chatgptManual", "chatgptMissingDevice"],
      copilot: ["copilotDevice", "copilotDenied"],
      radius: ["radiusBrowser", "radiusDiscoveryHttpError", "radiusDevice", "radiusDiscoveryError"],
    };
    const only = process.env.PI_FIXTURE_GROUP;
    const groupFor = key => Object.entries(groups).find(([, keys]) => keys.includes(key))?.[0];
    const safe = async (key, fn) => {
      if (only && groupFor(key) !== only) return;
      record("start:" + key, true);
      try { record(key, await fn()); }
      catch (error) { record(key, { fixtureError: normalizeError(error) }); }
    };

    fastTimers();

    await safe("anthropicManual", async () => {
      let authUrl;
      const requests = stubFetch((url, init) => {
        if (url !== "https://platform.claude.com/v1/oauth/token") return { __response: true, status: 404, body: { error: "unexpected" } };
        return { status: 200, body: { access_token: "anthropic-access", refresh_token: "anthropic-refresh", expires_in: 3600 } };
      });
      const outcome = await runLogin("anthropic", null, {
        select: "browser",
        manual: () => {
          const redirect = new URL(authUrl.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "anthropic-code");
          redirect.searchParams.set("state", authUrl.searchParams.get("state"));
          return redirect.toString();
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("anthropicCopyCode", async () => {
      let authUrl;
      const requests = stubFetch(() => ({
        status: 200,
        body: { access_token: "copy-access", refresh_token: "copy-refresh", expires_in: 3600 },
      }));
      const outcome = await runLogin("anthropic", null, {
        select: "copy_code",
        manual: () => {
          const state = authUrl.searchParams.get("state");
          return `copy-code#${state}`;
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("anthropicStateMismatch", async () => {
      stubFetch(() => ({ status: 200, body: {} }));
      return await runLogin("anthropic", null, { select: "copy_code", manual: "copy-code#wrong-state" });
    });

    await safe("anthropicTokenHttpError", async () => {
      let authUrl;
      const requests = stubFetch(() => ({ status: 400, body: { error: "invalid_grant", error_description: "code expired" } }));
      const outcome = await runLogin("anthropic", null, {
        select: "browser",
        manual: () => {
          const redirect = new URL(authUrl.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "expired-code");
          redirect.searchParams.set("state", authUrl.searchParams.get("state"));
          return redirect.toString();
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("anthropicCallback", async () => {
      let callbackPage;
      const requests = stubFetch(url => {
        if (url !== "https://platform.claude.com/v1/oauth/token") return { __response: true, status: 404, body: {} };
        return { status: 200, body: { access_token: "browser-access", refresh_token: "browser-refresh", expires_in: 3600 } };
      });
      let outcome;
      outcome = await runLogin("anthropic", null, {
        select: "browser",
        manual: "hang",
        onAuthUrl: (raw, harness) => {
          const url = new URL(raw);
          const redirect = new URL(url.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "browser-code");
          redirect.searchParams.set("state", url.searchParams.get("state"));
          callbackPage = nativeFetch(redirect.toString()).then(async response => ({
            status: response.status,
            success: (await response.text()).includes("Authentication successful"),
          })).catch(error => {
            harness.controller.abort();
            return { status: 0, error: String(error) };
          });
        },
        callbackResult: () => callbackPage,
      });
      return { ...outcome, callback: await callbackPage, requests };
    });

    await safe("anthropicCallbackError", async () => {
      let callbackPage;
      const requests = stubFetch(() => ({ __response: true, status: 500, body: {} }));
      let outcome;
      outcome = await runLogin("anthropic", null, {
        select: "browser",
        manual: "hang",
        onAuthUrl: (raw, harness) => {
          const url = new URL(raw);
          const redirect = new URL(url.searchParams.get("redirect_uri"));
          redirect.searchParams.set("state", url.searchParams.get("state"));
          redirect.searchParams.set("error", "access_denied");
          redirect.searchParams.set("error_description", "user said no");
          callbackPage = nativeFetch(redirect.toString()).then(async response => ({
            status: response.status,
            failure: (await response.text()).includes("Authentication failed"),
          })).catch(error => {
            harness.controller.abort();
            return { status: 0, error: String(error) };
          });
        },
      });
      return { ...outcome, callback: await callbackPage, requests };
    });

    await safe("anthropicCancelPrompt", async () => {
      stubFetch(() => ({ status: 200, body: {} }));
      return await runLogin("anthropic", null, {
        select: "browser",
        manual: "hang",
        onAuthUrl: (_url, harness) => realSetTimeout(() => harness.controller.abort(), 5),
      });
    });

    await safe("openrouterManual", async () => {
      let authUrl;
      const requests = stubFetch(url => {
        if (url !== "https://openrouter.ai/api/v1/auth/keys") return { __response: true, status: 404, body: {} };
        return { status: 200, body: { key: "openrouter-permanent" } };
      });
      const outcome = await runLogin("openrouter", null, {
        manual: () => {
          const callback = authUrl.searchParams.get("callback_url");
          return `${callback.replace(/\/$/, "")}?code=openrouter-code`;
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("openrouterTokenHttpError", async () => {
      let authUrl;
      const requests = stubFetch(() => ({ status: 500, body: "nope" }));
      const outcome = await runLogin("openrouter", null, {
        manual: () => {
          const callback = authUrl.searchParams.get("callback_url");
          return `${callback.replace(/\/$/, "")}?code=openrouter-code`;
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("kimiHttpError", async () => {
      const requests = stubFetch(url => {
        if (url.endsWith("/api/oauth/device_authorization")) return { status: 500, body: "boom" };
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("kimi-coding", null, {}), requests };
    });

    await safe("kimiDevice", async () => {
      let polls = 0;
      const requests = stubFetch(url => {
        if (url.endsWith("/api/oauth/device_authorization")) {
          return {
            status: 200,
            body: {
              device_code: "kimi-device",
              user_code: "KIMI-CODE",
              verification_uri: "https://auth.kimi.com/device",
              verification_uri_complete: "https://auth.kimi.com/device?code=KIMI-CODE",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        if (url.endsWith("/api/oauth/token")) {
          polls += 1;
          if (polls === 1) return { status: 200, body: { error: "authorization_pending" } };
          if (polls === 2) return { status: 200, body: { error: "slow_down" } };
          return { status: 200, body: { access_token: "kimi-access", refresh_token: "kimi-refresh", expires_in: 3600 } };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("kimi-coding", null, {}), requests };
    });

    await safe("kimiDenied", async () => {
      const requests = stubFetch(url => {
        if (url.endsWith("/api/oauth/device_authorization")) {
          return {
            status: 200,
            body: {
              device_code: "kimi-device",
              user_code: "KIMI-CODE",
              verification_uri: "https://auth.kimi.com/device",
              verification_uri_complete: "https://auth.kimi.com/device?code=KIMI-CODE",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        return { status: 403, body: { error: "access_denied" } };
      });
      return { ...await runLogin("kimi-coding", null, {}), requests };
    });

    await safe("metaDevice", async () => {
      let polls = 0;
      const requests = stubFetch(url => {
        if (url.endsWith("/oidc/device/authorization/")) {
          return {
            status: 200,
            body: {
              device_code: "meta-device",
              user_code: "META-CODE",
              verification_uri: "https://auth.meta.com/device",
              verification_uri_complete: "https://auth.meta.com/device?code=META-CODE",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        if (url.endsWith("/oidc/device/token/")) {
          polls += 1;
          if (polls === 1) return { status: 200, body: { error: "authorization_pending" } };
          return { status: 200, body: { access_token: "meta-identity" } };
        }
        if (url === "https://api.meta.ai/muse-code/key") {
          return { status: 200, body: { api_key: "meta-api-key" } };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("meta", null, {}), requests };
    });

    await safe("xaiDevice", async () => {
      let polls = 0;
      const requests = stubFetch(url => {
        if (url === "https://auth.x.ai/oauth2/device/code") {
          return {
            status: 200,
            body: {
              device_code: "xai-device",
              user_code: "XAI-CODE",
              verification_uri: "https://auth.x.ai/device",
              verification_uri_complete: "https://auth.x.ai/device?code=XAI-CODE",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        if (url === "https://auth.x.ai/oauth2/token") {
          polls += 1;
          if (polls === 1) return { status: 400, body: { error: "authorization_pending" } };
          return { status: 200, body: { access_token: "xai-access", refresh_token: "xai-refresh", expires_in: 3600 } };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("xai", null, {}), requests };
    });

    await safe("xaiUntrustedUri", async () => {
      const requests = stubFetch(() => ({
        status: 200,
        body: {
          device_code: "xai-device",
          user_code: "XAI-CODE",
          verification_uri: "javascript:alert(1)",
          expires_in: 600,
        },
      }));
      return { ...await runLogin("xai", null, {}), requests };
    });

    await safe("codexCallback", async () => {
      let callbackPage;
      const requests = stubFetch(url => {
        if (url !== "https://auth.openai.com/oauth/token") return { __response: true, status: 404, body: {} };
        return {
          status: 200,
          body: {
            access_token: jwt({ "https://api.openai.com/auth": { chatgpt_account_id: "account-codex-callback" } }),
            refresh_token: "codex-callback-refresh",
            id_token: jwt({ sub: "codex-callback-user" }),
            expires_in: 3600,
          },
        };
      });
      let outcome;
      outcome = await runLogin("openai-codex", null, {
        select: "browser",
        manual: "hang",
        onAuthUrl: (raw, harness) => {
          const url = new URL(raw);
          const callback = new URL("http://127.0.0.1:1455/auth/callback");
          callback.searchParams.set("code", "codex-callback-code");
          callback.searchParams.set("state", url.searchParams.get("state"));
          callbackPage = nativeFetch(callback.toString()).then(async response => ({
            status: response.status,
            success: (await response.text()).includes("Signed in to OpenAI"),
          })).catch(error => {
            harness.controller.abort();
            return { status: 0, error: String(error) };
          });
        },
      });
      return { ...outcome, callback: await callbackPage, requests };
    });

    await safe("codexManual", async () => {
      let authUrl;
      const requests = stubFetch(url => {
        if (url !== "https://auth.openai.com/oauth/token") return { __response: true, status: 404, body: {} };
        return {
          status: 200,
          body: {
            access_token: jwt({ "https://api.openai.com/auth": { chatgpt_account_id: "account-codex" } }),
            refresh_token: "codex-refresh",
            id_token: jwt({ sub: "codex-user" }),
            expires_in: 3600,
          },
        };
      });
      const outcome = await runLogin("openai-codex", null, {
        select: "browser",
        manual: () => {
          const redirect = new URL(authUrl.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "codex-code");
          redirect.searchParams.set("state", authUrl.searchParams.get("state"));
          return redirect.toString();
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("codexDevice", async () => {
      let polls = 0;
      const requests = stubFetch(url => {
        if (url.endsWith("/api/accounts/deviceauth/usercode")) {
          return { status: 200, body: { device_auth_id: "codex-device", user_code: "CODEX-CODE", interval: "1" } };
        }
        if (url.endsWith("/api/accounts/deviceauth/token")) {
          polls += 1;
          if (polls === 1) return { status: 403, body: { error: "deviceauth_authorization_pending" } };
          return { status: 200, body: { authorization_code: "codex-auth-code", code_verifier: "codex-verifier" } };
        }
        if (url === "https://auth.openai.com/oauth/token") {
          return {
            status: 200,
            body: {
              access_token: jwt({ "https://api.openai.com/auth": { chatgpt_account_id: "account-device" } }),
              refresh_token: "codex-device-refresh",
              id_token: jwt({ sub: "codex-device-user" }),
              expires_in: 3600,
            },
          };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("openai-codex", null, { select: "device_code" }), requests };
    });

    await safe("codexDeviceDenied", async () => {
      const requests = stubFetch(url => {
        if (url.endsWith("/api/accounts/deviceauth/usercode")) {
          return { status: 200, body: { device_auth_id: "codex-device", user_code: "CODEX-CODE", interval: "1" } };
        }
        if (url.endsWith("/api/accounts/deviceauth/token")) {
          return { status: 400, body: { error: { code: "deviceauth_authorization_denied" } } };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("openai-codex", null, { select: "device_code" }), requests };
    });

    await safe("chatgptCallback", async () => {
      let callbackPage;
      const requests = stubFetch(url => {
        if (url !== "https://auth.openai.com/api/accounts/oauth/token") {
          return { __response: true, status: 404, body: {} };
        }
        return {
          status: 200,
          body: {
            access_token: "chatgpt-callback-access",
            refresh_token: "chatgpt-callback-refresh",
            expires_in: 3600,
            id_token: "chatgpt-callback-id",
            scope: "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
          },
        };
      });
      let outcome;
      outcome = await runLogin("openai", null, {
        loginOptions: { getDeviceId: () => "e61bbe28-07ef-466d-8e5d-a344f94ab305" },
        manual: "hang",
        onAuthUrl: (raw, harness) => {
          const url = new URL(raw);
          const redirect = new URL(url.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "chatgpt-callback-code");
          redirect.searchParams.set("state", url.searchParams.get("state"));
          redirect.searchParams.set("client_id", "oaiapp_issued");
          callbackPage = nativeFetch(redirect.toString()).then(async response => ({
            status: response.status,
            success: (await response.text()).includes("ChatGPT authentication completed"),
          })).catch(error => {
            harness.controller.abort();
            return { status: 0, error: String(error) };
          });
        },
      });
      return { ...outcome, callback: await callbackPage, requests };
    });

    await safe("chatgptManual", async () => {
      let authUrl;
      const requests = stubFetch(url => {
        if (url !== "https://auth.openai.com/api/accounts/oauth/token") {
          return { __response: true, status: 404, body: {} };
        }
        return {
          status: 200,
          body: {
            access_token: "chatgpt-access",
            refresh_token: "chatgpt-refresh",
            expires_in: 3600,
            id_token: "chatgpt-id",
            scope: "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
          },
        };
      });
      const outcome = await runLogin("openai", null, {
        loginOptions: { getDeviceId: () => "e61bbe28-07ef-466d-8e5d-a344f94ab305" },
        manual: () => {
          const redirect = new URL(authUrl.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "chatgpt-code");
          redirect.searchParams.set("state", authUrl.searchParams.get("state"));
          redirect.searchParams.set("client_id", "oaiapp_issued");
          return redirect.toString();
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("chatgptMissingDevice", async () => {
      stubFetch(() => ({ __response: true, status: 500, body: {} }));
      return await runLogin("openai", null, { manual: "unused" });
    });

    await safe("chatgptMissingScope", async () => {
      let authUrl;
      const requests = stubFetch(() => ({
        status: 200,
        body: {
          access_token: "chatgpt-access",
          refresh_token: "chatgpt-refresh",
          expires_in: 3600,
          id_token: "chatgpt-id",
          scope: "openid profile",
        },
      }));
      const outcome = await runLogin("openai", null, {
        loginOptions: { getDeviceId: () => "e61bbe28-07ef-466d-8e5d-a344f94ab305" },
        manual: () => {
          const redirect = new URL(authUrl.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "chatgpt-code");
          redirect.searchParams.set("state", authUrl.searchParams.get("state"));
          redirect.searchParams.set("client_id", "oaiapp_issued");
          return redirect.toString();
        },
        onAuthUrl: url => { authUrl = new URL(url); },
      });
      return { ...outcome, requests };
    });

    await safe("copilotDevice", async () => {
      let polls = 0;
      let policyCalls = 0;
      const requests = stubFetch(url => {
        if (url === "https://github.com/login/device/code") {
          return {
            status: 200,
            body: {
              device_code: "copilot-device",
              user_code: "COPILOT-CODE",
              verification_uri: "https://github.com/login/device",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        if (url === "https://github.com/login/oauth/access_token") {
          polls += 1;
          if (polls === 1) return { status: 200, body: { error: "authorization_pending" } };
          return { status: 200, body: { access_token: "github-access" } };
        }
        if (url === "https://api.github.com/copilot_internal/v2/token") {
          return { status: 200, body: { token: "tid=1;proxy-ep=proxy.individual.githubcopilot.com;", expires_at: 4102444800 } };
        }
        if (url === "https://api.individual.githubcopilot.com/models") {
          return {
            status: 200,
            body: {
              data: [
                {
                  id: "gpt-5.5",
                  model_picker_enabled: true,
                  policy: { state: "unconfigured" },
                  capabilities: { supports: { tool_calls: true } },
                },
                {
                  id: "not-a-known-copilot-model",
                  model_picker_enabled: true,
                  policy: { state: "unconfigured" },
                  capabilities: { supports: { tool_calls: true } },
                },
              ],
            },
          };
        }
        if (url === "https://api.individual.githubcopilot.com/models/gpt-5.5/policy") {
          policyCalls += 1;
          return { status: 200, body: { state: "enabled" } };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("github-copilot", null, { text: "" }), requests, policyCalls };
    });

    await safe("copilotDenied", async () => {
      const requests = stubFetch(url => {
        if (url === "https://github.com/login/device/code") {
          return {
            status: 200,
            body: {
              device_code: "copilot-device",
              user_code: "COPILOT-CODE",
              verification_uri: "https://github.com/login/device",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        if (url === "https://github.com/login/oauth/access_token") {
          return { status: 200, body: { error: "access_denied", error_description: "user said no" } };
        }
        return { __response: true, status: 404, body: {} };
      });
      return { ...await runLogin("github-copilot", null, { text: "" }), requests };
    });

    await safe("radiusBrowser", async () => {
      let callbackPage;
      const gateway = "http://127.0.0.1:1456";
      const requests = stubFetch(url => {
        if (url === `${gateway}/v1/oauth`) {
          return { status: 200, body: { authorizationEndpoint: "https://radius.example/oauth/authorize" } };
        }
        if (url === `${gateway}/v1/oauth/token`) {
          return {
            status: 200,
            body: { access_token: "radius-browser-access", refresh_token: "radius-browser-refresh", expires_in: 3600, scope: "gateway offline_access" },
          };
        }
        return { __response: true, status: 404, body: {} };
      });
      let outcome;
      outcome = await runLogin("radius", null, {
        select: "browser",
        provider: providersAll.radiusProvider({ gateway }),
        onAuthUrl: (raw, harness) => {
          const url = new URL(raw);
          const redirect = new URL(url.searchParams.get("redirect_uri"));
          redirect.searchParams.set("code", "radius-browser-code");
          redirect.searchParams.set("state", url.searchParams.get("state"));
          callbackPage = nativeFetch(redirect.toString()).then(async response => ({
            status: response.status,
            success: (await response.text()).includes("Signed in to Radius"),
          })).catch(error => {
            harness.controller.abort();
            return { status: 0, error: String(error) };
          });
        },
      });
      return { ...outcome, callback: await callbackPage, requests };
    });

    await safe("radiusDiscoveryHttpError", async () => {
      const gateway = "http://127.0.0.1:1456";
      const requests = stubFetch(url => {
        if (url === `${gateway}/v1/oauth`) return { status: 500, body: "boom" };
        return { __response: true, status: 404, body: {} };
      });
      const outcome = await runLogin("radius", null, {
        select: "browser",
        provider: providersAll.radiusProvider({ gateway }),
      });
      return { ...outcome, requests };
    });

    await safe("radiusDevice", async () => {
      let polls = 0;
      let base;
      const requests = stubFetch(url => {
        if (url === `${base}/v1/oauth/device`) {
          return {
            status: 200,
            body: {
              device_code: "radius-device",
              user_code: "RADIUS-CODE",
              verification_uri: "https://radius.example/device",
              interval: 1,
              expires_in: 600,
            },
          };
        }
        if (url === `${base}/v1/oauth/token`) {
          polls += 1;
          if (polls === 1) return { status: 400, body: { error: "authorization_pending" } };
          return {
            status: 200,
            body: { access_token: "radius-access", refresh_token: "radius-refresh", expires_in: 3600, scope: "gateway offline_access" },
          };
        }
        return { __response: true, status: 404, body: {} };
      });
      const gateway = "http://127.0.0.1:1456";
      base = gateway;
      const credentials = memoryCredentials();
      const models = collection(credentials);
      const harness = interaction({ select: "device-code" });
      let result = null;
      let error = null;
      try {
        models.setProvider(providersAll.radiusProvider({ gateway }));
        const credential = await models.login("radius", "oauth", harness.interaction);
        result = { credential: scrubCredential(credential), stored: scrubCredential(credentials.dump().radius) };
      } catch (caught) {
        error = normalizeError(caught);
      } finally {
        restoreFetch();
      }
      return { result, error, events: harness.events, prompts: harness.prompts, requests };
    });

    await safe("radiusDiscoveryError", async () => {
      const requests = stubFetch(url => {
        if (url === "http://127.0.0.1:1456/v1/oauth") return { status: 200, body: { nope: true } };
        return { __response: true, status: 404, body: {} };
      });
      const credentials = memoryCredentials();
      const models = collection(credentials);
      const harness = interaction({ select: "browser" });
      let result = null;
      let error = null;
      try {
        models.setProvider(providersAll.radiusProvider({ gateway: "http://127.0.0.1:1456" }));
        result = scrubCredential(await models.login("radius", "oauth", harness.interaction));
      } catch (caught) {
        error = normalizeError(caught);
      } finally {
        restoreFetch();
      }
      return { result, error, events: harness.events, prompts: harness.prompts, requests };
    });

    record("done", true);
    record("done:" + (only || "all"), true);
  }});
}
'''


def env_for(root):
    system_env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TMPDIR", "TEMP", "TMP") if k in os.environ}
    return dict(system_env, HOME=str(root), USERPROFILE=str(root), PI_CODING_AGENT_DIR=str(root / "agent"),
                PI_FIXTURE_LOG=str(root / "fixture.log"), PI_OFFLINE="1", NO_COLOR="1", FORCE_COLOR="0",
                NO_PROXY="127.0.0.1,localhost", no_proxy="127.0.0.1,localhost")


def scrub(value):
    if isinstance(value, str):
        return (value.replace("The operation was aborted.", "Operation aborted")
                .replace("This operation was aborted", "Operation aborted")
                .replace("The operation was aborted", "Operation aborted"))
    if isinstance(value, list):
        return [scrub(entry) for entry in value]
    if isinstance(value, dict):
        out = {}
        for key, entry in value.items():
            if key in ("expires", "timestamp", "checkedAt"):
                continue
            if key == "code_challenge" or key == "state" or key == "nonce":
                out[key] = f"<{key.upper()}>"
            else:
                out[key] = scrub(entry)
        return out
    return value


def norm(text, root):
    return text.replace(str(root), "<ROOT>").replace("pi-port", "pi")


def run(binary, root, group, timeout=240):
    environment = env_for(root)
    environment["PI_FIXTURE_GROUP"] = group
    process = subprocess.Popen(
        [binary, "--mode", "rpc", "--offline", "--no-session", "-e", str(root / "oauth.ts")],
        cwd=root / "work", env=environment, text=True,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=1,
    )
    assert process.stdin and process.stdout and process.stderr
    process.stdin.write('{"type":"prompt","id":"p1","message":"/oauth-login"}\n')
    process.stdin.flush()
    stdout, stderr = [], []
    deadline = time.time() + timeout
    prompt_done = False
    try:
        import selectors
        selector = selectors.DefaultSelector()
        selector.register(process.stdout, selectors.EVENT_READ, "out")
        selector.register(process.stderr, selectors.EVENT_READ, "err")
        while selector.get_map() and time.time() < deadline:
            for key, _ in selector.select(timeout=0.5):
                line = key.fileobj.readline()
                if not line:
                    selector.unregister(key.fileobj)
                    continue
                (stdout if key.data == "out" else stderr).append(line)
                if key.data == "out" and '"p1"' in line:
                    try:
                        message = json.loads(line)
                    except Exception:
                        message = {}
                    if message.get("id") == "p1" and message.get("type") == "response":
                        prompt_done = True
            if prompt_done:
                break
    finally:
        try:
            process.stdin.close()
        except Exception:
            pass
        process.stdin = None
        try:
            process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    stdout.extend(process.stdout.readlines())
    stderr.extend(process.stderr.readlines())
    return process.returncode, norm("".join(stdout), root), norm("".join(stderr), root)


def prompt_seen(stdout):
    for line in stdout.splitlines():
        try:
            message = json.loads(line)
        except Exception:
            continue
        if message.get("id") == "p1" and message.get("type") == "response":
            return True
    return False


GROUPS = {
    "base": [53692],
    "codex": [1455],
    "chatgpt": [1455],
    "copilot": [],
    "radius": [1456],
}


def port_free(port):
    sock = socket.socket()
    try:
        sock.bind(("127.0.0.1", port))
        return True
    except OSError:
        return False
    finally:
        sock.close()


def wait_for_ports(ports, timeout=90):
    deadline = time.time() + timeout
    for port in ports:
        while not port_free(port) and time.time() < deadline:
            time.sleep(0.1)


def scenario(binary):
    root = Path(tempfile.mkdtemp(prefix="sdk-oauth-login-")).resolve()
    try:
        (root / "agent").mkdir()
        (root / "work").mkdir()
        (root / "oauth.ts").write_text(EXT)
        records = {}
        rpc = {}
        for group, ports in GROUPS.items():
            wait_for_ports(ports)
            log = root / "fixture.log"
            log.unlink(missing_ok=True)
            code, stdout, stderr = run(binary, root, group)
            if log.exists():
                for line in log.read_text().splitlines():
                    item = json.loads(line)
                    records[item["key"]] = scrub(item["data"])
            rpc[group] = {
                "code": code,
                "error": "" if code == 0 and '"isError":true' not in stdout else stderr.strip()[-2000:],
                "prompt": prompt_seen(stdout),
            }
        return {"records": records, "rpc": rpc}
    finally:
        if os.environ.get("PI_KEEP") != "1":
            shutil.rmtree(root, ignore_errors=True)
        else:
            print("kept", root, file=sys.stderr)


def main():
    results = {}
    for label, binary in [("pi", PI), ("rust", RUST)]:
        results[label] = scenario(binary)
        print(f"--- {label} ---")
        print(json.dumps(results[label], indent=1, sort_keys=True)[:4000])
    for label, result in results.items():
        for group in GROUPS:
            if result["records"].get(f"done:{group}") is not True:
                FAIL.append(f"{label} fixture incomplete: {group}")
        for key in ("anthropicManual", "anthropicCallback", "openrouterManual", "kimiDevice",
                    "metaDevice", "xaiDevice", "codexCallback", "codexManual", "codexDevice",
                    "chatgptCallback", "chatgptManual", "copilotDevice", "radiusBrowser", "radiusDevice"):
            if not result["records"].get(key, {}).get("result"):
                FAIL.append(f"{label} {key} produced no credential")
    keys = sorted(key for key in set(results["pi"]["records"]) | set(results["rust"]["records"])
                  if not key.startswith("start:"))
    for key in keys:
        left = results["pi"]["records"].get(key)
        right = results["rust"]["records"].get(key)
        if left != right:
            FAIL.append(str(key))
            print(f"MISMATCH {key}:\n  pi  ={json.dumps(left, sort_keys=True)[:6000]}\n  rust={json.dumps(right, sort_keys=True)[:6000]}")
    if results["pi"]["rpc"] != results["rust"]["rpc"]:
        FAIL.append("rpc")
        print(f"MISMATCH rpc:\n  pi  ={results['pi']['rpc']}\n  rust={results['rust']['rpc']}")
    print("RESULT:", "FAIL " + ",".join(FAIL) if FAIL else "PASS")
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
