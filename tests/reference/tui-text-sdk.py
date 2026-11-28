#!/usr/bin/env python3
"""Replay pinned terminal text suites through the public API of both extension hosts."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess

from reconcile_upstream_cases import extract_cases, PI_REVISION

HERE = Path(__file__).resolve().parent
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))
SUITES = ("truncate-to-width", "regression-slice-by-column-ansi-order", "truncated-text",
          "select-list", "settings-list", "wrap-ansi", "keys")
PRIVATE = "normalizes Thai and Lao AM vowels only for terminal output"
KEYS_PRIVATE = {"should decode printable xterm modifyOtherKeys sequences"}

# The upstream keys suite imports one helper that `packages/tui/src/index.ts`
# deliberately keeps internal.  Public-surface replay covers everything else;
# the internal helper is verified through production terminal decoding instead.
KEYS_PUBLIC = {"decodeKittyPrintable", "Key", "matchesKey", "parseKey", "setKittyProtocolActive"}

REGISTER = """
import {writeFileSync} from "node:fs";
import * as tui from "@earendil-works/pi-tui";
const cases = [];
let currentTitle = null;
const assertions = new Map();
const describe = (_name, register) => register();
const it = (title, body) => cases.push({title, body});
"""
RUN = """
const results = [];
for (const {title, body} of cases) {
    if (privateTitles.includes(title)) {
        results.push({title, status: "blocked", assertions: []});
        continue;
    }
    currentTitle = title;
    assertions.set(title, []);
    try {
        await body();
        results.push({title, status: "verified", assertions: assertions.get(title)});
    } catch (error) {
        results.push({title, status: "divergent", reason: String(error), assertions: assertions.get(title) || []});
    }
}
writeFileSync("results.json", JSON.stringify(results));
export default function () {}
"""

# The keys suite asserts with `assert.strictEqual`; recording the operands here
# keeps the report's expected/observed pair exact without rewriting a test body.
KEYS_ASSERT = """
import * as nodeAssert from "node:assert";
const recordValue = value => {
    if (value === undefined) return {kind: "undefined"};
    if (typeof value === "string") return {kind: "string", value: JSON.stringify(value)};
    if (typeof value === "number" || typeof value === "boolean" || value === null) {
        return {kind: "literal", value};
    }
    return {kind: typeof value, value: String(value)};
};
const assert = {
    ...nodeAssert,
    strictEqual(actual, expected, message) {
        let pass = true, error = null;
        try {
            nodeAssert.strictEqual(actual, expected, message);
        } catch (failure) {
            pass = false;
            error = String(failure && failure.message ? failure.message : failure);
        }
        const rows = assertions.get(currentTitle);
        if (rows) rows.push({
            check: "assert.strictEqual",
            expected: recordValue(expected),
            observed: recordValue(actual),
            pass,
            ...(message === undefined ? {} : {message}),
            ...(error ? {error} : {}),
        });
        if (!pass) throw new Error(error);
    },
};
"""


# These adjacent public exports have no dedicated upstream suite.
PUBLIC_EXPORT_CHECKS = r"""
{
    const require = (condition, label) => { if (!condition) throw new Error(label); };
    for (const terminator of ["\x07", "\x1b\\"]) {
        const url = "https://example.org/test";
        const line = "a\x1b]8;;" + url + terminator + "界\x1b]8;;" + terminator + "z";
        require(tui.stripTerminalSequences(line) === "a界z", "OSC stripping");
        for (const [column, expected] of [[0, undefined], [1, url], [2, url], [3, undefined]]) {
            require(tui.getOsc8LinkAtColumn(line, column) === expected, "OSC hyperlink at " + column);
        }
    }
    const text = new tui.Text("x", 0, 0);
    const lines = text.render(3);
    require(lines[0] === "x  " && text.render(3) === lines, "Text render cache");
    text.setText("y");
    require(text.render(3)[0] === "y  ", "Text contents after setText");
    text.invalidate();
    require(text.render(2)[0] === "y ", "Text contents after invalidation and resize");
}
"""


def host_source(upstream, suite):
    body = sdk["strip_types"](suite.read_text())
    registration = 'import { describe, it } from "node:test";'
    if body.count(registration) != 1:
        raise ValueError(f"unexpected node:test import in {suite}")
    body = body.replace(registration, "")
    keys = suite.name == "keys.test.ts"
    if keys:
        assertion_import = 'import assert from "node:assert";'
        if body.count(assertion_import) != 1:
            raise ValueError(f"unexpected assert import in {suite}")
        body = body.replace(assertion_import, "")
        keys_import = re.search(r'import \{\s*([^}]+)\s*\} from "\.\./src/keys\.ts";', body)
        if not keys_import:
            raise ValueError(f"unexpected keys import in {suite}")
        names = [name.strip() for name in keys_import.group(1).split(",") if name.strip()]
        public = [name for name in names if name in KEYS_PUBLIC]
        private = [name for name in names if name not in KEYS_PUBLIC]
        if private != ["decodePrintableKey"]:
            raise ValueError(f"unexpected non-public keys import: {private}")
        replacement = ("const {" + ", ".join(public) + "} = tui;\n"
                       "const decodePrintableKey = () => { throw new Error("
                       "'decodePrintableKey is internal to the terminal renderer'); };")
        body = body.replace(keys_import.group(0), replacement)
    else:
        body = re.sub(r'import \{([^}]+)\} from "\.\./src/(?:utils|components/[\w-]+)\.ts";',
                      r'const {\1} = tui;', body)
    if 'from "../' in body:
        raise ValueError("unexpected internal import")
    if 'from "chalk"' in body:
        url = subprocess.check_output(["node", "--input-type=module", "-e",
                                       "console.log(import.meta.resolve('chalk'))"],
                                      cwd=suite.parent, text=True).strip()
        body = body.replace('from "chalk"', 'from ' + json.dumps(url))
    private_titles = KEYS_PRIVATE if keys else {PRIVATE}
    return (REGISTER + (KEYS_ASSERT if keys else "") + ("" if keys else PUBLIC_EXPORT_CHECKS)
            + body + "\nconst privateTitles = " + json.dumps(sorted(private_titles)) + ";\n" + RUN)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--suite", choices=SUITES, required=True)
    parser.add_argument("--write-report", action="store_true")
    args = parser.parse_args()
    upstream = args.upstream.resolve(strict=True)
    suite = f"packages/tui/test/{args.suite}.test.ts"
    source = upstream / suite
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != PI_REVISION:
        raise ValueError(f"unexpected upstream revision {pin}")
    subprocess.run(["git", "-C", upstream, "diff", "--exit-code", pin, "--", suite], check=True)
    oracle = subprocess.check_output(["node", "--experimental-transform-types", "--test",
                                      "--test-reporter=tap", source], cwd=upstream, text=True)
    cases = extract_cases(source)
    if f"# pass {len(cases)}\n" not in oracle:
        raise ValueError(f"pinned Node runner did not pass all {len(cases)} cases:\n{oracle}")
    text = host_source(upstream, source)
    private_titles = KEYS_PRIVATE if args.suite == "keys" else {PRIVATE}
    report_cases = []
    results = {}
    for name, binary in (("Pi", args.pi), ("Rust", args.rust)):
        rows, _ = sdk["execute"](binary, text, 90)
        if [row["title"] for row in rows] != [title for title, _ in cases]:
            raise ValueError(f"{name} registrations differ from the pinned suite")
        results[name] = rows
    failed = False
    for (title, line), pi, rust in zip(cases, results["Pi"], results["Rust"]):
        row = {"title": title, "line": line}
        if title in private_titles:
            row.update(status="blocked", reason="the helper is private to the terminal renderer; native decoding is verified separately")
        elif pi["status"] == rust["status"] == "verified":
            row.update(status="verified", evidence="tests/reference/tui-text-sdk.py")
        else:
            failed = True
            print(title, pi, rust, flush=True)
        report_cases.append(row)
    if failed:
        raise SystemExit(1)
    if args.write_report:
        if args.suite == "keys":
            # The canonical report combines public replay, the native matrix,
            # the three environment contexts and real-PTY decode evidence.
            # tests/reference/upstream-suites/keys-suite.py owns it.
            print("keys: canonical S01758e1bda.json is written by keys-suite.py; not overwriting")
        else:
            label = "S" + hashlib.sha256(suite.encode()).hexdigest()[:10]
            path = HERE / "upstream-suites" / (label + ".json")
            report = {"suite": suite, "pin": pin, "argv": [
                "{python}", "tests/reference/tui-text-sdk.py", "--suite", args.suite,
                "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}"], "cases": report_cases}
            path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{args.suite}: {sum(r['status'] == 'verified' for r in report_cases)} public cases passed in Pi and Rust")


if __name__ == "__main__":
    main()
