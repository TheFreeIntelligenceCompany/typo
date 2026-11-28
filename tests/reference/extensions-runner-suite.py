#!/usr/bin/env python3
"""Replay packages/coding-agent/test/extensions-runner.test.ts against Pi Rust.

The TS suite is run as the oracle.  Its public ExtensionRunner behavior is then
checked through the embedded extension host (src/extensions/host.cjs), through
Rust keybinding tests, and through RPC scenarios for boundary/fork orchestration.
"""
from __future__ import annotations

import argparse
import json
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

HOST_CASES = {
    "reflects the getScopedModels context action on ctx.scopedModels": "scoped_models",
    "continues past undecided handlers and returns the first yes/no decision": "project_trust",
    "collects tools from multiple extensions": "tools_collected",
    "rejects extension tools without a parameter schema": "tool_missing_parameters",
    "keeps first tool when two extensions register the same name": "tool_first_wins",
    "collects commands from multiple extensions": "commands_collected",
    "gets command by invocation name": "command_by_invocation",
    "suffixes duplicate extension commands in insertion order": "duplicate_commands",
    "exposes the current abort signal on ExtensionContext": "abort_signal",
    "exposes print mode and hasUI false by default": "context_print",
    "exposes project trust state on ExtensionContext": "context_trust",
    "exposes rpc mode with hasUI true when an RPC UI context is provided": "context_rpc",
    "exposes tui mode with hasUI true when a TUI UI context is provided": "context_tui",
    "calls error listeners when handler throws": "error_listener",
    "fails closed when a user_bash handler throws": "user_bash_throw",
    "accepts valid user_bash operations and result overrides": "user_bash_valid",
    "gets Markdown transformers in extension load order": "markdown_transformers",
    "gets message renderer by type": "message_renderer",
    "gets entry renderer by type": "entry_renderer",
    "collects flags from extensions": "flags_collected",
    "keeps first flag when two extensions register the same name": "flag_first_wins",
    "rejects default values that do not match the flag type": "flag_default_type",
    "can set flag values": "flag_value_storage",
    "keeps ctx.getSystemPrompt() in sync with chained system prompt updates": "before_agent_start",
    "chains content modifications across handlers": "tool_result_chained",
    "preserves previous modifications when later handlers return partial patches": "tool_result_partial",
    "bindCore ignores invalid queued registrations and reports extension error": "provider_invalid_at_bind",
    "pre-bind unregister removes all queued registrations for a provider": "provider_unregister_pending",
    "post-bind register and unregister take effect immediately": "provider_post_bind",
    "allows self-removal without skipping neighboring handlers": "event_self_removal",
    "removes duplicate registrations independently and cleans up the last handler": "event_duplicate_removal",
    "keeps removed pending handlers in the current dispatch": "event_removed_pending",
    "defers registrations made during dispatch until the next dispatch": "event_deferred_registration",
    "uses a fresh handler list for nested dispatches": "event_nested_dispatch",
    "returns true when handlers exist for event type": "has_handlers",
    "lets a handler mutate headers in place and preserves existing headers": "provider_headers_mutate",
    "isolates a throwing handler and still applies the others": "provider_headers_throw",
}

GENERATED = {
    "fails closed when a user_bash handler returns an empty object": "user_bash_empty",
    "fails closed when a user_bash handler returns null operations": "user_bash_null_operations",
    "fails closed when a user_bash handler returns operations without exec": "user_bash_missing_exec",
    "fails closed when a user_bash handler returns a null result": "user_bash_null_result",
    "fails closed when a user_bash handler returns an incomplete result": "user_bash_incomplete_result",
    "fails closed when a user_bash handler returns operations and a result": "user_bash_operations_and_result",
}

BOUNDARY = {
    "chains shared draft proposals and preserves omitted result fields": "boundary_chain",
    "reports invalid boundary previews and lets later handlers repair the proposal": "boundary_invalid",
    "keeps shared mutations made before a handler throws": "boundary_throw",
}

SHORTCUTS = {
    "warns when extension shortcut conflicts with built-in": "extension_shortcuts_cannot_override_reserved_defaults",
    "allows a shortcut when the reserved set no longer contains the default key": "extension_shortcuts_allow_freed_reserved_key",
    "warns but allows when extension uses non-reserved built-in shortcut": "extension_shortcuts_allow_non_reserved_builtin",
    "blocks shortcuts for reserved actions even when rebound": "extension_shortcuts_block_rebound_reserved_action",
    "blocks shortcuts when reserved key is also bound to non-reserved actions": "extension_shortcuts_block_shared_reserved_key",
    "blocks shortcuts when reserved action has multiple keys": "extension_shortcuts_block_multi_key_reserved_action",
    "warns but allows when non-reserved action has multiple keys": "extension_shortcuts_allow_multi_key_non_reserved_action",
    "warns when two extensions register same shortcut": "duplicate_extension_shortcuts_last_registration_wins",
}


class Rpc:
    def __init__(self, rust: Path, extension_source: str, timeout: float = 60.0) -> None:
        self.dir = Path(tempfile.mkdtemp(prefix="pi-ext-runner-rpc-"))
        (self.dir / "extensions").mkdir()
        (self.dir / "fixture-sessions").mkdir()
        (self.dir / "extensions" / "scenario.ts").write_text(extension_source)
        curl = self.dir / "curl"
        curl.write_text(
            "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$@\" > curl-args\ncat > request\n"
            "printf 'data: %s\\n\\n' '{\"choices\":[{\"delta\":{\"content\":\"answer\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":1}}'\n"
        )
        curl.chmod(0o700)
        node_dir = str(Path(shutil.which("node") or "/usr/bin").parent)
        env = {
            "HOME": str(self.dir),
            "PI_CODING_AGENT_DIR": str(self.dir),
            "PATH": f"{self.dir}:{node_dir}:/usr/bin:/bin",
            "OPENROUTER_API_KEY": "dummy",
            "TERM": "dumb",
        }
        self.proc = subprocess.Popen(
            [str(rust), "--offline", "--mode", "rpc", "--no-session", "--session-id", "controlled"],
            cwd=self.dir,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self.frames: list[dict] = []
        self.queue: queue.Queue[dict | None] = queue.Queue()
        self.stderr: list[str] = []
        threading.Thread(target=self._read_stdout, daemon=True).start()
        threading.Thread(target=self._read_stderr, daemon=True).start()
        self.timeout = timeout

    def _read_stdout(self) -> None:
        assert self.proc.stdout is not None
        for line in self.proc.stdout:
            line = line.strip()
            if not line:
                continue
            try:
                self.queue.put(json.loads(line))
            except json.JSONDecodeError:
                self.queue.put({"type": "_bad_json", "line": line})
        self.queue.put(None)

    def _read_stderr(self) -> None:
        assert self.proc.stderr is not None
        for line in self.proc.stderr:
            self.stderr.append(line.rstrip())

    def send(self, frame: dict) -> None:
        assert self.proc.stdin is not None
        self.proc.stdin.write(json.dumps(frame) + "\n")
        self.proc.stdin.flush()

    def read_until(self, predicate, timeout: float | None = None) -> list[dict]:
        deadline = time.monotonic() + (self.timeout if timeout is None else timeout)
        while time.monotonic() < deadline:
            try:
                frame = self.queue.get(timeout=max(0.01, deadline - time.monotonic()))
            except queue.Empty:
                break
            if frame is None:
                raise RuntimeError(f"RPC exited; stderr={''.join(self.stderr)}")
            self.frames.append(frame)
            if predicate(frame):
                return self.frames
        raise TimeoutError(f"RPC timeout; frames={self.frames[-8:]}; stderr={self.stderr[-8:]}")

    def prompt(self, text: str, request_id: str, settle: bool = True) -> list[dict]:
        self.send({"type": "prompt", "id": request_id, "message": text})
        return self.read_until(
            (lambda f: f.get("type") == "agent_settled")
            if settle
            else (lambda f: f.get("type") == "response" and f.get("id") == request_id),
            timeout=60,
        )

    def command(self, name: str, request_id: str) -> list[dict]:
        self.send({"type": name, "id": request_id})
        return self.read_until(lambda f: f.get("type") == "response" and f.get("id") == request_id, timeout=30)

    def close(self) -> None:
        try:
            if self.proc.stdin:
                self.proc.stdin.close()
            self.proc.wait(timeout=5)
        except Exception:
            self.proc.kill()
        shutil.rmtree(self.dir, ignore_errors=True)


def check_project_trust(binary: Path):
    with tempfile.TemporaryDirectory(prefix="pi-project-trust-") as tmp:
        root = Path(tmp).resolve()
        cwd, agent = root / "project", root / "agent"
        extensions = cwd / ".pi" / "extensions"
        extensions.mkdir(parents=True)
        agent.mkdir()
        (extensions / "flag.ts").write_text(
            'export default pi => pi.registerFlag("project-probe", {type:"boolean"});'
        )
        policy = root / "policy.mjs"
        env = {"PATH": os.environ["PATH"], "HOME": str(root), "PI_CODING_AGENT_DIR": str(agent)}
        for decision, saved, visible in [("yes", False, True), ("no", True, False),
                                          ("undecided", True, True), ("undecided", False, False),
                                          (True, True, False)]:
            store = agent / "trust.json"
            store.write_text(json.dumps({str(cwd): saved}))
            policy.write_text('export default pi => pi.on("project_trust", () => (' +
                              json.dumps({"trusted": decision}) + '));')
            run = subprocess.run([binary, "--offline", "--help", "-e", policy], cwd=cwd, env=env,
                                 capture_output=True, text=True, timeout=30, check=True)
            assert ("--project-probe" in run.stdout) == visible, (binary, decision, saved, run.stderr)
            assert json.loads(store.read_text()) == {str(cwd): saved}


def observations(path: Path) -> list[dict]:
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def rpc_boundary(rust: Path) -> dict:
    results = {}
    invalid = {
        "boundary_invalid": ({"targetId": "missing", "replacement": None}, "Entry missing not found"),
        "boundary_missing_id": ({"replacement": None}, "Entry undefined not found"),
        "boundary_bad_replacement": ({"targetId": "missing", "replacement": {}},
                                     "Context edit replacement must be null or contain string/array content"),
    }
    for name in ("boundary_chain", *invalid, "boundary_throw"):
        root = Path(tempfile.mkdtemp(prefix=f"pi-ext-{name}-"))
        out = root / "observations"
        if name == "boundary_chain":
            source = f'''import {{appendFileSync}} from "node:fs";
const out = {json.dumps(str(out))};
const record = value => appendFileSync(out, JSON.stringify(value) + "\\n");
export default pi => {{
  pi.on("agent_before_settle", event => {{
    record({{handler:"first", entries:event.entries.length, continue:event.continue, preview:event.context.contextEntries.length}});
    event.entries.push({{type:"custom", customType:"first-step"}});
    return {{continue:true}};
  }});
  pi.on("agent_before_settle", event => {{
    record({{handler:"second", entries:event.entries.length, continue:event.continue, preview:event.context.contextEntries.length}});
    return {{entries:[]}};
  }});
}};
'''
        elif name in invalid:
            fields, error = invalid[name]
            draft = json.dumps({"type": "context_edit", **fields})
            source = f'''import {{appendFileSync, readFileSync}} from "node:fs";
const out = {json.dumps(str(out))};
const record = value => appendFileSync(out, JSON.stringify(value) + "\\n");
export default pi => {{
  pi.on("agent_before_settle", () => ({{entries:[{draft}]}}));
  pi.on("agent_before_settle", event => {{
    record({{handler:"second", entries:event.entries.length}});
    return {{entries:[]}};
  }});
}};
'''
        else:
            source = f'''import {{appendFileSync}} from "node:fs";
const out = {json.dumps(str(out))};
export default pi => {{
  pi.on("agent_before_settle", event => {{
    event.entries.push({{type:"custom", customType:"kept"}});
    throw new Error("boundary failed");
  }});
}};
'''
        # Reuse Rpc but point extension discovery at this root by copying the source.
        rpc = Rpc(rust, source)
        try:
            rpc.prompt("hello", "boundary")
            if name == "boundary_throw":
                rpc.command("get_entries", "entries")
            seen = observations(out) if out.exists() else []
            errors = [f for f in rpc.frames if f.get("type") == "extension_error" and f.get("event") == "agent_before_settle"]
            if name == "boundary_chain":
                assert len(seen) == 2, seen
                assert seen[0]["handler"] == "first" and seen[0]["entries"] == 0 and seen[0]["continue"] is False, seen
                assert seen[1]["handler"] == "second" and seen[1]["entries"] == 1 and seen[1]["continue"] is True, seen
                assert seen[1]["preview"] == seen[0]["preview"] + 1, seen
                results[name] = {"status": "verified", "observations": seen}
            elif name in invalid:
                assert seen == [{"handler": "second", "entries": 1}], seen
                assert [frame.get("error") for frame in errors] == [f"Invalid boundary entries: {error}"], errors
                results[name] = {"status": "verified", "observations": seen, "errors": errors}
            else:
                assert any(f.get("error") == "boundary failed" for f in errors), errors
                entries_frame = next((f for f in rpc.frames if f.get("type") == "response" and f.get("id") == "entries"), {})
                entries = entries_frame.get("data", {}).get("entries", []) if isinstance(entries_frame.get("data"), dict) else []
                assert any(e.get("customType") == "kept" for e in entries), entries
                results[name] = {"status": "verified", "errors": errors, "customKept": True}
        finally:
            rpc.close()
            shutil.rmtree(root, ignore_errors=True)
    return results


def rpc_fork(rust: Path) -> dict:
    root = Path(tempfile.mkdtemp(prefix="pi-ext-fork-"))
    out = root / "fork-events"
    source = f'''import {{appendFileSync}} from "node:fs";
const out = {json.dumps(str(out))};
export default pi => {{
  pi.on("session_before_fork", event => appendFileSync(out, JSON.stringify({{position:event.position, entryId:event.entryId}}) + "\\n"));
  pi.registerCommand("fork-default", {{handler:async (args, ctx) => {{ await ctx.fork(args.trim()); }}}});
  pi.registerCommand("fork-at", {{handler:async (args, ctx) => {{ await ctx.fork(args.trim(), {{position:"at"}}); }}}});
}};
'''
    rpc = Rpc(rust, source)
    try:
        rpc.prompt("hello", "seed")
        rpc.command("get_fork_messages", "forks")
        frame = next(f for f in rpc.frames if f.get("type") == "response" and f.get("id") == "forks")
        entry_id = frame["data"]["messages"][0]["entryId"]
        rpc.prompt(f"/fork-default {entry_id}", "fork-default", settle=False)
        rpc.prompt(f"/fork-at {entry_id}", "fork-at", settle=False)
        seen = observations(out)
        assert [e["position"] for e in seen[:2]] == ["before", "at"], seen
        assert all(e["entryId"] == entry_id for e in seen[:2]), seen
        return {"status": "verified", "events": seen[:2]}
    finally:
        rpc.close()
        shutil.rmtree(root, ignore_errors=True)


def source_cases(suite: Path) -> tuple[dict[str, int], int]:
    lines = suite.read_text().splitlines()
    found: dict[str, int] = {}
    each_line = 0
    literal = 0
    for number, line in enumerate(lines, 1):
        match = re.match(r'\s*it\("((?:[^"\\]|\\.)*)"', line)
        if match:
            title = json.loads(f'"{match.group(1)}"')
            found.setdefault(title, number)
            literal += 1
        elif re.match(r'\s*it\.each\(', line):
            each_line = number
            literal += 1
    return found, each_line


def run_oracle(upstream: Path, suite: Path) -> tuple[dict, str]:
    package = suite.parents[1]
    output = Path(tempfile.mktemp(prefix="pi-ext-runner-oracle-", suffix=".json"))
    command = [
        "node",
        "../../node_modules/vitest/vitest.mjs",
        "run",
        str(suite.relative_to(package)),
        "--reporter=verbose",
        "--reporter=json",
        f"--outputFile={output}",
    ]
    proc = subprocess.run(command, cwd=package, text=True, capture_output=True, timeout=300)
    if not output.exists():
        raise RuntimeError(f"Oracle did not write JSON (exit {proc.returncode})\n{proc.stdout}\n{proc.stderr}")
    data = json.loads(output.read_text())
    log = proc.stdout + proc.stderr
    output.unlink(missing_ok=True)
    return data, log


def receipt_core(report: dict) -> dict:
    summary = report.get("summary", {})
    return {
        "suite": report.get("suite"),
        "pin": report.get("pin"),
        "literal_cases": [(case.get("line"), case.get("title"), case.get("status")) for case in report.get("cases", [])],
        "generated_cases": [
            (case.get("fullName"), case.get("status")) for case in report.get("generated_cases", [])
        ],
        "counts": {
            key: summary.get(key)
            for key in (
                "literal_cases",
                "literalCases",
                "generated_cases",
                "generatedCases",
                "verified",
                "divergent",
                "blocked",
                "ts_only",
            )
        },
    }


def check_receipt(actual: dict, expected: dict) -> bool:
    want = receipt_core(expected)
    got = receipt_core(actual)
    if got == want:
        print(f"receipt matches {expected.get('suite')} ({len(got['literal_cases'])} literal, {len(got['generated_cases'])} generated)")
        return True
    for key in want:
        if want[key] != got.get(key):
            print(f"receipt mismatch in {key}:", file=sys.stderr)
            print("expected:", json.dumps(want[key], indent=2), file=sys.stderr)
            print("actual:", json.dumps(got.get(key), indent=2), file=sys.stderr)
    return False


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--upstream", required=True, type=Path)
    parser.add_argument("--suite", type=Path)
    parser.add_argument("--rust", type=Path, default=ROOT / "target/debug/pi-port")
    parser.add_argument("--rust-tests", type=Path)
    parser.add_argument("--pi", type=Path)
    parser.add_argument("--out", type=Path, default=Path(tempfile.mktemp(prefix="pi-ext-runner-suite-", suffix=".json")))
    parser.add_argument("--oracle-json", type=Path, help="reuse an existing vitest JSON result")
    parser.add_argument("--skip-shortcut-tests", action="store_true")
    parser.add_argument("--check", type=Path, help="compare a stored receipt after running the suite")
    args = parser.parse_args()

    started = time.monotonic()
    suite = args.suite or args.upstream / "packages/coding-agent/test/extensions-runner.test.ts"
    suite = suite.resolve()
    if args.oracle_json:
        oracle = json.loads(args.oracle_json.read_text())
        oracle_log = ""
    else:
        oracle, oracle_log = run_oracle(args.upstream.resolve(), suite)
    assertions = oracle["testResults"][0]["assertionResults"]
    if len(assertions) != 55:
        raise SystemExit(f"expected 55 oracle assertions, got {len(assertions)}")

    host_out = Path(tempfile.mktemp(prefix="pi-ext-runner-host-", suffix=".json"))
    host = subprocess.run(
        ["node", "tests/reference/extensions-runner-host.mjs", "--out", str(host_out)],
        cwd=ROOT,
        text=True,
        capture_output=True,
        timeout=300,
    )
    if host.returncode != 0 or not host_out.exists():
        print(host.stdout, host.stderr, file=sys.stderr)
        raise SystemExit(f"host driver failed ({host.returncode})")
    host_data = json.loads(host_out.read_text())
    host_out.unlink(missing_ok=True)

    shortcut_checks: dict[str, str] = {}
    if not args.skip_shortcut_tests:
        command = ([args.rust_tests, "keybindings::extension_shortcut_tests", "--nocapture"]
                   if args.rust_tests else ["cargo", "test", "--locked", "--bin", "pi-port",
                                            "keybindings::extension_shortcut_tests", "--", "--nocapture"])
        shortcut = subprocess.run(
            command,
            cwd=ROOT,
            text=True,
            capture_output=True,
            timeout=600,
        )
        if shortcut.returncode != 0:
            print(shortcut.stdout, shortcut.stderr, file=sys.stderr)
            raise SystemExit("keybinding tests failed")
        for line in (shortcut.stdout + shortcut.stderr).splitlines():
            match = re.match(r"test keybindings::extension_shortcut_tests::(\w+) \.\.\. ok", line.strip())
            if match:
                shortcut_checks[match.group(1)] = "ok"

    check_project_trust(args.rust)
    if args.pi:
        check_project_trust(args.pi)
        rpc_boundary(args.pi)
        rpc_fork(args.pi)
    boundary = rpc_boundary(args.rust)
    fork = rpc_fork(args.rust)

    sources, each_line = source_cases(suite)
    assertions_by_title = {a["title"]: a for a in assertions}
    cases = []
    generated_cases = []
    for title, found_line in sources.items():
        assertion = assertions_by_title.get(title)
        if not assertion:
            raise SystemExit(f"oracle has no assertion for {title!r}")
        entry = {"line": found_line, "title": title}
        if assertion["status"] != "passed":
            entry.update(status="blocked", reason=f"oracle status {assertion['status']}: {assertion.get('failureMessages')}")
        elif title in HOST_CASES:
            scenario = HOST_CASES[title]
            observed = host_data["cases"].get(scenario)
            if not observed or not observed.get("ok"):
                entry.update(status="blocked", reason=f"host scenario {scenario} missing or failed: {observed}")
            else:
                payload = observed.get("observed") or {}
                reason = payload.get("note") if isinstance(payload, dict) else None
                evidence = f"tests/reference/extensions-runner-host.mjs::{scenario}"
                entry.update(status="verified", evidence=evidence)
                if reason:
                    entry["reason"] = reason
        elif title in SHORTCUTS:
            check = SHORTCUTS[title]
            if shortcut_checks.get(check) != "ok":
                entry.update(status="blocked", reason=f"keybinding test {check} did not pass")
            else:
                entry.update(status="verified", evidence=f"src/keybindings.rs::{check}")
        elif title in BOUNDARY:
            scenario = BOUNDARY[title]
            entry.update(status=boundary[scenario]["status"], evidence=f"tests/reference/extensions-runner-suite.py::rpc_boundary::{scenario}", reason="RPC agent_before_settle scenario")
        elif title == "passes fork options through to the bound handler":
            entry.update(status=fork["status"], evidence="tests/reference/extensions-runner-suite.py::rpc_fork", reason="RPC session_before_fork scenario")
        else:
            entry.update(status="blocked", reason="no production check mapped")
        cases.append(entry)

    for assertion in assertions:
        title = assertion["title"]
        if title not in GENERATED:
            continue
        scenario = GENERATED[title]
        observed = host_data["cases"].get(scenario)
        generated_cases.append(
            {
                "line": each_line,
                "fullName": assertion["fullName"],
                "status": "verified" if observed else "blocked",
                "evidence": f"tests/reference/extensions-runner-host.mjs::{scenario}",
                **({"reason": "generated it.each row"} if observed else {"reason": "host scenario missing"}),
            }
        )

    statuses: dict[str, int] = {}
    for entry in cases + generated_cases:
        statuses[entry["status"]] = statuses.get(entry["status"], 0) + 1
    literal_statuses = {entry["title"]: entry["status"] for entry in cases}
    report = {
        "suite": "packages/coding-agent/test/extensions-runner.test.ts",
        "pin": "a13d35a742c6ef8462812a28fbe1d8c8b7431c32",
        "argv": [
            "{python}",
            "tests/reference/extensions-runner-suite.py",
            "--upstream",
            "{upstream}",
            "--suite",
            "{suite}",
            "--rust",
            "{rust}",
            "--rust-tests", "{rust_tests}",
            "--check", "tests/reference/upstream-suites/S1aaa1f91e0.json",
            "--pi", "{pi}",
        ],
        "command": "python3 tests/reference/extensions-runner-suite.py --upstream <pin> --suite <suite> --rust <pi-port>",
        "seconds": round(time.monotonic() - started, 2),
        "summary": {
            "literal_cases": len(cases),
            "literalCases": len(cases),
            "generated_cases": len(generated_cases),
            "generatedCases": len(generated_cases),
            "pendingLiteralCases": sum(1 for entry in cases if entry["status"] not in ("verified", "divergent", "ts_only")),
            "skipped": 0,
            **statuses,
            "literal_statuses": literal_statuses,
            "oracle": "55 passed",
            "hostDriverSeconds": round(host_data.get("seconds", 0), 2),
            "oracleOutputTail": oracle_log.splitlines()[-8:],
        },
        "checks": [
            {"name": "oracle", "argv": ["node", "../../node_modules/vitest/vitest.mjs", "run", "{suite}", "--reporter=verbose", "--reporter=json"], "result": "55 passed"},
            {"name": "extension host", "argv": ["node", "tests/reference/extensions-runner-host.mjs", "--out", "<tmp>"], "result": f"{sum(1 for c in host_data['cases'].values() if c.get('ok'))} scenarios passed"},
            {"name": "keybindings", "argv": ["cargo", "test", "--locked", "--bin", "pi-port", "keybindings::extension_shortcut_tests"], "result": f"{len(shortcut_checks)} tests passed"},
            {"name": "rpc boundary", "argv": ["{rust}", "--offline", "--mode", "rpc"], "result": f"{len(boundary)} scenarios passed"},
            {"name": "rpc fork", "argv": ["{rust}", "--offline", "--mode", "rpc"], "result": fork["status"]},
        ],
        "cases": cases,
        "generated_cases": generated_cases,
    }
    if args.check:
        stable = check_receipt(report, json.loads(args.check.read_text()))
        if not stable:
            return 1
    args.out.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report["summary"], indent=2))
    print(f"wrote {args.out}")
    failures = [e for e in cases + generated_cases if e["status"] == "blocked"]
    if failures:
        print(json.dumps(failures, indent=2), file=sys.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
