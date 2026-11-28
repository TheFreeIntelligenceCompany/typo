#!/usr/bin/env node
// Replay one upstream Vitest file against a Rust adapter without translating
// the upstream assertions. The original file runs twice: once against Pi and
// once with the exports of its target module replaced by adapter outputs.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const SETUP_SOURCE = String.raw`
import { afterAll, expect, vi } from "vitest";
import fs from "node:fs";

const H = vi.hoisted(() => ({
  cfg: JSON.parse(process.env.PI_VITEST_SUITE_CONFIG),
  calls: [],
  missing: [],
}));

function save() {
  fs.writeFileSync(H.cfg.calls, JSON.stringify(H.calls));
  if (H.cfg.phase === "rust") {
    fs.writeFileSync(H.cfg.missing, JSON.stringify(H.missing));
  }
}

let table = null;
if (H.cfg.phase === "rust") {
  const inputs = JSON.parse(fs.readFileSync(H.cfg.inputs, "utf8"));
  const outputs = JSON.parse(fs.readFileSync(H.cfg.outputs, "utf8"));
  if (inputs.length !== outputs.length) {
    throw new Error("adapter output count does not match input count");
  }
  table = new Map();
  inputs.forEach((input, index) => {
    table.set(JSON.stringify([input.op, input.args]), outputs[index]);
  });
}

vi.mock(H.cfg.target, async (importOriginal) => {
  const actual = H.cfg.phase === "pi" ? await importOriginal() : null;
  const replacement = {};
  for (const operation of H.cfg.ops) {
    replacement[operation] = (...args) => {
      const name = expect.getState().currentTestName;
      const stableArgs = JSON.parse(JSON.stringify(args));
      H.calls.push({ name, op: operation, args: stableArgs });
      save();
      if (H.cfg.phase === "rust") {
        const key = JSON.stringify([operation, stableArgs]);
        if (!table.has(key)) {
          H.missing.push({ name, op: operation, args: stableArgs });
          save();
          throw new Error("additional adapter input needed for " + operation);
        }
        return structuredClone(table.get(key));
      }
      return actual[operation](...args);
    };
  }
  return replacement;
});

afterAll(save);
`;

function die(message) {
  console.error(message);
  process.exit(2);
}

function findUp(start, predicate) {
  let current = path.resolve(start);
  while (true) {
    if (predicate(current)) return current;
    const parent = path.dirname(current);
    if (parent === current) return null;
    current = parent;
  }
}

function run(command, args, env) {
  const started = performance.now();
  const result = spawnSync(command, args, {
    cwd: env.PI_VITEST_CWD,
    encoding: "utf8",
    env,
    maxBuffer: 64 * 1024 * 1024,
  });
  return { result, milliseconds: performance.now() - started };
}

function readJson(file, fallback) {
  if (!fs.existsSync(file)) return fallback;
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

function groupCalls(calls) {
  const counts = {};
  for (const call of calls) {
    counts[call.name] = (counts[call.name] ?? 0) + 1;
  }
  return counts;
}

function main(argv) {
  const separator = argv.indexOf("--");
  if (separator < 0 || argv.length < separator + 2) {
    die(
      "usage: run-vitest-suite.mjs SUITE MODULE EXPORTS -- ADAPTER [ARGS...]\n" +
        "  SUITE   upstream .test.ts path\n" +
        "  MODULE  target module specifier relative to SUITE\n" +
        "  EXPORTS comma-separated exported functions to replace",
    );
  }
  const [suiteArg, specifier, exportsArg] = argv.slice(0, separator);
  const adapter = argv[separator + 1];
  const adapterArgs = argv.slice(separator + 2);
  if (!suiteArg || !specifier || !exportsArg) die("missing suite, module, or exports");

  const suite = fs.realpathSync(suiteArg);
  const packageRoot = findUp(path.dirname(suite), (dir) =>
    fs.existsSync(path.join(dir, "vitest.config.ts")),
  );
  if (!packageRoot) die(`no vitest.config.ts above ${suite}`);
  const upstreamRoot = findUp(packageRoot, (dir) =>
    fs.existsSync(path.join(dir, "node_modules", "vitest", "vitest.mjs")),
  );
  if (!upstreamRoot) die(`no node_modules/vitest above ${packageRoot}`);
  const vitest = path.join(upstreamRoot, "node_modules", "vitest", "vitest.mjs");
  const target = fs.realpathSync(fileURLToPath(new URL(specifier, pathToFileURL(suite))));
  const operations = exportsArg.split(",").map((value) => value.trim()).filter(Boolean);
  if (operations.length === 0) die("at least one export is required");

  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), "pi-vitest-suite-"));
  process.on("exit", () => fs.rmSync(temporary, { recursive: true, force: true }));
  const profile = path.join(temporary, "home");
  fs.mkdirSync(profile);
  const profileEnv = { ...process.env, HOME: profile, USERPROFILE: profile,
    PI_CODING_AGENT_DIR: path.join(profile, ".pi", "agent") };
  const setup = path.join(temporary, "setup.mjs");
  const config = path.join(temporary, "vitest.config.mts");
  const inputs = path.join(temporary, "inputs.json");
  const outputs = path.join(temporary, "outputs.json");
  const callsFile = (phase) => path.join(temporary, `${phase}-calls.json`);
  const missingFile = path.join(temporary, "missing.json");
  const reportFile = (phase) => path.join(temporary, `${phase}-report.json`);
  fs.writeFileSync(setup, SETUP_SOURCE);
  const baseConfig = path.join(packageRoot, "vitest.config.ts");
  const cacheDir = path.join(temporary, "vite-cache");
  fs.writeFileSync(
    config,
    `import base from ${JSON.stringify(baseConfig)};\n` +
      `export default { ...base, cacheDir: ${JSON.stringify(cacheDir)}, test: { ...base.test, setupFiles: [ ...(base.test.setupFiles ?? []), ${JSON.stringify(setup)} ] } };\n`,
  );

  const timings = { pi: 0, adapter: 0, rust: 0 };
  const common = {
    target,
    ops: operations,
    inputs,
    outputs,
    missing: missingFile,
  };

  function runPhase(phase) {
    const phaseConfig = { ...common, phase, calls: callsFile(phase) };
    fs.rmSync(phaseConfig.calls, { force: true });
    if (phase === "rust") fs.rmSync(missingFile, { force: true });
    const env = {
      ...profileEnv,
      PI_VITEST_CWD: packageRoot,
      PI_VITEST_SUITE_CONFIG: JSON.stringify(phaseConfig),
    };
    const { result, milliseconds } = run(
      process.execPath,
      [
        vitest,
        "run",
        path.relative(packageRoot, suite),
        "--config",
        config,
        "--reporter=json",
        `--outputFile=${reportFile(phase)}`,
        "--maxWorkers=1",
      ],
      env,
    );
    timings[phase] += milliseconds;
    if (phase === "rust") {
      const missing = readJson(missingFile, []);
      if (missing.length > 0) return { missing, result };
    }
    if (result.status !== 0) {
      die(
        `vitest ${phase} phase failed with exit ${result.status}\n` +
          (result.stdout ?? "") +
          (result.stderr ?? ""),
      );
    }
    const report = JSON.parse(fs.readFileSync(reportFile(phase), "utf8"));
    const files = report.testResults ?? [];
    if (files.length !== 1) die(`expected one test file, got ${files.length}`);
    const cases = files[0].assertionResults.map((assertion) => ({
      name: [...assertion.ancestorTitles, assertion.title].join(" > "),
      title: assertion.title,
      fullName: assertion.fullName,
      status: assertion.status,
    }));
    if (cases.length === 0) die(`vitest ${phase} phase registered no tests`);
    for (const testCase of cases) {
      if (testCase.status !== "passed") {
        die(`vitest ${phase} phase did not pass: ${testCase.name} (${testCase.status})`);
      }
    }
    const calls = readJson(callsFile(phase), []);
    return { cases, calls, report };
  }

  const piPass = runPhase("pi");
  fs.writeFileSync(inputs, JSON.stringify(piPass.calls));
  const agentDirs = new Set(piPass.calls.map(call => call.args[0]?.agentDir).filter(Boolean));
  if (agentDirs.size > 1) die("These calls require separate agent profiles");
  const agentDir = [...agentDirs][0] ?? profileEnv.PI_CODING_AGENT_DIR;

  let rustPass = null;
  for (let round = 0; round < 20; round += 1) {
    const { result, milliseconds } = run(
      adapter,
      adapterArgs,
      {
        ...profileEnv,
        PI_CODING_AGENT_DIR: agentDir,
        PI_UPSTREAM_INPUTS: inputs,
        PI_UPSTREAM_OUTPUTS: outputs,
      },
    );
    timings.adapter += milliseconds;
    if (result.status !== 0) {
      die(
        `adapter failed with exit ${result.status}\n` +
          (result.stdout ?? "") +
          (result.stderr ?? ""),
      );
    }
    const rust = runPhase("rust");
    if (!rust.missing) {
      rustPass = rust;
      break;
    }
    const known = new Set(
      JSON.parse(fs.readFileSync(inputs, "utf8")).map((call) =>
        JSON.stringify([call.op, call.args]),
      ),
    );
    const allCalls = JSON.parse(fs.readFileSync(inputs, "utf8"));
    for (const call of rust.missing) {
      const key = JSON.stringify([call.op, call.args]);
      if (!known.has(key)) {
        known.add(key);
        allCalls.push({ op: call.op, args: call.args });
      }
    }
    fs.writeFileSync(inputs, JSON.stringify(allCalls));
  }
  if (!rustPass) die("adapter did not converge after 20 rounds");

  assert.deepEqual(
    rustPass.cases.map(({ name, status }) => ({ name, status })),
    piPass.cases.map(({ name, status }) => ({ name, status })),
  );
  const piCounts = groupCalls(piPass.calls);
  const rustCounts = groupCalls(rustPass.calls);
  assert.deepEqual(rustCounts, piCounts);
  for (const testCase of piPass.cases) {
    assert.ok((piCounts[testCase.name] ?? 0) > 0, `${testCase.name} made no adapter calls`);
  }

  const operationsByCase = new Map();
  for (const call of piPass.calls) {
    const operations = operationsByCase.get(call.name) ?? [];
    if (!operations.includes(call.op)) operations.push(call.op);
    operationsByCase.set(call.name, operations);
  }

  const result = {
    suite: path.relative(upstreamRoot, suite),
    target: path.relative(upstreamRoot, target),
    adapter_calls: JSON.parse(fs.readFileSync(inputs, "utf8")).length,
    milliseconds: timings,
    cases: piPass.cases.map((testCase) => ({
      ...testCase,
      calls: piCounts[testCase.name] ?? 0,
      operations: operationsByCase.get(testCase.name) ?? [],
    })),
  };
  process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
}

main(process.argv.slice(2));
