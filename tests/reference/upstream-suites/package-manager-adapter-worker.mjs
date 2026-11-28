// Test-only worker: keeps one Rust adapter process alive for the whole suite.
// The main thread blocks on Atomics.wait while this worker performs async pipe I/O.
import { spawn } from "node:child_process";
import { parentPort, workerData } from "node:worker_threads";

const child = spawn(
	workerData.bin,
	[
		"--exact",
		workerData.testName ?? "upstream_test_adapter::upstream_package_suite_server",
		"--ignored",
		"--nocapture",
	],
	{ stdio: ["pipe", "pipe", "pipe"] },
);

child.stdin.setDefaultEncoding("utf8");
child.stdout.setEncoding("utf8");
child.stderr.setEncoding("utf8");

let stdout = "";
let stderr = "";
let pending = null;
let failed = null;

function respond(value) {
	if (!pending) return;
	const text = JSON.stringify(value);
	const bytes = Buffer.from(text, "utf8");
	if (bytes.length > pending.bytes.length) {
		const message = JSON.stringify({
			error: `adapter response too large: ${bytes.length} > ${pending.bytes.length}`,
		});
		const errorBytes = Buffer.from(message, "utf8");
		errorBytes.copy(pending.bytes, 0, 0, Math.min(errorBytes.length, pending.bytes.length));
		Atomics.store(pending.length, 0, Math.min(errorBytes.length, pending.bytes.length));
	} else {
		bytes.copy(pending.bytes);
		Atomics.store(pending.length, 0, bytes.length);
	}
	Atomics.store(pending.flag, 0, 1);
	Atomics.notify(pending.flag, 0);
	pending = null;
}

function fail(message) {
	failed = message;
	if (pending) respond({ error: message });
}

child.on("error", (error) => fail(`adapter spawn failed: ${error.message}`));
child.on("exit", (code, signal) => {
	if (!failed) fail(`adapter exited (code ${code}, signal ${signal}): ${stderr.trim()}`);
});
child.stderr.on("data", (chunk) => {
	stderr += chunk;
	if (stderr.length > 1_000_000) stderr = stderr.slice(-1_000_000);
});
child.stdout.on("data", (chunk) => {
	stdout += chunk;
	let newline;
	while ((newline = stdout.indexOf("\n")) >= 0) {
		const line = stdout.slice(0, newline).trim();
		stdout = stdout.slice(newline + 1);
		if (!line.startsWith("{") && !line.startsWith("[")) continue;
		let parsed;
		try {
			parsed = JSON.parse(line);
		} catch (error) {
			fail(`invalid adapter response: ${error.message}: ${line.slice(0, 500)}`);
			continue;
		}
		respond(Array.isArray(parsed) ? parsed[0] : parsed);
	}
});

parentPort.on("message", (message) => {
	if (message.type === "shutdown") {
		child.stdin.end();
		parentPort.close();
		return;
	}
	if (failed) {
		pending = message;
		respond({ error: failed });
		return;
	}
	pending = message;
	const payload = `${JSON.stringify(message.payload)}\n`;
	child.stdin.write(payload, (error) => {
		if (error) fail(`adapter write failed: ${error.message}`);
	});
});
