// Preload only for the Rust pass of packages/tui/test/autocomplete.test.ts.
// Run each operation against the suite's live filesystem at the moment it is called.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {registerHooks} from "node:module";
import {pathToFileURL} from "node:url";

const suiteUrl = pathToFileURL(process.env.PI_COMPLETION_SUITE).href;
registerHooks({
    resolve(specifier, context, next) {
        if (context.parentURL === suiteUrl && specifier === "../src/autocomplete.ts")
            return {url: import.meta.url, shortCircuit: true};
        return next(specifier, context);
    }
});

function call(op, args) {
    const output = execFileSync(process.env.PI_COMPLETION_TESTS,
        ["editor_completion::tests::upstream_suite_adapter", "--ignored", "--exact", "--nocapture"],
        {encoding: "utf8", timeout: 15000, env: {...process.env, PI_COMPLETION_CASE: JSON.stringify({op, args})}});
    const lines = output.split("\n").filter(line => line.startsWith("COMPLETION "));
    assert.equal(lines.length, 1, "Rust adapter must return one result");
    return JSON.parse(lines[0].slice("COMPLETION ".length));
}

export class CombinedAutocompleteProvider {
    constructor(commands, cwd) {
        assert.deepEqual(commands, [], "fixture supplies the empty command catalog used by the native menu");
        this.cwd = cwd;
    }
    async getSuggestions(lines, cursorLine, cursorCol, {force, signal}) {
        assert.equal(signal.aborted, false);
        return call("getSuggestions", [this.cwd, lines, cursorLine, cursorCol, force]);
    }
    applyCompletion(lines, cursorLine, cursorCol, item, prefix) {
        return call("applyCompletion", [lines, cursorLine, cursorCol, item, prefix]);
    }
}
