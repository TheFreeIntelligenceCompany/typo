// Test-only adapter for the pinned package-command-paths suite.
//
// The upstream suite imports main() and runs it in-process with Vitest mocks.
// This shim keeps those test bodies and executes the same arguments against the
// Rust CLI instead. It is copied over src/main.ts only in the isolated upstream
// copy used by tests/reference/package-command-paths.py.
import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";

const binary = process.env.PI_S9AD_RUST;

function record(entry: unknown): void {
	const path = process.env.PI_S9AD_CALLS;
	if (path) appendFileSync(path, `${JSON.stringify(entry)}\n`);
}

function run(args: string[]): Promise<void> {
	// The upstream case for `update --models` spies on ModelRuntime.create and
	// never reaches a process. Rust's catalog refresh has no injectable transport,
	// so do not start it here; the adapter verifies that behavior separately with
	// tests/fixtures/update_models.py.
	if (args.length === 2 && args[0] === "update" && args[1] === "--models") {
		record({ args, code: 0, skipped: "ts-only ModelRuntime spy" });
		return Promise.resolve();
	}
	if (!binary) return Promise.reject(new Error("PI_S9AD_RUST is not set"));
	return new Promise((resolve, reject) => {
		const child = spawn(binary, args, { cwd: process.cwd(), env: process.env });
		let out = "";
		let err = "";
		child.stdout.on("data", (chunk) => (out += chunk));
		child.stderr.on("data", (chunk) => (err += chunk));
		child.on("error", (error) => {
			record({ args, error: String(error) });
			reject(error);
		});
		child.on("close", (code) => {
			// The Rust binary is deliberately named pi-port. The pinned assertions
			// use Pi's public name in help/error text.
			const emit = (text: string, sink: (line: string) => void) => {
				const lines = text.replaceAll("\r\n", "\n").split("\n");
				if (lines.at(-1) === "") lines.pop();
				for (const line of lines) sink(line.replace(/\bpi-port\b/g, "pi"));
			};
			record({ args, code, stdout: out.slice(0, 4000), stderr: err.slice(0, 4000) });
			emit(out, (line) => console.log(line));
			emit(err, (line) => console.error(line));
			if (code !== 0) process.exitCode = code ?? 1;
			resolve();
		});
	});
}

export async function main(args: string[], _options?: unknown): Promise<void> {
	await run(args);
}
