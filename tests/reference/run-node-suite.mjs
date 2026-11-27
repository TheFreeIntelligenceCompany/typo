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

function install(config) {
    const cases = new AsyncLocalStorage();
    const calls = [];
    const counts = new Map();
    const table = new Map();
    if (config.phase === "rust") {
        const inputs = JSON.parse(fs.readFileSync(config.inputs, "utf8"));
        const outputs = JSON.parse(fs.readFileSync(config.outputs, "utf8"));
        assert.equal(outputs.length, inputs.length, "Rust adapter must answer every call");
        inputs.forEach(({ op, args }, i) => {
            const key = JSON.stringify([op, args]);
            if (table.has(key)) assert.deepEqual(table.get(key), outputs[i], "adapter must be deterministic");
            table.set(key, outputs[i]);
        });
    }
    globalThis[stateKey] = {
        test(fn) {
            return function (name, ...args) {
                const body = args.at(-1);
                if (typeof body !== "function") return fn(name, ...args);
                return fn(name, ...args.slice(0, -1), function (ctx) {
                    assert.ok(!counts.has(ctx.fullName), "test names must be unique within a suite");
                    counts.set(ctx.fullName, 0);
                    return cases.run(ctx.fullName, () => body.call(this, ctx));
                });
            };
        },
        call(op, args, implementation) {
            const title = cases.getStore();
            assert.ok(title, "adapter calls outside test cases require a separate fixture");
            assert.deepEqual(JSON.parse(JSON.stringify(args)), args, "adapter requires JSON-safe inputs");
            counts.set(title, counts.get(title) + 1);
            const key = JSON.stringify([op, args]);
            if (config.phase === "rust") {
                assert.ok(table.has(key), "Rust run reached an input absent from the Pi recording: " + key);
                return structuredClone(table.get(key));
            }
            const capturedArgs = structuredClone(args);
            const result = implementation(...args);
            assert.deepEqual(JSON.parse(JSON.stringify(result)), result, "adapter requires synchronous JSON-safe outputs");
            calls.push({ title, op, args: capturedArgs });
            return result;
        },
    };
    const suiteUrl = pathToFileURL(config.suite).href;
    const targetUrl = new URL(config.specifier, suiteUrl).href;
    registerHooks({
        resolve(specifier, context, next) {
            if (context.parentURL === suiteUrl) {
                if (specifier === config.specifier) return { url: "pi-suite:target", shortCircuit: true };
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
            if (url === "pi-suite:target") {
                // Import only on the reference pass. Any unmapped operation on the Rust pass must fail.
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
        fs.writeFileSync(config.caseFile, JSON.stringify([...counts]));
    });
}

function execute(command, args, env) {
    const result = spawnSync(command, args, { env, encoding: "utf8", maxBuffer: 32 * 1024 * 1024 });
    if (result.error) throw result.error;
    if (result.status !== 0) throw Error(command + " failed\n" + result.stdout + result.stderr);
    return result.stdout;
}

function main([suite, specifier, names, separator, adapter, ...args]) {
    if (!adapter || separator !== "--") {
        throw Error("Usage: node run-node-suite.mjs SUITE.ts MODULE-SPECIFIER EXPORTS -- ADAPTER [ARGS...]");
    }
    const ops = names.split(",");
    assert.ok(ops.every(name => /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name)), "invalid export name");
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "pi-upstream-suite-"));
    try {
        const config = { suite: fs.realpathSync(suite), specifier, ops, inputs: path.join(root, "inputs.json"),
            outputs: path.join(root, "outputs.json"), caseFile: path.join(root, "cases.json") };
        const times = {};
        const run = phase => {
            const start = performance.now();
            const tap = execute(process.execPath, ["--import", script, "--test", "--test-reporter=tap", config.suite],
                { ...process.env, PI_SUITE_BATCH_CONFIG: JSON.stringify({ ...config, phase }) });
            times[phase] = Math.round(performance.now() - start);
            const count = Number(tap.match(/^# pass (\d+)$/m)?.[1]);
            assert.ok(count > 0 && /^# skipped 0$/m.test(tap) && /^# todo 0$/m.test(tap), "suite skipped or empty\n" + tap);
            const cases = JSON.parse(fs.readFileSync(config.caseFile, "utf8"));
            assert.equal(cases.length, count, "each passing case must go through the adapter");
            assert.ok(cases.every(([, calls]) => calls > 0), "case did not exercise the adapter");
            return cases;
        };
        const expectedCases = run("pi");
        const start = performance.now();
        execute(adapter, args, { ...process.env, PI_UPSTREAM_INPUTS: config.inputs, PI_UPSTREAM_OUTPUTS: config.outputs });
        times.adapter = Math.round(performance.now() - start);
        assert.deepEqual(run("rust"), expectedCases, "case or call counts changed on replay");
        console.log(JSON.stringify({ suite: config.suite, cases: expectedCases, milliseconds: times }, null, 2));
    } finally {
        fs.rmSync(root, { recursive: true, force: true });
    }
}

if (process.env.PI_SUITE_BATCH_CONFIG) install(JSON.parse(process.env.PI_SUITE_BATCH_CONFIG));
else if (process.argv[1] && path.resolve(process.argv[1]) === script) main(process.argv.slice(2));
