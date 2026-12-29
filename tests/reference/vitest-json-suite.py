#!/usr/bin/env python3
"""Replay one pinned synchronous Vitest suite against batched Rust results.

Each backend replays the pinned test file with its original Vitest assertions:

1. `pi`   - the suite imports the real module. Every JSON-safe call to an
            exported function is recorded with its arguments and result.
2. `rust` - the suite imports a generated stand-in whose exports answer the
            same arguments from native Rust or a loaded extension in the Rust CLI. Any call the
            adapter did not answer fails the test.

A case only passes when both runs pass it and it exercised the adapter, so a
skipped, empty, or oracle-replayed case cannot be reported as verified.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import time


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
SHIM = HERE / "vitest-json-shim.mjs"


SDK_PROBE = """
import * as sdk from SDK_MODULE;
import {readFileSync, writeFileSync} from "node:fs";
export default pi => pi.on("session_start", () => {
    const calls = JSON.parse(readFileSync(process.env.PI_UPSTREAM_INPUTS, "utf8"));
    const results = calls.map(({op, args}) => sdk[op](...args));
    writeFileSync(process.env.PI_UPSTREAM_OUTPUTS, JSON.stringify(results));
});
"""


def git(upstream, *args):
    return subprocess.check_output(["git", "-C", str(upstream), *args], text=True).strip()


def read_jsonl(path):
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def write_shim(path, exports, real_module):
    lines = [f'import {{ call }} from {json.dumps(SHIM.as_uri())};']
    if real_module:
        lines.append(f'import * as real from {json.dumps(real_module.as_uri())};')
    for name in exports:
        implementation = f"real.{name}" if real_module else "null"
        lines.append(
            f'export const {name} = (...args) => call({json.dumps(name)}, args, {implementation});'
        )
    path.write_text("\n".join(lines) + "\n")


def write_config(path, base, package, suite, specifier, shim, cache):
    text = "".join(
        [
            f"import base from {json.dumps(base.as_uri())};\n",
            "const aliases = [...((base && base.resolve && base.resolve.alias) || [])];\n",
            f"aliases.push({{ find: {json.dumps(specifier)}, replacement: {json.dumps(str(shim))} }});\n",
            "export default {\n",
            "  ...base,\n",
            f"  root: {json.dumps(str(package))},\n",
            f"  cacheDir: {json.dumps(str(cache))},\n",
            "  resolve: { ...((base && base.resolve) || {}), alias: aliases },\n",
            "  test: {\n",
            "    ...((base && base.test) || {}),\n",
            "    globals: true,\n",
            "    environment: 'node',\n",
            f"    include: [{json.dumps(str(suite))}],\n",
            "    reporters: [],\n",
            "  },\n",
            "};\n",
        ]
    )
    path.write_text(text)


def run_vitest(upstream, package, source, config, report, env):
    report.unlink(missing_ok=True)
    command = [
        "node",
        str(upstream / "node_modules/vitest/vitest.mjs"),
        "run",
        "--config",
        str(config),
        "--reporter=json",
        f"--outputFile={report}",
    ]
    result = subprocess.run(command, cwd=package, env=env, capture_output=True, text=True)
    if not report.exists():
        raise RuntimeError("Vitest did not write a report\n" + result.stdout + result.stderr)
    files = json.loads(report.read_text())["testResults"]
    if len(files) != 1:
        raise ValueError(f"expected one suite, got {len(files)}")
    if Path(files[0]["name"]).resolve() != source.resolve():
        raise ValueError(f"Vitest ran {files[0]['name']} instead of {source}")
    cases = files[0]["assertionResults"]
    if not cases:
        raise ValueError("suite registered no cases")
    if result.returncode or any(case["status"] != "passed" for case in cases):
        failures = [
            f"{case['fullName']}: {case['status']} {case.get('failureMessages', [])}"
            for case in cases
            if case["status"] != "passed"
        ]
        raise RuntimeError("Vitest failed\n" + "\n".join(failures) + result.stdout + result.stderr)
    summary = json.loads(report.read_text())
    for key in ("numPendingTests", "numTodoTests"):
        if summary.get(key):
            raise ValueError(f"{summary[key]} {key[3:].lower()} cases in {files[0]['name']}")
    if summary.get("numFailedTests") or summary.get("numPassedTests") != len(cases):
        raise ValueError("Vitest summary disagrees with its case list")
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="built pinned Pi checkout")
    parser.add_argument("--suite", required=True, help="packages/.../test/NAME.test.ts")
    parser.add_argument("--module", required=True, help="specifier the suite imports, e.g. ../src/compat.ts")
    parser.add_argument("--exports", required=True, help="comma-separated synchronous functions to replay")
    parser.add_argument("--rust-tests", required=True, type=Path, help="{rust_tests} test binary")
    parser.add_argument("--test", required=True, help="fully qualified Rust adapter test")
    parser.add_argument("--rust", type=Path, required=True, help="Rust CLI to replay via a loaded SDK extension")
    parser.add_argument("--sdk-module", default="@earendil-works/pi-ai/compat", help="public extension module for the replay")
    parser.add_argument("--check", type=Path, help="check the replay against a reviewed all-passing suite report")
    parser.add_argument("--output", type=Path, help="optional JSON summary of every replayed case")
    args = parser.parse_args()

    results = {}
    for backend in ("native", "extension"):
        results[backend] = replay(parser, args, backend)
    if args.check:
        recorded = json.loads(args.check.read_text())
        expected = [row["title"] for row in recorded["cases"]]
        if any(row["status"] != "verified" for row in recorded["cases"]):
            raise ValueError("--check requires an all-passing report")
        for backend, result in results.items():
            if (recorded["pin"] != result["pin"] or recorded["suite"] != result["suite"]
                    or [row["title"] for row in result["cases"]] != expected):
                raise ValueError(f"{backend} replay differs from {args.check}")
    if args.output:
        args.output.write_text(json.dumps(results, indent=2) + "\n")


def replay(parser, args, backend):
    inventory = runpy.run_path(str(HERE / "reconcile_upstream_cases.py"))
    upstream = args.upstream.resolve(strict=True)
    relative = Path(args.suite)
    source = (relative if relative.is_absolute() else upstream / relative).resolve(strict=True)
    if not source.is_relative_to(upstream) or source.suffix != ".ts":
        parser.error("suite must be a TypeScript file inside the pinned checkout")
    relative = source.relative_to(upstream)
    pin = git(upstream, "rev-parse", "HEAD")
    if pin != inventory["PI_REVISION"]:
        parser.error(f"expected upstream Pi at {inventory['PI_REVISION']}, found {pin}")
    git(upstream, "ls-files", "--error-unmatch", "--", str(relative))
    if subprocess.run(["git", "-C", str(upstream), "diff", "--quiet", pin, "--", str(relative)]).returncode:
        parser.error("upstream suite file differs from its pinned source")
    exports = args.exports.split(",")
    if not all(name.isidentifier() for name in exports) or not args.module.startswith("."):
        parser.error("expected identifier exports and a relative module specifier")
    start = time.monotonic()
    package = upstream / Path(*relative.parts[:2])
    base = package / "vitest.config.ts"
    if not base.is_file():
        base = upstream / "vitest.base.ts"

    with tempfile.TemporaryDirectory(prefix="pi-vitest-json-suite-") as directory:
        work = Path(directory)
        report = work / "vitest.json"
        record = work / "record.jsonl"
        calls = work / "calls.jsonl"
        missing = work / "missing.jsonl"
        inputs = work / "inputs.json"
        outputs = work / "outputs.json"
        table = work / "table.json"
        shim = work / "target.mjs"
        config = work / "vitest.config.mts"
        cache = work / "cache"
        timings = Counter()

        # Phase 1: the pinned suite against Pi records every adapter call.
        write_shim(shim, exports, (source.parents[0] / args.module).resolve(strict=True))
        write_config(config, base, package, source, args.module, shim, cache)
        pi_env = dict(_inherited())
        pi_env["PI_SUITE_CONFIG"] = json.dumps(
            {
                "phase": "pi",
                "callsPath": str(calls),
                "recordPath": str(record),
                "missingPath": str(missing),
                "table": None,
            }
        )
        began = time.monotonic()
        oracle = run_vitest(upstream, package, source, config, report, pi_env)
        timings["pi"] = round(time.monotonic() - began, 3)

        recorded = read_jsonl(record)
        batches = {}
        for row in recorded:
            key = json.dumps([row["op"], row["args"]], separators=(",", ":"))
            if key not in batches:
                batches[key] = {"op": row["op"], "args": row["args"]}
        if not batches:
            raise ValueError("the suite never called the replayed module")
        inputs.write_text(json.dumps(list(batches.values())))

        # Phase 2: answer every recorded call from production Rust in one process.
        rust_env = dict(_inherited(), PI_UPSTREAM_INPUTS=str(inputs), PI_UPSTREAM_OUTPUTS=str(outputs))
        rust = oracle
        for round_number in range(32):
            began = time.monotonic()
            outputs.unlink(missing_ok=True)
            if backend == "native":
                result = subprocess.run(
                    [str(args.rust_tests), args.test, "--ignored", "--exact", "--nocapture"],
                    cwd=ROOT, env=rust_env, capture_output=True, text=True, timeout=45,
                )
            else:
                extension = work / "sdk-probe.mjs"
                extension.write_text(SDK_PROBE.replace("SDK_MODULE", json.dumps(args.sdk_module)))
                result = subprocess.run(
                    [str(args.rust), "--offline", "--no-session", "--mode", "rpc", "-e", str(extension)],
                    cwd=work, env=dict(PATH=os.environ["PATH"], HOME=directory, PI_CODING_AGENT_DIR=directory,
                                       PI_UPSTREAM_INPUTS=str(inputs), PI_UPSTREAM_OUTPUTS=str(outputs)),
                    input='{"type":"get_state"}\n', capture_output=True, text=True, timeout=45,
                )
            timings["rust_adapter"] += round(time.monotonic() - began, 3)
            if result.returncode:
                raise RuntimeError("Rust adapter failed\n" + result.stdout + result.stderr)
            rows = json.loads(outputs.read_text())
            requested = json.loads(inputs.read_text())
            if len(rows) != len(requested):
                raise ValueError("Rust adapter must answer every call")
            table.write_text(
                json.dumps(
                    {
                        json.dumps([call["op"], call["args"]], separators=(",", ":")): row
                        for call, row in zip(requested, rows)
                    },
                    separators=(",", ":"),
                )
            )
            missing.unlink(missing_ok=True)
            write_shim(shim, exports, None)
            write_config(config, base, package, source, args.module, shim, cache)
            rust_env["PI_SUITE_CONFIG"] = json.dumps(
                {
                    "phase": "rust",
                    "callsPath": str(work / f"calls-rust-{round_number}.jsonl"),
                    "recordPath": None,
                    "missingPath": str(missing),
                    "table": str(table),
                }
            )
            began = time.monotonic()
            try:
                rust = run_vitest(upstream, package, source, config, report, rust_env)
            except RuntimeError:
                if missing.exists():
                    extra = read_jsonl(missing)
                    known = {json.dumps([call["op"], call["args"]], separators=(",", ":")) for call in requested}
                    unseen = [row for row in extra if json.dumps([row["op"], row["args"]], separators=(",", ":")) not in known]
                    if not unseen:
                        raise
                    inputs.write_text(json.dumps(requested + [{"op": row["op"], "args": row["args"]} for row in unseen]))
                    continue
                raise
            if missing.exists() and missing.read_text().strip():
                raise RuntimeError("Rust pass reported unmapped calls but did not fail\n" + missing.read_text())
            timings["rust"] = round(time.monotonic() - began, 3)
            break
        else:
            raise RuntimeError("suite needs more than 32 dependent Rust adapter batches")

        pi_counts = Counter(row["test"] for row in read_jsonl(calls))
        rust_calls = read_jsonl(work / f"calls-rust-{round_number}.jsonl")
        rust_counts = Counter(row["test"] for row in rust_calls)

    def current_name(case):
        # Vitest reports `currentTestName` as the ancestor titles joined by " > ".
        return " > ".join([*case["ancestorTitles"], case["title"]])

    oracle_names = [case["fullName"] for case in oracle]
    rust_names = [case["fullName"] for case in rust]
    if Counter(oracle_names) != Counter(rust_names):
        raise ValueError("case identities changed between the Pi and Rust runs")
    for case in oracle + rust:
        name = current_name(case)
        for label, counts in (("Pi", pi_counts), ("Rust", rust_counts)):
            if not counts[name]:
                raise ValueError(f"{label} did not exercise the adapter for {case['fullName']}")
    for case in rust:
        print(backend, "PASS", case["fullName"])
    summary = {
        "suite": str(relative),
        "pin": pin,
        "module": args.module,
        "exports": exports,
        "rust_test": args.test,
        "cases": [{"title": case["title"], "fullName": case["fullName"], "status": "verified"} for case in rust],
        "case_count": len(rust),
        "adapter_calls": len(recorded),
        "adapter_inputs": len(requested),
        "seconds": round(time.monotonic() - start, 3),
        "phase_seconds": dict(timings),
    }
    print(
        json.dumps(
            {key: summary[key] for key in ("case_count", "adapter_calls", "adapter_inputs", "seconds", "phase_seconds")},
            indent=2,
        )
    )
    return summary


if __name__ == "__main__":
    main()
