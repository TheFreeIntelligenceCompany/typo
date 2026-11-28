// Run an unmodified node:test suite against Pi, then replay its assertions on batched Rust results.
import { AsyncLocalStorage } from "node:async_hooks";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { registerHooks } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const script = fileURLToPath(import.meta.url);
const stateKey = Symbol.for("pi-port.upstream-suite");

async function install(config) {
    const cases = new AsyncLocalStorage();
    // Calls are keyed by position as well as by input: cached capabilities and
    // image registries make otherwise identical calls return different values,
    // and both passes execute the same call sequence.
    let sequence = 0;
    const keyFor = (position, op, env, args) => JSON.stringify(
        config.shim ? [position, op, env, args] : [op, args]
    );
    if (config.shim) {
        const shim = await import(pathToFileURL(config.shim).href);
        assert.equal(typeof shim.bind, "function", "shim must export bind(state, index, real)");
        assert.ok(Array.isArray(shim.targets) && shim.targets.length > 0, "shim must export targets[]");
        for (const target of shim.targets) {
            assert.ok(typeof target.specifier === "string" && Array.isArray(target.exports) && target.exports.length > 0,
                "each shim target needs a specifier and exports");
            assert.ok(target.exports.every(name => /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name)), "invalid export name");
        }
        config.targets = shim.targets;
    }
    const calls = [];
    const counts = new Map();
    const registrations = [];
    const suiteUrl = pathToFileURL(config.suite).href;
    const table = new Map();
    const missing = new Map();
    const targetUrls = new Map();
    if (config.shim) {
        config.targets.forEach((target, index) => targetUrls.set(target.specifier, "pi-suite:target:" + index));
    } else {
        targetUrls.set(config.specifier, "pi-suite:target");
    }
    if (config.phase === "rust") {
        const inputs = JSON.parse(fs.readFileSync(config.inputs, "utf8"));
        const outputs = JSON.parse(fs.readFileSync(config.outputs, "utf8"));
        assert.equal(outputs.length, inputs.length, "Rust adapter must answer every call");
        inputs.forEach(({ op, env, args, position }, i) => {
            const key = keyFor(position ?? i, op, env ?? null, args);
            if (table.has(key)) assert.deepEqual(table.get(key), outputs[i], "adapter must be deterministic");
            table.set(key, outputs[i]);
        });
    }
    globalThis[stateKey] = {
        phase: config.phase,
        test(fn) {
            return function (name, ...args) {
                const body = args.at(-1);
                if (typeof body !== "function") return fn(name, ...args);
                const frame = new Error().stack?.split("\n").find(line => line.includes(suiteUrl + ":"));
                const line = frame?.slice(frame.lastIndexOf(suiteUrl) + suiteUrl.length + 1).match(/^(\d+):/);
                return fn(name, ...args.slice(0, -1), function (ctx) {
                    assert.ok(!counts.has(ctx.fullName), "test names must be unique within a suite");
                    counts.set(ctx.fullName, 0);
                    registrations.push({ title: ctx.name, fullName: ctx.fullName, line: line ? Number(line[1]) : null });
                    return cases.run(ctx.fullName, () => body.call(this, ctx));
                });
            };
        },
        call(op, args, implementation, env = null) {
            // Hooks (beforeEach/afterEach) run outside a case body, so they are
            // replayed but never counted against a title.
            const title = cases.getStore() ?? null;
            assert.deepEqual(JSON.parse(JSON.stringify([args, env])), [args, env], "adapter requires JSON-safe inputs");
            if (!config.shim) assert.ok(title, "adapter call outside a registered case");
            if (title !== null) counts.set(title, counts.get(title) + 1);
            const position = sequence++;
            const key = keyFor(position, op, env, args);
            if (config.phase === "rust") {
                if (!table.has(key)) {
                    missing.set(key, { title, op, env, args: structuredClone(args), position });
                    throw Error("additional adapter input needed for " + op);
                }
                return structuredClone(table.get(key));
            }
            const capturedArgs = structuredClone(args);
            const result = implementation(...args);
            assert.deepEqual(JSON.parse(JSON.stringify(result)), result, "adapter requires synchronous JSON-safe outputs");
            calls.push({ title, op, env, args: capturedArgs });
            return result;
        },
    };
    const targetUrl = config.shim ? null : new URL(config.specifier, suiteUrl).href;
    registerHooks({
        resolve(specifier, context, next) {
            if (context.parentURL === suiteUrl) {
                const url = targetUrls.get(specifier);
                if (url) return { url, shortCircuit: true };
                if (specifier === "node:test") return { url: "pi-suite:test", shortCircuit: true };
            }
            return next(specifier, context);
        },
        load(url, context, next) {
            const binding = 'const state = globalThis[Symbol.for("pi-port.upstream-suite")];\n';
            if (url === "pi-suite:test") {
                return { shortCircuit: true, format: "module", source: binding +
                    'import * as nt from "node:test"; export * from "node:test";\n' +
                    'export const it = state.test(nt.it), test = state.test(nt.test); export default test;' };
            }
            if (url.startsWith("pi-suite:target")) {
                // Import only on the reference pass. Any unmapped operation on the Rust pass must fail.
                if (config.shim) {
                    const index = Number(url.slice("pi-suite:target:".length));
                    const target = config.targets[index];
                    const source = [binding,
                        'import * as shim from ' + JSON.stringify(pathToFileURL(config.shim).href) + ';',
                        config.phase === "pi"
                            ? 'import * as real from ' + JSON.stringify(new URL(target.specifier, suiteUrl).href) + ';'
                            : "",
                        'const module = shim.bind(state, ' + index + ', ' + (config.phase === "pi" ? "real" : "null") + ');',
                        ...target.exports.map(name => 'export const ' + name + ' = module[' + JSON.stringify(name) + '];'),
                    ].join("\n");
                    return { shortCircuit: true, format: "module", source };
                }
                const source = config.phase === "pi" ? 'import * as pi from ' + JSON.stringify(targetUrl) + ';\n' : "";
                return { shortCircuit: true, format: "module", source: binding + source +
                    config.ops.map(op => 'export const ' + op + ' = (...args) => state.call(' +
                        JSON.stringify(op) + ', args, ' + (config.phase === "pi" ? "pi." + op : "null") + ');').join("\n") };
            }
            return next(url, context);
        },
    });
    process.on("exit", () => {
        if (config.phase === "pi") fs.writeFileSync(config.inputs, JSON.stringify(calls));
        else fs.writeFileSync(config.missing, JSON.stringify([...missing.values()]));
        fs.writeFileSync(config.caseFile, JSON.stringify({ counts: [...counts], registrations }));
    });
}

function execute(command, args, env, collectFailure = false) {
    const result = spawnSync(command, args, { env, encoding: "utf8", maxBuffer: 32 * 1024 * 1024 });
    if (result.error) throw result.error;
    if (result.status !== 0 && !collectFailure) throw Error(command + " failed\n" + result.stdout + result.stderr);
    return result;
}

function main(argv) {
    const shim = argv[1] === "--shim";
    let specifier, ops;
    if (shim) {
        if (!argv[2] || argv[3] !== "--" || !argv[4]) {
            throw Error("Usage: node run-node-suite.mjs SUITE.ts --shim SHIM.mjs -- ADAPTER [ARGS...]");
        }
    } else {
        specifier = argv[1];
        ops = argv[2];
        if (!ops || argv[3] !== "--" || !argv[4]) {
            throw Error("Usage: node run-node-suite.mjs SUITE.ts MODULE-SPECIFIER EXPORTS -- ADAPTER [ARGS...]");
        }
        assert.ok(ops.split(",").every(name => /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name)), "invalid export name");
        ops = ops.split(",");
    }
    const adapter = argv[4];
    const args = argv.slice(5);
    const env = { ...process.env };
    // A new node:test invocation must emit its own TAP even inside another test.
    delete env.NODE_TEST_CONTEXT;
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "pi-upstream-suite-"));
    try {
        const config = { suite: fs.realpathSync(argv[0]), specifier, ops, shim: shim ? fs.realpathSync(argv[2]) : null,
            targets: [], inputs: path.join(root, "inputs.json"),
            outputs: path.join(root, "outputs.json"), missing: path.join(root, "missing.json"), caseFile: path.join(root, "cases.json") };
        const times = { pi: 0, adapter: 0, rust: 0 };
        const run = phase => {
            const start = performance.now();
            const result = execute(process.execPath, ["--import", script, "--test", "--test-reporter=tap", config.suite],
                { ...env, PI_SUITE_BATCH_CONFIG: JSON.stringify({ ...config, phase }) }, phase === "rust");
            times[phase] += Math.round(performance.now() - start);
            if (phase === "rust" && fs.existsSync(config.missing)) {
                const missing = JSON.parse(fs.readFileSync(config.missing, "utf8"));
                if (missing.length) {
                    assert.ok(!config.shim, "stateful replay diverged at " + JSON.stringify(missing[0]));
                    // Rust can produce a valid intermediate value never seen on the Pi pass.
                    // Resolve dependent calls in a further batch and let the original assertion decide.
                    const inputs = JSON.parse(fs.readFileSync(config.inputs, "utf8"));
                    fs.writeFileSync(config.inputs, JSON.stringify(inputs.concat(missing)));
                    return null;
                }
            }
            if (result.status !== 0) throw Error("suite failed\n" + result.stdout + result.stderr);
            const tap = result.stdout;
            const count = Number(tap.match(/^# pass (\d+)$/m)?.[1]);
            assert.ok(count > 0 && /^# skipped 0$/m.test(tap) && /^# todo 0$/m.test(tap), "suite skipped or empty\n" + tap);
            const cases = JSON.parse(fs.readFileSync(config.caseFile, "utf8"));
            assert.equal(cases.counts.length, count, "each passing case must go through the adapter");
            assert.ok(cases.counts.every(([, calls]) => calls > 0), "case did not exercise the adapter");
            return cases;
        };
        const expectedCases = run("pi");
        for (let round = 1; ; round++) {
            const start = performance.now();
            execute(adapter, args, { ...env, PI_UPSTREAM_INPUTS: config.inputs, PI_UPSTREAM_OUTPUTS: config.outputs });
            times.adapter += Math.round(performance.now() - start);
            fs.rmSync(config.missing, { force: true });
            const cases = run("rust");
            if (cases !== null) {
                assert.deepEqual(cases, expectedCases, "case or call counts changed on replay");
                break;
            }
            assert.ok(round < 32, "suite needs more than 32 dependent adapter batches");
        }
        console.log(JSON.stringify({ suite: config.suite, cases: expectedCases.counts, registrations: expectedCases.registrations, milliseconds: times }, null, 2));
    } finally {
        fs.rmSync(root, { recursive: true, force: true });
    }
}

if (process.env.PI_SUITE_BATCH_CONFIG) await install(JSON.parse(process.env.PI_SUITE_BATCH_CONFIG));
else if (process.argv[1] && path.resolve(process.argv[1]) === script) main(process.argv.slice(2));
