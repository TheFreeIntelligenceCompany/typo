// Runs Pi 1.0.0's unmodified settings-manager suite twice:
//   1. against the upstream TypeScript implementation (oracle)
//   2. against a synchronous proxy to the SettingsManager exported by pi-port's
//      real extension host (Rust-backed entry point)
// The copy changes only the SettingsManager import line and appends a test hook.
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync} from "node:fs";
import {homedir, tmpdir} from "node:os";
import {basename, join} from "node:path";
import {randomUUID} from "node:crypto";
import {fileURLToPath} from "node:url";

const [upstream, vitest, binary] = process.argv.slice(2);
if (!upstream || !vitest || !binary) {
	console.error("usage: df71-settings-manager.mjs <pi-source-root> <vitest-bin> <pi-port-bin>");
	process.exit(2);
}
const suiteDir = join(upstream, "packages/coding-agent");
const originalPath = join(suiteDir, "test/settings-manager.test.ts");
const shimUrl = new URL("./df71-settings-manager-shim.mjs", import.meta.url).href;
const reportPath = process.env.PI_DF71_REPORT
	?? fileURLToPath(new URL("./DF71-public-settings-manager.json", import.meta.url));
const expectHostPass = process.env.PI_DF71_EXPECT_HOST_PASS !== "0";
const referencePath = process.env.PI_DF71_REFERENCE_REPORT;
const originalName = "settings-manager.test.ts";
const shimName = `settings-manager.${randomUUID()}.test.ts`;
const shimPath = join(suiteDir, "test", shimName);
const root = mkdtempSync(join(tmpdir(), "df71-settings-manager-"));
const agentDir = join(root, "agent");
const bridgeDir = join(root, "bridge");
mkdirSync(agentDir, {recursive: true});
mkdirSync(join(bridgeDir, "responses"), {recursive: true});
const extension = fileURLToPath(new URL("./df71-settings-manager-bridge.mjs", import.meta.url));
const tracePath = join(bridgeDir, "trace.jsonl");

const rows = (report) => report.testResults.flatMap((file) => file.assertionResults);
const fullName = (row) => row.fullName ?? [...(row.ancestorTitles ?? []), row.title].join(" ");

function runPackageManagerInterop() {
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

async function runSettingsManagerProbes() {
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
		PI_DF71_HOME: homedir(),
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
		return result;
	} finally {
		await shim.shutdownSettingsManagerAdapter();
		for (const [key, value] of Object.entries(previous)) {
			if (value === undefined) delete process.env[key];
			else process.env[key] = value;
		}
	}
}

function runSuite(name) {
	const output = join(root, `${name}.json`);
	const result = spawnSync(vitest, [
		"run", `test/${name}`, "--maxWorkers=1", "--reporter=json", `--outputFile=${output}`,
	], {
		cwd: suiteDir,
		stdio: "inherit",
		env: {
			...process.env,
			HOME: homedir(),
			PI_CODING_AGENT_DIR: agentDir,
			PI_DF71_BIN: binary,
			PI_DF71_EXTENSION: extension,
			PI_DF71_BRIDGE_DIR: bridgeDir,
			PI_DF71_CWD: suiteDir,
			PI_DF71_HOME: homedir(),
			PI_DF71_AGENT_DIR: agentDir,
			PI_OFFLINE: "1",
			NO_COLOR: "1",
			FORCE_COLOR: "0",
		},
	});
	if (!existsSync(output)) assert.fail(`Vitest did not write a report for ${name} (status ${result.status})`);
	const report = JSON.parse(readFileSync(output, "utf8"));
	rmSync(output, {force: true});
	return {report, status: result.status};
}

let shimSource;
try {
	const oracle = runSuite(originalName);
	const oracleRows = rows(oracle.report);
	assert.equal(oracle.status, 0, "upstream settings-manager suite failed");
	assert.equal(oracleRows.length, 51, "expected 51 upstream cases");
	assert.ok(oracleRows.every((row) => row.status === "passed"), "upstream settings-manager cases did not all pass");

	const oracleNames = oracleRows.map(fullName).sort();
	const source = readFileSync(originalPath, "utf8")
		.replace('import { type Settings, SettingsManager } from "../src/core/settings-manager.ts";',
			`import { type Settings, SettingsManager } from ${JSON.stringify(shimUrl)};`);
	assert.notEqual(source, readFileSync(originalPath, "utf8"), "original SettingsManager import was not replaced");
	const prelude = `import { afterAll as __piAfterAll, beforeEach as __piBeforeEach } from "vitest";
import { shutdownSettingsManagerAdapter as __piShutdownSettingsManager } from ${JSON.stringify(shimUrl)};
__piBeforeEach((context) => {
	const names = [];
	for (let task = context.task; task; task = task.suite) names.unshift(task.name);
	globalThis.__PI_DF71_TEST__ = names.join(" ");
});
__piAfterAll(() => __piShutdownSettingsManager());
`;
	shimSource = prelude + source;
	writeFileSync(shimPath, shimSource, {flag: "wx"});

	const hosted = runSuite(basename(shimPath));
	const hostedRows = rows(hosted.report);
	if (hosted.status !== 0) {
		for (const row of hostedRows.filter((item) => item.status !== "passed")) {
			console.error(`${fullName(row)}: ${row.failureMessages.join("\n")}`);
		}
	}
	if (expectHostPass) assert.equal(hosted.status, 0, "host-backed settings-manager suite failed");
	assert.deepEqual(hostedRows.map(fullName).sort(), oracleNames, "host-backed case set differs from upstream");
	if (expectHostPass) assert.ok(hostedRows.every((row) => row.status === "passed"), "host-backed settings-manager cases did not all pass");

	const settingsManagerProbes = await runSettingsManagerProbes();
	const packageManager = expectHostPass ? runPackageManagerInterop() : undefined;
	const trace = existsSync(tracePath)
		? readFileSync(tracePath, "utf8").trim().split("\n").filter(Boolean).map((line) => JSON.parse(line))
		: [];
	const cases = hostedRows.map((row) => {
		const name = fullName(row);
		const observations = trace.filter((entry) => entry.test === name);
		assert.ok(observations.length > 0, `no host-backed SettingsManager calls observed for ${name}`);
		return {
			full_name: name,
			title: row.title,
			status: row.status,
			operations: observations.map(({op, args, result, error}) => ({
				op,
				...(args === undefined ? {} : {args}),
				...(result === undefined ? {} : {result}),
				...(error === undefined ? {} : {error}),
			})),
		};
	});
	const reference = referencePath && existsSync(referencePath) ? JSON.parse(readFileSync(referencePath, "utf8")) : undefined;
	const report = {
		schema: 1,
		source: "Pi 1.0.0 packages/coding-agent/test/settings-manager.test.ts",
		upstream_revision: spawnSync("git", ["rev-parse", "HEAD"], {cwd: upstream, encoding: "utf8"}).stdout.trim(),
		binary,
		oracle: {
			runner: "upstream TypeScript via Vitest",
			cases: oracleRows.length,
			passed: oracleRows.filter((row) => row.status === "passed").length,
			titles: oracleNames,
		},
		settings_manager_probes: {
			save_queue_order_and_independent_writers: settingsManagerProbes,
		},
		...(packageManager ? {
			package_manager_interop: {
				verified: packageManager.length,
				results: packageManager,
			},
		} : {}),
		host: {
			runner: "original suite + synchronous proxy to SettingsManager exported by pi-port extension host",
			cases: hostedRows.length,
			passed: hostedRows.filter((row) => row.status === "passed").length,
			cases_with_real_host_calls: cases.filter((item) => item.operations.length > 0).length,
			distinct_operations: [...new Set(trace.map((entry) => entry.op))].sort(),
		},
		...(reference ? {
			reference: {
				binary: reference.binary,
				oracle: reference.oracle,
				host: reference.host,
				divergent_cases: reference.cases.filter((item) => item.status !== "passed").map((item) => ({
					full_name: item.full_name,
					title: item.title,
					status: item.status,
					operations: item.operations,
				})),
				notes: "The standalone Pi 1.0.0 binary's bundled getExternalEditorCommand hardcodes 'nano' after VISUAL/EDITOR; the v1.0.0 tag source and the original suite expect 'notepad' on win32. The Rust host matches the tag source.",
			},
		} : {}),
		cases,
	};
	writeFileSync(reportPath, JSON.stringify(report, null, 2) + "\n");
	console.log(`settings-manager: oracle ${report.oracle.passed}/${report.oracle.cases}, host ${report.host.passed}/${report.host.cases}, evidence ${reportPath}`);
} finally {
	rmSync(shimPath, {force: true});
	rmSync(join(suiteDir, "test-settings-tmp"), {recursive: true, force: true});
	rmSync(root, {recursive: true, force: true});
}
