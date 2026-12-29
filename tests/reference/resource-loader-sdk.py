#!/usr/bin/env python3
"""Differential run of the pinned Pi 1.0.0 resource-loader suite against both
public extension SDKs.

Usage: python3 tests/reference/resource-loader-sdk.py <official-pi> <rust-pi>

The pinned upstream test file is read read-only. Only its import block is
rewritten to point at the public `@earendil-works/pi-coding-agent` export and a
small in-fixture vitest harness. Both binaries run the same 50 cases in RPC
mode as an extension command and write a JSON report.
"""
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

PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]
HERE = Path(__file__).resolve().parent
FIXTURE_FILES = HERE / "resource-loader-sdk"
PINNED = Path(os.environ.get("PI_V100_SOURCE", "/tmp/pi-v100-tag-current"))
SUITE = PINNED / "packages/coding-agent/test/resource-loader.test.ts"

IMPORT_BLOCK = '''import { mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, beforeEach, describe, expect, it, vi } from "./harness.ts";
import {
\tExtensionRunner,
\tDefaultResourceLoader,
\tloadProjectContextFiles,
\tSettingsManager,
\tcreateSyntheticSourceInfo,
} from "@earendil-works/pi-coding-agent";
import type { Skill } from "@earendil-works/pi-coding-agent";
import { AuthStorage, SessionManager, createModelRegistry } from "./dummies.ts";

'''


def suite_source() -> str:
    text = SUITE.read_text()
    marker = 'describe("DefaultResourceLoader", () => {'
    index = text.index(marker)
    return IMPORT_BLOCK + text[index:]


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
    (work / "src/modes/interactive/theme").mkdir(parents=True, exist_ok=True)
    for name in ("harness.ts", "dummies.ts"):
        shutil.copy(FIXTURE_FILES / name, work / name)
    theme_source = PINNED / "packages/coding-agent/src/modes/interactive/theme/dark.json"
    shutil.copy(theme_source, work / "src/modes/interactive/theme/dark.json")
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
    root = Path(tempfile.mkdtemp(prefix="rlsdk-"))
    report_path = root / "report.json"
    work = stage(root)
    env = _inherited()
    env.update({
        "HOME": str(root / "home"),
        "TMPDIR": str(root / "tmp"),
        "PI_RL_REPORT": str(report_path),
        "PI_OFFLINE": "1",
        "NO_COLOR": "1",
        "NODE_NO_WARNINGS": "1",
    })
    args = [str(binary), "--mode", "rpc", "--no-session", "-e", str(root / "wrapper.ts")]
    proc = subprocess.Popen(
        args,
        cwd=str(work),
        env=env,
        text=True,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    assert proc.stdin is not None
    proc.stdin.write('{"type":"get_commands","id":"c1"}\n')
    proc.stdin.write('{"type":"prompt","id":"p1","message":"/rl-suite"}\n')
    proc.stdin.flush()
    deadline = time.time() + 240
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
    stdout = proc.stdout.read() if proc.stdout else ""
    stderr = proc.stderr.read() if proc.stderr else ""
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
            "hasCommand": "rl-suite" in stdout,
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


def main() -> int:
    results = {"pi": scenario(Path(PI)), "rust": scenario(Path(RUST))}
    failed = False
    for label in ("pi", "rust"):
        tests = results[label]["report"].get("tests", [])
        passed = sum(1 for test in tests if test.get("status") == "passed")
        print(f"{label}: {passed}/{len(tests)} passed")
        if len(tests) != 50 or passed != 50:
            failed = True
            for test in tests:
                if test.get("status") != "passed":
                    print(f"FAIL {label} {test['name']}")
                    print(test.get("error", "")[:3000])
        if results[label]["report"].get("fatal"):
            failed = True
            print(f"FATAL {label}: {results[label]['report']['fatal'][:4000]}")
    pi_tests = {test["name"]: test for test in results["pi"]["report"].get("tests", [])}
    rust_tests = {test["name"]: test for test in results["rust"]["report"].get("tests", [])}
    if set(pi_tests) != set(rust_tests):
        failed = True
        print("DIFF test names")
        for name in sorted(set(pi_tests) - set(rust_tests)):
            print(f"  only official: {name}")
        for name in sorted(set(rust_tests) - set(pi_tests)):
            print(f"  only Rust: {name}")
    for name in sorted(set(pi_tests) | set(rust_tests)):
        pi_test = pi_tests.get(name)
        rust_test = rust_tests.get(name)
        if pi_test is None or rust_test is None or pi_test.get("status") != rust_test.get("status"):
            failed = True
            print(f"DIFF {name}")
            print("  PI  :", pi_test.get("status") if pi_test else "missing", (pi_test or {}).get("error", "")[:2000])
            print("  RUST:", rust_test.get("status") if rust_test else "missing", (rust_test or {}).get("error", "")[:2000])
    summary = {
        label: {
            "total": len(results[label]["report"].get("tests", [])),
            "passed": sum(1 for test in results[label]["report"].get("tests", [])
                          if test.get("status") == "passed"),
            "tests": [
                {"name": test["name"], "status": test.get("status")}
                for test in results[label]["report"].get("tests", [])
            ],
            "provenance": results[label]["report"].get("provenance"),
            "fatal": results[label]["report"].get("fatal"),
        }
        for label in ("pi", "rust")
    }
    summary_path = os.environ.get("PI_RL_SDK_REPORT")
    if summary_path:
        Path(summary_path).write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    for label in ("pi", "rust"):
        print(f"{label} rpc:", json.dumps(results[label]["rpc"], sort_keys=True)[:2000])
    print("RESULT:", "FAIL" if failed else "PASS", json.dumps({
        label: {
            "passed": sum(1 for test in results[label]["report"].get("tests", []) if test.get("status") == "passed"),
            "total": len(results[label]["report"].get("tests", [])),
        }
        for label in ("pi", "rust")
    }, sort_keys=True))
    if failed:
        for label in ("pi", "rust"):
            if results[label]["report"] != results[{"pi": "rust", "rust": "pi"}[label]]["report"]:
                print(f"keeping {label} fixture at {results[label]['_root']}")
                break
    else:
        for label in ("pi", "rust"):
            shutil.rmtree(results[label]["_root"], ignore_errors=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
