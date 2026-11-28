import * as fs from "node:fs";
import { createRequire, syncBuiltinESMExports } from "node:module";
import {
	type AssistantMessage,
	type AssistantMessageEvent,
	type AssistantMessageFrame,
	type Model,
	AssistantMessageFrameEncoder,
	openAIResponsesApi,
	reduceAssistantMessageFrames,
} from "@earendil-works/pi-ai";

// This extension replays packages/ai/test/assistant-message-frame.test.ts
// through the public @earendil-works/pi-ai module. It deliberately uses a
// small local matcher implementation instead of vitest; the titles, event
// data and assertions are otherwise the same. The one adapted case uses the
// public openai-responses provider factory because processResponsesStream is
// not exported by either the official or the ported public API.
//
// One additional, non-upstream case streams many deltas and asserts that the
// public encoder does bounded, in-process work. It is reported separately from
// the 20 pinned cases.

type Case = { title: string; source: "upstream" | "cost"; run: () => void | Promise<void> };
const cases: Case[] = [];
const metrics: Record<string, unknown> = {};
function it(title: string, run: () => void | Promise<void>) {
	cases.push({ title, run, source: "upstream" });
}
function itCost(title: string, run: () => void | Promise<void>) {
	cases.push({ title, run, source: "cost" });
}

function show(value: unknown): string {
	try {
		return JSON.stringify(value, (_key, item) => (item === undefined ? "__undefined__" : item));
	} catch {
		return String(value);
	}
}

function deepEqual(actual: any, expected: any): boolean {
	if (Object.is(actual, expected)) return true;
	if (typeof actual !== typeof expected || actual === null || expected === null) return false;
	if (Array.isArray(actual) || Array.isArray(expected)) {
		if (!Array.isArray(actual) || !Array.isArray(expected) || actual.length !== expected.length) return false;
		return actual.every((item, index) => deepEqual(item, expected[index]));
	}
	if (typeof actual !== "object") return false;
	const actualKeys = Object.keys(actual).filter((key) => actual[key] !== undefined);
	const expectedKeys = Object.keys(expected).filter((key) => expected[key] !== undefined);
	if (actualKeys.length !== expectedKeys.length) return false;
	return actualKeys.every(
		(key) => Object.prototype.hasOwnProperty.call(expected, key) && deepEqual(actual[key], expected[key]),
	);
}

function matchObject(actual: any, expected: any): boolean {
	if (expected === null || typeof expected !== "object") return Object.is(actual, expected);
	if (actual === null || typeof actual !== "object") return false;
	if (Array.isArray(expected)) {
		return (
			Array.isArray(actual) &&
			actual.length === expected.length &&
			expected.every((item, index) => matchObject(actual[index], item))
		);
	}
	return Object.keys(expected).every(
		(key) => Object.prototype.hasOwnProperty.call(actual, key) && matchObject(actual[key], expected[key]),
	);
}

function hasPath(value: any, path: string): boolean {
	let current = value;
	for (const part of path.split(".")) {
		if (current === null || current === undefined || !(part in Object(current))) return false;
		current = current[part];
	}
	return current !== undefined;
}

function fail(message: string): never {
	throw new Error(message);
}

function expect(actual: any) {
	const api = {
		toBe(expected: any) {
			if (!Object.is(actual, expected)) fail(`expected ${show(actual)} to be ${show(expected)}`);
		},
		toEqual(expected: any) {
			if (!deepEqual(actual, expected)) fail(`expected ${show(actual)} to equal ${show(expected)}`);
		},
		toMatchObject(expected: any) {
			if (!matchObject(actual, expected)) fail(`expected ${show(actual)} to match ${show(expected)}`);
		},
		toBeUndefined() {
			if (actual !== undefined) fail(`expected ${show(actual)} to be undefined`);
		},
		toHaveProperty(path: string) {
			if (!hasPath(actual, path)) fail(`expected ${show(actual)} to have property ${path}`);
		},
		toThrow(substring?: string) {
			if (typeof actual !== "function") fail(`expected a function, got ${show(actual)}`);
			try {
				actual();
			} catch (error) {
				const message = error instanceof Error ? error.message : String(error);
				if (substring !== undefined && !message.includes(substring)) {
					fail(`expected thrown message ${show(message)} to include ${show(substring)}`);
				}
				return;
			}
			fail("expected function to throw");
		},
	};
	return {
		...api,
		not: {
			toEqual(expected: any) {
				if (deepEqual(actual, expected)) fail(`expected ${show(actual)} not to equal ${show(expected)}`);
			},
			toHaveProperty(path: string) {
				if (hasPath(actual, path)) fail(`expected ${show(actual)} not to have property ${path}`);
			},
			toThrow(substring?: string) {
				if (typeof actual !== "function") fail(`expected a function, got ${show(actual)}`);
				try {
					actual();
				} catch (error) {
					const message = error instanceof Error ? error.message : String(error);
					if (substring === undefined) fail("expected function not to throw");
					fail(`expected thrown message ${show(message)} not to include ${show(substring)}`);
				}
			},
		},
	};
}

function seed(): AssistantMessage {
	return {
		role: "assistant",
		content: [],
		api: "test-api",
		provider: "test-provider",
		model: "test-model",
		usage: {
			input: 0,
			output: 0,
			cacheRead: 0,
			cacheWrite: 0,
			totalTokens: 0,
			cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
		},
		stopReason: "pending",
		timestamp: 1,
	};
}

function frame(encoder: AssistantMessageFrameEncoder, event: AssistantMessageEvent): AssistantMessageFrame {
	const converted = encoder.encode(event);
	if (!converted) throw new Error(`Expected ${event.type} event to produce a frame`);
	return converted;
}

it("uses authoritative text end content and signature", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [frame(encoder, { type: "start", partial })];
	partial.content.push({ type: "text", text: "Hello " });
	frames.push(frame(encoder, { type: "text_start", contentIndex: 0, partial }));
	partial.content[0] = { type: "text", text: "Hello world", textSignature: "sig-text" };
	frames.push(
		frame(encoder, { type: "text_delta", contentIndex: 0, delta: "incorrect", partial }),
		frame(encoder, { type: "text_end", contentIndex: 0, content: "Hello world", partial }),
	);

	expect(frames.at(-1)).toEqual({
		type: "text_end",
		contentIndex: 0,
		content: "Hello world",
		textSignature: "sig-text",
	});
	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([
		{ type: "text", text: "Hello world", textSignature: "sig-text" },
	]);
});

it("preserves provider thinking level from the stream start", () => {
	const partial = seed();
	partial.providerThinkingLevel = "high";
	const encoder = new AssistantMessageFrameEncoder();
	const start = frame(encoder, { type: "start", partial });

	expect(start).toMatchObject({ type: "start", partial: { providerThinkingLevel: "high" } });
	expect(reduceAssistantMessageFrames([start])?.providerThinkingLevel).toBe("high");
});

it("preserves initial and final thinking metadata, including redaction", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [frame(encoder, { type: "start", partial })];
	partial.content.push({
		type: "thinking",
		thinking: "[redacted]",
		thinkingSignature: "encrypted-start",
		redacted: true,
	});
	frames.push(frame(encoder, { type: "thinking_start", contentIndex: 0, partial }));
	partial.content[0] = {
		type: "thinking",
		thinking: "[redacted]",
		thinkingSignature: "encrypted-final",
		redacted: true,
	};
	frames.push(frame(encoder, { type: "thinking_end", contentIndex: 0, content: "[redacted]", partial }));

	expect(frames.at(-1)).toEqual({
		type: "thinking_end",
		contentIndex: 0,
		content: "[redacted]",
		thinkingSignature: "encrypted-final",
		redacted: true,
	});
	expect(reduceAssistantMessageFrames(frames)?.content[0]).toEqual({
		type: "thinking",
		thinking: "[redacted]",
		thinkingSignature: "encrypted-final",
		redacted: true,
	});
});

it("parses unfinished tool JSON once and uses authoritative completed arguments", () => {
	const initialFrames: AssistantMessageFrame[] = [
		{ type: "start", partial: seed() },
		{
			type: "toolcall_start",
			contentIndex: 0,
			toolCall: { type: "toolCall", id: "initial-id", name: "write", arguments: {} },
		},
		{ type: "toolcall_delta", contentIndex: 0, delta: '{"path":"READ' },
	];

	expect(reduceAssistantMessageFrames(initialFrames)?.content[0]).toMatchObject({
		type: "toolCall",
		arguments: { path: "READ" },
	});

	const completeFrames: AssistantMessageFrame[] = [
		...initialFrames,
		{ type: "toolcall_delta", contentIndex: 0, delta: 'ME.md","lines":[1,2]}' },
		{
			type: "toolcall_end",
			contentIndex: 0,
			id: "final-id",
			name: "write_file",
			arguments: { path: "final.md", lines: [3] },
			thoughtSignature: "thought",
			namespace: "files",
		},
	];
	expect(reduceAssistantMessageFrames(completeFrames)?.content[0]).toEqual({
		type: "toolCall",
		id: "final-id",
		name: "write_file",
		arguments: { path: "final.md", lines: [3] },
		thoughtSignature: "thought",
		namespace: "files",
	});
});

it("round-trips OpenAI Responses content supplied only by authoritative end events", async () => {
	const partial = seed();
	partial.api = "openai-responses";
	partial.provider = "openai";
	const model: Model<"openai-responses"> = {
		id: partial.model,
		name: "Test",
		api: "openai-responses",
		provider: "openai",
		baseUrl: "https://api.openai.com/v1",
		reasoning: false,
		input: ["text"],
		cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
		contextWindow: 1000,
		maxTokens: 100,
	};
	const events: any[] = [
		{
			type: "response.output_item.added",
			sequence_number: 0,
			output_index: 0,
			item: { type: "message", id: "msg", role: "assistant", status: "in_progress", content: [] },
		},
		{
			type: "response.output_item.done",
			sequence_number: 1,
			output_index: 0,
			item: {
				type: "message",
				id: "msg",
				role: "assistant",
				status: "completed",
				content: [{ type: "output_text", text: "final text", annotations: [] }],
			},
		},
		{
			type: "response.output_item.added",
			sequence_number: 2,
			output_index: 1,
			item: {
				type: "function_call",
				id: "fc",
				call_id: "call",
				name: "lookup",
				arguments: "",
			},
		},
		{
			type: "response.output_item.done",
			sequence_number: 3,
			output_index: 1,
			item: {
				type: "function_call",
				id: "fc",
				call_id: "call",
				name: "lookup",
				arguments: '{"query":"pi"}',
			},
		},
		{
			type: "response.completed",
			sequence_number: 4,
			response: { id: "response", status: "completed", output: [] },
		},
	];
	const body = events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join("");
	const fetch = async () =>
		new Response(body, { status: 200, headers: { "content-type": "text/event-stream" } });

	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [];
	// Upstream calls the internal processResponsesStream generator directly.
	// The public factory reaches the same provider parser through the runtime's
	// normal stream path; this fake fetch replaces the network response only.
	// The runtime's normal path emits the start event first, so, unlike the
	// internal helper, no manual start frame is seeded here.
	const stream = openAIResponsesApi().streamSimple(model, { messages: [] }, { apiKey: "test", fetch } as any);
	const push = stream.push.bind(stream);
	stream.push = (event: any) => {
		const converted = encoder.encode(event);
		if (converted) frames.push(converted);
		push(event);
	};
	const result = await stream.result();

	expect(reduceAssistantMessageFrames(frames)?.content).toEqual(result.content);
	expect(result.content).toMatchObject([
		{ type: "text", text: "final text" },
		{ type: "toolCall", name: "lookup", arguments: { query: "pi" } },
	]);
});

it("reconciles queued text events against one advanced live partial without duplicate content", () => {
	const partial = seed();
	const events: AssistantMessageEvent[] = [{ type: "start", partial }];
	const text = { type: "text" as const, text: "" };
	partial.content.push(text);
	events.push({ type: "text_start", contentIndex: 0, partial });
	for (const delta of ["Hel", "lo", " ", "world"]) {
		text.text += delta;
		events.push({ type: "text_delta", contentIndex: 0, delta, partial });
	}

	const encoder = new AssistantMessageFrameEncoder();
	const frames = events.flatMap((event) => {
		const encoded = encoder.encode(event);
		return encoded === undefined ? [] : [encoded];
	});

	expect(frames.map((item) => item.type)).toEqual(["start", "text_start"]);
	expect(frames[0]).toMatchObject({ type: "start", partial: { content: [], stopReason: "pending" } });
	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([{ type: "text", text: "Hello world" }]);
});

it("trims only the covered prefix when a start snapshot lands inside a delta", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [frame(encoder, { type: "start", partial })];
	const text = { type: "text" as const, text: "Hel" };
	partial.content.push(text);
	frames.push(frame(encoder, { type: "text_start", contentIndex: 0, partial }));
	expect(encoder.encode({ type: "text_delta", contentIndex: 0, delta: "He", partial })).toBeUndefined();
	const remainder = encoder.encode({ type: "text_delta", contentIndex: 0, delta: "llo", partial });
	if (remainder === undefined) throw new Error("Expected uncovered text delta");
	frames.push(remainder);

	expect(remainder).toEqual({ type: "text_delta", contentIndex: 0, delta: "lo" });
	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([{ type: "text", text: "Hello" }]);
});

it("checkpoints queued tool JSON without replaying covered deltas", () => {
	const partial = seed();
	const toolCall = { type: "toolCall" as const, id: "call", name: "write", arguments: {} };
	const events: AssistantMessageEvent[] = [{ type: "start", partial }];
	partial.content.push(toolCall);
	events.push({ type: "toolcall_start", contentIndex: 0, partial });
	toolCall.arguments = { path: "README.md" };
	events.push(
		{ type: "toolcall_delta", contentIndex: 0, delta: '{"path":"READ', partial },
		{ type: "toolcall_delta", contentIndex: 0, delta: 'ME.md"}', partial },
	);

	const encoder = new AssistantMessageFrameEncoder();
	const frames = events.flatMap((event) => {
		const encoded = encoder.encode(event);
		return encoded === undefined ? [] : [encoded];
	});
	expect(frames.map((item) => item.type)).toEqual(["start", "toolcall_start", "toolcall_checkpoint"]);
	expect(frames.at(-1)).toEqual({
		type: "toolcall_checkpoint",
		contentIndex: 0,
		json: '{"path":"README.md"}',
	});
	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([
		{ type: "toolCall", id: "call", name: "write", arguments: { path: "README.md" } },
	]);
});

it("resumes legacy grammar tool JSON from initial arguments", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [frame(encoder, { type: "start", partial })];
	const toolCall = { type: "toolCall" as const, id: "call", name: "bash", arguments: { input: "a" } };
	partial.content.push(toolCall);
	frames.push(frame(encoder, { type: "toolcall_start", contentIndex: 0, partial }));
	toolCall.arguments = { input: "ab" };
	frames.push(
		frame(encoder, {
			type: "toolcall_delta",
			contentIndex: 0,
			delta: '{"input":"ab',
			partial,
		}),
	);
	toolCall.arguments = { input: "abc" };
	frames.push(
		frame(encoder, {
			type: "toolcall_delta",
			contentIndex: 0,
			delta: 'c"}',
			partial,
		}),
	);

	expect(frames.slice(2)).toEqual([
		{ type: "toolcall_checkpoint", contentIndex: 0, json: '{"input":"ab' },
		{ type: "toolcall_delta", contentIndex: 0, delta: 'c"}' },
	]);
	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([
		{ type: "toolCall", id: "call", name: "bash", arguments: { input: "abc" } },
	]);
});

it("streams tool JSON compactly from an empty argument start", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [frame(encoder, { type: "start", partial })];
	const toolCall = { type: "toolCall" as const, id: "call", name: "bash", arguments: {} };
	partial.content.push(toolCall);
	frames.push(frame(encoder, { type: "toolcall_start", contentIndex: 0, partial }));
	toolCall.arguments = { command: "ls -la /tmp" };
	frames.push(
		frame(encoder, {
			type: "toolcall_delta",
			contentIndex: 0,
			delta: '{"command":"ls -la /tmp"}',
			partial,
		}),
	);

	expect(frames.at(-1)).toEqual({
		type: "toolcall_delta",
		contentIndex: 0,
		delta: '{"command":"ls -la /tmp"}',
	});
	expect(reduceAssistantMessageFrames(frames)?.content[0]).toMatchObject({
		type: "toolCall",
		arguments: { command: "ls -la /tmp" },
	});
});

it("accepts a pre-generation error but rejects success or updates before start", () => {
	const failed = seed();
	failed.stopReason = "error";
	failed.errorMessage = "setup failed";
	expect(
		new AssistantMessageFrameEncoder().encode({ type: "error", reason: "error", error: failed }),
	).toBeUndefined();

	const completed = seed();
	completed.stopReason = "stop";
	expect(() =>
		new AssistantMessageFrameEncoder().encode({ type: "done", reason: "stop", message: completed }),
	).toThrow("done event appears before start");
	expect(() =>
		new AssistantMessageFrameEncoder().encode({
			type: "text_delta",
			contentIndex: 0,
			delta: "x",
			partial: seed(),
		}),
	).toThrow("text_delta event appears before start");
});

it("treats end signature metadata, including absence, as authoritative", () => {
	const frames: AssistantMessageFrame[] = [
		{ type: "start", partial: seed() },
		{
			type: "text_start",
			contentIndex: 0,
			content: { type: "text", text: "", textSignature: "stale-text" },
		},
		{ type: "text_end", contentIndex: 0, content: "" },
		{
			type: "thinking_start",
			contentIndex: 1,
			content: {
				type: "thinking",
				thinking: "",
				thinkingSignature: "stale-thinking",
				redacted: true,
			},
		},
		{ type: "thinking_end", contentIndex: 1, content: "", thinkingSignature: "", redacted: false },
		{
			type: "toolcall_start",
			contentIndex: 2,
			toolCall: {
				type: "toolCall",
				id: "call",
				name: "read",
				arguments: {},
				thoughtSignature: "stale-tool",
				namespace: "stale-namespace",
			},
		},
		{ type: "toolcall_end", contentIndex: 2, id: "call", name: "read", arguments: {} },
	];

	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([
		{ type: "text", text: "" },
		{ type: "thinking", thinking: "", thinkingSignature: "", redacted: false },
		{ type: "toolCall", id: "call", name: "read", arguments: {} },
	]);
});

it("stores authoritative final arguments in toolcall_end frames", () => {
	const partial = seed();
	const toolCall = {
		type: "toolCall" as const,
		id: "call-1",
		name: "read",
		arguments: { path: "README.md" },
		thoughtSignature: "thought",
		namespace: "files",
	};
	partial.content.push(toolCall);

	const encoder = new AssistantMessageFrameEncoder();
	frame(encoder, { type: "start", partial });
	frame(encoder, { type: "toolcall_start", contentIndex: 0, partial });
	const end = frame(encoder, { type: "toolcall_end", contentIndex: 0, toolCall, partial });
	expect(end).toEqual({
		type: "toolcall_end",
		contentIndex: 0,
		id: "call-1",
		name: "read",
		arguments: { path: "README.md" },
		thoughtSignature: "thought",
		namespace: "files",
	});
});

it("whitelists public block fields from provider-shaped partials", () => {
	const partial = seed();
	const text = { type: "text" as const, text: "visible", textSignature: "text-sig", index: 4 };
	const thinking = {
		type: "thinking" as const,
		thinking: "reasoning",
		thinkingSignature: "thinking-sig",
		redacted: false,
		index: 5,
	};
	const toolCall = {
		type: "toolCall" as const,
		id: "call",
		name: "run",
		arguments: { value: 1 },
		thoughtSignature: "tool-sig",
		namespace: "tools",
		partialJson: '{"value":',
		streamIndex: 6,
	};
	partial.content.push(text, thinking, toolCall);
	const partialWithScratch = partial as AssistantMessage & { outputIndex?: number };
	partialWithScratch.outputIndex = 3;

	const encoder = new AssistantMessageFrameEncoder();
	const start = frame(encoder, { type: "start", partial });
	const textStart = frame(encoder, { type: "text_start", contentIndex: 0, partial });
	const thinkingStart = frame(encoder, { type: "thinking_start", contentIndex: 1, partial });
	const toolStart = frame(encoder, { type: "toolcall_start", contentIndex: 2, partial });

	expect(start.type === "start" && start.partial.content).toEqual([]);
	expect(start).not.toHaveProperty("partial.outputIndex");
	expect(textStart).not.toHaveProperty("content.index");
	expect(thinkingStart).not.toHaveProperty("content.index");
	expect(toolStart).not.toHaveProperty("toolCall.partialJson");
	expect(toolStart).not.toHaveProperty("toolCall.streamIndex");
});

it("supports interleaved streams by contentIndex", () => {
	const frames: AssistantMessageFrame[] = [
		{ type: "start", partial: seed() },
		{ type: "text_start", contentIndex: 0, content: { type: "text", text: "" } },
		{
			type: "toolcall_start",
			contentIndex: 1,
			toolCall: { type: "toolCall", id: "call", name: "lookup", arguments: {} },
		},
		{ type: "thinking_start", contentIndex: 2, content: { type: "thinking", thinking: "" } },
		{ type: "text_delta", contentIndex: 0, delta: "answer" },
		{ type: "toolcall_delta", contentIndex: 1, delta: '{"query":"pi"}' },
		{ type: "thinking_delta", contentIndex: 2, delta: "check" },
		{ type: "toolcall_end", contentIndex: 1, id: "call", name: "lookup", arguments: { query: "pi" } },
		{ type: "text_end", contentIndex: 0, content: "answer" },
		{ type: "thinking_end", contentIndex: 2, content: "check" },
	];

	expect(reduceAssistantMessageFrames(frames)?.content).toEqual([
		{ type: "text", text: "answer" },
		{ type: "toolCall", id: "call", name: "lookup", arguments: { query: "pi" } },
		{ type: "thinking", thinking: "check" },
	]);
});

it("snapshots mutable event data and keeps reduction pure", () => {
	const partial = seed();
	partial.diagnostics = [{ type: "test", timestamp: 2, details: { value: "original" } }];
	const encoder = new AssistantMessageFrameEncoder();
	const start = frame(encoder, { type: "start", partial });
	partial.diagnostics[0]!.details!.value = "mutated";
	partial.usage.cost.total = 99;

	partial.content.push({
		type: "toolCall",
		id: "call",
		name: "run",
		arguments: { nested: { value: "original" } },
	});
	const toolStart = frame(encoder, { type: "toolcall_start", contentIndex: 0, partial });
	const sourceTool = partial.content[0];
	if (sourceTool?.type !== "toolCall") throw new Error("Expected source tool call");
	(sourceTool.arguments.nested as Record<string, unknown>).value = "mutated";

	const reduced = reduceAssistantMessageFrames([start, toolStart]);
	expect(reduced?.diagnostics?.[0]?.details?.value).toBe("original");
	expect(reduced?.usage.cost.total).toBe(0);
	expect(reduced?.content[0]).toMatchObject({ arguments: { nested: { value: "original" } } });

	if (reduced?.content[0]?.type !== "toolCall") throw new Error("Expected reduced tool call");
	reduced.content[0].arguments.nested = "changed-output";
	expect(toolStart.type === "toolcall_start" && toolStart.toolCall.arguments.nested).toEqual({
		value: "original",
	});
});

it("omits terminal events because settlement is separate", () => {
	const message = seed();
	const completed = new AssistantMessageFrameEncoder();
	completed.encode({ type: "start", partial: message });
	message.stopReason = "stop";
	expect(completed.encode({ type: "done", reason: "stop", message })).toBeUndefined();
	message.stopReason = "error";
	message.errorMessage = "failed";
	expect(
		new AssistantMessageFrameEncoder().encode({ type: "error", reason: "error", error: message }),
	).toBeUndefined();
});

it("returns undefined when there is no start frame", () => {
	expect(reduceAssistantMessageFrames([])).toBeUndefined();
	expect(reduceAssistantMessageFrames([{ type: "text_delta", contentIndex: 0, delta: "x" }])).toBeUndefined();
});

it("rejects frames before start, wrong block kinds, duplicate ends, and index gaps", () => {
	expect(() =>
		reduceAssistantMessageFrames([
			{ type: "text_delta", contentIndex: 0, delta: "x" },
			{ type: "start", partial: seed() },
		]),
	).toThrow("before the start frame");
	expect(() =>
		reduceAssistantMessageFrames([
			{ type: "start", partial: seed() },
			{
				type: "toolcall_start",
				contentIndex: 0,
				toolCall: { type: "toolCall", id: "call", name: "run", arguments: {} },
			},
			{ type: "text_delta", contentIndex: 0, delta: "wrong" },
		]),
	).toThrow("expected text block");
	expect(() =>
		reduceAssistantMessageFrames([
			{ type: "start", partial: seed() },
			{ type: "text_start", contentIndex: 0, content: { type: "text", text: "" } },
			{ type: "text_end", contentIndex: 0, content: "" },
			{ type: "text_end", contentIndex: 0, content: "" },
		]),
	).toThrow("follows the end");
	expect(() =>
		reduceAssistantMessageFrames([
			{ type: "start", partial: seed() },
			{ type: "text_start", contentIndex: 1, content: { type: "text", text: "" } },
		]),
	).toThrow("would leave a gap");
});

it("rejects conversion events whose contentIndex points to the wrong block kind", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	encoder.encode({ type: "start", partial });
	partial.content.push({ type: "thinking", thinking: "" });
	expect(() => encoder.encode({ type: "text_start", contentIndex: 0, partial })).toThrow(
		"text_start event points to thinking block",
	);
});

// The public frame helper must encode in process. Patching the builtin module
// exports around the measured loop catches a facade that re-enters a CLI or
// spawns a worker per event, which is exactly what this case replaced.
function guardSubprocesses() {
	const require = createRequire(`${process.cwd()}/assistant-message-frames-guard.cjs`);
	const childProcess = require("node:child_process");
	const names = ["execFileSync", "execSync", "spawnSync", "execFile", "exec", "spawn", "fork"];
	const calls: string[] = [];
	const originals = new Map<string, any>();
	for (const name of names) {
		originals.set(name, childProcess[name]);
		childProcess[name] = () => {
			calls.push(name);
			throw new Error(`assistant message frame helper spawned a subprocess through ${name}`);
		};
	}
	syncBuiltinESMExports();
	return {
		calls,
		restore() {
			for (const name of names) childProcess[name] = originals.get(name);
			syncBuiltinESMExports();
		},
	};
}

itCost("encodes and reduces a many-delta stream with bounded incremental work", () => {
	const partial = seed();
	const encoder = new AssistantMessageFrameEncoder();
	const frames: AssistantMessageFrame[] = [frame(encoder, { type: "start", partial })];
	const text = { type: "text" as const, text: "" };
	partial.content.push(text);
	frames.push(frame(encoder, { type: "text_start", contentIndex: 0, partial }));

	// A live provider keeps mutating one shared partial. The public encoder must
	// emit only each new delta, not replay or retain the growing stream.
	const deltas = 20000;
	const guard = guardSubprocesses();
	let emitted = 0;
	let longestFrameDelta = 0;
	let longestDelta = 0;
	const heapBefore = process.memoryUsage().heapUsed;
	const encodeStarted = performance.now();
	try {
		for (let index = 0; index < deltas; index++) {
			const delta = `chunk-${index};`;
			text.text += delta;
			longestDelta = Math.max(longestDelta, delta.length);
			const encoded = encoder.encode({ type: "text_delta", contentIndex: 0, delta, partial });
			if (encoded === undefined) continue;
			if (encoded.type !== "text_delta") fail(`expected a text_delta frame, got ${encoded.type}`);
			frames.push(encoded);
			emitted += encoded.delta.length;
			longestFrameDelta = Math.max(longestFrameDelta, encoded.delta.length);
		}
	} finally {
		guard.restore();
	}
	const encodeMs = performance.now() - encodeStarted;
	const reduceStarted = performance.now();
	const reduced = reduceAssistantMessageFrames(frames);
	const reduceMs = performance.now() - reduceStarted;
	const heapDeltaBytes = process.memoryUsage().heapUsed - heapBefore;

	if (reduced?.content[0]?.type !== "text") fail("expected one reduced text block");
	if (reduced.content[0].text !== text.text) {
		fail(`reduced text has ${reduced.content[0].text.length} of ${text.text.length} characters`);
	}
	if (emitted !== text.text.length) {
		fail(`frame deltas carried ${emitted} characters for ${text.text.length} characters of content`);
	}
	if (longestFrameDelta > longestDelta) {
		fail(`a frame carried ${longestFrameDelta} characters for a ${longestDelta}-character delta`);
	}
	if (guard.calls.length > 0) {
		fail(`the frame helper spawned a subprocess: ${guard.calls.join(", ")}`);
	}
	const totalMs = encodeMs + reduceMs;
	if (totalMs > 10000) {
		fail(`${deltas} deltas took ${Math.round(totalMs)} ms, beyond the 10000 ms bounded-work budget`);
	}
	if (heapDeltaBytes > 256 * 1024 * 1024) {
		fail(`streaming ${deltas} deltas retained ${Math.round(heapDeltaBytes / 1048576)} MiB of heap`);
	}

	Object.assign(metrics, {
		deltas,
		characters: text.text.length,
		frames: frames.length,
		emittedCharacters: emitted,
		longestDelta,
		longestFrameDelta,
		encodeMs: Math.round(encodeMs * 100) / 100,
		reduceMs: Math.round(reduceMs * 100) / 100,
		heapDeltaBytes,
		subprocessCalls: guard.calls.length,
	});
});

export default function (pi: any) {
	pi.on("session_start", async (_event: any, ctx: any) => {
		const report = process.env.AMF_REPORT;
		const results: any[] = [];
		for (const testCase of cases) {
			const started = Date.now();
			try {
				await testCase.run();
				results.push({
					title: testCase.title,
					source: testCase.source,
					status: "pass",
					ms: Date.now() - started,
				});
			} catch (error) {
				results.push({
					title: testCase.title,
					source: testCase.source,
					status: "fail",
					ms: Date.now() - started,
					error: error instanceof Error ? error.message : String(error),
					stack: error instanceof Error ? error.stack : undefined,
				});
			}
		}
		const body = {
			cases: results,
			metrics,
			summary: {
				total: results.length,
				passed: results.filter((result) => result.status === "pass").length,
				failed: results.filter((result) => result.status === "fail").length,
			},
		};
		if (report) fs.writeFileSync(report, JSON.stringify(body, null, 2));
		ctx.shutdown();
	});
}
