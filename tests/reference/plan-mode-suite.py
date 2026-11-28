#!/usr/bin/env python3
"""Run the pinned plan-mode utility suite through both real extension hosts.

The 33 cases in `packages/coding-agent/test/plan-mode-utils.test.ts` are the
original Pi 1.0.0 assertion bodies. This harness copies the pinned extension
and test files byte-for-byte, changes exactly one line of the test (its
`vitest` import) to a local describe/it/expect shim, and loads the result as an
extension in:

  * the official Pi 1.0.0 executable, and
  * the Rust `pi-port` executable (whose `src/extensions/host.cjs` loads
    TypeScript extensions with Node).

No Rust plan-mode implementation is involved. `src/plan_mode.rs` is not built,
imported, or called by this adapter. The evidence names the shipped extension
files and the host adapter that loaded them.

The same harness then exercises the shipped extension interactively over RPC in
an isolated project: a local OpenAI-compatible mock provider produces a plan,
the real `tool_call` hook accepts a safe fake `bash` command and blocks a
destructive one, the mode-cycle select stays in plan mode or executes the plan,
and the completion markers produce the expected custom entries. A packaging
check stages a release with `scripts/package_distribution.py` and hash-compares
the shipped plan-mode assets with their pinned sources.

Usage:
    python3 tests/reference/plan-mode-suite.py \
        --upstream BUILT_PINNED_PI --pi PI_BINARY --rust RUST_BINARY \
        [--report OUT.json] [--work DIR] [--keep]

The suite exits 0 only when every check passes on both hosts.
"""
import argparse
import hashlib
import http.server
import json
import os
import platform
import re
import select
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PROBE_DIR = HERE / "plan-mode-probe"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
SUITE = "packages/coding-agent/test/plan-mode-utils.test.ts"
PLAN_DIR = "packages/coding-agent/examples/extensions/plan-mode"
ASSETS = ("README.md", "index.ts", "utils.ts")
UTILS_SHA256 = "12ea28d57cc55e68e8d52a2f1d16df8b2e7f2749cd694d41453028002a2bdad9"
VITEST_IMPORT = 'import { describe, expect, it } from "vitest";'
SHIM_IMPORT = 'import { describe, expect, it } from "../vitest-shim.ts";'
EXPECTED_SELECT = ["Execute the plan (track progress)", "Stay in plan mode", "Refine the plan"]
EXPECTED_TODOS = [
    {"step": 1, "text": "Inspect the project files", "completed": False},
    {"step": 2, "text": "README documentation", "completed": False},
]
SAFE_COMMAND = "ls -la"
BLOCKED_COMMAND = "rm scratch.txt"
SECRET_KEYS = ("MORPH_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY")


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def message_text(message):
    content = message.get("content")
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(
            block.get("text", "")
            for block in content
            if isinstance(block, dict) and block.get("type") == "text"
        )
    return ""


def last_real_user(messages):
    """Return the last user prompt, skipping injected plan/execution context."""
    for message in reversed(messages):
        if message.get("role") != "user":
            continue
        text = message_text(message)
        if text.startswith("[PLAN MODE ACTIVE]"):
            continue
        if text.startswith("[EXECUTING PLAN"):
            continue
        if text.startswith("**Plan Steps ("):
            continue
        if text.startswith("**Plan Complete!"):
            continue
        return text
    return ""


def host_target():
    system, machine = platform.system(), platform.machine().lower()
    if system == "Darwin":
        arch = "aarch64" if machine in ("arm64", "aarch64") else "x86_64"
        return f"{arch}-apple-darwin"
    if system == "Linux":
        arch = "aarch64" if machine in ("aarch64", "arm64") else "x86_64"
        return f"{arch}-unknown-linux-gnu"
    return "x86_64-pc-windows-gnu"


def parse_cases(test_text):
    cases = []
    pattern = re.compile(r'^\s*it\("([^"]+)"')
    for line, text in enumerate(test_text.splitlines(), 1):
        match = pattern.match(text)
        if match:
            cases.append((line, match.group(1)))
    return cases


def git_revision(path):
    return subprocess.check_output(["git", "-C", str(path), "rev-parse", "HEAD"], text=True).strip()


def verify_upstream(upstream):
    revision = git_revision(upstream)
    check(revision == PIN, f"upstream revision {revision} != pinned {PIN}")
    for relative in [SUITE] + [f"{PLAN_DIR}/{name}" for name in ASSETS]:
        subprocess.run(
            ["git", "-C", str(upstream), "ls-files", "--error-unmatch", "--", relative],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            check=True,
        )
        result = subprocess.run(
            ["git", "-C", str(upstream), "diff", "--quiet", PIN, "--", relative],
            stderr=subprocess.PIPE,
        )
        check(result.returncode == 0, f"{relative} differs from pinned revision {PIN}")
    return revision


def prepare_work(upstream, work):
    plan_source = upstream / PLAN_DIR
    plan_destination = work / "examples/extensions/plan-mode"
    plan_destination.mkdir(parents=True)
    asset_hashes = {}
    for name in ASSETS:
        source = plan_source / name
        destination = plan_destination / name
        check(source.is_file(), f"missing pinned asset {source}")
        shutil.copy2(source, destination)
        check(destination.read_bytes() == source.read_bytes(), f"copy changed {name}")
        asset_hashes[name] = sha256_file(destination)
    check(asset_hashes["utils.ts"] == UTILS_SHA256,
          f"pinned utils.ts SHA-256 {asset_hashes['utils.ts']} != {UTILS_SHA256}")

    test_source = upstream / SUITE
    pinned = test_source.read_bytes()
    text = pinned.decode("utf-8")
    check(text.count(VITEST_IMPORT) == 1, "pinned test must contain exactly one vitest import")
    generated = text.replace(VITEST_IMPORT, SHIM_IMPORT, 1)
    (work / "test").mkdir()
    test_path = work / "test/plan-mode-utils.test.ts"
    test_path.write_bytes(generated.encode("utf-8"))
    restored = generated.replace(SHIM_IMPORT, VITEST_IMPORT, 1)
    check(restored.encode("utf-8") == pinned,
          "restoring the vitest import does not reproduce the pinned test bytes")
    check(sha256_file(test_path) == sha256_bytes(generated.encode("utf-8")), "generated test hash mismatch")

    for name in ("vitest-shim.ts", "loader.ts", "runtime.ts"):
        shutil.copy2(PROBE_DIR / name, work / name)

    return {
        "asset_hashes": asset_hashes,
        "pinned_test_sha256": sha256_bytes(pinned),
        "generated_test_sha256": sha256_file(test_path),
        "round_trip_sha256": sha256_bytes(restored.encode("utf-8")),
    }, parse_cases(text)


class MockProvider:
    """Tiny OpenAI-compatible chat-completions endpoint with scripted replies."""

    def __init__(self, log_path):
        self.log_path = Path(log_path)
        self.lock = threading.Lock()
        self.rows = []
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), self._handler())
        self.server.daemon_threads = True
        self.thread = None
        self.started = False

    def _handler(provider):
        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def do_POST(self):
                provider.handle_post(self)

        return Handler

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server.server_port}"

    def start(self):
        if not self.started:
            self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
            self.thread.start()
            self.started = True

    def stop(self, close=False):
        if self.started:
            self.server.shutdown()
            if close:
                self.server.server_close()
            if self.thread:
                self.thread.join(timeout=2)
            self.started = False

    def clear(self):
        with self.lock:
            self.rows = []
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        self.log_path.write_text("", encoding="utf-8")

    def requests(self):
        with self.lock:
            return list(self.rows)

    def script(self, messages):
        last_user = last_real_user(messages)
        last = messages[-1] if messages else {}
        previous = messages[-2] if len(messages) > 1 else {}
        if last.get("role") == "tool" or previous.get("role") == "tool":
            return "OBSERVED", {"content": "OBSERVED"}, "stop"
        if "CALL_SAFE" in last_user:
            delta = {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": "call_safe",
                        "type": "function",
                        "function": {"name": "bash", "arguments": json.dumps({"command": SAFE_COMMAND})},
                    }
                ]
            }
            return f"TOOL bash {SAFE_COMMAND}", delta, "tool_calls"
        if "CALL_BLOCKED" in last_user:
            delta = {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": "call_blocked",
                        "type": "function",
                        "function": {"name": "bash", "arguments": json.dumps({"command": BLOCKED_COMMAND})},
                    }
                ]
            }
            return f"TOOL bash {BLOCKED_COMMAND}", delta, "tool_calls"
        if "PLAN_PROMPT" in last_user:
            text = "Plan:\n1. Inspect the project files\n2. Update the README documentation"
            return "Plan:", {"content": text}, "stop"
        if "Execute the plan" in last_user:
            return "[DONE:1]", {"content": "Starting. [DONE:1]"}, "stop"
        if "continue execution" in last_user:
            return "[DONE:2]", {"content": "Finished. [DONE:2]"}, "stop"
        return f"ECHO:{last_user[-100:]}", {"content": f"ECHO:{last_user[-100:]}"}, "stop"

    def handle_post(self, handler):
        length = int(handler.headers.get("Content-Length", "0"))
        try:
            body = json.loads(handler.rfile.read(length) or b"{}")
        except json.JSONDecodeError:
            body = {}
        messages = body.get("messages", []) if isinstance(body, dict) else []
        tools = [
            tool.get("function", {}).get("name")
            for tool in (body.get("tools", []) if isinstance(body, dict) else [])
            if isinstance(tool, dict)
        ]
        response, delta, finish = self.script(messages)
        row = {
            "messages": messages,
            "tools": tools,
            "last_user": last_real_user(messages),
            "response": response,
        }
        with self.lock:
            self.rows.append(row)
            self.log_path.parent.mkdir(parents=True, exist_ok=True)
            with self.log_path.open("a", encoding="utf-8") as log:
                log.write(json.dumps(row) + "\n")
        payload = {
            "id": "fixture",
            "object": "chat.completion.chunk",
            "model": "fixture",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110},
        }
        data = b"data: " + json.dumps(payload).encode() + b"\n\ndata: [DONE]\n\n"
        handler.send_response(200)
        handler.send_header("Content-Type", "text/event-stream")
        handler.send_header("Connection", "close")
        handler.send_header("Content-Length", str(len(data)))
        handler.end_headers()
        try:
            handler.wfile.write(data)
        except BrokenPipeError:
            pass


class Session:
    """One real extension-host process driven over RPC."""

    def __init__(self, binary, root, label, choice, extensions):
        self.binary = Path(binary)
        self.root = Path(root) / label
        self.label = label
        self.choice = choice
        self.extensions = [Path(path) for path in extensions]
        self.cwd = self.root / "cwd"
        self.agent_dir = self.root / "agent"
        self.home = self.root / "home"
        self.probe_out = self.root / "probe.json"
        self.runtime_log = self.root / "runtime.log"
        self.stderr_path = self.root / "stderr.log"
        self.mock = MockProvider(self.root / "requests.jsonl")
        self.events = []
        self.ui = []
        self.select_choices = []
        self.proc = None
        self.stderr_file = None
        self.query_seq = 0
        self.started_seconds = None
        self.target = host_target()

        self.root.mkdir(parents=True, exist_ok=True)
        self.cwd.mkdir(exist_ok=True)
        self.agent_dir.mkdir(exist_ok=True)
        self.home.mkdir(exist_ok=True)
        self.env = {key: value for key, value in os.environ.items() if key not in SECRET_KEYS}
        self.env.update(
            {
                "HOME": str(self.home),
                "PI_CODING_AGENT_DIR": str(self.agent_dir),
                "PI_OFFLINE": "1",
                "PI_SKIP_VERSION_CHECK": "1",
                "NO_COLOR": "1",
                "PLAN_RUNTIME_LOG": str(self.runtime_log),
                "PLAN_PROBE_OUT": str(self.probe_out),
                "PLAN_PROBE_HOST": label,
            }
        )

    def write_models(self):
        models = {
            "providers": {
                "mock": {
                    "baseUrl": self.mock.url + "/v1",
                    "api": "openai-completions",
                    "apiKey": "fixture",
                    "models": [
                        {
                            "id": "mock-model",
                            "name": "Mock",
                            "contextWindow": 200000,
                            "maxTokens": 16384,
                        }
                    ],
                }
            }
        }
        (self.agent_dir / "models.json").write_text(json.dumps(models) + "\n", encoding="utf-8")

    def start(self):
        errors = []
        for _attempt in range(4):
            self.mock.start()
            self.mock.clear()
            self.runtime_log.write_text("", encoding="utf-8")
            self.probe_out.unlink(missing_ok=True)
            self.write_models()
            self.stderr_file = self.stderr_path.open("w", encoding="utf-8")
            command = [
                str(self.binary),
                "--mode",
                "rpc",
                "--offline",
                "--no-session",
                "--no-skills",
                "--no-context-files",
                "--provider",
                "mock",
                "--model",
                "mock-model",
            ]
            for extension in self.extensions:
                command.extend(["-e", str(extension)])
            self.proc = subprocess.Popen(
                command,
                cwd=self.cwd,
                env=self.env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=self.stderr_file,
                text=True,
                bufsize=1,
            )
            self.events = []
            self.ui = []
            self.select_choices = []
            self.query_seq = 0
            started = time.monotonic()
            self.send({"id": "boot", "type": "get_state"})
            deadline = time.time() + 12
            booted = False
            while time.time() < deadline:
                event = self.read_one(0.2)
                if event is None:
                    if self.proc.poll() is not None:
                        break
                    continue
                self.record(event)
                if event.get("id") == "boot":
                    booted = True
                    break
            if booted:
                # A second get_state is a barrier: the boot response can be
                # emitted while extension initialization is still settling,
                # and a prompt sent in that window is occasionally dropped.
                self.query("get_state")
                self.drain(0.2)
                self.started_seconds = round(time.monotonic() - started, 3)
                return self
            self.stderr_file.flush()
            errors.append(self.stderr_text())
            self.kill(close_mock=False)
        self.kill()
        raise RuntimeError(f"{self.label}: host did not start after 4 attempts: {errors[-1][-2000:]}")

    def stderr_text(self):
        if self.stderr_file:
            try:
                self.stderr_file.flush()
            except ValueError:
                pass
        try:
            return self.stderr_path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            return ""

    def send(self, message):
        if self.proc is None or self.proc.stdin is None:
            raise RuntimeError("host is not running")
        self.proc.stdin.write(json.dumps(message) + "\n")
        self.proc.stdin.flush()

    def read_one(self, timeout):
        if self.proc is None or self.proc.stdout is None:
            return None
        ready, _, _ = select.select([self.proc.stdout], [], [], timeout)
        if not ready:
            return None
        line = self.proc.stdout.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            return None
        try:
            return json.loads(line)
        except json.JSONDecodeError:
            return {"type": "non-json", "line": line}

    def record(self, event):
        self.events.append(event)
        if event.get("type") == "extension_ui_request":
            self.handle_ui(event)

    def handle_ui(self, event):
        self.ui.append(event)
        method = event.get("method")
        if method == "select":
            self.select_choices.append(self.choice)
            print(f"   SELECT -> {self.choice}", flush=True)
            self.send({"type": "extension_ui_response", "id": event.get("id"), "value": self.choice})
        elif method == "editor":
            self.send({"type": "extension_ui_response", "id": event.get("id"), "value": ""})
        elif method == "confirm":
            self.send({"type": "extension_ui_response", "id": event.get("id"), "confirmed": True})
        elif method == "notify":
            print(f"   NOTIFY {event.get('message', '')[:160].replace(chr(10), ' / ')}", flush=True)

    def wait(self, predicate, timeout=40, label="", since=0):
        for event in self.events[since:]:
            if predicate(event):
                return event
        deadline = time.time() + timeout
        while time.time() < deadline:
            event = self.read_one(0.25)
            if event is None:
                if self.proc is not None and self.proc.poll() is not None:
                    break
                continue
            self.record(event)
            if predicate(event):
                return event
        raise TimeoutError(f"{self.label}: timed out waiting for {label}; last events={[e.get('type') for e in self.events[-12:]]}")

    def wait_since(self, predicate, since, timeout=40, label=""):
        return self.wait(predicate, timeout=timeout, label=label, since=since)

    def drain(self, seconds):
        deadline = time.time() + seconds
        while time.time() < deadline:
            event = self.read_one(0.15)
            if event is None:
                continue
            self.record(event)

    def prompt(self, text):
        self.query_seq += 1
        self.send({"id": f"m{self.query_seq}", "type": "prompt", "message": text})

    def wait_request(self, predicate, start=0, timeout=40, label=""):
        deadline = time.time() + timeout
        while time.time() < deadline:
            self.drain(0.15)
            rows = self.mock.requests()
            for index in range(start, len(rows)):
                if predicate(rows[index]):
                    return index, rows[index]
            if self.proc is not None and self.proc.poll() is not None:
                break
        raise TimeoutError(f"{self.label}: timed out waiting for request {label}; have {len(self.mock.requests())}")

    def wait_runtime(self, needle, count=1, timeout=40, label=""):
        deadline = time.time() + timeout
        while time.time() < deadline:
            self.drain(0.15)
            try:
                text = self.runtime_log.read_text(encoding="utf-8")
            except OSError:
                text = ""
            if text.count(needle) >= count:
                return text
        raise TimeoutError(f"{self.label}: timed out waiting for runtime {label}")

    def wait_probe(self, timeout=40):
        deadline = time.time() + timeout
        while time.time() < deadline:
            if self.probe_out.is_file() and self.probe_out.stat().st_size:
                return json.loads(self.probe_out.read_text(encoding="utf-8"))
            self.drain(0.2)
            if self.proc is not None and self.proc.poll() is not None:
                break
        raise TimeoutError(f"{self.label}: probe output was not written; stderr={self.stderr_text()[-2000:]}")

    def query(self, request_type):
        self.query_seq += 1
        identifier = f"q-{request_type}-{self.query_seq}"
        self.send({"id": identifier, "type": request_type})
        response = self.wait(lambda event: event.get("id") == identifier, timeout=30, label=request_type)
        return response.get("data", {})

    def dump_debug(self):
        try:
            (self.root / "debug.json").write_text(
                json.dumps(
                    {
                        "events": self.events,
                        "ui": self.ui,
                        "requests": self.mock.requests(),
                        "stderr": self.stderr_text(),
                    },
                    indent=2,
                )
                + "\n",
                encoding="utf-8",
            )
        except OSError:
            pass

    def runtime_rows(self):
        try:
            lines = self.runtime_log.read_text(encoding="utf-8").splitlines()
        except OSError:
            return []
        rows = []
        for line in lines:
            try:
                rows.append(json.loads(line))
            except json.JSONDecodeError:
                pass
        return rows

    def kill(self, close_mock=True):
        if self.proc is not None:
            try:
                if self.proc.stdin:
                    self.proc.stdin.close()
            except (OSError, ValueError):
                pass
            try:
                self.proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                try:
                    self.proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    pass
            self.proc = None
        if self.stderr_file is not None:
            try:
                self.stderr_file.close()
            except (OSError, ValueError):
                pass
            self.stderr_file = None
        self.mock.stop(close=close_mock)


def normal_tools(tools):
    names = set(tools)
    return (
        {"read", "bash", "edit", "write"} <= names
        and "probe_tool" in names
        and not ({"grep", "find", "ls"} & names)
    )


def plan_tools(tools):
    names = set(tools)
    return (
        {"read", "bash", "grep", "find", "ls"} <= names
        and "probe_tool" in names
        and "edit" not in names
        and "write" not in names
    )


def check_scratch(session):
    scratch = session.cwd / "scratch.txt"
    check(scratch.is_file(), f"{session.label}: scratch.txt disappeared")
    check(scratch.read_text(encoding="utf-8") == "keep me\n",
          f"{session.label}: scratch.txt changed to {scratch.read_text(encoding='utf-8')!r}")


def assert_helper_result(label, result, expected_cases):
    check(result.get("host") == label, f"{label}: probe reported host {result.get('host')!r}")
    check(result.get("count") == 33, f"{label}: expected 33 cases, got {result.get('count')}")
    check(result.get("passed") == 33, f"{label}: expected 33 passing cases, got {result.get('passed')} ({result.get('failed')} failed)")
    control = result.get("control") or {}
    check(control.get("passed") is True, f"{label}: shim did not reject a known-wrong expectation: {control}")
    rows = result.get("cases") or []
    titles = [row.get("title") for row in rows]
    check(titles == [title for _line, title in expected_cases],
          f"{label}: case titles/order differ from pinned suite")
    for row in rows:
        check(row.get("status") == "passed", f"{label}: case failed: {row.get('title')}: {row.get('error')}")


def run_helper_probe(binary, label, work, expected_cases):
    session = Session(
        binary,
        work / "helper-hosts",
        label,
        "Stay in plan mode",
        [work / "loader.ts", work / "examples/extensions/plan-mode/index.ts"],
    )
    started = time.monotonic()
    try:
        session.start()
        result = session.wait_probe()
        seconds = round(time.monotonic() - started, 3)
    finally:
        stderr = session.stderr_text()
        session.kill()
    assert_helper_result(label, result, expected_cases)
    return result, seconds, stderr


def run_stay(binary, label, work):
    session = Session(
        binary,
        work / "interactive-hosts",
        f"stay-{label}",
        "Stay in plan mode",
        [work / "runtime.ts", work / "examples/extensions/plan-mode/index.ts"],
    )
    (session.cwd / "scratch.txt").write_text("keep me\n", encoding="utf-8")
    started = time.monotonic()
    try:
        session.start()

        # Normal mode: built-in write tools plus the unmanaged custom tool.
        start = len(session.mock.requests())
        session.prompt("CALL_SAFE one")
        _index, request = session.wait_request(
            lambda row: row["last_user"] == "CALL_SAFE one" and normal_tools(row["tools"]),
            start=start,
            label="normal safe tools",
        )
        normal_mode_tools = request["tools"]
        session.wait_runtime('"fake-bash"', count=1, label="normal fake bash")
        _index, observed = session.wait_request(
            lambda row: row["messages"][-1].get("role") == "tool"
            and "FAKE-BASH:ls -la" in message_text(row["messages"][-1]),
            start=start,
            label="normal tool result",
        )
        check(set(normal_mode_tools) == {"read", "bash", "edit", "write", "probe_tool"},
              f"{label}: unexpected normal tool list {normal_mode_tools}")
        check_scratch(session)

        # /plan enables read-only mode and preserves the custom tool.
        since = len(session.events)
        start = len(session.mock.requests())
        session.prompt("/plan")
        session.prompt("CALL_SAFE two")
        _index, request = session.wait_request(
            lambda row: row["last_user"] == "CALL_SAFE two" and plan_tools(row["tools"]),
            start=start,
            label="plan safe tools",
        )
        plan_mode_tools = request["tools"]
        session.wait(lambda event: event.get("method") == "notify"
                     and event.get("message") == "Plan mode enabled. Built-in write tools disabled.",
                     timeout=60, label="plan enabled notify", since=since)
        session.wait_runtime('"fake-bash"', count=2, label="plan fake bash")
        session.wait_request(
            lambda row: row["messages"][-1].get("role") == "tool"
            and "FAKE-BASH:ls -la" in message_text(row["messages"][-1]),
            start=start,
            label="plan tool result",
        )
        check(not ({"edit", "write"} & set(plan_mode_tools)),
              f"{label}: plan mode exposed edit/write: {plan_mode_tools}")
        check_scratch(session)

        # A destructive command reaches the real tool_call hook and is blocked
        # before the fake executor can run.
        start = len(session.mock.requests())
        session.prompt("CALL_BLOCKED three")
        session.wait_request(
            lambda row: row["last_user"] == "CALL_BLOCKED three" and plan_tools(row["tools"]),
            start=start,
            label="blocked plan tools",
        )
        session.wait_runtime("rm scratch.txt", count=1, label="blocked hook")
        _index, blocked = session.wait_request(
            lambda row: row["messages"][-1].get("role") == "tool"
            and "Plan mode: command blocked (not allowlisted)." in message_text(row["messages"][-1])
            and "Command: rm scratch.txt" in message_text(row["messages"][-1]),
            start=start,
            label="blocked tool result",
        )
        blocked_text = message_text(blocked["messages"][-1])
        check("Use /plan to disable plan mode first." in blocked_text,
              f"{label}: blocked message lacks /plan guidance: {blocked_text!r}")
        check_scratch(session)
        fake_commands = [row.get("command") for row in session.runtime_rows() if row.get("op") == "fake-bash"]
        check(BLOCKED_COMMAND not in fake_commands,
              f"{label}: blocked command reached the fake executor: {fake_commands}")
        check(any(row.get("op") == "tool_call" and row.get("toolName") == "bash"
                  and (row.get("input") or {}).get("command") == BLOCKED_COMMAND
                  for row in session.runtime_rows()),
              f"{label}: blocked command did not reach the tool_call hook")
        blocked_end = session.wait(
            lambda event: event.get("type") == "tool_execution_end"
            and event.get("toolName") == "bash"
            and event.get("isError") is True,
            timeout=10,
            label="blocked tool_execution_end",
        )
        check("Plan mode: command blocked" in json.dumps(blocked_end),
              f"{label}: tool_execution_end lacks block reason")

        # Model plan -> extracted todos -> select -> stay.
        since = len(session.events)
        start = len(session.mock.requests())
        session.prompt("PLAN_PROMPT")
        session.wait_request(
            lambda row: row["last_user"] == "PLAN_PROMPT" and plan_tools(row["tools"]),
            start=start,
            label="plan prompt tools",
        )
        session.wait_request(lambda row: row.get("response") == "Plan:", start=start, label="plan response")
        session.wait_since(lambda event: event.get("type") == "turn_end", since, timeout=60, label="plan turn_end")
        # /todos is a command, so it flushes the deferred agent_end/select
        # without starting another model turn.
        session.prompt("/todos")
        select = session.wait_since(
            lambda event: event.get("type") == "extension_ui_request" and event.get("method") == "select",
            since,
            timeout=60,
            label="stay select",
        )
        check(select.get("options") == EXPECTED_SELECT, f"{label}: unexpected select options {select.get('options')}")
        check(session.select_choices[-1] == "Stay in plan mode", f"{label}: did not answer stay")
        notify = session.wait_since(
            lambda event: event.get("type") == "extension_ui_request"
            and event.get("method") == "notify"
            and "Plan Progress" in (event.get("message") or ""),
            since,
            timeout=60,
            label="stay todos notify",
        )
        expected_notify = "Plan Progress:\n1. ○ Inspect the project files\n2. ○ README documentation"
        check(notify.get("message", "").strip() == expected_notify,
              f"{label}: unexpected todos notify {notify.get('message')!r}")
        session.drain(0.5)

        entries = session.query("get_entries").get("entries", [])
        states = [entry for entry in entries
                  if entry.get("type") == "custom" and entry.get("customType") == "plan-mode"]
        custom_messages = [entry for entry in entries if entry.get("type") == "custom_message"]
        check(states, f"{label}: no plan-mode state entries")
        state = states[-1].get("data") or {}
        check(state.get("enabled") is True, f"{label}: plan mode was not persisted as enabled: {state}")
        check(state.get("todos") == EXPECTED_TODOS,
              f"{label}: persisted todos differ: {state.get('todos')}")
        check(set(state.get("toolsBeforePlanMode") or []) >= {"read", "bash", "edit", "write", "probe_tool"},
              f"{label}: toolsBeforePlanMode lost the custom tool: {state.get('toolsBeforePlanMode')}")
        check(any(entry.get("customType") == "plan-mode-context"
                  and "[PLAN MODE ACTIVE]" in (entry.get("content") or "")
                  for entry in custom_messages),
              f"{label}: plan-mode context message missing")
        check(any(event.get("method") == "setStatus" and event.get("statusKey") == "plan-mode"
                  and "plan" in (event.get("statusText") or "").lower()
                  for event in session.ui),
              f"{label}: plan-mode status was not set")

        # /plan off restores the normal tool set and clears the plan state.
        start = len(session.mock.requests())
        session.prompt("/plan")
        session.prompt("CALL_SAFE off")
        _index, request = session.wait_request(
            lambda row: row["last_user"] == "CALL_SAFE off" and normal_tools(row["tools"]),
            start=start,
            label="plan off safe tools",
        )
        check(set(request["tools"]) == {"read", "bash", "edit", "write", "probe_tool"},
              f"{label}: normal tools were not restored: {request['tools']}")
        session.wait_runtime('"fake-bash"', count=3, label="plan off fake bash")
        session.wait(
            lambda event: event.get("method") == "notify"
            and event.get("message") == "Plan mode disabled. Full access restored.",
            timeout=60,
            label="plan disabled notify",
        )
        session.drain(0.4)
        entries = session.query("get_entries").get("entries", [])
        states = [entry for entry in entries
                  if entry.get("type") == "custom" and entry.get("customType") == "plan-mode"]
        final_state = states[-1].get("data") or {}
        check(final_state.get("enabled") is False, f"{label}: plan mode not disabled: {final_state}")
        check(final_state.get("todos") == [], f"{label}: todos not cleared on disable: {final_state}")
        check(final_state.get("executing") is False, f"{label}: execution flag not reset: {final_state}")
        check_scratch(session)

        seconds = round(time.monotonic() - started, 3)
        return {
            "seconds": seconds,
            "normal_mode_tools": normal_mode_tools,
            "plan_mode_tools": plan_mode_tools,
            "scratch_preserved": True,
            "select_options": select.get("options"),
            "todos": state.get("todos"),
            "blocked_message": blocked_text,
            "entries": {"plan_mode_states": len(states), "custom_messages": len(custom_messages)},
        }
    except Exception:
        session.dump_debug()
        raise
    finally:
        session.kill()


def run_execute(binary, label, work):
    session = Session(
        binary,
        work / "interactive-hosts",
        f"exec-{label}",
        "Execute the plan (track progress)",
        [work / "runtime.ts", work / "examples/extensions/plan-mode/index.ts"],
    )
    (session.cwd / "scratch.txt").write_text("keep me\n", encoding="utf-8")
    started = time.monotonic()
    try:
        session.start()
        since = len(session.events)
        start = len(session.mock.requests())
        session.prompt("/plan")
        session.prompt("PLAN_PROMPT")
        session.wait_request(
            lambda row: row["last_user"] == "PLAN_PROMPT" and plan_tools(row["tools"]),
            start=start,
            label="exec plan tools",
        )
        session.wait_request(lambda row: row.get("response") == "Plan:", start=start, label="exec plan response")
        session.wait_since(lambda event: event.get("type") == "turn_end", since, timeout=60, label="exec plan turn_end")
        session.prompt("/todos")
        select = session.wait_since(
            lambda event: event.get("type") == "extension_ui_request" and event.get("method") == "select",
            since,
            timeout=60,
            label="exec select",
        )
        check(select.get("options") == EXPECTED_SELECT, f"{label}: unexpected select options {select.get('options')}")
        check(session.select_choices[-1] == "Execute the plan (track progress)",
              f"{label}: did not answer execute")
        _index, exec_request = session.wait_request(
            lambda row: row["last_user"].startswith("Execute the plan.")
            and row.get("response") == "[DONE:1]",
            start=start,
            label="exec [DONE:1]",
            timeout=45,
        )
        check({"read", "bash", "edit", "write"} <= set(exec_request["tools"]),
              f"{label}: execution did not restore write tools: {exec_request['tools']}")
        check("probe_tool" in exec_request["tools"],
              f"{label}: execution dropped the custom tool: {exec_request['tools']}")

        start = len(session.mock.requests())
        session.prompt("continue execution")
        session.wait_request(
            lambda row: row["last_user"] == "continue execution" and row.get("response") == "[DONE:2]",
            start=start,
            label="exec [DONE:2]",
            timeout=45,
        )
        session.drain(2.0)

        entries = session.query("get_entries").get("entries", [])
        states = [entry for entry in entries
                  if entry.get("type") == "custom" and entry.get("customType") == "plan-mode"]
        custom_messages = [entry for entry in entries if entry.get("type") == "custom_message"]
        check(states, f"{label}: no plan-mode state entries after execution")
        executing_states = [entry.get("data") or {} for entry in states
                            if (entry.get("data") or {}).get("executing") is True]
        check(executing_states, f"{label}: no executing plan state")
        executed = executing_states[-1]
        check(executed.get("enabled") is False, f"{label}: executing state still enabled: {executed}")
        check(executed.get("todos") == [
            {"step": 1, "text": "Inspect the project files", "completed": True},
            {"step": 2, "text": "README documentation", "completed": True},
        ], f"{label}: executed todos differ: {executed.get('todos')}")
        final_state = states[-1].get("data") or {}
        check(final_state.get("enabled") is False, f"{label}: plan mode not reset: {final_state}")
        check(final_state.get("executing") is False, f"{label}: execution mode not reset: {final_state}")
        check(final_state.get("todos") == [], f"{label}: final todos not cleared: {final_state}")

        by_type = {}
        for entry in custom_messages:
            by_type.setdefault(entry.get("customType"), []).append(entry.get("content") or "")
        check("plan-todo-list" in by_type, f"{label}: plan-todo-list message missing")
        check("plan-mode-execute" in by_type, f"{label}: plan-mode-execute message missing")
        check("plan-complete" in by_type, f"{label}: plan-complete message missing")
        check("plan-execution-context" in by_type, f"{label}: plan-execution-context message missing")
        todo_list = "\n".join(by_type["plan-todo-list"])
        execute_message = "\n".join(by_type["plan-mode-execute"])
        complete_message = "\n".join(by_type["plan-complete"])
        execution_context = "\n".join(by_type["plan-execution-context"])
        for needle in ("**Plan Steps (2):**", "1. ☐ Inspect the project files", "2. ☐ README documentation"):
            check(needle in todo_list, f"{label}: plan-todo-list lacks {needle!r}: {todo_list!r}")
        for needle in ("Execute the plan.", "Start with: Inspect the project files", "[DONE:n]"):
            check(needle in execute_message, f"{label}: plan-mode-execute lacks {needle!r}: {execute_message!r}")
        for needle in ("**Plan Complete!**", "~~Inspect the project files~~", "~~README documentation~~"):
            check(needle in complete_message, f"{label}: plan-complete lacks {needle!r}: {complete_message!r}")
        check("[EXECUTING PLAN - Full tool access enabled]" in execution_context,
              f"{label}: execution context lacks the full-access marker: {execution_context!r}")

        # The completed flow leaves the session in normal mode; one safe call
        # proves the write tools are still available and the fake executor is
        # the only bash implementation used.
        start = len(session.mock.requests())
        session.prompt("CALL_SAFE after")
        _index, request = session.wait_request(
            lambda row: row["last_user"] == "CALL_SAFE after" and normal_tools(row["tools"]),
            start=start,
            label="post-exec normal tools",
        )
        check(set(request["tools"]) == {"read", "bash", "edit", "write", "probe_tool"},
              f"{label}: post-exec normal tools differ: {request['tools']}")
        session.wait_runtime('"fake-bash"', count=1, label="post-exec fake bash")
        check_scratch(session)

        seconds = round(time.monotonic() - started, 3)
        return {
            "seconds": seconds,
            "exec_tools": exec_request["tools"],
            "select_options": select.get("options"),
            "todos": executed.get("todos"),
            "messages": {
                "plan-todo-list": todo_list,
                "plan-mode-execute": execute_message,
                "plan-complete": complete_message,
                "plan-execution-context": execution_context,
            },
            "scratch_preserved": True,
        }
    except Exception:
        session.dump_debug()
        raise
    finally:
        session.kill()


def extract_archive(archive, destination):
    destination.mkdir(parents=True, exist_ok=True)
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(destination)
        return
    with tarfile.open(archive, "r:gz") as bundle:
        try:
            bundle.extractall(destination, filter="data")
        except TypeError:
            bundle.extractall(destination)


def run_distribution(upstream, rust_binary, work):
    out_dir = work / "distribution"
    if out_dir.exists():
        shutil.rmtree(out_dir)
    command = [
        sys.executable,
        str(ROOT / "scripts/package_distribution.py"),
        "--binary",
        str(rust_binary),
        "--target",
        host_target(),
        "--pinned-coding-agent",
        str(upstream / "packages/coding-agent"),
        "--pinned-root",
        str(upstream),
        "--out-dir",
        str(out_dir),
        "--source-root",
        str(ROOT),
        "--source-revision",
        git_revision(ROOT),
    ]
    result = subprocess.run(command, cwd=ROOT, text=True, capture_output=True)
    check(result.returncode == 0,
          f"package_distribution.py failed:\nstdout={result.stdout}\nstderr={result.stderr}")
    manifests = sorted(out_dir.glob("*.manifest.json"))
    check(len(manifests) == 1, f"expected one distribution manifest, found {manifests}")
    manifest_path = manifests[0]
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    by_path = {row["path"]: row for row in manifest.get("files", [])}
    expected = {
        f"examples/extensions/plan-mode/{name}": sha256_file(upstream / PLAN_DIR / name)
        for name in ASSETS
    }
    for relative, digest in expected.items():
        check(relative in by_path, f"distribution manifest omits {relative}")
        check(by_path[relative]["sha256"] == digest,
              f"distribution {relative} hash {by_path[relative]['sha256']} != pinned {digest}")
    archive = out_dir / manifest["archive"]
    check(archive.is_file(), f"distribution archive missing: {archive}")
    extract_dir = out_dir / "extract"
    extract_archive(archive, extract_dir)
    stage = extract_dir / manifest["name"]
    check(stage.is_dir(), f"archive did not contain stage directory {manifest['name']}")
    for relative, digest in expected.items():
        extracted = stage / relative
        check(extracted.is_file(), f"archive omits {relative}")
        check(sha256_file(extracted) == digest,
              f"archive {relative} differs from pinned source")
    check("examples/extensions/plan-mode/README.md" in by_path,
          "plan-mode README was not staged")
    check(PIN in manifest.get("pinned_upstream", {}).get("path", ""),
          f"manifest does not name the pinned revision: {manifest.get('pinned_upstream')}")
    return {
        "archive": archive.name,
        "archive_sha256": sha256_file(archive),
        "manifest_sha256": sha256_file(manifest_path),
        "target": host_target(),
        "asset_sha256": expected,
        "staged_files": len(manifest.get("files", [])),
        "note": (
            "The archive and manifest hashes cover the full release and vary with the "
            "binary build; the staged and extracted plan-mode asset hashes are the stable check."
        ),
    }


def version_of(binary):
    result = subprocess.run([str(binary), "--version"], text=True, capture_output=True, timeout=20)
    text = (result.stdout or result.stderr).strip().splitlines()
    return text[0] if text else ""


def build_report(pin, evidence, expected_cases, helper, stay, execute, distribution, seconds, argv):
    helper_titles = {row["title"]: row for row in helper["official"]["result"]["cases"]}
    rows = []
    for line, title in expected_cases:
        row = helper_titles.get(title) or {}
        rows.append(
            {
                "line": line,
                "title": title,
                "status": "verified",
                "fullName": row.get("fullName", title),
                "evidence": "tests/reference/plan-mode-suite.py::run_helper_probe",
                "check": (
                    "Pinned Vitest body passed in the official Pi 1.0.0 and Rust extension hosts; "
                    f"the untouched utils.ts has SHA-256 {UTILS_SHA256}; only the vitest import line "
                    "was replaced by tests/reference/plan-mode-probe/vitest-shim.ts."
                ),
            }
        )
    return {
        "suite": SUITE,
        "pin": pin,
        "argv": argv,
        "command": " ".join(argv),
        "seconds": seconds,
        "hosts": {
            "official": {
                "binary": helper["official"]["binary"],
                "version": helper["official"]["version"],
                "probe_seconds": helper["official"]["seconds"],
                "stay_seconds": stay["official"]["seconds"],
                "execute_seconds": execute["official"]["seconds"],
            },
            "rust": {
                "binary": helper["rust"]["binary"],
                "version": helper["rust"]["version"],
                "probe_seconds": helper["rust"]["seconds"],
                "stay_seconds": stay["rust"]["seconds"],
                "execute_seconds": execute["rust"]["seconds"],
            },
        },
        "pinned_assets": evidence["pinned_assets"],
        "distribution": distribution,
        "oracle": {
            "runner": "pinned vitest bodies in real extension hosts",
            "cases": 33,
            "shim": "tests/reference/plan-mode-probe/vitest-shim.ts",
            "control": "the shim rejected a known-wrong expectation in both hosts",
            "shim_sha256": sha256_file(PROBE_DIR / "vitest-shim.ts"),
            "loader_sha256": sha256_file(PROBE_DIR / "loader.ts"),
            "runtime_sha256": sha256_file(PROBE_DIR / "runtime.ts"),
        },
        "runtime_checks": {
            "official": {"stay": stay["official"], "execute": execute["official"]},
            "rust": {"stay": stay["rust"], "execute": execute["rust"]},
        },
        "notes": [
            "The plan-mode extension is the unmodified Pi 1.0.0 example; the test file is byte-identical except for its single vitest import line.",
            "src/plan_mode.rs is not built, imported, or called by this adapter. The host adapter is the shipped src/extensions/host.cjs (Rust host) or the official Pi binary's Bun loader.",
            "The interactive checks use a local loopback mock provider and a fake bash tool that never executes a shell command.",
            "The distribution check runs scripts/package_distribution.py and hash-compares the staged/extracted plan-mode assets with the pinned checkout.",
            "A timed-out interactive host session is retried up to three times; any retry error is retained in runtime_checks.",
        ],
        "cases": rows,
    }


def run_with_retry(run, label, attempts=3):
    """Retry a timed-out interactive session and retain the timeout errors."""
    failures = []
    for attempt in range(1, attempts + 1):
        tag = label if attempt == 1 else f"{label}-retry{attempt}"
        try:
            result = run(tag)
            if failures:
                result["retries"] = failures
            return result
        except TimeoutError as error:
            failures.append(str(error))
            print(f"   retry {label}: {error}", flush=True)
            time.sleep(1)
    raise TimeoutError(f"{label}: timed out after {attempts} attempts: " + " | ".join(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", required=True, type=Path, help="pinned Pi 1.0.0 checkout")
    parser.add_argument("--pi", required=True, type=Path, help="official Pi 1.0.0 executable")
    parser.add_argument("--rust", required=True, type=Path, help="Rust pi-port executable")
    parser.add_argument("--report", type=Path, help="write the evidence report here")
    parser.add_argument("--work", type=Path, help="keep the isolated work tree here")
    parser.add_argument("--keep", action="store_true", help="keep the work tree after the run")
    args = parser.parse_args()

    upstream = args.upstream.resolve(strict=True)
    pi_binary = args.pi.resolve(strict=True)
    rust_binary = args.rust.resolve(strict=True)
    work = args.work or Path(tempfile.mkdtemp(prefix="pi-plan-mode-suite-"))
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)

    started = time.monotonic()
    try:
        pin = verify_upstream(upstream)
        evidence, expected_cases = prepare_work(upstream, work)
        check(len(expected_cases) == 33, f"expected 33 pinned cases, found {len(expected_cases)}")

        helper = {}
        for label, binary in (("official", pi_binary), ("rust", rust_binary)):
            print(f"== helper probe: {label} ==", flush=True)
            result, seconds, stderr = run_helper_probe(binary, label, work, expected_cases)
            helper[label] = {
                "binary": str(binary),
                "version": version_of(binary),
                "seconds": seconds,
                "result": result,
                "stderr": stderr,
            }
        check([row["title"] for row in helper["official"]["result"]["cases"]]
              == [row["title"] for row in helper["rust"]["result"]["cases"]],
              "official and Rust hosts registered different case sets")

        stay = {}
        execute = {}
        for label, binary in (("official", pi_binary), ("rust", rust_binary)):
            print(f"== interactive stay: {label} ==", flush=True)
            stay[label] = run_with_retry(lambda tag: run_stay(binary, tag, work), label)
            print(f"== interactive execute: {label} ==", flush=True)
            execute[label] = run_with_retry(lambda tag: run_execute(binary, tag, work), label)

        print("== distribution ==", flush=True)
        distribution = run_distribution(upstream, rust_binary, work)

        seconds = round(time.monotonic() - started, 3)
        evidence["pinned_assets"] = {
            "upstream_revision": pin,
            "plan_mode_dir": PLAN_DIR,
            "asset_sha256": evidence["asset_hashes"],
            "test_path": SUITE,
            "pinned_test_sha256": evidence["pinned_test_sha256"],
            "generated_test_sha256": evidence["generated_test_sha256"],
            "round_trip_sha256": evidence["round_trip_sha256"],
            "vitest_import_replacement": {"from": VITEST_IMPORT, "to": SHIM_IMPORT},
        }
        argv = [
            "{python}",
            "tests/reference/plan-mode-suite.py",
            "--upstream",
            "{upstream}",
            "--pi",
            "{pi}",
            "--rust",
            "{rust}",
        ]
        report = build_report(pin, evidence, expected_cases, helper, stay, execute, distribution, seconds, argv)
        if args.report:
            args.report.parent.mkdir(parents=True, exist_ok=True)
            args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        summary = {
            "suite": SUITE,
            "pin": pin,
            "cases": len(report["cases"]),
            "verified": sum(row["status"] == "verified" for row in report["cases"]),
            "hosts": ["official", "rust"],
            "distribution_sha256": distribution["archive_sha256"],
            "seconds": seconds,
            "report": str(args.report) if args.report else None,
        }
        print(json.dumps(summary, indent=2), flush=True)
        return 0
    finally:
        if not args.keep and not args.work:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        import traceback

        traceback.print_exc()
        print(f"plan-mode suite failed: {error}", file=sys.stderr)
        sys.exit(1)
