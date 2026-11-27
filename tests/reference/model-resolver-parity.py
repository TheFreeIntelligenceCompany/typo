#!/usr/bin/env python3
"""Compare Pi 1.0.0's TypeScript model resolver with the Rust production resolver.

The resolver comparison is data-driven: the Rust side is
`src/model_resolver_cases.rs`, the TypeScript side is
`tests/reference/model-resolver-probe.mjs`, and this script diffs their normalized
output for every case in `tests/fixtures/model-resolver-cases.json`.

A second, executable comparison starts both the pinned CLI and the Rust binary in
RPC mode with isolated synthetic `models.json`/`auth.json` fixtures. It never
performs a provider request; `--offline` plus `PI_OFFLINE=1` keep transports out.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from collections import OrderedDict
from datetime import datetime, timezone
from pathlib import Path

ANSI = re.compile(r"\x1b\[[0-9;]*m")
def run(cmd, cwd, timeout, env=None):
    return subprocess.run(
        cmd, cwd=cwd, timeout=timeout, capture_output=True, text=True, env=env
    )


def strip_ansi(value):
    return ANSI.sub("", value)


def json_equal(a, b):
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(json_equal(a[key], b[key]) for key in a)
    if isinstance(a, list):
        return len(a) == len(b) and all(json_equal(x, y) for x, y in zip(a, b))
    return a == b


def first_mismatch(a, b, path="$"):
    if type(a) is not type(b):
        return f"{path}: type {type(a).__name__} != {type(b).__name__}"
    if isinstance(a, dict):
        if a.keys() != b.keys():
            return f"{path}: keys {sorted(a)} != {sorted(b)}"
        for key in a:
            mismatch = first_mismatch(a[key], b[key], f"{path}.{key}")
            if mismatch:
                return mismatch
        return None
    if isinstance(a, list):
        if len(a) != len(b):
            return f"{path}: length {len(a)} != {len(b)}"
        for index, (x, y) in enumerate(zip(a, b)):
            mismatch = first_mismatch(x, y, f"{path}[{index}]")
            if mismatch:
                return mismatch
        return None
    return None if a == b else f"{path}: {a!r} != {b!r}"


def mark(status):
    return {
        "passed": "PASS",
        "failed": "FAILED",
        "EXCEPTION": "EXCEPTION",
        "EXCLUDED": "EXCLUDED",
        "PASS": "PASS",
        "FAIL": "FAIL",
    }.get(status, status)


def load_upstream_suite(upstream_root, temp_dir):
    output = Path(temp_dir) / "model-resolver-vitest.json"
    package = upstream_root / "packages/coding-agent"
    result = run(
        [
            "npx",
            "vitest",
            "--run",
            "test/model-resolver.test.ts",
            "--reporter=json",
            f"--outputFile={output}",
        ],
        package,
        300,
    )
    if result.returncode or not output.exists():
        raise RuntimeError(
            "upstream Vitest failed or did not produce JSON\n"
            f"stdout:\n{result.stdout[-2000:]}\nstderr:\n{result.stderr[-2000:]}"
        )
    data = json.loads(output.read_text())
    return {
        assertion["fullName"]: assertion["status"]
        for assertion in data["testResults"][0]["assertionResults"]
    }


def rust_marker_results(stdout):
    results = []
    marker = "MODEL_RESOLVER_CASE "
    for line in stdout.splitlines():
        index = line.find(marker)
        if index != -1:
            results.append(json.loads(line[index + len(marker) :]))
    return results


def fixture_models():
    def model(provider, id, name, reasoning):
        return {
            "provider": provider,
            "id": id,
            "name": name,
            "reasoning": reasoning,
        }

    return {
        "providers": {
            "alpha": {
                "api": "openai-completions",
                "baseUrl": "https://alpha.invalid/v1",
                "models": [
                    model("alpha", "fixture-a", "Fixture A", True),
                    model("alpha", "fixture-shared", "Fixture Shared", True),
                ],
            },
            "beta": {
                "api": "openai-completions",
                "baseUrl": "https://beta.invalid/v1",
                "models": [
                    model("beta", "fixture-b", "Fixture B", True),
                    model("beta", "fixture-shared", "Fixture Shared", True),
                ],
            },
            "zaiy": {
                "api": "openai-completions",
                "baseUrl": "https://zaiy.invalid/v1",
                "models": [model("zaiy", "glm-fixture", "GLM Fixture", True)],
            },
            "gateway": {
                "api": "openai-completions",
                "baseUrl": "https://gateway.invalid/v1",
                "models": [
                    model("gateway", "zaiy/glm-fixture", "GLM Fixture", True)
                ],
            },
            "xiaomiy": {
                "api": "openai-completions",
                "baseUrl": "https://xiaomiy.invalid/v1",
                "models": [model("xiaomiy", "mimo-fixture", "MiMo Fixture", False)],
            },
            "routery": {
                "api": "openai-completions",
                "baseUrl": "https://routery.invalid/v1",
                "models": [
                    model("routery", "xiaomiy/mimo-fixture", "MiMo Router", False)
                ],
            },
        }
    }


EXECUTABLE_CASES = [
    {
        "name": "startup default from authenticated provider",
        "args": [],
        "auth": ["alpha"],
        "compare": "state",
    },
    {
        "name": "ambiguous bare id, sole authenticated provider",
        "args": ["--model", "fixture-shared"],
        "auth": ["alpha"],
        "compare": "state",
    },
    {
        "name": "ambiguous bare id, no authenticated provider",
        "args": ["--model", "fixture-shared"],
        "auth": [],
        "compare": "error",
    },
    {
        "name": "explicit provider + model",
        "args": ["--provider", "beta", "--model", "fixture-b"],
        "auth": ["alpha"],
        "compare": "state",
    },
    {
        "name": "thinking suffix",
        "args": ["--model", "fixture-a:high"],
        "auth": ["alpha"],
        "compare": "state",
    },
    {
        "name": "custom fallback with :high",
        "args": ["--model", "alpha/fixture-zzz:high"],
        "auth": ["alpha"],
        "compare": "state",
    },
    {
        "name": "scope no-match warning",
        "args": ["--models", "fixture-missing"],
        "auth": ["alpha"],
        "compare": "state",
    },
    {
        "name": "unauthenticated saved default ignored",
        "args": [],
        "auth": ["alpha"],
        "settings": {"defaultProvider": "beta", "defaultModel": "fixture-b"},
        "compare": "state",
    },
    {
        "name": "provider/model split preferred over gateway id",
        "args": ["--model", "zaiy/glm-fixture"],
        "auth": ["zaiy", "gateway"],
        "compare": "state",
    },
    {
        "name": "authenticated raw id preferred over inferred provider",
        "args": ["--model", "xiaomiy/mimo-fixture"],
        "auth": ["routery"],
        "compare": "state",
    },
    {
        "name": "unknown explicit provider",
        "args": ["--provider", "nope", "--model", "fixture-a"],
        "auth": ["alpha"],
        "compare": "error",
    },
    {
        "name": "model not found",
        "args": ["--model", "nope/nope"],
        "auth": ["alpha"],
        "compare": "error",
    },
]


def rpc_state(binary, args, agent_dir, work_dir, timeout=30):
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(work_dir),
        "PI_CODING_AGENT_DIR": str(agent_dir),
        "PI_OFFLINE": "1",
    }
    process = subprocess.Popen(
        [str(binary), "--mode", "rpc", "--offline", *args],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
        cwd=str(work_dir),
    )
    command = json.dumps({"type": "get_state", "id": "parity"}) + "\n"
    try:
        stdout, stderr = process.communicate(command, timeout=timeout)
    except subprocess.TimeoutExpired:
        process.kill()
        stdout, stderr = process.communicate()
    response = None
    for line in stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("id") == "parity":
            response = message
    lines = [
        strip_ansi(line).rstrip()
        for line in stderr.splitlines()
        if line.strip()
    ]
    warnings = [line for line in lines if line.startswith("Warning: ")]
    errors = [line for line in lines if not line.startswith("Warning: ")]
    error = None
    if errors:
        error = errors[0]
        if error.startswith("Error: "):
            error = error[len("Error: ") :]
    state = None
    if response and response.get("success"):
        model = response["data"]["model"]
        state = {
            "provider": model.get("provider"),
            "id": model.get("id"),
            "thinking": response["data"].get("thinkingLevel"),
            "reasoning": model.get("reasoning"),
        }
    return {
        "exit": process.returncode,
        "state": state,
        "warnings": warnings,
        "error": error,
        "raw_error": errors[0] if errors else None,
    }


def write_executable_fixture(work_dir, auth, settings):
    agent_dir = work_dir / "agent"
    agent_dir.mkdir(parents=True)
    (agent_dir / "models.json").write_text(json.dumps(fixture_models(), indent=2))
    credentials = {
        provider: {"type": "api_key", "key": f"fixture-{provider}"}
        for provider in auth
    }
    (agent_dir / "auth.json").write_text(json.dumps(credentials))
    if settings:
        (agent_dir / "settings.json").write_text(json.dumps(settings))
    return agent_dir


def compare_executables(official, rust):
    results = []
    for case in EXECUTABLE_CASES:
        with tempfile.TemporaryDirectory(prefix="pi-model-parity-") as raw_dir:
            def probe(binary, name):
                work_dir = Path(raw_dir) / name
                agent_dir = write_executable_fixture(work_dir, case.get("auth", []), case.get("settings"))
                return rpc_state(binary, case["args"], agent_dir, work_dir)
            rust_result = probe(rust, "rust")
            official_result = probe(official, "pi")
        if case["compare"] == "state":
            match = (
                rust_result["exit"] == official_result["exit"] == 0
                and rust_result["error"] is None and official_result["error"] is None
                and rust_result["state"] is not None
                and rust_result["state"] == official_result["state"]
                and rust_result["warnings"] == official_result["warnings"]
            )
            detail = (
                f"state={rust_result['state']} warnings={rust_result['warnings']}"
            )
        else:
            match = (
                rust_result["exit"] != 0
                and official_result["exit"] != 0
                and rust_result["error"] == official_result["error"]
            )
            detail = f"error={rust_result['error']!r}"
        results.append(
            {
                "name": case["name"],
                "match": match,
                "detail": detail,
                "rust": rust_result,
                "official": official_result,
            }
        )
    return results


def render_report(
    *,
    upstream_root,
    official,
    rust,
    upstream_status,
    case_results,
    exceptions,
    executable_results,
    setup_seconds,
    comparison_seconds,
    total_seconds,
    branch,
    commit,
):
    cases = case_results
    by_title = OrderedDict()
    for item in cases:
        group = by_title.setdefault(
            item["case"]["title"],
            {"statuses": [], "notes": [], "reasons": [], "upstream": upstream_status.get(item["case"]["title"])},
        )
        group["statuses"].append(item["status"])
        if item["case"].get("note"):
            group["notes"].append(item["case"]["note"])
        if item.get("reason"):
            group["reasons"].append(item["reason"])

    def title_status(group):
        statuses = group["statuses"]
        if "FAIL" in statuses:
            return "FAIL"
        return "PASS"

    passed_titles = sum(1 for group in by_title.values() if title_status(group) == "PASS")
    failed_titles = sum(1 for group in by_title.values() if title_status(group) == "FAIL")
    exact_cases = sum(1 for item in cases if item["status"] == "PASS")
    failed_cases = sum(1 for item in cases if item["status"] == "FAIL")
    executable_matches = sum(1 for item in executable_results if item["match"])
    upstream_passed = sum(1 for status in upstream_status.values() if status == "passed")
    upstream_failed = sum(1 for status in upstream_status.values() if status == "failed")

    lines = []
    lines.append("# Model resolver parity: Pi 1.0.0 TypeScript vs Rust")
    lines.append("")
    lines.append(f"Generated: {datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}")
    lines.append("")
    lines.append(f"- Branch: `{branch}`")
    lines.append(f"- Base commit: `{commit}`")
    lines.append(f"- Upstream checkout: `{upstream_root}`")
    lines.append(f"- Pinned executable: `{official}`")
    lines.append(f"- Rust executable: `{rust}`")
    lines.append("- Case fixture: `tests/fixtures/model-resolver-cases.json`")
    lines.append("- No provider transport or credential was used; executable cases run `--offline` with synthetic local providers.")
    lines.append("")
    lines.append("## Summary")
    lines.append("")
    lines.append(f"- Upstream Vitest: **{upstream_passed} passed, {upstream_failed} failed** across {len(upstream_status)} titles.")
    lines.append(f"- Direct resolver comparison: **{exact_cases}/{len(cases)} subcases exact**, {failed_cases} mismatches.")
    lines.append(f"- Per-title: **{passed_titles} matching probe results**, {failed_titles} mismatches. Persisted scope requires a separate session fixture.")
    lines.append(f"- Executable RPC comparison: **{executable_matches}/{len(executable_results)} matched** for selectors, thinking levels, startup defaults, warnings, and error text (the CLI `Error: ` prefix is normalized; see gaps).")
    lines.append(f"- Work: {len(cases)} resolver subcases over {len(by_title)} applicable titles + 3 persisted-title exceptions + {len(executable_results)} executable cases.")
    lines.append(f"- Setup time (reference collection): **{setup_seconds:.2f}s**; comparison time: **{comparison_seconds:.2f}s**; total: **{total_seconds:.2f}s**.")
    lines.append("")
    lines.append("## Per-title evidence")
    lines.append("")
    lines.append("| Upstream | Direct | Cases | Title / note |")
    lines.append("| --- | --- | --- | --- |")
    for title, group in by_title.items():
        upstream = mark(group["upstream"] or "unknown")
        status = title_status(group)
        notes = ", ".join(group["notes"])
        label = title + (f" ({notes})" if notes else "")
        lines.append(
            f"| {upstream} | {status} | {len(group['statuses'])} | {label} |"
        )
    for exception in exceptions:
        if exception["title"] in by_title:
            continue
        lines.append(
            f"| {mark(upstream_status.get(exception['title'], 'unknown'))} | EXCLUDED | 0 | {exception['title']} |"
        )
    lines.append("")
    lines.append("## Exceptions and gaps")
    lines.append("")
    lines.append("### Persisted-scope titles (excluded)")
    lines.append("")
    for exception in exceptions:
        if exception["title"] in by_title:
            continue
        lines.append(f"- `{exception['title']}`: {exception['reason']}")
    lines.append("")
    lines.append("### Executable-level notes")
    lines.append("")
    lines.append("- Rust CLI errors are printed without the `Error: ` prefix used by the pinned executable. The resolver error text matches exactly; the report strips the optional prefix before comparing.")
    lines.append("- Synthetic model ids avoid collisions with the built-in catalog, because both executables always register bundled providers. The internal data-driven runner uses the upstream mock model sets exactly, including ambiguous ids and OpenRouter colon ids.")
    lines.append("- The empty-model-set CLI case is covered by the internal runner (where `models` can be empty); the executable always has bundled built-ins registered.")
    lines.append("")
    lines.append("## Executable comparison")
    lines.append("")
    lines.append("| Result | Case | Evidence |")
    lines.append("| --- | --- | --- |")
    for item in executable_results:
        evidence = item["detail"].replace("|", "\\|")
        lines.append(f"| {'PASS' if item['match'] else 'FAIL'} | {item['name']} | {evidence} |")
    lines.append("")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", default=str(Path(__file__).resolve().parents[2]))
    parser.add_argument("--upstream", default="/tmp/pi-v100-tag-current")
    parser.add_argument("--official", default="/tmp/pi-v100-darwin-reference/pi/pi")
    parser.add_argument("--report", default=None)
    parser.add_argument("--rust-binary", type=Path)
    parser.add_argument("--rust-test-binary", type=Path)
    args = parser.parse_args()

    repo = Path(args.repo).resolve()
    upstream = Path(args.upstream).resolve()
    official = Path(args.official).resolve()
    report_path = Path(args.report) if args.report else None
    cases_path = repo / "tests/fixtures/model-resolver-cases.json"
    target = Path(os.environ.get("CARGO_TARGET_DIR", repo / "target"))
    rust = args.rust_binary.resolve() if args.rust_binary else target / "debug/pi-port"
    if not rust.exists() and not args.rust_binary:
        rust = repo / "target/debug/pi-port"
    for path, label in [
        (upstream, "upstream checkout"),
        (official, "pinned executable"),
        (rust, "Rust executable"),
        (cases_path, "case fixture"),
    ]:
        if not path.exists():
            raise SystemExit(f"missing {label}: {path}")

    start = time.monotonic()
    root = json.loads(cases_path.read_text())
    exceptions = root.get("exceptions", [])
    exception_titles = {exception["title"] for exception in exceptions}

    with tempfile.TemporaryDirectory(prefix="pi-model-parity-") as temp_dir:
        temp = Path(temp_dir)
        print("Running pinned upstream Vitest...", file=sys.stderr)
        upstream_status = load_upstream_suite(upstream, temp)
        expected_titles = {case["title"] for case in root["cases"]} | exception_titles
        if set(upstream_status) != expected_titles:
            raise SystemExit(f"unmapped or missing upstream titles: {set(upstream_status) ^ expected_titles}")
        unsuccessful = [title for title, status in upstream_status.items() if status != "passed"]
        if unsuccessful:
            raise SystemExit(f"upstream did not pass: {unsuccessful}; use the built official Pi checkout")

        print("Running TypeScript resolver probe...", file=sys.stderr)
        probe = run(
            [
                "node",
                "--experimental-strip-types",
                str(repo / "tests/reference/model-resolver-probe.mjs"),
                "--upstream",
                str(upstream),
                "--cases",
                str(cases_path),
            ],
            repo,
            180,
        )
        if probe.returncode != 0:
            raise SystemExit(
                f"TypeScript probe failed ({probe.returncode})\n{probe.stderr[-4000:]}"
            )
        ts_results = json.loads(probe.stdout)["results"]

        print("Running Rust resolver cases...", file=sys.stderr)
        suite_start = time.monotonic()
        rust_args = ["model_resolver_cases", "--nocapture", "--test-threads=1"]
        if args.rust_test_binary:
            command = [str(args.rust_test_binary.resolve()), *rust_args]
        else:
            command = ["cargo", "test", "--locked", "--bin", "pi-port", rust_args[0], "--", *rust_args[1:]]
        rust_test = run(command, repo, 300)
        rust_seconds = time.monotonic() - suite_start
        rust_results = rust_marker_results(rust_test.stdout)
        if rust_test.returncode != 0:
            diagnostics = rust_test.stdout + rust_test.stderr
            print(diagnostics[-6000:], file=sys.stderr)
            raise SystemExit("Rust case runner failed")
        if len(ts_results) != len(root["cases"]) or len(rust_results) != len(root["cases"]):
            raise SystemExit(
                f"case count mismatch: fixture={len(root['cases'])} ts={len(ts_results)} rust={len(rust_results)}"
            )

        setup_seconds = time.monotonic() - start
        comparison_start = time.monotonic()

        case_results = []
        for case, ts, rust_result in zip(root["cases"], ts_results, rust_results):
            if not (case["title"] == ts["title"] == rust_result["title"]):
                raise SystemExit(
                    f"title mismatch at case {case['title']!r}: {ts['title']!r} / {rust_result['title']!r}"
                )
            exact = json_equal(ts["actual"], rust_result["actual"])
            if exact:
                status = "PASS"
                reason = None
            else:
                status = "FAIL"
                reason = first_mismatch(ts["actual"], rust_result["actual"])
            case_results.append(
                {
                    "case": case,
                    "ts": ts,
                    "rust": rust_result,
                    "status": status,
                    "reason": reason,
                }
            )

        print("Running executable RPC comparison...", file=sys.stderr)
        executable_results = compare_executables(official, rust)
        comparison_seconds = time.monotonic() - comparison_start

    total_seconds = time.monotonic() - start
    branch = run(["git", "branch", "--show-current"], repo, 10).stdout.strip()
    commit = run(["git", "rev-parse", "--short", "HEAD"], repo, 10).stdout.strip()

    report = render_report(
        upstream_root=upstream,
        official=official,
        rust=rust,
        upstream_status=upstream_status,
        case_results=case_results,
        exceptions=exceptions,
        executable_results=executable_results,
        setup_seconds=setup_seconds,
        comparison_seconds=comparison_seconds,
        total_seconds=total_seconds,
        branch=branch,
        commit=commit,
    )
    if report_path:
        report_path.parent.mkdir(parents=True, exist_ok=True)
        report_path.write_text(report)

    print(report)
    print(
        f"Rust runner: {rust_seconds:.2f}s; setup {setup_seconds:.2f}s; total {total_seconds:.2f}s",
        file=sys.stderr,
    )

    failures = [item for item in case_results if item["status"] == "FAIL"]
    executable_failures = [item for item in executable_results if not item["match"]]
    if failures or executable_failures:
        for item in failures:
            print(f"FAIL {item['case']['title']}: {item['reason']}", file=sys.stderr)
        for item in executable_failures:
            print(f"FAIL executable {item['name']}: {item['detail']}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
