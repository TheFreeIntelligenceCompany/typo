// Owns the real pi-port child process and serves synchronous SettingsManager
// calls from the Vitest main thread over SharedArrayBuffer/Atomics.
import {spawn} from "node:child_process";
import {existsSync, readFileSync, renameSync, writeFileSync} from "node:fs";
import path from "node:path";
import {parentPort, workerData} from "node:worker_threads";

const child = spawn(workerData.binary, ["--mode", "rpc", "--offline", "--no-session", "-e", workerData.extension], {
	cwd: workerData.cwd,
	env: {
		...process.env,
		HOME: workerData.home,
		PI_CODING_AGENT_DIR: workerData.agentDir,
		PI_OFFLINE: "1",
		PI_DF71_BRIDGE_DIR: workerData.bridgeDir,
		NO_COLOR: "1",
		FORCE_COLOR: "0",
	},
	stdio: ["pipe", "pipe", "pipe"],
});
let stderr = "";
child.stderr.on("data", (chunk) => { stderr += chunk.toString(); });
child.stdout.resume();
let exited = false;
child.on("exit", () => { exited = true; });

const signal = new Int32Array(workerData.signal);
const wake = () => { Atomics.store(signal, 0, 1); Atomics.notify(signal, 0); };
const writeFailure = (id, error) => {
	const target = path.join(workerData.bridgeDir, "responses", `${id}.json`);
	writeFileSync(target + ".tmp", JSON.stringify({ok: false, error: {name: "Error", message: error?.message ?? String(error)}}));
	// The extension host may already have written the final response.
	try { if (!existsSync(target)) renameSync(target + ".tmp", target); }
	catch { /* Best effort: the main thread still wakes with its timeout. */ }
};
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const waitForResponse = async (id) => {
	const target = path.join(workerData.bridgeDir, "responses", `${id}.json`);
	const deadline = Date.now() + 30_000;
	while (Date.now() < deadline) {
		if (existsSync(target)) {
			try {
				return JSON.parse(readFileSync(target, "utf8"));
			} catch {
				// Rename may still be in progress on some filesystems.
			}
		}
		if (exited) throw new Error(`pi-port exited before request ${id}: ${stderr.slice(-2000)}`);
		await sleep(10);
	}
	throw new Error(`Timed out waiting for SettingsManager request ${id}: ${stderr.slice(-2000)}`);
};

let chain = Promise.resolve();
parentPort.on("message", (request) => {
	if (request.op === "shutdown") {
		child.stdin.end();
		child.kill();
		parentPort.close();
		return;
	}
	chain = chain.then(async () => {
		try {
			const message = `/df71-settings-manager-bridge ${JSON.stringify({
				id: request.id,
				op: request.op,
				token: request.token,
				args: request.args,
				test: request.test,
				env: request.env,
				platform: request.platform,
			})}`;
			child.stdin.write(JSON.stringify({type: "prompt", id: `df71-${request.id}`, message}) + "\n");
			await waitForResponse(request.id);
			wake();
		} catch (error) {
			writeFailure(request.id, error);
			wake();
		}
	});
});
