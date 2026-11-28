#!/usr/bin/env python3
"""Replay the pinned `packages/ai/test/faux-provider.test.ts` through both real extension hosts.

The official Pi 1.0.0 executable and the Rust `pi-port` executable each load the
same unmodified suite body as an extension. The harness supplies Vitest's real
matcher and imports the suite's public entry points from
`@earendil-works/pi-ai/compat`, which resolves through each host's real module
map. In the Rust host those entry points are implemented by
`src/extensions/host.cjs::registerFauxProvider`, which delegates observable
provider behavior to `src/faux.rs::HostBridge::dispatch`.

No isolated adapter is involved: a run can only pass if the production public
surface exists and drives the Rust provider through normal `stream`/`complete`
calls.

Usage:
    python3 tests/reference/faux-provider-suite.py \
        --upstream BUILT_PINNED_PI --pi PI_BINARY --rust RUST_BINARY \
        [--report tests/reference/upstream-suites/Sb02b84a320.json] \
        [--observations OUT.json] [--keep]
"""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/ai/test/faux-provider.test.ts"
HOST = "src/extensions/host.cjs"
RUST = "src/faux.rs"

# The harness keeps Vitest's real matcher implementation and the production
# compat module map. The suite body below it is the original pinned file.
HARNESS = r'''
import {writeFileSync} from "node:fs";
import {expect} from EXPECT_URL;
import {
    complete,
    fauxAssistantMessage,
    fauxText,
    fauxThinking,
    fauxToolCall,
    registerFauxProvider,
    stream,
    Type,
} from "@earendil-works/pi-ai/compat";
const cases = [];
const afterEachHooks = [];
const displayValue = value => typeof value === "string" ? `'${value}'` : String(value);
const formatTitle = (template, row) => template.includes("%s")
    ? template.replace("%s", String(row))
    : template.replace(/\$([$\w.]+)/g, (_, key) => displayValue(row[key]));
const describe = (_name, suite) => suite();
const it = (title, body) => cases.push({title, body, template: title});
it.each = rows => (title, body) => {
    for (const row of rows) {
        const expanded = formatTitle(title, row);
        cases.push({title: expanded, body: () => body(row), template: title});
    }
};
it.skip = (title) => cases.push({title, template: title, skip: true});
it.todo = (title) => cases.push({title, template: title, skip: true});
describe.skip = () => {};
const afterEach = (hook) => afterEachHooks.push(hook);
'''
RUNNER = r'''
const results = [];
for (const testCase of cases) {
    if (testCase.skip) {
        results.push({title: testCase.title, template: testCase.template, status: "skipped"});
        continue;
    }
    const started = Date.now();
    let error = null;
    try {
        await testCase.body();
    } catch (failure) {
        error = failure && failure.stack ? String(failure.stack) : String(failure);
    }
    for (const hook of afterEachHooks) {
        try {
            await hook();
        } catch (failure) {
            if (!error) error = failure && failure.stack ? String(failure.stack) : String(failure);
        }
    }
    const row = {title: testCase.title, template: testCase.template,
        status: error ? "failed" : "passed", milliseconds: Date.now() - started};
    if (error) row.error = error;
    results.push(row);
}
writeFileSync(process.env.PI_FAUX_RESULTS, JSON.stringify(results, null, 2) + "\n");
export default function () {}
'''

EXPECTED_IMPORTS = (
    'import { afterEach, describe, expect, it } from "vitest";\n'
    'import {\n'
    '\tcomplete,\n'
    '\tfauxAssistantMessage,\n'
    '\tfauxText,\n'
    '\tfauxThinking,\n'
    '\tfauxToolCall,\n'
    '\tregisterFauxProvider,\n'
    '\tstream,\n'
    '\tType,\n'
    '} from "../src/compat.ts";\n'
)

RUST_EVIDENCE = {
    "registers a custom provider and estimates usage":
        "FauxRegistry::register and with_usage_estimate",
    "supports helper blocks for text, thinking, and tool calls":
        "FauxStream::next_event",
    "supports multiple models with per-model reasoning and model-aware factories":
        "FauxProvider::from_options and resolve_factory",
    "rewrites api, provider, and model on returned messages":
        "clone_message",
    "consumes queued responses in order and errors when exhausted":
        "createFauxRuntime synchronous pendingResponses.shift and FauxRegistry::start",
    "can replace and append queued responses":
        "createFauxRuntime setResponses and appendResponses",
    "supports async response factories":
        "createFauxRuntime resolveResponse and FauxRegistry::start",
    "emits an error when a response factory throws":
        "createFauxRuntime factory_error and FauxRegistry::start",
    "rejects a queued response without a terminal stop reason":
        "FauxStream::finish_end",
    "estimates prompt and output tokens from serialized context":
        "serialize_context and with_usage_estimate",
    "does not share cache across sessions or requests without sessionId":
        "with_usage_estimate",
    "simulates prompt caching per sessionId":
        "with_usage_estimate",
    "does not simulate caching when cacheRetention is none":
        "with_usage_estimate",
    "streams thinking, text, and partial tool call deltas":
        "split_by_token_size and FauxStream::start_block",
    "streams an exact event order for fixed-size chunks":
        "FauxStream::next_event",
    "streams multiple tool calls in one message":
        "FauxStream::start_block",
    "streams an explicit assistant error message as a terminal error":
        "FauxStream::finish_end",
    "streams an explicit assistant aborted message as a terminal error":
        "FauxStream::finish_end",
    "supports aborting before the first chunk":
        "HostBridge::dispatch abort, StreamControl::abort and FauxStream::next_event",
    "supports aborting mid-text stream when paced":
        "HostBridge::dispatch abort, StreamControl::wait and FauxStream::next_event",
    "supports aborting mid-thinking stream when paced":
        "HostBridge::dispatch abort, StreamControl::wait and FauxStream::next_event",
    "supports aborting mid-toolcall stream when paced":
        "HostBridge::dispatch abort, StreamControl::wait and FauxStream::next_event",
    "unregisters the provider":
        "registerFauxProvider().unregister -> unregisterApiProviders; captured cores keep Rust registration state",
}


def evidence_for(title):
    symbol = RUST_EVIDENCE.get(title, "HostBridge::dispatch")
    return f"{HOST}::registerFauxProvider (rust: {RUST}::{symbol})"


def read_suite(args):
    upstream = args.upstream.resolve(strict=True)
    source = (upstream / SUITE).resolve()
    if not source.is_file():
        raise SystemExit(f"missing pinned suite {SUITE} under {upstream}")
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != PIN:
        raise SystemExit(f"expected pinned Pi {PIN}, found {pin}")
    subprocess.run(["git", "-C", upstream, "ls-files", "--error-unmatch", "--", SUITE],
                   stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["git", "-C", upstream, "diff", "--quiet", pin, "--", SUITE], check=True)
    return upstream, source, pin


def oracle(upstream, source):
    with tempfile.TemporaryDirectory(prefix="pi-faux-vitest-") as directory:
        output = Path(directory) / "vitest.json"
        started = time.monotonic()
        subprocess.run(["node", upstream / "node_modules/vitest/vitest.mjs", "run", str(source),
                        "--reporter=json", f"--outputFile={output}"],
                       cwd=upstream, check=True)
        seconds = round(time.monotonic() - started, 3)
        files = json.loads(output.read_text())["testResults"]
    if len(files) != 1 or Path(files[0]["name"]).resolve() != source:
        raise SystemExit("Vitest did not execute exactly the assigned suite")
    return files[0]["assertionResults"], seconds


def strip_types(text):
    return subprocess.check_output(
        ["node", "--input-type=module", "-e",
         'import {stripTypeScriptTypes} from "node:module"; import fs from "node:fs";'
         'process.stdout.write(stripTypeScriptTypes(fs.readFileSync(0,"utf8")));'],
        input=text, text=True)


def harness_source(source, upstream):
    text = source.read_text()
    if text.count(EXPECTED_IMPORTS) != 1:
        raise SystemExit("pinned suite import block changed; update the harness")
    text = text.replace(EXPECTED_IMPORTS, "")
    matcher = (upstream / "node_modules/vitest/dist/index.js").resolve(strict=True).as_uri()
    body = strip_types(text)
    # Strip the suite's type-only import after transpilation if Node leaves it.
    body = re.sub(r'^import\s*\{[^}]*\}\s*from\s*["\']\.\./src/types\.ts["\'];?\s*$',
                  "", body, flags=re.MULTILINE)
    return HARNESS.replace("EXPECT_URL", json.dumps(matcher)) + body + RUNNER


def execute(binary, extension, timeout, keep):
    root = Path(tempfile.mkdtemp(prefix="pi-faux-host-"))
    ext = root / "cases.mjs"
    ext.write_text(extension)
    results = root / "results.json"
    (root / "agent").mkdir()
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(root),
        "PI_CODING_AGENT_DIR": str(root / "agent"),
        "PI_OFFLINE": "1",
        "PI_FAUX_RESULTS": str(results),
        "NO_COLOR": "1",
        "FORCE_COLOR": "0",
    }
    started = time.monotonic()
    try:
        completed = subprocess.run(
            [binary.resolve(), "--offline", "--mode", "rpc", "--no-session", "-e", ext],
            cwd=root, env=env, input='{"type":"get_state","id":"probe"}\n',
            text=True, capture_output=True, timeout=timeout)
    finally:
        pass
    seconds = round(time.monotonic() - started, 3)
    if not results.exists():
        tail = (completed.stdout[-2000:] + completed.stderr[-4000:]).strip()
        if not keep:
            raise SystemExit(f"{binary} did not finish the extension suite "
                             f"(exit {completed.returncode}):\n{tail}")
        raise SystemExit(f"{binary} did not finish the extension suite in {root}:\n{tail}")
    rows = json.loads(results.read_text())
    if keep:
        print(f"kept harness workspace: {root}", flush=True)
    else:
        import shutil
        shutil.rmtree(root, ignore_errors=True)
    return rows, seconds, completed


def literal_cases(source):
    inventory = runpy.run_path(str(HERE / "reconcile_upstream_cases.py"))
    return inventory["extract_cases"](source)


def source_line(source, template):
    lines = source.read_text().splitlines()
    needle = json.dumps(template)
    matches = [index + 1 for index, line in enumerate(lines) if needle in line]
    if len(matches) != 1:
        raise SystemExit(f"expected one source line for {template}, found {matches}")
    return matches[0]


def last_error(row):
    lines = row.get("error", "").splitlines()
    return lines[0] if lines else "unknown failure"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="built pinned Pi checkout")
    parser.add_argument("--pi", required=True, type=Path, help="official Pi 1.0.0 executable")
    parser.add_argument("--rust", required=True, type=Path, help="built Rust pi-port executable")
    parser.add_argument("--report", type=Path, help="write the candidate case report here")
    parser.add_argument("--observations", type=Path, help="write raw per-host rows here")
    parser.add_argument("--timeout", type=int, default=300)
    parser.add_argument("--keep", action="store_true", help="keep harness workspaces")
    args = parser.parse_args()

    started = time.monotonic()
    upstream, source, pin = read_suite(args)
    pi_version = subprocess.check_output([str(args.pi.resolve(strict=True)), "--version"], text=True).strip()
    if pi_version != "1.0.0":
        raise SystemExit(f"expected the official Pi 1.0.0 executable, found {pi_version!r}")

    results, oracle_seconds = oracle(upstream, source)
    names = [case["title"] for case in results]
    if not names or len(names) != len(set(names)):
        raise SystemExit("oracle suite has empty or duplicate titles")
    suite_source = harness_source(source, upstream)
    observations = {}
    timings = {"oracle": oracle_seconds}
    for label, binary in (("pi", args.pi), ("rust", args.rust)):
        rows, seconds, run = execute(binary, suite_source, args.timeout, args.keep)
        titles = [row["title"] for row in rows]
        if titles != names:
            raise SystemExit(
                f"{label} did not execute precisely the oracle cases:\n"
                f"  expected {names}\n  observed {titles}\n"
                f"  stderr: {run.stderr[-2000:]}")
        observations[label] = {row["title"]: row for row in rows}
        timings[label] = seconds
        print(f"{label}: {sum(row['status'] == 'passed' for row in rows)} of {len(rows)} cases passed",
              flush=True)
    if args.observations:
        args.observations.write_text(json.dumps(observations, indent=2) + "\n")

    by_template = {}
    for row in observations["rust"].values():
        by_template.setdefault(row["template"], []).append(row["title"])
    literals = literal_cases(source)
    literal_titles = {title for title, _line in literals}
    missing = literal_titles - set(by_template)
    if missing:
        raise SystemExit(f"literal inventory is missing from executed registrations: {sorted(missing)}")

    def status(title):
        oracle_case = next(case for case in results if case["title"] == title)
        official, rust = observations["pi"][title], observations["rust"][title]
        if oracle_case["status"] != "passed":
            return "blocked", f"Pinned Vitest oracle did not pass: status {oracle_case['status']}"
        if official["status"] == "skipped" or rust["status"] == "skipped":
            return "blocked", "Case is skipped by the pinned suite"
        if official["status"] != "passed":
            return "divergent", f"Official Pi extension failed the original assertion: {last_error(official)}"
        if rust["status"] != "passed":
            return "divergent", f"Rust extension failed the original assertion: {last_error(rust)}"
        return "verified", None

    cases = []
    for title, line in literals:
        value, reason = status(title)
        case = {"line": line, "title": title, "status": value, "evidence": evidence_for(title)}
        if reason:
            case["reason"] = reason
        else:
            case["check"] = (
                "Pinned Vitest oracle passed; the same unmodified body passed in both the official "
                "Pi 1.0.0 extension host and the Rust extension host through "
                "@earendil-works/pi-ai/compat -> src/extensions/host.cjs::registerFauxProvider -> "
                "src/faux.rs::HostBridge::dispatch")
            case["oracle_milliseconds"] = next(
                case["duration"] for case in results if case["title"] == title)
            case["official_milliseconds"] = observations["pi"][title].get("milliseconds")
            case["milliseconds"] = observations["rust"][title].get("milliseconds")
        cases.append(case)

    generated = []
    for title, row in observations["rust"].items():
        if row["template"] in literal_titles:
            continue
        value, reason = status(title)
        entry = {"line": source_line(source, row["template"]), "title": title,
                 "fullName": f"faux provider {title}", "status": value, "evidence": evidence_for(row["template"])}
        if reason:
            entry["reason"] = reason
        else:
            entry["check"] = cases[0].get("check", "")
        generated.append(entry)

    open_cases = [case for case in cases + generated if case["status"] != "verified"]
    argv = ["{python}", "tests/reference/faux-provider-suite.py", "--upstream", "{upstream}",
            "--pi", "{pi}", "--rust", "{rust}"]
    report = {
        "suite": SUITE,
        "pin": pin,
        "argv": argv,
        "command": " ".join(argv),
        "seconds": round(time.monotonic() - started, 3),
        "pi_version": pi_version,
        "oracle": {"runner": "vitest", "cases": len(results), "seconds": oracle_seconds,
                   "skipped": [case["title"] for case in results if case["status"] == "skipped"]},
        "hosts": {"entry": "@earendil-works/pi-ai/compat::registerFauxProvider",
                  "official_seconds": timings["pi"], "rust_seconds": timings["rust"],
                  "rust_impl": f"{HOST}::registerFauxProvider -> {RUST}::HostBridge::dispatch"},
        "cli_comparisons": 2,
        "generated_cases": generated,
        "skipped_cases": [case["title"] for case in results if case["status"] == "skipped"],
        "notes": [
            "The suite body is the pinned file with only its two import statements replaced by the real host module map.",
            "Both runs load the extension through the normal --extension path; no test-only shim or JSON adapter is used.",
            "Chunking now measures and slices JavaScript UTF-16 code units, including chunks that split a surrogate pair; those code units cross the JSON bridge as an explicit marker and are reconstructed in the host.",
            "Pi draws chunk sizes from Math.random. The JS facade draws the same token sizes and sends them to Rust as a per-block plan, so a stubbed Math.random produces the exact official partition across hosts; without a stub both sides draw fresh random partitions with the same clamps, concatenation and per-chunk bounds. The comparison also covers inverted, zero, fixed and fractional token sizes and the final short chunk; both modes are compared by tests/reference/faux-provider-observables.py.",
            "tokensPerSecond pacing is exercised by the abort cases; one reusable worker is created per paced stream and aborts wake its condvar immediately. Unpaced tokens stay on the host reader thread.",
            "The deferred response API (fetchDeferred/cancelDeferred, options.deferred) is ported and compared by tests/reference/faux-provider-observables.py; it is not part of the pinned suite.",
            "tests/reference/faux-provider-observables.py also compares held/rejecting onResponse, parallel streams, same-api replacement, captured/in-flight unregister, cancellation during factory preparation, factory disposal, deterministic and random chunk partitions with their bounds, exact UTF-16 deltas, partial-snapshot identity and timing, tool-call JSON escaping, single-api provider routing, top-level createFauxCore/fauxProvider exports and deferred fetch/cancel.",
            "Side-by-side official/Rust values for those observables are in tests/reference/upstream-suites/Sb02b84a320-observables.json; that probe exits nonzero on any difference.",
            "Official Pi 1.0.0 exposes event.partial as a shallow copy of one live partial: historical snapshots share the per-block content array, block objects and usage, so their text mutates as chunks arrive. The JS facade rebuilds that aliasing on top of Rust's events and the observables comparison asserts distinct partial envelopes, shared per-block arrays/blocks/usage, tool-call header rewiring at toolcall_end, retained snapshots reaching the final text, and the paced distinction between a synchronous read, a deep clone captured at the event, and the same retained partial after the producer finishes.",
            "registerFauxProvider().unregister removes the api-map entry only, matching Pi. Rust retains each registration's provider/prompt-cache state, because a captured core may still stream, and releases each stream's event/abort records when it ends.",
        ],
        "summary": (f"{len(cases) - len([c for c in cases if c['status'] != 'verified'])}/{len(cases)} "
                    f"pinned cases verified through the real official and Rust extension hosts; "
                    f"oracle vitest {oracle_seconds}s, official host {timings['pi']}s, "
                    f"Rust host {timings['rust']}s"),
        "cases": cases,
    }
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{len(cases)} literal cases, {len(generated)} generated cases, "
          f"{sum(case['status'] == 'verified' for case in cases)} verified, {len(open_cases)} open; "
          f"oracle {oracle_seconds}s, official {timings['pi']}s, rust {timings['rust']}s", flush=True)
    for case in cases:
        print(f"{case['status'].upper()} {case['line']} {case['title']}", flush=True)
    for case in generated:
        print(f"{case['status'].upper()} {case['line']} {case['title']}", flush=True)
    return 1 if open_cases else 0


if __name__ == "__main__":
    sys.exit(main())
