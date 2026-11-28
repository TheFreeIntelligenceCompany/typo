// Generates a copy of Pi's package-manager suite with the Rust-backed shim and runs it.
import { spawnSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [upstream, vitest] = process.argv.slice(2);
if (!upstream || !vitest) {
	console.error("usage: package-manager.mjs <pi-source-root> <vitest-bin>");
	process.exit(2);
}
const testPath = join(upstream, "packages/coding-agent/test/package-manager.upstream.test.ts");
const shimUrl = new URL("./package-manager-shim.mjs", import.meta.url).href;
const prelude = `import { afterAll as __piAfterAll, beforeEach as __piBeforeEach } from "vitest";
import { shutdownAdapter as __piShutdownAdapter } from ${JSON.stringify(shimUrl)};
__piBeforeEach((context) => { globalThis.__PI_PM_TEST__ = context.task.name; });
__piAfterAll(() => __piShutdownAdapter());
`;
const source = prelude +
	readFileSync(join(upstream, "packages/coding-agent/test/package-manager.test.ts"), "utf8")
		.replace('from "../src/core/package-manager.ts"', `from ${JSON.stringify(shimUrl)}`)
		.replace('from "../src/core/settings-manager.ts"', `from ${JSON.stringify(shimUrl)}`);
writeFileSync(testPath, source);
try {
	const args = ["run", "test/package-manager.upstream.test.ts", "--maxWorkers=1"];
	if (process.env.PI_PM_JSON) args.push("--reporter=json", `--outputFile=${process.env.PI_PM_JSON}`);
	const result = spawnSync(vitest, args, {
		cwd: join(upstream, "packages/coding-agent"),
		stdio: "inherit",
	});
	process.exitCode = result.status ?? 1;
} finally {
	rmSync(testPath, { force: true });
}
