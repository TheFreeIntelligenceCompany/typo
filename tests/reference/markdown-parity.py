#!/usr/bin/env python3
"""Legacy Markdown parity driver retained as focused regression coverage.

The authoritative D3 comparison is `tests/reference/markdown-suite.py`, which
runs the unmodified upstream suite twice and replays its original assertions on
production Rust rows (including the real TUI/xterm modules). This earlier
driver compares against a hand-written Rust case list instead; it is not the
source of the report verdicts.

Usage:
  python3 tests/reference/markdown-parity.py \
      --upstream /tmp/pi-v100-tag-current \
      --worktree . \
      [--output /tmp/markdown-parity-legacy.json]
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import time
from pathlib import Path


SUITE = "packages/tui/test/markdown.test.ts"
KINDS = {"0": "core", "1": "latex", "2": "callback", "3": "xterm-only"}


def revision(path: Path) -> str:
    return subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=path,
        check=True,
        text=True,
        capture_output=True,
    ).stdout.strip()


def parse_tap(text: str) -> list[dict]:
    lines = text.splitlines()
    stack: list[tuple[int, str]] = []
    cases: list[dict] = []
    for index, line in enumerate(lines):
        match = re.match(r"^(\s*)# Subtest: (.*)$", line)
        if match:
            indent = len(match.group(1))
            while stack and stack[-1][0] >= indent:
                stack.pop()
            stack.append((indent, match.group(2)))
            continue
        match = re.match(r"^\s*(not ok|ok) \d+ - (.*)$", line)
        if not match:
            continue
        status = "pass" if match.group(1) == "ok" else "fail"
        title = match.group(2)
        block = "\n".join(lines[index + 1 : index + 12])
        type_match = re.search(r"type: '(test|suite)'", block)
        if not type_match or type_match.group(1) != "test":
            continue
        group = stack[-2][1] if len(stack) >= 2 else stack[-1][1]
        cases.append({"group": group, "title": title, "upstream": status})
    return cases


def parse_rust(text: str) -> tuple[list[dict], int | None]:
    cases: list[dict] = []
    elapsed = None
    for line in text.splitlines():
        parts = line.split("\t")
        if parts[0] == "CASE" and len(parts) >= 6:
            cases.append(
                {
                    "kind": KINDS.get(parts[1], parts[1]),
                    "group": parts[2],
                    "title": parts[3],
                    "rust": "pass" if parts[4] == "PASS" else "fail",
                    "detail": parts[5],
                }
            )
        elif parts[0] == "SUMMARY":
            match = re.search(r"elapsed_ms=(\d+)", line)
            if match:
                elapsed = int(match.group(1))
    return cases, elapsed


def source_lines(path: Path, titles: list[str]) -> dict[str, int | None]:
    lines = path.read_text().splitlines()
    found: dict[str, int | None] = {}
    for title in titles:
        found[title] = next(
            (number for number, line in enumerate(lines, 1) if f'it("{title}"' in line),
            None,
        )
    return found


def parity_lines(path: Path, titles: list[str]) -> dict[str, int | None]:
    lines = path.read_text().splitlines()
    found: dict[str, int | None] = {}
    for title in titles:
        found[title] = next(
            (number for number, line in enumerate(lines, 1) if f'title: "{title}"' in line),
            None,
        )
    return found


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--worktree", type=Path, default=Path("."))
    parser.add_argument("--output", type=Path)
    parser.add_argument(
        "--target-dir",
        type=Path,
        help="Cargo target directory (default: <queue>/target/D3)",
    )
    args = parser.parse_args()
    upstream = args.upstream.resolve()
    worktree = args.worktree.resolve()
    target = args.target_dir or worktree.parent / "target" / "D3"

    started = time.monotonic()

    node_started = time.monotonic()
    node = subprocess.run(
        ["node", "--test", "--test-reporter=tap", SUITE],
        cwd=upstream,
        text=True,
        capture_output=True,
    )
    node_elapsed = int((time.monotonic() - node_started) * 1000)
    upstream_cases = parse_tap(node.stdout)

    rust_started = time.monotonic()
    environment = dict(os.environ)
    environment.update(
        {
            "CARGO_TARGET_DIR": str(target),
            "CARGO_INCREMENTAL": "0",
            "CARGO_BUILD_JOBS": "4",
        }
    )
    rust = subprocess.run(
        [
            "cargo",
            "test",
            "--bin",
            "pi-port",
            "markdown::parity",
            "--",
            "--nocapture",
        ],
        cwd=worktree,
        text=True,
        capture_output=True,
        env=environment,
    )
    rust_elapsed = int((time.monotonic() - rust_started) * 1000)
    rust_cases, rust_reported_elapsed = parse_rust(rust.stdout + rust.stderr)

    by_title = {case["title"]: case for case in rust_cases}
    repeated = len(rust_cases) - len(by_title)
    titles = [case["title"] for case in upstream_cases]
    upstream_locations = source_lines(upstream / SUITE, titles)
    rust_locations = parity_lines(worktree / "src/interactive/markdown/parity.rs", titles)

    cases = []
    for case in upstream_cases:
        rust_case = by_title.get(case["title"])
        if rust_case is None:
            verdict = "missing-rust-case"
        elif case["upstream"] == "pass" and rust_case["rust"] == "pass":
            verdict = "verified"
        elif case["upstream"] == "pass" and rust_case["rust"] == "fail":
            verdict = "divergence"
        elif case["upstream"] == "fail" and rust_case["rust"] == "pass":
            verdict = "rust-only-pass"
        else:
            verdict = "shared-failure"
        item = {
            "group": case["group"],
            "title": case["title"],
            "kind": rust_case["kind"] if rust_case else "missing",
            "upstream": case["upstream"],
            "rust": rust_case["rust"] if rust_case else "missing",
            "verdict": verdict,
            "upstream_source": {
                "file": SUITE,
                "line": upstream_locations.get(case["title"]),
            },
            "rust_source": {
                "file": "src/interactive/markdown/parity.rs",
                "line": rust_locations.get(case["title"]),
            },
        }
        if rust_case and rust_case["detail"]:
            item["detail"] = rust_case["detail"]
        cases.append(item)

    verdicts: dict[str, int] = {}
    for item in cases:
        verdicts[item["verdict"]] = verdicts.get(item["verdict"], 0) + 1

    report = {
        "assignment": "D3",
        "suite": SUITE,
        "upstream_revision": revision(upstream),
        "worktree_revision": revision(worktree),
        "node_version": subprocess.run(
            ["node", "--version"], text=True, capture_output=True
        ).stdout.strip(),
        "commands": {
            "upstream": ["node", "--test", "--test-reporter=tap", SUITE],
            "rust": [
                "cargo",
                "test",
                "--bin",
                "pi-port",
                "markdown::parity",
                "--",
                "--nocapture",
            ],
        },
        "exit_codes": {"upstream": node.returncode, "rust": rust.returncode},
        "elapsed_ms": {
            "upstream": node_elapsed,
            "rust_wall": rust_elapsed,
            "rust_runner": rust_reported_elapsed,
            "total": int((time.monotonic() - started) * 1000),
        },
        "counts": {
            "upstream_cases": len(upstream_cases),
            "rust_cases": len(rust_cases),
            "duplicate_rust_titles": repeated,
            "verdicts": verdicts,
        },
        "cases": cases,
        "notes": [
            "The Rust runner mirrors upstream inputs, widths, Unicode text, theme colors, visible cells, and ANSI attributes. It is not a byte-for-byte transcript of Node rendering because the Rust renderer does not pad lines to the display width.",
            "callback cases verify the width contract only; the TypeScript render cache is deliberately absent in Rust (forward and reverse width lookups both dispatch the callback there).",
            "xterm-only cases inspect SGR state at plain-text columns. They do not model TUI viewport padding or terminal line wrapping; those are covered by the upstream VirtualTerminal run.",
            "Rust LaTeX support is a port of the upstream subset needed by this suite; unsupported expressions fall back to the trimmed raw source.",
        ],
        "rust_exit_stderr_tail": rust.stderr.splitlines()[-20:],
    }

    output = args.output or worktree / "tests/reference/upstream-suites/D3.json"
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(
        f"upstream={len(upstream_cases)} rust={len(rust_cases)} "
        f"verdicts={verdicts} total_ms={report['elapsed_ms']['total']} output={output}"
    )
    return 0 if node.returncode == 0 and rust.returncode == 0 and not repeated else 1


if __name__ == "__main__":
    raise SystemExit(main())
