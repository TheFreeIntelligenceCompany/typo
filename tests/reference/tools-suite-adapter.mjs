// Test-only bridge for packages/coding-agent/test/tools.test.ts.
//
// The upstream suite is run twice.  The "pi" phase calls the original Pi
// implementation.  The "rust" phase sends each eligible call directly to a
// live Rust adapter process (a TCP loopback server started by
// run-tools-suite.mjs). Public callback-based tool operations use the port's
// extension SDK implementation. Upstream shell-module mocks stay on the Pi
// implementation and are reported independently.
//
// The runner gives each phase its own TMPDIR.  Do not freeze Date.now or share
// temp names between phases: doing so would make the two runs depend on each
// other's filesystem state instead of exercising Rust independently.
import fs from "node:fs";
import net from "node:net";
import * as portSdk from "../../src/extensions/core-api.mjs";

const phase = process.env.PI_TOOLS_SUITE_PHASE;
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

let socket = null;
let socketBuffer = "";
let pending = [];
let serverClosed = false;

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

function rejectPending(error) {
	const waiters = pending;
	pending = [];
	for (const waiter of waiters) waiter.reject(error);
}

function closeSocket(error) {
	serverClosed = true;
	rejectPending(error);
}

function ensureSocket() {
	if (serverClosed) throw new Error("Rust adapter server is not available");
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
	socket.on("error", (error) => closeSocket(error));
	socket.on("end", () => closeSocket(new Error("Rust adapter server closed the connection")));
	socket.on("close", () => closeSocket(new Error("Rust adapter server connection closed")));
}

function rustCall(input) {
	return new Promise((resolve, reject) => {
		try {
			ensureSocket();
		} catch (error) {
			reject(error);
			return;
		}
		const waiter = { resolve, reject };
		pending.push(waiter);
		socket.write(`${JSON.stringify(input)}\n`, (error) => {
			if (!error) return;
			const index = pending.indexOf(waiter);
			if (index >= 0) pending.splice(index, 1);
			reject(error);
			closeSocket(error);
		});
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
			return real.execute(...execArgs);
		},
	};
}

function makeTool(kind, exportName, real, cwd, options) {
	if (phase === "rust" && hasFunctions(options) && !shellIsMocked()) {
		const implementation = portSdk[exportName](cwd, options);
		return { ...implementation, execute(...args) {
			logMode("sdk", kind);
			return implementation.execute(...args);
		} };
	}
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
		return real(command, cwd, operations);
	}
	const input = { op: "userBash", args: { command }, cwd, config: {} };
	if (phase === "pi") {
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
	return (...args) => makeTool(kind, exportName, real(...args), args[0], args[1]);
}
