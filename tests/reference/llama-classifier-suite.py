#!/usr/bin/env python3
"""Differentially run Pi 1.0.0's llama.cpp classifier through the public SDK.

The pinned TypeScript file supplies every original test body and assertion
verbatim. Only its imports, fake-fetch implementation, and fake model origin
are replaced. Both Pi binaries load the same generated extension and public
``@earendil-works/pi-ai/api/llama-cpp-classify`` module. Every fake server is a
fresh, isolated real loopback HTTP server; no live endpoint or credential is
used. Vitest's public ``expect`` implementation evaluates the assertions.

Use ``--audit`` to run the untouched upstream Vitest suite as an additional
oracle and to verify every original body occurs unchanged in the generated
public-extension suite. ``--write-report`` records only a fully green dual-host
run. Failures are reported per case; no cases are silently skipped.
"""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlunsplit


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

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SUITE = "packages/ai/test/llama-cpp-classify.test.ts"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
REPORT = HERE / "upstream-suites/DF106.json"
REPLAY = [
    "{python}", "tests/reference/llama-classifier-suite.py", "--upstream",
    "{upstream}", "--pi", "{pi}", "--rust", "{rust}", "--audit",
]
CASE_RE = re.compile(r'^[ \t]*it\("([^"]+)",\s*(?:async\s*)?\(\)\s*=>\s*\{', re.MULTILINE)
MODULE = "@earendil-works/pi-ai/api/llama-cpp-classify"


def upstream_parts(source: str) -> tuple[list[str], list[int], list[str]]:
    matches = list(CASE_RE.finditer(source))
    titles = [match.group(1) for match in matches]
    lines = [source.count("\n", 0, match.start()) + 1 for match in matches]
    bodies = []
    for match in matches:
        tail = source[match.end():]
        close = tail.find("\n\t});")
        if close < 0:
            raise ValueError(f"Unterminated upstream test body: {match.group(1)}")
        bodies.append(source[match.start():match.end() + close + len("\n\t});")])
    if len(titles) != 15:
        raise ValueError(f"Expected 15 pinned llama classifier cases, found {len(titles)}")
    return titles, lines, bodies


def generate_suite(upstream: Path, destination: Path) -> tuple[list[str], list[int]]:
    path = upstream / SUITE
    source = path.read_text()
    titles, lines, bodies = upstream_parts(source)
    generated = source[source.index("let serverCount = 0;"):]
    start = generated.index("function fakeServer")
    end = generated.index("/** Completion log-probabilities", start)
    generated = generated[:start] + (HERE / "llama-classifier-loopback.ts").read_text() + "\n\n" + generated[end:]
    old_origin = "baseUrl: `http://llama-${serverCount}.test:8080/v1`"
    new_origin = ("get baseUrl() { return configuredBaseUrl ?? `${activeServer?.origin ?? "
                  "\"http://llama-unopened.test:8080\"}/v1`; },\n\t\t"
                  "set baseUrl(value) { configuredBaseUrl = value; }")
    if generated.count(old_origin) != 1:
        raise ValueError("Pinned model origin did not match the adapter")
    generated = generated.replace(old_origin, new_origin)
    model_return = 'function model(): ClassifierModel<"llama-cpp-classify"> {\n\tserverCount++;\n\treturn {'
    if generated.count(model_return) != 1:
        raise ValueError("Pinned model factory did not match the adapter")
    generated = generated.replace(model_return, model_return.replace("\treturn {", "\tlet configuredBaseUrl: string | undefined;\n\treturn {"))
    expect_module = (upstream / "node_modules/vitest/dist/index.js").as_uri()
    preamble = (HERE / "llama-classifier-preamble.ts").read_text().replace("__PI_LLAMA_EXPECT_MODULE__", expect_module)
    generated = (preamble + "\n" + generated + "\n" +
                 (HERE / "llama-classifier-reporter.ts").read_text() +
                 "\nexport default function(pi: any) {\n"
                 "\tpi.on(\"session_start\", async (_event: any, ctx: any) => {\n"
                 "\t\tawait run();\n\t\tctx.shutdown();\n\t});\n}\n")
    for title, body in zip(titles, bodies):
        if generated.count(body) != 1:
            raise ValueError(f"Original body was not preserved exactly once: {title}")
    destination.write_text(generated)
    return titles, lines


def reserve_ports(count: int) -> list[int]:
    sockets = []
    try:
        for _ in range(count):
            sock = socket.socket()
            sock.bind(("127.0.0.1", 0))
            sockets.append(sock)
        return [sock.getsockname()[1] for sock in sockets]
    finally:
        for sock in sockets:
            sock.close()


def environment(tmp: Path, ports: list[int], upstream: Path, suite: Path, report: Path) -> tuple[dict[str, str], Path]:
    env = _inherited()
    for key in list(env):
        if key.startswith(("PI_", "ANTHROPIC_", "OPENAI_")):
            env.pop(key, None)
    for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"):
        env.pop(key, None)
    home, agent, work = tmp / "home", tmp / "agent", tmp / "work"
    for path in (home, agent, work):
        path.mkdir(parents=True, exist_ok=True)
    expect = upstream / "node_modules/vitest/dist/index.js"
    if not expect.is_file():
        raise FileNotFoundError(f"Built upstream Vitest module is missing: {expect}")
    env.update({
        "HOME": str(home), "USERPROFILE": str(home), "PI_CODING_AGENT_DIR": str(agent),
        "PI_OFFLINE": "1", "NO_COLOR": "1", "TMPDIR": str(tmp),
        "PI_LLAMA_CLASSIFY_MODULE": MODULE,
        "PI_LLAMA_EXPECT_MODULE": expect.as_uri(),
        "PI_LLAMA_PORTS": ",".join(map(str, ports)),
        "PI_LLAMA_REPORT": str(report),
    })
    return env, work


def run_host(tag: str, binary: Path, upstream: Path, timeout: int) -> dict:
    tmp = Path(tempfile.mkdtemp(prefix=f"pi-llama-classifier-{tag}-"))
    try:
        # Resolve the public package through its actual built export rather than
        # a privileged SDK-internal import. NODE_PATH itself is ignored by Bun;
        # a local node_modules link supplies ordinary package resolution.
        package_link = tmp / "node_modules/@earendil-works/pi-ai"
        package_link.parent.mkdir(parents=True)
        package_link.symlink_to(upstream / "packages/ai", target_is_directory=True)
        suite = tmp / "suite.ts"
        titles, _ = generate_suite(upstream, suite)
        report_path = tmp / "report.json"
        env, work = environment(tmp, reserve_ports(24), upstream, suite, report_path)
        extension = suite
        argv = [
            str(binary), "--mode", "rpc", "--offline", "--no-session", "--no-tools",
            "--no-context-files", "--no-extensions", "--no-skills", "--no-themes",
            "--model", "anthropic/claude-sonnet-4", "-e", str(extension),
        ]
        started = time.monotonic()
        try:
            process = subprocess.run(argv, cwd=work, env=env, input="", capture_output=True,
                                     text=True, timeout=timeout)
            code, stdout, stderr = process.returncode, process.stdout, process.stderr
            timed_out = False
        except subprocess.TimeoutExpired as error:
            code, stdout, stderr = 124, error.stdout or "", error.stderr or ""
            timed_out = True
        report = json.loads(report_path.read_text()) if report_path.exists() else None
        return {
            "binary": str(binary), "exit": code, "timed_out": timed_out,
            "seconds": round(time.monotonic() - started, 3), "report": report,
            "titles": titles,
            # Diagnostics are deliberately bounded. Normal successful output
            # contains neither command output nor provider request payloads.
            "stdout": stdout[-1000:] if code or not report_path.exists() else "",
            "stderr": stderr[-2000:] if code or not report_path.exists() else "",
        }
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def host_cases(run: dict | None) -> dict[str, dict]:
    return {case["name"]: case for case in ((run or {}).get("report") or {}).get("cases", [])}


def supplemental_rows(runs: dict[str, dict]) -> list[dict]:
    rows = []
    for case in (next(iter(runs.values())).get("report") or {}).get("supplemental", []):
        row = {"title": case["name"]}
        for tag, run in runs.items():
            matches = [item for item in (run.get("report") or {}).get("supplemental", []) if item["name"] == row["title"]]
            row[tag] = matches[0] if matches else {"status": "missing"}
        row["verdict"] = "verified" if all(row[tag]["status"] == "pass" for tag in runs) else "failed"
        rows.append(row)
    return rows


def audit_original(upstream: Path) -> None:
    output = Path(tempfile.mkdtemp(prefix="pi-llama-vitest-")) / "results.json"
    try:
        subprocess.run([
            "node", str(upstream / "node_modules/vitest/vitest.mjs"), "run",
            "test/llama-cpp-classify.test.ts", "--reporter=json", f"--outputFile={output}",
        ], cwd=upstream / "packages/ai", check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        results = json.loads(output.read_text())["testResults"][0]["assertionResults"]
        titles, _, _ = upstream_parts((upstream / SUITE).read_text())
        if [case["title"] for case in results] != titles or any(case["status"] != "passed" for case in results):
            raise ValueError("Unmodified pinned Vitest suite did not pass all 15 audit cases")
    finally:
        shutil.rmtree(output.parent, ignore_errors=True)


def write_report(path: Path, rows: list[dict], supplemental: list[dict]) -> None:
    body = {
        "suite": SUITE, "pin": PIN, "argv": REPLAY,
        "cases": [{"title": row["title"], "line": row["line"], "status": "verified",
                   "evidence": "tests/reference/llama-classifier-suite.py"} for row in rows],
        "supplemental": [{"title": row["title"], "status": "verified",
                          "evidence": "tests/reference/llama-classifier-reporter.ts"} for row in supplemental],
    }
    path.write_text(json.dumps(body, indent=2) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pi", type=Path, required=True)
    parser.add_argument("--rust", type=Path, required=True)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--audit", action="store_true")
    parser.add_argument("--write-report", action="store_true")
    parser.add_argument("--official-only", action="store_true")
    parser.add_argument("--rust-only", action="store_true")
    parser.add_argument("--detail-json", type=Path)
    parser.add_argument("--timeout", type=int, default=240)
    args = parser.parse_args()
    if args.official_only and args.rust_only:
        parser.error("--official-only and --rust-only are mutually exclusive")
    upstream = args.upstream.resolve(strict=True)
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        parser.error(f"Upstream revision {revision} differs from {PIN}")
    source = (upstream / SUITE).read_text()
    titles, lines, _ = upstream_parts(source)
    if args.audit:
        audit_original(upstream)
    runs = {}
    if not args.rust_only:
        runs["official"] = run_host("official", args.pi.resolve(strict=True), upstream, args.timeout)
    if not args.official_only:
        runs["rust"] = run_host("rust", args.rust.resolve(strict=True), upstream, args.timeout)
    rows = []
    for title, line in zip(titles, lines):
        row = {"title": title, "line": line}
        for tag, run in runs.items():
            case = host_cases(run).get(title, {"status": "missing"})
            # Full request-payload and stack data never enters replay output.
            row[tag] = {key: case.get(key) for key in ("status", "error", "requests", "paths") if key in case}
        row["verdict"] = "verified" if all(row[tag]["status"] == "pass" for tag in runs) else "failed"
        rows.append(row)
    supplemental = supplemental_rows(runs)
    host_summaries = {tag: {key: run.get(key) for key in ("exit", "timed_out", "seconds", "stderr")}
                      for tag, run in runs.items()}
    body = {
        "suite": SUITE, "pin": PIN, "source_sha256": hashlib.sha256(source.encode()).hexdigest(),
        "public_module": MODULE, "cases": rows, "supplemental": supplemental, "hosts": host_summaries,
        "verified": sum(row["verdict"] == "verified" for row in rows),
        "counts": dict(Counter(row["verdict"] for row in rows)),
    }
    print(json.dumps(body, indent=2))
    if args.detail_json:
        args.detail_json.write_text(json.dumps({"runs": runs, "summary": body}, indent=2) + "\n")
    green = (len(runs) == 2 and all(run["exit"] == 0 and run.get("report") for run in runs.values()) and
             all(row["verdict"] == "verified" for row in rows + supplemental))
    rapid_green = ((args.official_only or args.rust_only) and
                   all(run["exit"] == 0 and run.get("report") for run in runs.values()) and
                   all(row["verdict"] == "verified" for row in rows + supplemental))
    if args.write_report:
        if not green:
            print("Refusing to record a candidate report without a fully green dual-host run", file=sys.stderr)
            return 1
        write_report(REPORT, rows, supplemental)
    if args.audit and not args.official_only and not args.rust_only:
        expected = json.loads(REPORT.read_text())
        if [case["title"] for case in expected["cases"]] != titles:
            raise ValueError("Recorded case titles differ from the pinned source")
    return 0 if green or rapid_green else 1


if __name__ == "__main__":
    sys.exit(main())
