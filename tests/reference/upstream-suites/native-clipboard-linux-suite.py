#!/usr/bin/env python3
"""Re-run the pinned Pi 1.0.0 native Linux clipboard suite and its Rust evidence.

Both sides use real displays, never command mocks:

* the original `packages/tui/test/native-clipboard-linux.test.ts` runs with
  `node --test` against private Xvfb servers, real `xclip` writes and the pinned
  `clipboard-x11-test.c` selection owner;
* `tests/clipboard_native_linux.rs` runs with
  `PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1`, so a missing `cc`/Xvfb/xclip/XCB
  dependency fails instead of skipping, and it compiles the vendored, verbatim
  copy of the same C fixture.

No case is counted unless the source suite reported it as passed with zero
skips, the Rust acceptance run reported the named test as passed with the
expected exact test counts, and the evidence file still exists. The reviewed
dispositions below are per source literal; generated (`${...}`) cases are
listed separately. Rows with no Rust-observable equivalent are `blocked` with a
reason and are counted as open, not as parity.

Linux only. The canonical runner (`tests/reference/run-reviewed-suites.py`)
refuses to count reports whose `platform` does not match the host, so on macOS
or Windows this suite contributes zero.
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
import time
from pathlib import Path

PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/tui/test/native-clipboard-linux.test.ts"
LABEL = "S88ef001556"
PLATFORM = "linux"
REPORTS = Path("tests/reference/upstream-suites")
SUITE_SHA256 = "22b36f35cd4427ebeecaa5edebcfe920a9800ccb8b48a9c822db5f85c8f373f8"
VENDORED = {
    "packages/tui/test/fixtures/clipboard-x11-test.c":
        ("tests/fixtures/upstream-tui/test/fixtures/clipboard-x11-test.c",
         "31ec958a65ccbac9d80fb58e15d95402baf04880e718b505de8671c29ba2398e"),
    "packages/tui/native/linux/src/linux-platform-x11.c":
        ("tests/fixtures/upstream-tui/native/linux/src/linux-platform-x11.c",
         "4b355976f1e40c087a606689e218e9e2eb39b9caeb6c7318938ab1f9434759e7"),
}
RUST_TEST = "clipboard_native_linux"
RUST_PASSED = 15
RUST_IGNORED = 1
RUST_TESTS = [
    # Unit tests compiled into the acceptance test crate.
    "clipboard_native_linux::tests::incremental_selection_accepts_the_limit_and_rejects_the_next_byte",
    "clipboard_native_linux::tests::validates_incremental_property_metadata_before_accumulating",
    "clipboard_native_linux::tests::parses_display_addresses",
    "clipboard_native_linux::tests::decodes_string_targets_as_latin1",
    "clipboard_command::tests::inherited_stdout_respects_the_deadline",
    # Real-display acceptance tests.
    "empty_selections_and_text_only_selections_have_no_image",
    "native_available_requires_display",
    "rejects_oversized_incremental_selections_and_reads_the_next_owner",
    "reads_utf8_latin1_and_large_incremental_text_and_images",
    "reads_utf8_string_when_targets_is_refused",
    "stalled_connection_setup_is_unavailable_within_the_deadline",
    "transfer_timeout_and_disconnect_are_errors_within_the_deadline",
    "invalid_incremental_metadata_is_an_error_and_the_next_read_recovers",
    "partial_incremental_transfer_times_out_and_the_next_read_recovers",
    "wayland_external_commands_read_private_selections_without_native_x11",
]
RUST_IGNORED_TEST = "read_selection_child"

BLOCKED_WORKER = (
    "The three modes run test/fixtures/clipboard-worker-test.cjs with "
    "UV_THREADPOOL_SIZE=2 and assert the C worker printed 'passed' after concurrent "
    "reads, process exit and worker exit, using the fixture's tracked-allocation "
    "counters. The Rust port has no N-API addon, Node worker pool or "
    "UV_THREADPOOL_SIZE: reads are synchronous calls bounded by the 2s deadline and "
    "50MiB cap. Concurrency, teardown and allocation-cleanliness counters have no "
    "Rust equivalent to execute, so the row stays open."
)
BLOCKED_CLEANUP = (
    "The upstream case runs `x11-test text|image`, i.e. the C helper compiled with "
    "tracked realloc/free counters over linux-platform-x11.c, and asserts 'clean' "
    "after invalid INCR metadata, so it measures the C helper's own heap. The Rust "
    "port never links that C code; its frees are Rust ownership. "
    "invalid_incremental_metadata_is_an_error_and_the_next_read_recovers covers the "
    "error and the recovery, but the memory-cleanliness claim itself has no Rust "
    "counter to execute and stays open."
)

BLOCKED_RESPONSIVENESS = (
    "The Rust child-process checks verify the X11 outcome, deadline and recovery. "
    "The original clipboard-reader.cjs also requires its own event loop to tick "
    "during I/O. The Rust CLI must demonstrate responsive input while the same "
    "native clipboard read is pending."
)

CASES = [
    {
        "line": 113,
        "title": "validates X11 incremental property metadata before accumulating bytes",
        "status": "verified",
        "evidence": (
            "src/clipboard_native_linux.rs::tests::"
            "validates_incremental_property_metadata_before_accumulating"
        ),
        "check": (
            "The pinned C fixture's `metadata` mode and the Rust unit test replay the "
            "same append_property chunks: two valid ATOM/32/1 chunks accumulate to 8 "
            "bytes and 2 items; a wrong format, wrong type, short chunk and wrong "
            "terminating format are rejected while the accumulated bytes survive, and "
            "the matching 32-bit terminator is accepted. The Rust acceptance run also "
            "compiles the vendored verbatim fixture and asserts `validated`."
        ),
    },
    {
        "line": 118,
        "title": "bounds private clipboard work and preserves cleanup: ${mode}",
        "status": "blocked",
        "reason": BLOCKED_WORKER,
    },
    {
        "line": 129,
        "title": "keeps JS responsive during stalled X11 connection setup: ${method}",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "stalled_connection_setup_is_unavailable_within_the_deadline"
        ),
        "check": (
            "A TCP server accepts the X11 setup request and never replies. Both the "
            "text and the image read return unavailable (Ok(None)) in under 3.5s, and "
            "the stalled server observes both connections arrive and then close, "
            "matching the upstream assertions {ok:true, unavailable:true}, "
            "connections > 0 and sockets.size == 0. The suite also asserts JS timer "
            "ticks; that part is Node-only (the Rust reader is synchronous) and is not "
            "claimed, the deadline-bounded return is the Rust-observable equivalent."
        ),
    },
    {
        "line": 159,
        "title": "decodes X11 STRING as Latin-1",
        "status": "verified",
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "reads_utf8_latin1_and_large_incremental_text_and_images"
        ),
        "check": (
            "Writes the same `café £ÿ` latin1 bytes as an xclip STRING selection and "
            "reads the same string back as text; the STRING target is decoded as "
            "Latin-1 (also asserted directly by "
            "src/clipboard_native_linux.rs::tests::decodes_string_targets_as_latin1)."
        ),
    },
    {
        "line": 172,
        "title": "reads UTF8_STRING when X11 TARGETS is refused",
        "status": "verified",
        "evidence": "tests/clipboard_native_linux.rs::reads_utf8_string_when_targets_is_refused",
        "check": (
            "Runs the same vendored `x11-test direct-text` owner, which refuses "
            "TARGETS, and expects `café 日本語`; the Rust reader falls back to "
            "UTF8_STRING for text."
        ),
    },
    {
        "line": 180,
        "title": "returns null for empty X11 clipboards and text-only selections",
        "status": "verified",
        "evidence": "tests/clipboard_native_linux.rs::empty_selections_and_text_only_selections_have_no_image",
        "check": (
            "An empty display returns no text and no image, and a selection owned by "
            "an xclip UTF8_STRING writer still returns no image."
        ),
    },
    {
        "line": 193,
        "title": "preserves X11 Unicode and incremental text/image transfers",
        "status": "verified",
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "reads_utf8_latin1_and_large_incremental_text_and_images"
        ),
        "check": (
            "Reads UTF-8 `café 日本語`, a 4MiB UTF8_STRING INCR text and a 4MiB "
            "image/png INCR image and compares every byte (the upstream case compares "
            "length and sha256 of the same byte patterns: 120 and 123 fills)."
        ),
    },
    {
        "line": 214,
        "title": "reports X11 transfer ${mode} as an exception, not an unavailable display",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "transfer_timeout_and_disconnect_are_errors_within_the_deadline"
        ),
        "check": (
            "An idle selection owner times out and killing the X11 server mid-transfer "
            "disconnects. Both report the helper's transfer error containing "
            "'X11 clipboard' instead of an unavailable display, within the shared 3.5s "
            "deadline."
        ),
    },
    {
        "line": 230,
        "title": "frees partially received X11 ${content} after invalid metadata",
        "status": "blocked",
        "reason": BLOCKED_CLEANUP,
    },
    {
        "line": 237,
        "title": "times out stalled X11 ${content} after a partial transfer without blocking JS",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "partial_incremental_transfer_times_out_and_the_next_read_recovers"
        ),
        "check": (
            "The same `x11-test partial` owner starts an INCR transfer and stalls. For "
            "both text and image the read returns the X11 clipboard transfer error "
            "within 3.5s, and a following xclip owner reads back exactly, matching the "
            "upstream error and deadline assertions."
        ),
    },
]

GENERATED = [
    {
        "fullName": "native Linux clipboard bounds private clipboard work and preserves cleanup: concurrent",
        "status": "blocked",
        "reason": BLOCKED_WORKER,
    },
    {
        "fullName": "native Linux clipboard bounds private clipboard work and preserves cleanup: process-exit",
        "status": "blocked",
        "reason": BLOCKED_WORKER,
    },
    {
        "fullName": "native Linux clipboard bounds private clipboard work and preserves cleanup: worker-exit",
        "status": "blocked",
        "reason": BLOCKED_WORKER,
    },
    {
        "fullName": "native Linux clipboard keeps JS responsive during stalled X11 connection setup: getText",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "stalled_connection_setup_is_unavailable_within_the_deadline"
        ),
    },
    {
        "fullName": "native Linux clipboard keeps JS responsive during stalled X11 connection setup: getImage",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "stalled_connection_setup_is_unavailable_within_the_deadline"
        ),
    },
    {
        "fullName": "native Linux clipboard reports X11 transfer disconnect as an exception, not an unavailable display",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "transfer_timeout_and_disconnect_are_errors_within_the_deadline"
        ),
    },
    {
        "fullName": "native Linux clipboard reports X11 transfer timeout as an exception, not an unavailable display",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "transfer_timeout_and_disconnect_are_errors_within_the_deadline"
        ),
    },
    {
        "fullName": "native Linux clipboard frees partially received X11 text after invalid metadata",
        "status": "blocked",
        "reason": BLOCKED_CLEANUP,
    },
    {
        "fullName": "native Linux clipboard frees partially received X11 image after invalid metadata",
        "status": "blocked",
        "reason": BLOCKED_CLEANUP,
    },
    {
        "fullName": "native Linux clipboard times out stalled X11 text after a partial transfer without blocking JS",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "partial_incremental_transfer_times_out_and_the_next_read_recovers"
        ),
    },
    {
        "fullName": "native Linux clipboard times out stalled X11 image after a partial transfer without blocking JS",
        "status": "blocked",
        "reason": BLOCKED_RESPONSIVENESS,
        "evidence": (
            "tests/clipboard_native_linux.rs::"
            "partial_incremental_transfer_times_out_and_the_next_read_recovers"
        ),
    },
]
EXPECTED_CASES = 16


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


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def extract_cases(source: Path):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from reconcile_upstream_cases import extract_cases as extract

    return extract(source)


def parse_tap(output: str):
    counts = {}
    for label in ("tests", "pass", "fail", "skipped"):
        match = re.search(rf"^# {label} (\d+)$", output, re.MULTILINE)
        counts[label] = int(match.group(1)) if match else 0
    row = re.compile(r"^ {4}(not )?ok \d+ - (.+?)(?: # (SKIP|TODO).*)?$")
    passed, failed, skipped = set(), set(), set()
    for line in output.splitlines():
        match = row.match(line)
        if not match:
            continue
        name = match.group(2).strip()
        if match.group(1):
            failed.add(name)
        elif match.group(3) == "SKIP":
            skipped.add(name)
        else:
            passed.add(name)
    return counts, passed, failed, skipped


def parse_rust(output: str):
    match = re.search(
        r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored",
        output,
        re.MULTILINE,
    )
    if not match:
        return None, {}
    counts = {
        "passed": int(match.group(1)),
        "failed": int(match.group(2)),
        "ignored": int(match.group(3)),
    }
    results = {}
    for line in output.splitlines():
        row = re.match(r"^test (\S+) \.\.\. (ok|ignored|FAILED)", line)
        if row:
            results[row.group(1)] = row.group(2)
    return counts, results


def write_report(path: Path, report: dict):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(f".{os.getpid()}.tmp")
    temporary.write_text(json.dumps(report, indent=2) + "\n")
    temporary.replace(path)


def fail(message: str, output: str | None = None):
    if output:
        print(output)
    raise SystemExit(message)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="pinned Pi git checkout")
    parser.add_argument("--repo", type=Path, default=Path("."), help="Rust checkout")
    parser.add_argument(
        "--output",
        type=Path,
        default=Path("target") / "upstream-suites" / f"{LABEL}.json",
        help="report destination; defaults outside the checked-in tree",
    )
    args = parser.parse_args()

    if sys.platform != PLATFORM:
        print(f"skipped: {SUITE} is Linux-only (host is {sys.platform})")
        return 0

    started = time.monotonic()
    upstream = args.upstream.resolve(strict=True)
    repo = args.repo.resolve(strict=True)
    source = upstream / SUITE
    if not source.is_file():
        fail(f"missing upstream suite {source}")

    revision = subprocess.check_output(
        ["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True
    ).strip()
    if revision != PIN:
        fail(f"upstream is {revision}, expected {PIN}")
    if sha256(source) != SUITE_SHA256:
        fail(f"{SUITE} does not match the pinned source hash")

    fixtures = {}
    for upstream_path, (vendored, expected) in VENDORED.items():
        pinned_hash = sha256(upstream / upstream_path)
        vendored_hash = sha256(repo / vendored)
        if pinned_hash != expected or vendored_hash != expected:
            fail(f"{upstream_path} is not the pinned fixture (vendored copy differs)")
        fixtures[upstream_path] = {"sha256": pinned_hash, "vendored": vendored}

    cases_meta = extract_cases(source)
    if sorted((title, line) for title, line in cases_meta) != sorted(
        (case["title"], case["line"]) for case in CASES
    ):
        fail("the pinned suite's literal cases no longer match the reviewed dispositions")

    missing_tools = [
        tool for tool in ("node", "cc", "Xvfb", "xclip", "pkg-config")
        if shutil.which(tool) is None
    ]
    pkg_config = subprocess.run(
        ["pkg-config", "--exists", "xcb"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    if missing_tools or pkg_config.returncode != 0:
        fail(
            "missing display dependencies: "
            + ", ".join(missing_tools + ([] if pkg_config.returncode == 0 else ["pkg-config xcb"]))
        )

    oracle_command = ["node", "--test", "--test-reporter=tap", SUITE]
    oracle, oracle_seconds = run(oracle_command, upstream)
    counts, passed, failed, skipped = parse_tap(oracle.stdout)
    if oracle.returncode != 0 or counts["fail"] or failed:
        fail("the original suite did not pass", oracle.stdout)
    if counts["skipped"] or skipped:
        fail(
            f"the original suite skipped cases ({counts['skipped']} counted, "
            f"{sorted(skipped)})",
            oracle.stdout,
        )
    if counts["tests"] != EXPECTED_CASES or counts["pass"] != EXPECTED_CASES:
        fail(
            f"the original suite ran {counts['tests']} tests / {counts['pass']} passes, "
            f"expected {EXPECTED_CASES}",
            oracle.stdout,
        )

    expected_titles = {case["title"] for case in CASES}
    expanded = {
        row["fullName"].removeprefix("native Linux clipboard ")
        for row in GENERATED
    }
    # Templated literals are registered by their expansions (${mode}, ${method},
    # ${content}); every other literal must register under its own title.
    templated = {title for title in expected_titles if "${" in title}
    expected_registrations = (expected_titles - templated) | expanded
    if len(templated) + len(expanded) != EXPECTED_CASES:
        fail(
            f"dispositions cover {len(templated)} templated literals and "
            f"{len(expanded)} expansions, expected {EXPECTED_CASES} registrations"
        )
    unregistered = sorted(expected_registrations - passed)
    if unregistered:
        fail(f"source cases did not register as passed: {unregistered}", oracle.stdout)
    if passed != expected_registrations:
        fail(
            f"unexpected source case registrations: "
            f"{sorted(passed ^ expected_registrations)}",
            oracle.stdout,
        )

    env = os.environ.copy()
    env["PI_CLIPBOARD_ACCEPTANCE_REQUIRED"] = "1"
    rust_command = ["cargo", "test", "--locked", "--test", RUST_TEST]
    rust, rust_seconds = run(rust_command, repo, env)
    rust_counts, rust_results = parse_rust(rust.stdout)
    if rust.returncode != 0 or rust_counts is None:
        fail("the Rust acceptance test did not pass", rust.stdout)
    if "skipped Linux clipboard acceptance test" in rust.stdout:
        fail("the Rust acceptance test skipped a display case", rust.stdout)
    if (
        rust_counts["passed"] != RUST_PASSED
        or rust_counts["failed"] != 0
        or rust_counts["ignored"] != RUST_IGNORED
        or rust_results.get(RUST_IGNORED_TEST) != "ignored"
    ):
        fail(f"unexpected Rust acceptance counts {rust_counts}", rust.stdout)
    not_passed = sorted(name for name in RUST_TESTS if rust_results.get(name) != "ok")
    if not_passed:
        fail(f"Rust acceptance tests did not pass: {not_passed}", rust.stdout)

    for case in CASES + GENERATED:
        if case["status"] == "verified" and not (repo / case["evidence"].split("::")[0]).is_file():
            fail(f"missing evidence file for {case.get('title', case.get('fullName'))}")

    cases = []
    for case in CASES:
        row = {"line": case["line"], "title": case["title"], "status": case["status"]}
        if case["status"] == "verified":
            row["evidence"] = case["evidence"]
            row["check"] = case["check"]
        else:
            row["reason"] = case["reason"]
        cases.append(row)

    verified = sum(case["status"] == "verified" for case in cases)
    blocked = sum(case["status"] == "blocked" for case in cases)
    report = {
        "suite": SUITE,
        "pin": PIN,
        "label": LABEL,
        "platform": PLATFORM,
        "suite_sha256": SUITE_SHA256,
        "command": (
            "python3 tests/reference/upstream-suites/native-clipboard-linux-suite.py "
            "--upstream <pinned-checkout> --repo . "
            f"--output target/upstream-suites/{LABEL}.json"
        ),
        "argv": [
            "{python}",
            "tests/reference/upstream-suites/native-clipboard-linux-suite.py",
            "--upstream",
            "{upstream}",
            "--repo",
            ".",
            "--output",
            f"target/upstream-suites/{LABEL}.json",
        ],
        "seconds": round(time.monotonic() - started, 3),
        "oracle": {
            "command": " ".join(oracle_command),
            "seconds": oracle_seconds,
            "tests": counts["tests"],
            "pass": counts["pass"],
            "fail": counts["fail"],
            "skipped": counts["skipped"],
        },
        "rust": {
            "command": "PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1 " + " ".join(rust_command),
            "seconds": rust_seconds,
            **rust_counts,
            "ignored_test": RUST_IGNORED_TEST,
        },
        "fixtures": fixtures,
        "platform_notes": [
            "Both runs need a real X server: the suite starts private Xvfb displays and "
            "writes selections with real xclip or the pinned C owner; the Rust run does "
            "the same with PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1 so missing dependencies "
            "fail instead of skipping.",
            "The original reader fixture also asserts JS event-loop ticks while the "
            "native read is pending. The Rust reader is synchronous, so only the "
            "deadline-bounded result is comparable there and that is what the mapped "
            "Rust tests assert.",
            "One earlier oracle run on a loaded host failed only that upstream tick "
            "assertion (15/16); a clean rerun passed 16/16 with zero skips. The driver "
            "requires a clean 16/16 run each time.",
        ],
        "cases": cases,
        "generated_cases": GENERATED,
        "summary": {
            "total": len(cases),
            "verified": verified,
            "blocked": blocked,
            "divergent": 0,
            "ts_only": 0,
            "generated_total": len(GENERATED),
            "generated_verified": sum(row["status"] == "verified" for row in GENERATED),
            "generated_blocked": sum(row["status"] == "blocked" for row in GENERATED),
        },
    }
    output = args.output if args.output.is_absolute() else repo / args.output
    write_report(output, report)
    print(json.dumps(report["summary"], indent=2))
    print(f"wrote {output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
