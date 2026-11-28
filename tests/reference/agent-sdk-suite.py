#!/usr/bin/env python3
"""Replay the pinned `packages/agent/test/agent.test.ts` assertions through both extension SDKs.

Pi 1.0.0 exposes the in-process agent runtime (`Agent`, `agentLoop`,
`agentLoopContinue`, `runAgentLoop`, `runToolCall`, `setDefaultStreamFn`) from
`@earendil-works/pi-agent-core`. The Rust extension host exposes the same module
name from `src/extensions/agent-core.mjs`, which ports `packages/agent/src`
on top of the host's native transcript, schema-validation and provider bridges.

The original Vitest file is executed unmodified except for its import
specifiers: `vitest` and `../src/index.ts` are supplied by the harness, while
`@earendil-works/pi-ai/compat` and `typebox` resolve through the real extension
module map of each host. The official Vitest run is the oracle; the same test
bodies are then executed inside both CLI extension hosts.

Usage: python3 tests/reference/agent-sdk-suite.py --upstream BUILT_PI --suite
packages/agent/test/agent.test.ts --pi PI_BINARY --rust RUST_BINARY
[--report OUT.json]
"""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/agent/test/agent.test.ts"
EVIDENCE = "src/extensions/agent-core.mjs"

# The harness supplies the two imports the suite takes from its own package
# layout, and keeps Vitest's real matcher implementation (the file URL of the
# `vitest` entry in the pinned checkout) so `expect` behaves exactly as in the
# oracle run. Every test body, helper and expectation below the imports is the
# original file.
HARNESS = r'''
import {appendFileSync, writeFileSync} from "node:fs";
import {expect} from EXPECT_URL;
import * as core from "@earendil-works/pi-agent-core";
import * as legacyCore from "@mariozechner/pi-agent-core";
import {streamSimple as hostDefaultStream} from "@earendil-works/pi-ai/compat";
const {Agent, setDefaultStreamFn} = core;
expect(Object.keys(legacyCore).sort()).toEqual(Object.keys(core).sort());
for (const key of Object.keys(core)) expect(legacyCore[key]).toBe(core[key]);
expect(new Agent().streamFunction).toBe(hostDefaultStream);
const cases = [];
const displayValue = value => typeof value === "string" ? `'${value}'` : String(value);
const formatTitle = (template, row) => template.includes("%s")
    ? template.replace("%s", String(row))
    : template.replace(/\$([$\w.]+)/g, (_, key) => displayValue(row[key]));
const describe = (_name, suite) => suite();
const it = (title, body) => cases.push([title, body, title]);
it.each = rows => (title, body) => {
    for (const row of rows) cases.push([formatTitle(title, row), () => body(row), title]);
};
describe.skip = () => {};
it.skip = () => {};
it.todo = () => {};
'''
EXECUTE = r'''
const log = process.env.PI_AGENT_SUITE_LOG;
const results = [];
for (const [title, body, template] of cases) {
    const started = Date.now();
    const row = {title, template, passed: false};
    try {
        if (body === null) {
            row.skipped = true;
        } else {
            await body();
            row.passed = true;
        }
    } catch (error) {
        row.error = error && error.stack ? String(error.stack) : String(error);
    }
    row.milliseconds = Date.now() - started;
    results.push(row);
    appendFileSync(log, JSON.stringify(row) + "\n");
}
writeFileSync("results.json", JSON.stringify(results) + "\n");
export default function () {}
'''


def read_suite(args):
    upstream = args.upstream.resolve(strict=True)
    source = Path(args.suite)
    source = (source if source.is_absolute() else upstream / source).resolve()
    if not source.is_relative_to(upstream) or source.relative_to(upstream).as_posix() != SUITE:
        raise SystemExit(f"expected the assigned suite {SUITE}")
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != PIN:
        raise SystemExit(f"expected pinned Pi {PIN}, found {pin}")
    subprocess.run(["git", "-C", upstream, "ls-files", "--error-unmatch", "--", SUITE],
                   stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["git", "-C", upstream, "diff", "--quiet", pin, "--", SUITE], check=True)
    return upstream, source, pin


def strip_types(text):
    return subprocess.check_output(
        ["node", "--input-type=module", "-e",
         'import {stripTypeScriptTypes} from "node:module"; import fs from "node:fs";'
         'process.stdout.write(stripTypeScriptTypes(fs.readFileSync(0,"utf8")));'],
        input=text, text=True)


def harness_source(source, upstream):
    """Return the extension source: real Vitest matcher plus the original suite body."""
    text = source.read_text()
    for item in ('import { describe, expect, it } from "vitest";',
                 'import {\n\tAgent,\n\ttype AgentEvent,\n\ttype AgentTool,\n\ttype AgentToolUpdateCallback,\n\ttype StreamFn,\n\tsetDefaultStreamFn,\n} from "../src/index.ts";'):
        if text.count(item) != 1:
            raise SystemExit(f"missing expected pinned import block:\n{item}")
        text = text.replace(item, "")
    matcher = (upstream / "node_modules/vitest/dist/index.js").resolve(strict=True).as_uri()
    return HARNESS.replace("EXPECT_URL", json.dumps(matcher)) + strip_types(text) + EXECUTE


def execute(binary, source, timeout):
    with tempfile.TemporaryDirectory(prefix="pi-agent-suite-") as name:
        root = Path(name)
        (root / "agent").mkdir()
        ext = root / "cases.mjs"
        ext.write_text(source)
        log = root / "cases.jsonl"
        env = dict(PATH=os.environ["PATH"], HOME=name, PI_CODING_AGENT_DIR=str(root / "agent"),
                   PI_OFFLINE="1", PI_AGENT_SUITE_LOG=str(log), NO_COLOR="1", FORCE_COLOR="0")
        result = subprocess.run(
            [binary.resolve(), "--offline", "--mode", "rpc", "--no-session", "-e", ext],
            cwd=root, env=env, input='{"type":"get_state","id":"probe"}\n',
            text=True, capture_output=True, timeout=timeout)
        output = root / "results.json"
        if result.returncode or not output.exists():
            raise SystemExit(f"{binary} did not finish the extension suite (exit {result.returncode}):\n"
                             f"{result.stdout[-2000:]}\n{result.stderr[-4000:]}")
        return json.loads(output.read_text()), result


def oracle(upstream, suite, env=None, allow_skips=False):
    with tempfile.TemporaryDirectory(prefix="pi-agent-vitest-") as directory:
        output = Path(directory) / "vitest.json"
        result = subprocess.run(["node", upstream / "node_modules/vitest/vitest.mjs", "run",
                        str(suite), "--reporter=json", f"--outputFile={output}"],
                       cwd=upstream, env=env, check=False)
        if result.returncode and not allow_skips:
            result.check_returncode()
        files = json.loads(output.read_text())["testResults"]
    if len(files) != 1 or Path(files[0]["name"]).resolve() != suite.resolve():
        raise SystemExit("Vitest did not execute exactly the assigned suite")
    return files[0]["assertionResults"]


def literal_cases(upstream, suite):
    inventory = runpy.run_path(str(HERE / "reconcile_upstream_cases.py"))
    return inventory["extract_cases"](suite)


def evidence_for(title):
    if "tool update" in title:
        return f"{EVIDENCE}::executePreparedToolCall"
    if "abort" in title:
        return f"{EVIDENCE}::Agent.abort"
    if "reset" in title:
        return f"{EVIDENCE}::Agent.reset"
    if "subscribe" in title or "lifecycle" in title or "subscribers" in title or "waitForIdle" in title:
        return f"{EVIDENCE}::Agent.processEvents"
    if "stream event observers" in title or "sessionId" in title:
        return f"{EVIDENCE}::streamAssistantResponse"
    if ("continue" in title or "steering" in title or "follow-up" in title
            or "finishTurn" in title or "prepareNextTurn" in title or "queued" in title):
        return f"{EVIDENCE}::runLoop"
    return f"{EVIDENCE}::Agent"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="built pinned Pi checkout")
    parser.add_argument("--suite", default=SUITE, help=f"{SUITE} inside the upstream checkout")
    parser.add_argument("--pi", required=True, type=Path, help="official Pi 1.0.0 executable")
    parser.add_argument("--rust", required=True, type=Path, help="built Rust pi-port executable")
    parser.add_argument("--report", type=Path, help="write the candidate case report here")
    parser.add_argument("--observations", type=Path, help="write raw per-host rows here")
    parser.add_argument("--timeout", type=int, default=180)
    args = parser.parse_args()

    started = time.monotonic()
    upstream, suite, pin = read_suite(args)
    results = oracle(upstream, suite)
    names = [case["title"] for case in results]
    if not names or len(names) != len(set(names)):
        raise SystemExit("oracle suite has empty or duplicate titles")
    skipped = [case["title"] for case in results if case["status"] != "passed"]
    if skipped:
        raise SystemExit(f"oracle cases did not pass, refusing to compare: {skipped}")

    source = harness_source(suite, upstream)
    observations = {}
    for label, binary in (("pi", args.pi), ("rust", args.rust)):
        rows, run = execute(binary, source, args.timeout)
        titles = [row["title"] for row in rows]
        if titles != names:
            raise SystemExit(
                f"{label} did not execute precisely the original cases:\n"
                f"  expected {names}\n  observed {titles}\n"
                f"  stderr: {run.stderr[-2000:]}")
        observations[label] = {row["title"]: row for row in rows}
        print(f"{label}: {sum(row['passed'] for row in rows)} of {len(rows)} cases passed", flush=True)
    if args.observations:
        args.observations.write_text(json.dumps(observations, indent=2) + "\n")

    literals = literal_cases(upstream, suite)
    literal_titles = {title for title, _line in literals}
    rows = json.loads(json.dumps(list(observations["pi"].values())))
    by_template = {}
    for row in rows:
        by_template.setdefault(row["template"], []).append(row["title"])
    missing = literal_titles - set(by_template)
    if missing:
        raise SystemExit(f"literal inventory is missing from executed registrations: {sorted(missing)}")

    def status(title):
        pi, rust = observations["pi"][title], observations["rust"][title]
        if pi["passed"] and rust["passed"]:
            return "verified", None
        if not pi["passed"]:
            return "divergent", f"Official Pi extension failed the original assertion: {last_error(pi)}"
        return "divergent", f"Rust extension failed the original assertion: {last_error(rust)}"

    cases = []
    for title, line in literals:
        value, reason = status(title)
        case = {"line": line, "title": title, "status": value, "evidence": evidence_for(title)}
        if reason:
            case = {"line": line, "title": title, "status": value, "reason": reason}
        cases.append(case)
    generated = []
    for row in rows:
        if row["template"] in literal_titles:
            continue
        title = row["title"]
        value, reason = status(title)
        entry = {"line": source_line(suite, row["template"]), "title": title, "fullName": f"Agent {title}",
                 "status": value, "evidence": evidence_for(title)}
        if reason:
            entry = {"line": entry["line"], "title": title, "fullName": entry["fullName"],
                     "status": value, "reason": reason}
        generated.append(entry)

    argv = ["{python}", "tests/reference/agent-sdk-suite.py", "--upstream", "{upstream}",
            "--suite", "{suite}", "--pi", "{pi}", "--rust", "{rust}"]
    report = {"suite": SUITE, "pin": pin, "argv": argv,
              "command": " ".join(["{python}", "tests/reference/agent-sdk-suite.py", "--upstream",
                                   "{upstream}", "--suite", "{suite}", "--pi", "{pi}", "--rust", "{rust}"]),
              "seconds": round(time.monotonic() - started, 3),
              "cli_comparisons": 2, "cases": cases, "generated_cases": generated}
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{len(cases)} literal cases, {len(generated)} generated cases, "
          f"{sum(case['status'] == 'verified' for case in cases)} literals verified", flush=True)
    open_cases = [case for case in cases + generated if case["status"] != "verified"]
    for case in cases:
        print(case["status"].upper(), case["line"], case["title"], flush=True)
    for case in generated:
        print(case["status"].upper(), case["line"], case["title"], flush=True)
    return 1 if open_cases else 0


def source_line(suite, template):
    lines = suite.read_text().splitlines()
    needle = json.dumps(template)
    matches = [index + 1 for index, line in enumerate(lines) if needle in line]
    if len(matches) != 1:
        raise SystemExit(f"expected one source line for {template}, found {matches}")
    return matches[0]


def last_error(row):
    lines = row.get("error", "").splitlines()
    return lines[0] if lines else "unknown failure"


if __name__ == "__main__":
    sys.exit(main())
