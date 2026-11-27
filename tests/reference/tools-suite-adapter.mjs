// Test-only bridge for packages/coding-agent/test/tools.test.ts.
//
// The upstream suite is run twice.  The "pi" phase calls the original Pi
// implementation and records the JSON-safe tool inputs.  The "rust" phase
// sends the same inputs to a single Rust adapter process (a TCP loopback
// server started by run-tools-suite.mjs) and replays its results.  Cases that
// depend on SDK-only seams (custom BashOperations/EditOperations objects or a
// mocked getShellConfig) stay on the real Pi implementation and are reported
// as ts-only by run-tools-suite.mjs; they are never counted as Rust evidence.
import fs from "node:fs";
import net from "node:net";

// The suite names its temp directories with Date.now().  Both phases must use
// the same names so that absolute paths recorded from the Pi phase resolve to
// the files the Rust phase creates.  Vitest uses timers (not Date.now) for
// test timeouts.
const FROZEN_NOW = 1760000000000;
Date.now = () => FROZEN_NOW;

const phase = process.env.PI_TOOLS_SUITE_PHASE;
const inputsPath = process.env.PI_TOOLS_SUITE_INPUTS;
const modesPath = process.env.PI_TOOLS_SUITE_MODES;
const serverPort = process.env.PI_TOOLS_SUITE_SERVER_PORT;
const debug = process.env.PI_TOOLS_SUITE_DEBUG === "1";

if (phase !== "pi" && phase !== "rust") {
	throw new Error("PI_TOOLS_SUITE_PHASE must be pi or rust");
}
if (phase === "rust" && !serverPort) {
	throw new Error("PI_TOOLS_SUITE_SERVER_PORT is required in the rust phase");
}

const state = {
	expect: undefined,
	vi: undefined,
	shell: undefined,
};

const inputs = [];
let socket = null;
let socketBuffer = "";
let pending = [];

function currentTestName() {
	try {
		return state.expect?.getState?.().currentTestName ?? null;
	} catch {
		return null;
	}
}

function logMode(mode, kind) {
	if (phase !== "rust" || !modesPath) return;
	const name = currentTestName();
	if (!name) return;
	const row = { name, mode, kind };
	if (debug) row.state = Object.keys(state.expect?.getState?.() ?? {});
	fs.appendFileSync(modesPath, `${JSON.stringify(row)}\n`);
}

function recordInput(input) {
	if (phase !== "pi") return;
	inputs.push(input);
	if (!inputsPath) return;
	fs.writeFileSync(inputsPath, `${JSON.stringify(inputs)}\n`);
}

function ensureSocket() {
	if (socket) return;
	socket = net.createConnection({ host: "127.0.0.1", port: Number(serverPort) });
	socket.setEncoding("utf8");
	socket.on("data", (chunk) => {
		socketBuffer += chunk;
		let newline = socketBuffer.indexOf("\n");
		while (newline >= 0) {
			const line = socketBuffer.slice(0, newline);
			socketBuffer = socketBuffer.slice(newline + 1);
			const waiter = pending.shift();
			if (waiter) {
				try {
					waiter.resolve(JSON.parse(line));
				} catch (error) {
					waiter.reject(error);
				}
			}
			newline = socketBuffer.indexOf("\n");
		}
	});
	socket.on("error", (error) => {
		const waiters = pending;
		pending = [];
		for (const waiter of waiters) waiter.reject(error);
	});
}

function rustCall(input) {
	return new Promise((resolve, reject) => {
		ensureSocket();
		pending.push({ resolve, reject });
		socket.write(`${JSON.stringify(input)}\n`);
	});
}

export function configure(options) {
	if (options.expect) state.expect = options.expect;
	if (options.vi) state.vi = options.vi;
	if (options.shell) state.shell = options.shell;
}

function shellIsMocked() {
	return Boolean(state.vi && state.shell && state.vi.isMockFunction(state.shell.getShellConfig));
}

function hasFunctions(value) {
	if (!value) return false;
	if (typeof value === "function") return true;
	if (typeof value !== "object") return false;
	return Object.values(value).some(hasFunctions);
}

function contextCwd(execArgs, fallback) {
	const ctx = execArgs[4];
	return typeof ctx?.cwd === "string" ? ctx.cwd : fallback;
}

function toolConfig(options) {
	return {
		prefix: options?.commandPrefix ?? null,
		shellPath: options?.shellPath ?? null,
		exposeSessionEnvironment: options?.exposeSessionEnvironment ?? true,
	};
}

function toolInput(kind, args, cwd, config, updates) {
	return { op: "tool", tool: kind, args, cwd, config, updates };
}

function makePassthrough(real, kind, cwd, options) {
	return {
		...real,
		execute: (...execArgs) => {
			logMode("passthrough", kind);
			if (phase === "pi") {
				recordInput(
					toolInput(
						kind,
						execArgs[1] ?? {},
						contextCwd(execArgs, cwd),
						toolConfig(options),
						Boolean(execArgs[3]),
					),
				);
			}
			return real.execute(...execArgs);
		},
	};
}

function makeTool(kind, real, cwd, options) {
	if (shellIsMocked() || hasFunctions(options)) {
		return makePassthrough(real, kind, cwd, options);
	}
	return {
		...real,
		execute: async (...execArgs) => {
			const [id, args, signal, onUpdate] = execArgs;
			const input = toolInput(
				kind,
				args ?? {},
				contextCwd(execArgs, cwd),
				toolConfig(options),
				Boolean(onUpdate),
			);
			if (phase === "pi") {
				recordInput(input);
				return real.execute(id, args, signal, onUpdate, execArgs[4]);
			}
			logMode("rust", kind);
			const output = await rustCall(input);
			for (const update of output.updates ?? []) onUpdate?.(update);
			if (output.error) throw new Error(output.error);
			return output.ok;
		},
	};
}

async function runEditDiff(real, path, edits, cwd) {
	const input = { op: "editDiff", args: { path, edits }, cwd, config: {} };
	if (phase === "pi") {
		recordInput(input);
		return real(path, edits, cwd);
	}
	logMode("rust", "edit");
	// computeEditsDiff reports access failures as a resolved {error} value.
	return rustCall(input);
}

function makeLocalOperations(realFactory, options) {
	if (shellIsMocked()) {
		return realFactory(options);
	}
	return {
		__piSuiteLocalOps: true,
		exec: async (command, cwd, execOptions = {}) => {
			const input = {
				op: "localBash",
				args: { command, timeout: execOptions.timeout ?? null },
				cwd,
				config: { shellPath: options?.shellPath ?? null, env: execOptions.env ?? null },
				updates: Boolean(execOptions.onData),
			};
			if (phase === "pi") {
				recordInput(input);
				return realFactory(options).exec(command, cwd, execOptions);
			}
			logMode("rust", "bash");
			const output = await rustCall(input);
			for (const chunk of output.chunks ?? []) execOptions.onData?.(Buffer.from(chunk));
			if (output.error) throw new Error(output.error);
			return { exitCode: output.ok.exitCode };
		},
	};
}

async function runUserBash(real, command, cwd, operations) {
	if (!operations?.__piSuiteLocalOps) {
		logMode("passthrough", "bash");
		if (phase === "pi") {
			recordInput({ op: "userBash", args: { command }, cwd, config: {} });
		}
		return real(command, cwd, operations);
	}
	const input = { op: "userBash", args: { command }, cwd, config: {} };
	if (phase === "pi") {
		recordInput(input);
		const result = await real(command, cwd, operations);
		// Pi ends the full-output stream without awaiting its finish event.  The
		// suite checks existence (not content) before reading it, so give the
		// stream a moment to flush without changing any assertion.
		await new Promise((resolve) => setTimeout(resolve, 20));
		return result;
	}
	logMode("rust", "bash");
	const output = await rustCall(input);
	if (output.error) throw new Error(output.error);
	return output.ok;
}

export function adapt(kind, exportName, real) {
	if (kind === "editDiff") {
		return (...args) => runEditDiff(real, ...args);
	}
	if (kind === "localBash") {
		return (...args) => makeLocalOperations(real, args[0]);
	}
	if (kind === "userBash") {
		return (...args) => runUserBash(real, ...args);
	}
	return (...args) => makeTool(kind, real(...args), args[0], args[1]);
}
