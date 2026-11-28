// Record Pi results or replay batched Rust results for one synchronous Vitest suite.
//
// `tests/reference/vitest-json-suite.py` generates a stand-in for the module the
// pinned suite imports and routes each exported call through `call()`. The Pi
// pass records JSON-safe arguments and results; the Rust pass answers the same
// arguments from one batched Rust adapter output and fails on any unmapped call.
import fs from "node:fs";
import { expect } from "vitest";

const config = JSON.parse(process.env.PI_SUITE_CONFIG);
const table = config.table ? JSON.parse(fs.readFileSync(config.table, "utf8")) : null;

function currentTestName() {
    try {
        return expect.getState().currentTestName ?? null;
    } catch {
        return null;
    }
}

function append(file, row) {
    if (file) fs.appendFileSync(file, JSON.stringify(row) + "\n");
}

export function call(op, args, implementation) {
    const safe = JSON.parse(JSON.stringify(args));
    const key = JSON.stringify([op, safe]);
    const test = currentTestName();
    append(config.callsPath, { test, op });
    if (config.phase === "pi") {
        const result = implementation(...args);
        const isUndefined = result === undefined;
        append(config.recordPath, {
            test,
            op,
            args: safe,
            undefined: isUndefined,
            result: isUndefined ? null : JSON.parse(JSON.stringify(result)),
        });
        return result;
    }
    if (!table || !Object.hasOwn(table, key)) {
        append(config.missingPath, { test, op, args: safe });
        throw Error(`Rust adapter did not answer ${op}(${safe.map(value => JSON.stringify(value)).join(", ")})`);
    }
    return structuredClone(table[key]);
}
