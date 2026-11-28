#!/usr/bin/env python3
"""Compare the original Vitest suite and its mapped production Rust regressions in two batches."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("rust_tests", type=Path)
    parser.add_argument("rust_module")
    args = parser.parse_args()
    report = json.loads(args.report.read_text())
    suite = Path(report["suite"])
    package_path = Path(*suite.parts[:2])
    package = args.upstream / package_path
    with tempfile.TemporaryDirectory(prefix="pi-vitest-suite-") as directory:
        output = Path(directory) / "vitest.json"
        subprocess.run(["node", args.upstream / "node_modules/vitest/vitest.mjs", "run",
                        suite.relative_to(package_path), "--reporter=json",
                        f"--outputFile={output}"], cwd=package, check=True)
        files = json.loads(output.read_text())["testResults"]
    if len(files) != 1 or Path(files[0]["name"]).resolve() != (args.upstream / suite).resolve():
        raise ValueError(f"expected only the assigned suite {suite}")
    results = files[0]["assertionResults"]
    cases = report["cases"] + report.get("generated_cases", [])
    if Counter(case["title"] for case in cases) != Counter(case["title"] for case in results):
        raise ValueError("runtime Vitest titles differ from the mapped cases")
    passed = {case["fullName"] for case in results if case["status"] == "passed"}
    rust = subprocess.run([args.rust_tests, args.rust_module + "::"], capture_output=True, text=True)
    if rust.returncode:
        raise RuntimeError(rust.stdout + rust.stderr)
    tests = set(re.findall(r"^test ([^ ]+) \.\.\. ok$", rust.stdout, flags=re.MULTILINE))
    for case in cases:
        if case["status"] != "verified":
            continue
        if case["evidence"].startswith("tests/reference/resource-loader-sdk.py::"):
            if case["fullName"] not in passed:
                raise ValueError(f"original suite did not pass {case['fullName']}")
            # The resource-loader SDK runner checks these cases against both
            # public extension hosts; there is no native Rust test to run.
            continue
        if "fullName" in case:
            name = case["fullName"]
        else:
            name, = (entry["fullName"] for entry in results if entry["title"] == case["title"])
        function = case["evidence"].split("::")[-1]
        rust_name = args.rust_module + "::" + function
        if (sys.platform == "win32" and case.get("kind") == "conditional-skip"
                and case.get("condition") in ('test.skipIf(process.platform === "win32")', 'it.skipIf(process.platform === "win32")')
                and any(row["fullName"] == name and row["status"] in ("skipped", "pending")
                        for row in results) and rust_name not in tests):
            print(f"SKIP {name} (skipped by upstream on Windows)")
            continue
        if name not in passed or rust_name not in tests:
            raise ValueError(f"case did not pass both runners: {name} / {rust_name}")
        print(f"PASS {name} / {rust_name}")


if __name__ == "__main__":
    main()
