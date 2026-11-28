// From earendil-works/pi v1.0.0, packages/ai/src/models.ts and dependencies. MIT license in this directory.
var __require = /* @__PURE__ */ ((x) => typeof require !== "undefined" ? require : typeof Proxy !== "undefined" ? new Proxy(x, {
  get: (a, b) => (typeof require !== "undefined" ? require : a)[b]
}) : x)(function(x) {
  if (typeof require !== "undefined") return require.apply(this, arguments);
  throw Error('Dynamic require of "' + x + '" is not supported');
});

// src/utils/event-stream.ts
var FifoQueue = class {
  incoming = [];
  outgoing = [];
  get length() {
    return this.incoming.length + this.outgoing.length;
  }
  enqueue(value) {
    this.incoming.push(value);
  }
  dequeue() {
    if (this.outgoing.length === 0) {
      while (this.incoming.length > 0) {
        this.outgoing.push(this.incoming.pop());
      }
    }
    return this.outgoing.pop();
  }
};
var EventStream = class {
  queue = new FifoQueue();
  waiting = new FifoQueue();
  done = false;
  finalResultPromise;
  resolveFinalResult;
  isComplete;
  extractResult;
  constructor(isComplete, extractResult) {
    this.isComplete = isComplete;
    this.extractResult = extractResult;
    this.finalResultPromise = new Promise((resolve) => {
      this.resolveFinalResult = resolve;
    });
  }
  push(event) {
    if (this.done) return;
    if (this.isComplete(event)) {
      this.done = true;
      this.resolveFinalResult(this.extractResult(event));
    }
    const waiter = this.waiting.dequeue();
    if (waiter) {
      waiter({ value: event, done: false });
    } else {
      this.queue.enqueue(event);
    }
  }
  end(result) {
    this.done = true;
    if (result !== void 0) {
      this.resolveFinalResult(result);
    }
    while (this.waiting.length > 0) {
      const waiter = this.waiting.dequeue();
      waiter({ value: void 0, done: true });
    }
  }
  async *[Symbol.asyncIterator]() {
    while (true) {
      if (this.queue.length > 0) {
        yield this.queue.dequeue();
      } else if (this.done) {
        return;
      } else {
        const result = await new Promise((resolve) => this.waiting.enqueue(resolve));
        if (result.done) return;
        yield result.value;
      }
    }
  }
  result() {
    return this.finalResultPromise;
  }
};
var AssistantMessageEventStream = class extends EventStream {
  constructor() {
    super(
      (event) => event.type === "done" || event.type === "error",
      (event) => {
        if (event.type === "done") {
          return event.message;
        } else if (event.type === "error") {
          return event.error;
        }
        throw new Error("Unexpected event type for final result");
      }
    );
  }
};
function createAssistantMessageEventStream() {
  return new AssistantMessageEventStream();
}

// src/api/lazy.ts
function createSetupErrorMessage(model, error) {
  return {
    role: "assistant",
    content: [],
    api: model.api,
    provider: model.provider,
    model: model.id,
    usage: {
      input: 0,
      output: 0,
      cacheRead: 0,
      cacheWrite: 0,
      totalTokens: 0,
      cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 }
    },
    stopReason: "error",
    errorMessage: error instanceof Error ? error.message : String(error),
    timestamp: Date.now()
  };
}
function hasResult(source) {
  return typeof source.result === "function";
}
async function forwardStream(target, source) {
  for await (const event of source) {
    target.push(event);
  }
  target.end(hasResult(source) ? await source.result() : void 0);
}
function lazyStream(model, setup) {
  const outer = new AssistantMessageEventStream();
  setup().then((inner) => forwardStream(outer, inner)).catch((error) => {
    const message = createSetupErrorMessage(model, error);
    outer.push({ type: "error", reason: "error", error: message });
    outer.end(message);
  });
  return outer;
}
function lazyApi(load, capabilities) {
  const api = {
    stream: (model, context, options) => lazyStream(model, async () => (await load()).stream(model, context, options)),
    streamSimple: (model, context, options) => lazyStream(model, async () => (await load()).streamSimple(model, context, options))
  };
  if (capabilities?.fetchDeferred) {
    api.fetchDeferred = (model, handle, options) => lazyStream(model, async () => {
      const implementation = await load();
      if (!implementation.fetchDeferred) throw new Error("API does not support deferred responses");
      return implementation.fetchDeferred(model, handle, options);
    });
  }
  if (capabilities?.cancelDeferred) {
    api.cancelDeferred = async (model, handle, options) => {
      const implementation = await load();
      if (!implementation.cancelDeferred) throw new Error("API cannot cancel deferred responses");
      await implementation.cancelDeferred(model, handle, options);
    };
  }
  return api;
}

// src/auth/context.ts
var importNodeModule = (specifier) => import(specifier);
function getProcessEnv() {
  const proc = globalThis.process;
  return proc?.env;
}
function defaultProviderAuthContext() {
  return {
    async env(name) {
      const value = getProcessEnv()?.[name];
      return typeof value === "string" && value.trim().length > 0 ? value : void 0;
    },
    async fileExists(path) {
      try {
        const fs = await importNodeModule("node:fs/promises");
        let resolved = path;
        if (resolved.startsWith("~")) {
          const os = await importNodeModule("node:os");
          resolved = os.homedir() + resolved.slice(1);
        }
        await fs.access(resolved);
        return true;
      } catch {
        return false;
      }
    }
  };
}

// src/utils/abort.ts
function abortReason(signal) {
  if (signal.reason !== void 0) return signal.reason;
  const error = new Error("The operation was aborted");
  error.name = "AbortError";
  return error;
}
function operationSignal(signal) {
  return signal ?? new AbortController().signal;
}
function raceWithAbortSignal(operation, signal) {
  if (signal.aborted) {
    void operation.catch(() => {
    });
    return Promise.reject(abortReason(signal));
  }
  return new Promise((resolve, reject) => {
    let settled = false;
    const cleanup = () => signal.removeEventListener("abort", onAbort);
    const onAbort = () => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(abortReason(signal));
    };
    signal.addEventListener("abort", onAbort, { once: true });
    void operation.then(
      (value) => {
        if (settled) return;
        settled = true;
        cleanup();
        resolve(value);
      },
      (error) => {
        if (settled) return;
        settled = true;
        cleanup();
        reject(error);
      }
    );
    if (signal.aborted) onAbort();
  });
}

// src/auth/credential-store.ts
var InMemoryCredentialStore = class {
  credentials = /* @__PURE__ */ new Map();
  chains = /* @__PURE__ */ new Map();
  /** Serialize tasks per provider id without releasing the chain before active work settles. */
  enqueue(providerId, task, options) {
    const signal = operationSignal(options?.signal);
    const previous = this.chains.get(providerId) ?? Promise.resolve();
    const queued = (async () => {
      await previous.catch(() => {
      });
      signal.throwIfAborted();
      return task();
    })();
    const tail = queued.catch(() => {
    });
    this.chains.set(providerId, tail);
    void tail.then(() => {
      if (this.chains.get(providerId) === tail) this.chains.delete(providerId);
    });
    return raceWithAbortSignal(queued, signal);
  }
  async read(providerId, options) {
    options?.signal?.throwIfAborted();
    return this.credentials.get(providerId);
  }
  async list(options) {
    options?.signal?.throwIfAborted();
    return [...this.credentials].map(([providerId, credential]) => ({ providerId, type: credential.type }));
  }
  modify(providerId, fn, options) {
    return this.enqueue(
      providerId,
      async () => {
        const current = this.credentials.get(providerId);
        const next = await fn(current);
        options?.signal?.throwIfAborted();
        if (next !== void 0) this.credentials.set(providerId, next);
        return next ?? current;
      },
      options
    );
  }
  delete(providerId, options) {
    return this.enqueue(
      providerId,
      async () => {
        this.credentials.delete(providerId);
      },
      options
    );
  }
};

// src/utils/diagnostics.ts
function formatThrownValue(value) {
  if (value instanceof Error) return value.message || value.name;
  if (typeof value === "string") return value;
  return String(value);
}

// src/utils/models-error.ts
var ModelsError = class extends Error {
  code;
  constructor(code, message, options) {
    super(withCauseDetail(message, options?.cause), options);
    this.name = "ModelsError";
    this.code = code;
  }
};
function withCauseDetail(message, cause) {
  if (cause === void 0 || cause === null) return message;
  const detail = formatThrownValue(cause).trim();
  if (!detail || message.includes(detail)) return message;
  return `${message}: ${detail}`;
}

// src/auth/resolve.ts
function resolveProviderAuth(provider, credentials, authContext, overrides) {
  const signal = operationSignal(overrides?.signal);
  return raceWithAbortSignal(
    resolveProviderAuthWithSignal(provider, credentials, authContext, overrides, signal),
    signal
  );
}
async function resolveProviderAuthWithSignal(provider, credentials, authContext, overrides, signal) {
  signal.throwIfAborted();
  const requestAuthContext = overrides?.env ? overlayEnvAuthContext(authContext, overrides.env) : authContext;
  if (overrides?.apiKey !== void 0 && provider.auth.apiKey) {
    return resolveApiKey(
      requestAuthContext,
      provider.auth.apiKey,
      provider.id,
      {
        type: "api_key",
        key: overrides.apiKey,
        env: overrides.env
      },
      signal
    );
  }
  const stored = await readCredential(credentials, provider.id, signal);
  if (stored) {
    if (stored.type === "oauth" && provider.auth.oauth) {
      return resolveStoredOAuth(
        credentials,
        provider.id,
        provider.auth.oauth,
        stored,
        signal,
        overrides?.minOAuthValidityMs
      );
    }
    if (stored.type === "api_key" && provider.auth.apiKey) {
      const credential = overrides?.env ? { ...stored, env: { ...stored.env, ...overrides.env } } : stored;
      return resolveApiKey(requestAuthContext, provider.auth.apiKey, provider.id, credential, signal);
    }
    return void 0;
  }
  return provider.auth.apiKey ? resolveApiKey(requestAuthContext, provider.auth.apiKey, provider.id, void 0, signal) : void 0;
}
function overlayEnvAuthContext(base, env) {
  return {
    env: async (name) => env[name] || await base.env(name),
    fileExists: (path) => base.fileExists(path)
  };
}
var DEFAULT_OAUTH_MINIMUM_VALIDITY_MS = 5 * 60 * 1e3;
var DEFAULT_OAUTH_REFRESH_TIMEOUT_MS = 15e3;
async function resolveStoredOAuth(credentials, providerId, oauth, stored, signal, minOAuthValidityMs) {
  const minimumValidityMs = Math.max(DEFAULT_OAUTH_MINIMUM_VALIDITY_MS, minOAuthValidityMs ?? 0);
  const expiresSoon = (credential2) => Date.now() + minimumValidityMs >= credential2.expires;
  let credential = stored;
  if (expiresSoon(credential)) {
    let post;
    try {
      post = await credentials.modify(
        providerId,
        async (current) => {
          if (current?.type !== "oauth") return void 0;
          if (!expiresSoon(current)) return void 0;
          try {
            const refreshSignal = AbortSignal.any([
              signal,
              AbortSignal.timeout(DEFAULT_OAUTH_REFRESH_TIMEOUT_MS)
            ]);
            return await oauth.refresh(current, refreshSignal);
          } catch (error) {
            throw new ModelsError("oauth", `OAuth refresh failed for ${providerId}`, { cause: error });
          }
        },
        { signal }
      );
    } catch (error) {
      if (error instanceof ModelsError) throw error;
      throw new ModelsError("auth", `Credential store modify failed for ${providerId}`, { cause: error });
    }
    if (post?.type !== "oauth") return void 0;
    credential = post;
    if (minOAuthValidityMs !== void 0 && expiresSoon(credential)) {
      throw new ModelsError("oauth", `OAuth refresh returned a token that expires too soon for ${providerId}`);
    }
  }
  try {
    return { auth: await oauth.toAuth(credential), source: "OAuth" };
  } catch (error) {
    throw new ModelsError("oauth", `OAuth auth derivation failed for ${providerId}`, { cause: error });
  }
}
async function resolveApiKey(authContext, apiKey, providerId, credential, signal) {
  try {
    return await apiKey.resolve({ ctx: authContext, credential, signal });
  } catch (error) {
    throw new ModelsError("auth", `API key auth failed for provider ${providerId}`, { cause: error });
  }
}
async function readCredential(credentials, providerId, signal) {
  try {
    return await credentials.read(providerId, { signal });
  } catch (error) {
    throw new ModelsError("auth", `Credential store read failed for ${providerId}`, { cause: error });
  }
}

// src/models-store.ts
var InMemoryModelsStore = class {
  entries = /* @__PURE__ */ new Map();
  async read(providerId, options) {
    options?.signal?.throwIfAborted();
    const entry = this.entries.get(providerId);
    return entry ? structuredClone(entry) : void 0;
  }
  async write(providerId, entry, options) {
    options?.signal?.throwIfAborted();
    this.entries.set(providerId, structuredClone(entry));
  }
  async delete(providerId, options) {
    options?.signal?.throwIfAborted();
    this.entries.delete(providerId);
  }
};

// src/utils/model-operations.ts
function getModelType(model) {
  return model.type ?? "chat";
}
function isModelType(model, type) {
  return getModelType(model) === type;
}
function assertChatModel(model) {
  if (!isModelType(model, "chat")) {
    throw new ModelsError("provider", `Model ${model.provider}/${model.id} is not a chat model`);
  }
}
function assertImageModel(model) {
  if (!isModelType(model, "image")) {
    throw new ModelsError("provider", `Model ${model.provider}/${model.id} is not an image model`);
  }
}
function assertClassifierModel(model) {
  if (!isModelType(model, "classifier")) {
    throw new ModelsError("provider", `Model ${model.provider}/${model.id} is not a classifier model`);
  }
}
function imageErrorResult(model, error, aborted = false) {
  return {
    api: model.api,
    provider: model.provider,
    model: model.id,
    output: [],
    stopReason: aborted ? "aborted" : "error",
    errorMessage: error instanceof Error ? error.message : String(error),
    timestamp: Date.now()
  };
}
function classifierErrorResult(model, error, aborted = false) {
  return {
    api: model.api,
    provider: model.provider,
    model: model.id,
    answers: {},
    stopReason: aborted ? "aborted" : "error",
    errorMessage: error instanceof Error ? error.message : String(error),
    timestamp: Date.now()
  };
}

// src/utils/transcript.ts
function createInitialSystemMessage(systemPrompt, tools) {
  const hasSystemPrompt = systemPrompt !== void 0 && systemPrompt.length > 0;
  const hasTools = tools !== void 0 && tools.length > 0;
  if (!hasSystemPrompt && !hasTools) return void 0;
  return {
    role: "system",
    content: systemPrompt ?? "",
    ...hasTools ? { toolsAdded: tools } : {},
    timestamp: 0
  };
}
function normalizeContext(context) {
  const initialMessage = createInitialSystemMessage(context.systemPrompt, context.tools);
  const messages = initialMessage ? [initialMessage, ...context.messages] : context.messages;
  return { messages };
}

// src/models.ts
var KNOWN_MODEL_TYPES = { chat: true, image: true, classifier: true };
function hasKnownModelType(model) {
  return Object.hasOwn(KNOWN_MODEL_TYPES, getModelType(model));
}
function withKnownModelTypes(entry) {
  return { ...entry, models: entry.models.filter(hasKnownModelType) };
}
function mergeHeaders(base, override) {
  if (!base && !override) return void 0;
  const merged = { ...base };
  for (const [name, value] of Object.entries(override ?? {})) {
    const lowerName = name.toLowerCase();
    for (const existingName of Object.keys(merged)) {
      if (existingName.toLowerCase() === lowerName) delete merged[existingName];
    }
    merged[name] = value;
  }
  return merged;
}
var ModelsImpl = class {
  providers = /* @__PURE__ */ new Map();
  credentials;
  modelsStore;
  authContext;
  refreshGenerations = /* @__PURE__ */ new Map();
  refreshControllers = /* @__PURE__ */ new Map();
  publicationChains = /* @__PURE__ */ new Map();
  constructor(options) {
    this.credentials = options?.credentials ?? new InMemoryCredentialStore();
    this.modelsStore = options?.modelsStore ?? new InMemoryModelsStore();
    this.authContext = options?.authContext ?? defaultProviderAuthContext();
  }
  setProvider(provider) {
    this.supersedeProviderRefresh(provider.id);
    this.providers.set(provider.id, provider);
  }
  deleteProvider(id) {
    this.supersedeProviderRefresh(id);
    this.providers.delete(id);
  }
  clearProviders() {
    for (const id of /* @__PURE__ */ new Set([...this.providers.keys(), ...this.refreshControllers.keys()])) {
      this.supersedeProviderRefresh(id);
    }
    this.providers.clear();
  }
  getProviders() {
    return Array.from(this.providers.values());
  }
  getProvider(id) {
    return this.providers.get(id);
  }
  getModels(provider) {
    if (provider !== void 0) {
      const entry = this.providers.get(provider);
      if (!entry) return [];
      try {
        return entry.getModels();
      } catch {
        return [];
      }
    }
    const models = [];
    for (const entry of this.providers.values()) {
      try {
        models.push(...entry.getModels());
      } catch {
      }
    }
    return models;
  }
  getAllModels(provider) {
    if (provider !== void 0) {
      const entry = this.providers.get(provider);
      if (!entry) return [];
      try {
        return entry.getAllModels?.() ?? entry.getModels();
      } catch {
        return [];
      }
    }
    const models = [];
    for (const entry of this.providers.values()) {
      try {
        models.push(...entry.getAllModels?.() ?? entry.getModels());
      } catch {
      }
    }
    return models;
  }
  getModelsOfType(type, provider) {
    return this.getAllModels(provider).filter((model) => isModelType(model, type));
  }
  getModel(provider, id) {
    return this.getModels(provider).find((model) => model.id === id);
  }
  getModelOfType(type, provider, id) {
    return this.getModelsOfType(type, provider).find((model) => model.id === id);
  }
  supersedeProviderRefresh(providerId) {
    const generation = (this.refreshGenerations.get(providerId) ?? 0) + 1;
    this.refreshGenerations.set(providerId, generation);
    const previous = this.refreshControllers.get(providerId);
    if (previous) {
      this.refreshControllers.delete(providerId);
      previous.abort();
    }
    return generation;
  }
  beginProviderRefresh(providerId) {
    const generation = this.supersedeProviderRefresh(providerId);
    const controller = new AbortController();
    this.refreshControllers.set(providerId, controller);
    return { generation, controller };
  }
  publishProviderModels(providerId, generation, signal, publication) {
    const previous = this.publicationChains.get(providerId) ?? Promise.resolve();
    const queued = (async () => {
      await previous.catch(() => {
      });
      if (signal.aborted || this.refreshGenerations.get(providerId) !== generation) return false;
      if (publication.persist === null) {
        await this.modelsStore.delete(providerId, { signal });
      } else if (publication.persist !== void 0) {
        await this.modelsStore.write(providerId, structuredClone(publication.persist), { signal });
      }
      if (signal.aborted || this.refreshGenerations.get(providerId) !== generation) return false;
      publication.update?.();
      return true;
    })();
    const tail = queued.catch(() => {
    });
    this.publicationChains.set(providerId, tail);
    void tail.then(() => {
      if (this.publicationChains.get(providerId) === tail) this.publicationChains.delete(providerId);
    });
    return raceWithAbortSignal(queued, signal);
  }
  async runProviderRefreshPhase(provider, credential, allowNetwork, force, generation, signal) {
    const stored = await this.modelsStore.read(provider.id, { signal });
    await provider.refreshModels({
      credential,
      stored: stored ? withKnownModelTypes(structuredClone(stored)) : void 0,
      publish: (publication) => this.publishProviderModels(provider.id, generation, signal, publication),
      allowNetwork,
      force: allowNetwork ? force : void 0,
      signal
    });
  }
  async refresh(options = {}) {
    const allowNetwork = options.allowNetwork ?? true;
    const callerSignal = operationSignal(options.signal);
    const errors = /* @__PURE__ */ new Map();
    if (callerSignal.aborted) return { aborted: true, errors };
    const selected = options.providers ? new Set(options.providers) : void 0;
    const refreshable = Array.from(this.providers.values()).filter(
      (provider) => provider.refreshModels !== void 0 && (!selected || selected.has(provider.id))
    );
    const refresh = Promise.all(
      refreshable.map(async (provider) => {
        const { generation, controller } = this.beginProviderRefresh(provider.id);
        const signal = AbortSignal.any([callerSignal, controller.signal]);
        const operation = (async () => {
          let storedCredential;
          let credentialError;
          try {
            storedCredential = await this.readCredential(provider.id, signal);
          } catch (error) {
            credentialError = error;
          }
          await this.runProviderRefreshPhase(provider, storedCredential, false, void 0, generation, signal);
          if (credentialError !== void 0) throw credentialError;
          if (!allowNetwork || signal.aborted) return;
          const credential = await this.resolveRefreshCredential(provider, storedCredential, signal);
          if (!credential) return;
          await this.runProviderRefreshPhase(provider, credential, true, options.force, generation, signal);
        })();
        try {
          await raceWithAbortSignal(operation, signal);
        } catch (error) {
          if (!signal.aborted) {
            errors.set(
              provider.id,
              error instanceof Error ? error : new ModelsError("model_source", `Model refresh failed for ${provider.id}`, { cause: error })
            );
          }
        } finally {
          if (this.refreshControllers.get(provider.id) === controller) {
            this.refreshControllers.delete(provider.id);
          }
        }
      })
    );
    try {
      await raceWithAbortSignal(refresh, callerSignal);
    } catch (error) {
      if (!callerSignal.aborted) throw error;
    }
    return { aborted: callerSignal.aborted, errors: new Map(errors) };
  }
  async resolveRefreshCredential(provider, stored, signal) {
    if (stored?.type === "oauth") {
      const oauth = provider.auth.oauth;
      if (!oauth) return void 0;
      if (Date.now() < stored.expires) return stored;
      if (signal.aborted) return void 0;
      const post = await this.credentials.modify(
        provider.id,
        async (current) => {
          if (current?.type !== "oauth" || Date.now() < current.expires) return void 0;
          return oauth.refresh(current, signal);
        },
        { signal }
      );
      return post?.type === "oauth" ? post : void 0;
    }
    const apiKey = provider.auth.apiKey;
    if (!apiKey) return void 0;
    const credential = stored?.type === "api_key" ? stored : void 0;
    const result = await apiKey.resolve({ ctx: this.authContext, credential, signal });
    if (!result) return void 0;
    return { type: "api_key", key: result.auth.apiKey, env: result.env };
  }
  async readCredential(providerId, signal) {
    try {
      return await this.credentials.read(providerId, { signal });
    } catch (error) {
      throw new ModelsError("auth", `Credential store read failed for ${providerId}`, { cause: error });
    }
  }
  async checkProviderAuth(provider, credential, signal) {
    if (credential?.type === "oauth") {
      return provider.auth.oauth ? { source: "OAuth", type: "oauth" } : void 0;
    }
    const apiKey = provider.auth.apiKey;
    if (!apiKey) return void 0;
    if (apiKey.check) {
      try {
        return await apiKey.check({
          ctx: this.authContext,
          credential: credential?.type === "api_key" ? credential : void 0,
          signal
        });
      } catch (error) {
        throw new ModelsError("auth", `API key auth check failed for provider ${provider.id}`, { cause: error });
      }
    }
    const resolution = await resolveProviderAuth(provider, this.credentials, this.authContext, { signal });
    return resolution ? { source: resolution.source, type: "api_key" } : void 0;
  }
  checkAuth(providerId, options) {
    const signal = operationSignal(options?.signal);
    const check = (async () => {
      signal.throwIfAborted();
      const provider = this.providers.get(providerId);
      if (!provider) return void 0;
      return this.checkProviderAuth(provider, await this.readCredential(providerId, signal), signal);
    })();
    return raceWithAbortSignal(check, signal);
  }
  async getAuthenticatedProviders(providerId, signal) {
    signal.throwIfAborted();
    const providers = providerId ? [this.providers.get(providerId)].filter((entry) => entry !== void 0) : this.getProviders();
    const checks = await Promise.all(
      providers.map(async (provider) => {
        const credential = await this.readCredential(provider.id, signal);
        return { provider, credential, auth: await this.checkProviderAuth(provider, credential, signal) };
      })
    );
    return checks.filter((entry) => entry.auth !== void 0);
  }
  getAvailable(providerId, options) {
    const signal = operationSignal(options?.signal);
    const available = (async () => {
      const providers = await this.getAuthenticatedProviders(providerId, signal);
      return providers.flatMap(({ provider, credential }) => {
        const models = provider.getModels();
        return provider.filterModels?.(models, credential) ?? models;
      });
    })();
    return raceWithAbortSignal(available, signal);
  }
  async getAvailableOfType(type, providerId, options) {
    return (await this.getAllAvailable(providerId, options)).filter(
      (model) => isModelType(model, type)
    );
  }
  getAllAvailable(providerId, options) {
    const signal = operationSignal(options?.signal);
    const available = (async () => {
      const providers = await this.getAuthenticatedProviders(providerId, signal);
      return providers.flatMap(({ provider, credential }) => {
        const models = provider.getAllModels?.() ?? provider.getModels();
        if (provider.filterAllModels) return provider.filterAllModels(models, credential);
        if (!provider.filterModels) return models;
        const availableChatIds = new Set(
          provider.filterModels(provider.getModels(), credential).map((model) => model.id)
        );
        return models.filter((model) => !isModelType(model, "chat") || availableChatIds.has(model.id));
      });
    })();
    return raceWithAbortSignal(available, signal);
  }
  async getAuth(providerOrModel, overrides) {
    const signal = operationSignal(overrides?.signal);
    const providerId = typeof providerOrModel === "string" ? providerOrModel : providerOrModel.provider;
    const provider = this.providers.get(providerId);
    if (!provider) return void 0;
    const result = await resolveProviderAuth(provider, this.credentials, this.authContext, { ...overrides, signal });
    if (!result || typeof providerOrModel === "string" || !providerOrModel.headers) return result;
    return {
      ...result,
      auth: {
        ...result.auth,
        headers: mergeHeaders(result.auth.headers, providerOrModel.headers)
      }
    };
  }
  async login(providerId, type, interaction, options) {
    const signal = operationSignal(interaction.signal);
    signal.throwIfAborted();
    const provider = this.providers.get(providerId);
    if (!provider) throw new ModelsError("provider", `Unknown provider: ${providerId}`);
    const method = type === "oauth" ? provider.auth.oauth : provider.auth.apiKey;
    if (!method?.login) {
      throw new ModelsError("auth", `${provider.name} does not support ${type} login`);
    }
    const loginOperation = method.login({ ...interaction, signal }, options);
    const credential = await raceWithAbortSignal(loginOperation, signal);
    let mutationStarted = false;
    let markMutationStarted;
    const started = new Promise((resolve) => {
      markMutationStarted = resolve;
    });
    const mutation = this.credentials.modify(
      providerId,
      async () => {
        mutationStarted = true;
        markMutationStarted?.();
        return credential;
      },
      { signal }
    );
    void mutation.catch(() => {
    });
    try {
      await new Promise((resolve, reject) => {
        const onAbort = () => {
          if (!mutationStarted) reject(signal.reason);
        };
        signal.addEventListener("abort", onAbort, { once: true });
        void Promise.race([started, mutation]).then(
          () => {
            signal.removeEventListener("abort", onAbort);
            resolve();
          },
          (error) => {
            signal.removeEventListener("abort", onAbort);
            reject(error);
          }
        );
        if (signal.aborted) onAbort();
      });
      await mutation;
    } catch (error) {
      signal.throwIfAborted();
      throw new ModelsError("auth", `Credential store modify failed for ${providerId}`, { cause: error });
    }
    return credential;
  }
  async logout(providerId, options) {
    const signal = operationSignal(options?.signal);
    signal.throwIfAborted();
    try {
      await this.credentials.delete(providerId, { signal });
    } catch (error) {
      signal.throwIfAborted();
      throw new ModelsError("auth", `Credential store delete failed for ${providerId}`, { cause: error });
    }
  }
  requireProvider(model) {
    const provider = this.providers.get(model.provider);
    if (!provider) {
      throw new ModelsError("provider", `Unknown provider: ${model.provider}`);
    }
    return provider;
  }
  requireChatProvider(model) {
    assertChatModel(model);
    return this.requireProvider(model);
  }
  async applyAuth(model, options) {
    this.requireProvider(model);
    const resolution = await this.getAuth(model, {
      apiKey: options?.apiKey,
      env: options?.env,
      signal: options?.signal
    });
    if (!resolution) {
      throw new ModelsError("auth", `Provider is not configured: ${model.provider}`);
    }
    const auth = resolution.auth;
    const apiKey = options?.apiKey ?? auth.apiKey;
    let headers = mergeHeaders(auth.headers, options?.headers);
    if (options?.transformHeaders) headers = await options.transformHeaders(headers ?? {});
    const env = resolution.env || options?.env ? { ...resolution.env ?? {}, ...options?.env ?? {} } : void 0;
    const requestModel = auth.baseUrl ? { ...model, baseUrl: auth.baseUrl } : model;
    const { transformHeaders: _transformHeaders, ...providerOptions } = options ?? {};
    const requestOptions = { ...providerOptions, apiKey, headers, env };
    return { requestModel, requestOptions };
  }
  stream(model, context, options) {
    const transcript = normalizeContext(context);
    return lazyStream(model, async () => {
      const provider = this.requireChatProvider(model);
      const { requestModel, requestOptions } = await this.applyAuth(
        model,
        options
      );
      return provider.stream(requestModel, transcript, requestOptions);
    });
  }
  async complete(model, context, options) {
    return this.stream(model, context, options).result();
  }
  streamSimple(model, context, options) {
    const transcript = normalizeContext(context);
    return lazyStream(model, async () => {
      const provider = this.requireChatProvider(model);
      const { requestModel, requestOptions } = await this.applyAuth(model, options);
      return provider.streamSimple(requestModel, transcript, requestOptions);
    });
  }
  async completeSimple(model, context, options) {
    return this.streamSimple(model, context, options).result();
  }
  streamDeferred(model, handle, options) {
    return lazyStream(model, async () => {
      const provider = this.requireChatProvider(model);
      if (!provider.fetchDeferred) {
        throw new ModelsError("provider", `Provider ${model.provider} does not support deferred responses`);
      }
      const { requestModel, requestOptions } = await this.applyAuth(model, options);
      return provider.fetchDeferred(requestModel, handle, requestOptions);
    });
  }
  async fetchDeferred(model, handle, options) {
    return this.streamDeferred(model, handle, options).result();
  }
  async cancelDeferred(model, handle, options) {
    const provider = this.requireChatProvider(model);
    if (!provider.cancelDeferred) {
      throw new ModelsError("provider", `Provider ${model.provider} does not support deferred responses`);
    }
    const { requestModel, requestOptions } = await this.applyAuth(model, options);
    await provider.cancelDeferred(requestModel, handle, requestOptions);
  }
  async generateImages(model, context, options) {
    try {
      assertImageModel(model);
      const provider = this.requireProvider(model);
      if (!provider.generateImages) {
        throw new ModelsError("provider", `Provider ${model.provider} does not support image generation`);
      }
      const { requestModel, requestOptions } = await this.applyAuth(model, options);
      return await provider.generateImages(requestModel, context, requestOptions);
    } catch (error) {
      return imageErrorResult(model, error, options?.signal?.aborted);
    }
  }
  async classify(model, context, options) {
    try {
      assertClassifierModel(model);
      const provider = this.requireProvider(model);
      if (!provider.classify) {
        throw new ModelsError("provider", `Provider ${model.provider} does not support classification`);
      }
      const { requestModel, requestOptions } = await this.applyAuth(model, options);
      return await provider.classify(requestModel, context, requestOptions);
    } catch (error) {
      return classifierErrorResult(model, error, options?.signal?.aborted);
    }
  }
};
function createModels(options) {
  return new ModelsImpl(options);
}
function createProvider(input) {
  const single = input.api && typeof input.api.stream === "function" ? input.api : void 0;
  const byApi = single || !input.api ? void 0 : input.api;
  const images = input.images;
  const classifiers = input.classifiers;
  const streams = single ? [single] : Object.values(byApi ?? {}).filter((entry) => entry !== void 0);
  const imageImplementations = Object.values(images ?? {}).filter((entry) => entry !== void 0);
  const classifierImplementations = Object.values(classifiers ?? {}).filter((entry) => entry !== void 0);
  if (streams.length === 0 && imageImplementations.length === 0 && classifierImplementations.length === 0) {
    throw new Error(`Provider ${input.id}: at least one of "api", "images", or "classifiers" is required.`);
  }
  const baselineModels = input.models;
  let dynamicModels = [];
  const fetchModels = input.fetchModels;
  const currentModels = () => {
    const merged = [...baselineModels];
    for (const model of dynamicModels) {
      const index = merged.findIndex(
        (entry) => getModelType(entry) === getModelType(model) && entry.id === model.id
      );
      if (index >= 0) merged[index] = model;
      else merged.push(model);
    }
    return merged;
  };
  const apiFor = (model) => single ?? byApi?.[model.api];
  const dispatch = (model, run) => {
    const streams2 = apiFor(model);
    if (!streams2) {
      return lazyStream(model, async () => {
        throw new ModelsError("stream", `Provider ${input.id} has no API implementation for "${model.api}"`);
      });
    }
    return run(streams2);
  };
  const provider = {
    id: input.id,
    name: input.name ?? input.id,
    baseUrl: input.baseUrl,
    headers: input.headers,
    auth: input.auth,
    getModels: () => currentModels().filter((model) => isModelType(model, "chat")),
    getAllModels: currentModels,
    refreshModels: fetchModels ? async (context) => {
      if (context.stored) {
        const restored = context.stored.models.filter((model) => model.provider === input.id).map((model) => model);
        if (!await context.publish({
          update: () => {
            dynamicModels = restored;
          }
        })) {
          return;
        }
      }
      if (!context.allowNetwork || context.signal.aborted) return;
      const fetched = await fetchModels(context);
      if (context.signal.aborted) return;
      const refreshed = fetched.filter(hasKnownModelType);
      await context.publish({
        persist: { models: refreshed, checkedAt: Date.now() },
        update: () => {
          dynamicModels = refreshed;
        }
      });
    } : void 0,
    filterModels: input.filterModels,
    filterAllModels: input.filterAllModels,
    stream: (model, context, options) => dispatch(model, (streams2) => streams2.stream(model, context, options)),
    streamSimple: (model, context, options) => dispatch(model, (streams2) => streams2.streamSimple(model, context, options))
  };
  if (streams.some((entry) => entry.fetchDeferred !== void 0)) {
    provider.fetchDeferred = (model, handle, options) => lazyStream(model, async () => {
      const implementation = apiFor(model);
      if (!implementation?.fetchDeferred) {
        throw new ModelsError(
          "provider",
          `Provider ${input.id} does not support deferred responses for "${model.api}"`
        );
      }
      return implementation.fetchDeferred(model, handle, options);
    });
  }
  if (streams.some((entry) => entry.cancelDeferred !== void 0)) {
    provider.cancelDeferred = async (model, handle, options) => {
      const implementation = apiFor(model);
      if (!implementation?.cancelDeferred) {
        throw new ModelsError(
          "provider",
          `Provider ${input.id} cannot cancel deferred responses for "${model.api}"`
        );
      }
      await implementation.cancelDeferred(model, handle, options);
    };
  }
  if (images && imageImplementations.length > 0) {
    provider.generateImages = async (model, context, options) => {
      const implementation = images[model.api];
      if (!implementation) {
        return imageErrorResult(
          model,
          new ModelsError(
            "provider",
            `Provider ${input.id} has no image generation implementation for "${model.api}"`
          )
        );
      }
      return implementation.generateImages(model, context, options);
    };
  }
  if (classifiers && classifierImplementations.length > 0) {
    provider.classify = async (model, context, options) => {
      const implementation = classifiers[model.api];
      if (!implementation) {
        return classifierErrorResult(
          model,
          new ModelsError("provider", `Provider ${input.id} has no classifier implementation for "${model.api}"`)
        );
      }
      return implementation.classify(model, context, options);
    };
  }
  return provider;
}

// src/utils/provider-env.ts
var procEnvCache = null;
function getBunSandboxEnvValue(name) {
  if (typeof process === "undefined" || !process.versions?.bun || Object.keys(process.env).length > 0) {
    return void 0;
  }
  if (procEnvCache === null) {
    procEnvCache = /* @__PURE__ */ new Map();
    try {
      const { readFileSync } = __require("node:fs");
      const data = readFileSync("/proc/self/environ", "utf-8");
      for (const entry of data.split("\0")) {
        const idx = entry.indexOf("=");
        if (idx > 0) {
          procEnvCache.set(entry.slice(0, idx), entry.slice(idx + 1));
        }
      }
    } catch {
    }
  }
  return procEnvCache.get(name);
}
function getProviderEnvValue(name, env) {
  return env?.[name] || (typeof process !== "undefined" ? process.env[name] : void 0) || getBunSandboxEnvValue(name) || void 0;
}

// src/env-api-keys.ts
var _existsSync = null;
var _homedir = null;
var _join = null;
var dynamicImport = (specifier) => import(specifier);
var NODE_FS_SPECIFIER = "node:fs";
var NODE_OS_SPECIFIER = "node:os";
var NODE_PATH_SPECIFIER = "node:path";
if (typeof process !== "undefined" && (process.versions?.node || process.versions?.bun)) {
  dynamicImport(NODE_FS_SPECIFIER).then((m) => {
    _existsSync = m.existsSync;
  });
  dynamicImport(NODE_OS_SPECIFIER).then((m) => {
    _homedir = m.homedir;
  });
  dynamicImport(NODE_PATH_SPECIFIER).then((m) => {
    _join = m.join;
  });
}
var ANTHROPIC_AUTH_TOKEN_ENV = "ANTHROPIC_AUTH_TOKEN";
var ANTHROPIC_OAUTH_TOKEN_ENV = "ANTHROPIC_OAUTH_TOKEN";
var ANTHROPIC_API_KEY_ENV = "ANTHROPIC_API_KEY";
var ANTHROPIC_FEDERATION_RULE_ID_ENV = "ANTHROPIC_FEDERATION_RULE_ID";
var ANTHROPIC_ORGANIZATION_ID_ENV = "ANTHROPIC_ORGANIZATION_ID";
var ANTHROPIC_SERVICE_ACCOUNT_ID_ENV = "ANTHROPIC_SERVICE_ACCOUNT_ID";
var ANTHROPIC_IDENTITY_TOKEN_FILE_ENV = "ANTHROPIC_IDENTITY_TOKEN_FILE";
var ANTHROPIC_WORKSPACE_ID_ENV = "ANTHROPIC_WORKSPACE_ID";
var cachedVertexAdcCredentialsExists = null;
function hasVertexAdcCredentials(env) {
  const explicitCredentialsPath = env?.GOOGLE_APPLICATION_CREDENTIALS;
  if (explicitCredentialsPath) {
    return _existsSync ? _existsSync(explicitCredentialsPath) : false;
  }
  if (cachedVertexAdcCredentialsExists === null) {
    if (!_existsSync || !_homedir || !_join) {
      const isNode = typeof process !== "undefined" && (process.versions?.node || process.versions?.bun);
      if (!isNode) {
        cachedVertexAdcCredentialsExists = false;
      }
      return false;
    }
    const gacPath = getProviderEnvValue("GOOGLE_APPLICATION_CREDENTIALS", env);
    if (gacPath) {
      cachedVertexAdcCredentialsExists = _existsSync(gacPath);
    } else {
      cachedVertexAdcCredentialsExists = _existsSync(
        _join(_homedir(), ".config", "gcloud", "application_default_credentials.json")
      );
    }
  }
  return cachedVertexAdcCredentialsExists;
}
function getApiKeyEnvVars(provider) {
  if (provider === "github-copilot") {
    return ["COPILOT_GITHUB_TOKEN"];
  }
  if (provider === "anthropic") {
    return [ANTHROPIC_AUTH_TOKEN_ENV, ANTHROPIC_OAUTH_TOKEN_ENV, ANTHROPIC_API_KEY_ENV];
  }
  const envMap = {
    "ant-ling": "ANT_LING_API_KEY",
    "qwen-token-plan": "QWEN_TOKEN_PLAN_API_KEY",
    "qwen-token-plan-cn": "QWEN_TOKEN_PLAN_CN_API_KEY",
    "qwen-token-plan-individual": "QWEN_TOKEN_PLAN_API_KEY",
    openai: "OPENAI_API_KEY",
    "azure-openai-responses": "AZURE_OPENAI_API_KEY",
    nvidia: "NVIDIA_API_KEY",
    deepseek: "DEEPSEEK_API_KEY",
    google: "GEMINI_API_KEY",
    "google-vertex": "GOOGLE_CLOUD_API_KEY",
    groq: "GROQ_API_KEY",
    cerebras: "CEREBRAS_API_KEY",
    xai: "XAI_API_KEY",
    typesafe: "TYPESAFE_API_KEY",
    radius: "RADIUS_API_KEY",
    openrouter: "OPENROUTER_API_KEY",
    "vercel-ai-gateway": "AI_GATEWAY_API_KEY",
    zai: "ZAI_API_KEY",
    "zai-coding-cn": "ZAI_CODING_CN_API_KEY",
    mistral: "MISTRAL_API_KEY",
    minimax: "MINIMAX_API_KEY",
    "minimax-cn": "MINIMAX_CN_API_KEY",
    moonshotai: "MOONSHOT_API_KEY",
    "moonshotai-cn": "MOONSHOT_API_KEY",
    huggingface: "HF_TOKEN",
    fireworks: "FIREWORKS_API_KEY",
    together: "TOGETHER_API_KEY",
    baseten: "BASETEN_API_KEY",
    opencode: "OPENCODE_API_KEY",
    "opencode-go": "OPENCODE_API_KEY",
    "kimi-coding": "KIMI_API_KEY",
    meta: "META_API_KEY",
    "cloudflare-workers-ai": "CLOUDFLARE_API_KEY",
    "cloudflare-ai-gateway": "CLOUDFLARE_API_KEY",
    xiaomi: "XIAOMI_API_KEY",
    "xiaomi-token-plan-cn": "XIAOMI_TOKEN_PLAN_CN_API_KEY",
    "xiaomi-token-plan-ams": "XIAOMI_TOKEN_PLAN_AMS_API_KEY",
    "xiaomi-token-plan-sgp": "XIAOMI_TOKEN_PLAN_SGP_API_KEY"
  };
  const envVar = envMap[provider];
  return envVar ? [envVar] : void 0;
}
function findEnvKeys(provider, env) {
  const envVars = getApiKeyEnvVars(provider);
  if (!envVars) return void 0;
  const found = envVars.filter((envVar) => !!getProviderEnvValue(envVar, env));
  return found.length > 0 ? found : void 0;
}
function getEnvApiKey(provider, env) {
  const envKeys = findEnvKeys(provider, env);
  if (envKeys?.[0]) {
    const apiKeyEnv = provider === "anthropic" ? envKeys.find((key) => key !== ANTHROPIC_AUTH_TOKEN_ENV) : envKeys[0];
    if (apiKeyEnv) return getProviderEnvValue(apiKeyEnv, env);
  }
  if (provider === "google-vertex") {
    const hasCredentials = hasVertexAdcCredentials(env);
    const hasProject = !!(getProviderEnvValue("GOOGLE_CLOUD_PROJECT", env) || getProviderEnvValue("GCLOUD_PROJECT", env));
    const hasLocation = !!getProviderEnvValue("GOOGLE_CLOUD_LOCATION", env);
    if (hasCredentials && hasProject && hasLocation) {
      return "<authenticated>";
    }
  }
  if (provider === "amazon-bedrock") {
    if (getProviderEnvValue("AWS_PROFILE", env) || getProviderEnvValue("AWS_ACCESS_KEY_ID", env) && getProviderEnvValue("AWS_SECRET_ACCESS_KEY", env) || getProviderEnvValue("AWS_BEARER_TOKEN_BEDROCK", env) || getProviderEnvValue("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI", env) || getProviderEnvValue("AWS_CONTAINER_CREDENTIALS_FULL_URI", env) || getProviderEnvValue("AWS_WEB_IDENTITY_TOKEN_FILE", env)) {
      return "<authenticated>";
    }
  }
  return void 0;
}
export {
  ANTHROPIC_API_KEY_ENV,
  ANTHROPIC_AUTH_TOKEN_ENV,
  ANTHROPIC_FEDERATION_RULE_ID_ENV,
  ANTHROPIC_IDENTITY_TOKEN_FILE_ENV,
  ANTHROPIC_OAUTH_TOKEN_ENV,
  ANTHROPIC_ORGANIZATION_ID_ENV,
  ANTHROPIC_SERVICE_ACCOUNT_ID_ENV,
  ANTHROPIC_WORKSPACE_ID_ENV,
  AssistantMessageEventStream,
  EventStream,
  InMemoryCredentialStore,
  InMemoryModelsStore,
  ModelsError,
  createAssistantMessageEventStream,
  createModels,
  createProvider,
  findEnvKeys,
  getEnvApiKey,
  lazyApi,
  lazyStream
};
