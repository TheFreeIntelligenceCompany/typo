#!/usr/bin/env python3
"""Run the pinned assistant-message-frame cases through the public extension SDK.

The extension in ``tests/fixtures/assistant-message-frames-public-extension.ts``
is a transcription of all 20 cases in
``packages/ai/test/assistant-message-frame.test.ts`` at the pinned Pi 1.0.0
revision. It imports only the public ``@earendil-works/pi-ai`` surface. The
only adapted case is the OpenAI Responses round-trip: upstream imports the
internal ``processResponsesStream`` generator, while the public API exposes the
same parser through ``openAIResponsesApi().streamSimple``; the extension feeds
that provider a fake loopback SSE response and intercepts ``stream.push``.

One extra, non-upstream case streams 20,000 text deltas through the public
encoder and reducer. It asserts bounded in-process work: only new delta
characters are emitted, no subprocess is spawned, encode/reduce time stays
inside a fixed budget and the stream retains no growing event history. Its
titles and verdicts are reported separately so the upstream case list stays
exact.

Each binary runs once in a fresh profile, agent directory and working
directory. ``--audit`` checks the case titles and thrown-message assertions
against the pinned upstream source and checks that the public facade is the
vendored pure helper rather than a hidden process bridge.

Usage:
    python3 tests/reference/assistant-message-frames-public-suite.py \
        --pi /tmp/pi-v100-darwin-reference/pi/pi \
        --rust /Users/dennison/develop/pi-morph-queue-AUo9Ig/target/debug/pi-port \
        --upstream /tmp/pi-v100-tag-current \
        --report-json tests/reference/upstream-suites/S1447781930.json
"""
from __future__ import annotations

import argparse
import hashlib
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

HERE = Path(__file__).resolve()
REPO = HERE.parents[2]
EXTENSION = REPO / "tests/fixtures/assistant-message-frames-public-extension.ts"
UPSTREAM_SUITE = "packages/ai/test/assistant-message-frame.test.ts"
REPLAY = ["{python}", "tests/reference/assistant-message-frames-public-suite.py",
          "--upstream", "{upstream}", "--pi", "{pi}", "--rust", "{rust}", "--audit"]
VENDORED_HELPER = REPO / "vendor/pi-ai/assistant-message-frame.mjs"
MODULE_MANIFEST = REPO / "src/extensions/modules.json"
EXTENSION_HOST = REPO / "src/extensions/host.cjs"
PINNED_FRAME_SHA256 = "e3db9eb5fb4a56f6c45b43ff6a5ef87347c8c19f28b0cbdf389b1ddf1928a6e9"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"

TITLES = [
    "uses authoritative text end content and signature",
    "preserves provider thinking level from the stream start",
    "preserves initial and final thinking metadata, including redaction",
    "parses unfinished tool JSON once and uses authoritative completed arguments",
    "round-trips OpenAI Responses content supplied only by authoritative end events",
    "reconciles queued text events against one advanced live partial without duplicate content",
    "trims only the covered prefix when a start snapshot lands inside a delta",
    "checkpoints queued tool JSON without replaying covered deltas",
    "resumes legacy grammar tool JSON from initial arguments",
    "streams tool JSON compactly from an empty argument start",
    "accepts a pre-generation error but rejects success or updates before start",
    "treats end signature metadata, including absence, as authoritative",
    "stores authoritative final arguments in toolcall_end frames",
    "whitelists public block fields from provider-shaped partials",
    "supports interleaved streams by contentIndex",
    "snapshots mutable event data and keeps reduction pure",
    "omits terminal events because settlement is separate",
    "returns undefined when there is no start frame",
    "rejects frames before start, wrong block kinds, duplicate ends, and index gaps",
    "rejects conversion events whose contentIndex points to the wrong block kind",
]
COST_TITLES = ["encodes and reduces a many-delta stream with bounded incremental work"]


def parse_upstream(path: Path):
    source = path.read_text()
    matches = list(re.finditer(r'^[ \t]*it\("([^"]+)",\s*(?:async\s*)?\(\)\s*=>\s*\{', source, re.MULTILINE))
    titles = [match.group(1) for match in matches]
    lines = [source.count("\n", 0, match.start()) + 1 for match in matches]
    throws = re.findall(r'\.toThrow\(\s*"([^"]+)"\s*\)', source)
    return {"titles": titles, "lines": lines, "throws": throws, "sha1": hashlib.sha1(path.read_bytes()).hexdigest()}


def audit_facade(report):
    """The public facade must be the vendored pure helper, not a process bridge."""
    if not VENDORED_HELPER.exists():
        report["ok"] = False
        report["errors"].append(f"missing vendored frame helper {VENDORED_HELPER}")
        return
    helper = VENDORED_HELPER.read_text()
    report["helper"] = str(VENDORED_HELPER.relative_to(REPO))
    report["helper_sha256"] = hashlib.sha256(VENDORED_HELPER.read_bytes()).hexdigest()
    for token in ("earendil-works/pi v1.0.0", "MIT", PINNED_FRAME_SHA256, "promplate/partial-json"):
        if token not in helper:
            report["ok"] = False
            report["errors"].append(f"vendored frame helper is missing attribution token: {token}")
    for token in ("node:child_process", "execFileSync", "spawnSync", "PI_PORT_EXECUTABLE", "internal-assistant-message-frames"):
        if token in helper:
            report["ok"] = False
            report["errors"].append(f"vendored frame helper still references {token}")

    if not EXTENSION_HOST.exists():
        report["ok"] = False
        report["errors"].append(f"missing extension host {EXTENSION_HOST}")
    else:
        host = EXTENSION_HOST.read_text()
        for token in ("__PI_ASSISTANT_MESSAGE_FRAMES__", "AssistantMessageFrameEncoder", "reduceAssistantMessageFrames"):
            if token not in host:
                report["ok"] = False
                report["errors"].append(f"extension host does not expose {token}")
        for token in ("execFileSync", "PI_PORT_EXECUTABLE", "internal-assistant-message-frames"):
            if token in host:
                report["ok"] = False
                report["errors"].append(f"extension host still references {token}")

    if not MODULE_MANIFEST.exists():
        report["ok"] = False
        report["errors"].append(f"missing shared module manifest {MODULE_MANIFEST}")
    else:
        try:
            manifest = json.loads(MODULE_MANIFEST.read_text())
        except json.JSONDecodeError as error:
            report["ok"] = False
            report["errors"].append(f"invalid module manifest: {error}")
            return
        entries = manifest if isinstance(manifest, list) else [{"name": name, "files": files} for name, files in manifest.items()]
        frames = next((entry for entry in entries if entry.get("name") == "assistantMessageFrames"), None)
        report["manifest_entry"] = frames
        if frames is None:
            report["ok"] = False
            report["errors"].append("shared module manifest has no assistantMessageFrames entry")
        elif "vendor/pi-ai/assistant-message-frame.mjs" not in frames.get("files", []):
            report["ok"] = False
            report["errors"].append("assistantMessageFrames entry does not pack the vendored helper")


def audit(upstream: Path):
    report = {"ok": True, "errors": []}
    path = upstream / UPSTREAM_SUITE
    if not path.exists():
        report["ok"] = False
        report["errors"].append(f"missing upstream suite {path}")
        return report, None
    parsed = parse_upstream(path)
    report["upstream"] = str(path)
    report["sha1"] = parsed["sha1"]
    report["titles"] = len(parsed["titles"])
    report["lines"] = parsed["lines"]
    if parsed["titles"] != TITLES:
        report["ok"] = False
        report["errors"].append("case titles or ordering differ from the pinned upstream suite")
    extension = EXTENSION.read_text()
    for title in TITLES + COST_TITLES:
        if f'it("{title}"' not in extension and f'itCost("{title}"' not in extension:
            report["ok"] = False
            report["errors"].append(f"extension is missing title: {title}")
    for message in parsed["throws"]:
        if message not in extension:
            report["ok"] = False
            report["errors"].append(f"extension is missing thrown-message assertion: {message}")
    report["throws"] = len(parsed["throws"])
    audit_facade(report)
    return report, parsed


def clean_environment(tmp: Path):
    env = _inherited()
    for key in list(env):
        if key.startswith("PI_") or key.startswith("ANTHROPIC_") or key.startswith("OPENAI_"):
            env.pop(key)
    for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"):
        env.pop(key, None)
    home = tmp / "home"
    agent = tmp / "agent"
    work = tmp / "work"
    for path in (home, agent, work):
        path.mkdir(parents=True, exist_ok=True)
    env.update(
        {
            "HOME": str(home),
            "USERPROFILE": str(home),
            "PI_CODING_AGENT_DIR": str(agent),
            "PI_OFFLINE": "1",
            "TMPDIR": str(tmp),
            "AMF_REPORT": str(tmp / "report.json"),
            "NO_COLOR": "1",
        }
    )
    return env, work


def run_binary(binary: Path, tmp: Path, timeout: int):
    env, work = clean_environment(tmp)
    argv = [
        str(binary),
        "--mode",
        "rpc",
        "--offline",
        "--no-session",
        "--no-tools",
        "--no-context-files",
        "--no-extensions",
        "--no-skills",
        "--no-themes",
        "--model",
        "anthropic/claude-sonnet-4",
        "-e",
        str(EXTENSION),
    ]
    started = time.time()
    try:
        proc = subprocess.run(
            argv,
            cwd=work,
            env=env,
            input="",
            capture_output=True,
            text=True,
            timeout=timeout,
        )
        exit_code = proc.returncode
        stdout, stderr = proc.stdout, proc.stderr
        timed_out = False
    except subprocess.TimeoutExpired as error:
        exit_code = None
        stdout = error.stdout or ""
        stderr = error.stderr or ""
        timed_out = True
    elapsed = time.time() - started
    report_path = tmp / "report.json"
    report = None
    if report_path.exists():
        try:
            report = json.loads(report_path.read_text())
        except json.JSONDecodeError as error:
            report = {"error": f"invalid report JSON: {error}"}
    return {
        "binary": str(binary),
        "command": argv,
        "cwd": str(work),
        "exit": exit_code,
        "timed_out": timed_out,
        "seconds": round(elapsed, 3),
        "report": report,
        "stdout": stdout[-4000:],
        "stderr": stderr[-8000:],
    }


def reported_cases(run):
    if run["report"] and isinstance(run["report"].get("cases"), list):
        return {case.get("title"): case for case in run["report"]["cases"]}
    return {}


def case_rows(run, parsed):
    by_title = reported_cases(run)
    rows = []
    for index, title in enumerate(TITLES):
        case = by_title.get(title)
        if case is None:
            case = {"title": title, "status": "missing", "error": "extension did not report this case"}
        rows.append(
            {
                "line": parsed["lines"][index] if parsed and index < len(parsed["lines"]) else None,
                "title": title,
                **case,
            }
        )
    return rows


def cost_rows(runs):
    rows = []
    for title in COST_TITLES:
        row = {"title": title}
        statuses = []
        for tag, run in runs.items():
            case = reported_cases(run).get(title)
            if case is None:
                case = {"status": "missing", "error": "extension did not report this case"}
            row[tag] = {key: case.get(key) for key in ("status", "error", "stack", "ms") if key in case}
            statuses.append(case.get("status"))
        if statuses and all(status == "pass" for status in statuses):
            row["verdict"] = "verified"
        elif len(statuses) == 2 and statuses[0] == statuses[1] == "fail":
            row["verdict"] = "failed-both"
        elif statuses:
            row["verdict"] = "divergent"
        else:
            row["verdict"] = "missing"
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pi", type=Path, help="official Pi 1.0.0 executable")
    parser.add_argument("--rust", type=Path, default=Path("target/debug/pi-port"), help="Rust pi-port executable")
    parser.add_argument("--upstream", type=Path, default=Path("/tmp/pi-v100-tag-current"))
    parser.add_argument("--report-json", type=Path)
    parser.add_argument("--detail-json", type=Path, help="optional full run detail, including absolute paths and timings")
    parser.add_argument("--official-only", action="store_true")
    parser.add_argument("--rust-only", action="store_true")
    parser.add_argument("--audit", action="store_true")
    parser.add_argument("--timeout", type=int, default=300)
    args = parser.parse_args()

    audit_report, parsed = audit(args.upstream)
    if args.audit and not audit_report["ok"]:
        for error in audit_report["errors"]:
            print(f"AUDIT ERROR: {error}", file=sys.stderr)
        return 2

    if args.audit:
        package = args.upstream / "packages/ai"
        with tempfile.TemporaryDirectory(prefix="pi-frame-vitest-") as tmp:
            output = Path(tmp) / "results.json"
            subprocess.run(
                ["node", args.upstream / "node_modules/vitest/vitest.mjs", "run",
                 "test/assistant-message-frame.test.ts", "--reporter=json", f"--outputFile={output}"],
                cwd=package, check=True,
            )
            [suite] = json.loads(output.read_text())["testResults"]
            results = suite["assertionResults"]
            if ([case["title"] for case in results] != TITLES
                    or any(case["status"] != "passed" for case in results)):
                raise ValueError("Original frame test results differ from the pinned cases")

    runs = {}
    selected = []
    if not args.rust_only:
        if not args.pi:
            parser.error("--pi is required unless --rust-only is used")
        selected.append(("official", args.pi.resolve()))
    if not args.official_only:
        selected.append(("rust", args.rust.resolve()))

    for tag, binary in selected:
        tmp = Path(tempfile.mkdtemp(prefix=f"pi-amf-{tag}-"))
        try:
            if not binary.exists():
                runs[tag] = {
                    "binary": str(binary),
                    "command": [],
                    "exit": None,
                    "timed_out": False,
                    "seconds": 0,
                    "report": None,
                    "stdout": "",
                    "stderr": f"binary does not exist: {binary}",
                }
                continue
            runs[tag] = run_binary(binary, tmp, args.timeout)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    official_rows = case_rows(runs["official"], parsed) if "official" in runs else None
    rust_rows = case_rows(runs["rust"], parsed) if "rust" in runs else None
    rows = []
    for index, title in enumerate(TITLES):
        row = {
            "line": parsed["lines"][index] if parsed and index < len(parsed["lines"]) else None,
            "title": title,
        }
        statuses = []
        for tag, source in (("official", official_rows), ("rust", rust_rows)):
            if source is None:
                continue
            case = source[index]
            row[tag] = {key: case.get(key) for key in ("status", "error", "stack", "ms") if key in case}
            statuses.append(case.get("status"))
        if statuses and all(status == "pass" for status in statuses):
            row["verdict"] = "verified"
        elif len(statuses) == 2 and statuses[0] == statuses[1] == "fail":
            row["verdict"] = "failed-both"
        elif statuses:
            row["verdict"] = "divergent"
        else:
            row["verdict"] = "missing"
        rows.append(row)

    cost = cost_rows(runs)
    metrics = {tag: (run.get("report") or {}).get("metrics") for tag, run in runs.items()}

    summary = {}
    for row in rows:
        summary[row["verdict"]] = summary.get(row["verdict"], 0) + 1

    body = {
        "suite": UPSTREAM_SUITE,
        "upstream": str(args.upstream / UPSTREAM_SUITE),
        "upstream_sha1": parsed["sha1"] if parsed else None,
        "extension": str(EXTENSION.relative_to(REPO)),
        "extension_sha256": hashlib.sha256(EXTENSION.read_bytes()).hexdigest(),
        "audit": audit_report,
        "runs": runs,
        "cases": rows,
        "cost": cost,
        "metrics": metrics,
        "summary": summary,
    }
    evidence = {
        "suite": UPSTREAM_SUITE,
        "pin": PIN,
        "argv": REPLAY,
        "command": (
            "{python} tests/reference/assistant-message-frames-public-suite.py "
            "--upstream {upstream} --pi {pi} --rust {rust} --audit"
        ),
        "upstream_sha1": parsed["sha1"] if parsed else None,
        "extension": str(EXTENSION.relative_to(REPO)),
        "extension_sha256": hashlib.sha256(EXTENSION.read_bytes()).hexdigest(),
        "audit": {key: value for key, value in audit_report.items() if key != "upstream"},
        "cases": [
            {
                "line": row["line"],
                "title": row["title"],
                "status": row["verdict"],
                "official": row.get("official", {}).get("ms"),
                "rust": row.get("rust", {}).get("ms"),
                "evidence": "tests/reference/assistant-message-frames-public-suite.py::main",
            }
            for row in rows
        ],
        "cost": [
            {
                "title": row["title"],
                "status": row["verdict"],
                "official": row.get("official", {}).get("ms"),
                "rust": row.get("rust", {}).get("ms"),
                "metrics": metrics,
                "evidence": "tests/reference/assistant-message-frames-public-suite.py::main",
            }
            for row in cost
        ],
        "summary": summary,
    }
    if args.report_json:
        args.report_json.parent.mkdir(parents=True, exist_ok=True)
        args.report_json.write_text(json.dumps(evidence, indent=2) + "\n")
    if args.detail_json:
        args.detail_json.parent.mkdir(parents=True, exist_ok=True)
        args.detail_json.write_text(json.dumps(body, indent=2) + "\n")

    if audit_report["ok"]:
        print(
            f"audit: {audit_report['titles']} titles, "
            f"{audit_report['throws']} toThrow assertions match {audit_report.get('upstream')}"
        )
        print(
            f"audit: vendored helper {audit_report.get('helper')} "
            f"sha256={audit_report.get('helper_sha256')} in module manifest"
        )
    else:
        for error in audit_report["errors"]:
            print(f"AUDIT ERROR: {error}", file=sys.stderr)
    for tag, run in runs.items():
        report = run.get("report") or {}
        summary_for_run = report.get("summary") or {}
        print(
            f"{tag:8} exit={run['exit']} timeout={run['timed_out']} "
            f"seconds={run['seconds']} cases={summary_for_run.get('passed', 0)}/"
            f"{summary_for_run.get('total', 0)}"
        )
    for row in rows:
        official = row.get("official", {}).get("status", "-")
        rust = row.get("rust", {}).get("status", "-")
        print(f"{row['verdict'].upper():14} {str(row['line']):>4}  official={official:7} rust={rust:7}  {row['title']}")
        for tag in ("official", "rust"):
            if row.get(tag, {}).get("error"):
                print(f"    {tag}: {row[tag]['error']}")
    for row in cost:
        official = row.get("official", {}).get("status", "-")
        rust = row.get("rust", {}).get("status", "-")
        print(f"{row['verdict'].upper():14} cost  official={official:7} rust={rust:7}  {row['title']}")
        for tag in ("official", "rust"):
            if row.get(tag, {}).get("error"):
                print(f"    {tag}: {row[tag]['error']}")
    for tag, values in metrics.items():
        if values:
            print(
                f"{tag:8} bounded-work: deltas={values.get('deltas')} frames={values.get('frames')} "
                f"characters={values.get('characters')} emitted={values.get('emittedCharacters')} "
                f"encodeMs={values.get('encodeMs')} reduceMs={values.get('reduceMs')} "
                f"heapDeltaBytes={values.get('heapDeltaBytes')} subprocessCalls={values.get('subprocessCalls')}"
            )
    print(f"summary: {summary}")
    if args.report_json:
        print(f"report: {args.report_json}")
    if args.detail_json:
        print(f"detail: {args.detail_json}")
    return 0 if all(row["verdict"] == "verified" for row in rows + cost) and audit_report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
