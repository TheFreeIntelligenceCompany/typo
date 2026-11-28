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
          "select-list", "settings-list", "wrap-ansi")
PRIVATE = "normalizes Thai and Lao AM vowels only for terminal output"

REGISTER = """
import {writeFileSync} from "node:fs";
import * as tui from "@earendil-works/pi-tui";
const cases = [];
const describe = (_name, register) => register();
const it = (title, body) => cases.push({title, body});
"""
RUN = """
const results = [];
for (const {title, body} of cases) {
    if (title === privateTitle) {
        results.push({title, status: "blocked"});
        continue;
    }
    try {
        await body();
        results.push({title, status: "verified"});
    } catch (error) {
        results.push({title, status: "divergent", reason: String(error)});
    }
}
writeFileSync("results.json", JSON.stringify(results));
export default function () {}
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
    body = re.sub(r'import \{([^}]+)\} from "\.\./src/(?:utils|components/[\w-]+)\.ts";',
                  r'const {\1} = tui;', body)
    if 'from "../' in body:
        raise ValueError("unexpected internal import")
    if 'from "chalk"' in body:
        url = subprocess.check_output(["node", "--input-type=module", "-e",
                                       "console.log(import.meta.resolve('chalk'))"],
                                      cwd=suite.parent, text=True).strip()
        body = body.replace('from "chalk"', 'from ' + json.dumps(url))
    return REGISTER + PUBLIC_EXPORT_CHECKS + body + "\nconst privateTitle = " + json.dumps(PRIVATE) + ";\n" + RUN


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
        if title == PRIVATE:
            row.update(status="blocked", reason="normalizeTerminalOutput is private to the terminal renderer. Its native output path still needs a comparison.")
        elif pi["status"] == rust["status"] == "verified":
            row.update(status="verified", evidence="tests/reference/tui-text-sdk.py")
        else:
            failed = True
            print(title, pi, rust, flush=True)
        report_cases.append(row)
    if failed:
        raise SystemExit(1)
    if args.write_report:
        label = "S" + hashlib.sha256(suite.encode()).hexdigest()[:10]
        path = HERE / "upstream-suites" / (label + ".json")
        report = {"suite": suite, "pin": pin, "argv": [
            "{python}", "tests/reference/tui-text-sdk.py", "--suite", args.suite,
            "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}"], "cases": report_cases}
        path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{args.suite}: {sum(r['status'] == 'verified' for r in report_cases)} public cases passed in Pi and Rust")


if __name__ == "__main__":
    main()
