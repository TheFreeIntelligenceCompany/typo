#!/usr/bin/env python3
"""Rerun coordinator-reviewed Pi suites in parallel against one shared Rust build."""
import argparse
import concurrent.futures
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
REPORTS = ROOT / "tests/reference/upstream-suites"


def cargo_binary(command):
    output = subprocess.check_output(
        ["cargo", *command, "--locked", "--bin", "pi-port", "--message-format=json"],
        cwd=ROOT, text=True,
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
    parser.add_argument("--pi", required=True, type=Path, help="official Pi executable")
    parser.add_argument("--output", required=True, type=Path, help="directory for logs and summary.json")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("suites", nargs="*", help="reviewed IDs (default: all)")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    start = time.monotonic()
    approved = (REPORTS / "reviewed.txt").read_text().splitlines()
    ids = args.suites or approved
    if set(ids) - set(approved) or len(ids) != len(set(ids)):
        parser.error("use distinct suite IDs present in reviewed.txt")
    reports = {label: json.loads((REPORTS / f"{label}.json").read_text()) for label in ids}
    upstream = args.upstream.resolve(strict=True)
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if any(r["pin"] != revision for r in reports.values()):
        parser.error("upstream revision differs from the reviewed pin")
    args.output.mkdir(exist_ok=True, parents=True)
    values = {"upstream": str(upstream), "pi": str(args.pi.resolve(strict=True)), "python": sys.executable}
    commands = [arg for r in reports.values() for arg in r["argv"]]
    for name, command in [("rust", ["build"]), ("rust_tests", ["test", "--no-run"])]:
        if "{" + name + "}" in commands:
            values[name] = cargo_binary(command)
    setup = time.monotonic() - start

    def run(label):
        report = reports[label]
        command = [part.format(**values, suite=str(upstream / report["suite"])) for part in report["argv"]]
        log = args.output / f"{label}.log"
        began = time.monotonic()
        with log.open("w") as output:
            try:
                result = subprocess.run(command, cwd=ROOT, stdout=output, stderr=subprocess.STDOUT)
                code = result.returncode
            except OSError as error:
                print(error, file=output)
                code = 1
        count = sum(c["status"] == "verified" for c in report["cases"]) if code == 0 else 0
        return {"id": label, "suite": report["suite"], "exit": code, "verified_literals": count,
                "seconds": round(time.monotonic() - began, 3), "log": log.name}

    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(run, ids))
    summary = {"pi_revision": revision, "rust_revision": subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(), "setup_seconds": round(setup, 3),
        "wall_seconds": round(time.monotonic() - start, 3), "suites": results,
        "verified_literals": sum(r["verified_literals"] for r in results)}
    body = json.dumps(summary, indent=2) + "\n"
    report_path = args.output / "summary.json"
    temporary = report_path.with_suffix(f".{os.getpid()}.tmp")
    temporary.write_text(body)
    temporary.replace(report_path)
    print(body, end="")
    return int(any(r["exit"] for r in results))


if __name__ == "__main__":
    sys.exit(main())
