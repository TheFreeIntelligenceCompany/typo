// Run unchanged upstream CLI tests against a packaged executable.
import assert from "node:assert/strict";
import childProcess from "node:child_process";
import {syncBuiltinESMExports} from "node:module";
import {pathToFileURL} from "node:url";
import path from "node:path";

const source = path.join(process.cwd(), "src", "cli.ts");
const resolver = pathToFileURL(path.join(path.dirname(source), "experimental", "source-resolver.ts")).href;
const original = childProcess.spawn;
const launches = new Map();

childProcess.spawn = function(command, args, options) {
    if (command === process.execPath && args?.[0] === "--import" && args[1] === resolver && args[2] === source) {
        const name = expect.getState().currentTestName;
        assert.ok(name, "CLI launched outside a named test");
        launches.set(name, (launches.get(name) ?? 0) + 1);
        return original.call(this, process.env.PI_SUITE_BINARY, args.slice(3), options);
    }
    return original.apply(this, arguments);
};
syncBuiltinESMExports();

afterEach(() => {
    const name = expect.getState().currentTestName;
    assert.ok(launches.get(name) > 0, `No CLI subprocess was replaced for ${name}`);
    launches.delete(name);
});
afterAll(() => {
    childProcess.spawn = original;
    syncBuiltinESMExports();
});
