#!/usr/bin/env node
// Repeatable Pi-vs-Rust runner for packages/coding-agent/test/tools.test.ts.
//
//   node tests/reference/run-tools-suite.mjs \
//     --upstream /path/to/pinned/pi \
//     --suite /path/to/pinned/pi/packages/coding-agent/test/tools.test.ts \
//     --rust-tests /path/to/pi-port-test-binary \
//     --report tests/reference/upstream-suites/S13eeb01daf.json
//
// The coordinator supplies --rust-tests from `cargo test --no-run --bin pi-port`
// and substitutes {upstream}, {suite} and {rust_tests} in the report argv.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../..");
const REPORT_DIR = path.join(ROOT, "tests/reference/upstream-suites");
const SUITE = "packages/coding-agent/test/tools.test.ts";
const PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32";
const ADAPTER = path.join(HERE, "tools-suite-adapter.mjs");
const CONFIG = path.join(HERE, "vitest-tools-suite.config.mjs");
const DEFAULT_REPORT = path.join(REPORT_DIR, "S13eeb01daf.json");
const ARGV = [
	"node",
	"tests/reference/run-tools-suite.mjs",
	"--upstream",
	"{upstream}",
	"--suite",
	"{suite}",
	"--rust-tests",
	"{rust_tests}",
];

function parseArgs(argv) {
	const values = {};
	for (let i = 0; i < argv.length; i++) {
		const key = argv[i];
		if (!key?.startsWith("--")) throw new Error(`bad argument ${key ?? ""}`);
		if (key === "--update-report") {
			values["update-report"] = true;
			continue;
		}
		const value = argv[++i];
		if (value === undefined) throw new Error(`missing value for ${key}`);
		values[key.slice(2)] = value;
	}
	for (const key of ["upstream", "suite", "rust-tests"]) {
		if (!values[key]) throw new Error(`missing --${key}`);
	}
	return values;
}

function run(command, args, options) {
	const result = spawnSync(command, args, { encoding: "utf8", ...options });
	if (result.error) throw result.error;
	return result;
}

function readJson(file) {
	return JSON.parse(fs.readFileSync(file, "utf8"));
}

function unescapeTitle(title) {
	return title.replace(/\\n/g, " ").replace(/\\'/g, "'");
}

function sourceCases(sourceText) {
	const cases = [];
	const push = (regex, kind) => {
		for (const match of sourceText.matchAll(regex)) {
			const line = sourceText.slice(0, match.index).split("\n").length;
			cases.push({ title: unescapeTitle(match[2]), line, kind });
		}
	};
	push(
		/\b(?:test|it)(?:\.(?:skip|only|todo|concurrent|sequential))?\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1/g,
		"literal",
	);
	push(/\bit\.skipIf\s*\([^)]*\)\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1/g, "skipIf");
	cases.sort((a, b) => a.line - b.line);
	return cases;
}

function sourceSections(sourceText) {
	const sections = [];
	const regex = /\bdescribe\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1/g;
	for (const match of sourceText.matchAll(regex)) {
		sections.push({ title: unescapeTitle(match[2]), line: sourceText.slice(0, match.index).split("\n").length });
	}
	return sections;
}

function sectionFor(sections, line) {
	let current = "";
	for (const section of sections) {
		if (section.line > line) break;
		current = section.title;
	}
	return current;
}

function normalize(value) {
	return value.replace(/\s*>\s*/g, " ").replace(/\s+/g, " ").trim();
}

function findVitest(upstream) {
	const candidates = [
		path.join(upstream, "node_modules/.bin/vitest"),
		path.join(upstream, "packages/coding-agent/node_modules/.bin/vitest"),
	];
	for (const candidate of candidates) if (fs.existsSync(candidate)) return candidate;
	throw new Error(`could not find vitest under ${upstream}`);
}

// The oracle and the Rust adapter both shell out to fd/rg.  Do not rely on the
// caller's HOME or PATH: the coordinator deliberately runs this with a fresh
// HOME.  Resolve the executables from an explicit option, an environment
// override, the host's real home, or PATH, and prepend their directories for
// both phases.  Only the two executables are exposed; no Pi config or
// credentials are copied into the fresh HOME.
function resolveTool(name, explicit) {
	const filename = name + (process.platform === "win32" ? ".exe" : "");
	const envName = `PI_TOOLS_SUITE_${name.toUpperCase()}`;
	const candidates = [];
	if (explicit) candidates.push(explicit);
	if (process.env[envName]) candidates.push(process.env[envName]);
	const realHome = os.userInfo().homedir;
	candidates.push(path.join(realHome, ".pi", "agent", "bin", filename));
	for (const directory of (process.env.PATH ?? "").split(path.delimiter)) {
		if (directory) candidates.push(path.join(directory, filename));
	}
	for (const candidate of candidates) {
		try {
			if (fs.statSync(candidate).isFile()) {
				fs.accessSync(candidate, fs.constants.X_OK);
				return fs.realpathSync(candidate);
			}
		} catch {}
	}
	throw new Error(`could not find ${filename}; pass --${name} or set ${envName}`);
}

function toolEnvironment(tools) {
	const directories = [...new Set([path.dirname(tools.fd), path.dirname(tools.rg)])];
	return {
		PATH: [...directories, process.env.PATH ?? ""].filter(Boolean).join(path.delimiter),
		PI_TOOLS_SUITE_FD: tools.fd,
		PI_TOOLS_SUITE_RG: tools.rg,
	};
}

function reportRows(report) {
	return [
		...(report.cases ?? []).map((entry) => ({ ...entry, kind: "literal" })),
		...(report.generated_cases ?? []).map((entry) => ({ ...entry, kind: entry.kind ?? "generated" })),
	];
}

// Regenerating the report must not silently turn a previously native case into
// a passthrough case.  A future adapter that stops logging Rust-backed calls
// recomputes those rows as ts-only and fails this comparison instead of
// appearing verified on replay.
function compareCaseStatuses(report, baselinePath) {
	if (!fs.existsSync(baselinePath)) return;
	const baseline = readJson(baselinePath);
	const key = (entry) => `${entry.kind}\0${entry.line}\0${entry.title}`;
	const expected = new Map(reportRows(baseline).map((entry) => [key(entry), entry]));
	const actual = new Map(reportRows(report).map((entry) => [key(entry), entry]));
	const problems = [];
	for (const [caseKey, now] of actual) {
		const before = expected.get(caseKey);
		if (!before) {
			problems.push(`new case ${now.line} ${JSON.stringify(now.title)} (${now.status})`);
		} else if (before.status !== now.status) {
			problems.push(
				`${now.line} ${JSON.stringify(now.title)}: checked-in ${before.status}, recomputed ${now.status}`,
			);
		}
	}
	for (const [caseKey, before] of expected) {
		if (!actual.has(caseKey)) problems.push(`missing case ${before.line} ${JSON.stringify(before.title)}`);
	}
	if (problems.length) {
		throw new Error(`case statuses differ from ${path.relative(ROOT, baselinePath)}:\n${problems.join("\n")}`);
	}
}

function runPhase({ phase, upstream, suite, packageRoot, work, log, serverPort, tools, temp }) {
	const json = path.join(work, `${phase}.json`);
	const fd = fs.openSync(log, "a");
	try {
		const env = {
			...process.env,
			...toolEnvironment(tools),
			TMPDIR: temp,
			TMP: temp,
			TEMP: temp,
			PI_TOOLS_SUITE_PHASE: phase,
			PI_TOOLS_SUITE_UPSTREAM: upstream,
			PI_TOOLS_SUITE_FILE: suite,
			PI_TOOLS_SUITE_ADAPTER: ADAPTER,
			PI_TOOLS_SUITE_MODES: path.join(work, `modes-${phase}.jsonl`),
			PI_TOOLS_SUITE_DEBUG: process.env.PI_TOOLS_SUITE_DEBUG ?? "0",
		};
		if (serverPort) env.PI_TOOLS_SUITE_SERVER_PORT = String(serverPort);
		const result = run(
			findVitest(upstream),
			["--run", "--config", CONFIG, path.relative(packageRoot, suite), "--reporter=json", `--outputFile=${json}`],
			{ cwd: packageRoot, env, stdio: ["ignore", fd, fd] },
		);
		const report = fs.existsSync(json) ? readJson(json) : null;
		return { status: result.status, report, log };
	} finally {
		fs.closeSync(fd);
	}
}

function phaseSummary(report) {
	if (!report) return null;
	return {
		total: report.numTotalTests,
		passed: report.numPassedTests,
		failed: report.numFailedTests,
		pending: report.numPendingTests,
		todo: report.numTodoTests,
		success: report.success,
	};
}

function failureMessages(report) {
	if (!report) return ["vitest did not write a JSON report"];
	return report.testResults.flatMap((file) =>
		file.assertionResults
			.filter((test) => test.status === "failed")
			.map((test) => `${test.fullName}: ${test.failureMessages.join("\n")}`),
	);
}

function pairCases(cases, oracle) {
	const assertions = oracle?.testResults?.flatMap((file) => file.assertionResults) ?? [];
	if (assertions.length !== cases.length) {
		throw new Error(`oracle has ${assertions.length} tests for ${cases.length} source cases`);
	}
	return cases.map((row, index) => {
		const assertion = assertions[index];
		if (assertion.title !== row.title) {
			throw new Error(`oracle order mismatch at ${index}: ${assertion.title} != ${row.title}`);
		}
		return { ...row, fullName: assertion.fullName, assertion };
	});
}

function modeMap(modesFile, rows) {
	const map = new Map();
	if (!fs.existsSync(modesFile)) return map;
	const byFullName = new Map(rows.map((row) => [normalize(row.fullName), row]));
	const byTitle = new Map();
	for (const row of rows) {
		const list = byTitle.get(row.title) ?? [];
		list.push(row);
		byTitle.set(row.title, list);
	}
	for (const line of fs.readFileSync(modesFile, "utf8").split("\n")) {
		if (!line.trim()) continue;
		const entry = JSON.parse(line);
		let row = byFullName.get(normalize(entry.name));
		if (!row) {
			const candidates = (byTitle.get(entry.name) ?? byTitle.get(normalize(entry.name)) ?? []).filter(
				(candidate) => !entry.kind || candidate.section.toLowerCase().includes(entry.kind),
			);
			row = candidates.length === 1 ? candidates[0] : undefined;
		}
		if (!row) continue;
		const list = map.get(row.fullName) ?? [];
		list.push(entry);
		map.set(row.fullName, list);
	}
	return map;
}

function reasonFor(row, entries) {
	const title = row.title.toLowerCase();
	if (entries.length === 0) {
		if (title.includes("wsl")) {
			return "Pure TypeScript shell-resolution assertion: it calls getShellConfig directly and makes no tool call. Rust's actual legacy-WSL stdin transport classification is covered by src/shell.rs::only_legacy_wsl_launchers_receive_shell_commands_on_stdin.";
		}
		if (title.includes("stdin")) {
			return "Mocks getShellConfig to select stdin command transport; the injection seam is TS-only. Rust's actual legacy-WSL stdin transport classification is covered by src/shell.rs::only_legacy_wsl_launchers_receive_shell_commands_on_stdin.";
		}
		return "Pure TypeScript assertion with no adapter call; no Rust-backed call was made.";
	}
	if (title.includes("process spawn errors")) {
		return "Mocks getShellConfig to force a spawn ENOENT; the injection seam is TS-only. Rust's normal custom-shell path rejects a missing executable in src/shell.rs::upstream_bash_custom_shell_path_resolution, and its process launch failure is covered by src/shell.rs::upstream_bash_process_spawn_failure_is_reported.";
	}
	if (title.includes("shellpath")) {
		return "Mocks getShellConfig and asserts shellPath plumbing; the injection seam is TS-only. Rust's normal custom shell path and missing-path diagnostic are covered by src/shell.rs::upstream_bash_custom_shell_path_resolution.";
	}
	if (title.includes("unknown edit access")) {
		return "Uses SDK-only custom EditOperations to throw an unknown access error; served by Pi's TypeScript implementation.";
	}
	if (title.includes("null exit code")) {
		return "Uses SDK-only custom BashOperations that return a null exit code; the injection seam is TS-only. The production guard is covered by src/shell.rs::upstream_bash_missing_exit_code_is_rejected.";
	}
	if (title.includes("full output path for truncated timeout")) {
		return "Uses SDK-only custom BashOperations that throw timeout/abort errors; the injection seam is TS-only. The production footer is covered by src/shell.rs::tool_truncated_timeout_and_abort_keep_the_full_output_footer.";
	}
	if (title.includes("coalesce streaming")) {
		return "Uses SDK-only custom BashOperations to emit 5000 synthetic chunks; the injection seam is TS-only. Production update coalescing is covered by src/shell.rs::upstream_bash_coalesces_streaming_updates.";
	}
	if (title.includes("trailing newline")) {
		return "Uses SDK-only custom BashOperations to emit 4000 synthetic lines; the injection seam is TS-only. The production line-limit path is covered by src/shell.rs::upstream_bash_trailing_newline_is_not_an_extra_line and src/shell.rs::line_limit_ignores_final_newline_and_spools_complete_output.";
	}
	if (title.includes("utf-8")) {
		return "Uses SDK-only custom BashOperations to split a UTF-8 sequence; the injection seam is TS-only. The production decoder is covered by src/shell.rs::upstream_bash_tool_decodes_split_utf8_chunks and src/shell.rs::decodes_character_and_escape_sequences_across_reads.";
	}
	return "Uses an SDK-only seam; the call was served by Pi's TypeScript implementation and is not Rust parity evidence.";
}

async function waitForPort(portFile, child, timeoutMs) {
	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		if (fs.existsSync(portFile)) {
			const text = fs.readFileSync(portFile, "utf8").trim();
			if (text) return Number(text);
		}
		if (child.exitCode !== null) throw new Error(`Rust adapter server exited with ${child.exitCode}`);
		await new Promise((resolve) => setTimeout(resolve, 50));
	}
	throw new Error(`Rust adapter server did not publish a port within ${timeoutMs}ms`);
}

async function main() {
	const args = parseArgs(process.argv.slice(2));
	const started = Date.now();
	const upstream = path.resolve(args.upstream);
	const suite = path.resolve(args.suite);
	const rustTests = path.resolve(args["rust-tests"]);
	if (!suite.startsWith(`${upstream}${path.sep}`)) throw new Error("--suite must be inside --upstream");
	const relativeSuite = path.relative(upstream, suite).split(path.sep).join("/");
	if (relativeSuite !== SUITE) throw new Error(`expected ${SUITE}, got ${relativeSuite}`);
	const pin = run("git", ["-C", upstream, "rev-parse", "HEAD"]).stdout.trim();
	if (pin !== PIN) throw new Error(`expected pin ${PIN}, got ${pin}`);
	const packageRoot = path.join(upstream, "packages/coding-agent");
	const tools = {
		fd: resolveTool("fd", args.fd),
		rg: resolveTool("rg", args.rg),
	};
	const work = fs.mkdtempSync(path.join(os.tmpdir(), "pi-tools-suite-"));
	const phaseTemps = {
		pi: path.join(work, "tmp-pi"),
		rust: path.join(work, "tmp-rust"),
	};
	fs.mkdirSync(phaseTemps.pi, { recursive: true });
	fs.mkdirSync(phaseTemps.rust, { recursive: true });
	const log = path.join(work, "run.log");
	fs.writeFileSync(log, "");

	const oracle = runPhase({
		phase: "pi",
		upstream,
		suite,
		packageRoot,
		work,
		log,
		tools,
		temp: phaseTemps.pi,
	});
	const oracleSummary = phaseSummary(oracle.report);
	if (!oracleSummary || oracleSummary.total !== 85 || oracleSummary.failed !== 0) {
		throw new Error(`Pi oracle failed: ${JSON.stringify(oracleSummary)}\n${failureMessages(oracle.report).join("\n")}`);
	}

	const portFile = path.join(work, "server.port");
	const serverLog = fs.openSync(log, "a");
	const server = spawn(
		rustTests,
		["--ignored", "--exact", "tools::tests::upstream_suite_adapter", "--nocapture"],
		{
			cwd: ROOT,
			env: {
				...process.env,
				...toolEnvironment(tools),
				TMPDIR: phaseTemps.rust,
				TMP: phaseTemps.rust,
				TEMP: phaseTemps.rust,
				PI_TOOLS_SUITE_PORT_FILE: portFile,
			},
			stdio: ["ignore", "ignore", serverLog],
		},
	);
	let rustRun;
	try {
		const port = await waitForPort(portFile, server, 30000);
		rustRun = runPhase({
			phase: "rust",
			upstream,
			suite,
			packageRoot,
			work,
			log,
			serverPort: port,
			tools,
			temp: phaseTemps.rust,
		});
	} finally {
		server.kill("SIGTERM");
		await new Promise((resolve) => {
			if (server.exitCode !== null) return resolve();
			server.once("exit", resolve);
			setTimeout(resolve, 2000);
		});
	}
	const rustSummary = phaseSummary(rustRun.report);
	const failures = failureMessages(rustRun.report);
	const sourceText = fs.readFileSync(suite, "utf8");
	const rows = sourceCases(sourceText);
	const sections = sourceSections(sourceText);
	for (const row of rows) row.section = sectionFor(sections, row.line);
	const paired = pairCases(rows, oracle.report);
	const modes = modeMap(path.join(work, "modes-rust.jsonl"), paired);
	const rustAssertions = rustRun.report?.testResults?.flatMap((file) => file.assertionResults) ?? [];
	if (rustAssertions.length !== paired.length) {
		throw new Error(`Rust phase has ${rustAssertions.length} tests for ${paired.length} source cases`);
	}

	const cases = [];
	const generated = [];
	for (let index = 0; index < paired.length; index++) {
		const row = paired[index];
		const rustAssertion = rustAssertions[index];
		if (rustAssertion.title !== row.title) {
			throw new Error(`Rust order mismatch at ${index}: ${rustAssertion.title} != ${row.title}`);
		}
		const entries = modes.get(row.fullName) ?? [];
		const budget = { line: row.line, title: row.title };
		if (rustAssertion.status !== "passed") {
			budget.status = "divergent";
			budget.reason = `Rust phase test ${rustAssertion.status}: ${rustAssertion.failureMessages.join("\n")}`;
		} else if (entries.some((entry) => entry.mode === "passthrough") || entries.length === 0) {
			budget.status = "ts-only";
			budget.reason = reasonFor(row, entries);
		} else {
			budget.status = "verified";
			budget.evidence = entries.some((entry) => entry.mode === "sdk")
				? "src/extensions/core-api.mjs" : "src/tools.rs::upstream_suite_adapter";
			if (entries.some((entry) => entry.mode === "sdk")) budget.sdk_calls = entries.filter((entry) => entry.mode === "sdk").length;
			budget.rust_backed_calls = entries.filter((entry) => entry.mode === "rust").length;
		}
		if (row.kind === "literal") cases.push(budget);
		else generated.push({ ...budget, fullName: row.fullName, kind: row.kind });
	}

	const modeEntries = [...modes.values()].flat();
	const summary = {
		literal: Object.fromEntries(
			["verified", "divergent", "blocked", "ts-only"].map((status) => [
				status,
				cases.filter((entry) => entry.status === status).length,
			]),
		),
		generated: Object.fromEntries(
			["verified", "divergent", "blocked", "ts-only"].map((status) => [
				status,
				generated.filter((entry) => entry.status === status).length,
			]),
		),
		adapter_calls: modeEntries.filter((entry) => entry.mode === "rust").length,
		sdk_calls: modeEntries.filter((entry) => entry.mode === "sdk").length,
		adapter_passthrough_calls: modeEntries.filter((entry) => entry.mode === "passthrough").length,
		oracle: oracleSummary,
		rust: rustSummary,
	};
	const report = {
		suite: SUITE,
		pin,
		argv: ARGV,
		seconds: Number(((Date.now() - started) / 1000).toFixed(3)),
		cases,
		generated_cases: generated,
		summary,
	};
	if (!args["update-report"]) compareCaseStatuses(report, DEFAULT_REPORT);
	if (args["update-report"] || args.report) {
		const dest = path.resolve(ROOT, args.report ?? DEFAULT_REPORT);
		fs.mkdirSync(path.dirname(dest), { recursive: true });
		fs.writeFileSync(dest, `${JSON.stringify(report, null, 2)}\n`);
	}
	process.stdout.write(`${JSON.stringify(summary, null, 2)}\n`);
	if (rustRun.status !== 0 || failures.length > 0) {
		process.stderr.write(`${failures.join("\n")}\n`);
		return 1;
	}
	fs.rmSync(work, {recursive:true, force:true});
	return 0;
}

main()
	.then((code) => {
		process.exitCode = code;
	})
	.catch((error) => {
		process.stderr.write(`${error.stack ?? error}\n`);
		process.exitCode = 1;
	});
