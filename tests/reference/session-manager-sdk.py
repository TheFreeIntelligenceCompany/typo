#!/usr/bin/env python3
"""Differential run of the pinned Pi 1.0.0 session-manager suites against both
public extension SDKs.

Usage: python3 tests/reference/session-manager-sdk.py <official-pi> <rust-pi> --upstream <built-checkout>

The pinned upstream test files are read read-only. Only their import blocks are
rewritten to point at the public `@earendil-works/pi-coding-agent` export and a
small in-fixture vitest harness. The 18 cases whose assertions call helpers that
Pi keeps internal (`loadEntriesFromFile`, `findMostRecentSession`) are skipped by
title and reported as blocked rather than claimed as verified.

Both binaries run the same 64 pinned cases in RPC mode as an extension
command and write a JSON report. Six additional cases exercise public
SessionManager constructors/methods that the pinned suites do not cover.
"""
import argparse
from collections import Counter
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("pi", type=Path)
parser.add_argument("rust", type=Path)
parser.add_argument("--upstream", type=Path, default=os.environ.get("PI_V100_SOURCE", "/tmp/pi-v100-tag-current"))
args = parser.parse_args()
PI, RUST = args.pi.resolve(), args.rust.resolve()
HERE = Path(__file__).resolve().parent
FIXTURE_FILES = HERE / "session-manager-sdk"
PINNED = args.upstream.resolve()
FILE_OPERATIONS = PINNED / "packages/coding-agent/test/session-manager/file-operations.test.ts"
TREE_TRAVERSAL = PINNED / "packages/coding-agent/test/session-manager/tree-traversal.test.ts"

COMMON_IMPORTS = '''import { constants as bufferConstants } from "buffer";
import {
\tappendFileSync,
\tcloseSync,
\texistsSync,
\tmkdirSync,
\tmkdtempSync,
\topenSync,
\treadFileSync,
\trmSync,
\twriteFileSync,
\twriteSync,
} from "fs";
import { tmpdir } from "os";
import { join } from "path";
import { afterEach, beforeEach, describe, expect, it } from "./harness.ts";
import { SessionManager } from "@earendil-works/pi-coding-agent";
import type { CustomEntry } from "@earendil-works/pi-coding-agent";
import { findMostRecentSession, loadEntriesFromFile } from "./unsupported.ts";
import { assistantMsg, readSessionFileRoles, userMsg } from "./utilities.ts";

'''

BLOCKED_TITLES = [
    "returns empty array for non-existent file",
    "returns empty array for empty file",
    "returns empty array for file without valid session header",
    "returns empty array for malformed JSON",
    "loads valid session file",
    "skips malformed lines but keeps valid ones",
    "adds a newline after an unterminated valid record",
    "adds a newline after an unterminated malformed final fragment",
    "does not modify an unterminated non-session file",
    "returns null for empty directory",
    "returns null for non-existent directory",
    "ignores non-jsonl files",
    "ignores jsonl files without valid session header",
    "returns single valid session file",
    "returns most recently modified session",
    "skips invalid files and returns valid one",
    "skips oversized corrupt files and returns a valid session",
    "filters most recent session by cwd",
]

UPSTREAM_TOTAL = 64
UPSTREAM_PASSED = 46
UPSTREAM_BLOCKED = 18
SUPPLEMENTAL_PREFIX = "SessionManager supplemental public API >"
SUPPLEMENTAL_PASSED = 6


def body_after(path: Path, marker: str) -> str:
    text = path.read_text()
    return text[text.index(marker) :]


def suite_source() -> str:
    return (
        COMMON_IMPORTS
        + body_after(FILE_OPERATIONS, "const HEADER_SCAN_LIMIT_BYTES")
        + "\n"
        + body_after(TREE_TRAVERSAL, 'describe("SessionManager append and tree traversal"')
    )


def write(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)


def stage(root: Path) -> Path:
    work = root / "work"
    agent = root / "agent"
    home = root / "home"
    tmp = root / "tmp"
    for directory in (work, agent, home, tmp):
        directory.mkdir(parents=True, exist_ok=True)
    for name in ("harness.ts", "utilities.ts", "unsupported.ts", "supplemental.ts"):
        shutil.copy(FIXTURE_FILES / name, work / name)
    write(work / "blocked.ts", "export const blockedTitles = " + json.dumps(BLOCKED_TITLES, indent=2) + ";\n")
    write(work / "suite.ts", suite_source())
    write(root / "wrapper.ts", (FIXTURE_FILES / "wrapper.ts").read_text())
    return work


def normalize_report(report: dict, root: Path) -> dict:
    text = json.dumps(report)
    text = text.replace(str(root), "<ROOT>")
    text = re.sub(r"/private/var/folders/[^\"\\s]+/T/[^\"\\s]+", "<TMP>", text)
    text = re.sub(r"/var/folders/[^\"\\s]+/T/[^\"\\s]+", "<TMP>", text)
    text = re.sub(r"/tmp/[^\"\\s]+", "<TMP>", text)
    text = re.sub(r"data:text/javascript;base64,[A-Za-z0-9+/=]+", "<DATA_URL>", text)
    return json.loads(text)


def scenario(binary: Path) -> dict:
    root = Path(tempfile.mkdtemp(prefix="smsdk-"))
    report_path = root / "report.json"
    work = stage(root)
    env = _inherited()
    env.update({
        "HOME": str(root / "home"),
        "TMPDIR": str(root / "tmp"),
        "PI_CODING_AGENT_DIR": str(root / "agent"),
        "PI_SM_REPORT": str(report_path),
        "PI_OFFLINE": "1",
        "NO_COLOR": "1",
        "NODE_NO_WARNINGS": "1",
    })
    args = [str(binary), "--mode", "rpc", "--no-session", "-e", str(root / "wrapper.ts")]
    stdout_file, stderr_file = root / "stdout.log", root / "stderr.log"
    with stdout_file.open("w") as out, stderr_file.open("w") as err:
        proc = subprocess.Popen(args, cwd=work, env=env, text=True, stdin=subprocess.PIPE,
                                stdout=out, stderr=err)
    assert proc.stdin is not None
    proc.stdin.write('{"type":"get_commands","id":"c1"}\n')
    proc.stdin.write('{"type":"prompt","id":"p1","message":"/sm-suite"}\n')
    proc.stdin.flush()
    deadline = time.time() + 300
    while time.time() < deadline:
        if report_path.exists():
            try:
                json.loads(report_path.read_text())
                break
            except json.JSONDecodeError:
                pass
        if proc.poll() is not None:
            break
        time.sleep(0.05)
    try:
        proc.stdin.close()
    except Exception:
        pass
    try:
        proc.wait(timeout=30)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    stdout = stdout_file.read_text(errors="replace")
    stderr = stderr_file.read_text(errors="replace")
    report = {}
    if report_path.exists():
        try:
            report = json.loads(report_path.read_text())
        except json.JSONDecodeError as error:
            report = {"fatal": f"invalid report: {error}"}
    result = {
        "report": normalize_report(report, root) if report else {},
        "rpc": {
            "code": proc.returncode,
            "hasCommand": "sm-suite" in stdout,
            "stderr": stderr[-4000:] if stderr else "",
            "stdout": stdout[-4000:] if not report else "",
        },
    }
    if not report:
        print(f"DEBUG {binary} produced no report", file=sys.stderr)
        print(stdout[-6000:], file=sys.stderr)
        print(stderr[-6000:], file=sys.stderr)
    result["_root"] = str(root)
    result["_raw_report"] = report
    return result


def blocked_name(name: str) -> bool:
    return any(name.endswith(f"> {title}") for title in BLOCKED_TITLES)


def supplemental_name(name: str) -> bool:
    return name.startswith(SUPPLEMENTAL_PREFIX)


def split_tests(tests: list[dict]) -> tuple[list[dict], list[dict]]:
    upstream = [test for test in tests if not supplemental_name(test.get("name", ""))]
    supplemental = [test for test in tests if supplemental_name(test.get("name", ""))]
    return upstream, supplemental


def original_tests():
    package = PINNED / "packages/coding-agent"
    suites = [FILE_OPERATIONS, TREE_TRAVERSAL]
    reports = [json.loads((HERE / "upstream-suites" / name).read_text())
               for name in ("S292d81af2d.json", "S58a6cec990.json")]
    revision = subprocess.check_output(["git", "-C", PINNED, "rev-parse", "HEAD"], text=True).strip()
    if any(report["pin"] != revision for report in reports):
        raise ValueError("unexpected upstream revision")
    subprocess.run(["git", "-C", PINNED, "diff", "--exit-code", revision, "--",
                    *(suite.relative_to(PINNED) for suite in suites)], check=True)
    with tempfile.TemporaryDirectory(prefix="pi-sm-vitest-") as scratch:
        output = Path(scratch) / "result.json"
        subprocess.run(["node", PINNED / "node_modules/vitest/vitest.mjs", "run",
                        *(suite.relative_to(package) for suite in suites),
                        "--reporter=json", f"--outputFile={output}"], cwd=package, check=True)
        files = {Path(row["name"]).resolve(): row for row in json.loads(output.read_text())["testResults"]}
    if set(files) != set(suites):
        raise ValueError("unexpected original session-manager suites")
    expected = {}
    for suite, report in zip(suites, reports):
        cases = files[suite]["assertionResults"]
        mapped = report["cases"] + report["generated_cases"]
        if Counter(c["title"] for c in mapped) != Counter(c["title"] for c in cases):
            raise ValueError(f"runtime titles differ from mapping for {suite}")
        for case in cases:
            if case["status"] != "passed":
                raise ValueError(f"original test did not pass: {case['fullName']}")
            name = " > ".join([*case["ancestorTitles"], case["title"]])
            blocked = blocked_name(name)
            matches = [row for row in mapped if row["title"] == case["title"]
                       and row.get("fullName", case["fullName"]) == case["fullName"]]
            if len(matches) != 1 or matches[0]["status"] != ("blocked" if blocked else "verified"):
                raise ValueError(f"case status differs from its receipt: {name}")
            expected[name] = "skipped" if blocked else "passed"
    return expected


def main() -> int:
    reference = original_tests()
    results = {"pi": scenario(Path(PI)), "rust": scenario(Path(RUST))}
    failed = False
    for label in ("pi", "rust"):
        tests = results[label]["report"].get("tests", [])
        upstream, supplemental = split_tests(tests)
        actual = {case["name"]: case["status"] for case in upstream}
        if actual != reference:
            failed = True
            print(f"{label}: differences from original Vitest names or verdicts:",
                  sorted(reference.items() - actual.items()), sorted(actual.items() - reference.items()))
        upstream_passed = sum(1 for test in upstream if test.get("status") == "passed")
        upstream_skipped = sum(1 for test in upstream if test.get("status") == "skipped")
        supplemental_passed = sum(1 for test in supplemental if test.get("status") == "passed")
        print(
            f"{label}: {upstream_passed} pinned passed, {upstream_skipped} blocked, "
            f"{supplemental_passed} supplemental passed, {len(tests)} total"
        )
        if (
            len(upstream) != UPSTREAM_TOTAL
            or upstream_passed != UPSTREAM_PASSED
            or upstream_skipped != UPSTREAM_BLOCKED
        ):
            failed = True
            for test in upstream:
                if test.get("status") != "passed" and not blocked_name(test["name"]):
                    print(f"FAIL {label} {test['name']}")
                    print(test.get("error", "")[:3000])
        if len(supplemental) != SUPPLEMENTAL_PASSED or supplemental_passed != SUPPLEMENTAL_PASSED:
            failed = True
            for test in supplemental:
                if test.get("status") != "passed":
                    print(f"FAIL {label} supplemental {test['name']}")
                    print(test.get("error", "")[:3000])
        if results[label]["report"].get("fatal"):
            failed = True
            print(f"FATAL {label}: {results[label]['report']['fatal'][:4000]}")
        provenance = results[label]["report"].get("provenance") or {}
        exports = provenance.get("exports") or {}
        probe = provenance.get("probe") or {}
        if exports.get("SessionManager") != "function":
            failed = True
            print(f"PROVENANCE {label}: SessionManager is {exports.get('SessionManager')!r}")
        for helper in ("loadEntriesFromFile", "findMostRecentSession"):
            if exports.get(helper) != "undefined":
                failed = True
                print(f"PROVENANCE {label}: {helper} unexpectedly exported as {exports.get(helper)!r}")
        expected_probe = {
            "isClass": True,
            "isPersisted": False,
            "entryTypes": ["message", "thinking_level_change", "message"],
            "treeRoots": 1,
            "branchLength": 1,
            "contextRoles": ["user", "assistant"],
        }
        for key, expected in expected_probe.items():
            if probe.get(key) != expected:
                failed = True
                print(f"PROVENANCE {label}: probe.{key} = {probe.get(key)!r}, expected {expected!r}")
        if not isinstance(probe.get("leafId"), str) or not probe.get("firstIdType") == "string":
            failed = True
            print(f"PROVENANCE {label}: probe ids = {probe!r}")

    pi_tests = {test["name"]: test for test in results["pi"]["report"].get("tests", [])}
    rust_tests = {test["name"]: test for test in results["rust"]["report"].get("tests", [])}
    if set(pi_tests) != set(rust_tests):
        failed = True
        print("DIFF test names")
        for name in sorted(set(pi_tests) - set(rust_tests)):
            print(f"  only official: {name}")
        for name in sorted(set(rust_tests) - set(pi_tests)):
            print(f"  only rust: {name}")
    for name in sorted(set(pi_tests) | set(rust_tests)):
        pi_test = pi_tests.get(name)
        rust_test = rust_tests.get(name)
        expected = "skipped" if blocked_name(name) else "passed"
        for label, test in (("official", pi_test), ("rust", rust_test)):
            if test is None or test.get("status") != expected:
                failed = True
                print(f"DIFF {label} {name}: {test.get('status') if test else 'missing'} (expected {expected})")
                if test:
                    print(test.get("error", "")[:2000])
        if pi_test is not None and rust_test is not None and pi_test.get("status") != rust_test.get("status"):
            failed = True
            print(f"DIFF status {name}")
            print("  PI  :", pi_test.get("status"), pi_test.get("error", "")[:1200])
            print("  RUST:", rust_test.get("status"), rust_test.get("error", "")[:1200])

    summary = {
        label: {
            "total": len(results[label]["report"].get("tests", [])),
            "passed": sum(1 for test in results[label]["report"].get("tests", []) if test.get("status") == "passed"),
            "blocked": sum(1 for test in results[label]["report"].get("tests", []) if test.get("status") == "skipped"),
            "upstream": {
                "passed": sum(1 for test in split_tests(results[label]["report"].get("tests", []))[0] if test.get("status") == "passed"),
                "blocked": sum(1 for test in split_tests(results[label]["report"].get("tests", []))[0] if test.get("status") == "skipped"),
                "total": len(split_tests(results[label]["report"].get("tests", []))[0]),
            },
            "supplemental": {
                "passed": sum(1 for test in split_tests(results[label]["report"].get("tests", []))[1] if test.get("status") == "passed"),
                "total": len(split_tests(results[label]["report"].get("tests", []))[1]),
            },
            "tests": [
                {"name": test["name"], "status": test.get("status")}
                for test in results[label]["report"].get("tests", [])
            ],
            "provenance": results[label]["report"].get("provenance"),
            "fatal": results[label]["report"].get("fatal"),
        }
        for label in ("pi", "rust")
    }
    summary_path = os.environ.get("PI_SM_SDK_REPORT")
    if summary_path:
        Path(summary_path).write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    for label in ("pi", "rust"):
        print(f"{label} rpc:", json.dumps(results[label]["rpc"], sort_keys=True)[:2000])
    print("RESULT:", "FAIL" if failed else "PASS", json.dumps({
        label: {
            "pinned_passed": sum(1 for test in split_tests(results[label]["report"].get("tests", []))[0] if test.get("status") == "passed"),
            "blocked": sum(1 for test in split_tests(results[label]["report"].get("tests", []))[0] if test.get("status") == "skipped"),
            "pinned_total": len(split_tests(results[label]["report"].get("tests", []))[0]),
            "supplemental_passed": sum(1 for test in split_tests(results[label]["report"].get("tests", []))[1] if test.get("status") == "passed"),
            "supplemental_total": len(split_tests(results[label]["report"].get("tests", []))[1]),
            "total": len(results[label]["report"].get("tests", [])),
        }
        for label in ("pi", "rust")
    }, sort_keys=True))
    if failed:
        for label in ("pi", "rust"):
            print(f"keeping {label} fixture at {results[label]['_root']}")
    else:
        for label in ("pi", "rust"):
            shutil.rmtree(results[label]["_root"], ignore_errors=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
