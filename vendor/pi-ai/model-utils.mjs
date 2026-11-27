// From earendil-works/pi v1.0.0, packages/ai/src/models.ts and utils/{model-operations,overflow,retry,uuid,diagnostics}.ts (MIT).
export function getModelType(model) {
    return model.type ?? "chat";
}
export function isModelType(model, type) {
    return getModelType(model) === type;
}
export function hasApi(model, api) {
    return isModelType(model, "chat") && model.api === api;
}
export function calculateCost(model, usage) {
    const inputTokens = usage.input + usage.cacheRead + usage.cacheWrite;
    let rates = model.cost;
    let matchedThreshold = -1;
    for (const tier of model.cost.tiers ?? []){
        if (inputTokens > tier.inputTokensAbove && tier.inputTokensAbove > matchedThreshold) {
            rates = tier;
            matchedThreshold = tier.inputTokensAbove;
        }
    }
    const longWrite = usage.cacheWrite1h ?? 0;
    const shortWrite = usage.cacheWrite - longWrite;
    usage.cost.input = rates.input / 1000000 * usage.input;
    usage.cost.output = rates.output / 1000000 * usage.output;
    usage.cost.cacheRead = rates.cacheRead / 1000000 * usage.cacheRead;
    usage.cost.cacheWrite = (rates.cacheWrite * shortWrite + rates.input * 2 * longWrite) / 1000000;
    usage.cost.total = usage.cost.input + usage.cost.output + usage.cost.cacheRead + usage.cost.cacheWrite;
    return usage.cost;
}
const EXTENDED_THINKING_LEVELS = [
    "off",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max"
];
export function getSupportedThinkingLevels(model) {
    if (!model.reasoning) return [
        "off"
    ];
    return EXTENDED_THINKING_LEVELS.filter((level)=>{
        const mapped = model.thinkingLevelMap?.[level];
        if (mapped === null) return false;
        if (level === "xhigh" || level === "max") return mapped !== undefined;
        return true;
    });
}
export function clampThinkingLevel(model, level) {
    const availableLevels = getSupportedThinkingLevels(model);
    if (availableLevels.includes(level)) return level;
    const requestedIndex = EXTENDED_THINKING_LEVELS.indexOf(level);
    if (requestedIndex === -1) return availableLevels[0] ?? "off";
    for(let i = requestedIndex; i < EXTENDED_THINKING_LEVELS.length; i++){
        const candidate = EXTENDED_THINKING_LEVELS[i];
        if (availableLevels.includes(candidate)) return candidate;
    }
    for(let i = requestedIndex - 1; i >= 0; i--){
        const candidate = EXTENDED_THINKING_LEVELS[i];
        if (availableLevels.includes(candidate)) return candidate;
    }
    return availableLevels[0] ?? "off";
}
export function modelsAreEqual(a, b) {
    if (!a || !b) return false;
    return getModelType(a) === getModelType(b) && a.id === b.id && a.provider === b.provider;
}
const OVERFLOW_PATTERNS = [
    /prompt (?:is )?too long/i,
    /prompt exceeds max length/i,
    /request_too_large/i,
    /input is too long for requested model/i,
    /exceeds the context window/i,
    /exceeds (?:the )?(?:model'?s )?maximum context length(?: of [\d,]+ tokens?|\s*\([\d,]+\))/i,
    /input token count.*exceeds the maximum/i,
    /maximum prompt length is \d+/i,
    /reduce the length of the messages/i,
    /maximum context length is \d+ tokens/i,
    /exceeds (?:the )?maximum allowed input length of [\d,]+ tokens?/i,
    /input \(\d+ tokens\) is longer than the model'?s context length \(\d+ tokens\)/i,
    /exceeds the limit of \d+/i,
    /exceeds the available context size/i,
    /greater than the context length/i,
    /context window exceeds limit/i,
    /exceeded model token limit/i,
    /too large for model with \d+ maximum context length/i,
    /prompt has [\d,]+ tokens?, but the configured context size is [\d,]+ tokens?/i,
    /model_context_window_exceeded/i,
    /prompt too long; exceeded (?:max )?context length/i,
    /range of input length should be/i,
    /context[_ ]length[_ ]exceeded/i,
    /too many tokens/i,
    /token limit exceeded/i
];
const CEREBRAS_BODYLESS_OVERFLOW_PATTERN = /^4(?:00|13)\s*(?:status code)?\s*\(no body\)/i;
const NON_OVERFLOW_PATTERNS = [
    /^(Throttling error|Service unavailable):/i,
    /rate limit/i,
    /too many requests/i
];
export function isContextOverflow(message, contextWindow) {
    if (message.stopReason === "error" && message.errorMessage) {
        const isNonOverflow = NON_OVERFLOW_PATTERNS.some((p)=>p.test(message.errorMessage));
        if (!isNonOverflow) {
            if (OVERFLOW_PATTERNS.some((p)=>p.test(message.errorMessage))) {
                return true;
            }
            if (message.provider === "cerebras" && CEREBRAS_BODYLESS_OVERFLOW_PATTERN.test(message.errorMessage)) {
                return true;
            }
        }
    }
    if (contextWindow && message.stopReason === "stop") {
        const inputTokens = message.usage.input + message.usage.cacheRead;
        if (inputTokens > contextWindow) {
            return true;
        }
    }
    if (contextWindow && message.stopReason === "length" && message.usage.output === 0) {
        const inputTokens = message.usage.input + message.usage.cacheRead;
        if (inputTokens >= contextWindow * 0.99) {
            return true;
        }
    }
    return false;
}
export function isRecoverableLength(message, desiredMaxOutput) {
    return message.stopReason === "length" && desiredMaxOutput > 0 && message.usage.output < desiredMaxOutput;
}
export function getOverflowPatterns() {
    return [
        ...OVERFLOW_PATTERNS
    ];
}
function buildProviderErrorPattern(patterns) {
    return new RegExp(patterns.join("|"), "i");
}
const NON_RETRYABLE_PROVIDER_LIMIT_ERROR_PATTERN = buildProviderErrorPattern([
    "GoUsageLimitError",
    "FreeUsageLimitError",
    "Monthly usage limit reached",
    "available balance",
    "insufficient_quota",
    "out of budget",
    "quota exceeded",
    "billing",
    "subscription_sharing_usage_limit_exceeded"
]);
const RETRYABLE_PROVIDER_ERROR_PATTERN = buildProviderErrorPattern([
    "overloaded",
    "currently experiencing high demand",
    "rate.?limit",
    "too many requests",
    "429",
    "500",
    "502",
    "503",
    "504",
    "520",
    "524",
    "service.?unavailable",
    "server.?error",
    "internal.?error",
    "provider.?returned.?error",
    "exceeded request buffer limit while retrying upstream",
    "network.?error",
    "connection.?error",
    "connection.?refused",
    "connection.?lost",
    "other side closed",
    "fetch failed",
    "getaddrinfo",
    "ENOTFOUND",
    "EAI_AGAIN",
    "upstream.?connect",
    "reset before headers",
    "socket hang up",
    "socket connection was closed",
    "timed? out",
    "timeout",
    "terminated",
    "websocket.?closed",
    "websocket.?error",
    "ended without",
    "stream ended before message_stop",
    "stream ended before a terminal response event",
    "http2 request did not get a response",
    "retry delay",
    "you can retry your request",
    "try your request again",
    "please retry your request",
    "ResourceExhausted",
    "subscription_sharing_usage_unavailable",
    "subscription_sharing_user_unavailable"
]);
export const DEFAULT_MAX_AGENT_RETRY_DELAY_MS = 60_000;
export function retryDelayMs(policy, attempt) {
    const delay = policy.baseDelayMs * 2 ** Math.max(0, attempt - 1);
    const safeDelay = Number.isSafeInteger(delay) ? delay : Number.MAX_SAFE_INTEGER;
    return Math.min(safeDelay, policy.maxAgentDelayMs ?? DEFAULT_MAX_AGENT_RETRY_DELAY_MS);
}
class RetrySleepAbortError extends Error {
    constructor(){
        super("Aborted");
    }
}
function sleep(ms, signal) {
    return new Promise((resolve, reject)=>{
        if (signal?.aborted) {
            reject(new RetrySleepAbortError());
            return;
        }
        const timeout = setTimeout(resolve, ms);
        signal?.addEventListener("abort", ()=>{
            clearTimeout(timeout);
            reject(new RetrySleepAbortError());
        }, {
            once: true
        });
    });
}
export async function retryAssistantCall(produce, policy, signal, callbacks) {
    const maxAttempts = policy?.enabled ? policy.maxRetries : 0;
    let attempt = 0;
    let lastRetry;
    for(;;){
        const response = await produce();
        if (response.stopReason === "aborted") {
            if (lastRetry) await callbacks?.onRetryFinished?.(false, lastRetry.attempt);
            return response;
        }
        if (response.stopReason !== "error") {
            if (lastRetry) await callbacks?.onRetryFinished?.(true, lastRetry.attempt);
            return response;
        }
        if (attempt >= maxAttempts || !isRetryableAssistantError(response)) {
            if (lastRetry) await callbacks?.onRetryFinished?.(false, lastRetry.attempt, response.errorMessage);
            return response;
        }
        attempt++;
        lastRetry = {
            attempt,
            errorMessage: response.errorMessage || "Unknown error"
        };
        const delayMs = retryDelayMs(policy, attempt);
        await callbacks?.onRetryScheduled?.(attempt, maxAttempts, delayMs, lastRetry.errorMessage);
        try {
            await sleep(delayMs, signal);
        } catch (error) {
            await callbacks?.onRetryFinished?.(false, attempt, lastRetry.errorMessage);
            if (error instanceof RetrySleepAbortError) {
                const { errorMessage: _errorMessage, ...rest } = response;
                return {
                    ...rest,
                    stopReason: "aborted"
                };
            }
            throw error;
        }
        await callbacks?.onRetryAttemptStart?.();
    }
}
export function isRetryableAssistantError(message) {
    if (message.stopReason !== "error" || !message.errorMessage) return false;
    const errorMessage = message.errorMessage;
    if (NON_RETRYABLE_PROVIDER_LIMIT_ERROR_PATTERN.test(errorMessage)) return false;
    return RETRYABLE_PROVIDER_ERROR_PATTERN.test(errorMessage);
}
const MAX_UUID_V7_TIMESTAMP = 0xffffffffffff;
const MAX_SEQUENCE = (1n << 41n) - 1n;
let lastOrdinaryTimestamp = -1;
let sequence;
export function uuidv7(timestampMs) {
    const requestedTimestamp = timestampMs ?? Date.now();
    if (!Number.isInteger(requestedTimestamp) || requestedTimestamp < 0 || requestedTimestamp > MAX_UUID_V7_TIMESTAMP) {
        throw new RangeError(`UUIDv7 timestamp must be an integer between 0 and ${MAX_UUID_V7_TIMESTAMP}`);
    }
    const effectiveTimestamp = timestampMs === undefined ? Math.max(requestedTimestamp, lastOrdinaryTimestamp) : timestampMs;
    if (timestampMs === undefined) lastOrdinaryTimestamp = effectiveTimestamp;
    const bytes = new Uint8Array(16);
    globalThis.crypto.getRandomValues(bytes);
    if (sequence === undefined) {
        sequence = BigInt(bytes[1]) << 32n | BigInt(bytes[2]) << 24n | BigInt(bytes[3]) << 16n | BigInt(bytes[4]) << 8n | BigInt(bytes[5]);
    } else {
        if (sequence === MAX_SEQUENCE) throw new RangeError("UUIDv7 generator sequence exhausted");
        sequence++;
    }
    const timestamp = BigInt(effectiveTimestamp);
    for(let index = 5; index >= 0; index--){
        bytes[index] = Number(timestamp >> BigInt((5 - index) * 8)) & 0xff;
    }
    bytes[6] = 0x70 | Number(sequence >> 37n & 0x0fn);
    bytes[7] = Number(sequence >> 29n & 0xffn);
    bytes[8] = 0x80 | Number(sequence >> 23n & 0x3fn);
    bytes[9] = Number(sequence >> 15n & 0xffn);
    bytes[10] = Number(sequence >> 7n & 0xffn);
    bytes[11] = Number((sequence & 0x7fn) << 1n) | bytes[11] & 0x01;
    const hex = Array.from(bytes, (byte)=>byte.toString(16).padStart(2, "0"));
    return `${hex.slice(0, 4).join("")}-${hex.slice(4, 6).join("")}-${hex.slice(6, 8).join("")}-${hex.slice(8, 10).join("")}-${hex.slice(10).join("")}`;
}
export function formatThrownValue(value) {
    if (value instanceof Error) return value.message || value.name;
    if (typeof value === "string") return value;
    return String(value);
}
export function extractDiagnosticError(error) {
    if (!(error instanceof Error)) return {
        name: "ThrownValue",
        message: formatThrownValue(error)
    };
    const code = error.code;
    return {
        name: error.name || undefined,
        message: error.message || error.name,
        stack: error.stack,
        code: typeof code === "string" || typeof code === "number" ? code : undefined
    };
}
export function createAssistantMessageDiagnostic(type, error, details) {
    return {
        type,
        timestamp: Date.now(),
        error: extractDiagnosticError(error),
        details
    };
}
export function appendAssistantMessageDiagnostic(message, diagnostic) {
    message.diagnostics = [
        ...message.diagnostics ?? [],
        diagnostic
    ];
}
