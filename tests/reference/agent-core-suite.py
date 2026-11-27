#!/usr/bin/env python3
"""Run the pinned agent-loop Vitest assertions through both public extension SDKs."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REPORT = HERE / "upstream-suites/Sfd0e125e70.json"

# Keep the Vitest matcher implementation. The host supplies the registered test
# bodies with the same scalar rows as the suite's two it.each declarations.
HARNESS = """
import {writeFileSync} from "node:fs";
import {expect} from EXPECT_URL;
import * as core from "@earendil-works/pi-agent-core";
const {agentLoop, agentLoopContinue, runAgentLoop, runToolCall, setDefaultStreamFn} = core;
const cases = [];
const describe = (_name, suite) => suite();
const it = (title, body) => cases.push([title, body]);
it.each = rows => (title, body) => {
    for (const row of rows) it(title.replace("%s", row), () => body(row));
};
"""
EXECUTE = """
export default async function () {
    const results = [];
    for (const [title, body] of cases) {
        try { await body(); results.push({title, passed: true}); }
        catch (error) { results.push({title, passed: false, error: String(error)}); }
    }
    writeFileSync("results.json", JSON.stringify(results));
}
"""


def extension_source(suite, upstream):
    source = suite.read_text()
    for item in ('import { describe, expect, it } from "vitest";',
                 'import { agentLoop, agentLoopContinue, runAgentLoop, runToolCall } from "../src/agent-loop.ts";',
                 'import { setDefaultStreamFn } from "../src/index.ts";'):
        if source.count(item) != 1:
            raise ValueError(f"Missing expected pinned import: {item}")
        source = source.replace(item, "")
    matcher = (upstream / "node_modules/vitest/dist/index.js").resolve(strict=True).as_uri()
    stripped = subprocess.check_output(
        ["node", "--input-type=module", "-e",
         'import {stripTypeScriptTypes} from "node:module"; import fs from "node:fs";'
         'process.stdout.write(stripTypeScriptTypes(fs.readFileSync(0,"utf8")));'],
        input=source, text=True,
    )
    return HARNESS.replace("EXPECT_URL", json.dumps(matcher)) + stripped + EXECUTE


def execute(binary, source):
    with tempfile.TemporaryDirectory(prefix="pi-agent-core-suite-") as name:
        root = Path(name)
        agent = root / "agent"
        agent.mkdir()
        ext = root / "cases.mjs"
        ext.write_text(source)
        env = dict(PATH=os.environ["PATH"], HOME=name, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1")
        result = subprocess.run([binary.resolve(), "--offline", "--mode", "rpc", "--no-session", "-e", ext],
                                cwd=root, env=env, input='{"type":"get_state","id":"probe"}\n',
                                text=True, capture_output=True, timeout=75)
        output = root / "results.json"
        if result.returncode or not output.exists():
            raise ValueError(f"{binary.name} did not finish the extension tests: {result.stderr} {result.stdout[-600:]}")
        return json.loads(output.read_text())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("suite", "pi", "rust"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--observations", type=Path)
    args = parser.parse_args()
    suite = args.suite.resolve()
    upstream = suite.parents[3]
    source = extension_source(suite, upstream)
    with tempfile.TemporaryDirectory() as directory:
        output = Path(directory) / "vitest.json"
        subprocess.run(["node", upstream / "node_modules/vitest/vitest.mjs", "run",
                        suite, "--reporter=json", "--outputFile=" + str(output)], cwd=suite.parents[1], check=True)
        results = json.loads(output.read_text())["testResults"]
    if len(results) != 1 or Path(results[0]["name"]).resolve() != suite:
        raise ValueError("Vitest did not execute exactly the requested suite")
    cases = results[0]["assertionResults"]
    names = [case["title"] for case in cases]
    if len(names) != len(set(names)) or not names or any(case["status"] != "passed" for case in cases):
        raise ValueError("Expected distinct passing original Vitest cases")
    observations = {}
    for label, binary in (("pi", args.pi), ("rust", args.rust)):
        rows = execute(binary, source)
        if sorted(row["title"] for row in rows) != sorted(names):
            raise ValueError(f"{label} did not execute precisely the original test cases")
        observations[label] = {row["title"]: row for row in rows}
        print(label, sum(row["passed"] for row in rows), "of", len(rows), flush=True)
    if args.observations:
        args.observations.write_text(json.dumps(observations, indent=2) + "\n")
    reference_failures = [row for row in observations["pi"].values() if not row["passed"]]
    if reference_failures:
        raise AssertionError(f"Official Pi extension failed original Vitest assertions: {reference_failures}")
    report = json.loads(REPORT.read_text())
    mapped = report["cases"] + report["generated_cases"]
    if {row["title"] for row in mapped} != set(names):
        raise ValueError("Suite receipt has different case identities")
    for row in mapped:
        pi = observations["pi"][row["title"]]
        rust = observations["rust"][row["title"]]
        if row["status"] == "verified" and not (pi["passed"] and rust["passed"]):
            raise AssertionError(f"Verified upstream case failed: {pi} / {rust}")
        print("PASS" if pi["passed"] and rust["passed"] else "OPEN", row["title"], flush=True)


if __name__ == "__main__":
    main()
