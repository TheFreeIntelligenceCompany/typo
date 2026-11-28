// Static Pi package SDK catalogs. The generated preamble defines
// __PI_BUILTIN_CATALOG_DATA__ with the pinned catalog JSONL grouped by model
// type and provider. Nothing here reads the extension registry: custom
// providers and virtual models are deliberately absent, as in upstream.
//
// Provider auth mirrors packages/ai/src/{auth/helpers.ts,providers/*.ts}. Keys,
// environment ordering and login prompts are pinned upstream contracts, so each
// resolver below is a direct port; the provider-specific ones (Anthropic,
// Bedrock, Vertex, Cloudflare) are spelled out rather than table-driven.
const DATA = __PI_BUILTIN_CATALOG_DATA__;
const TYPES = ["chat", "image", "classifier"];
const DEFAULT_RADIUS_GATEWAY = "https://radius.pi.dev";
const VERTEX_ADC_PATH = "~/.config/gcloud/application_default_credentials.json";

// Provider metadata that is not carried by the model rows. Order is the
// upstream builtinProviders() order. `apiKey` is either "env" auth captured as
// {name, envs} or the name of a provider-specific resolver; `oauth` is the
// upstream OAuthAuth metadata (implementation loads lazily in Pi, but the
// observable object shape is fixed).
const PROVIDER_META = [
    { id: "amazon-bedrock", name: "Amazon Bedrock", apiKey: "bedrock", authName: "AWS credentials or bearer token" },
    { id: "ant-ling", name: "Ant Ling", baseUrl: "https://api.ant-ling.com/v1", apiKey: { name: "Ant Ling API key", envs: ["ANT_LING_API_KEY"] } },
    { id: "anthropic", name: "Anthropic", baseUrl: "https://api.anthropic.com", apiKey: "anthropic", authName: "Anthropic API key", oauth: { name: "Anthropic (Claude Pro/Max)", isSubscription: true } },
    { id: "azure-openai-responses", name: "Azure OpenAI", apiKey: { name: "Azure OpenAI API key", envs: ["AZURE_OPENAI_API_KEY"] } },
    { id: "baseten", name: "Baseten", baseUrl: "https://inference.baseten.co/v1", apiKey: { name: "Baseten API key", envs: ["BASETEN_API_KEY"] } },
    { id: "cerebras", name: "Cerebras", baseUrl: "https://api.cerebras.ai/v1", apiKey: { name: "Cerebras API key", envs: ["CEREBRAS_API_KEY"] } },
    { id: "cloudflare-ai-gateway", name: "Cloudflare AI Gateway", apiKey: "cloudflare-ai-gateway", authName: "Cloudflare API key" },
    { id: "cloudflare-workers-ai", name: "Cloudflare Workers AI", apiKey: "cloudflare-workers-ai", authName: "Cloudflare API key" },
    { id: "deepseek", name: "DeepSeek", baseUrl: "https://api.deepseek.com", apiKey: { name: "DeepSeek API key", envs: ["DEEPSEEK_API_KEY"] } },
    { id: "fireworks", name: "Fireworks", baseUrl: "https://api.fireworks.ai/inference", apiKey: { name: "Fireworks API key", envs: ["FIREWORKS_API_KEY"] } },
    { id: "github-copilot", name: "GitHub Copilot", baseUrl: "https://api.individual.githubcopilot.com", apiKey: { name: "GitHub Copilot token", envs: ["COPILOT_GITHUB_TOKEN"] }, oauth: { name: "GitHub Copilot", isSubscription: true }, filter: "copilot" },
    { id: "google", name: "Google", baseUrl: "https://generativelanguage.googleapis.com/v1beta", apiKey: { name: "Gemini API key", envs: ["GEMINI_API_KEY"] } },
    { id: "google-vertex", name: "Google Vertex AI", apiKey: "google-vertex", authName: "Google Cloud credentials" },
    { id: "groq", name: "Groq", baseUrl: "https://api.groq.com/openai/v1", apiKey: { name: "Groq API key", envs: ["GROQ_API_KEY"] } },
    { id: "huggingface", name: "Hugging Face", baseUrl: "https://router.huggingface.co/v1", apiKey: { name: "Hugging Face token", envs: ["HF_TOKEN"] } },
    { id: "kimi-coding", name: "Kimi For Coding", baseUrl: "https://api.kimi.com/coding", apiKey: { name: "Kimi API key", envs: ["KIMI_API_KEY"] }, oauth: { name: "Kimi Code (subscription)", isSubscription: true, loginLabel: "Sign in with Kimi Code" } },
    { id: "meta", name: "Meta", baseUrl: "https://api.meta.ai/v1", apiKey: { name: "Meta Model API key", envs: ["META_API_KEY"] }, oauth: { name: "Meta (Muse subscription)", isSubscription: true, loginLabel: "Sign in with Meta" } },
    { id: "minimax", name: "MiniMax", baseUrl: "https://api.minimax.io/anthropic", apiKey: { name: "MiniMax API key", envs: ["MINIMAX_API_KEY"] } },
    { id: "minimax-cn", name: "MiniMax CN", baseUrl: "https://api.minimaxi.com/anthropic", apiKey: { name: "MiniMax CN API key", envs: ["MINIMAX_CN_API_KEY"] } },
    { id: "mistral", name: "Mistral", baseUrl: "https://api.mistral.ai", apiKey: { name: "Mistral API key", envs: ["MISTRAL_API_KEY"] } },
    { id: "moonshotai", name: "Moonshot AI", baseUrl: "https://api.moonshot.ai/v1", apiKey: { name: "Moonshot AI API key", envs: ["MOONSHOT_API_KEY"] } },
    { id: "moonshotai-cn", name: "Moonshot AI CN", baseUrl: "https://api.moonshot.cn/v1", apiKey: { name: "Moonshot AI API key", envs: ["MOONSHOT_API_KEY"] } },
    { id: "nvidia", name: "NVIDIA", baseUrl: "https://integrate.api.nvidia.com/v1", apiKey: { name: "NVIDIA API key", envs: ["NVIDIA_API_KEY"] } },
    { id: "openai", name: "OpenAI", baseUrl: "https://api.openai.com/v1", apiKey: { name: "OpenAI API key", envs: ["OPENAI_API_KEY"] }, oauth: { name: "OpenAI (ChatGPT subscription)", isSubscription: true, loginLabel: "Sign in with ChatGPT" } },
    { id: "openai-codex", name: "OpenAI Codex (legacy)", baseUrl: "https://chatgpt.com/backend-api", oauth: { name: "OpenAI (ChatGPT Plus/Pro)", isSubscription: true } },
    { id: "opencode", name: "OpenCode Zen", apiKey: { name: "OpenCode API key", envs: ["OPENCODE_API_KEY"] } },
    { id: "opencode-go", name: "OpenCode Go", apiKey: { name: "OpenCode API key", envs: ["OPENCODE_API_KEY"] } },
    { id: "openrouter", name: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1", apiKey: { name: "OpenRouter API key", envs: ["OPENROUTER_API_KEY"] }, oauth: { name: "OpenRouter OAuth", loginLabel: "Sign in with OpenRouter" } },
    { id: "qwen-token-plan", name: "Qwen Token Plan", baseUrl: "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1", apiKey: { name: "Qwen Token Plan API key", envs: ["QWEN_TOKEN_PLAN_API_KEY"] } },
    { id: "qwen-token-plan-cn", name: "Qwen Token Plan CN", baseUrl: "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1", apiKey: { name: "Qwen Token Plan CN API key", envs: ["QWEN_TOKEN_PLAN_CN_API_KEY"] } },
    { id: "qwen-token-plan-individual", name: "Qwen Token Plan Individual", baseUrl: "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1", apiKey: { name: "Qwen Token Plan Individual API key", envs: ["QWEN_TOKEN_PLAN_API_KEY"] } },
    { id: "radius", name: "Radius", apiKey: { name: "Radius API key", envs: ["RADIUS_API_KEY"] }, oauth: { kind: "radius", name: "Radius" }, radius: true },
    { id: "together", name: "Together", baseUrl: "https://api.together.ai/v1", apiKey: { name: "Together API key", envs: ["TOGETHER_API_KEY"] } },
    { id: "typesafe", name: "TypeSafe", apiKey: { name: "TypeSafe API key", envs: ["TYPESAFE_API_KEY"] } },
    { id: "vercel-ai-gateway", name: "Vercel AI Gateway", baseUrl: "https://ai-gateway.vercel.sh", apiKey: { name: "Vercel AI Gateway API key", envs: ["AI_GATEWAY_API_KEY"] } },
    { id: "xai", name: "xAI", baseUrl: "https://api.x.ai/v1", apiKey: { name: "xAI API key", envs: ["XAI_API_KEY"] }, oauth: { name: "xAI (Grok/X subscription)", isSubscription: true, loginLabel: "Sign in with SuperGrok or X Premium" } },
    { id: "xiaomi", name: "Xiaomi", baseUrl: "https://api.xiaomimimo.com/v1", apiKey: { name: "Xiaomi API key", envs: ["XIAOMI_API_KEY"] } },
    { id: "xiaomi-token-plan-ams", name: "Xiaomi Token Plan AMS", baseUrl: "https://token-plan-ams.xiaomimimo.com/v1", apiKey: { name: "Xiaomi Token Plan AMS API key", envs: ["XIAOMI_TOKEN_PLAN_AMS_API_KEY"] } },
    { id: "xiaomi-token-plan-cn", name: "Xiaomi Token Plan CN", baseUrl: "https://token-plan-cn.xiaomimimo.com/v1", apiKey: { name: "Xiaomi Token Plan CN API key", envs: ["XIAOMI_TOKEN_PLAN_CN_API_KEY"] } },
    { id: "xiaomi-token-plan-sgp", name: "Xiaomi Token Plan SGP", baseUrl: "https://token-plan-sgp.xiaomimimo.com/v1", apiKey: { name: "Xiaomi Token Plan SGP API key", envs: ["XIAOMI_TOKEN_PLAN_SGP_API_KEY"] } },
    { id: "zai", name: "Z.AI", baseUrl: "https://api.z.ai/api/coding/paas/v4", apiKey: { name: "Z.AI API key", envs: ["ZAI_API_KEY"] } },
    { id: "zai-coding-cn", name: "Z.AI Coding CN", baseUrl: "https://open.bigmodel.cn/api/coding/paas/v4", apiKey: { name: "Z.AI Coding CN API key", envs: ["ZAI_CODING_CN_API_KEY"] } },
];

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
    return globalThis[Symbol.for("pi-port.registry-chat")]?.(name, model, context, options, true);
}

// Native one-shot operations (images, classifiers, OAuth refresh). The request
// itself stays in Rust so catalog callbacks and the CLI share transports.
function nativeOperation(name, model, context, options) {
    const operation = globalThis[Symbol.for("pi-port.registry-operation")];
    if (!operation) throw new Error("The pi-port extension host does not expose model operations");
    return operation(name, model, context, options);
}

// Standard api-key auth: a stored credential key wins, otherwise the first set
// env var resolves. Mirrors auth/helpers.ts (including its abort placements).
function envApiKeyAuth(name, envVars) {
    return {
        name,
        login: async interaction => {
            interaction.signal?.throwIfAborted();
            const key = await interaction.prompt({ type: "secret", message: `Enter ${name}` });
            interaction.signal?.throwIfAborted();
            return { type: "api_key", key };
        },
        resolve: async ({ ctx, credential, signal }) => {
            signal?.throwIfAborted();
            if (credential?.key) {
                return { auth: { apiKey: credential.key }, env: credential.env, source: "stored credential" };
            }
            for (const envVar of envVars) {
                const value = await ctx.env(envVar);
                signal?.throwIfAborted();
                if (value) return { auth: { apiKey: value }, source: envVar };
            }
            return undefined;
        },
    };
}

const ANTHROPIC_AUTH_TOKEN_ENV = "ANTHROPIC_AUTH_TOKEN";
const ANTHROPIC_OAUTH_TOKEN_ENV = "ANTHROPIC_OAUTH_TOKEN";
const ANTHROPIC_API_KEY_ENV = "ANTHROPIC_API_KEY";
const ANTHROPIC_FEDERATION_RULE_ID_ENV = "ANTHROPIC_FEDERATION_RULE_ID";
const ANTHROPIC_ORGANIZATION_ID_ENV = "ANTHROPIC_ORGANIZATION_ID";
const ANTHROPIC_SERVICE_ACCOUNT_ID_ENV = "ANTHROPIC_SERVICE_ACCOUNT_ID";
const ANTHROPIC_IDENTITY_TOKEN_FILE_ENV = "ANTHROPIC_IDENTITY_TOKEN_FILE";
const ANTHROPIC_WORKSPACE_ID_ENV = "ANTHROPIC_WORKSPACE_ID";

function anthropicApiKeyAuth() {
    return {
        name: "Anthropic API key",
        login: async interaction => {
            interaction.signal?.throwIfAborted();
            const key = await interaction.prompt({ type: "secret", message: "Enter Anthropic API key" });
            interaction.signal?.throwIfAborted();
            return { type: "api_key", key };
        },
        resolve: async ({ ctx, credential, signal }) => {
            signal?.throwIfAborted();
            if (credential?.key) {
                return { auth: { apiKey: credential.key }, env: credential.env, source: "stored credential" };
            }

            const authToken = await ctx.env(ANTHROPIC_AUTH_TOKEN_ENV);
            signal?.throwIfAborted();
            if (authToken) {
                return {
                    auth: { headers: { Authorization: `Bearer ${authToken}` } },
                    source: ANTHROPIC_AUTH_TOKEN_ENV,
                };
            }

            for (const envVar of [ANTHROPIC_OAUTH_TOKEN_ENV, ANTHROPIC_API_KEY_ENV]) {
                const apiKey = await ctx.env(envVar);
                signal?.throwIfAborted();
                if (apiKey) return { auth: { apiKey }, source: envVar };
            }

            // Workload identity federation: ids travel in env; the Anthropic
            // SDK performs the token exchange itself.
            const federation = {};
            for (const envVar of [
                ANTHROPIC_FEDERATION_RULE_ID_ENV,
                ANTHROPIC_ORGANIZATION_ID_ENV,
                ANTHROPIC_IDENTITY_TOKEN_FILE_ENV,
            ]) {
                const value = await ctx.env(envVar);
                signal?.throwIfAborted();
                if (!value) return undefined;
                federation[envVar] = value;
            }
            for (const envVar of [ANTHROPIC_SERVICE_ACCOUNT_ID_ENV, ANTHROPIC_WORKSPACE_ID_ENV]) {
                const value = await ctx.env(envVar);
                signal?.throwIfAborted();
                if (value) federation[envVar] = value;
            }
            return { auth: {}, env: federation, source: "workload identity federation" };
        },
    };
}

function bedrockAuth() {
    const env = async (ctx, signal, name) => {
        signal?.throwIfAborted();
        const value = await ctx.env(name);
        signal?.throwIfAborted();
        return value;
    };
    return {
        name: "AWS credentials or bearer token",
        login: async interaction => {
            interaction.signal?.throwIfAborted();
            const method = await interaction.prompt({
                type: "select",
                message: "Select Amazon Bedrock authentication method:",
                options: [
                    { id: "bearer-token", label: "Bearer token" },
                    { id: "aws-profile", label: "AWS profile" },
                    { id: "credential-chain", label: "Existing AWS credential chain" },
                ],
            });
            interaction.signal?.throwIfAborted();
            if (method === "bearer-token") {
                return {
                    type: "api_key",
                    key: await interaction.prompt({ type: "secret", message: "Enter Amazon Bedrock bearer token" }),
                };
            }
            interaction.notify({
                type: "info",
                message: "Amazon Bedrock supports AWS profiles, IAM credentials, and role-based credentials.",
                links: [
                    {
                        label: "AWS credential provider chain",
                        url: "https://docs.aws.amazon.com/sdkref/latest/guide/standardized-credentials.html",
                    },
                ],
            });
            if (method === "aws-profile") {
                return {
                    type: "api_key",
                    env: { AWS_PROFILE: await interaction.prompt({ type: "text", message: "Enter AWS profile name" }) },
                };
            }
            if (method !== "credential-chain") throw new Error(`Unknown Amazon Bedrock auth method: ${method}`);
            await interaction.prompt({
                type: "text",
                message: "Configure AWS credentials, then press Enter to continue",
            });
            return { type: "api_key" };
        },
        resolve: async ({ ctx, credential, signal }) => {
            const read = name => env(ctx, signal, name);
            if (credential?.key) {
                return { auth: { apiKey: credential.key }, env: credential.env, source: "stored credential" };
            }
            if (await read("AWS_BEARER_TOKEN_BEDROCK")) return { auth: {}, source: "AWS_BEARER_TOKEN_BEDROCK" };
            if (credential?.env?.AWS_PROFILE ?? (await read("AWS_PROFILE"))) {
                return {
                    auth: {},
                    env: credential?.env,
                    source: credential?.env?.AWS_PROFILE ? "stored credential" : "AWS_PROFILE",
                };
            }
            if ((await read("AWS_ACCESS_KEY_ID")) && (await read("AWS_SECRET_ACCESS_KEY"))) {
                return { auth: {}, source: "AWS access keys" };
            }
            if (await read("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI")) return { auth: {}, source: "ECS task role" };
            if (await read("AWS_CONTAINER_CREDENTIALS_FULL_URI")) return { auth: {}, source: "ECS task role" };
            if (await read("AWS_WEB_IDENTITY_TOKEN_FILE")) return { auth: {}, source: "web identity token" };
            return undefined;
        },
    };
}

function vertexAuth() {
    const env = async (ctx, signal, name) => {
        signal?.throwIfAborted();
        const value = await ctx.env(name);
        signal?.throwIfAborted();
        return value;
    };
    return {
        name: "Google Cloud credentials",
        login: async interaction => {
            interaction.signal?.throwIfAborted();
            const method = await interaction.prompt({
                type: "select",
                message: "Select Google Vertex AI authentication method:",
                options: [
                    { id: "api-key", label: "Google Cloud API key" },
                    { id: "adc", label: "Application Default Credentials" },
                    { id: "service-account", label: "Service account credentials file" },
                ],
            });
            interaction.signal?.throwIfAborted();
            if (method === "api-key") {
                return {
                    type: "api_key",
                    key: await interaction.prompt({ type: "secret", message: "Enter Google Cloud API key" }),
                };
            }
            if (method !== "adc" && method !== "service-account") {
                throw new Error(`Unknown Google Vertex AI auth method: ${method}`);
            }
            interaction.notify({
                type: "info",
                message:
                    method === "adc"
                        ? "Run `gcloud auth application-default login`, then provide the project and location."
                        : "Provide a service account credentials file, project, and location.",
                links: [
                    {
                        label: "Application Default Credentials",
                        url: "https://cloud.google.com/docs/authentication/provide-credentials-adc",
                    },
                ],
            });
            const project = await interaction.prompt({ type: "text", message: "Enter Google Cloud project ID" });
            const location = await interaction.prompt({ type: "text", message: "Enter Google Cloud location" });
            const credentialsPath =
                method === "service-account"
                    ? await interaction.prompt({ type: "text", message: "Enter service account credentials file path" })
                    : undefined;
            return {
                type: "api_key",
                env: {
                    GOOGLE_CLOUD_PROJECT: project,
                    GOOGLE_CLOUD_LOCATION: location,
                    ...(credentialsPath ? { GOOGLE_APPLICATION_CREDENTIALS: credentialsPath } : {}),
                },
            };
        },
        resolve: async ({ ctx, credential, signal }) => {
            const read = name => env(ctx, signal, name);
            const key = credential?.key ?? (await read("GOOGLE_CLOUD_API_KEY"));
            if (key) return { auth: { apiKey: key }, source: credential?.key ? "stored credential" : "GOOGLE_CLOUD_API_KEY" };

            const adcPath = credential?.env?.GOOGLE_APPLICATION_CREDENTIALS ?? (await read("GOOGLE_APPLICATION_CREDENTIALS"));
            signal?.throwIfAborted();
            const hasCredentials = await ctx.fileExists(adcPath ?? VERTEX_ADC_PATH);
            signal?.throwIfAborted();
            const project =
                credential?.env?.GOOGLE_CLOUD_PROJECT ?? (await read("GOOGLE_CLOUD_PROJECT")) ?? (await read("GCLOUD_PROJECT"));
            const location = credential?.env?.GOOGLE_CLOUD_LOCATION ?? (await read("GOOGLE_CLOUD_LOCATION"));
            if (hasCredentials && project && location) {
                return {
                    auth: {},
                    env: credential?.env,
                    source: credential ? "stored credential" : "gcloud application default credentials",
                };
            }
            return undefined;
        },
    };
}

const CLOUDFLARE_API_KEY = "CLOUDFLARE_API_KEY";
const CLOUDFLARE_ACCOUNT_ID = "CLOUDFLARE_ACCOUNT_ID";
const CLOUDFLARE_GATEWAY_ID = "CLOUDFLARE_GATEWAY_ID";

async function resolveCloudflareValue(name, ctx, credential, signal) {
    // Per-field merge: prefer the credential value, fall back to ambient env.
    const fromCredential = credential
        ? name === CLOUDFLARE_API_KEY
            ? credential.key
            : credential.env?.[name]
        : undefined;
    if (fromCredential !== undefined) return fromCredential;
    signal?.throwIfAborted();
    const value = await ctx.env(name);
    signal?.throwIfAborted();
    return value;
}

async function resolveCloudflareEnv(kind, ctx, credential, signal) {
    const apiKey = await resolveCloudflareValue(CLOUDFLARE_API_KEY, ctx, credential, signal);
    const accountId = await resolveCloudflareValue(CLOUDFLARE_ACCOUNT_ID, ctx, credential, signal);
    const gatewayId =
        kind === "ai-gateway" ? await resolveCloudflareValue(CLOUDFLARE_GATEWAY_ID, ctx, credential, signal) : undefined;

    if (!apiKey || !accountId || (kind === "ai-gateway" && !gatewayId)) return undefined;

    return {
        apiKey,
        env: {
            CLOUDFLARE_ACCOUNT_ID: accountId,
            ...(gatewayId ? { CLOUDFLARE_GATEWAY_ID: gatewayId } : {}),
        },
        source: credential ? "stored credential" : CLOUDFLARE_API_KEY,
    };
}

function cloudflareAuth(kind) {
    return {
        name: "Cloudflare API key",
        login: async interaction => {
            const key = await interaction.prompt({ type: "secret", message: "Enter Cloudflare API key" });
            const accountId = await interaction.prompt({ type: "text", message: "Enter Cloudflare account ID" });
            if (kind === "workers-ai") {
                return { type: "api_key", key, env: { CLOUDFLARE_ACCOUNT_ID: accountId } };
            }
            const gatewayId = await interaction.prompt({ type: "text", message: "Enter Cloudflare AI Gateway ID" });
            return {
                type: "api_key",
                key,
                env: { CLOUDFLARE_ACCOUNT_ID: accountId, CLOUDFLARE_GATEWAY_ID: gatewayId },
            };
        },
        resolve: async ({ ctx, credential, signal }) => {
            const resolved = await resolveCloudflareEnv(kind === "workers-ai" ? "workers-ai" : "ai-gateway", ctx, credential, signal);
            if (!resolved) return undefined;
            if (kind === "workers-ai") {
                return {
                    auth: { apiKey: resolved.apiKey },
                    env: resolved.env,
                    source: resolved.source,
                };
            }
            return {
                auth: {
                    headers: {
                        "cf-aig-authorization": `Bearer ${resolved.apiKey}`,
                        Authorization: null,
                        "x-api-key": null,
                    },
                },
                env: resolved.env,
                source: resolved.source,
            };
        },
    };
}

function normalizeDomain(input) {
    const trimmed = input.trim();
    if (!trimmed) return null;
    try {
        const url = trimmed.includes("://") ? new URL(trimmed) : new URL(`https://${trimmed}`);
        return url.hostname;
    } catch {
        return null;
    }
}

// Parse the proxy-ep from a Copilot token: tid=...;proxy-ep=proxy.xxx;...
function copilotBaseUrlFromToken(token) {
    const match = token.match(/proxy-ep=([^;]+)/);
    if (!match) return null;
    return `https://${match[1].replace(/^proxy\./, "api.")}`;
}

function copilotEnterpriseDomain(credential) {
    const enterpriseUrl = credential.enterpriseUrl;
    if (typeof enterpriseUrl !== "string" || !enterpriseUrl) return undefined;
    return normalizeDomain(enterpriseUrl) ?? undefined;
}

function oauthToAuth(kind, credential) {
    if (kind === "kimi-coding") return { headers: { Authorization: `Bearer ${credential.access}` } };
    if (kind === "github-copilot") {
        const baseUrl = (credential.access && copilotBaseUrlFromToken(credential.access)) ||
            (copilotEnterpriseDomain(credential) ? `https://copilot-api.${copilotEnterpriseDomain(credential)}` : undefined) ||
            "https://api.individual.githubcopilot.com";
        return { apiKey: credential.access, baseUrl };
    }
    return { apiKey: credential.access };
}

function oauthAuth(meta) {
    const kind = meta.kind ?? meta.id;
    return {
        name: meta.name,
        isSubscription: meta.isSubscription,
        loginLabel: meta.loginLabel,
        login: async (interaction, options) => {
            const flow = PI_BUILTIN_OAUTH_FLOWS.create(kind, {
                name: meta.name,
                gateway: meta.gateway,
                knownModelIds: kind === "github-copilot"
                    ? () => modelsOf("chat", "github-copilot").map(model => model.id)
                    : undefined,
            });
            return flow.login(interaction, options);
        },
        refresh: kind === "openrouter" ? async credential => credential :
            async (credential, signal) => nativeOperation("models.refreshOAuth", kind, credential, { gateway: meta.gateway, signal }),
        toAuth: async credential => oauthToAuth(kind, credential),
    };
}

function authFor(meta) {
    const auth = {};
    if (meta.apiKey !== undefined) {
        if (meta.apiKey === "anthropic") auth.apiKey = anthropicApiKeyAuth();
        else if (meta.apiKey === "bedrock") auth.apiKey = bedrockAuth();
        else if (meta.apiKey === "google-vertex") auth.apiKey = vertexAuth();
        else if (meta.apiKey === "cloudflare-workers-ai") auth.apiKey = cloudflareAuth("workers-ai");
        else if (meta.apiKey === "cloudflare-ai-gateway") auth.apiKey = cloudflareAuth("ai-gateway");
        else auth.apiKey = envApiKeyAuth(meta.apiKey.name, meta.apiKey.envs);
    }
    if (meta.oauth) auth.oauth = oauthAuth({ ...meta.oauth, kind: meta.oauth.kind ?? meta.id, gateway: meta.oauth.gateway });
    return auth;
}

function copilotFilter(models, credential) {
    if (credential?.type !== "oauth") return models;
    const availableModelIds = credential.availableModelIds;
    if (!Array.isArray(availableModelIds) || !availableModelIds.every(id => typeof id === "string")) {
        return models;
    }
    const available = new Set(availableModelIds);
    return models.filter(model => available.has(model.id));
}

function stream(model, context, options) {
    return registryChat("models.stream", model, context, options);
}

function streamSimple(model, context, options) {
    return registryChat("models.streamSimple", model, context, options);
}

// Port of models.ts createProvider() limited to what static catalogs need:
// stable baseline lists plus per-api dispatch for one-shot operations.
function createCatalogProvider(meta) {
    const baseline = allModelsOf(meta.id);
    const imageApis = new Set(baseline.filter(model => model.type === "image").map(model => model.api));
    const classifierApis = new Set(baseline.filter(model => model.type === "classifier").map(model => model.api));
    const provider = {
        id: meta.id,
        name: meta.name,
        baseUrl: meta.baseUrl,
        headers: undefined,
        auth: authFor(meta),
        getModels: () => baseline.filter(model => (model.type ?? "chat") === "chat"),
        getAllModels: () => [...baseline],
        refreshModels: undefined,
        filterModels: meta.filter === "copilot" ? copilotFilter : undefined,
        filterAllModels: undefined,
        stream,
        streamSimple,
    };
    if (imageApis.size > 0) {
        provider.generateImages = async (model, context, options) => {
            if (!imageApis.has(model.api)) {
                return imageErrorResult(model, new ModelsError(
                    "provider",
                    `Provider ${meta.id} has no image generation implementation for "${model.api}"`,
                ));
            }
            return nativeOperation("models.generateImages", model, context, options);
        };
    }
    if (classifierApis.size > 0) {
        provider.classify = async (model, context, options) => {
            if (!classifierApis.has(model.api)) {
                return classifierErrorResult(model, new ModelsError(
                    "provider",
                    `Provider ${meta.id} has no classifier implementation for "${model.api}"`,
                ));
            }
            return nativeOperation("models.classify", model, context, options);
        };
    }
    return provider;
}

// ---------------------------------------------------------------------------
// Radius: dynamic gateway catalog with persisted model restore (radius.ts).

function normalizeRadiusGatewayUrl(value) {
    const withScheme = /^https?:\/\//iu.test(value) ? value : `https://${value}`;
    return withScheme.replace(/\/+$/u, "");
}

function isRadiusGatewayModel(value) {
    if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
    return typeof value.id === "string" &&
        typeof value.name === "string" &&
        typeof value.reasoning === "boolean" &&
        Array.isArray(value.input) &&
        typeof value.cost === "object" &&
        value.cost !== null &&
        !Array.isArray(value.cost) &&
        typeof value.contextWindow === "number" &&
        typeof value.maxTokens === "number";
}

function sanitizeRadiusGatewayConfig(config) {
    if (typeof config !== "object" || config === null || Array.isArray(config)) return undefined;
    const { baseUrl, models } = config;
    if (typeof baseUrl !== "string" || !Array.isArray(models)) return undefined;
    return {
        baseUrl,
        models: models.filter(isRadiusGatewayModel).map(model => ({ ...model })),
    };
}

function radiusModelsFromConfig(providerId, config) {
    return config.models.map(model => ({
        ...model,
        api: "pi-messages",
        provider: providerId,
        baseUrl: config.baseUrl,
    }));
}

function radiusModels(providerId, credential) {
    const config = sanitizeRadiusGatewayConfig(credential?.gatewayConfig);
    return config ? radiusModelsFromConfig(providerId, config) : [];
}

function truncateHttpBody(body) {
    const trimmed = body.trim();
    return trimmed.length > 512 ? `${trimmed.slice(0, 512)}…` : trimmed;
}

async function loadRadiusGatewayConfig(gateway, apiKey, signal) {
    const headers = { accept: "application/json" };
    if (apiKey) headers.authorization = `Bearer ${apiKey}`;
    const response = await fetch(new URL("/v1/config", gateway), { headers, signal });
    if (!response.ok) {
        throw new Error(
            `Could not load Radius config from ${gateway}: ${response.status}: ${truncateHttpBody(await response.text())}`,
        );
    }
    const config = sanitizeRadiusGatewayConfig(await response.json());
    if (!config) throw new Error(`Invalid Radius config from ${gateway}`);
    return config;
}

function createRadiusProvider(options = {}) {
    const id = options.id ?? "radius";
    const name = options.name ?? "Radius";
    const gateway = normalizeRadiusGatewayUrl(options.gateway ?? DEFAULT_RADIUS_GATEWAY);
    const baselineModels = gateway === normalizeRadiusGatewayUrl(DEFAULT_RADIUS_GATEWAY)
        ? modelsOf("chat", "radius").map(model => ({ ...model, provider: id }))
        : [];
    let dynamicModels = radiusModels(id, undefined);

    return {
        id,
        name,
        auth: {
            apiKey: envApiKeyAuth("Radius API key", ["RADIUS_API_KEY"]),
            oauth: oauthAuth({ kind: "radius", name, gateway }),
        },
        getModels: () => {
            const merged = [...baselineModels];
            for (const model of dynamicModels) {
                const index = merged.findIndex(entry => entry.id === model.id);
                if (index >= 0) merged[index] = model;
                else merged.push(model);
            }
            return merged;
        },
        refreshModels: async context => {
            const stored = context.stored;
            if (stored) {
                const restored = stored.models.filter(model => model.provider === id);
                if (!(await context.publish({
                    update: () => {
                        dynamicModels = restored;
                    },
                }))) {
                    return;
                }
            }

            // Import catalogs cached by the pre-ModelsStore Radius implementation.
            if (!stored && context.credential?.type === "oauth") {
                const legacy = radiusModels(id, context.credential);
                if (legacy.length > 0) {
                    if (!(await context.publish({
                        persist: { models: legacy, checkedAt: Date.now() },
                        update: () => {
                            dynamicModels = legacy;
                        },
                    }))) {
                        return;
                    }
                }
            }

            if (!context.allowNetwork || context.signal.aborted) return;
            const apiKey = context.credential?.type === "oauth" ? context.credential.access : context.credential?.key;
            const config = await loadRadiusGatewayConfig(gateway, apiKey, context.signal);
            if (context.signal.aborted) return;
            const refreshed = radiusModelsFromConfig(id, config);
            await context.publish({
                persist: { models: refreshed, checkedAt: Date.now() },
                update: () => {
                    dynamicModels = refreshed;
                },
            });
        },
        stream,
        streamSimple,
    };
}

export function builtinProviders() {
    return PROVIDER_META.map(meta => meta.radius ? createRadiusProvider() : createCatalogProvider(meta));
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

export function radiusProvider(options = {}) {
    return createRadiusProvider(options);
}

export function builtinModels(options) {
    const collection = createModels(options);
    for (const provider of builtinProviders()) collection.setProvider(provider);
    return collection;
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
