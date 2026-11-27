#!/usr/bin/env python3
"""Direct fuzzy-match/filter comparison for Pi 1.0.0 and the Rust port.

Usage:
  python3 tests/reference/fuzzy-parity.py \
      --pinned /tmp/pi-v100-tag-current \
      --pi /tmp/pi-v100-darwin-reference/pi/pi \
      --rust-binary /path/to/shared-target/debug/pi-port

What it does:
  1. Runs the pinned packages/tui/test/fuzzy.test.ts with Node's test runner.
  2. Runs the Rust upstream_* adapter tests in one cargo test process. The
     adapter folds inputs like fuzzyFilter and drives production
     src/fuzzy.rs tokens() + score_tokens().
  3. Prints one line per pinned title, with source inputs in the mapping.
  4. Runs both executables over an isolated models.json fixture and compares
     --list-models filter output for exact, slash-separated and reordered
     queries.
  5. Reports elapsed setup and total time. Any missing title or output
     mismatch exits nonzero.

The Rust binary is optional; without it the unit-level comparison still runs.
No network, credentials, or provider calls are used.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

# (group, full pinned title, actual inputs, Rust test name)
CASES = [
    (
        "fuzzyMatch",
        "empty query matches everything with score 0",
        "fuzzyMatch(\"\", \"anything\")",
        "upstream_match_empty_query_matches_everything_with_score_0",
    ),
    (
        "fuzzyMatch",
        "query longer than text does not match",
        "fuzzyMatch(\"longquery\", \"short\")",
        "upstream_match_query_longer_than_text_does_not_match",
    ),
    (
        "fuzzyMatch",
        "exact match has good score",
        "fuzzyMatch(\"test\", \"test\")",
        "upstream_match_exact_match_has_good_score",
    ),
    (
        "fuzzyMatch",
        "characters must appear in order",
        "fuzzyMatch(\"abc\", \"aXbXc\"); fuzzyMatch(\"abc\", \"cba\")",
        "upstream_match_characters_must_appear_in_order",
    ),
    (
        "fuzzyMatch",
        "case insensitive matching",
        "fuzzyMatch(\"ABC\", \"abc\"); fuzzyMatch(\"abc\", \"ABC\")",
        "upstream_match_case_insensitive_matching",
    ),
    (
        "fuzzyMatch",
        "consecutive matches score better than scattered matches",
        "fuzzyMatch(\"foo\", \"foobar\") vs fuzzyMatch(\"foo\", \"f_o_o_bar\")",
        "upstream_match_consecutive_matches_score_better_than_scattered_matches",
    ),
    (
        "fuzzyMatch",
        "word boundary matches score better",
        "fuzzyMatch(\"fb\", \"foo-bar\") vs fuzzyMatch(\"fb\", \"afbx\")",
        "upstream_match_word_boundary_matches_score_better",
    ),
    (
        "fuzzyMatch",
        "matches swapped alpha numeric tokens",
        "fuzzyMatch(\"codex52\", \"gpt-5.2-codex\")",
        "upstream_match_matches_swapped_alpha_numeric_tokens",
    ),
    (
        "fuzzyFilter",
        "empty query returns all items unchanged",
        "fuzzyFilter([\"apple\",\"banana\",\"cherry\"], \"\", x => x)",
        "upstream_filter_empty_query_returns_all_items_unchanged",
    ),
    (
        "fuzzyFilter",
        "filters out non-matching items",
        "fuzzyFilter([\"apple\",\"banana\",\"cherry\"], \"an\", x => x)",
        "upstream_filter_filters_out_non_matching_items",
    ),
    (
        "fuzzyFilter",
        "sorts results by match quality",
        "fuzzyFilter([\"a_p_p\",\"app\",\"application\"], \"app\", x => x)",
        "upstream_filter_sorts_results_by_match_quality",
    ),
    (
        "fuzzyFilter",
        "prioritizes exact matches over longer prefix matches",
        "fuzzyFilter([\"clone\",\"cl\"], \"cl\", x => x)",
        "upstream_filter_prioritizes_exact_matches_over_longer_prefix_matches",
    ),
    (
        "fuzzyFilter",
        "works with custom getText function",
        "fuzzyFilter([{name:\"foo\"},{name:\"bar\"},{name:\"foobar\"}], \"foo\", x => x.name)",
        "upstream_filter_works_with_custom_get_text_function",
    ),
    (
        "fuzzyFilter",
        "matches slash-separated provider/model queries against reordered text",
        "fuzzyFilter([{id:\"gpt-5.5\",provider:\"openai-codex\"}], "
        "\"openai-codex/gpt-5.5\", m => `${m.id} ${m.provider}`)",
        "upstream_filter_matches_slash_separated_provider_model_queries_against_reordered_text",
    ),
]

ANSI = re.compile(r"\x1b\[[0-9;]*m")
NODE_RESULT = re.compile(r"^\s*([✔✖])\s+(.+?)\s+\([0-9.]+ms\)\s*$")
CARGO_RESULT = re.compile(r"^test (fuzzy::tests::\S+) \.\.\. (ok|FAILED)$")
MARK = {"\u2714": "PASS", "\u2716": "FAIL"}

MODELS = """{
  "providers": {
    "fixture": {
      "api": "openai-completions",
      "baseUrl": "http://127.0.0.1:9/v1",
      "apiKey": "fixture",
      "models": [
        {"id": "a_p_p"},
        {"id": "app"},
        {"id": "application"},
        {"id": "x-123beta"},
        {"id": "beta123"}
      ]
    }
  }
}
"""

QUERIES = [
    "",
    "app",
    "cl",
    "beta123 / fixture",
    "/ FiXtUrE / beta123 /",
    "beta123/fixture",
    "x-123beta/fixture",
]


def run(command: list[str], cwd: Path, env: dict[str, str] | None = None) -> tuple[subprocess.CompletedProcess, float]:
    started = time.monotonic()
    proc = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        timeout=1800,
    )
    return proc, time.monotonic() - started


def normalize(text: str) -> str:
    return "\n".join(line.rstrip() for line in ANSI.sub("", text).splitlines() if line.strip())


def direct_compare(pi: Path, rust: Path) -> tuple[int, int, list[str]]:
    passed = 0
    failed = 0
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="pi-fuzzy-parity-") as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()
        (agent / "models.json").write_text(MODELS)
        env = {
            "PATH": os.environ.get("PATH", ""),
            "HOME": tmp,
            "PI_CODING_AGENT_DIR": str(agent),
            "PI_OFFLINE": "1",
        }
        for query in QUERIES:
            expected, _ = run([str(pi), "--offline", "--list-models", query], root, env)
            actual, _ = run([str(rust), "--offline", "--list-models", query], root, env)
            want = normalize(expected.stdout)
            got = normalize(actual.stdout)
            if expected.returncode == actual.returncode == 0 and want == got:
                passed += 1
                print(f"  PASS executable --list-models {query!r}")
            else:
                failed += 1
                failures.append(f"--list-models {query!r}")
                print(f"  FAIL executable --list-models {query!r}")
                print(f"    pi   (exit {expected.returncode}): {want!r}")
                print(f"    rust (exit {actual.returncode}): {got!r}")
    return passed, failed, failures


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--pinned", type=Path, default=Path("/tmp/pi-v100-tag-current"))
    parser.add_argument("--pi", type=Path, default=Path("/tmp/pi-v100-darwin-reference/pi/pi"))
    parser.add_argument("--rust-binary", type=Path, default=None)
    parser.add_argument("--rust-test-binary", type=Path, help="prebuilt cargo test --bin pi-port executable")
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args()

    started = time.monotonic()
    pinned_test = args.pinned / "packages/tui/test/fuzzy.test.ts"
    if not pinned_test.is_file():
        print(f"missing pinned test: {pinned_test}", file=sys.stderr)
        return 2

    print(f"Pinned test: {pinned_test}")
    node, node_elapsed = run(
        ["node", "--test", "--test-reporter=spec", str(pinned_test)],
        args.pinned,
    )
    print(f"Upstream node --test: exit {node.returncode} in {node_elapsed:.2f}s")
    upstream: dict[str, str] = {}
    for line in node.stdout.splitlines():
        match = NODE_RESULT.match(line)
        if match:
            upstream[match.group(2)] = MARK.get(match.group(1), "FAIL")
    missing_upstream = [title for _, title, _, _ in CASES if title not in upstream]
    for title in missing_upstream:
        print(f"  MISSING upstream title: {title}")

    cargo_elapsed = 0.0
    rust_runtime = 0.0
    rust: dict[str, str] = {}
    cargo_ok = False
    if node.returncode == 0 and not missing_upstream:
        test_args = ["fuzzy::tests::upstream_", "--test-threads=1", "--nocapture"]
        if args.rust_test_binary:
            command = [str(args.rust_test_binary.resolve()), *test_args]
        else:
            command = ["cargo", "test", "--locked", "--bin", "pi-port", test_args[0], "--", *test_args[1:]]
        cargo, cargo_elapsed = run(command, args.repo)
        print(f"Rust cargo test (setup + run): exit {cargo.returncode} in {cargo_elapsed:.2f}s")
        parse_start = time.monotonic()
        for line in cargo.stdout.splitlines():
            match = CARGO_RESULT.match(line)
            if match:
                name = match.group(1).rsplit("::", 1)[-1]
                rust[name] = "PASS" if match.group(2) == "ok" else "FAIL"
        rust_runtime = time.monotonic() - parse_start
        cargo_ok = cargo.returncode == 0
        if not cargo_ok:
            # Failure lines are printed as "test <name> ... FAILED" too, so the
            # table still shows which case failed. Keep cargo's diagnostics.
            print(cargo.stdout[-4000:], file=sys.stderr)

    print("\nPer-title coverage")
    unresolved: list[str] = []
    passed = 0
    for group, title, inputs, rust_name in CASES:
        left = upstream.get(title, "MISSING")
        right = rust.get(rust_name, "SKIPPED" if not rust else "MISSING")
        ok = left == right == "PASS"
        if ok:
            passed += 1
        else:
            unresolved.append(title)
        print(f"  {group:12} {left:7} {right:7} {title}")
        print(f"  {'':12} inputs: {inputs}")
    print(f"  covered: {passed}/{len(CASES)} pinned titles")

    exe_passed = exe_failed = 0
    if args.rust_binary is not None:
        if args.pi.is_file() and args.rust_binary.is_file():
            print("\nExecutable filter comparison (isolated models.json fixture)")
            exe_passed, exe_failed, failures = direct_compare(args.pi.resolve(), args.rust_binary.resolve())
            unresolved.extend(failures)
        else:
            unresolved.append(f"missing executable: {args.pi} or {args.rust_binary}")
    else:
        print("\nSkipping executable comparison (pass --rust-binary)")

    elapsed = time.monotonic() - started
    print("\nTiming")
    print(f"  upstream setup+run: {node_elapsed:.2f}s")
    print(f"  rust setup+run:     {cargo_elapsed:.2f}s (parsed in {rust_runtime:.3f}s)")
    print(f"  total wall:         {elapsed:.2f}s")
    print(f"  unresolved:         {len(unresolved)}")
    for case in unresolved:
        print(f"    - {case}")
    return 0 if not unresolved and node.returncode == 0 and cargo_ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
