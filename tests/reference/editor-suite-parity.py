#!/usr/bin/env python3
"""Replay the pinned TUI editor suite against the production Rust editor loop.

The upstream suite is imported unchanged by editor-suite-run.mjs, which records
the exact Editor calls each test makes. This driver converts those calls into
the test-only command queue in src/editor.rs and compares every observation in
one Rust test process.

Coverage note: the 26 cases that install an upstream `AutocompleteProvider`
replay its calls through `ReplayProvider`, a test-only implementation of the
`editor_completion::AutocompleteProvider` seam. They verify the Rust menu
lifecycle (triggering, debounce, abort, selection and apply) but not the
extension transport. User-facing extension completion goes through
`extensions/host.cjs` RPC instead and is covered live on a PTY by
`tests/fixtures/editor_completion.py`, run from `tests/terminal.rs`, including
custom triggers, 20 ms debounce, abort-on-edit, forced Tab, stacked wrappers
and delegation back to the slash/path provider.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import sys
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

ANSI = re.compile(r"\x1b\[[0-9;?]*[ -/]*[@-~]")
CASE = re.compile(r"^\s*(?:it|test)\(\s*([\"'])(.*?)\1")
def literal_lines(suite: Path):
    lines = {}
    for number, line in enumerate(suite.read_text().splitlines(), 1):
        match = CASE.match(line)
        if match:
            title = match.group(2).replace("\\n", " ").replace("\\'", "'")
            lines[title] = number
    return lines


def short_title(full: str) -> str:
    return full.split(" > ")[-1]


def normalize_rows(rows):
    plain = [ANSI.sub("", row) for row in rows]
    cursor = []
    for row in rows:
        spans = []
        for inverse in re.finditer(r"\x1b\[7m(.*?)\x1b\[(?:0|27)m", row):
            start = len(ANSI.sub("", row[:inverse.start()]))
            spans.append((start, ANSI.sub("", inverse.group(1))))
        cursor.append(spans)
    return plain, cursor


# Pi decomposes Thai/Lao AM at the terminal drawing boundary
# (`normalizeTerminalOutput`); upstream `render()` returns the pre-normalized
# text, so apply the same decomposition to the expected rows only. The Rust
# output must already carry the decomposed form, which keeps this check honest.
AM_DECOMPOSE = str.maketrans({"\u0e33": "\u0e4d\u0e32", "\u0eb3": "\u0ecd\u0eb2"})


def normalize_expected_rows(rows):
    return normalize_rows([row.translate(AM_DECOMPOSE) for row in rows])


def provider_bundles(events):
    bundles = {}
    current = None
    calls = {}
    for index, event in enumerate(events):
        op = event["op"]
        if op == "new":
            current = None
            calls = {}
        elif op == "setAutocompleteProvider":
            current = {
                "op": "provider",
                "triggers": event.get("triggers", []),
                "interactions": [],
            }
            bundles[index] = current
            calls = {}
        elif op == "provider_should" and current is not None:
            current["interactions"].append({
                "kind": "should",
                "lines": event["lines"],
                "line": event["line"],
                "column": event["column"],
                "result": event["result"],
            })
        elif op == "provider_call" and current is not None:
            key = (event["kind"], event["id"])
            call = {
                "kind": event["kind"],
                "lines": event["lines"],
                "line": event["line"],
                "column": event["column"],
            }
            if event["kind"] == "suggest":
                call["force"] = event["force"]
                call["result"] = None
                call["aborted"] = False
            else:
                call["item"] = event["item"]
                call["prefix"] = event["prefix"]
                call["result"] = None
            calls[key] = call
            current["interactions"].append(call)
        elif op in ("provider_result", "provider_abort") and current is not None:
            key = (event.get("kind", "suggest"), event["id"])
            call = calls.get(key)
            if call is None:
                continue
            if op == "provider_abort":
                call["aborted"] = True
            else:
                call["result"] = event["result"]
                call["aborted"] = call.get("aborted", False) or event.get("aborted", False)
    for bundle in bundles.values():
        bundle["aborts"] = sum(
            1 for interaction in bundle["interactions"] if interaction.get("aborted") is True
        )
    return bundles


INPUT_OPS = {
    "new",
    "key",
    "setText",
    "insertTextAtCursor",
    "setPaddingX",
    "addToHistory",
    "setAutocompleteProvider",
    "onSubmit",
}


def convert(exported, lines):
    cases = []
    blocked = {}
    wrap_cases = []
    for result in exported:
        full = result["name"]
        title = short_title(full)
        if result.get("skipped"):
            blocked[full] = "the instrumented upstream run skipped this case"
            continue
        events = result["events"]
        wraps = [event for event in events if event["op"] == "wordWrapLine"]
        if wraps:
            for event in wraps:
                wrap_cases.append({
                    "title": full,
                    "args": event["args"],
                    "result": event["result"],
                })
            continue
        if not events or events[0]["op"] != "new":
            blocked[full] = "the case did not construct an Editor through the instrumented path"
            continue
        bundles = provider_bundles(events)
        commands = []
        expected = []
        first = True
        last_at = 0
        for index, event in enumerate(events):
            op = event["op"]
            at = event.get("at", last_at)
            if op == "fake_tick":
                commands.append({"op": "tick", "milliseconds": event["milliseconds"]})
                last_at = at
                continue
            # JavaScript runs every handleInput call synchronously, so wall
            # time between input events is not elapsed virtual clock: timers
            # and request promises cannot run there. Only observations and
            # provider calls happen after the test yields.
            if op in INPUT_OPS:
                pass
            else:
                delta = max(0, round(at - last_at))
                if delta:
                    commands.append({"op": "tick", "milliseconds": delta})
                last_at = at
                if op == "provider_call" and not delta:
                    commands.append({"op": "tick", "milliseconds": 0})
            if op == "setAutocompleteProvider":
                commands.append(bundles[index])
            elif op == "new":
                terminal_rows = event["rows"]
                if first:
                    commands.append({"op": "height", "value": event["rows"]})
                    first = False
                else:
                    commands.append({
                        "op": "reset",
                        "width": event["width"],
                        "height": event["rows"],
                        "padding": event["padding"],
                    })
                if event.get("border_color"):
                    commands.append({"op": "border_color", **event["border_color"]})
            elif op == "key":
                commands.append({"op": "key", "data": event["data"]})
            elif op == "setText":
                commands.append({"op": "set", "text": event["text"]})
            elif op == "insertTextAtCursor":
                commands.append({"op": "insert", "text": event["text"]})
            elif op == "setPaddingX":
                commands.append({"op": "padding", "value": event["padding"]})
            elif op == "addToHistory":
                commands.append({"op": "history", "text": event["text"]})
            elif op == "onSubmit":
                continue
            elif op == "render":
                commands.append({
                    "op": "render",
                    "width": event["width"],
                    "height": terminal_rows,
                })
                plain, cursor = normalize_expected_rows(event["value"])
                # Suggestions follow the lower border in the component output.
                borders = [(i, raw) for i, raw in enumerate(event["value"]) if plain[i].startswith("─")]
                expected.append({"kind": "render", "rows": plain, "cursor": cursor, "borders": borders})
            elif op == "getText":
                commands.append({"op": "text"})
                expected.append({"kind": "text", "value": event["value"]})
            elif op == "getCursor":
                commands.append({"op": "cursor"})
                expected.append({"kind": "cursor", "value": event["value"]})
            elif op == "getLines":
                commands.append({"op": "lines"})
                expected.append({"kind": "lines", "value": event["value"]})
            elif op == "getExpandedText":
                commands.append({"op": "expanded"})
                expected.append({"kind": "expanded", "value": event["value"]})
            elif op == "isShowingAutocomplete":
                commands.append({"op": "autocomplete"})
                expected.append({"kind": "autocomplete", "value": event["value"]})
            elif op == "submitted":
                expected.append({"kind": "submitted", "value": event["text"]})
            elif op.startswith("provider_"):
                continue
            else:
                raise ValueError(f"unknown recorded editor operation {op}")
        cases.append({
            "title": full,
            "line": lines[title],
            "width": events[0]["width"],
            "padding": events[0]["padding"],
            "commands": commands,
            "expected": expected,
        })
    return cases, wrap_cases, blocked

def compare(case, snapshots, submitted):
    expected = case["expected"]
    problems = []
    snapshots = list(snapshots)
    observations = [want for want in expected if want["kind"] != "submitted"]
    if len(snapshots) != len(observations):
        problems.append(f"observed {len(snapshots)} snapshots, expected {len(observations)}")
    for index, want in enumerate(observations):
        if index >= len(snapshots):
            break
        got = snapshots[index]
        kind = want["kind"]
        if kind == "text":
            if got["text"] != want["value"]:
                problems.append(f"text[{index}] {got['text']!r} != {want['value']!r}")
        elif kind == "expanded":
            if got["expanded"] != want["value"]:
                problems.append(f"expanded[{index}] {got['expanded']!r} != {want['value']!r}")
        elif kind == "lines":
            value = got["text"].split("\n")
            if value != want["value"]:
                problems.append(f"lines[{index}] {value!r} != {want['value']!r}")
        elif kind == "cursor":
            value = got["cursor"]
            if value != want["value"]:
                problems.append(f"cursor[{index}] {value!r} != {want['value']!r}")
        elif kind == "autocomplete":
            if got.get("autocomplete") != want["value"]:
                problems.append(
                    f"autocomplete[{index}] {got.get('autocomplete')!r} != {want['value']!r}"
                )
        elif kind == "render":
            plain, cursor = normalize_rows(got["rows"])
            if plain != want["rows"]:
                detail = next(
                    (
                        f"row {row}: {have!r} != {need!r}"
                        for row, (have, need) in enumerate(zip(plain, want["rows"]))
                        if have != need
                    ),
                    f"{plain!r} != {want['rows']!r}",
                )
                problems.append(f"render[{index}] {detail}")
            for row, styled in want["borders"]:
                if row >= len(got["rows"]) or got["rows"][row] != styled:
                    problems.append(f"render[{index}] border {row} does not preserve {styled!r}")
            if cursor != want["cursor"]:
                problems.append(f"render[{index}] cursor cells {cursor!r} != {want['cursor']!r}")
    want_submitted = [want["value"] for want in expected if want["kind"] == "submitted"]
    if submitted != want_submitted:
        problems.append(f"submitted {submitted!r} != {want_submitted!r}")
    return problems


def run(command, log, env=None, cwd=None):
    began = time.monotonic()
    result = subprocess.run(
        [str(part) for part in command],
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    log.write(f"$ {' '.join(str(part) for part in command)}\n{result.stdout}\n")
    return result.returncode, result.stdout, round(time.monotonic() - began, 3)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("--suite", type=Path, required=True)
    parser.add_argument("--rust-tests", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--log", type=argparse.FileType("w"), default=sys.stdout)
    parser.add_argument(
        "--write-report",
        action="store_true",
        help="replace the recorded report after a fully verified run",
    )
    args = parser.parse_args()

    started = time.monotonic()
    suite = args.suite.resolve(strict=True)
    upstream = args.upstream.resolve(strict=True)
    repo = Path(__file__).resolve().parents[2]
    pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    lines = literal_lines(suite)
    log = args.log

    code, output, oracle_seconds = run(
        ["node", "--test", "--test-reporter=spec", suite], log, cwd=upstream
    )
    passed = re.findall(r"^ℹ pass (\d+)$", output, flags=re.MULTILINE)
    failed = re.findall(r"^ℹ fail (\d+)$", output, flags=re.MULTILINE)
    total = re.findall(r"^ℹ tests (\d+)$", output, flags=re.MULTILINE)
    if code or failed != ["0"] or not passed or not total:
        log.write("upstream suite did not pass cleanly\n")
        return 1

    with tempfile.TemporaryDirectory(prefix="pi-editor-suite-") as directory:
        directory = Path(directory)
        exported_path = directory / "exported.json"
        cases_path = directory / "cases.json"
        adapter_path = directory / "adapter.json"
        env = _inherited()
        env.update({
            "PI_EDITOR_SUITE_UPSTREAM": str(upstream),
            "PI_EDITOR_SUITE_FILE": str(suite),
            "PI_EDITOR_SUITE_OUTPUT": str(exported_path),
        })
        code, output, export_seconds = run(
            ["node", "--import", repo / "tests/reference/editor-suite-run.mjs", "-e", ""],
            log,
            env=env,
            cwd=repo,
        )
        if code:
            log.write("instrumented upstream export failed\n")
            return 1
        exported = json.loads(exported_path.read_text())
        cases, wrap_cases, blocked = convert(exported, lines)
        payload = {
            "cases": cases,
            "wrap_cases": wrap_cases,
            "output": str(adapter_path),
        }
        cases_path.write_text(json.dumps(payload))
        env = _inherited()
        env["PI_EDITOR_SUITE_CASES"] = str(cases_path)
        code, output, rust_seconds = run(
            [args.rust_tests, "editor_suite_adapter", "--", "--nocapture"],
            log,
            env=env,
            cwd=repo,
        )
        results = []
        if adapter_path.exists():
            results = json.loads(adapter_path.read_text())
        by_title = {result["title"]: result for result in results}
        wrap_by_title = {result["title"]: result for result in results if "ok" in result}

        problems = []
        statuses = {}
        for case in cases:
            result = by_title.get(case["title"], {})
            if "error" in result:
                problems.append(f"{case['title']}: {result['error']}")
                statuses[case["title"]] = (False, result["error"])
                continue
            found = compare(case, result.get("snapshots", []), result.get("submitted", []))
            if found:
                problems.extend(f"{case['title']}: {problem}" for problem in found)
            statuses[case["title"]] = (not found, "; ".join(found))
        for wrap in wrap_cases:
            result = wrap_by_title.get(wrap["title"], {})
            ok = bool(result.get("ok"))
            if not ok:
                problems.append(f"{wrap['title']}: {result.get('error', 'wrap comparison did not run')}")
            statuses[wrap["title"]] = (ok, result.get("error", "wrap comparison did not run"))
        if code:
            problems.append(f"Rust adapter exited {code}")

        report_cases = []
        for full in (result["name"] for result in exported):
            title = short_title(full)
            reason = blocked.get(full)
            if reason:
                report_cases.append({
                    "line": lines[title],
                    "title": title,
                    "status": "blocked",
                    "reason": reason,
                })
                continue
            ok, detail = statuses.get(full, (False, "case did not run"))
            if ok:
                report_cases.append({
                    "line": lines[title],
                    "title": title,
                    "status": "verified",
                    "evidence": "src/editor.rs::editor_suite_adapter",
                })
            else:
                report_cases.append({
                    "line": lines[title],
                    "title": title,
                    "status": "divergent",
                    "reason": detail or "comparison failed",
                })

        literal_titles = [case["title"] for case in report_cases]
        if Counter(literal_titles) != Counter(lines.keys()):
            missing = sorted(set(lines) - set(literal_titles))
            extra = sorted(set(literal_titles) - set(lines))
            problems.append(f"literal inventory mismatch; missing {missing}, extra {extra}")
        if len(report_cases) != int(total[0]):
            problems.append(f"reported {len(report_cases)} cases for {total[0]} upstream tests")

        report = {
            "suite": str(suite.relative_to(upstream)),
            "pin": pin,
            "command": " ".join([
                "{python}",
                "tests/reference/editor-suite-parity.py",
                "--upstream",
                "{upstream}",
                "--suite",
                "{suite}",
                "--rust-tests",
                "{rust_tests}",
                "--report",
                str(args.report),
            ]),
            "seconds": round(time.monotonic() - started, 3),
            "cases": report_cases,
            "generated_cases": [],
            "cli_comparisons": 0,
            "argv": [
                "{python}",
                "tests/reference/editor-suite-parity.py",
                "--upstream",
                "{upstream}",
                "--suite",
                "{suite}",
                "--rust-tests",
                "{rust_tests}",
                "--report",
                str(args.report),
            ],
            "rust_test_count": 1,
        }
        if args.write_report:
            args.report.write_text(json.dumps(report, indent=2) + "\n")
        else:
            try:
                recorded = json.loads(args.report.read_text())
            except (OSError, json.JSONDecodeError) as error:
                problems.append(f"recorded report is unreadable: {error}")
            else:
                def signature(value):
                    return [
                        (
                            item.get("line"),
                            item.get("title"),
                            item.get("status"),
                            item.get("evidence") or item.get("reason"),
                        )
                        for item in value.get("cases", [])
                    ]
                if signature(recorded) != signature(report):
                    problems.append(
                        "recorded report differs from this run; use --write-report "
                        "only after verifying the new outcomes"
                    )
        log.write(
            f"oracle {oracle_seconds}s, export {export_seconds}s, rust {rust_seconds}s; "
            f"{sum(case['status'] == 'verified' for case in report_cases)} verified, "
            f"{sum(case['status'] == 'blocked' for case in report_cases)} blocked, "
            f"{sum(case['status'] == 'divergent' for case in report_cases)} divergent\n"
        )
        for problem in problems:
            log.write(f"MISMATCH {problem}\n")
        if problems:
            print("\n".join(problems), file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
