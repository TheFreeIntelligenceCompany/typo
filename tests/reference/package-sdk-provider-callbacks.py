#!/usr/bin/env python3
"""Built-in provider auth and callback parity against Pi 1.0.0 and the port.

Usage: python3 tests/reference/package-sdk-provider-callbacks.py <pi> <rust>

Exercises @earendil-works/pi-ai/providers/all after createModels(): synthetic
credential/model stores, fake auth contexts, and loopback HTTP endpoints only.
No real credentials, ambient environment or provider hosts are used, and the
fixture never makes a live provider call. OAuth login (browser/device flows) and
additional real providers remain open. The image and classifier fixtures use loopback servers,
including custom fetch, payload/response hooks, retries, timeouts, cancellation and callback errors.
"""
import json, os, re, shutil, socket, subprocess, sys, tempfile, time
from pathlib import Path

PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]
FAIL = []

EXT = r'''
import * as fs from "node:fs";
import * as http from "node:http";
import * as providersAll from "@earendil-works/pi-ai/providers/all";

const ENV = {
  ANTHROPIC_AUTH_TOKEN: "env-anthropic-auth-token",
  ANTHROPIC_OAUTH_TOKEN: "env-anthropic-oauth",
  ANTHROPIC_API_KEY: "env-anthropic-api-key",
  ANTHROPIC_FEDERATION_RULE_ID: "env-rule",
  ANTHROPIC_ORGANIZATION_ID: "env-org",
  ANTHROPIC_IDENTITY_TOKEN_FILE: "/fixture/identity.jwt",
  ANTHROPIC_SERVICE_ACCOUNT_ID: "env-service-account",
  ANTHROPIC_WORKSPACE_ID: "env-workspace",
  ANT_LING_API_KEY: "env-ant-ling",
  AWS_BEARER_TOKEN_BEDROCK: "env-bedrock-bearer",
  AWS_PROFILE: "env-aws-profile",
  AWS_ACCESS_KEY_ID: "env-access-key",
  AWS_SECRET_ACCESS_KEY: "env-secret-key",
  AWS_CONTAINER_CREDENTIALS_RELATIVE_URI: "/v2/credentials/env",
  AWS_CONTAINER_CREDENTIALS_FULL_URI: "http://127.0.0.1/credentials",
  AWS_WEB_IDENTITY_TOKEN_FILE: "/fixture/aws-token",
  AZURE_OPENAI_API_KEY: "env-azure",
  BASETEN_API_KEY: "env-baseten",
  CEREBRAS_API_KEY: "env-cerebras",
  CLOUDFLARE_API_KEY: "env-cloudflare-key",
  CLOUDFLARE_ACCOUNT_ID: "env-cloudflare-account",
  CLOUDFLARE_GATEWAY_ID: "env-cloudflare-gateway",
  COPILOT_GITHUB_TOKEN: "env-copilot",
  DEEPSEEK_API_KEY: "env-deepseek",
  FIREWORKS_API_KEY: "env-fireworks",
  GEMINI_API_KEY: "env-gemini",
  GOOGLE_CLOUD_API_KEY: "env-vertex-key",
  GOOGLE_APPLICATION_CREDENTIALS: "/fixture/adc.json",
  GOOGLE_CLOUD_PROJECT: "env-project",
  GCLOUD_PROJECT: "env-gcloud-project",
  GOOGLE_CLOUD_LOCATION: "env-location",
  GROQ_API_KEY: "env-groq",
  HF_TOKEN: "env-huggingface",
  KIMI_API_KEY: "env-kimi",
  META_API_KEY: "env-meta",
  MINIMAX_API_KEY: "env-minimax",
  MINIMAX_CN_API_KEY: "env-minimax-cn",
  MISTRAL_API_KEY: "env-mistral",
  MOONSHOT_API_KEY: "env-moonshot",
  NVIDIA_API_KEY: "env-nvidia",
  OPENAI_API_KEY: "env-openai",
  OPENCODE_API_KEY: "env-opencode",
  OPENROUTER_API_KEY: "env-openrouter",
  QWEN_TOKEN_PLAN_API_KEY: "env-qwen",
  QWEN_TOKEN_PLAN_CN_API_KEY: "env-qwen-cn",
  RADIUS_API_KEY: "env-radius",
  TOGETHER_API_KEY: "env-together",
  TYPESAFE_API_KEY: "env-typesafe",
  AI_GATEWAY_API_KEY: "env-vercel",
  XAI_API_KEY: "env-xai",
  XIAOMI_API_KEY: "env-xiaomi",
  XIAOMI_TOKEN_PLAN_AMS_API_KEY: "env-xiaomi-ams",
  XIAOMI_TOKEN_PLAN_CN_API_KEY: "env-xiaomi-cn",
  XIAOMI_TOKEN_PLAN_SGP_API_KEY: "env-xiaomi-sgp",
  ZAI_API_KEY: "env-zai",
  ZAI_CODING_CN_API_KEY: "env-zai-cn",
};
const ENV_FILES = { "/fixture/adc.json": true, "/fixture/stored-adc.json": true };

const FUTURE = Date.now() + 3600_000;

function errorData(error) {
  if (!error) return null;
  return { name: error.name, message: String(error.message ?? error), code: error.code };
}

function normalizeText(text) {
  return String(text)
    .replace(/https?:\/\/127\.0\.0\.1:\d+/g, "http://127.0.0.1:<PORT>")
    .replace(/127\.0\.0\.1:\d+/g, "127.0.0.1:<PORT>")
    // Node runtimes differ only by the trailing period on DOMException text.
    .replace(/This operation was aborted/g, "Operation was aborted")
    .replace(/The operation was aborted\.?/g, "Operation was aborted");
}

function normalize(value) {
  if (typeof value === "string") return normalizeText(value);
  if (Array.isArray(value)) return value.map(normalize);
  if (value && typeof value === "object") {
    const out = {};
    for (const [key, entry] of Object.entries(value)) {
      if (key === "timestamp" || key === "checkedAt" || key === "expires") continue;
      out[key] = normalize(entry);
    }
    return out;
  }
  return value;
}

function authContext(envMap, files = {}) {
  const reads = [];
  return {
    reads,
    ctx: {
      env: async name => {
        reads.push(name);
        const value = envMap[name];
        return typeof value === "string" && value.trim().length > 0 ? value : undefined;
      },
      fileExists: async path => {
        reads.push("file:" + path);
        return Boolean(files[path]);
      },
    },
  };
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

function memoryModels(initial = {}) {
  const entries = new Map(Object.entries(initial).map(([id, value]) => [id, structuredClone(value)]));
  return {
    async read(providerId) {
      const value = entries.get(providerId);
      return value === undefined ? undefined : structuredClone(value);
    },
    async write(providerId, entry) {
      entries.set(providerId, structuredClone(entry));
    },
    async delete(providerId) {
      entries.delete(providerId);
    },
  };
}

function collection(credentials, modelsStore, auth) {
  return providersAll.builtinModels({ credentials, modelsStore, authContext: auth.ctx });
}

function storedKey(id) {
  if (id === "google-vertex") return { type: "api_key" };
  if (id === "amazon-bedrock") return { type: "api_key", key: "stored-key", env: { AWS_PROFILE: "stored-profile" } };
  if (id === "cloudflare-workers-ai") {
    return { type: "api_key", key: "stored-cloudflare", env: { CLOUDFLARE_ACCOUNT_ID: "stored-account" } };
  }
  if (id === "cloudflare-ai-gateway") {
    return {
      type: "api_key",
      key: "stored-cloudflare",
      env: { CLOUDFLARE_ACCOUNT_ID: "stored-account", CLOUDFLARE_GATEWAY_ID: "stored-gateway" },
    };
  }
  return { type: "api_key", key: "stored-key" };
}

function storedEnv(id) {
  if (id === "amazon-bedrock") return { type: "api_key", env: { AWS_PROFILE: "stored-profile" } };
  if (id === "google-vertex") {
    return {
      type: "api_key",
      env: {
        GOOGLE_CLOUD_PROJECT: "stored-project",
        GOOGLE_CLOUD_LOCATION: "stored-location",
        GOOGLE_APPLICATION_CREDENTIALS: "/fixture/stored-adc.json",
      },
    };
  }
  if (id === "cloudflare-workers-ai") {
    return { type: "api_key", env: { CLOUDFLARE_ACCOUNT_ID: "stored-account" } };
  }
  if (id === "cloudflare-ai-gateway") {
    return {
      type: "api_key",
      env: { CLOUDFLARE_ACCOUNT_ID: "stored-account", CLOUDFLARE_GATEWAY_ID: "stored-gateway" },
    };
  }
  return { type: "api_key" };
}

function oauthAccess(id) {
  if (id === "github-copilot") return "tid=1;exp=2;proxy-ep=proxy.copilot.example;";
  if (id === "kimi-coding") return "kimi-access";
  if (id === "radius") return "radius-access";
  return `${id}-access`;
}

function oauthCredential(id) {
  const credential = { type: "oauth", access: oauthAccess(id), refresh: `${id}-refresh`, expires: FUTURE };
  if (id === "radius") credential.scope = "gateway offline_access";
  return credential;
}

function gatewayModel(id, provider) {
  return {
    id,
    name: id,
    reasoning: false,
    input: ["text"],
    cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
    contextWindow: 1000,
    maxTokens: 100,
    api: "pi-messages",
    provider,
  };
}

async function captured(call) {
  try {
    return { result: normalize(await call()), error: null };
  } catch (error) {
    return { result: null, error: normalize(errorData(error)) };
  }
}

async function authCapture(models, auth, id, overrides) {
  auth.reads.length = 0;
  try {
    const result = await models.getAuth(id, overrides);
    return {
      result: result ? normalize({ auth: result.auth, env: result.env, source: result.source }) : null,
      error: null,
      reads: [...auth.reads],
    };
  } catch (error) {
    return { result: null, error: normalize(errorData(error)), reads: [...auth.reads] };
  }
}

function publishRecorder() {
  const published = [];
  return {
    published,
    publish: async action => {
      published.push(normalize({
        persist: action.persist
          ? { models: action.persist.models.map(model => model.id), checkedAtType: typeof action.persist.checkedAt }
          : null,
        update: typeof action.update,
      }));
      if (action.update) action.update();
      return true;
    },
  };
}

async function withServer(handler, fn, fixedPort) {
  const requests = [];
  const server = http.createServer((request, response) => {
    let body = "";
    request.setEncoding("utf8");
    request.on("data", chunk => { body += chunk; });
    request.on("end", () => {
      const entry = {
        method: request.method,
        url: normalizeText(request.url),
        contentType: request.headers["content-type"] ?? null,
        authorization: request.headers.authorization ?? null,
        form: Object.fromEntries(new URLSearchParams(body)),
      };
      requests.push(entry);
      Promise.resolve(handler(request, response, body, entry)).catch(error => {
        if (!response.headersSent) response.statusCode = 500;
        if (!response.writableEnded) response.end(String(error));
      });
    });
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(fixedPort ?? 0, "127.0.0.1", resolve);
  });
  const port = server.address().port;
  try {
    return await fn(`http://127.0.0.1:${port}`, requests);
  } finally {
    server.closeAllConnections?.();
    await new Promise(resolve => server.close(resolve));
  }
}

export default function (pi) {
  pi.registerCommand("provider-callbacks", { description: "Built-in provider callback fixture", handler: async () => {
    const log = process.env.PI_FIXTURE_LOG;
    const record = (key, data) => fs.appendFileSync(log, JSON.stringify({ key, data: normalize(data) }) + "\n");
    const safe = async (key, fn) => {
      try { record(key, await fn()); }
      catch (error) { record(key, { fixtureError: normalize(errorData(error)) }); }
    };

    const providers = providersAll.builtinProviders();
    const byId = new Map(providers.map(provider => [provider.id, provider]));

    // Auth object metadata, including present-but-undefined keys.
    record("authShapes", providers.map(provider => ({
      id: provider.id,
      auth: Object.keys(provider.auth),
      apiKey: provider.auth.apiKey ? {
        keys: Object.keys(provider.auth.apiKey),
        name: provider.auth.apiKey.name,
        login: typeof provider.auth.apiKey.login,
        resolve: typeof provider.auth.apiKey.resolve,
      } : null,
      oauth: provider.auth.oauth ? {
        keys: Object.keys(provider.auth.oauth),
        name: provider.auth.oauth.name,
        isSubscription: provider.auth.oauth.isSubscription,
        loginLabel: provider.auth.oauth.loginLabel,
        login: typeof provider.auth.oauth.login,
        refresh: typeof provider.auth.oauth.refresh,
        toAuth: typeof provider.auth.oauth.toAuth,
      } : null,
    })));

    // ------------------------------------------------------------------
    // api-key resolution matrix: ambient, stored, explicit, check, reads.
    const emptyAuth = authContext({});
    const envAuth = authContext(ENV, ENV_FILES);
    const whitespaceEnv = Object.fromEntries(Object.keys(ENV).map(key => [key, "   "]));
    const whitespaceAuth = authContext(whitespaceEnv);

    const storedKeyCredentials = Object.fromEntries(providers.map(provider => [provider.id, storedKey(provider.id)]));
    const storedEnvCredentials = Object.fromEntries(providers.map(provider => [provider.id, storedEnv(provider.id)]));

    const emptyModels = collection(memoryCredentials(), memoryModels(), emptyAuth);
    const envModels = collection(memoryCredentials(), memoryModels(), envAuth);
    const whitespaceModels = collection(memoryCredentials(), memoryModels(), whitespaceAuth);
    const storedKeyModels = collection(memoryCredentials(storedKeyCredentials), memoryModels(), envAuth);
    const storedEnvModels = collection(memoryCredentials(storedEnvCredentials), memoryModels(), envAuth);

    for (const provider of providers) {
      const id = provider.id;
      const empty = await authCapture(emptyModels, emptyAuth, id);
      const env = await authCapture(envModels, envAuth, id);
      const whitespace = await authCapture(whitespaceModels, whitespaceAuth, id);
      const storedKey = await authCapture(storedKeyModels, envAuth, id);
      const storedEnv = await authCapture(storedEnvModels, envAuth, id);
      const explicit = await authCapture(emptyModels, emptyAuth, id, { apiKey: "explicit-key" });
      let check = null;
      try { check = normalize(await emptyModels.checkAuth(id)); }
      catch (error) { check = { error: normalize(errorData(error)) }; }
      let available = null;
      try { available = (await emptyModels.getAvailable(id)).length; }
      catch (error) { available = { error: normalize(errorData(error)) }; }
      record(`auth:${id}`, { empty, env, whitespace, storedKey, storedEnv, explicit, check, available });
    }

    // Multi-key and provider-specific resolvers need each fallback branch,
    // not just the complete environment used above.
    const variants = [];
    const variant = async (id, label, envMap, files = ENV_FILES, credential) => {
      const auth = authContext(envMap, files);
      const entries = credential === undefined ? {} : { [id]: credential };
      const models = collection(memoryCredentials(entries), memoryModels(), auth);
      variants.push({ id, label, ...await authCapture(models, auth, id) });
    };
    await variant("anthropic", "oauth-token", { ANTHROPIC_OAUTH_TOKEN: "v-oauth", ANTHROPIC_API_KEY: "v-api" });
    await variant("anthropic", "api-key", { ANTHROPIC_API_KEY: "v-api" });
    await variant("anthropic", "bearer-token", { ANTHROPIC_AUTH_TOKEN: "v-bearer", ANTHROPIC_OAUTH_TOKEN: "v-oauth" });
    await variant("anthropic", "federation", {
      ANTHROPIC_FEDERATION_RULE_ID: "v-rule",
      ANTHROPIC_ORGANIZATION_ID: "v-org",
      ANTHROPIC_IDENTITY_TOKEN_FILE: "/fixture/identity.jwt",
      ANTHROPIC_SERVICE_ACCOUNT_ID: "v-service",
      ANTHROPIC_WORKSPACE_ID: "v-workspace",
    });
    await variant("anthropic", "federation-incomplete", {
      ANTHROPIC_FEDERATION_RULE_ID: "v-rule",
      ANTHROPIC_ORGANIZATION_ID: "v-org",
    });
    await variant("amazon-bedrock", "bearer", { AWS_BEARER_TOKEN_BEDROCK: "v-bedrock", AWS_PROFILE: "v-profile" });
    await variant("amazon-bedrock", "profile", { AWS_PROFILE: "v-profile", AWS_ACCESS_KEY_ID: "v-id" });
    await variant("amazon-bedrock", "access-keys", { AWS_ACCESS_KEY_ID: "v-id", AWS_SECRET_ACCESS_KEY: "v-secret" });
    await variant("amazon-bedrock", "access-key-only", { AWS_ACCESS_KEY_ID: "v-id" });
    await variant("amazon-bedrock", "container-relative", { AWS_CONTAINER_CREDENTIALS_RELATIVE_URI: "/v2/v" });
    await variant("amazon-bedrock", "container-full", { AWS_CONTAINER_CREDENTIALS_FULL_URI: "http://127.0.0.1/v" });
    await variant("amazon-bedrock", "web-identity", { AWS_WEB_IDENTITY_TOKEN_FILE: "/fixture/aws-token" });
    await variant("amazon-bedrock", "none", {});
    await variant("google-vertex", "api-key", { GOOGLE_CLOUD_API_KEY: "v-vertex" });
    await variant("google-vertex", "adc-default", { GCLOUD_PROJECT: "v-project", GOOGLE_CLOUD_LOCATION: "v-location" }, {
      "~/.config/gcloud/application_default_credentials.json": true,
    });
    await variant("google-vertex", "adc-missing-location", { GOOGLE_CLOUD_PROJECT: "v-project" }, {
      "~/.config/gcloud/application_default_credentials.json": true,
    });
    await variant("google-vertex", "stored", { GOOGLE_CLOUD_API_KEY: "v-vertex" }, ENV_FILES, storedKey("google-vertex"));
    await variant("cloudflare-workers-ai", "credential-key", { CLOUDFLARE_ACCOUNT_ID: "v-account" }, ENV_FILES, storedKey("cloudflare-workers-ai"));
    await variant("cloudflare-workers-ai", "credential-account", { CLOUDFLARE_API_KEY: "v-key" }, ENV_FILES, storedEnv("cloudflare-workers-ai"));
    await variant("cloudflare-workers-ai", "mixed", { CLOUDFLARE_GATEWAY_ID: "v-gateway" }, ENV_FILES, storedKey("cloudflare-workers-ai"));
    await variant("cloudflare-workers-ai", "missing-account", {}, ENV_FILES, { type: "api_key", key: "v-key" });
    await variant("cloudflare-ai-gateway", "mixed", { CLOUDFLARE_GATEWAY_ID: "v-gateway" }, ENV_FILES, storedKey("cloudflare-ai-gateway"));
    await variant("cloudflare-ai-gateway", "missing-gateway", { CLOUDFLARE_API_KEY: "v-key", CLOUDFLARE_ACCOUNT_ID: "v-account" });
    record("authVariants", variants);
    const permanent = {type:"oauth", access:"permanent", refresh:"", expires:Number.MAX_SAFE_INTEGER};
    const openRouterAuth = byId.get("openrouter").auth.oauth;
    record("openrouterPermanentCredential", {
      sameObject: (await openRouterAuth.refresh(permanent, new AbortController().signal)) === permanent,
      auth: await openRouterAuth.toAuth(permanent),
    });

    // OAuth metadata, derivation, and stored-token resolution without refresh.
    for (const provider of providers.filter(entry => entry.auth.oauth)) {
      const id = provider.id;
      const oauth = provider.auth.oauth;
      const credential = oauthCredential(id);
      const credentials = memoryCredentials({ [id]: credential });
      const models = collection(credentials, memoryModels(), emptyAuth);
      const versions = [credential, { ...credential, access: "plain-access" }];
      if (id === "github-copilot") {
        versions.push({ ...credential, access: "plain-access", enterpriseUrl: "https://ghe.example.com" });
        versions.push({
          ...credential,
          access: "plain-access",
          enterpriseUrl: "https://ghe.example.com/enterprise",
        });
        versions.push({ ...credential, access: "tid=1;exp=2;proxy-ep=proxy.other.example;", enterpriseUrl: "ghe.example.com" });
      }
      const toAuth = [];
      for (const version of versions) {
        toAuth.push(await captured(() => oauth.toAuth(version)));
      }
      const storedAuth = await authCapture(models, emptyAuth, id);
      let check = null;
      try { check = normalize(await models.checkAuth(id)); }
      catch (error) { check = { error: normalize(errorData(error)) }; }
      record(`oauth:${id}`, { name: oauth.name, isSubscription: oauth.isSubscription, loginLabel: oauth.loginLabel, toAuth, stored: storedAuth, check });
    }

    // Copilot available-model filtering through the collection.
    const copilot = byId.get("github-copilot");
    const copilotIds = copilot.getModels().map(model => model.id);
    const copilotScenarios = [];
    for (const [label, credential] of [
      ["subset", { ...oauthCredential("github-copilot"), availableModelIds: [copilotIds[0], copilotIds[2]] }],
      ["all", oauthCredential("github-copilot")],
      ["malformed", { ...oauthCredential("github-copilot"), availableModelIds: [copilotIds[0], 7] }],
      ["apiKey", { type: "api_key", key: "copilot-key" }],
      ["empty", { ...oauthCredential("github-copilot"), availableModelIds: [] }],
    ]) {
      const models = collection(memoryCredentials({ "github-copilot": credential }), memoryModels(), emptyAuth);
      const available = await models.getAvailable("github-copilot");
      const all = await models.getAllAvailable("github-copilot");
      copilotScenarios.push({
        label,
        available: available.map(model => model.id),
        allTypes: all.map(model => `${model.type ?? "chat"}:${model.id}`),
        checked: await models.checkAuth("github-copilot"),
      });
    }
    record("copilotFilter", {
      total: copilotIds.length,
      types: copilot.getAllModels().reduce((counts, model) => {
        const type = model.type ?? "chat";
        counts[type] = (counts[type] ?? 0) + 1;
        return counts;
      }, {}),
      scenarios: copilotScenarios,
    });

    // Login prompt flows for api-key providers.
    async function loginScenario(id, { selects = [], secrets = [], texts = [], abortAfterPrompt = false } = {}) {
      const prompts = [];
      const notifications = [];
      const controller = new AbortController();
      let promptCount = 0;
      const credentials = memoryCredentials();
      const models = providersAll.builtinModels({ credentials, modelsStore: memoryModels(), authContext: emptyAuth.ctx });
      try {
        const credential = await models.login(id, "api_key", {
          signal: controller.signal,
          async prompt(prompt) {
            prompts.push(prompt);
            promptCount += 1;
            if (abortAfterPrompt && promptCount === 1) controller.abort();
            if (prompt.type === "select") return selects.shift();
            if (prompt.type === "secret") return secrets.shift();
            return texts.shift();
          },
          notify(message) { notifications.push(message); },
        });
        return { prompts, notifications, credential: normalize(credential), stored: normalize(credentials.dump()[id] ?? null) };
      } catch (error) {
        return { prompts, notifications, error: normalize(errorData(error)), stored: normalize(credentials.dump()[id] ?? null) };
      }
    }

    const logins = {};
    for (const provider of providers.filter(entry => entry.auth.apiKey)) {
      const id = provider.id;
      if (id === "amazon-bedrock") {
        logins[id] = {
          bearer: await loginScenario(id, { selects: ["bearer-token"], secrets: ["bedrock-token"] }),
          profile: await loginScenario(id, { selects: ["aws-profile"], texts: ["profile-name"] }),
          chain: await loginScenario(id, { selects: ["credential-chain"], texts: ["continue"] }),
          unknown: await loginScenario(id, { selects: ["nope"] }),
        };
      } else if (id === "google-vertex") {
        logins[id] = {
          apiKey: await loginScenario(id, { selects: ["api-key"], secrets: ["vertex-login-key"] }),
          adc: await loginScenario(id, { selects: ["adc"], texts: ["login-project", "login-location"] }),
          serviceAccount: await loginScenario(id, {
            selects: ["service-account"],
            texts: ["sa-project", "sa-location", "/fixture/sa.json"],
          }),
          unknown: await loginScenario(id, { selects: ["nope"] }),
        };
      } else if (id === "cloudflare-workers-ai" || id === "cloudflare-ai-gateway") {
        logins[id] = {
          normal: await loginScenario(id, {
            secrets: ["cloudflare-login-key"],
            texts: id === "cloudflare-workers-ai" ? ["login-account"] : ["login-account", "login-gateway"],
          }),
        };
      } else {
        logins[id] = {
          normal: await loginScenario(id, { secrets: ["login-key"] }),
          abortedBeforePrompt: await (async () => {
            const prompts = [];
            const credentials = memoryCredentials();
            const models = providersAll.builtinModels({ credentials, modelsStore: memoryModels(), authContext: emptyAuth.ctx });
            const controller = new AbortController();
            controller.abort();
            try {
              await models.login(id, "api_key", {
                signal: controller.signal,
                async prompt(prompt) { prompts.push(prompt); return "unused"; },
                notify() {},
              });
              return { prompts, error: null };
            } catch (error) {
              return { prompts, error: normalize(errorData(error)) };
            }
          })(),
          abortedAfterPrompt: await loginScenario(id, { secrets: ["unused"], abortAfterPrompt: true }),
        };
      }
    }
    record("logins", logins);

    // ------------------------------------------------------------------
    // Image generation and classification dispatch and error results.
    const imageProvider = byId.get("openrouter");
    const imageModel = imageProvider.getAllModels().find(model => model.type === "image");
    const classifierProvider = byId.get("typesafe");
    const classifierModel = classifierProvider.getAllModels().find(model => model.type === "classifier");
    const unconfigured = collection(memoryCredentials(), memoryModels(), emptyAuth);
    record("imageDispatch", {
      unconfigured: await unconfigured.generateImages(imageModel, { prompt: "fixture" }),
      unknownProvider: await unconfigured.generateImages({ ...imageModel, provider: "not-a-provider" }, { prompt: "fixture" }),
      unsupportedApi: await imageProvider.generateImages({ ...imageModel, api: "not-an-image-api" }, { prompt: "fixture" }, {}),
    });
    record("classifierDispatch", {
      unconfigured: await unconfigured.classify(classifierModel, { text: "fixture" }),
      unknownProvider: await unconfigured.classify({ ...classifierModel, provider: "not-a-provider" }, { text: "fixture" }),
      unsupportedApi: await classifierProvider.classify({ ...classifierModel, api: "not-a-classifier-api" }, { text: "fixture" }, {}),
    });
    const imageAbort = new AbortController();
    imageAbort.abort();
    const imageEnvAuth = authContext({ OPENROUTER_API_KEY: "env-openrouter" });
    const imageEnvModels = collection(memoryCredentials(), memoryModels(), imageEnvAuth);
    record("imageAborted", await imageEnvModels.generateImages(imageModel, { prompt: "fixture" }, { signal: imageAbort.signal }));
    const classifierAbort = new AbortController();
    classifierAbort.abort();
    const classifierEnvAuth = authContext({ TYPESAFE_API_KEY: "env-typesafe" });
    const classifierEnvModels = collection(memoryCredentials(), memoryModels(), classifierEnvAuth);
    record("classifierAborted", await classifierEnvModels.classify(classifierModel, { text: "fixture" }, { signal: classifierAbort.signal }));

    // ------------------------------------------------------------------
    await withServer((request, response, body, entry) => {
      entry.payload = JSON.parse(body);
      delete entry.form;
      entry.modelHeader = request.headers["x-model"] ?? null;
      entry.optionHeader = request.headers["x-option"] ?? null;
      entry.removed = request.headers["x-remove"] ?? null;
      entry.profileHeader = request.headers["x-profile-only"] ?? null;
      response.setHeader("Content-Type", "application/json");
      const classification = {answers:{check:{type:"noul", noul:0.875}}, usage:{input_tokens:4, output_tokens:2}};
      let result = classification;
      if (request.url.endsWith("/run")) {
        result = {success:true, result:{state:"Completed", result:classification}};
      } else if (request.url.endsWith("/chat/completions")) {
        result = {id:"image-fixture", choices:[{message:{content:"preview",images:[{image_url:{url:"data:image/png;base64,YQ=="}}]}}],
                  usage:{prompt_tokens:4,completion_tokens:2}};
      }
      response.end(JSON.stringify(result));
    }, async (baseUrl, requests) => {
      const route = model => ({...model, baseUrl:baseUrl + "/v1",
        headers:{"X-Model":"literal-model", "X-Option":"default", "X-Remove":"remove-me"}});
      const options = {apiKey:"fixture-explicit", headers:{"x-option":"per-call", "x-remove":null}};
      const images = await imageProvider.generateImages(route(imageModel), {input:[{type:"text",text:"preview"}]}, options);
      const context = {state:{text:"hi"}, questions:{check:{type:"bool",instructions:"A greeting?",criteria:{true:"yes", false:"no"}}}};
      const answers = await classifierProvider.classify(route(classifierModel), context, options);
      const cloudflare = byId.get("cloudflare-workers-ai");
      const cfModel = route(cloudflare.getAllModels().find(model => model.type === "classifier"));
      cfModel.baseUrl = baseUrl + "/accounts/{CLOUDFLARE_ACCOUNT_ID}/ai";
      const workersAI = await cloudflare.classify(cfModel, context, {...options,env:{CLOUDFLARE_ACCOUNT_ID:"acct-fixture"}});
      record("successfulMedia", {images, answers, workersAI, requests});
    });

    // ------------------------------------------------------------------
    // SDK media transport hooks: custom fetch, payload rewrite, response
    // observation, retries, timeouts, cancellation, and callback failures.
    const mediaContext = {state:{text:"hi"}, questions:{check:{type:"bool",instructions:"A greeting?",criteria:{true:"yes", false:"no"}}}};
    const mediaRoute = (model, baseUrl, scenario, suffix = "/v1") => ({
      ...model,
      baseUrl: baseUrl + suffix,
      headers: {...model.headers, "X-Scenario": scenario, "X-Model": "literal-model", "X-Option": "default"},
    });
    function requestData(request, body) {
      const headers = Object.fromEntries(Object.entries(initHeaders(request)));
      return {
        url: normalizeText(request.url),
        scenario: request.headers["x-scenario"] ?? null,
        authorization: request.headers.authorization ?? null,
        fetchHeader: request.headers["x-fetch-hook"] ?? null,
        optionHeader: request.headers["x-option"] ?? null,
        removed: request.headers["x-remove"] ?? null,
        payload: JSON.parse(body),
        headers,
      };
    }
    function initHeaders(request) {
      const result = {};
      for (const name of ["x-scenario", "x-model", "x-option", "x-remove"]) {
        if (request.headers[name] !== undefined) result[name] = request.headers[name];
      }
      return result;
    }

    await withServer((request, response, body, entry) => {
      Object.assign(entry, requestData(request, body));
      delete entry.form;
      response.setHeader("Content-Type", "application/json");
      response.setHeader("x-hook-response", "fixture-response");
      const classification = {answers:{check:{type:"noul", noul:0.875}}, usage:{input_tokens:4, output_tokens:2}};
      if (request.url.endsWith("/chat/completions")) {
        response.end(JSON.stringify({id:"image-hook", choices:[{message:{content:"hook preview",images:[{image_url:{url:"data:image/png;base64,YQ=="}}]}}], usage:{prompt_tokens:4,completion_tokens:2}}));
      } else if (request.url.endsWith("/run")) {
        response.end(JSON.stringify({success:true, result:{state:"Completed", result:classification}}));
      } else {
        response.end(JSON.stringify(classification));
      }
    }, async (baseUrl, requests) => {
      const fetches = [];
      const payloads = [];
      const responses = [];
      const options = label => {
        const customFetch = async (url, init) => {
          const raw = init.headers instanceof Headers ? Object.fromEntries(init.headers) : (init.headers ?? {});
          const headers = Object.fromEntries(Object.entries(raw).map(([name, value]) => [name.toLowerCase(), String(value)]));
          let sent = null;
          try { sent = JSON.parse(init.body); } catch {}
          fetches.push({
            label,
            url: normalizeText(String(url)),
            method: init.method,
            authorization: headers.authorization ?? null,
            fetchHeader: headers["x-fetch-hook"] ?? null,
            optionHeader: headers["x-option"] ?? null,
            scenario: headers["x-scenario"] ?? null,
            hasSignal: init.signal instanceof AbortSignal,
            payload: sent,
          });
          return fetch(String(url), {
            ...init,
            headers: {...headers, "x-fetch-hook": label, authorization: (headers.authorization ?? "none") + "+fetch"},
          });
        };
        return {
          apiKey: "fixture-explicit",
          headers: {"x-option": "per-call", "x-remove": null},
          maxRetries: 0,
          fetch: customFetch,
          onPayload: async (payload, model) => {
            payloads.push({label, op: model.id, model: payload?.model ?? null, keys: Object.keys(payload ?? {}).sort()});
            return {...payload, xHook: label};
          },
          onResponse: async (response, model) => {
            responses.push({
              label,
              op: model.id,
              status: response.status,
              hookHeader: response.headers["x-hook-response"] ?? null,
              contentType: response.headers["content-type"] ?? null,
            });
          },
        };
      };
      const [images, answers, workersAI] = await Promise.all([
        imageProvider.generateImages(mediaRoute(imageModel, baseUrl, "image-hooks"), {input:[{type:"text",text:"preview"}]}, options("image")),
        classifierProvider.classify(mediaRoute(classifierModel, baseUrl, "system-hooks"), mediaContext, options("system-one")),
        byId.get("cloudflare-workers-ai").classify(
          mediaRoute(byId.get("cloudflare-workers-ai").getAllModels().find(model => model.type === "classifier"), baseUrl, "cloudflare-hooks", "/accounts/{CLOUDFLARE_ACCOUNT_ID}/ai"),
          mediaContext,
          {...options("cloudflare"), env:{CLOUDFLARE_ACCOUNT_ID:"acct-fixture"}},
        ),
      ]);
      const order = (a, b) => `${a.label}:${a.op ?? ""}:${a.url ?? ""}`.localeCompare(`${b.label}:${b.op ?? ""}:${b.url ?? ""}`);
      record("mediaHooks", {
        images,
        answers,
        workersAI,
        requests: requests.sort((a, b) => a.url.localeCompare(b.url)),
        fetches: fetches.sort(order),
        payloads: payloads.sort((a, b) => `${a.label}:${a.op}`.localeCompare(`${b.label}:${b.op}`)),
        responses: responses.sort((a, b) => `${a.label}:${a.op}`.localeCompare(`${b.label}:${b.op}`)),
      });
    });

    const classification = {answers:{check:{type:"noul", noul:0.875}}, usage:{input_tokens:4, output_tokens:2}};
    const retryCounts = new Map();
    const retryCalls = [];
    await withServer((request, response, body, entry) => {
      Object.assign(entry, requestData(request, body));
      delete entry.form;
      entry.attempt = (retryCounts.get(entry.scenario) ?? 0) + 1;
      retryCounts.set(entry.scenario, entry.attempt);
      const send = (status, data, headers = {}) => {
        response.statusCode = status;
        for (const [name, value] of Object.entries(headers)) response.setHeader(name, value);
        response.setHeader("content-type", "application/json");
        response.end(typeof data === "string" ? data : JSON.stringify(data));
      };
      if (entry.scenario === "image-retry-once" && entry.attempt === 1) {
        return send(500, {error:{message:"image temporary"}}, {"retry-after-ms":"0"});
      }
      if (entry.scenario === "image-fail") {
        return send(500, {error:{message:"image failed"}}, {"retry-after-ms":"0"});
      }
      if (entry.scenario === "system-retry-once" && entry.attempt === 1) {
        return send(500, "temporary", {"retry-after-ms":"0"});
      }
      if (entry.scenario === "cloudflare-no-retry") {
        return send(503, "maintenance", {"x-should-retry":"false"});
      }
      if (entry.scenario === "system-max-delay") {
        return send(429, "slow down", {"retry-after":"277403"});
      }
      if ((entry.scenario === "system-timeout-once" && entry.attempt === 1) || entry.scenario === "system-timeout-all") {
        setTimeout(() => {
          if (!response.writableEnded) send(200, classification);
        }, 2000).unref?.();
        return;
      }
      if (request.url.endsWith("/chat/completions")) {
        return send(200, {id:"image-retry", choices:[{message:{content:"retry preview",images:[{image_url:{url:"data:image/png;base64,YQ=="}}]}}], usage:{prompt_tokens:4,completion_tokens:2}});
      }
      if (request.url.endsWith("/run")) {
        return send(200, {success:true, result:{state:"Completed", result:classification}});
      }
      return send(200, classification);
    }, async (baseUrl, requests) => {
      const options = (scenario, extra = {}) => {
        const stats = {scenario, payload:0, fetches:0, responses:0};
        retryCalls.push(stats);
        return {
          apiKey: "fixture-explicit",
          headers: {"x-scenario": scenario},
          maxRetries: 0,
          fetch: (url, init) => { stats.fetches += 1; return fetch(url, init); },
          onPayload: payload => { stats.payload += 1; return payload; },
          onResponse: () => { stats.responses += 1; },
          ...extra,
        };
      };
      const retries = {};
      retries.imageRetryOnce = await imageProvider.generateImages(
        mediaRoute(imageModel, baseUrl, "image-retry-once"),
        {input:[{type:"text",text:"retry"}]},
        options("image-retry-once", {maxRetries:1}),
      );
      retries.imageFail = await imageProvider.generateImages(
        mediaRoute(imageModel, baseUrl, "image-fail"),
        {input:[{type:"text",text:"fail"}]},
        options("image-fail"),
      );
      retries.systemRetryOnce = await classifierProvider.classify(
        mediaRoute(classifierModel, baseUrl, "system-retry-once"),
        mediaContext,
        options("system-retry-once", {maxRetries:1}),
      );
      retries.cloudflareNoRetry = await byId.get("cloudflare-workers-ai").classify(
        mediaRoute(byId.get("cloudflare-workers-ai").getAllModels().find(model => model.type === "classifier"), baseUrl, "cloudflare-no-retry", "/accounts/{CLOUDFLARE_ACCOUNT_ID}/ai"),
        mediaContext,
        {...options("cloudflare-no-retry", {maxRetries:2}), env:{CLOUDFLARE_ACCOUNT_ID:"acct-fixture"}},
      );
      retries.systemMaxDelay = await classifierProvider.classify(
        mediaRoute(classifierModel, baseUrl, "system-max-delay"),
        mediaContext,
        options("system-max-delay", {maxRetries:2, maxRetryDelayMs:1000}),
      );
      retries.systemTimeoutOnce = await classifierProvider.classify(
        mediaRoute(classifierModel, baseUrl, "system-timeout-once"),
        mediaContext,
        options("system-timeout-once", {maxRetries:1, timeoutMs:300}),
      );
      retries.systemTimeoutAll = await classifierProvider.classify(
        mediaRoute(classifierModel, baseUrl, "system-timeout-all"),
        mediaContext,
        options("system-timeout-all", {maxRetries:1, timeoutMs:300}),
      );
      // A custom fetch can observe the SDK timeout and still return a valid
      // response. The provider classifies a timeout only if the fetch throws.
      retries.systemIgnoresTimeout = await classifierProvider.classify(
        mediaRoute(classifierModel, baseUrl, "system-ignores-timeout"), mediaContext,
        {apiKey:"fixture-explicit", maxRetries:0, timeoutMs:5, fetch:async (_url, init) => {
          if (!init.signal.aborted) {
            await new Promise(resolve => init.signal.addEventListener("abort", resolve, {once:true}));
          }
          return new Response(JSON.stringify(classification), {headers:{"content-type":"application/json"}});
        }},
      );
      record("mediaRetries", {retries, calls: retryCalls, requests: requests.sort((a, b) => `${a.scenario}:${a.attempt}`.localeCompare(`${b.scenario}:${b.attempt}`))});
    });

    // Cancellation before and during an in-flight hook request.
    const abortAuth = authContext({TYPESAFE_API_KEY:"env-typesafe"});
    const abortModels = collection(memoryCredentials(), memoryModels(), abortAuth);
    const abortCounts = {payload:0, fetch:0, response:0};
    const abortController = new AbortController();
    const duringAbort = abortModels.classify(
      {...classifierModel, baseUrl:"http://127.0.0.1:9/v1"},
      mediaContext,
      {
        apiKey: "fixture-explicit",
        signal: abortController.signal,
        maxRetries: 2,
        onPayload: payload => { abortCounts.payload += 1; return payload; },
        onResponse: () => { abortCounts.response += 1; },
        fetch: (_url, init) => new Promise((_resolve, reject) => {
          abortCounts.fetch += 1;
          const abort = () => reject(init.signal.reason ?? new DOMException("This operation was aborted", "AbortError"));
          if (init.signal.aborted) abort();
          else init.signal.addEventListener("abort", abort, {once:true});
        }),
      },
    );
    setTimeout(() => abortController.abort(), 50);
    const duringAbortResult = await duringAbort;
    const preAbort = new AbortController();
    preAbort.abort();
    const preAbortCounts = {payload:0, fetch:0, response:0};
    const preAbortResult = await abortModels.classify(
      {...classifierModel, baseUrl:"http://127.0.0.1:9/v1"},
      mediaContext,
      {
        apiKey:"fixture-explicit",
        signal:preAbort.signal,
        onPayload: payload => { preAbortCounts.payload += 1; return payload; },
        onResponse: () => { preAbortCounts.response += 1; },
        fetch: () => { preAbortCounts.fetch += 1; throw new Error("must not fetch"); },
      },
    );
    record("mediaAborts", {during:{result:duringAbortResult, counts:abortCounts}, before:{result:preAbortResult, counts:preAbortCounts}});

    // Callback exceptions must surface unchanged and must not retry.
    const hookErrors = {};
    hookErrors.fetch = await imageProvider.generateImages(
      {...imageModel, baseUrl:"http://127.0.0.1:9/v1"},
      {input:[{type:"text",text:"fetch error"}]},
      {apiKey:"fixture-explicit", maxRetries:2, onPayload:()=>undefined, fetch:()=>{ throw new Error("fetch boom"); }},
    );
    hookErrors.payload = await imageProvider.generateImages(
      {...imageModel, baseUrl:"http://127.0.0.1:9/v1"},
      {input:[{type:"text",text:"payload error"}]},
      {apiKey:"fixture-explicit", maxRetries:2, onPayload:()=>{ throw new Error("payload boom"); }, fetch:()=>{ throw new Error("must not fetch"); }},
    );
    hookErrors.systemFetch = await classifierProvider.classify(
      {...classifierModel, baseUrl:"http://127.0.0.1:9/v1"},
      mediaContext,
      {apiKey:"fixture-explicit", maxRetries:2, onPayload:payload=>payload, fetch:()=>{ throw new Error("classifier fetch boom"); }},
    );
    hookErrors.systemPayload = await classifierProvider.classify(
      {...classifierModel, baseUrl:"http://127.0.0.1:9/v1"},
      mediaContext,
      {apiKey:"fixture-explicit", maxRetries:2, onPayload:()=>{ throw new Error("classifier payload boom"); }, fetch:()=>{ throw new Error("must not fetch"); }},
    );
    await withServer((request, response, body, entry) => {
      Object.assign(entry, requestData(request, body));
      delete entry.form;
      response.setHeader("Content-Type", "application/json");
      const classification = {answers:{check:{type:"noul", noul:0.875}}, usage:{input_tokens:4, output_tokens:2}};
      if (request.url.endsWith("/chat/completions")) {
        response.end(JSON.stringify({id:"image-response-error", choices:[{message:{content:"ok",images:[]}}], usage:{prompt_tokens:1,completion_tokens:1}}));
      } else {
        response.end(JSON.stringify(classification));
      }
    }, async (baseUrl, requests) => {
      hookErrors.response = await imageProvider.generateImages(
        mediaRoute(imageModel, baseUrl, "response-error"),
        {input:[{type:"text",text:"response error"}]},
        {apiKey:"fixture-explicit", maxRetries:2, onPayload:payload=>payload, onResponse:()=>{ throw new Error("response boom"); }},
      );
      hookErrors.systemResponse = await classifierProvider.classify(
        mediaRoute(classifierModel, baseUrl, "classifier-response-error"),
        mediaContext,
        {apiKey:"fixture-explicit", maxRetries:2, onPayload:payload=>payload, onResponse:()=>{ throw new Error("classifier response boom"); }},
      );
      record("mediaHookErrors", {...hookErrors, requests});
    });

    // Radius persisted restore, legacy import, gateway network, abort, and OAuth.
    const radiusModelId = byId.get("radius").getModels()[0].id;
    const restoredProvider = providersAll.radiusProvider();
    const restored = publishRecorder();
    const restoredStored = {
      models: [
        { ...gatewayModel(radiusModelId, "radius"), baseUrl: "https://stored.example/v1", name: "Stored Balanced" },
        gatewayModel("stored-only", "radius"),
      ],
      checkedAt: 123,
    };
    await restoredProvider.refreshModels({
      stored: restoredStored,
      credential: { type: "oauth", access: "access", refresh: "refresh", expires: FUTURE },
      allowNetwork: false,
      signal: new AbortController().signal,
      publish: restored.publish,
    });
    const restoredModels = restoredProvider.getModels();
    const restoredRecord = {
      published: restored.published,
      count: restoredModels.length,
      ids: restoredModels.map(model => model.id),
      balanced: normalize(restoredModels[0]),
      storedOnly: normalize(restoredModels.find(model => model.id === "stored-only")),
    };

    const customProvider = providersAll.radiusProvider({ id: "custom-radius", name: "Custom Radius", gateway: "https://gateway.example/" });
    const custom = publishRecorder();
    await customProvider.refreshModels({
      stored: { models: [gatewayModel("custom-model", "custom-radius"), gatewayModel("other", "radius")] },
      credential: { type: "oauth", access: "access", refresh: "refresh", expires: FUTURE },
      allowNetwork: false,
      signal: new AbortController().signal,
      publish: custom.publish,
    });
    const customModels = customProvider.getModels();
    record("radiusRestore", {
      default: restoredRecord,
      custom: {
        count: customModels.length,
        models: customModels,
        baseUrl: customProvider.baseUrl ?? null,
        keys: Object.keys(customProvider).sort(),
        published: custom.published,
      },
    });

    const legacyModel = gatewayModel("legacy-model", "radius");
    const legacyProvider = providersAll.radiusProvider();
    const legacy = publishRecorder();
    await legacyProvider.refreshModels({
      stored: undefined,
      credential: {
        type: "oauth",
        access: "legacy-access",
        refresh: "legacy-refresh",
        expires: FUTURE,
        gatewayConfig: { baseUrl: "https://legacy.example/v1", models: [legacyModel, { id: 3 }, null] },
      },
      allowNetwork: false,
      signal: new AbortController().signal,
      publish: legacy.publish,
    });
    const legacyInvalid = publishRecorder();
    await legacyProvider.refreshModels({
      stored: undefined,
      credential: {
        type: "oauth",
        access: "access",
        refresh: "refresh",
        expires: FUTURE,
        gatewayConfig: { baseUrl: 3, models: [legacyModel] },
      },
      allowNetwork: false,
      signal: new AbortController().signal,
      publish: legacyInvalid.publish,
    });
    record("radiusLegacy", {
      models: legacyProvider.getModels().map(model => normalize(model)),
      published: legacy.published,
      invalidPublished: legacyInvalid.published,
    });

    const refreshModel = gatewayModel("refresh-model", "radius");
    const refreshConfig = { baseUrl: "https://gateway.example/v1", models: [refreshModel, gatewayModel("refresh-two", "radius")] };
    await withServer((request, response) => {
      response.setHeader("content-type", "application/json");
      response.end(JSON.stringify(refreshConfig));
    }, async (url, requests) => {
      const provider = providersAll.radiusProvider({ gateway: url });
      const published = publishRecorder();
      await provider.refreshModels({
        stored: undefined,
        credential: { type: "oauth", access: "radius-access-token", refresh: "refresh", expires: FUTURE },
        allowNetwork: true,
        signal: new AbortController().signal,
        publish: published.publish,
      });
      record("radiusNetwork", {
        requests,
        published: published.published,
        models: provider.getModels().map(model => normalize(model)),
      });
    });

    await withServer((request, response) => {
      response.statusCode = 503;
      response.end("gateway unavailable");
    }, async (url, requests) => {
      const provider = providersAll.radiusProvider({ gateway: url });
      const result = await captured(() => provider.refreshModels({
        stored: undefined,
        credential: { type: "oauth", access: "access", refresh: "refresh", expires: FUTURE },
        allowNetwork: true,
        signal: new AbortController().signal,
        publish: async () => true,
      }));
      record("radiusHttpError", { requests, result });
    });

    await withServer((request, response) => {
      response.setHeader("content-type", "application/json");
      response.end(JSON.stringify({ baseUrl: 7 }));
    }, async url => {
      const provider = providersAll.radiusProvider({ gateway: url });
      const result = await captured(() => provider.refreshModels({
        stored: undefined,
        credential: { type: "oauth", access: "access", refresh: "refresh", expires: FUTURE },
        allowNetwork: true,
        signal: new AbortController().signal,
        publish: async () => true,
      }));
      record("radiusInvalidConfig", result);
    });

    await withServer((request, response) => {
      setTimeout(() => {
        if (!response.writableEnded) response.end(JSON.stringify(refreshConfig));
      }, 5000).unref?.();
    }, async url => {
      const provider = providersAll.radiusProvider({ gateway: url });
      const controller = new AbortController();
      const pending = captured(() => provider.refreshModels({
        stored: undefined,
        credential: { type: "oauth", access: "access", refresh: "refresh", expires: FUTURE },
        allowNetwork: true,
        signal: controller.signal,
        publish: async () => true,
      }));
      setTimeout(() => controller.abort(), 100);
      const result = await pending;
      record("radiusAbort", { result, aborted: controller.signal.aborted });
    });

    // Radius OAuth refresh through Models.getAuth, against a loopback gateway.
    await withServer((request, response) => {
      if (request.url === "/v1/oauth/token") {
        response.setHeader("content-type", "application/json");
        response.end(JSON.stringify({
          access_token: "new-radius-access",
          refresh_token: "new-radius-refresh",
          expires_in: 3600,
          scope: "gateway offline_access",
        }));
        return;
      }
      response.statusCode = 404;
      response.end("missing");
    }, async (url, requests) => {
      const credentials = memoryCredentials({
        radius: { type: "oauth", access: "old-radius-access", refresh: "old-radius-refresh", expires: Date.now() - 1000 },
      });
      const models = providersAll.builtinModels({ credentials, modelsStore: memoryModels(), authContext: emptyAuth.ctx });
      models.setProvider(providersAll.radiusProvider({ gateway: url }));
      const result = await captured(() => models.getAuth("radius"));
      record("radiusOAuthRefresh", {
        result,
        requests,
        credential: normalize(credentials.dump().radius),
        expiresFuture: credentials.dump().radius.expires > Date.now(),
      });
    });

    // OpenRouter refresh is offline: the permanent credential is reused as-is.
    {
      const credentials = memoryCredentials({
        openrouter: { type: "oauth", access: "openrouter-access", refresh: "", expires: 0 },
      });
      const models = providersAll.builtinModels({ credentials, modelsStore: memoryModels(), authContext: emptyAuth.ctx });
      const result = await captured(() => models.getAuth("openrouter"));
      record("openrouterOAuthRefresh", { result, credential: normalize(credentials.dump().openrouter) });
    }

    // Kimi subscription refresh through Models.getAuth. The OAuth host comes
    // from the process environment and points at the loopback server below.
    const kimiHost = process.env.KIMI_CODE_OAUTH_HOST;
    const kimiPort = kimiHost ? Number(new URL(kimiHost).port) : 0;
    await withServer((request, response) => {
      response.setHeader("content-type", "application/json");
      response.end(JSON.stringify({
        access_token: "new-kimi-access",
        refresh_token: "new-kimi-refresh",
        expires_in: 3600,
      }));
    }, async (url, requests) => {
      const credentials = memoryCredentials({
        "kimi-coding": { type: "oauth", access: "old-kimi-access", refresh: "old-kimi-refresh", expires: Date.now() - 1000 },
      });
      const models = providersAll.builtinModels({ credentials, modelsStore: memoryModels(), authContext: emptyAuth.ctx });
      const result = await captured(() => models.getAuth("kimi-coding"));
      record("kimiOAuthRefresh", {
        result,
        requests,
        credential: normalize(credentials.dump()["kimi-coding"]),
        expiresFuture: credentials.dump()["kimi-coding"].expires > Date.now(),
      });
    }, kimiPort);

    record("done", true);
  }});
}
'''


def free_port():
    sock = socket.socket()
    try:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]
    finally:
        sock.close()


def env_for(root, kimi_port):
    system_env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TMPDIR", "TEMP", "TMP") if k in os.environ}
    return dict(system_env, HOME=str(root), USERPROFILE=str(root), PI_CODING_AGENT_DIR=str(root / "agent"),
                PI_FIXTURE_LOG=str(root / "fixture.log"), PI_OFFLINE="1", NO_COLOR="1", FORCE_COLOR="0",
                NO_PROXY="127.0.0.1,localhost", no_proxy="127.0.0.1,localhost",
                KIMI_CODE_OAUTH_HOST=f"http://127.0.0.1:{kimi_port}")


def scrub(value):
    if isinstance(value, str):
        return (value.replace("The operation was aborted.", "Operation was aborted")
                .replace("This operation was aborted", "Operation was aborted")
                .replace("The operation was aborted", "Operation was aborted"))
    if isinstance(value, list):
        return [scrub(entry) for entry in value]
    if isinstance(value, dict):
        return {key: scrub(entry) for key, entry in value.items()}
    return value


def norm(text, root):
    return text.replace(str(root), "<ROOT>").replace("pi-port", "pi")


def run(binary, root, kimi_port, timeout=180):
    process = subprocess.Popen(
        [binary, "--mode", "rpc", "--offline", "--no-session", "-e", str(root / "callbacks.ts")],
        cwd=root / "work", env=env_for(root, kimi_port), text=True,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=1,
    )
    assert process.stdin and process.stdout and process.stderr
    process.stdin.write('{"type":"prompt","id":"p1","message":"/provider-callbacks"}\n')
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
                if '"id":"p1"' in line and '"type":"response"' in line:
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


def scenario(binary):
    root = Path(tempfile.mkdtemp(prefix="sdk-provider-callbacks-")).resolve()
    kimi_port = free_port()
    try:
        (root / "agent").mkdir()
        (root / "work").mkdir()
        (root / "agent" / "models.json").write_text(json.dumps({"providers": {
            name: {"apiKey": "fixture-profile", "headers": {"x-profile-only": "profile-header"}}
            for name in ("openrouter", "typesafe", "cloudflare-workers-ai")
        }}))
        (root / "callbacks.ts").write_text(EXT)
        code, stdout, stderr = run(binary, root, kimi_port)
        records = {}
        log = root / "fixture.log"
        if log.exists():
            for line in log.read_text().splitlines():
                item = json.loads(line)
                records[item["key"]] = scrub(item["data"])
        return {
            "records": records,
            "rpc": {"code": code, "error": "" if code == 0 and '"isError":true' not in stdout else stderr.strip()[-2000:],
                    "prompt": '"id":"p1"' in stdout},
        }
    finally:
        shutil.rmtree(root, ignore_errors=True)


def main():
    results = {}
    for label, binary in [("pi", PI), ("rust", RUST)]:
        results[label] = scenario(binary)
        print(f"--- {label} ---")
        print(json.dumps(results[label], indent=1, sort_keys=True)[:4000])
    if results["pi"]["records"].get("done") is not True:
        FAIL.append("pi fixture incomplete")
    if results["rust"]["records"].get("done") is not True:
        FAIL.append("rust fixture incomplete")
    for label, result in results.items():
        records = result["records"]
        if records.get("openrouterPermanentCredential") != {"sameObject": True, "auth": {"apiKey": "permanent"}}:
            FAIL.append(f"{label} OpenRouter permanent credential")
        for provider in ("anthropic", "openai", "openai-codex", "openrouter", "xai", "github-copilot"):
            if not records.get(f"oauth:{provider}", {}).get("toAuth"):
                FAIL.append(f"{label} missing OAuth observations for {provider}")
        ignored_timeout = records["mediaRetries"]["retries"]["systemIgnoresTimeout"]
        if ignored_timeout.get("stopReason") != "stop" or ignored_timeout.get("answers", {}).get("check", {}).get("probability") != 0.875:
            FAIL.append(f"{label} custom fetch result after timeout")
        media = records.get("successfulMedia", {})
        paths = [r["url"] for r in media.get("requests", [])]
        if paths != ["/v1/chat/completions", "/v1/systemone", "/accounts/acct-fixture/ai/run"]:
            FAIL.append(f"{label} SDK media endpoints: {paths}")
        for key in ("images", "answers", "workersAI"):
            if media.get(key, {}).get("stopReason") != "stop":
                FAIL.append(f"{label} SDK {key} result")
        for request in media.get("requests", []):
            if (request.get("authorization"), request.get("modelHeader"), request.get("optionHeader"), request.get("removed"), request.get("profileHeader")) != (
                "Bearer fixture-explicit", "literal-model", "per-call", None, None
            ):
                FAIL.append(f"{label} SDK media request headers")
    keys = sorted(set(results["pi"]["records"]) | set(results["rust"]["records"]))
    for key in keys:
        left = results["pi"]["records"].get(key)
        right = results["rust"]["records"].get(key)
        if left != right:
            FAIL.append(str(key))
            print(f"MISMATCH {key}:\n  pi  ={json.dumps(left, sort_keys=True)[:4000]}\n  rust={json.dumps(right, sort_keys=True)[:4000]}")
    if results["pi"]["rpc"] != results["rust"]["rpc"]:
        FAIL.append("rpc")
        print(f"MISMATCH rpc:\n  pi  ={results['pi']['rpc']}\n  rust={results['rust']['rpc']}")
    print("RESULT:", "FAIL " + ",".join(FAIL) if FAIL else "PASS")
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
