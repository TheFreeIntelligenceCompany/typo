#!/usr/bin/env python3
"""Rerun completed suite assignments on their own commits and retain candidate results."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[1]
REPORTS = Path("tests/reference/upstream-suites")


def git(tree, *args):
    return subprocess.check_output(["git", "-C", tree, *args], text=True).strip()


def verify(queue, upstream, pi):
    manifest = {row["id"]: row["suite"] for row in (
        json.loads(line) for line in (queue / "upstream-suites.jsonl").read_text().splitlines())}
    approved = set((REPO / REPORTS / "reviewed.txt").read_text().splitlines())
    for marker in sorted(queue.glob("*.exit")):
        label = marker.stem
        if label not in manifest or label in approved or not re.fullmatch(r"[A-Za-z0-9_-]+", label):
            continue
        tree = queue / label
        if not (tree / ".git").exists():
            continue
        revision = git(tree, "rev-parse", "HEAD")
        output = queue / "verification" / label / revision
        receipt = output / "result.json"
        if receipt.exists():
            previous = json.loads(receipt.read_text())
            if previous["state"] != "uncommitted worker changes" or git(tree, "status", "--porcelain"):
                continue
        output.mkdir(parents=True, exist_ok=True)
        report = tree / REPORTS / f"{label}.json"
        result = {"id": label, "commit": revision, "suite": manifest[label]}
        if git(tree, "status", "--porcelain"):
            result["state"] = "uncommitted worker changes"
        elif not report.exists():
            result["state"] = "missing case report"
        else:
            try:
                data = json.loads(report.read_text())
                if data.get("suite") != manifest[label] or not data.get("argv"):
                    raise ValueError("case report must contain the assigned suite and its replay command")
                home = output / "home"
                home.mkdir(exist_ok=True)
                env = {key: os.environ[key] for key in ("PATH", "TMPDIR", "LANG", "LC_ALL") if key in os.environ}
                env.update({"HOME": str(home), "CARGO_HOME": os.environ.get("CARGO_HOME", str(Path.home() / ".cargo")),
                       "RUSTUP_HOME": os.environ.get("RUSTUP_HOME", str(Path.home() / ".rustup")),
                       "CARGO_TARGET_DIR": str(queue / "verification-target"), "CARGO_BUILD_JOBS": "2",
                       "CARGO_INCREMENTAL": "0", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0"})
                # Preserve fixture isolation while making Pi's cached search binaries
                # available to upstream tests that locate them on PATH.
                pi_bin = Path(os.environ.get("PI_CODING_AGENT_DIR", Path.home() / ".pi/agent")) / "bin"
                if pi_bin.is_dir():
                    env["PATH"] = os.pathsep.join((env.get("PATH", os.defpath), str(pi_bin.resolve())))
                command = [sys.executable, str(REPO / "tests/reference/run-reviewed-suites.py"),
                           "--candidate", "--repo", str(tree), "--upstream", str(upstream),
                           "--pi", str(pi), "--output", str(output), label]
                with (output / "runner.log").open("w") as log:
                    code = subprocess.run(command, cwd=tree, env=env, stdout=log, stderr=subprocess.STDOUT).returncode
                result["state"] = "ready for review" if code == 0 else "comparison failed"
            except (ValueError, OSError) as error:
                result.update(state="invalid case report", error=str(error))
        tmp = receipt.with_suffix(".tmp")
        tmp.write_text(json.dumps(result, indent=2) + "\n")
        tmp.replace(receipt)
        print(label, revision[:10], result["state"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--queue", required=True, type=Path)
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--pi", required=True, type=Path)
    parser.add_argument("--once", action="store_true")
    args = parser.parse_args()
    with (args.queue / "suite-verify.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        while True:
            try:
                verify(args.queue.resolve(), args.upstream.resolve(), args.pi.resolve())
            except (OSError, subprocess.CalledProcessError) as error:
                if args.once:
                    raise
                print(error, file=sys.stderr, flush=True)
            if args.once:
                break
            time.sleep(30)
