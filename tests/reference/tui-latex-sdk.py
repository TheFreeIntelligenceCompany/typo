#!/usr/bin/env python3
"""Verify every pinned LaTeX row through both extension hosts.

Upstream: Pi 1.0.0, pinned tree commit a13d35a742c6ef8462812a28fbe1d8c8b7431c32.

packages/tui/test/latex.test.ts contains 111 runtime cases.  One `it()` template
inside `defineCases` produces 92 of them; the other 19 are literal `it()` calls.
This script executes the pinned test bodies without rewriting an assertion:

 1. ORACLE  run the unmodified suite with `node --test` and require 111 passes.
 2. PUBLIC  replay every test body through the actual public
            `@earendil-works/pi-tui` export in the official Pi binary and the
            Rust extension host, and repeat through the legacy
            `@mariozechner/pi-tui` alias.  The harness supplies only the three
            host imports (`node:assert`, `node:test`, `../src/index.ts`); every
            test case, helper, source string and expected value stays byte-for-
            byte identical to the pinned file.  Assertion operands and the exact
            `renderLatex(source, options)` result are recorded per case.
 3. NATIVE  check all 149 calls against the Rust renderer and four complete
            inline/display Markdown transcripts. Compare the recorded native inputs
            and expected results to the fresh public-host replay.
 4. REPORT  per-runtime-row and per-source-line verdicts into
            tests/reference/upstream-suites/DF107.json.

The source template at line 9 is credited as verified only when all 92 concrete
registrations it creates are verified individually.  No case is skipped.

Usage (canonical `run-reviewed-suites.py --candidate` form):
    python3 tests/reference/tui-latex-sdk.py \
        --upstream <pinned-checkout> --pi <official-pi> \
        --rust <pi-port> --rust-tests <pi-port-test-binary> \
        --output tests/reference/upstream-suites/DF107.json
"""

import argparse
import json
from pathlib import Path
import re
import runpy
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from reconcile_upstream_cases import PI_REVISION, extract_cases

sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))
PIN = PI_REVISION
SUITE = "packages/tui/test/latex.test.ts"
PACKAGES = ("@earendil-works/pi-tui", "@mariozechner/pi-tui")
EVIDENCE = "vendor/pi-tui/latex.mjs::renderLatex"
CHECK = "tests/reference/tui-latex-sdk.py"
NATIVE_TEST = "interactive::markdown::tests::latex_formulas_render_in_assistant_markdown"
NATIVE_FORMULAS = [
    r"Inline $\mathbb{C}^3 \to \mathbb{C}^3$ and $x^2$.",
    "$$\nx=\\frac{-b\\pm\\sqrt{b^2-4ac}}{2a}\n$$",
    "$$\n\\sum_{n=1}^{\\infty}\\frac{1}{n^2}=\\frac{\\pi^2}{6}\n$$",
    "$$\n\\int_0^\\infty e^{-x^2}\\,dx=\\frac{\\sqrt{\\pi}}{2}\n$$",
]
DEFAULT_REPORT = HERE / "upstream-suites" / "DF107.json"

# The harness replaces only the imports the pinned suite takes from its own
# package layout.  The test body below it is the original source, type-stripped.
REGISTER = r'''
import * as tui from __PACKAGE__;
import * as nodeAssert from "node:assert";
import {writeFileSync} from "node:fs";
const cases = [];
const stack = [];
const assertions = new Map();
let currentTitle = null;
let currentCalls = [];
const describe = (name, register) => {
    stack.push(name);
    try { register(); } finally { stack.pop(); }
};
const it = (title, body) => cases.push({fullName: [...stack, title].join(" > "), title, body});
const recordValue = value => value === undefined
    ? {kind: "undefined"}
    : {kind: typeof value, value};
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
const {renderLatex: hostRenderLatex} = tui;
const renderLatex = (source, options) => {
    const observed = hostRenderLatex(source, options);
    currentCalls.push({
        source,
        options: options ?? null,
        defined: observed !== undefined,
        observed: observed ?? null,
    });
    return observed;
};
'''

RUN = r'''
const results = [];
for (const {fullName, title, body} of cases) {
    currentTitle = fullName;
    currentCalls = [];
    assertions.set(fullName, []);
    const started = Date.now();
    try {
        await body();
        results.push({
            fullName,
            title,
            status: "verified",
            assertions: assertions.get(fullName),
            calls: currentCalls,
            milliseconds: Date.now() - started,
        });
    } catch (error) {
        results.push({
            fullName,
            title,
            status: "divergent",
            reason: String(error && error.stack ? error.stack : error),
            assertions: assertions.get(fullName) || [],
            calls: currentCalls,
            milliseconds: Date.now() - started,
        });
    }
}
writeFileSync("results.json", JSON.stringify(results));
export default function () {}
'''


def run(command, **kwargs):
    started = time.monotonic()
    result = subprocess.run(command, capture_output=True, text=True, **kwargs)
    return result, round((time.monotonic() - started) * 1000, 3)


def validate_upstream(upstream: Path, source: Path) -> None:
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != PIN:
        raise SystemExit(f"expected pinned Pi {PIN}, found {pin}")
    subprocess.run(
        ["git", "-C", upstream, "ls-files", "--error-unmatch", "--", SUITE],
        stdout=subprocess.DEVNULL,
        check=True,
    )
    subprocess.run(["git", "-C", upstream, "diff", "--quiet", pin, "--", SUITE], check=True)
    if not source.is_file():
        raise SystemExit(f"missing pinned suite {source}")


def host_source(source: Path, package: str) -> str:
    body = sdk["strip_types"](source.read_text())
    for import_line in (
        'import assert from "node:assert";\n',
        'import { describe, it } from "node:test";\n',
    ):
        if body.count(import_line) != 1:
            raise SystemExit(f"missing expected pinned import: {import_line!r}")
        body = body.replace(import_line, "")
    public_import = 'import { renderLatex } from "../src/index.ts";'
    if body.count(public_import) != 1:
        raise SystemExit(f"missing expected public import: {public_import!r}")
    body = body.replace(public_import, "")
    if 'from "../' in body:
        raise SystemExit("unexpected internal import in the pinned suite")
    return REGISTER.replace("__PACKAGE__", json.dumps(package)) + body + RUN


def oracle(upstream: Path, source: Path) -> dict:
    result, elapsed = run(
        ["node", "--test", "--test-reporter=tap", str(source)], cwd=upstream
    )
    summary = {
        key: int(value)
        for key, value in re.findall(r"^# (tests|pass|fail|skipped|todo) (\d+)$", result.stdout, re.M)
    }
    return {
        "exit": result.returncode,
        "duration_ms": elapsed,
        **summary,
        "tail": (result.stdout or "")[-2000:],
    }


def replay(binary: Path, source: Path, package: str) -> dict:
    rows, process = sdk["execute"](binary, host_source(source, package), 180)
    return {
        "binary": str(binary),
        "package": package,
        "cases": rows,
        "stdout": (process.stdout or "")[-1000:],
        "stderr": (process.stderr or "")[-2000:],
    }


def native_markdown(upstream: Path, rust_tests: Path | None, generated: list[dict]) -> dict:
    # Compare all four complete snapshots, including the display integral that
    # nests a superscript. The native transcript test asserts the same lines.
    probe = """
import { Markdown } from "./packages/tui/dist/index.js";
import { stripVTControlCharacters } from "node:util";
const theme = new Proxy({}, {get: () => text => text});
const snapshots = JSON.parse(process.argv[1]).map(source =>
    new Markdown(source, 0, 0, theme).render(80).map(line => stripVTControlCharacters(line).trimEnd()).join("\\n"));
console.log(JSON.stringify(snapshots));
"""
    oracle = subprocess.check_output(["node", "--input-type=module", "-e", probe, json.dumps(NATIVE_FORMULAS)],
                                     cwd=upstream, text=True)
    snapshots = json.loads(oracle)
    recorded = json.loads(DEFAULT_REPORT.read_text())["generated_cases"]
    if [row["calls"] for row in recorded] != [row["calls"] for row in generated]:
        raise ValueError("Native formula fixtures differ from the fresh public comparison")
    corpus = "interactive::markdown::latex::tests::matches_pinned_public_latex_calls"
    if rust_tests is None:
        command = ["cargo", "test", "--locked", "--bin", "pi-port", "--", NATIVE_TEST, "--exact", "--nocapture"]
    else:
        command = [str(rust_tests), NATIVE_TEST, "--exact", "--nocapture"]
    result, elapsed = run(command, cwd=REPO)
    if result.returncode == 0:
        line = next((line for line in result.stdout.splitlines() if line.startswith("Markdown snapshots: ")), "")
        if not line or json.loads(line.removeprefix("Markdown snapshots: ")) != snapshots:
            raise ValueError("Native Markdown snapshots differ from the pinned Markdown renderer")
    corpus_command = [corpus if arg == NATIVE_TEST else arg for arg in command]
    corpus_result, corpus_elapsed = run(corpus_command, cwd=REPO)
    passed = all(r.returncode == 0 and re.search(r"test result: ok\. 1 passed;", r.stdout)
                 for r in [result, corpus_result])
    return {
        "test": NATIVE_TEST,
        "command": Path(command[0]).name,
        "exit": result.returncode,
        "passed": passed,
        "duration_ms": elapsed,
        "formulas": NATIVE_FORMULAS,
        "native_formula_calls": sum(len(row["calls"]) for row in generated),
        "native_formula_test": corpus,
        "native_formula_milliseconds": corpus_elapsed,
        "native_formula_stdout": corpus_result.stdout[-2000:],
        "stdout": (result.stdout or "")[-2000:],
        "stderr": (result.stderr or "")[-2000:],
    }


def value_of(record: dict):
    if record.get("kind") == "undefined":
        return None, False
    return record.get("value"), True


def line_map(source: Path):
    literals = extract_cases(source)
    template = [entry for entry in literals if "${" in entry[0]]
    if len(template) != 1:
        raise SystemExit("expected exactly one generated-title template")
    standalone = {title: line for title, line in literals if "${" not in title}
    return literals, template[0][1], standalone


def exact_row(rows: list[dict], index: int, label: str) -> dict:
    if index >= len(rows):
        raise SystemExit(f"{label}: missing runtime row {index}")
    row = rows[index]
    if row.get("status") != "verified":
        return row
    if not row.get("assertions") or not all(item.get("pass") for item in row["assertions"]):
        raise SystemExit(f"{label}: assertion did not pass for {row.get('fullName')}")
    if not row.get("calls"):
        raise SystemExit(f"{label}: no renderLatex call recorded for {row.get('fullName')}")
    return row


def compare_runs(runs: dict[str, dict], count: int, generated_line: int, standalone: dict[str, int]) -> tuple[list[dict], list[str]]:
    labels = list(runs)
    names = []
    for label in labels:
        rows = runs[label]["cases"]
        if len(rows) != count:
            raise SystemExit(f"{label}: recorded {len(rows)} cases, expected {count}")
        if not names:
            names = [row["fullName"] for row in rows]
        elif [row["fullName"] for row in rows] != names:
            raise SystemExit(f"{label}: registrations differ from the pinned suite")

    rows = []
    problems = []
    for index, full_name in enumerate(names):
        canonical = None
        row_problems = []
        modern = None
        for label in labels:
            row = exact_row(runs[label]["cases"], index, label)
            if row.get("status") != "verified":
                row_problems.append(f"{label}: {row.get('reason', 'failed')}")
                continue
            if modern is None:
                modern = row
            try:
                expected = [value_of(item["expected"]) for item in row["assertions"]]
                observed = [(call["observed"], call["defined"]) for call in row["calls"]]
            except (KeyError, TypeError) as error:
                row_problems.append(f"{label}: malformed evidence ({error})")
                continue
            if expected != observed:
                row_problems.append(f"{label}: observed output differs from expected")
            if canonical is None:
                canonical = (expected, observed)
            elif (expected, observed) != canonical:
                row_problems.append(f"{label}: output or expectation differs from other hosts")
        if modern is None:
            title = full_name.rsplit(" > ", 1)[-1]
            line = standalone.get(title, generated_line)
            row = {
                "index": index,
                "fullName": full_name,
                "title": title,
                "line": line,
                "source_kind": "generated" if title not in standalone else "literal",
                "status": "divergent",
                "evidence": EVIDENCE,
                "check": CHECK,
                "calls": [],
                "assertions": [],
            }
            rows.append(row)
            problems.extend(f"{full_name}: {problem}" for problem in row_problems)
            continue
        title = modern["title"]
        line = standalone.get(title, generated_line)
        generated = title not in standalone
        row = {
            "index": index,
            "fullName": full_name,
            "title": title,
            "line": line,
            "source_kind": "generated" if generated else "literal",
            "status": "verified" if not row_problems else "divergent",
            "evidence": EVIDENCE,
            "check": CHECK,
            "calls": modern.get("calls", []),
            "assertions": modern.get("assertions", []),
        }
        if generated:
            row["template_line"] = generated_line
        else:
            row["source_line"] = line
        rows.append(row)
        problems.extend(f"{full_name}: {problem}" for problem in row_problems)
    return rows, problems


def build_report(upstream: Path, source: Path, pi: Path, rust: Path, rust_tests: Path | None) -> tuple[dict, bool]:
    started = time.monotonic()
    validate_upstream(upstream, source)
    literals, generated_line, standalone = line_map(source)
    oracle_result = oracle(upstream, source)
    if (oracle_result.get("exit") != 0 or oracle_result.get("tests") != 111
            or oracle_result.get("pass") != 111 or oracle_result.get("fail") != 0
            or oracle_result.get("skipped") != 0):
        raise SystemExit(f"pinned oracle did not pass 111 cases: {oracle_result}")

    runs = {}
    for host, binary in (("Pi", pi), ("Rust", rust)):
        for package in PACKAGES:
            label = f"{host} {package}"
            runs[label] = replay(binary, source, package)
    count = len(runs[list(runs)[0]]["cases"])
    generated, problems = compare_runs(runs, count, generated_line, standalone)
    if count != 111:
        problems.append(f"expected 111 runtime cases, found {count}")

    by_title = {row["title"]: row for row in generated if row["source_kind"] == "literal"}
    cases = []
    for title, line in literals:
        if "${" in title:
            concrete = [row for row in generated if row["line"] == line and row["source_kind"] == "generated"]
            status = "verified" if concrete and all(row["status"] == "verified" for row in concrete) else "divergent"
            entry = {
                "line": line,
                "title": title,
                "status": status,
                "generated": len(concrete),
                "evidence": EVIDENCE,
                "check": CHECK,
            }
            if status != "verified":
                entry["reason"] = "One or more generated registrations failed; inspect generated_cases."
        else:
            row = by_title.get(title)
            entry = {
                "line": line,
                "title": title,
                "status": row["status"] if row else "divergent",
                "runtime_index": row["index"] if row else None,
                "evidence": EVIDENCE,
                "check": CHECK,
            }
            if row is None:
                entry["reason"] = "No runtime registration matched the pinned title."
            else:
                entry["expected"], entry["expected_defined"] = value_of(row["assertions"][0]["expected"])
                entry["observed"], entry["observed_defined"] = row["calls"][0]["observed"], row["calls"][0]["defined"]
        cases.append(entry)

    native = native_markdown(upstream, rust_tests, generated)
    if not native["passed"]:
        problems.append("native Markdown representative formula test failed")

    verified_literals = sum(case["status"] == "verified" for case in cases)
    generated_verified = sum(row["status"] == "verified" for row in generated)
    skipped = sum(row["status"] == "skipped" for row in generated)
    host_summary = {}
    for label, run_data in runs.items():
        host_summary[label] = {
            "binary": run_data["binary"],
            "package": run_data["package"],
            "cases": len(run_data["cases"]),
            "verified": sum(row.get("status") == "verified" for row in run_data["cases"]),
        }
    report = {
        "suite": SUITE,
        "pin": PIN,
        "argv": [
            "{python}",
            "tests/reference/tui-latex-sdk.py",
            "--upstream",
            "{upstream}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
            "--rust-tests",
            "{rust_tests}",
        ],
        "command": (
            f"python3 tests/reference/tui-latex-sdk.py --upstream {upstream} "
            f"--pi {pi} --rust {rust} --rust-tests {rust_tests or 'cargo test --bin pi-port'} "
            f"--output tests/reference/upstream-suites/DF107.json"
        ),
        "seconds": round(time.monotonic() - started, 3),
        "cases": cases,
        "generated_cases": generated,
        "summary": {
            "literal_cases": len(literals),
            "verified_literals": verified_literals,
            "generated_cases": len(generated),
            "generated_verified": generated_verified,
            "skipped_cases": skipped,
            "oracle_node_test": {
                "exit": oracle_result["exit"],
                "tests": oracle_result.get("tests"),
                "pass": oracle_result.get("pass"),
                "fail": oracle_result.get("fail"),
                "skipped": oracle_result.get("skipped"),
            },
            "host_packages": list(PACKAGES),
            "host_runs": host_summary,
            "native_markdown": native,
            "candidate_run": {"verified": verified_literals},
        },
        "host_comparison": {
            "status": "verified" if not problems else "divergent",
            "cases": count,
            "packages": list(PACKAGES),
            "differences": problems,
        },
        "public_exports": {
            "hosts": {
                "Pi": str(pi),
                "Rust": str(rust),
            },
            "packages": list(PACKAGES),
            "evidence": "packages/tui/test/latex.test.ts imports renderLatex from ../src/index.ts; the harness binds it to the published package export",
        },
    }
    ok = (
        verified_literals == len(literals)
        and generated_verified == len(generated)
        and skipped == 0
        and not problems
        and native["passed"]
    )
    return report, ok


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--rust-tests", type=Path)
    parser.add_argument("--output", type=Path, help="Write a new report after all checks pass")
    args = parser.parse_args()
    upstream = args.upstream.resolve(strict=True)
    source = (upstream / SUITE).resolve()
    if not source.is_relative_to(upstream) or source.relative_to(upstream).as_posix() != SUITE:
        raise SystemExit(f"unexpected suite path {source}")
    report, ok = build_report(upstream, source, args.pi.resolve(strict=True), args.rust.resolve(strict=True), args.rust_tests)
    if args.output and ok:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(
        f"{report['suite']}: {report['summary']['verified_literals']}/"
        f"{report['summary']['literal_cases']} source lines, "
        f"{report['summary']['generated_verified']}/{report['summary']['generated_cases']} runtime rows, "
        f"native Markdown {'verified' if report['summary']['native_markdown']['passed'] else 'failed'}"
    )
    if not ok:
        for problem in report["host_comparison"]["differences"]:
            print(problem, file=sys.stderr)
        raise SystemExit(1)


if __name__ == "__main__":
    main()
