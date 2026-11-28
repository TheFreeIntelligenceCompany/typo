// Runs Pi 1.0.0's unmodified settings-manager suite twice:
//   1. against the upstream TypeScript implementation (oracle)
//   2. against a synchronous proxy to the SettingsManager exported by pi-port's
//      real extension host (Rust-backed entry point)
// The copy changes only the SettingsManager import line and appends a test hook.
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, utimesSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {basename, join} from "node:path";
import {randomUUID} from "node:crypto";
import {fileURLToPath} from "node:url";

const [upstream, vitest, rust, pi] = process.argv.slice(2);
if (!upstream || !vitest || !rust || !pi) {
	console.error("usage: df71-settings-manager.mjs <pi-source-root> <vitest-bin> <pi-port-bin> <official-pi-bin>");
	process.exit(2);
}
const suiteDir = join(upstream, "packages/coding-agent");
const originalPath = join(suiteDir, "test/settings-manager.test.ts");
const shimUrl = new URL("./df71-settings-manager-shim.mjs", import.meta.url).href;
const {cases} = JSON.parse(readFileSync(new URL("./Sd6c79c9bdd.json", import.meta.url)));
const originalName = `settings-manager.oracle.${randomUUID()}.test.ts`;
const oraclePath = join(suiteDir, "test", originalName);
const shimName = `settings-manager.${randomUUID()}.test.ts`;
const shimPath = join(suiteDir, "test", shimName);
const root = mkdtempSync(join(tmpdir(), "df71-settings-manager-"));
const isolatedHome = join(root, "home");
mkdirSync(isolatedHome);
const extension = fileURLToPath(new URL("./df71-settings-manager-bridge.mjs", import.meta.url));

const rows = (report) => report.testResults.flatMap((file) => file.assertionResults);
const fullName = (row) => row.fullName ?? [...(row.ancestorTitles ?? []), row.title].join(" ");

function runPackageManagerInterop(binary) {
	const redactRoot = (value) => {
		const bases = [...new Set([root, `/private${root}`, realpathSync(root)])].sort((a, b) => b.length - a.length);
		for (const base of bases) value = value.split(base).join("$TMP");
		const marker = value.indexOf("$TMP");
		return marker === -1 ? value : "$TMP" + value.slice(marker + 4);
	};
	const packageRoot = join(root, "package-manager");
	const agent = join(packageRoot, "agent");
	const home = join(packageRoot, "home");
	const project = join(packageRoot, "project");
	const localPackage = join(project, "local-pkg");
	mkdirSync(agent, {recursive: true});
	mkdirSync(home, {recursive: true});
	mkdirSync(localPackage, {recursive: true});
	writeFileSync(join(localPackage, "package.json"), JSON.stringify({name: "local-pkg", version: "1.0.0"}));
	const env = {
		...process.env,
		HOME: home,
		PI_CODING_AGENT_DIR: agent,
		PI_OFFLINE: "1",
		NO_COLOR: "1",
		FORCE_COLOR: "0",
	};
	const run = (args, cwd = project) => spawnSync(binary, args, {cwd, env, encoding: "utf8", timeout: 120_000});
	const readSettings = (path) => {
		const parsed = JSON.parse(readFileSync(path, "utf8"));
		return {
			path: redactRoot(path),
			packages: (parsed.packages ?? []).map((pkg) => typeof pkg === "string" ? redactRoot(pkg) : pkg),
		};
	};
	const results = [];
	let result = run(["install", "./local-pkg"]);
	assert.equal(result.status, 0, `global package install failed: ${result.stderr}`);
	results.push({kind: "cli-global-packages", argv: ["{rust}", "install", "./local-pkg"], status: "verified",
		observed: readSettings(join(agent, "settings.json"))});

	mkdirSync(join(project, ".pi"), {recursive: true});
	result = run(["install", "./local-pkg", "-l", "--approve"]);
	assert.equal(result.status, 0, `project package install failed: ${result.stderr}`);
	results.push({kind: "cli-project-packages", argv: ["{rust}", "install", "./local-pkg", "-l", "--approve"],
		status: "verified", observed: readSettings(join(project, ".pi", "settings.json"))});

	const untrustedProject = join(packageRoot, "untrusted-project");
	mkdirSync(untrustedProject, {recursive: true});
	cpSync(localPackage, join(untrustedProject, "local-pkg"), {recursive: true});
	result = run(["install", "./local-pkg", "-l", "--no-approve"], untrustedProject);
	assert.equal(result.status, 1, "untrusted project package install unexpectedly succeeded");
	assert.ok(!existsSync(join(untrustedProject, ".pi", "settings.json")));
	results.push({kind: "cli-untrusted-project-packages",
		argv: ["{rust}", "install", "./local-pkg", "-l", "--no-approve"], status: "verified",
		observed: "refused untrusted project write; project/.pi/settings.json absent"});
	return results;
}

async function runSettingsManagerProbes(binary) {
	const probeRoot = join(root, "settings-manager-probes");
	const agent = join(probeRoot, "agent");
	const project = join(probeRoot, "project");
	const probeBridge = join(probeRoot, "bridge");
	mkdirSync(agent, {recursive: true});
	mkdirSync(project, {recursive: true});
	mkdirSync(join(probeBridge, "responses"), {recursive: true});
	const previous = {};
	for (const [key, value] of Object.entries({
		PI_DF71_BIN: binary,
		PI_DF71_EXTENSION: extension,
		PI_DF71_BRIDGE_DIR: probeBridge,
		PI_DF71_CWD: suiteDir,
		PI_DF71_HOME: isolatedHome,
		PI_DF71_AGENT_DIR: agent,
		PI_OFFLINE: "1",
		NO_COLOR: "1",
		FORCE_COLOR: "0",
	})) {
		previous[key] = process.env[key];
		process.env[key] = value;
	}
	const shim = await import(`${shimUrl}?probe=${randomUUID()}`);
	try {
		const result = shim.runSettingsManagerConcurrencyProbe(project, agent);
		assert.equal(result.queueOrdered, true, "save queue lost the last writer's value or independent writer updates");
		assert.equal(result.externalEditsPreserved, true, "settings save did not preserve external unmodified fields");
		for (const stale of [false, true]) {
			const lockAgent = join(probeRoot, stale ? "stale" : "active");
			mkdirSync(lockAgent);
			const file = join(lockAgent, "settings.json");
			const lock = file + ".lock";
			writeFileSync(file, JSON.stringify({theme: "light"}));
			mkdirSync(lock);
			if (stale) utimesSync(lock, new Date(0), new Date(0));
			const manager = shim.SettingsManager.create(project, lockAgent);
			assert.equal(manager.getTheme(), stale ? "light" : undefined);
			const errors = manager.drainErrors().map(({scope, error}) => [scope, error.code, error.file]);
			assert.deepEqual(errors, stale ? [] : [["global", "ELOCKED", file]]);
			assert.equal(existsSync(lock), !stale);
		}
		return result;
	} finally {
		await shim.shutdownSettingsManagerAdapter();
		for (const [key, value] of Object.entries(previous)) {
			if (value === undefined) delete process.env[key];
			else process.env[key] = value;
		}
	}
}

function runSuite(name, binary) {
	const runDir = mkdtempSync(join(root, "run-"));
	const agentDir = join(runDir, "agent");
	const bridgeDir = join(runDir, "bridge");
	mkdirSync(agentDir);
	mkdirSync(join(bridgeDir, "responses"), {recursive: true});
	const output = join(root, `${name}.json`);
	const result = spawnSync(vitest, [
		"run", `test/${name}`, "--maxWorkers=1", "--reporter=json", `--outputFile=${output}`,
	], {
		cwd: suiteDir,
		stdio: "inherit",
		env: {
			...process.env,
			HOME: isolatedHome,
			PI_CODING_AGENT_DIR: agentDir,
			PI_DF71_BIN: binary,
			PI_DF71_EXTENSION: extension,
			PI_DF71_BRIDGE_DIR: bridgeDir,
			PI_DF71_CWD: suiteDir,
			PI_DF71_HOME: isolatedHome,
			PI_DF71_AGENT_DIR: agentDir,
			PI_OFFLINE: "1",
			NO_COLOR: "1",
			FORCE_COLOR: "0",
		},
	});
	if (!existsSync(output)) assert.fail(`Vitest did not write a report for ${name} (status ${result.status})`);
	const report = JSON.parse(readFileSync(output, "utf8"));
	rmSync(output, {force: true});
	return {report, status: result.status, tracePath: join(bridgeDir, "trace.jsonl")};
}

try {
    const source = readFileSync(originalPath, "utf8");
    const fixture = source.replace('join(process.cwd(), "test-settings-tmp")', JSON.stringify(join(root, "settings-fixture")));
    assert.notEqual(fixture, source, "failed to isolate the settings fixture");
    writeFileSync(oraclePath, fixture, {flag: "wx"});
    const expected = cases.map(row => row.fullName).sort();
    const oracle = runSuite(originalName, pi);
    assert.equal(oracle.status, 0);
    const originalRows = rows(oracle.report);
    assert.deepEqual(originalRows.map(fullName).sort(), expected);
    assert.ok(originalRows.every(row => row.status === "passed"));
    const adapted = fixture.replace('import { type Settings, SettingsManager } from "../src/core/settings-manager.ts";',
        `import { type Settings, SettingsManager } from ${JSON.stringify(shimUrl)};`);
    assert.notEqual(adapted, fixture);
    const prelude = `import { afterAll as __piAfterAll, beforeEach as __piBeforeEach } from "vitest";
import { shutdownSettingsManagerAdapter as __piShutdownSettingsManager } from ${JSON.stringify(shimUrl)};
__piBeforeEach((context) => {
    const names = [];
    for (let task = context.task; task; task = task.suite) names.unshift(task.name);
    globalThis.__PI_DF71_TEST__ = names.join(" ");
});
__piAfterAll(() => __piShutdownSettingsManager());
`;
    writeFileSync(shimPath, prelude + adapted, {flag: "wx"});

    let referenceInterop;
    for (const [name, binary] of [["official", pi], ["Rust", rust]]) {
        const hosted = runSuite(shimName, binary);
        const hostedRows = rows(hosted.report);
        assert.deepEqual(hostedRows.map(fullName).sort(), expected);
        const trace = readFileSync(hosted.tracePath, "utf8").trim().split("\n").map(line => JSON.parse(line));
        let failures = 0;
        for (const record of cases) {
            const row = hostedRows.find(item => fullName(item) === record.fullName);
            if (record.status === "blocked" && name === "official" && row.status === "failed") {
                assert.equal(record.title, "should fall back to platform defaults");
                assert.match(row.failureMessages.join("\n"), /notepad|nano/);
                failures++;
                continue;
            }
            assert.equal(row.status, "passed", `${name}: ${record.fullName}: ${row.failureMessages.join("\n")}`);
            const ops = trace.filter(entry => entry.test === record.fullName).map(entry => entry.op);
            assert.deepEqual([...new Set(ops)].sort(), record.operations, `${name}: ${record.fullName}`);
        }
        assert.equal(hosted.status, failures ? 1 : 0);
        console.log(`${name}: ${hostedRows.length - failures}/${expected.length} settings cases passed`);
        await runSettingsManagerProbes(binary);
        const interop = runPackageManagerInterop(binary);
        if (name === "official") referenceInterop = interop;
        else assert.deepEqual(interop, referenceInterop);
        rmSync(join(root, "settings-manager-probes"), {recursive: true});
        rmSync(join(root, "package-manager"), {recursive: true});
    }
} finally {
    rmSync(oraclePath, {force: true});
    rmSync(shimPath, {force: true});
    rmSync(root, {recursive: true, force: true});
}
