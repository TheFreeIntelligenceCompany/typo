import * as fs from "node:fs";
import * as path from "node:path";
import {
	getApiProvider,
	getSupportedThinkingLevels,
} from "@earendil-works/pi-ai/compat";

const caseFile = process.env.PI_MODEL_CASE_FILE;
const logFile = process.env.PI_MODEL_LOG;
const spec = caseFile ? JSON.parse(fs.readFileSync(caseFile, "utf-8")) : { ops: [] };

function log(value: unknown) {
	if (logFile) fs.appendFileSync(logFile, JSON.stringify(value) + "\n");
}

function agentFile(name: string) {
	return path.join(process.env.PI_CODING_AGENT_DIR ?? "", name);
}

function writeModels(models: unknown) {
	fs.writeFileSync(agentFile("models.json"), JSON.stringify({ providers: models }));
}

function textOf(content: unknown): string {
	if (typeof content === "string") return content;
	if (!Array.isArray(content)) return "";
	return content
		.filter((block) => block && typeof block === "object" && (block as any).type === "text")
		.map((block) => String((block as any).text ?? ""))
		.join("");
}

function projectProviderConfig(config: any) {
	if (!config) return config;
	const { streamSimple, refreshModels, oauth, ...rest } = config;
	return {
		...rest,
		...(streamSimple !== undefined && { streamSimple: typeof streamSimple }),
		...(refreshModels !== undefined && { refreshModels: typeof refreshModels }),
		...(oauth !== undefined && { oauth: { name: oauth.name, isSubscription: oauth.isSubscription } }),
	};
}

function sseBody(url: string, model: string) {
	if (url.includes("/messages")) {
		const events = [
			{ type: "message_start", message: { id: "m1", model, usage: { input_tokens: 5, output_tokens: 1 } } },
			{ type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
			{ type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "ok" } },
			{ type: "content_block_stop", index: 0 },
			{ type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 3 } },
			{ type: "message_stop" },
		];
		return events.map((event) => `event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`).join("");
	}
	return (
		`data: ${JSON.stringify({ id: "c1", model, choices: [{ delta: { content: "ok" }, finish_reason: "stop" }] })}\n\n` +
		"data: [DONE]\n\n"
	);
}

async function main(pi: any, ctx: any) {
	const registry = ctx.modelRegistry;
	const out: Record<string, unknown> = {};
	try {
		for (const op of spec.ops ?? []) {
			switch (op.op) {
				case "snapshot": {
					out[op.as ?? op.provider] = registry.getAll().filter((model: any) => model.provider === op.provider);
					break;
				}
				case "find": {
					out[op.as ?? `${op.provider}.${op.id}`] = registry.find(op.provider, op.id) ?? null;
					break;
				}
				case "findOfType": {
					out[op.as ?? `${op.provider}.${op.id}`] =
						registry.findOfType(op.type, op.provider, op.id) ?? null;
					break;
				}
				case "getError": {
					out[op.as ?? "error"] = registry.getError() ?? null;
					break;
				}
				case "writeModels": {
					writeModels(op.models);
					break;
				}
				case "writeFile": {
					fs.writeFileSync(op.path, op.content ?? "");
					break;
				}
				case "readFile": {
					out[op.as ?? "file"] = fs.readFileSync(op.path, "utf-8").trimEnd();
					break;
				}
				case "setEnv": {
					process.env[op.name] = op.value;
					break;
				}
				case "deleteEnv": {
					delete process.env[op.name];
					break;
				}
				case "refresh": {
					const result = await registry.refresh();
					out[op.as ?? "refresh"] = {
						aborted: result.aborted,
						errors: [...result.errors].map(([provider, error]: [string, Error]) => [provider, error.message]),
					};
					break;
				}
				case "registerProvider": {
					try {
						registry.registerProvider(op.name, op.config);
						out[op.as ?? "register"] = { ok: true };
					} catch (error) {
						out[op.as ?? "register"] = { ok: false, error: (error as Error).message };
						if (!op.catch) throw error;
					}
					break;
				}
				case "unregisterProvider": {
					registry.unregisterProvider(op.name);
					break;
				}
				case "getRegisteredProviderConfig": {
					out[op.as ?? "config"] = projectProviderConfig(registry.getRegisteredProviderConfig(op.provider)) ?? null;
					break;
				}
				case "getRegisteredProviderIds": {
					out[op.as ?? "ids"] = [...registry.getRegisteredProviderIds()].filter(
						(id: string) => id !== "llama.cpp",
					);
					break;
				}
				case "getProviderDisplayName": {
					out[op.as ?? op.provider] = registry.getProviderDisplayName(op.provider);
					break;
				}
				case "getProviderAuthStatus": {
					out[op.as ?? op.provider] = registry.getProviderAuthStatus(op.provider);
					break;
				}
				case "getApiKeyForProvider": {
					out[op.as ?? op.provider] = (await registry.getApiKeyForProvider(op.provider)) ?? null;
					break;
				}
				case "getApiKeyAndHeaders": {
					const model =
						op.model ??
						(op.mutateModel
							? { ...registry.getAll()[0], ...op.mutateModel }
							: registry.find(op.provider, op.id));
					if (!model) {
						out[op.as ?? "auth"] = { missingModel: true };
					} else {
						out[op.as ?? "auth"] = await registry.getApiKeyAndHeaders(model);
					}
					break;
				}
				case "getAvailable": {
					const available = registry.getAvailable();
					out[op.as ?? "available"] = op.provider
						? available.filter((model: any) => model.provider === op.provider)
						: available;
					break;
				}
				case "getSupportedThinkingLevels": {
					const model = registry.find(op.provider, op.id);
					out[op.as ?? "levels"] = model ? getSupportedThinkingLevels(model) : null;
					break;
				}
				case "request": {
					const model = registry.find(op.provider, op.id);
					if (!model) throw new Error(`missing model ${op.provider}/${op.id}`);
					const requests: any[] = [];
					const fetchStub = async (url: string, init: any = {}) => {
						requests.push({
							url: String(url),
							method: init.method ?? "GET",
							headers: Object.fromEntries(new Headers(init.headers).entries()),
							body: typeof init.body === "string" ? init.body : null,
						});
						return new Response(sseBody(String(url), model.id), {
							status: 200,
							headers: { "content-type": "text/event-stream" },
						});
					};
					const stream = registry.streamSimple(
						model,
						{
							messages: [
								{ role: "user", content: [{ type: "text", text: "request-time probe" }], timestamp: 0 },
							],
						},
						{ ...(op.options ?? {}), ...(!op.loopback && { fetch: fetchStub }) },
					);
					let final: any = undefined;
					let streamError: string | undefined;
					try {
						for await (const _event of stream) {
							// Consume the stream so the provider finishes its request.
						}
						final = await stream.result();
					} catch (error) {
						streamError = (error as Error).message;
					}
					out[op.as ?? "request"] = {
						requests,
						text: final ? textOf(final.content) : null,
						stopReason: final?.stopReason ?? null,
						error: streamError ?? final?.errorMessage ?? null,
					};
					break;
				}
				case "oauthDisplay": {
					registry.registerProvider("oauth-provider", {
						baseUrl: "https://provider.test/v1",
						api: "openai-completions",
						oauth: {
							name: "OAuth Provider",
							login: async () => ({ access: "access", refresh: "refresh", expires: Date.now() + 60_000 }),
							refreshToken: async (credentials: any) => credentials,
							getApiKey: (credentials: any) => credentials.access,
						},
						models: [
							{
								id: "demo-model",
								name: "Demo Model",
								reasoning: false,
								input: ["text"],
								cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
								contextWindow: 128000,
								maxTokens: 4096,
							},
						],
					});
					out.oauthDisplay = registry.getProviderDisplayName("oauth-provider");
					break;
				}
				case "oauthAnthropic": {
					registry.registerProvider("anthropic", {
						oauth: {
							name: "Custom Anthropic OAuth",
							login: async () => ({
								access: "custom-access-token",
								refresh: "custom-refresh-token",
								expires: Date.now() + 60_000,
							}),
							refreshToken: async (credentials: any) => credentials,
							getApiKey: (credentials: any) => credentials.access,
						},
					});
					out.beforeUnregister = registry.getRegisteredProviderConfig("anthropic")?.oauth?.name ?? null;
					registry.unregisterProvider("anthropic");
					out.afterUnregister = registry.getRegisteredProviderConfig("anthropic") ?? null;
					break;
				}
				case "failedStream": {
					try {
						registry.registerProvider("broken-provider", {
							streamSimple: () => {
								throw new Error("should not run");
							},
						});
						out.registerError = null;
					} catch (error) {
						out.registerError = (error as Error).message;
					}
					break;
				}
				case "failedModels": {
					registry.registerProvider("demo-provider", {
						baseUrl: "https://provider.test/v1",
						apiKey: "test-key",
						api: "openai-completions",
						models: [
							{
								id: "demo-model",
								name: "Demo Model",
								reasoning: false,
								input: ["text"],
								cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
								contextWindow: 128000,
								maxTokens: 4096,
							},
						],
					});
					out.beforeFailedRegister = Boolean(registry.find("demo-provider", "demo-model"));
					try {
						registry.registerProvider("demo-provider", {
							baseUrl: "https://provider.test/v2",
							apiKey: "test-key",
							models: [
								{
									id: "broken-model",
									name: "Broken Model",
									reasoning: false,
									input: ["text"],
									cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
									contextWindow: 128000,
									maxTokens: 4096,
								},
							],
						});
						out.failedRegisterError = null;
					} catch (error) {
						out.failedRegisterError = (error as Error).message;
					}
					out.afterFailedRegister = Boolean(registry.find("demo-provider", "demo-model"));
					const refreshed = await registry.refresh();
					out.refresh = { aborted: refreshed.aborted };
					out.afterRefresh = Boolean(registry.find("demo-provider", "demo-model"));
					break;
				}
				case "streamOverlay": {
					registry.registerProvider("stream-override-provider", {
						api: "openai-completions",
						streamSimple: () => {
							throw new Error("custom streamSimple override");
						},
					});
					const openAiModel = {
						id: "test-openai-model",
						name: "Test OpenAI Model",
						api: "openai-completions",
						provider: "openai",
						baseUrl: "https://api.openai.com/v1",
						reasoning: false,
						input: ["text"],
						cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
						contextWindow: 128000,
						maxTokens: 4096,
					};
					const emptyContext = { messages: [] };
					const probe = async () => {
						try {
							const provider = getApiProvider("openai-completions");
							const stream = provider?.streamSimple(openAiModel as any, emptyContext as any, {
								apiKey: "probe-key",
								fetch: async (url: string) =>
									new Response(sseBody(String(url), "probe"), {
										status: 200,
										headers: { "content-type": "text/event-stream" },
									}),
							} as any);
							for await (const _event of stream ?? []) {
								// Consume the built-in stream without touching the network.
							}
							await stream?.result?.();
							return null;
						} catch (error) {
							return (error as Error).message;
						}
					};
					out.beforeError = await probe();
					registry.unregisterProvider("stream-override-provider");
					out.afterError = await probe();
					break;
				}
				case "storedEnvAuth": {
					const model = registry.getAll().find((entry: any) => entry.provider === "cloudflare-ai-gateway");
					out.auth = model ? await registry.getApiKeyAndHeaders(model) : { missingModel: true };
					break;
				}
				default:
					throw new Error(`unknown op ${op.op}`);
			}
		}
		log({ op: "result", out });
	} catch (error) {
		log({ op: "error", error: (error as Error).message, stack: (error as Error).stack });
	}
	log({ op: "case_done" });
	ctx.shutdown();
}

export default function (pi: any) {
	pi.on("session_start", async (_event: any, ctx: any) => {
		await main(pi, ctx);
	});
}
