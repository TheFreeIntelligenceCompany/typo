// Regression test for the live Rust bridge: if the adapter server exits while
// a tool call is pending, the call must reject instead of waiting forever.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ADAPTER = path.join(HERE, "tools-suite-adapter.mjs");

test("adapter rejects pending calls when the Rust server exits", async () => {
	const server = net.createServer((socket) => socket.destroy());
	await new Promise((resolve, reject) => {
		server.once("error", reject);
		server.listen(0, "127.0.0.1", resolve);
	});
	const { port } = server.address();
	const work = mkdtempSync(path.join(os.tmpdir(), "pi-tools-adapter-test-"));
	const client = path.join(work, "client.mjs");
	writeFileSync(
		client,
		`import { adapt, configure } from ${JSON.stringify(pathToFileURL(ADAPTER).href)};
configure({});
const createReadTool = adapt("read", "createReadTool", () => ({ execute: async () => ({}) }));
const tool = createReadTool(process.cwd(), {});
try {
	await tool.execute("id", { path: "missing" }, undefined, undefined);
	console.log("resolved");
	process.exitCode = 2;
} catch (error) {
	console.log("rejected", error.code ?? error.message);
}
`,
	);
	const child = spawn(process.execPath, [client], {
		env: {
			...process.env,
			PI_TOOLS_SUITE_PHASE: "rust",
			PI_TOOLS_SUITE_SERVER_PORT: String(port),
			PI_TOOLS_SUITE_MODES: path.join(work, "modes.jsonl"),
		},
		stdio: ["ignore", "pipe", "pipe"],
	});
	let stdout = "";
	let stderr = "";
	child.stdout.on("data", (chunk) => (stdout += chunk));
	child.stderr.on("data", (chunk) => (stderr += chunk));
	const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
	const result = await new Promise((resolve) => {
		child.once("exit", (code, signal) => resolve({ code, signal }));
	});
	clearTimeout(timer);
	server.close();
	rmSync(work, { recursive: true, force: true });
	assert.equal(result.code, 0, `${stdout}\n${stderr}`);
	assert.match(stdout, /rejected/);
});
