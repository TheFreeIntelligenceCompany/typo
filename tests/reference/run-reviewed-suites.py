#!/usr/bin/env python3
"""Rerun coordinator-reviewed Pi suites in parallel against one shared Rust build.

A report may declare the host platform its evidence needs (for example a real X11
display). Such a suite is skipped with exit 0 and zero counted literals on any
other host instead of being run without its evidence.
"""
import argparse
import concurrent.futures
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]


def cargo_binary(command, repo=ROOT):
    output = subprocess.check_output(
        ["cargo", *command, "--locked", "--bin", "pi-port", "--message-format=json"],
        cwd=repo, text=True,
    )
    for line in output.splitlines():
        item = json.loads(line)
        if (item["reason"] == "compiler-artifact" and item.get("executable")
                and item["target"]["name"] == "pi-port" and item["target"]["kind"] == ["bin"]):
            return item["executable"]
    raise RuntimeError("Cargo did not emit the requested pi-port executable")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="built pinned Pi checkout")
    parser.add_argument("--repo", type=Path, default=ROOT, help="Rust checkout containing the reports")
    parser.add_argument("--pi", required=True, type=Path, help="official Pi executable")
    parser.add_argument("--output", required=True, type=Path, help="directory for logs and summary.json")
    parser.add_argument("--candidate", action="store_true", help="test explicitly named reports in the worker checkout before coordinator review")
    parser.add_argument("--live", action="store_true", help="also run the selected suites' credentialed comparisons")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("suites", nargs="*", help="reviewed IDs (default: all)")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    start = time.monotonic()
    repo = args.repo.resolve(strict=True)
    def rust_revision():
        return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()

    initial_revision = rust_revision()
    report_dir = repo / "tests/reference/upstream-suites"
    approved = [] if args.candidate else (report_dir / "reviewed.txt").read_text().splitlines()
    ids = args.suites or approved
    if args.candidate and not args.suites:
        parser.error("--candidate requires one or more explicit suite IDs")
    if any(not re.fullmatch(r"[A-Za-z0-9_-]+", label) for label in ids) or len(ids) != len(set(ids)):
        parser.error("invalid or duplicate suite ID")
    if not args.candidate and set(ids) - set(approved):
        parser.error("unreviewed suite ID: use --candidate in the worker checkout")
    count_key = "candidate_literals" if args.candidate else "verified_literals"
    reports = {label: json.loads((report_dir / f"{label}.json").read_text()) for label in ids}

    def platform_mismatch(report):
        # A report may declare the host platform its evidence needs (for example a
        # real X11 display). Counting it anywhere else would fabricate evidence, so
        # the suite is skipped here and contributes zero literals.
        required = report.get("platform")
        return required if required and required != sys.platform else None

    upstream = args.upstream.resolve(strict=True)
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if any(r["pin"] != revision for r in reports.values()):
        parser.error("upstream revision differs from the reviewed pin")
    suite_paths = sorted({report["suite"] for report in reports.values()})
    subprocess.run(["git", "-C", upstream, "ls-files", "--error-unmatch", "--", *suite_paths],
                   stdout=subprocess.DEVNULL, check=True)
    if subprocess.run(["git", "-C", upstream, "diff", "--quiet", revision, "--", *suite_paths]).returncode:
        parser.error("upstream suite files differ from their pinned sources")
    args.output.mkdir(exist_ok=True, parents=True)
    values = {"upstream": str(upstream), "pi": str(args.pi.resolve(strict=True)), "python": sys.executable}
    commands = [arg for r in reports.values() if not platform_mismatch(r)
                for arg in (r["argv"] + (r.get("live_argv", []) if args.live else []))]
    for name, command in [("rust", ["build"]), ("rust_tests", ["test", "--no-run"])]:
        if "{" + name + "}" in commands:
            values[name] = cargo_binary(command, repo)
    setup = time.monotonic() - start

    def run(label):
        report = reports[label]
        required = platform_mismatch(report)
        if required:
            log = args.output / f"{label}.log"
            log.write_text(
                f"skipped: {report['suite']} requires {required}; this host is "
                f"{sys.platform}. Zero literals are counted for this suite here.\n"
            )
            return {"id": label, "suite": report["suite"], "exit": 0, count_key: 0,
                    "seconds": 0.0, "log": log.name, "skipped_platform": required}
        command = [part.format(**values, suite=str(upstream / report["suite"])) for part in report["argv"]]
        log = args.output / f"{label}.log"
        began = time.monotonic()
        with log.open("w") as output:
            try:
                result = subprocess.run(command, cwd=repo, stdout=output, stderr=subprocess.STDOUT)
                code = result.returncode
            except OSError as error:
                print(error, file=output)
                code = 1
        if report["argv"][0] == "{rust_tests}" and code == 0:
            passed = re.findall(r"^test result: ok\. (\d+) passed;", log.read_text(), flags=re.MULTILINE)
            expected = report.get("rust_test_count")
            if len(passed) != 1 or int(passed[0]) == 0 or (expected is not None and int(passed[0]) != expected):
                with log.open("a") as output:
                    print(f"Rust test filter yielded {passed} passing tests, expected {expected or 'at least one'}", file=output)
                code = 1
        if code == 0 and "tests/reference/run-node-suite.mjs" in report["argv"]:
            # Node can omit an entire conditional describe() without incrementing
            # its skipped-test counter. Require the recorded source cases as well.
            try:
                registrations = json.loads(log.read_text())["registrations"]
                seen = {(row["line"], row["title"]) for row in registrations}
                names = {row["fullName"] for row in registrations}
                missing = [row["title"] for row in report["cases"]
                           if row["status"] == "verified" and (row["line"], row["title"]) not in seen]
                missing.extend(row["fullName"] for row in report.get("generated_cases", [])
                               if row["status"] == "verified" and row["fullName"] not in names)
                if missing:
                    raise ValueError(f"Missing reviewed cases: {missing}")
            except (ValueError, KeyError, TypeError) as error:
                with log.open("a") as output:
                    print(f"Cannot confirm Node test registrations: {error}", file=output)
                code = 1
        if code == 0 and "tests/reference/run-vitest-suite.mjs" in report["argv"]:
            try:
                rows = json.loads(log.read_text())["cases"]
                for case in report["cases"]:
                    if case["status"] != "verified":
                        continue
                    matches = [row for row in rows if row["title"] == case["title"]]
                    if len(matches) != 1:
                        raise ValueError(f"Missing or ambiguous case: {case['title']}")
                    row = matches[0]
                    if (row["status"] != "passed" or not row["calls"] or
                            sorted(row["operations"]) != sorted(case["operations"])):
                        raise ValueError(f"Missing assertion or adapter operation: {case['title']}")
                names = {row["fullName"] for row in rows if row["status"] == "passed" and row["calls"]}
                if any(case["fullName"] not in names for case in report.get("generated_cases", [])
                       if case["status"] == "verified"):
                    raise ValueError("Missing generated registration")
            except (ValueError, KeyError, TypeError) as error:
                with log.open("a") as output:
                    print(f"Cannot confirm Vitest registrations: {error}", file=output)
                code = 1
        verified = [case for case in report["cases"] if case["status"] == "verified"]
        live_count = sum(case.get("requires_live") is True for case in verified)
        if live_count and not report.get("live_argv"):
            raise ValueError(f"{label}: live cases require a live comparison command")
        if args.live and report.get("live_argv") and code == 0:
            live = [part.format(**values, suite=str(upstream / report["suite"])) for part in report["live_argv"]]
            with log.open("a") as output:
                code = subprocess.run(live, cwd=repo, stdout=output, stderr=subprocess.STDOUT).returncode
        skipped = 0 if args.live else live_count
        count = len(verified) - skipped if code == 0 else 0
        result = {"id": label, "suite": report["suite"], "exit": code, count_key: count,
                  "seconds": round(time.monotonic() - began, 3), "log": log.name}
        if skipped:
            result["live_literals_skipped"] = skipped
        return result

    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(run, ids))
    final_revision = rust_revision()
    stable_revision = initial_revision == final_revision
    summary = {"pi_revision": revision, "rust_revision": initial_revision, "setup_seconds": round(setup, 3),
        "wall_seconds": round(time.monotonic() - start, 3), "suites": results,
        "review_state": "candidate" if args.candidate else "reviewed",
        count_key: sum(r[count_key] for r in results) if stable_revision else 0}
    if not stable_revision:
        summary["error"] = f"Rust checkout moved to {final_revision} during the run. Rerun on a stable revision."
    body = json.dumps(summary, indent=2) + "\n"
    report_path = args.output / "summary.json"
    temporary = report_path.with_suffix(f".{os.getpid()}.tmp")
    temporary.write_text(body)
    temporary.replace(report_path)
    print(body, end="")
    return int(not stable_revision or any(r["exit"] for r in results))


if __name__ == "__main__":
    sys.exit(main())
