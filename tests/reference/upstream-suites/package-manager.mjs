// Generates a copy of Pi's package-manager suite with the Rust-backed shim and runs it.
import { spawnSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { randomUUID } from "node:crypto";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const [upstream, vitest, rustTests, pi, rust, python] = process.argv.slice(2);
if (!upstream || !vitest) {
	console.error("usage: package-manager.mjs <pi-source-root> <vitest-bin>");
	process.exit(2);
}
const suiteDir = join(upstream, "packages/coding-agent");
const originalName = "package-manager.test.ts";
const testPath = join(suiteDir, "test", `package-manager.${randomUUID()}.test.ts`);
const cases = JSON.parse(readFileSync(new URL("./Sb23b38817c.json", import.meta.url))).cases;
const expected = cases.map(c => c.title).sort();
if (rustTests) process.env.PI_PM_ADAPTER_BIN = rustTests;

function runSuite(name) {
    const output = join(tmpdir(), `pi-package-${randomUUID()}.json`);
    try {
        const result = spawnSync(vitest, ["run", "test/" + name, "--maxWorkers=1", "--reporter=json", "--outputFile=" + output],
            { cwd: suiteDir, stdio: "inherit" });
        assert.equal(result.status, 0, `Vitest failed for ${name}`);
        const report = JSON.parse(readFileSync(output));
        assert.equal(report.testResults.length, 1);
        const rows = report.testResults[0].assertionResults;
        assert.deepEqual(rows.map(row => row.title).sort(), expected);
        assert.ok(rows.every(row => row.status === "passed"));
        if (name !== originalName && process.env.PI_PM_JSON) writeFileSync(process.env.PI_PM_JSON, JSON.stringify(report));
    } finally {
        rmSync(output, { force: true });
    }
}
runSuite(originalName);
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
const trace = join(tmpdir(), `pi-package-trace-${randomUUID()}.jsonl`);
writeFileSync(testPath, source, {flag: "wx"});
try {
    process.env.PI_PM_TRACE = trace;
    runSuite(basename(testPath));
    const calls = readFileSync(trace, "utf8").trim().split("\n").map(line => JSON.parse(line));
    for (const row of cases) {
        if (row.status !== "verified" || !row.rust_backed_calls || row.evidence.includes("package-manager-cli.py")) continue;
        const observed = calls.filter(c => c.test === row.title).map(c => c.op);
        assert.ok(observed.length > 0, `Missing Rust adapter calls for ${row.title}`);
        if (row.ops) {
            for (const op of new Set(row.ops)) assert.ok(observed.includes(op), `${row.title} did not execute ${op}`);
        }
    }
} finally {
    rmSync(trace, { force: true });
    rmSync(testPath, { force: true });
}
if (pi && rust && python) {
    const driver = fileURLToPath(new URL("../package-manager-cli.py", import.meta.url));
    const result = spawnSync(python, [driver, "--pi", pi, "--rust", rust], {stdio: "inherit"});
    assert.equal(result.status, 0, "Package-manager CLI comparison failed");
    const sdkDriver = fileURLToPath(new URL("../package-manager-sdk.py", import.meta.url));
    const sdkCases = cases.filter(row => row.status === "verified" && row.sdk_scenario);
    const sdk = spawnSync(python, [sdkDriver, pi, rust, ...sdkCases.map(row => row.sdk_scenario)],
        {stdio: "inherit"});
    assert.equal(sdk.status, 0, "Package-manager public SDK comparison failed");
}
