// Exercises the `@earendil-works/pi-ai/api/openai-codex-responses` subpath and
// its three WebSocket debug accessors through the public extension SDK.
//
// The official Pi binary resolves this subpath from the real `@earendil-works/pi-ai`
// package installed next to this fixture, while the Rust port resolves it to the
// host shim that drives the native WebSocket transport. Both binaries therefore
// run identical scenario code; the loopback server records which transport was
// actually used and the Python driver compares the reported counters.
import * as fs from "node:fs";
import {
	getOpenAICodexWebSocketDebugStats,
	resetOpenAICodexWebSocketDebugStats,
	closeOpenAICodexWebSocketSessions,
	stream,
	streamSimple,
} from "@earendil-works/pi-ai/api/openai-codex-responses";

const BASE_URL = process.env.CODEX_DEBUG_BASE_URL!;
const TOKEN = process.env.CODEX_DEBUG_TOKEN!;
const TOKEN_SECOND_ACCOUNT = process.env.CODEX_DEBUG_TOKEN_SECOND_ACCOUNT!;
const PROVIDER = "codex-loopback";
const PROVIDER_SECOND = "codex-loopback-alt";
const MODEL_ID = "codex-mini";

type Record_ = { label: string; value: unknown };

function message(text: string): any {
	return {role: "user", content: [{type: "text", text}], timestamp: Date.now()};
}

function context(text: string, extra: any[] = []): any {
	return {messages: [...extra, message(text)]};
}

function snapshot(sessionId: string): unknown {
	const stats = getOpenAICodexWebSocketDebugStats(sessionId);
	return stats === undefined ? null : stats;
}

function textOf(output: any): string {
	return (output?.content ?? [])
		.filter((block: any) => block.type === "text")
		.map((block: any) => block.text)
		.join("");
}

function toolResult(call: any, text: string): any {
	return {
		role: "toolResult",
		toolCallId: call.id,
		toolName: call.name,
		content: [{type: "text", text}],
		timestamp: Date.now(),
	};
}

function toolCallOf(output: any): any {
	const call = (output?.content ?? []).find((block: any) => block.type === "toolCall");
	if (!call) throw new Error(`expected a tool call: ${JSON.stringify(output?.content)}`);
	return call;
}

async function collect(result: any): Promise<any> {
	const events: any[] = [];
	for await (const event of result) events.push(event);
	const done = events.at(-1);
	if (!done || done.type !== "done") throw new Error(`stream did not finish: ${JSON.stringify(done)}`);
	return done.message;
}

async function run(method: "stream" | "streamSimple", model: any, text: string, options: any, extra: any[] = []) {
	const call = method === "stream" ? stream : streamSimple;
	return collect(call(model, context(text, extra) as any, options));
}

async function runToError(method: "stream" | "streamSimple", model: any, text: string, options: any) {
	const call = method === "stream" ? stream : streamSimple;
	const events: any[] = [];
	for await (const event of call(model, context(text) as any, options)) events.push(event);
	const last = events.at(-1);
	if (last?.type !== "error") throw new Error(`stream did not fail: ${JSON.stringify(last)}`);
	return last.error;
}

export default function extension(pi: any) {
	const model = (name: string) => ({
		id: MODEL_ID,
		name,
		input: ["text"],
		reasoning: false,
		contextWindow: 8192,
		maxTokens: 512,
		cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0},
	});
	for (const [provider, name] of [
		[PROVIDER, "Codex Mini"],
		[PROVIDER_SECOND, "Codex Mini Alt"],
	] as const) {
		pi.registerProvider(provider, {
			api: "openai-codex-responses",
			baseUrl: BASE_URL,
			apiKey: TOKEN,
			models: [model(name)],
		});
	}

	pi.on("session_start", async (_event: any, ctx: any) => {
		const records: Record_[] = [];
		const record = (label: string, value: unknown) =>
			records.push({label, value: value === undefined ? null : value});
		const model = ctx.modelRegistry.find(PROVIDER, MODEL_ID);
		const modelSecond = ctx.modelRegistry.find(PROVIDER_SECOND, MODEL_ID);
		if (!model) throw new Error(`model registry has no ${PROVIDER}/${MODEL_ID}`);
		if (!modelSecond) throw new Error(`model registry has no ${PROVIDER_SECOND}/${MODEL_ID}`);
		try {
			record("unknown-session", getOpenAICodexWebSocketDebugStats("never-used"));

			// Cold connection: one full-context request, no continuation.
			record("cold-before", snapshot("cold"));
			await run("stream", model, "[scenario:cold] hello", {apiKey: TOKEN, sessionId: "cold"});
			record("cold-after", snapshot("cold"));

			// `streamSimple` with an explicit auto transport forwards provider
			// events and, like upstream, counts the request as cached-context.
			const autoEvents: unknown[] = [];
			record("auto-before", snapshot("auto"));
			const auto = await run("streamSimple", model, "[scenario:auto] text", {
				apiKey: TOKEN,
				sessionId: "auto",
				transport: "auto",
				onProviderStreamEvent: (event: any) => autoEvents.push(event?.type),
			});
			record("auto-event-types", autoEvents);
			record("auto-after", snapshot("auto"));
			record("auto-text", textOf(auto));

			// Two turns on one session reuse the socket and send only the delta.
			record("delta-before", snapshot("delta"));
			const deltaFirst = "[scenario:delta] first";
			const first = await run("stream", model, deltaFirst, {
				apiKey: TOKEN,
				sessionId: "delta",
				transport: "websocket-cached",
			});
			record("delta-after-first", snapshot("delta"));
			const second = await run(
				"stream",
				model,
				"[scenario:delta] second",
				{apiKey: TOKEN, sessionId: "delta", transport: "websocket-cached"},
				[message(deltaFirst), first, toolResult(toolCallOf(first), "[scenario:delta] result")],
			);
			record("delta-after-second", snapshot("delta"));
			record("delta-second-text", textOf(second));

			// A refused upgrade falls back to SSE and pins the session to it until reset.
			record("fallback-before", snapshot("refuse"));
			const refused = await run("stream", model, "[scenario:refuse] first", {
				apiKey: TOKEN,
				sessionId: "refuse",
			});
			record("fallback-after-failure", snapshot("refuse"));
			const suppressed = await run("stream", model, "[scenario:refuse] second", {
				apiKey: TOKEN,
				sessionId: "refuse",
			}, [refused]);
			record("fallback-after-suppressed", snapshot("refuse"));
			record("fallback-suppressed-text", textOf(suppressed));
			// Resetting clears the counters and the permanent fallback.
			resetOpenAICodexWebSocketDebugStats("refuse");
			record("fallback-after-reset", snapshot("refuse"));
			await run("stream", model, "[scenario:refuse] third", {apiKey: TOKEN, sessionId: "refuse"});
			record("fallback-after-recovery", snapshot("refuse"));

			// A WebSocket that never opens falls back to SSE after the configured
			// connect timeout without recording a WebSocket request.
			const connectTimeout = await run("stream", model, "[scenario:connect-timeout] text", {
				apiKey: TOKEN,
				sessionId: "connect-timeout",
				transport: "auto",
				websocketConnectTimeoutMs: 100,
				timeoutMs: 2000,
			});
			record("connect-timeout-after", snapshot("connect-timeout"));
			record("connect-timeout-text", textOf(connectTimeout));

			// Idle before the first event: request counted, then SSE fallback.
			const idleBefore = await run("stream", model, "[scenario:idle-before] text", {
				apiKey: TOKEN,
				sessionId: "idle-before",
				transport: "auto",
				timeoutMs: 150,
			});
			record("idle-before-after", snapshot("idle-before"));
			record("idle-before-text", textOf(idleBefore));

			// Idle after output starts: an error is returned and no HTTP fallback
			// is attempted, but the session still records the transport failure.
			const idleAfter = await runToError("stream", model, "[scenario:idle-after] text", {
				apiKey: TOKEN,
				sessionId: "idle-after",
				transport: "auto",
				timeoutMs: 150,
			});
			record("idle-after-error", idleAfter.errorMessage);
			record("idle-after-after", snapshot("idle-after"));

			// Closing drops the cached socket, so the next request reconnects.
			await run("stream", model, "[scenario:close] first", {apiKey: TOKEN, sessionId: "close"});
			closeOpenAICodexWebSocketSessions("close");
			record("close-after-close", snapshot("close"));
			await run("stream", model, "[scenario:close] second", {apiKey: TOKEN, sessionId: "close"});
			record("close-after-reconnect", snapshot("close"));

			// One session, two accounts: separate sockets per account id.
			await run("stream", model, "[scenario:accounts] first", {apiKey: TOKEN, sessionId: "accounts"});
			await run("stream", model, "[scenario:accounts] second", {
				apiKey: TOKEN_SECOND_ACCOUNT,
				sessionId: "accounts",
			});
			await run("stream", model, "[scenario:accounts] third", {apiKey: TOKEN, sessionId: "accounts"});
			record("accounts-after", snapshot("accounts"));

			// Explicit SSE never touches the WebSocket counters.
			await run("stream", model, "[scenario:sse] text", {
				apiKey: TOKEN,
				sessionId: "sse",
				transport: "sse",
			});
			record("sse-after", snapshot("sse"));

			// cacheRetention "none" disables the session cache: each call creates
			// and closes its own one-shot socket and no counters are recorded.
			for (const text of ["first", "second"]) {
				await run("stream", model, `[scenario:no-cache] ${text}`, {
					apiKey: TOKEN,
					sessionId: "no-cache",
					cacheRetention: "none",
				});
			}
			record("no-cache-after", snapshot("no-cache"));

			// A missing server-side continuation is retried once with full context.
			const retryFirstText = "[scenario:retry-not-found] first";
			const retryFirst = await run("stream", model, retryFirstText, {
				apiKey: TOKEN,
				sessionId: "retry",
				transport: "websocket-cached",
			});
			const retrySecond = await run(
				"stream",
				model,
				"[scenario:retry-not-found] second",
				{apiKey: TOKEN, sessionId: "retry", transport: "websocket-cached"},
				[
					message(retryFirstText),
					retryFirst,
					toolResult(toolCallOf(retryFirst), "[scenario:retry-not-found] result"),
				],
			);
			record("retry-after", snapshot("retry"));
			record("retry-second-text", textOf(retrySecond));

			// The same retry path can recover through SSE after the replacement
			// WebSocket fails, and still reports the failed native attempt.
			const retrySseFirstText = "[scenario:retry-sse] first";
			const retrySseFirst = await run("stream", model, retrySseFirstText, {
				apiKey: TOKEN,
				sessionId: "retry-sse",
				transport: "websocket-cached",
			});
			const retrySseSecond = await run(
				"stream",
				model,
				"[scenario:retry-sse] second",
				{apiKey: TOKEN, sessionId: "retry-sse", transport: "websocket-cached"},
				[
					message(retrySseFirstText),
					retrySseFirst,
					toolResult(toolCallOf(retrySseFirst), "[scenario:retry-sse] result"),
				],
			);
			record("retry-sse-after", snapshot("retry-sse"));
			record("retry-sse-second-text", textOf(retrySseSecond));

			// streamSimple shares the same transport and counters.
			await run("streamSimple", model, "[scenario:simple] text", {apiKey: TOKEN, sessionId: "simple"});
			record("simple-after", snapshot("simple"));

			// Two providers keep independent sessions and counters.
			await run("stream", model, "[scenario:provider-a] text", {
				apiKey: TOKEN,
				sessionId: "provider-a",
			});
			record("provider-a-after", snapshot("provider-a"));
			await run("stream", modelSecond, "[scenario:provider-b] text", {
				apiKey: TOKEN,
				sessionId: "provider-b",
			});
			record("provider-b-after", snapshot("provider-b"));

			// Closing with no session id drops every cached socket without
			// clearing counters, so the next provider request reconnects.
			closeOpenAICodexWebSocketSessions();
			await run("stream", model, "[scenario:provider-a] after close-all", {
				apiKey: TOKEN,
				sessionId: "provider-a",
			});
			record("close-all-after-reconnect", snapshot("provider-a"));

			resetOpenAICodexWebSocketDebugStats();
			record("reset-all-cold", snapshot("cold"));
			record("reset-all-delta", snapshot("delta"));
			record("reset-all-retry", snapshot("retry"));
			record("reset-all-idle-before", snapshot("idle-before"));
			record("reset-all-idle-after", snapshot("idle-after"));
		} catch (error) {
			record("error", error instanceof Error ? `${error.name}: ${error.message}` : String(error));
		}
		const report = process.env.CODEX_DEBUG_REPORT;
		if (report) fs.writeFileSync(report, JSON.stringify({records}, null, 2));
		ctx.shutdown();
	});
}
