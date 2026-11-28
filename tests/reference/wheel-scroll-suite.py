#!/usr/bin/env python3
"""Replay packages/tui/test/wheel-scroll.test.ts on Pi, then on the Rust port.

The upstream suite runs unchanged: it imports `WheelScrollAccelerator` from
`../src/wheel-scroll.ts`, and tests/reference/wheel-scroll-suite.mjs swaps that
module for a shim whose results come from src/wheel_scroll.rs. The same
node:test process runs twice - once with Pi's TypeScript (recording every call
and every instance handle) and once with the recorded Rust answers - so the
original assertions decide each case.

Evidence class: TS-UNIT replay. No terminal, provider, network or credentials.
"""
import argparse
import json
import pathlib
import re
import runpy
import subprocess
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SUITE = "packages/tui/test/wheel-scroll.test.ts"
SHIM = "tests/reference/wheel-scroll-suite.mjs"
ADAPTER = "wheel_scroll::tests::upstream_suite_adapter"
EVIDENCE = "src/wheel_scroll.rs::upstream_suite_adapter"
ARGV = [
    "node", "tests/reference/run-node-suite.mjs", "{suite}",
    "--shim", SHIM,
    "--", "{rust_tests}", ADAPTER, "--ignored", "--exact",
]
PRODUCTION_PATH = (
    "src/wheel_scroll.rs::WheelScrollAccelerator is the production line-count "
    "source for fullscreen wheel events; src/editor.rs and src/interactive.rs "
    "feed its `next` results into the transcript viewport, and "
    "src/interactive/settings.rs writes `fullscreenWheelScrollLines` through "
    "WheelScrollLines"
)

# One honest check per literal case: the inputs and the value the assertion pins.
CHECKS = {
    "uses fixed line counts regardless of timing":
        "lines=3 returns [3,3,3,3] for [0,10,20,1000]; after setLines(0.5), next(1,2000) is 1",
    "keeps one line per event in auto mode when the terminal already accelerates":
        "auto with accelerate=false returns [1,1,1,1] for [0,10,20,30]",
    "scales auto mode with wheel velocity":
        "auto with accelerate=true returns [1,1,1,1] at 150 ms, [1,2,2,2] at 50 ms, "
        "[1,5,5,5] at 20 ms and [1,6,6,6] at 10 ms",
    "does not accelerate bursts of events for a single notch":
        "auto returns [1,1,1,1] for the sub-5 ms burst [0,3,6,9]",
    "resets acceleration on direction changes and pauses":
        "auto returns [1,5,5] for [0,20,40], direction -1 at 60 returns 1, and the "
        "post-pause [500,520] returns [1,5]",
    "carries fractional lines between events":
        "auto returns [1,2,3,2,3] for the 40 ms sequence [0,40,80,120,160]",
}


def tap_count(tap, key):
    match = re.search(rf"^# {key} (\d+)$", tap, flags=re.MULTILINE)
    if match is None:
        raise SystemExit(f"oracle TAP has no '{key}' counter:\n{tap}")
    return int(match.group(1))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=pathlib.Path, help="built pinned Pi checkout")
    parser.add_argument("--output", required=True, type=pathlib.Path, help="candidate report path")
    args = parser.parse_args()
    inventory = runpy.run_path(str(HERE / "reconcile_upstream_cases.py"))
    start = time.monotonic()
    upstream = args.upstream.resolve()
    source = (upstream / SUITE).resolve()
    if (not source.is_relative_to(upstream) or source.relative_to(upstream).as_posix() != SUITE
            or not any(SUITE.startswith(f"packages/{tree}/") for tree in inventory["TREES"])):
        parser.error("expected a repository-relative upstream suite path")
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if pin != inventory["PI_REVISION"]:
        parser.error("expected the pinned Pi checkout")
    subprocess.run(["git", "-C", upstream, "ls-files", "--error-unmatch", "--", SUITE],
                   stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["git", "-C", upstream, "diff", "--quiet", pin, "--", SUITE], check=True)
    if not (ROOT / EVIDENCE.split("::")[0]).is_file():
        parser.error("repository evidence path must exist")

    # 1. Oracle: the untouched upstream suite on Pi's TypeScript.
    oracle = subprocess.run(["node", "--test", "--test-reporter=tap", str(source)],
                            cwd=upstream / "packages/tui", capture_output=True, text=True)
    if oracle.returncode != 0:
        raise SystemExit(f"oracle suite failed:\n{oracle.stdout}{oracle.stderr}")
    tests, passed = tap_count(oracle.stdout, "tests"), tap_count(oracle.stdout, "pass")
    for counter in ("fail", "cancelled", "skipped", "todo"):
        if tap_count(oracle.stdout, counter):
            raise SystemExit(f"oracle suite reported {counter} cases:\n{oracle.stdout}")
    if tests != passed or tests != len(CHECKS):
        raise SystemExit(f"oracle ran {tests} cases, {passed} passed, review memo documents {len(CHECKS)}")
    oracle_seconds = round(time.monotonic() - start, 3)

    # 2. Same suite, same assertions, with Pi's class replaced by the Rust port.
    setup_start = time.monotonic()
    exe = runpy.run_path(str(HERE / "run-reviewed-suites.py"))["cargo_binary"](["test", "--no-run"])
    setup_seconds = round(time.monotonic() - setup_start, 3)
    command = [part.format(suite=str(source), rust_tests=exe) for part in ARGV]
    result = json.loads(subprocess.check_output(command, cwd=ROOT, text=True))

    # 3. Every literal case must register exactly once, mapped to its source line.
    literal_cases = inventory["extract_cases"](source)
    literals = set(literal_cases)
    registrations = result["registrations"]
    seen = {(row["title"], row["line"]) for row in registrations}
    if len(registrations) != len(seen):
        raise SystemExit("duplicate registrations in the shim replay")
    if seen != literals:
        missing = sorted(literals - seen)
        extra = sorted(seen - literals)
        raise SystemExit(f"registration mismatch; missing={missing} extra={extra}")
    # The runner reports per-case call tallies by full name ("describe > case").
    titles = {row["fullName"]: row["title"] for row in registrations}
    counts = {}
    for full_name, calls in result["cases"]:
        if full_name not in titles:
            raise SystemExit(f"call tally for an unregistered case: {full_name}")
        counts[titles[full_name]] = calls
    unmapped = [title for title, _ in literal_cases if counts.get(title, 0) < 1]
    if unmapped:
        raise SystemExit(f"cases that never reached the adapter: {unmapped}")
    unknown = sorted(set(counts) - {title for title, _ in literal_cases})
    if unknown:
        raise SystemExit(f"adapter calls outside a literal case: {unknown}")

    cases = [{"title": title, "line": line, "status": "verified",
              "evidence": EVIDENCE, "check": CHECKS[title]}
             for title, line in literal_cases]
    report = {
        "suite": SUITE,
        "pin": pin,
        "argv": ARGV,
        "cases": cases,
        "generated_cases": [],
        "runner_milliseconds": result["milliseconds"],
        "seconds": round(time.monotonic() - start, 3),
        "command": " ".join(part.format(upstream=upstream, suite=SUITE, rust_tests="{rust_tests}")
                           for part in ARGV),
        "production_path": PRODUCTION_PATH,
        "skipped": 0,
        "generated": 0,
        "setup_seconds": setup_seconds,
        "oracle_milliseconds": round(oracle_seconds * 1000),
        "notes": [
            "The suite runs unmodified. tests/reference/wheel-scroll-suite.mjs binds only "
            "`WheelScrollAccelerator` to src/wheel_scroll.rs, so Pi's own assertions decide all "
            "six cases.",
            "The accelerator is stateful: the shim keeps each instance alive and replays calls "
            "through numeric handles keyed by position, preserving new/setLines/next state, "
            "gesture timing, direction changes, average gaps and fractional carry.",
            "Explicit settings are sent verbatim, including the fractional setLines(0.5). The "
            "adapter applies the class's finite/floor/max(1) rule, not the settings selector's "
            "separate 1..=100 clamp, so the two implementations answer the same call.",
            "The constructor's accelerate argument is captured explicitly. When omitted, the shim "
            "computes Pi's `!terminalAcceleratesWheel()` default (darwin without SSH) and passes "
            "it to Rust. The six literal cases all pass an explicit flag, so the default is "
            "covered by src/wheel_scroll.rs::upstream_adapter_preserves_fractional_and_platform_settings "
            "rather than by the suite.",
            "This assignment adds verification only: src/wheel_scroll.rs production settings, "
            "selector and editor/renderer call sites are unchanged.",
            f"Oracle: node --test --test-reporter=tap {SUITE} reported {passed}/{tests} passing "
            f"with no skips, todos or failures in {oracle_seconds}s.",
        ],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{len(cases)} verified cases, {sum(counts.values())} adapter calls, "
          f"{result['milliseconds']} ms, report {args.output}")


if __name__ == "__main__":
    main()
