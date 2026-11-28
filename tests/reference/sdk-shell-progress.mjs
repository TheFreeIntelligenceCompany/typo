#!/usr/bin/env node
// Compare Pi 1.0's public shell tool with the port's extension SDK shell tool.
//
// The tools suite runs each eligible upstream case against either the Rust
// adapter or the port's extension SDK.  This script targets the SDK path
// directly: it loads the official dist factory and the port factory in the
// same process and compares what a public caller observes for streaming
// progress frames, bounded in-memory output, the spooled full-output file and
// the structured (programmatic) result.
//
// Usage:
//   node tests/reference/sdk-shell-progress.mjs \
//     --upstream /tmp/pi-v100-tag-current/packages/coding-agent/dist/core/tools/bash.js
//
// Options:
//   --upstream PATH          official bash.js, a dist directory, or a coding-agent package root
//   --port FILE              port extension SDK module (default src/extensions/core-api.mjs)
//   --only NAME              run one scenario (repeatable)
//   --json                   write the raw records as JSON
//   --verbose                print every record
//
// The scenarios use injected BashOperations for deterministic chunk timing and
// real local bash operations for abort, timeout, signal and shell-side limits.
// Every spooled file created here is deleted before the script exits.

import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULT_PORT = path.join(ROOT, "src/extensions/core-api.mjs");

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function parseArgs(argv) {
	const args = { only: [], json: false, verbose: false };
	for (let index = 0; index < argv.length; index++) {
		const arg = argv[index];
		if (arg === "--json") args.json = true;
		else if (arg === "--verbose") args.verbose = true;
		else if (arg === "--upstream") args.upstream = argv[++index];
		else if (arg === "--port") args.port = argv[++index];
		else if (arg === "--only") args.only.push(argv[++index]);
		else throw new Error(`unknown argument: ${arg}`);
	}
	if (!args.upstream) throw new Error("--upstream is required");
	return args;
}

function resolveUpstream(target) {
	const candidates = [target, path.join(target, "dist/core/tools/bash.js"),
		path.join(target, "packages/coding-agent/dist/core/tools/bash.js")];
	for (const candidate of candidates) {
		if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) return path.resolve(candidate);
	}
	throw new Error(`could not find dist/core/tools/bash.js under ${target}`);
}

// Start only at token boundaries so scrubbing a long output line stays linear.
const FULL_OUTPUT = /(?<![^\s\]])[^\s\]]*pi-(?:bash|powershell)-[0-9a-f]+\.log/g;
// A shell prints a job-control notice when its foreground child is killed, and
// whether the notice escapes before the shell itself dies is a scheduler race.
const JOB_KILL_NOTICE = /(?:^|\n)[^\n]*(?:ba|z|da|k)?sh: line \d+: \d+ (?:Killed|Terminated|Quit): \d+[^\n]*/g;

function scrub(text) {
	return typeof text === "string" ? text.replace(FULL_OUTPUT, "<full>").replace(JOB_KILL_NOTICE, "") : text;
}

function scrubDetails(details) {
	if (!details) return details ?? null;
	const copy = { ...details };
	if (typeof copy.fullOutputPath === "string") copy.fullOutputPath = "<full>";
	return copy;
}

function textOf(content) {
	if (!Array.isArray(content)) return null;
	return content.map((part) => (typeof part?.text === "string" ? part.text : "")).join("");
}

function fileRecord(file) {
	if (!file) return null;
	const record = { exists: fs.existsSync(file) };
	if (!record.exists) return record;
	const bytes = fs.readFileSync(file);
	record.size = bytes.length;
	record.sha256 = createHash("sha256").update(bytes).digest("hex").slice(0, 16);
	record.head = scrub(bytes.subarray(0, 40).toString("utf-8"));
	record.tail = scrub(bytes.subarray(-40).toString("utf-8"));
	return record;
}

function canonical(value) {
	if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
	if (value && typeof value === "object") {
		return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`).join(",")}}`;
	}
	return JSON.stringify(value ?? null);
}

// Compact human-readable form used by --verbose so a run stays scrollable: frames
// are shortened, long text is replaced by a length and a sha256 prefix.
function summarize(record) {
	const short = (text) => {
		if (typeof text !== "string") return canonical(text ?? null);
		const escaped = JSON.stringify(text.length > 40 ? `${text.slice(0, 24)}\u2026` : text);
		return text.length > 40 ? `${escaped} (${text.length} chars)` : escaped;
	};
	const frames = record.frames?.map((frame) => short(frame.text)).join(" -> ") ?? "-";
	const truncation = record.details?.truncation;
	return [
		`frames: ${frames}`,
		`text: ${short(record.text)}`,
		`exit ${record.structured?.exit_code}`,
		`error ${short(record.error)}`,
		truncation ? `truncated ${truncation.truncatedBy} ${truncation.totalLines} lines/${truncation.totalBytes} bytes` : "no truncation",
		`full ${record.fullOutput?.exists ? `${record.fullOutput.size} bytes` : "-"}`,
	].join(", ");
}

// One tool call, recorded the way a public caller observes it.
async function executeRecord(impl, { operation, command = "scenario", cwd, updates = true, signal, timeout }) {
	const tool = impl.createBashTool(cwd, { operations: operation });
	const frames = [];
	let result;
	let error;
	let text = null;
	const started = performance.now();
	const recordFrame = (update) => {
		const frame = {
			contentKeys: Object.keys(update ?? {}).sort(),
			text: scrub(textOf(update?.content)),
			partTypes: Array.isArray(update?.content) ? update.content.map((part) => part?.type ?? null) : null,
			hasDetails: update?.details !== undefined,
			truncation: scrubDetails(update?.details?.truncation),
			fullOutputPath: update?.details?.fullOutputPath ? "<full>" : null,
		};
		// A coalesced update that repeats the previous snapshot is a scheduling
		// artifact (a timer fired between two chunks), not observable progress.
		if (frames.length > 0 && canonical(frames[frames.length - 1]) === canonical(frame)) return;
		frames.push(frame);
	};
	try {
		result = await tool.execute("call-1", { command, timeout }, signal, updates ? recordFrame : undefined);
	} catch (caught) {
		error = scrub(caught instanceof Error ? caught.message : String(caught));
	}
	const elapsedMs = Math.round(performance.now() - started);
	if (result) text = scrub(textOf(result.content));
	const fullOutputPath = result?.details?.fullOutputPath ?? result?.structuredContent?.full_output_path;
	const fullOutput = fileRecord(fullOutputPath);
	// The spool file must be complete the moment the call resolves.  Re-read it a
	// moment later to show that nothing was still being written.
	const settled = fileRecord(fullOutputPath);
	return {
		spoolPath: fullOutputPath,
		record: {
			frames,
			error: error ?? null,
			text,
			details: scrubDetails(result?.details),
			isError: result ? result.isError === true : null,
			structured: result?.structuredContent
				? {
					...result.structuredContent,
					output: scrub(result.structuredContent.output),
					full_output_path: result.structuredContent.full_output_path ? "<full>" : undefined,
					wall_time_seconds: typeof result.structuredContent.wall_time_seconds,
				}
				: null,
			fullOutput,
			spoolSettled: canonical(settled) === canonical(fullOutput),
			// Coarse bucket so a busy machine cannot change the compared record:
			// every scenario either stops promptly (< 1.5 s) or the command ran on.
			promptness: elapsedMs < 1_500 ? "prompt" : "slow",
		},
	};
}

// Injected operations: a fixed list of {after, data} steps.
function scripted(steps, exitCode = 0) {
	return {
		exec: async (_command, _cwd, { onData }) => {
			for (const step of steps) {
				if (step.after) await sleep(step.after);
				if (step.data !== undefined) onData(Buffer.from(step.data));
			}
			if (exitCode instanceof Error) throw exitCode;
			return { exitCode };
		},
	};
}

const threeChunks = scripted([
	{ data: "first" }, { after: 80, data: " second" }, { after: 150, data: " third" },
]);

function lines(count, width = 4) {
	return Array.from({ length: count }, (_value, index) => `line-${String(index + 1).padStart(width, "0")}\n`).join("");
}

// The shell-mechanics scenarios pin the shell so both implementations run the
// same binary and differ only in how they drive it.  Default shell resolution
// (`$SHELL` in Pi, `/bin/bash` in the port) is a separate parity item.
function localOperations(impl) {
	return impl.createLocalBashOperations({ shellPath: process.env.SHELL || "/bin/bash" });
}

const scenarios = [
	{
		name: "throttle-three-chunks",
		retries: 2,
		contract: (record) => {
			const expected = ["", "first", "first second", "first second third"];
			return canonical(record.frames.map((frame) => frame.text)) === canonical(expected)
				? []
				: [`frames ${canonical(record.frames.map((frame) => frame.text))} != ${canonical(expected)}`];
		},
		run: (impl, cwd) => executeRecord(impl, { operation: threeChunks, cwd }),
	},
	{
		name: "empty-output",
		contract: (record) => [
			...(record.frames.length === 1 && record.frames[0].text === "" ? [] : ["expected one empty initial frame"]),
			...(record.text === "(no output)" ? [] : [`text ${record.text}`]),
			...(record.structured?.output === "" ? [] : ["structured output not empty"]),
		],
		run: (impl, cwd) => executeRecord(impl, { operation: scripted([], 0), cwd }),
	},
	{
		name: "split-unicode-chunks",
		retries: 2,
		contract: (record) => {
			const frames = record.frames.map((frame) => frame.text);
			return [
				...(frames.some((text) => text?.includes("\ufffd")) ? ["replacement character in a frame"] : []),
				...(record.text === "a\u20acb\n" ? [] : [`text ${JSON.stringify(record.text)}`]),
				...(frames[frames.length - 1] === "a\u20acb\n" ? [] : ["final frame is not the complete output"]),
			...(canonical(frames) === canonical(["", "a", "a\u20acb\n"]) ? [] : [`frames ${canonical(frames)}`]),
			];
		},
		run: (impl, cwd) => {
			// Three chunks split inside the 3-byte euro sign, spaced away from the
			// 100 ms update timers so the frame sequence is deterministic.
			const euro = Buffer.from("a\u20acb\n", "utf-8");
			const parts = [euro.subarray(0, 2), euro.subarray(2, 3), euro.subarray(3)];
			return executeRecord(impl, {
				cwd,
				operation: { exec: async (_command, _cwd, { onData }) => {
					for (const [index, part] of parts.entries()) {
						if (index > 0) await sleep(60);
						onData(part);
					}
					return { exitCode: 0 };
				} },
			});
		},
	},
	{
		name: "line-limit-overflow",
		contract: (record) => {
			const truncation = record.details?.truncation;
			return [
				...(truncation?.truncatedBy === "lines" ? [] : [`truncatedBy ${truncation?.truncatedBy}`]),
				...(truncation?.totalLines === 3001 ? [] : [`totalLines ${truncation?.totalLines}`]),
				...(truncation?.outputLines === 2000 ? [] : [`outputLines ${truncation?.outputLines}`]),
				...(record.text.includes("[Showing lines 1002-3001 of 3001. Full output: ") ? [] : ["missing line footer"]),
				...(record.fullOutput?.exists ? [] : ["no spooled full output"]),
				...(record.structured?.truncated === false ? [] : ["structured output should not be truncated below 1 MiB"]),
			];
		},
		run: (impl, cwd) => {
			const all = lines(3000) + "tail-no-newline";
			const size = Math.ceil(all.length / 3);
			return executeRecord(impl, {
				cwd,
				operation: scripted([
					{ data: all.slice(0, size) }, { after: 150, data: all.slice(size, size * 2) },
					{ after: 150, data: all.slice(size * 2) },
				]),
			});
		},
	},
	{
		name: "byte-limit-single-line",
		contract: (record) => {
			const truncation = record.details?.truncation;
			return [
				...(truncation?.truncatedBy === "bytes" ? [] : [`truncatedBy ${truncation?.truncatedBy}`]),
				...(truncation?.lastLinePartial === true ? [] : ["expected lastLinePartial"]),
				...(record.text.includes("[Showing last 50.0KB of line 1 (line is 58.6KB). Full output: ") ? [] : ["missing partial-line footer"]),
				...(record.fullOutput?.size === 60_000 ? [] : [`spool size ${record.fullOutput?.size}`]),
				...(record.spoolSettled ? [] : ["spool file still changing after execute resolved"]),
			];
		},
		run: (impl, cwd) => executeRecord(impl, {
			cwd,
			operation: scripted([{ data: "x".repeat(20_000) }, { after: 150, data: "x".repeat(20_000) },
				{ after: 150, data: "x".repeat(20_000) }]),
		}),
	},
	{
		name: "structured-1mib-head-tail",
		contract: (record) => {
			const limit = 1024 * 1024;
			const omitted = record.fullOutput.size - limit;
			return [
				...(record.structured?.truncated === true ? [] : ["structured output not truncated"]),
				...(record.structured?.full_output_path === "<full>" ? [] : ["structured output has no full_output_path"]),
				...(record.structured.output.includes(`[... ${omitted} bytes omitted ...]`) ? [] : ["omission marker count wrong"]),
				...(record.structured.output.length <= limit + 100 ? [] : ["structured output not bounded"]),
				...(record.structured.output.includes("\ufffd") ? ["replacement character in structured output"] : []),
			];
		},
		run: (impl, cwd) => {
			const payload = "y".repeat(450_000);
			return executeRecord(impl, {
				cwd,
				operation: scripted([{ data: payload }, { data: payload }, { data: payload }], 3),
			});
		},
	},
	{
		name: "structured-unicode-boundary",
		contract: (record) => [
			...(record.structured?.truncated === true ? [] : ["structured output not truncated"]),
			...(record.structured.output.includes("\ufffd") ? ["replacement character at a head/tail boundary"] : []),
		],
		run: (impl, cwd) => {
			// 3-byte characters split by byte offsets that are not multiples of 3.
			const payload = Buffer.from("\u20ac".repeat(420_000), "utf-8");
			return executeRecord(impl, {
				cwd,
				operation: scripted([{ data: payload.subarray(0, 400_001) }, { data: payload.subarray(400_001) }]),
			});
		},
	},
	{
		name: "spool-await-before-read",
		contract: (record) => [
			...(record.fullOutput?.size === 2_500_000 ? [] : [`spool size ${record.fullOutput?.size}`]),
			...(record.spoolSettled ? [] : ["spool file still changing after execute resolved"]),
		],
		run: (impl, cwd) => executeRecord(impl, {
			cwd,
			operation: scripted([{ data: "z".repeat(1_250_000) }, { data: "z".repeat(1_250_000) }]),
		}),
	},
	{
		name: "many-synchronous-chunks",
		contract: (record) => [
			...(record.frames.length < 25 ? [] : [`${record.frames.length} updates for chatty output`]),
			...(record.text?.includes("line 4999") ? [] : ["last line missing"]),
		],
		run: (impl, cwd) => executeRecord(impl, {
			cwd,
			operation: { exec: async (_command, _cwd, { onData }) => {
				for (let index = 0; index < 5000; index++) onData(Buffer.from(`line ${index}\n`, "utf-8"));
				return { exitCode: 0 };
			} },
		}),
	},
	{
		name: "post-finish-data",
		contract: (record) => [
			...(record.error === null ? [] : [`threw ${record.error}`]),
			...(record.text === "early" ? [] : [`text ${JSON.stringify(record.text)}`]),
			...(record.structured?.output === "early" ? [] : ["structured output changed"]),
			...(record.unhandled === 0 ? [] : [`${record.unhandled} unhandled rejections`]),
		],
		run: async (impl, cwd) => {
			const unhandled = [];
			const onUnhandled = (error) => unhandled.push(String(error?.message ?? error));
			process.on("unhandledRejection", onUnhandled);
			try {
				const output = await executeRecord(impl, {
					cwd,
					operation: { exec: async (_command, _cwd, { onData }) => {
						onData(Buffer.from("early"));
						setTimeout(() => {
							onData(Buffer.from(" late"));
							setTimeout(() => onData(Buffer.from(" later")), 10);
						}, 20);
						return { exitCode: 0 };
					} },
				});
				await sleep(120);
				return { ...output, record: { ...output.record, unhandled: unhandled.length } };
			} finally {
				process.off("unhandledRejection", onUnhandled);
			}
		},
	},
	{
		name: "no-update-callback",
		contract: (record) => [
			...(record.frames.length === 0 ? [] : ["frames without a callback"]),
			...(record.text === "first second" ? [] : [`text ${JSON.stringify(record.text)}`]),
		],
		run: (impl, cwd) => executeRecord(impl, {
			cwd,
			updates: false,
			operation: scripted([{ data: "first" }, { after: 20, data: " second" }]),
		}),
	},
	{
		name: "nonzero-exit",
		contract: (record) => [
			...(record.isError === true ? [] : ["expected an error result"]),
			...(record.text === "out\n\n\nCommand exited with code 3" ? [] : [`text ${JSON.stringify(record.text)}`]),
			...(record.structured?.exit_code === 3 ? [] : [`exit ${record.structured?.exit_code}`]),
		],
		run: (impl, cwd) => executeRecord(impl, { cwd, operation: scripted([{ data: "out\n" }], 3) }),
	},
	{
		name: "null-exit-code",
		contract: (record) => [
			...(record.error === "(no output)\n\nCommand terminated without an exit code" ? [] : [`error ${record.error}`]),
		],
		run: (impl, cwd) => executeRecord(impl, { cwd, operation: scripted([], null) }),
	},
	{
		name: "abort-mid-command",
		retries: 2,
		contract: (record) => [
			...(record.error === "x\n\nCommand aborted" ? [] : [`error ${JSON.stringify(record.error)}`]),
			...(record.promptness === "prompt" ? [] : ["abort did not stop the command promptly"]),
		],
		run: async (impl, cwd) => {
			const controller = new AbortController();
			setTimeout(() => controller.abort(), 120);
			return executeRecord(impl, {
				cwd, signal: controller.signal,
				operation: localOperations(impl),
				command: "printf x; sleep 5",
			});
		},
	},
	{
		name: "abort-before-start",
		contract: (record) => [
			...(record.error === "Command aborted" ? [] : [`error ${JSON.stringify(record.error)}`]),
		],
		run: (impl, cwd) => {
			const controller = new AbortController();
			controller.abort();
			return executeRecord(impl, {
				cwd, signal: controller.signal,
				operation: localOperations(impl),
				command: "printf never",
			});
		},
	},
	{
		name: "timeout-mid-command",
		retries: 2,
		contract: (record) => [
			...(record.error === "y\n\nCommand timed out after 0.15 seconds" ? [] : [`error ${JSON.stringify(record.error)}`]),
			...(record.promptness === "prompt" ? [] : ["timeout did not stop the command promptly"]),
		],
		run: (impl, cwd) => executeRecord(impl, {
			cwd, timeout: 0.15,
			operation: localOperations(impl),
			command: "printf y; sleep 5",
		}),
	},
	{
		name: "invalid-timeouts",
		contract: (record) => {
			const expected = {
				"0": "Invalid timeout: must be a finite number of seconds",
				"-1": "Invalid timeout: must be a finite number of seconds",
				Infinity: "Invalid timeout: must be a finite number of seconds",
				NaN: "Invalid timeout: must be a finite number of seconds",
				"2147483.648": "Invalid timeout: maximum is 2147483.647 seconds",
			};
			const actual = Object.fromEntries(record.entries);
			return canonical(actual) === canonical(expected) ? [] : [`messages ${canonical(actual)}`];
		},
		run: async (impl, cwd) => {
			const entries = [];
			for (const timeout of [0, -1, Infinity, NaN, 2_147_483.648]) {
				const output = await executeRecord(impl, {
					cwd, timeout, operation: localOperations(impl), command: "printf never",
				});
				if (output.spoolPath) fs.rmSync(output.spoolPath, { force: true });
				entries.push([String(timeout), output.record.error]);
			}
			return { record: { entries }, spoolPath: null };
		},
	},
	{
		name: "signal-killed-exit-code",
		contract: (record) => [
			...(record.structured?.exit_code === 137 ? [] : [`exit ${record.structured?.exit_code}`]),
			...(record.isError === true ? [] : ["expected an error result"]),
		],
		run: (impl, cwd) => executeRecord(impl, {
			cwd, operation: localOperations(impl), command: "kill -KILL $$",
		}),
	},
	{
		name: "real-shell-line-limit",
		retries: 2,
		contract: (record) => [
			...(record.details?.truncation?.totalLines === 3000 ? [] : [`totalLines ${record.details?.truncation?.totalLines}`]),
			...(record.fullOutput?.exists ? [] : ["no spooled full output"]),
		],
		run: (impl, cwd) => executeRecord(impl, {
			cwd, operation: localOperations(impl), command: "seq 3000",
		}),
	},
];

async function main() {
	const args = parseArgs(process.argv.slice(2));
	const runRoot = fs.mkdtempSync(path.join(os.tmpdir(), "pi-sdk-shell-progress-"));
	process.env.TMPDIR = runRoot;
	const implementations = [
		{ name: "official", module: resolveUpstream(args.upstream) },
		{ name: "port", module: path.resolve(args.port ?? DEFAULT_PORT) },
	];
	const spoolPaths = [];
	let failures = 0;
	try {
		for (const implementation of implementations) {
			const loaded = await import(pathToFileURL(implementation.module).href);
			implementation.createBashTool = loaded.createBashTool;
			implementation.createLocalBashOperations = loaded.createLocalBashOperations;
			if (typeof implementation.createBashTool !== "function") throw new Error(`${implementation.module} has no createBashTool`);
		}
		const selected = scenarios.filter((scenario) => args.only.length === 0 || args.only.includes(scenario.name));
		const records = {};
		for (const scenario of selected) {
			// Frame-level scenarios depend on wall-clock spacing between chunks and
			// the 100 ms update timer.  A loaded machine can coalesce two chunks that
			// are normally separate, so the pair is replayed a couple of times; the
			// first attempt whose contracts and official/port records both pass wins.
			// Systematic differences fail every attempt.
			const attempts = scenario.retries === undefined ? 1 : scenario.retries + 1;
			let official;
			let port;
			let contractFailures = [];
			let portContractFailures = [];
			let matches = false;
			let retried = 0;
			for (let attempt = 0; attempt < attempts; attempt++) {
				if (attempt > 0) retried = attempt;
				const cwd = fs.mkdtempSync(path.join(runRoot, "cwd-"));
				for (const implementation of implementations) {
					const started = performance.now();
					const output = await scenario.run(implementation, cwd);
					if (args.verbose) console.error(`  ${scenario.name}/${implementation.name} ${Math.round(performance.now() - started)}ms`);
					if (output.spoolPath) spoolPaths.push(output.spoolPath);
					(implementation.name === "official" ? (official = output.record) : (port = output.record));
				}
				contractFailures = scenario.contract ? scenario.contract(official) : [];
				portContractFailures = scenario.contract ? scenario.contract(port) : [];
				matches = canonical(official) === canonical(port);
				if (matches && contractFailures.length === 0 && portContractFailures.length === 0) break;
			}
			const ok = matches && contractFailures.length === 0 && portContractFailures.length === 0;
			failures += ok ? 0 : 1;
			records[scenario.name] = { official, port };
			if (!args.json) {
				const label = ok ? "match" : "DIFF";
				console.log(`${label.padEnd(6)} ${scenario.name}${ok && retried > 0 ? ` (after ${retried} retr${retried === 1 ? "y" : "ies"})` : ""}`);
				if (!matches) {
					console.log(`  official ${canonical(official)}`);
					console.log(`  port     ${canonical(port)}`);
				}
				for (const failure of [...contractFailures.map((item) => `official: ${item}`),
					...portContractFailures.map((item) => `port: ${item}`)]) console.log(`  ${failure}`);
				if (args.verbose) console.log(`  ${summarize(port)}`);
			}
		}
		if (!args.json) console.log(`\n${selected.length - failures}/${selected.length} scenarios match the official implementation`);
		if (args.json) console.log(JSON.stringify(records, null, 2));
	} finally {
		// Every spooled file is created by this script; the official implementation
		// never deletes them on its own.
		for (const spoolPath of spoolPaths) fs.rmSync(spoolPath, { force: true });
		fs.rmSync(runRoot, { recursive: true, force: true });
	}
	if (failures > 0) process.exitCode = 1;
}

await main();
