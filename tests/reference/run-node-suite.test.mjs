// Exercise the replay gate with a synthetic oracle; these cases do not enter the Pi ledger.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const runner = fileURLToPath(new URL("./run-node-suite.mjs", import.meta.url));

function replay(t, body, adapter) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pi-suite-gate-"));
    t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
    fs.writeFileSync(path.join(dir, "oracle.mjs"), "export const value = () => 1; export const plus = x => x + 1;");
    fs.writeFileSync(path.join(dir, "suite.mjs"), `
        import { it } from 'node:test';
        import assert from 'node:assert/strict';
        import { value, plus } from './oracle.mjs';
        ${body}
    `);
    fs.writeFileSync(path.join(dir, "adapter.mjs"), `
        import fs from 'node:fs';
        const inputs = JSON.parse(fs.readFileSync(process.env.PI_UPSTREAM_INPUTS));
        const outputs = ${adapter};
        fs.writeFileSync(process.env.PI_UPSTREAM_OUTPUTS, JSON.stringify(outputs));
    `);
    return spawnSync(process.execPath, [runner, path.join(dir, "suite.mjs"), "./oracle.mjs",
        "value,plus", "--", process.execPath, path.join(dir, "adapter.mjs")], { encoding: "utf8" });
}

test("replays chained calls with a previously unseen valid intermediate value", t => {
    const result = replay(t, 'it("positive", () => assert.ok(plus(value()) > 0));',
        'inputs.map(({op, args}) => op === "value" ? 2 : args[0] + 1)');
    assert.equal(result.status, 0, result.stderr);
    const report = JSON.parse(result.stdout);
    assert.deepEqual(report.cases, [["positive", 2]]);
    assert.deepEqual(report.registrations, [{ title: "positive", fullName: "positive", line: 5 }]);
});

test("a failing Rust assertion cannot pass via the Pi implementation", t => {
    const result = replay(t, 'it("one", () => assert.equal(value(), 1));', "inputs.map(() => 9)");
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /9 !== 1/);
});

test("skipped tests and cases that bypass the adapter cannot count as verified", t => {
    for (const extra of ['it("deferred", {skip: true}, () => value());', 'it("bypass", () => assert.ok(true));']) {
        const result = replay(t, 'it("one", () => assert.equal(value(), 1));' + extra, "inputs.map(() => 1)");
        assert.notEqual(result.status, 0);
    }
});
