#!/usr/bin/env python3
"""Replay the pinned Pi 1.0.0 stdin-buffer suite against the Rust buffer.

The original TypeScript test bodies and assertions run first (the oracle) with
`StdinBuffer` and `matchesKey` wrapped to record operations. The same recorded
operations are then replayed through `src/stdin_buffer.rs` and the production
escape decoder in one ignored Rust test. Each source case is compared step by
step; no case is marked verified unless the oracle passed and every recorded
step (including timer flushes) matched.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from itertools import zip_longest
from pathlib import Path

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/tui/test/stdin-buffer.test.ts"
LABEL = "S5031f6ece9"
REPORTS = Path("tests/reference/upstream-suites")
HARNESS = REPORTS / "stdin-buffer"
ADAPTER = "stdin_buffer_cases::upstream_suite_adapter"


def run(command, cwd, env=None):
    started = time.monotonic()
    result = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    return result, round(time.monotonic() - started, 3)


def extract_cases(source: Path):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from reconcile_upstream_cases import extract_cases as extract

    return extract(source)


def parse_tap(output: str):
    counts = {}
    for key, label in (("tests", "tests"), ("pass", "pass"), ("fail", "fail"), ("skipped", "skipped")):
        match = re.search(rf"^# {label} (\d+)$", output, re.MULTILINE)
        counts[key] = int(match.group(1)) if match else 0
    failed = set(re.findall(r"^not ok \d+ - (.*)$", output, re.MULTILINE))
    skipped = set(re.findall(r"^ok \d+ - (.*) # SKIP.*$", output, re.MULTILINE))
    return counts, failed, skipped


def to_micros(value: float) -> int:
    return int(round(value * 1000))


def encode_trace(trace: dict):
    by_case = {}
    for entry in trace["log"]:
        by_case.setdefault(entry["case"], []).append(entry)

    inputs = []
    expected = {}
    for task in trace["tasks"]:
        entries = by_case.get(task["index"], [])
        start = task["startedAt"]
        steps = []
        ops = []
        logical = 0
        for position, entry in enumerate(entries):
            op = entry["op"]
            if op == "event":
                steps.append({"op": "event", "kind": entry["kind"], "data": entry["data"]})
                continue
            if op == "wait-start":
                continue
            if op == "wait-end":
                logical += to_micros(entry["ms"])
                ops.append({"at": logical, "op": "wait"})
                continue
            at = logical
            if op == "construct":
                options = entry.get("options", {})
                steps.append({"op": "construct", "options": options})
                ops.append({"at": at, "op": "construct", "options": options})
            elif op == "process":
                arg = entry["args"][0]
                if isinstance(arg, str):
                    steps.append({"op": "process", "args": [arg]})
                    ops.append({"at": at, "op": "process", "text": arg})
                else:
                    steps.append({"op": "process", "args": [arg]})
                    ops.append({"at": at, "op": "process", "data_b64": arg["buffer"]})
            elif op == "getBuffer":
                steps.append({"op": "getBuffer", "result": entry["result"]})
                ops.append({"at": at, "op": "getBuffer"})
            elif op == "flush":
                steps.append({"op": "flush", "result": entry["result"]})
                # A timer flush is followed by the data event it emits; the
                # Rust adapter recreates it from the pending deadline. A direct
                # buffer.flush() call is followed by whatever the test does next.
                next_op = entries[position + 1]["op"] if position + 1 < len(entries) else None
                if next_op != "event":
                    ops.append({"at": at, "op": "flush"})
            elif op in ("clear", "destroy"):
                steps.append({"op": op})
                ops.append({"at": at, "op": op})
            elif op == "matchesKey":
                data, key = entry["args"]
                steps.append(
                    {"op": "matchesKey", "args": [data, key], "result": entry["result"]}
                )
                ops.append(
                    {
                        "at": at,
                        "op": "matchesKey",
                        "data_b64": base64.b64encode(data.encode()).decode(),
                        "key": key,
                        "args": [data, key],
                    }
                )
            else:
                raise ValueError(f"unknown trace operation {op!r}")
        expected[task["index"]] = steps
        inputs.append(
            {
                "index": task["index"],
                "title": task["title"],
                "ops": ops,
                "end": logical,
            }
        )
    return inputs, expected


def describe_difference(expected, actual):
    for index, (left, right) in enumerate(zip_longest(expected, actual)):
        if left != right:
            return f"step {index}: upstream={json.dumps(left, ensure_ascii=False)} rust={json.dumps(right, ensure_ascii=False)}"
    return "step lists differ"


def write_report(path: Path, report: dict):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(f".{os.getpid()}.tmp")
    temporary.write_text(json.dumps(report, indent=2) + "\n")
    temporary.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="built pinned checkout")
    parser.add_argument("--repo", type=Path, default=Path("."), help="Rust checkout")
    parser.add_argument("--pi", type=Path, help="official Pi executable (recorded, not run)")
    parser.add_argument("--rust-tests", required=True, type=Path, help="compiled pi-port test binary")
    parser.add_argument("--rust-bin", type=Path, help="pi-port executable for the paired PTY cases")
    parser.add_argument(
        "--pty",
        action="store_true",
        help="also run the paired real-PTY reassembly cases (needs --rust-bin and PTY support)",
    )
    parser.add_argument(
        "--regressions",
        action="store_true",
        help="also run the existing terminal-signals and editor-parity PTY regressions",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=Path("target") / "upstream-suites" / f"{LABEL}.json",
        help="report destination; defaults outside the checked-in tree",
    )
    args = parser.parse_args()
    if args.pty and not args.rust_bin:
        parser.error("--pty requires --rust-bin")
    if args.regressions and not (args.rust_bin and args.pi):
        parser.error("--regressions requires --rust-bin and --pi")

    started = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    repo = args.repo.resolve(strict=True)
    source = upstream / SUITE
    if not source.is_file():
        parser.error(f"missing upstream suite {source}")

    revision = subprocess.check_output(
        ["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True
    ).strip()
    if revision != PIN:
        parser.error(f"upstream is {revision}, expected {PIN}")

    oracle_command = [
        "node",
        "--test",
        "--test-reporter=tap",
        SUITE,
    ]
    oracle, oracle_seconds = run(oracle_command, upstream)
    counts, failed, skipped = parse_tap(oracle.stdout)
    if oracle.returncode != 0 or counts["tests"] == 0:
        print(oracle.stdout)
        raise SystemExit("upstream oracle failed")
    if counts["fail"] or failed:
        print(oracle.stdout)
        raise SystemExit("upstream oracle reported failing cases")

    cases_meta = extract_cases(source)
    meta_by_title = {title: line for title, line in cases_meta}

    with tempfile.TemporaryDirectory(prefix="S5031f6ece9-stdin-") as temporary:
        root = Path(temporary)
        (root / "test").mkdir()
        (root / "src").mkdir()
        for name in ("record.mjs", "run.mjs"):
            shutil.copy2(HARNESS / name, root / name)
        for name in ("stdin-buffer.ts", "keys.ts"):
            shutil.copy2(HARNESS / name, root / "src" / name)
        body = source.read_text()
        body = body.replace('from "node:test"', 'from "../record.mjs"')
        wait_helper = (
            "\tasync function wait(ms: number): Promise<void> {\n"
            "\t\treturn new Promise((resolve) => setTimeout(resolve, ms));\n"
            "\t}"
        )
        if wait_helper not in body:
            raise SystemExit("could not locate the suite's wait helper")
        body = body.replace(
            wait_helper,
            "\tasync function wait(ms: number): Promise<void> {\n"
            "\t\treturn globalThis.__stdinWait(ms);\n"
            "\t}",
        )
        (root / "test" / "body.ts").write_text(body)

        trace_path = root / "trace.json"
        env = os.environ.copy()
        env["PI_UPSTREAM_STDIN_BUFFER"] = str(upstream / "packages/tui/src/stdin-buffer.ts")
        env["PI_UPSTREAM_KEYS"] = str(upstream / "packages/tui/src/keys.ts")
        recorded, record_seconds = run(["node", "run.mjs", str(trace_path)], root, env)
        if recorded.returncode != 0:
            print(recorded.stdout)
            raise SystemExit("recording replay failed")
        trace = json.loads(trace_path.read_text())

        inputs, expected = encode_trace(trace)
        input_path = root / "inputs.json"
        output_path = root / "outputs.json"
        input_path.write_text(json.dumps({"cases": inputs}))
        env = os.environ.copy()
        env["PI_UPSTREAM_INPUTS"] = str(input_path)
        env["PI_UPSTREAM_OUTPUTS"] = str(output_path)
        rust, rust_seconds = run(
            [str(args.rust_tests.resolve(strict=True)), ADAPTER, "--ignored", "--exact", "--nocapture"],
            repo,
            env,
        )
        if rust.returncode != 0 or not output_path.is_file():
            print(rust.stdout)
            raise SystemExit("Rust stdin-buffer adapter failed")
        actual = {
            case["index"]: case["steps"] for case in json.loads(output_path.read_text())["cases"]
        }

    case_indices = {task["index"] for task in trace["tasks"]}
    if set(expected) != case_indices or set(actual) != case_indices or len(trace["tasks"]) != len(cases_meta):
        raise SystemExit("Missing source registrations or replay traces")
    cases = []
    verified = divergent = blocked = ts_only = 0
    for task in trace["tasks"]:
        title = task["title"]
        line = meta_by_title.get(title)
        if line is None:
            raise SystemExit(f"no source line for case {title!r}")
        seconds = round((task["finishedAt"] - task["startedAt"]) / 1000, 6)
        status = "verified"
        reason = None
        if title in skipped or title in failed:
            status = "blocked"
            reason = "upstream case did not execute successfully"
            blocked += 1
        elif expected.get(task["index"]) != actual.get(task["index"]):
            status = "divergent"
            reason = describe_difference(
                expected.get(task["index"], []), actual.get(task["index"], [])
            )
            divergent += 1
        else:
            verified += 1
        case = {
            "line": line,
            "title": title,
            "status": status,
            "evidence": f"src/stdin_buffer_cases.rs::{ADAPTER}",
            "check": (
                "oracle suite passed; recorded operations, timer flushes and "
                "emitted events replayed through src/stdin_buffer.rs, the "
                "reassembler used by the production Terminal stdin reader "
                "(paired live-path cases are in supporting_cases)"
            ),
            "reachability": "production Terminal stdin reader (src/terminal.rs)",
            "seconds": seconds,
        }
        if reason:
            case["reason"] = reason
        cases.append(case)

    support_command = [
        "node",
        "--test",
        "--test-reporter=tap",
        "--test-name-pattern=resolveEscapeTimeoutMs",
        "packages/tui/test/terminal.test.ts",
    ]
    support_oracle, support_seconds = run(support_command, upstream)
    support_counts, support_failed, _ = parse_tap(support_oracle.stdout)
    rust_unit_command = [
        str(args.rust_tests.resolve(strict=True)),
        "stdin_buffer::tests::escape_timeout_matches_pi_environment_resolution",
        "--exact",
        "--nocapture",
    ]
    rust_unit, rust_unit_seconds = run(rust_unit_command, repo)
    unit_match = re.search(
        r"^test result: ok\. (\d+) passed; (\d+) failed", rust_unit.stdout, re.MULTILINE
    )
    rust_unit_counts = {
        "tests": int(unit_match.group(1)) if unit_match else 0,
        "pass": int(unit_match.group(1)) if unit_match else 0,
        "fail": int(unit_match.group(2)) if unit_match else 0,
    }
    supporting_cases = []
    timeout_cases = [
        (12, "uses PI_TUI_ESC_TIMEOUT when configured"),
        (17, "ignores invalid PI_TUI_ESC_TIMEOUT values"),
        (24, "defaults to 100ms over SSH"),
        (29, "defaults to 10ms otherwise"),
    ]
    for line, title in timeout_cases:
        executable = (
            support_oracle.returncode == 0
            and support_counts["pass"] >= 4
            and not support_failed
        )
        rust_ok = rust_unit.returncode == 0 and rust_unit_counts["pass"] == 1
        supporting_cases.append(
            {
                "suite": "packages/tui/test/terminal.test.ts",
                "line": line,
                "title": title,
                "status": "verified" if executable and rust_ok else "blocked",
                "evidence": (
                    "src/stdin_buffer.rs::tests::"
                    "escape_timeout_matches_pi_environment_resolution"
                ),
                "check": (
                    "upstream terminal.test.ts passed; Rust resolves the same "
                    "PI_TUI_ESC_TIMEOUT/SSH/default values and feeds them to the "
                    "production terminal reader"
                ),
            }
        )
    pty_block = {"ran": False}
    if args.pty and args.pi and os.name == "posix":
        pty_command = [
            sys.executable,
            "tests/reference/stdin-reassembly.py",
            str(args.pi.resolve(strict=True)),
            str(args.rust_bin.resolve(strict=True)),
        ]
        pty_result, pty_seconds = run(pty_command, repo)
        try:
            pty_data = json.loads(pty_result.stdout)
        except json.JSONDecodeError as error:
            raise RuntimeError(f"Paired PTY check did not produce a report: {pty_result.stdout[-1300:]}") from error
        else:
            pty_block = {
                "ran": True,
                "command": (
                    "python3 tests/reference/stdin-reassembly.py "
                    "<official-pi> <pi-port-binary>"
                ),
                "seconds": pty_seconds,
                "mismatches": pty_data["mismatches"],
                "exit": pty_result.returncode,
            }
            for case in pty_data["pi"]:
                matching = next(c for c in pty_data["rust"] if c["case"] == case["case"])
                ok = case["ok"] and matching["ok"] and (
                    case.get("captured") == matching.get("captured")
                    if "captured" in case
                    else case.get("exited") == matching.get("exited")
                )
                supporting_cases.append(
                    {
                        "suite": "tests/reference/stdin-reassembly.py",
                        "title": f"paired PTY: {case['case']}",
                        "status": "verified" if ok else "divergent",
                        "evidence": f"tests/reference/stdin-reassembly.py::{case['case']}",
                        "check": (
                            "official Pi and pi-port, launched in isolated PTYs, "
                            "agree on the captured input text or record the same "
                            "EOF exit; expected="
                            + json.dumps(case.get("expected", case.get("ok")))
                        ),
                    }
                )
    else:
        pty_block = {"ran": False, "reason": "run with --pty --rust-bin to record"}
    regression_block = {"ran": False}
    if args.regressions:
        regression_block = {"ran": True, "scripts": {}}
        for name in ("terminal-signals.py", "tui-editor-parity.py"):
            script = repo / "tests/reference" / name
            command = [
                sys.executable,
                str(script),
                str(args.pi.resolve(strict=True)),
                str(args.rust_bin.resolve(strict=True)),
            ]
            result, seconds = run(command, repo)
            regression_block["scripts"][name] = {
                "command": f"python3 tests/reference/{name} <official-pi> <pi-port-binary>",
                "seconds": seconds,
                "exit": result.returncode,
                "status": "pass" if result.returncode == 0 else "fail",
                "tail": result.stdout.splitlines()[-1] if result.stdout else "",
                "rendered_wrap_failed": "MISMATCH rendered-wrap" in result.stdout,
            }
    total_seconds = round(time.monotonic() - started, 3)
    report = {
        "suite": SUITE,
        "pin": PIN,
        "command": (
            "python3 tests/reference/upstream-suites/stdin-buffer-suite.py "
            "--upstream <built-pinned-checkout> --repo . --pi <official-pi> "
            "--rust-tests <pi-port-test-binary> "
            f"--output target/upstream-suites/{LABEL}.json"
        ),
        "seconds": total_seconds,
        "argv": [
            "{python}",
            "tests/reference/upstream-suites/stdin-buffer-suite.py",
            "--upstream",
            "{upstream}",
            "--repo",
            ".",
            "--pi",
            "{pi}",
            "--rust-tests",
            "{rust_tests}",
            "--rust-bin",
            "{rust}",
            "--pty",
            "--output",
            f"target/upstream-suites/{LABEL}.json",
        ],
        "oracle": {
            "command": " ".join(oracle_command),
            "seconds": oracle_seconds,
            "tests": counts["tests"],
            "pass": counts["pass"],
            "fail": counts["fail"],
            "skipped": counts["skipped"],
        },
        "recording_seconds": record_seconds,
        "rust_seconds": rust_seconds,
        "supporting_oracle": {
            "command": " ".join(support_command),
            "seconds": support_seconds,
            "tests": support_counts["tests"],
            "pass": support_counts["pass"],
            "fail": support_counts["fail"],
            "skipped": support_counts["skipped"],
        },
        "rust_unit": {
            "command": (
                "<pi-port-test-binary> "
                "stdin_buffer::tests::escape_timeout_matches_pi_environment_resolution "
                "--exact --nocapture"
            ),
            "seconds": rust_unit_seconds,
            "tests": rust_unit_counts["tests"],
            "pass": rust_unit_counts["pass"],
            "fail": rust_unit_counts["fail"],
        },
        "pty": pty_block,
        "regressions": regression_block,
        "supporting_cases": supporting_cases,
        "cases": cases,
        "generated_cases": [],
        "summary": {
            "total": len(cases),
            "verified": verified,
            "divergent": divergent,
            "blocked": blocked,
            "ts_only": ts_only,
        },
    }
    output = args.output if args.output.is_absolute() else repo / args.output
    write_report(output, report)
    print(json.dumps(report["summary"], indent=2))
    print(f"wrote {output}")
    if {(case["line"],case["title"]) for case in cases} != {(line,title) for title,line in cases_meta}:
        raise SystemExit("The replay did not cover the pinned suite")
    if any(row["status"] != "verified" for row in supporting_cases):
        return 1
    if pty_block["ran"] and pty_block.get("exit", 0) != 0:
        return 1
    if regression_block["ran"] and any(item["exit"] for item in regression_block["scripts"].values()):
        return 1
    return 0 if divergent == 0 and blocked == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
