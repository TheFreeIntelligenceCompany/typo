#!/usr/bin/env python3
"""Run a Vitest suite with run-vitest-suite.mjs and write a candidate case report."""
import argparse
from collections import Counter
import json
from pathlib import Path
import runpy
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--suite", required=True, help="packages/.../test/NAME.test.ts")
    parser.add_argument("--module", required=True, help="original relative import specifier")
    parser.add_argument("--exports", required=True, help="comma-separated functions on the target")
    parser.add_argument("--test", required=True, help="fully qualified Rust adapter test name")
    parser.add_argument("--evidence", required=True, help="repository path with optional ::symbol")
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    inventory = runpy.run_path(str(HERE / "reconcile_upstream_cases.py"))
    start = time.monotonic()
    upstream = args.upstream.resolve()
    source = (upstream / args.suite).resolve()
    if (not source.is_relative_to(upstream) or source.relative_to(upstream).as_posix() != args.suite
            or not any(args.suite.startswith(f"packages/{tree}/") for tree in inventory["TREES"])):
        parser.error("expected a repository-relative upstream suite path")
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != inventory["PI_REVISION"]:
        parser.error("expected the pinned Pi checkout")
    subprocess.run(["git", "-C", upstream, "ls-files", "--error-unmatch", "--", args.suite],
                   stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["git", "-C", upstream, "diff", "--quiet", pin, "--", args.suite], check=True)
    evidence = (ROOT / args.evidence.split("::")[0]).resolve()
    if not evidence.is_relative_to(ROOT) or not evidence.is_file():
        parser.error("repository evidence path must exist")
    exe = runpy.run_path(str(HERE / "run-reviewed-suites.py"))["cargo_binary"](["test", "--no-run"])
    argv = ["node", "tests/reference/run-vitest-suite.mjs", "{suite}", args.module, args.exports,
            "--", "{rust_tests}", args.test, "--ignored", "--exact"]
    command = [v.format(suite=str(source), rust_tests=exe) for v in argv]
    result = json.loads(subprocess.check_output(command, cwd=ROOT, text=True))
    literal_cases = inventory["extract_cases"](source)
    literal_titles = {title for title, _ in literal_cases}
    title_counts = Counter(row["title"] for row in result["cases"])
    rows_by_title = {row["title"]: row for row in result["cases"]}
    generated = []
    for row in result["cases"]:
        if row["title"] not in literal_titles or title_counts[row["title"]] > 1:
            generated.append({"fullName": row["fullName"], "title": row["title"],
                              "status": "verified", "evidence": args.evidence,
                              "operations": row.get("operations", [])})
    cases = []
    for title, line in literal_cases:
        case = {"title": title, "line": line}
        if title_counts[title] == 1:
            operations = rows_by_title[title].get("operations", [])
            check = args.evidence
            if operations:
                check += f" ({', '.join(operations)})"
            case.update(status="verified", evidence=args.evidence, check=check,
                        operations=operations)
        else:
            case.update(status="blocked",
                        reason="No unique runtime title match. Review generated registrations.")
        cases.append(case)
    skips = [{"fullName": row["fullName"], "title": row["title"], "status": row["status"]}
             for row in result["cases"] if row["status"] != "passed"]
    statuses = Counter(case["status"] for case in cases)
    report = {"suite": args.suite, "pin": pin, "argv": argv, "cases": cases,
              "generated_cases": generated, "skips": skips,
              "summary": {"literal_cases": len(cases), "generated_cases": len(generated),
                          "skips": len(skips), "adapter_calls": result["adapter_calls"],
                          "statuses": dict(statuses)},
              "runner_milliseconds": result["milliseconds"],
              "seconds": round(time.monotonic() - start, 3)}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    verified = sum(case["status"] == "verified" for case in cases)
    print(f"{verified} verified literals, {len(cases) - verified} pending, "
          f"{len(generated)} generated registrations")


if __name__ == "__main__":
    main()
