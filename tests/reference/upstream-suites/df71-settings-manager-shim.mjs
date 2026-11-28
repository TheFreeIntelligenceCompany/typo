// Synchronous proxy to the SettingsManager exported by the real pi-port host.
import {readFileSync} from "node:fs";
import {join} from "node:path";
import {Worker} from "node:worker_threads";

const signalBuffer = new SharedArrayBuffer(4);
const signal = new Int32Array(signalBuffer);
const worker = new Worker(new URL("./df71-settings-manager-worker.mjs", import.meta.url), {
	workerData: {
		binary: process.env.PI_DF71_BIN,
		extension: process.env.PI_DF71_EXTENSION,
		bridgeDir: process.env.PI_DF71_BRIDGE_DIR,
		cwd: process.env.PI_DF71_CWD,
		home: process.env.PI_DF71_HOME,
		agentDir: process.env.PI_DF71_AGENT_DIR,
		signal: signalBuffer,
	},
});
let nextId = 1;

const environment = () => {
	const result = {};
	for (const key of ["VISUAL", "EDITOR", "PI_CLEAR_ON_SHRINK", "PI_HARDWARE_CURSOR"]) {
		result[key] = process.env[key] ?? null;
	}
	return result;
};

function rpc(op, args = [], token = undefined) {
	const id = nextId++;
	Atomics.store(signal, 0, 0);
	worker.postMessage({
		id,
		op,
		args,
		token,
		test: globalThis.__PI_DF71_TEST__,
		env: environment(),
		platform: process.platform,
	});
	const deadline = Date.now() + 30_000;
	while (Atomics.load(signal, 0) === 0) {
		if (Date.now() >= deadline) throw new Error(`Timed out waiting for host SettingsManager operation ${op}`);
		Atomics.wait(signal, 0, 0, 100);
	}
	const response = JSON.parse(readFileSync(join(process.env.PI_DF71_BRIDGE_DIR, "responses", `${id}.json`), "utf8"));
	if (!response.ok) {
		const error = new Error(response.error?.message ?? "SettingsManager bridge error");
		if (response.error?.name) error.name = response.error.name;
		throw error;
	}
	return response.data;
}

function proxy(token) {
	return new Proxy({}, {
		get(_target, property) {
			if (property === "then") return undefined;
			return (...args) => {
				const result = rpc(String(property), args, token);
				if (property === "flush" || property === "reload") return Promise.resolve(result);
				return result;
			};
		},
	});
}

export class SettingsManager {
	static create(...args) {
		return proxy(rpc("static:create", args));
	}

	static inMemory(...args) {
		return proxy(rpc("static:inMemory", args));
	}
}

export function runSettingsManagerConcurrencyProbe(cwd, agentDir) {
	return rpc("probe:concurrency", [cwd, agentDir]);
}

export async function shutdownSettingsManagerAdapter() {
	worker.postMessage({op: "shutdown"});
	await new Promise((resolve) => {
		const timer = setTimeout(resolve, 1000);
		worker.once("exit", () => { clearTimeout(timer); resolve(); });
	});
	await worker.terminate();
}
