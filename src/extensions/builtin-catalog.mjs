// Static Pi package SDK catalogs. The generated preamble defines
// __PI_BUILTIN_CATALOG_DATA__ with the pinned catalog JSONL grouped by model
// type and provider. Nothing here reads the extension registry: custom
// providers and virtual models are deliberately absent, as in upstream.
const DATA = __PI_BUILTIN_CATALOG_DATA__;

// Provider metadata that is not carried by the model rows. Order is the
// upstream builtinProviders() order.
const PROVIDER_META = [
    { id: "amazon-bedrock", name: "Amazon Bedrock", auth: ["apiKey"] },
    { id: "ant-ling", name: "Ant Ling", baseUrl: "https://api.ant-ling.com/v1", auth: ["apiKey"] },
    { id: "anthropic", name: "Anthropic", baseUrl: "https://api.anthropic.com", auth: ["apiKey", "oauth"] },
    { id: "azure-openai-responses", name: "Azure OpenAI", auth: ["apiKey"] },
    { id: "baseten", name: "Baseten", baseUrl: "https://inference.baseten.co/v1", auth: ["apiKey"] },
    { id: "cerebras", name: "Cerebras", baseUrl: "https://api.cerebras.ai/v1", auth: ["apiKey"] },
    { id: "cloudflare-ai-gateway", name: "Cloudflare AI Gateway", auth: ["apiKey"] },
    { id: "cloudflare-workers-ai", name: "Cloudflare Workers AI", auth: ["apiKey"] },
    { id: "deepseek", name: "DeepSeek", baseUrl: "https://api.deepseek.com", auth: ["apiKey"] },
    { id: "fireworks", name: "Fireworks", baseUrl: "https://api.fireworks.ai/inference", auth: ["apiKey"] },
    { id: "github-copilot", name: "GitHub Copilot", baseUrl: "https://api.individual.githubcopilot.com", auth: ["apiKey", "oauth"] },
    { id: "google", name: "Google", baseUrl: "https://generativelanguage.googleapis.com/v1beta", auth: ["apiKey"] },
    { id: "google-vertex", name: "Google Vertex AI", auth: ["apiKey"] },
    { id: "groq", name: "Groq", baseUrl: "https://api.groq.com/openai/v1", auth: ["apiKey"] },
    { id: "huggingface", name: "Hugging Face", baseUrl: "https://router.huggingface.co/v1", auth: ["apiKey"] },
    { id: "kimi-coding", name: "Kimi For Coding", baseUrl: "https://api.kimi.com/coding", auth: ["apiKey", "oauth"] },
    { id: "meta", name: "Meta", baseUrl: "https://api.meta.ai/v1", auth: ["apiKey", "oauth"] },
    { id: "minimax", name: "MiniMax", baseUrl: "https://api.minimax.io/anthropic", auth: ["apiKey"] },
    { id: "minimax-cn", name: "MiniMax CN", baseUrl: "https://api.minimaxi.com/anthropic", auth: ["apiKey"] },
    { id: "mistral", name: "Mistral", baseUrl: "https://api.mistral.ai", auth: ["apiKey"] },
    { id: "moonshotai", name: "Moonshot AI", baseUrl: "https://api.moonshot.ai/v1", auth: ["apiKey"] },
    { id: "moonshotai-cn", name: "Moonshot AI CN", baseUrl: "https://api.moonshot.cn/v1", auth: ["apiKey"] },
    { id: "nvidia", name: "NVIDIA", baseUrl: "https://integrate.api.nvidia.com/v1", auth: ["apiKey"] },
    { id: "openai", name: "OpenAI", baseUrl: "https://api.openai.com/v1", auth: ["apiKey", "oauth"] },
    { id: "openai-codex", name: "OpenAI Codex (legacy)", baseUrl: "https://chatgpt.com/backend-api", auth: ["oauth"] },
    { id: "opencode", name: "OpenCode Zen", auth: ["apiKey"] },
    { id: "opencode-go", name: "OpenCode Go", auth: ["apiKey"] },
    { id: "openrouter", name: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1", auth: ["apiKey", "oauth"] },
    { id: "qwen-token-plan", name: "Qwen Token Plan", baseUrl: "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1", auth: ["apiKey"] },
    { id: "qwen-token-plan-cn", name: "Qwen Token Plan CN", baseUrl: "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1", auth: ["apiKey"] },
    { id: "qwen-token-plan-individual", name: "Qwen Token Plan Individual", baseUrl: "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1", auth: ["apiKey"] },
    { id: "radius", name: "Radius", auth: ["apiKey", "oauth"], refresh: true },
    { id: "together", name: "Together", baseUrl: "https://api.together.ai/v1", auth: ["apiKey"] },
    { id: "typesafe", name: "TypeSafe", auth: ["apiKey"] },
    { id: "vercel-ai-gateway", name: "Vercel AI Gateway", baseUrl: "https://ai-gateway.vercel.sh", auth: ["apiKey"] },
    { id: "xai", name: "xAI", baseUrl: "https://api.x.ai/v1", auth: ["apiKey", "oauth"] },
    { id: "xiaomi", name: "Xiaomi", baseUrl: "https://api.xiaomimimo.com/v1", auth: ["apiKey"] },
    { id: "xiaomi-token-plan-ams", name: "Xiaomi Token Plan AMS", baseUrl: "https://token-plan-ams.xiaomimimo.com/v1", auth: ["apiKey"] },
    { id: "xiaomi-token-plan-cn", name: "Xiaomi Token Plan CN", baseUrl: "https://token-plan-cn.xiaomimimo.com/v1", auth: ["apiKey"] },
    { id: "xiaomi-token-plan-sgp", name: "Xiaomi Token Plan SGP", baseUrl: "https://token-plan-sgp.xiaomimimo.com/v1", auth: ["apiKey"] },
    { id: "zai", name: "Z.AI", baseUrl: "https://api.z.ai/api/coding/paas/v4", auth: ["apiKey"] },
    { id: "zai-coding-cn", name: "Z.AI Coding CN", baseUrl: "https://open.bigmodel.cn/api/coding/paas/v4", auth: ["apiKey"] },
];

const TYPES = ["chat", "image", "classifier"];
const metaById = new Map(PROVIDER_META.map(meta => [meta.id, meta]));
const modelCache = new Map();

function sourceFor(type, provider) {
    return DATA[type] && DATA[type][provider] || "";
}

function modelsOf(type, provider) {
    const key = type + "\0" + provider;
    let models = modelCache.get(key);
    if (models === undefined) {
        const source = sourceFor(type, provider);
        models = source ? source.split("\n").filter(Boolean).map(line => JSON.parse(line)) : [];
        modelCache.set(key, models);
    }
    return models;
}

function allModelsOf(provider, types = TYPES) {
    return types.flatMap(type => modelsOf(type, provider));
}

function registryChat(name, model, context, options) {
    return globalThis[Symbol.for("pi-port.registry-chat")]?.(name, model, context, options);
}

function authFor(meta) {
    const auth = {};
    if (meta.auth.includes("apiKey")) {
        auth.apiKey = {
            name: meta.name + " API key",
            resolve: async () => undefined,
        };
    }
    if (meta.auth.includes("oauth")) {
        auth.oauth = {
            name: meta.name,
            login: async () => {
                throw new Error(meta.name + " OAuth login is managed by the pi-port runtime");
            },
            refresh: async () => {
                throw new Error(meta.name + " OAuth refresh is managed by the pi-port runtime");
            },
        };
    }
    return auth;
}

function stream(model, context, options) {
    return registryChat("models.stream", model, context, options);
}

function streamSimple(model, context, options) {
    return registryChat("models.streamSimple", model, context, options);
}

function createProvider(meta) {
    const auth = authFor(meta);
    if (meta.id === "radius") {
        // Upstream Radius owns a static fallback catalog and no all-model view.
        return {
            id: meta.id,
            name: meta.name,
            auth,
            getModels: () => [...modelsOf("chat", meta.id)],
            refreshModels: async () => {},
            stream,
            streamSimple,
        };
    }
    const provider = {
        id: meta.id,
        name: meta.name,
        baseUrl: meta.baseUrl,
        headers: undefined,
        auth,
        getModels: () => [...modelsOf("chat", meta.id)],
        getAllModels: () => allModelsOf(meta.id),
        filterModels: meta.id === "github-copilot" ? models => models : undefined,
        filterAllModels: undefined,
        refreshModels: undefined,
        stream,
        streamSimple,
    };
    if (modelsOf("image", meta.id).length > 0) {
        provider.generateImages = async () => ({
            error: { message: "Image generation is unavailable in the static builtin catalog facade" },
        });
    }
    if (modelsOf("classifier", meta.id).length > 0) {
        provider.classify = async () => ({
            error: { message: "Classification is unavailable in the static builtin catalog facade" },
        });
    }
    return provider;
}

export function builtinProviders() {
    return PROVIDER_META.map(createProvider);
}

function modelList(type, provider) {
    if (provider !== undefined) {
        return metaById.has(provider) ? modelsOf(type, provider) : [];
    }
    return PROVIDER_META.flatMap(meta => modelsOf(type, meta.id));
}

function allModelList(provider) {
    if (provider !== undefined) {
        return metaById.has(provider) ? allModelsOf(provider) : [];
    }
    return PROVIDER_META.flatMap(meta => allModelsOf(meta.id));
}

export function radiusProvider(_options = {}) {
    return createProvider(metaById.get("radius"));
}

class BuiltinModels {
    constructor(options = {}) {
        this.authContext = options.authContext;
        this.credentials = options.credentials;
        this.modelsStore = new Map();
        this.providers = new Map(builtinProviders().map(provider => [provider.id, provider]));
        this.publicationChains = new Map();
        this.refreshControllers = new Map();
        this.refreshGenerations = new Map();
    }

    getProviders() {
        return [...this.providers.values()];
    }

    getProvider(provider) {
        return this.providers.get(provider);
    }

    getModels(provider) {
        return [...modelList("chat", provider)];
    }

    getModel(provider, id) {
        return modelList("chat", provider).find(model => model.id === id);
    }

    getModelsOfType(type, provider) {
        return [...modelList(type, provider)];
    }

    getModelOfType(type, provider, id) {
        return modelList(type, provider).find(model => model.id === id);
    }

    getAllModels(provider) {
        return [...allModelList(provider)];
    }

    // Authentication-gated views intentionally leave resolution to the runtime
    // model registry (ctx.modelRegistry). The builtin package catalog is static
    // and has no credential or OAuth store of its own.
    async checkAuth() {
        return undefined;
    }

    async getAvailable() {
        return [];
    }

    async getAvailableOfType() {
        return [];
    }

    async getAllAvailable() {
        return [];
    }

    async getAuth() {
        return undefined;
    }

    async login() {
        throw new Error("builtinModels().login is unavailable; use ctx.modelRegistry");
    }

    async logout() {
        throw new Error("builtinModels().logout is unavailable; use ctx.modelRegistry");
    }

    async refresh() {
        return { aborted: false, errors: new Map() };
    }

    stream(model, context, options) {
        return stream(model, context, options);
    }

    streamSimple(model, context, options) {
        return streamSimple(model, context, options);
    }

    async complete(model, context, options) {
        return stream(model, context, options).result();
    }

    async completeSimple(model, context, options) {
        return streamSimple(model, context, options).result();
    }

    streamDeferred() {
        throw new Error("builtinModels().streamDeferred is unavailable; use ctx.modelRegistry");
    }

    async fetchDeferred() {
        throw new Error("builtinModels().fetchDeferred is unavailable; use ctx.modelRegistry");
    }

    async cancelDeferred() {
        throw new Error("builtinModels().cancelDeferred is unavailable; use ctx.modelRegistry");
    }

    async generateImages() {
        return { error: { message: "Image generation is unavailable in the static builtin catalog facade" } };
    }

    async classify() {
        return { error: { message: "Classification is unavailable in the static builtin catalog facade" } };
    }
}

export function builtinModels(options) {
    return new BuiltinModels(options);
}

export function builtinProviderIds() {
    return PROVIDER_META.map(meta => meta.id);
}

export function builtinModel(type, provider, id) {
    return modelList(type, provider).find(model => model.id === id);
}

export function builtinModelsOfType(type, provider) {
    return [...modelList(type, provider)];
}

export function allBuiltinModels(provider) {
    return [...allModelList(provider)];
}
