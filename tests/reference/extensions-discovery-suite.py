#!/usr/bin/env python3
"""Compare the pinned extensions-discovery suite with the Rust host path.

The upstream Vitest file runs once as the oracle, then again with only its
loader module aliased to a shim. The shim calls the test-only Rust adapter in
``src/extensions.rs``; every original it() body and assertion is unchanged.
"""
import argparse
import json
import os
import re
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

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/coding-agent/test/extensions-discovery.test.ts"
ROOT = Path(__file__).resolve().parents[2]
SHIM = ROOT / "tests/reference/extensions-discovery-loader-shim.mjs"
CONFIG = ROOT / "tests/reference/vitest-extensions-discovery.config.mjs"

SOURCE_CASE = re.compile(r'^\s*it\(\s*(["\'])(.*?)\1')

# Rust production path exercised by each family of upstream assertions.
EVIDENCE = {
    "discovery": "src/extensions.rs::package/discover; adapter tests/reference/extensions-discovery-loader-shim.mjs",
    "configured": "src/resource_paths.rs::roots + src/extensions.rs::discover; adapter tests/reference/extensions-discovery-loader-shim.mjs",
    "loading": "src/extensions/host.cjs::initialize (dynamic import + factory call); adapter tests/reference/extensions-discovery-loader-shim.mjs",
    "errors": "src/extensions/host.cjs::initialize (rememberExtensionError); adapter tests/reference/extensions-discovery-loader-shim.mjs",
    "load_only": "src/resource_paths.rs::roots (no_extensions + explicit CLI roots) + src/extensions.rs::discover",
}


def evidence_for(line, title):
    if "coding-agent entrypoint" in title or "OAuth compatibility barrel" in title:
        return "src/extensions/host.cjs::registerHooks.resolve/load (virtual module map + TypeScript loader)"
    if "does not infer package ownership" in title:
        return "src/extensions/host.cjs::registerHooks.resolve (physical next() before virtual fallback)"
    if "explicitly configured" in title or "own node_modules" in title:
        return EVIDENCE["configured"]
    if "loadExtensions" in title:
        return EVIDENCE["load_only"]
    if "error" in title.lower():
        return EVIDENCE["errors"]
    if line >= 354:
        return EVIDENCE["loading"]
    return EVIDENCE["discovery"]


def source_cases(path):
    rows = []
    for number, text in enumerate(path.read_text().splitlines(), 1):
        match = SOURCE_CASE.match(text)
        if match:
            rows.append({"line": number, "title": match.group(2)})
    return rows


def run_vitest(vitest, package_root, relative_suite, output, env=None, config=None):
    command = ["node", str(vitest), "run", relative_suite]
    if config:
        command += ["--config", str(config)]
    command += ["--reporter=json", f"--outputFile={output}"]
    started = time.monotonic()
    result = subprocess.run(
        command,
        cwd=package_root,
        env={**_inherited(), **(env or {})},
        text=True,
        capture_output=True,
    )
    elapsed = round(time.monotonic() - started, 3)
    if result.returncode not in (0, 1):
        raise SystemExit(f"Vitest failed to run:\n{result.stdout}\n{result.stderr}")
    if not output.exists():
        raise SystemExit(f"Vitest did not write {output}:\n{result.stdout}\n{result.stderr}")
    return json.loads(output.read_text()), elapsed, result


def assertions(report):
    rows = []
    for file_result in report.get("testResults", []):
        for assertion in file_result.get("assertionResults", []):
            rows.append(assertion)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--suite", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--rust-tests", required=True, type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--oracle-only", action="store_true")
    args = parser.parse_args()

    upstream = args.upstream.resolve()
    suite_path = args.suite.resolve()
    relative = suite_path.relative_to(upstream).as_posix()
    if relative != SUITE:
        raise SystemExit(f"unexpected suite: {relative}")
    package_root = suite_path.parent.parent
    vitest = upstream / "node_modules/vitest/vitest.mjs"
    if not vitest.is_file():
        raise SystemExit(f"missing pinned Vitest: {vitest}")
    for path in (SHIM, CONFIG):
        if not path.is_file():
            raise SystemExit(f"missing harness file: {path}")

    revision = subprocess.check_output(["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        raise SystemExit(f"upstream pin is {revision}, expected {PIN}")
    if subprocess.run(["git", "-C", str(upstream), "diff", "--quiet", revision, "--", relative]).returncode:
        raise SystemExit(f"upstream suite differs from pin: {relative}")

    expected = source_cases(suite_path)
    if len(expected) != 31:
        raise SystemExit(f"expected 31 literal cases at pin, found {len(expected)}")

    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="pi-ext-discovery-") as temporary:
        directory = Path(temporary)
        oracle_report_path = directory / "oracle.json"
        rust_report_path = directory / "rust.json"
        trace_path = directory / "adapter-invocations.log"
        test_path = suite_path.relative_to(package_root).as_posix()
        oracle, oracle_seconds, oracle_process = run_vitest(vitest, package_root, test_path, oracle_report_path)
        oracle_rows = assertions(oracle)
        oracle_titles = [row["title"] for row in oracle_rows]
        if (oracle_process.returncode or oracle.get("numPassedTests") != 31
                or oracle.get("numTotalTests") != 31 or oracle.get("numPendingTests")):
            for row in oracle_rows:
                if row["status"] != "passed":
                    print(row["fullName"], row["status"], *row.get("failureMessages", []), sep="\n", file=sys.stderr)
            for result in oracle.get("testResults", []):
                if result.get("message"):
                    print(result["message"], file=sys.stderr)
            if oracle_process.stderr:
                print(oracle_process.stderr, file=sys.stderr)
            raise SystemExit(
                f"oracle is not 31 passed: total={oracle.get('numTotalTests')} "
                f"failed={oracle.get('numFailedTests')} pending={oracle.get('numPendingTests')}"
            )
        if oracle_titles != [row["title"] for row in expected]:
            raise SystemExit("oracle titles/lines differ from the pinned source")

        if args.oracle_only:
            print(f"oracle: 31/31 passed in {oracle_seconds}s")
            return 0

        environment = {
            "PI_EXTENSIONS_SUITE_ROOT": str(package_root),
            "PI_EXTENSIONS_SHIM": str(SHIM),
            "PI_EXTENSIONS_RUST_TESTS": str(args.rust_tests.resolve()),
            "PI_EXTENSIONS_TRACE": str(trace_path),
            "PI_OFFLINE": "1",
        }
        rust, rust_seconds, rust_process = run_vitest(
            vitest, package_root, test_path, rust_report_path, environment, CONFIG
        )
        rust_rows = assertions(rust)
        rust_titles = [row["title"] for row in rust_rows]
        adapter_invocations = (
            len(trace_path.read_text().splitlines()) if trace_path.is_file() else 0
        )

    subprocess.run([sys.executable, str(ROOT / "tests/reference/extension-private-dependencies.py"),
                    str(args.pi.resolve()), str(args.rust.resolve())], check=True)
    total_seconds = round(time.monotonic() - started, 3)
    generated = [row for row in rust_rows if row["title"] not in {item["title"] for item in expected}]
    missing = [item for item in expected if item["title"] not in set(rust_titles)]
    if missing:
        raise SystemExit(f"Rust run omitted cases: {[item['title'] for item in missing]}")
    if generated:
        raise SystemExit(f"Rust run generated unexpected cases: {[row['title'] for row in generated]}")
    if rust.get("numTotalTests") != 31 or rust.get("numPendingTests"):
        raise SystemExit(
            f"Rust run is not 31 executed: total={rust.get('numTotalTests')} "
            f"pending={rust.get('numPendingTests')}"
        )
    if adapter_invocations != 31:
        raise SystemExit(
            f"loader alias reached the Rust adapter {adapter_invocations} times, expected 31"
        )

    rust_by_title = {row["title"]: row for row in rust_rows}
    cases = []
    for item in expected:
        assertion = rust_by_title[item["title"]]
        if assertion["status"] == "passed":
            reason = "Original upstream assertion passed through the Rust discovery/host adapter."
            if "own node_modules" in item["title"]:
                reason += (
                    " The pinned fixture has no local node_modules; both oracle and Rust resolve"
                    " the hoisted upstream dependency. The CLI companion separately verifies"
                    " two incompatible copies in distinct per-extension node_modules."
                )
            status = "verified"
        else:
            reason = "; ".join(assertion.get("failureMessages") or ["assertion failed"])
            status = "divergent"
        cases.append({
            "line": item["line"],
            "title": item["title"],
            "status": status,
            "evidence": evidence_for(item["line"], item["title"]),
            "check": "pinned Vitest assertion replayed with extensions/loader.ts aliased to the Rust adapter",
            "reason": reason,
        })

    verified = sum(case["status"] == "verified" for case in cases)
    report = {
        "suite": SUITE,
        "pin": PIN,
        "command": (
            "python3 tests/reference/extensions-discovery-suite.py "
            "--upstream /tmp/pi-v100-tag-current --suite "
            "/tmp/pi-v100-tag-current/packages/coding-agent/test/extensions-discovery.test.ts "
            "--pi /tmp/pi-v100-darwin-reference/pi/pi --rust <binary> --rust-tests <test-binary>"
        ),
        "seconds": total_seconds,
        "oracle_seconds": oracle_seconds,
        "rust_seconds": rust_seconds,
        "literal_cases": len(expected),
        "verified_literals": verified,
        "adapter_invocations": adapter_invocations,
        "skipped": [],
        "generated_cases": [],
        "cases": cases,
        "argv": [
            "{python}",
            "tests/reference/extensions-discovery-suite.py",
            "--upstream",
            "{upstream}",
            "--suite",
            "{suite}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
            "--rust-tests",
            "{rust_tests}",
        ],
        "notes": (
            "The suite is asynchronous Vitest, so run-node-suite.mjs does not apply. "
            "The shim invokes one test-only Rust adapter per upstream call; the adapter uses "
            "Resources::for_session, Extensions::initialize, and report_extensions, and the original "
            "it() bodies/assertions run unchanged. Oracle and Rust both executed 31 literal cases "
            "with no skips or generated rows."
        ),
    }
    if args.report:
        temporary = args.report.with_suffix(f".{os.getpid()}.tmp")
        temporary.parent.mkdir(parents=True, exist_ok=True)
        temporary.write_text(json.dumps(report, indent=2) + "\n")
        temporary.replace(args.report)
    print(
        f"oracle 31/31 in {oracle_seconds}s; Rust {verified}/31 in {rust_seconds}s; "
        f"total {total_seconds}s; generated=0 skipped=0"
    )
    if rust_process.returncode != 0 or verified != 31:
        print(rust_process.stdout, file=sys.stderr)
        print(rust_process.stderr, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
