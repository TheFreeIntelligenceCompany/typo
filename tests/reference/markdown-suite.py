#!/usr/bin/env python3
"""Replay the pinned Markdown suite's original assertions on the Rust renderer.

The Node runner executes ``packages/tui/test/markdown.test.ts`` twice. The
first pass uses Pi's own ``Markdown`` component and records render requests;
the second pass uses a facade that returns rows from the batched Rust adapter
(``src/interactive/markdown/upstream.rs``). Assertions are never rewritten.
"""
import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUITE = "packages/tui/test/markdown.test.ts"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="pinned Pi checkout")
    parser.add_argument("--suite", type=Path, help="path to markdown.test.ts (default: upstream suite)")
    parser.add_argument("--rust-tests", required=True, type=Path, help="compiled pi-port test binary")
    parser.add_argument("--output", type=Path, help="explicitly regenerate the case receipt")
    parser.add_argument("--result", type=Path, help="write the raw runner result here")
    args = parser.parse_args()

    upstream = args.upstream.resolve(strict=True)
    suite = (args.suite or (upstream / SUITE)).resolve(strict=True)
    rust_tests = args.rust_tests.resolve(strict=True)
    node = shutil.which("node")
    if not node:
        raise SystemExit("node is required")
    runner = ROOT / "tests/reference/run-markdown-suite.mjs"
    if not runner.is_file():
        raise SystemExit(f"missing {runner}")

    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="pi-markdown-report-") as temporary:
        result_path = Path(args.result) if args.result else Path(temporary) / "result.json"
        result_path.parent.mkdir(parents=True, exist_ok=True)
        result_path.unlink(missing_ok=True)
        process = subprocess.run(
            [node, str(runner), "--suite", str(suite), "--upstream", str(upstream),
             "--rust-tests", str(rust_tests), "--result", str(result_path)],
            cwd=ROOT,
            text=True,
            capture_output=True,
        )
        if not result_path.is_file():
            sys.stderr.write(process.stdout)
            sys.stderr.write(process.stderr)
            raise SystemExit(f"Markdown suite runner failed ({process.returncode})")
        result = json.loads(result_path.read_text())
        result["seconds"] = round(time.monotonic() - started, 2)

    receipt = ROOT / "tests/reference/upstream-suites/D3.json"
    result["argv"] = ["{python}", "tests/reference/markdown-suite.py", "--upstream", "{upstream}",
                      "--suite", "{suite}", "--rust-tests", "{rust_tests}"]
    if args.output:
        stable = {key: result[key] for key in ("suite", "pin", "argv", "cases", "generated_cases")}
        for case in stable["cases"]:
            if "reason" in case:
                case["reason"] = re.sub(r"\x1b\[[0-9;]*m", "", case["reason"])
        args.output.write_text(json.dumps(stable, indent=2) + "\n")
    else:
        expected = json.loads(receipt.read_text())
        def verdicts(report):
            return [(case["line"], case["title"], case["status"]) for case in report["cases"]]
        if verdicts(result) != verdicts(expected):
            raise SystemExit("Markdown case identities or verdicts changed. Review the per-case result.")

    counts = {}
    for case in result["cases"]:
        counts[case["status"]] = counts.get(case["status"], 0) + 1
    print(json.dumps({
        "suite": result["suite"],
        "cases": len(result["cases"]),
        **counts,
        "seconds": result["seconds"],
        "upstream_seconds": result["upstream_seconds"],
        "adapter_seconds": result["adapter_seconds"],
        "rust_seconds": result["rust_seconds"],
    }))
    for case in result["cases"]:
        if case["status"] in {"divergent", "blocked"}:
            print(f"{case['status'].upper()} {case['title']}: {case['reason']}", file=sys.stderr)
    if process.returncode != 0:
        sys.stderr.write(process.stdout)
        sys.stderr.write(process.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
