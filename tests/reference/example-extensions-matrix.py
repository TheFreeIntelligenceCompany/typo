#!/usr/bin/env python3
"""Differential matrix for the official example extensions reported at fe958d3.

Usage: python3 tests/reference/example-extensions-matrix.py PI RUST [EXAMPLES_DIR]

The dogfood report says "13 of the official examples fail to load"; the table
behind that sentence lists eight export groups, and the actual load matrix has
14 module-import failures.  This fixture covers all 14 files explicitly.

Each example is always loaded in RPC mode and its registered command surface is
compared.  Examples that can be driven without a TUI are also exercised with a
local, deterministic provider:

* tools registered by the example are called by the model;
* tool output/details/errors and the resulting files are compared;
* the custom-compaction hook is driven through RPC manual compaction;
* github-issue-autocomplete's session-start preload is exercised with a fake
  ``gh`` and a local git remote.

Interactive examples are reported as LOAD-ONLY with the reason.  They are not
silently counted as exercised.

EXAMPLES_DIR defaults to $PI_EXAMPLES_DIR or the pinned reference checkout.
No live provider, API key, network download, or user configuration is used.
"""
import http.server
import json
import os
import re
import select
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path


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

FAILING_EXAMPLES = [
    "bash-spawn-hook.ts",
    "ssh.ts",
    "built-in-tool-renderer.ts",
    "minimal-mode.ts",
    "handoff.ts",
    "qna.ts",
    "custom-compaction.ts",
    "custom-header.ts",
    "tool-override.ts",
    "truncated-tool.ts",
    "overlay-qa-tests.ts",
    "summarize.ts",
    "tools.ts",
    "github-issue-autocomplete.ts",
]

EXPECTED_COMMANDS = {
    "bash-spawn-hook.ts": [],
    "ssh.ts": [],
    "built-in-tool-renderer.ts": [],
    "minimal-mode.ts": [],
    "handoff.ts": ["handoff"],
    "qna.ts": ["qna"],
    "custom-compaction.ts": [],
    "custom-header.ts": ["builtin-header"],
    "tool-override.ts": ["read-log"],
    "truncated-tool.ts": [],
    "overlay-qa-tests.ts": [
        "overlay-animation",
        "overlay-anchors",
        "overlay-margins",
        "overlay-stack",
        "overlay-overflow",
        "overlay-edge",
        "overlay-percent",
        "overlay-maxheight",
        "overlay-sidepanel",
        "overlay-toggle",
        "overlay-passive",
        "overlay-focus",
        "overlay-streaming",
    ],
    "summarize.ts": ["summarize"],
    "tools.ts": ["tools"],
    "github-issue-autocomplete.ts": [],
}

LOAD_ONLY = {
    "handoff.ts": "the /handoff flow requires TUI custom UI, editor, and fork UI",
    "qna.ts": "the /qna flow requires TUI custom UI and editor access",
    "custom-header.ts": "session_start installs a header only when mode == tui",
    "overlay-qa-tests.ts": "all commands open TUI overlays through ctx.ui.custom",
    "summarize.ts": "the summary viewer is a TUI custom component",
    "tools.ts": "the /tools command returns early unless mode == tui",
}

BASE_FILES = {
    "alpha.txt": "alpha\nBeta\ngamma\n",
    "edit.txt": "alpha\nbeta\ngamma\n",
    ".env": "SECRET=do-not-read\n",
    "sub/nested.txt": "nested\n",
}

TOOL_OVERRIDE_ALLOWED = 'CALL [["read", {"path": "alpha.txt"}], ["read", {"path": ".env"}]]'

EXERCISES = {
    "bash-spawn-hook.ts": [
        {
            "name": "spawn-hook-env",
            "prompt": 'CALL [["bash", {"command": "printf \\"HOOK:%s PROFILE:%s\\" \\"$PI_SPAWN_HOOK\\" \\"$PI_PROFILE\\""}]]',
            "profile": "export PI_PROFILE=1\n",
        }
    ],
    "ssh.ts": [
        {
            "name": "local-fallback",
            "prompt": 'CALL [["read", {"path": "alpha.txt"}], ["bash", {"command": "printf SSH-LOCAL"}]]',
        }
    ],
    "built-in-tool-renderer.ts": [
        {
            "name": "delegated-tools",
            "prompt": (
                'CALL [["read", {"path": "alpha.txt"}], '
                '["write", {"path": "written.txt", "content": "written body\\n"}], '
                '["edit", {"path": "edit.txt", "edits": [{"oldText": "beta", "newText": "BETA"}]}], '
                '["bash", {"command": "printf BUILTIN"}]]'
            ),
            "files": {"written.txt": "written body\n", "edit.txt": "alpha\nBETA\ngamma\n"},
        }
    ],
    "minimal-mode.ts": [
        {
            "name": "builtin-definitions",
            "prompt": (
                'CALL [["read", {"path": "alpha.txt"}], '
                '["write", {"path": "minimal.txt", "content": "minimal body\\n"}], '
                '["ls", {"path": "sub"}], '
                '["bash", {"command": "printf MINIMAL"}]]'
            ),
            "files": {"minimal.txt": "minimal body\n"},
        }
    ],
    "tool-override.ts": [
        {
            "name": "audit-and-block",
            "prompt": TOOL_OVERRIDE_ALLOWED,
            "agent_files": {"read-access.log": "audit"},
        }
    ],
    "truncated-tool.ts": [
        {
            "name": "no-matches",
            "prompt": 'CALL [["rg", {"pattern": "absent-pattern", "path": "."}]]',
        },
        {
            "name": "truncates-head",
            "prompt": 'CALL [["rg", {"pattern": "needle", "path": "many.txt"}]]',
            "many_lines": 2100,
        },
    ],
    "github-issue-autocomplete.ts": [
        {
            "name": "preload-issues",
            "prompt": "WAIT hello",
            "github": True,
        }
    ],
    "custom-compaction.ts": [
        {
            "name": "manual-compaction",
            "mode": "rpc-compact",
        }
    ],
}


class MockProvider:
    """Small deterministic OpenAI-compatible server (local loopback only)."""

    def __init__(self):
        self.requests = []
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
                outer.requests.append(body)
                messages = body.get("messages", [])
                last = messages[-1] if messages else {}
                text = last_text(last)
                if text.startswith("WAIT "):
                    # github-issue-autocomplete starts its preload from
                    # session_start without awaiting it. Keep the turn alive
                    # long enough for the fake child to record its invocation.
                    time.sleep(2.0)

                if last.get("role") == "tool" or (
                    last.get("role") == "user"
                    and len(messages) > 1
                    and messages[-2].get("role") == "tool"
                ):
                    outputs = [last_text(message) for message in messages if message.get("role") == "tool"]
                    self._sse({"content": "RESULTS:" + "\n---\n".join(outputs)[:4000]}, "stop")
                elif last.get("role") == "user" and text.startswith("CALL "):
                    calls = json.loads(text[5:])
                    self._sse(
                        {
                            "tool_calls": [
                                {
                                    "index": index,
                                    "id": f"call_{index}",
                                    "type": "function",
                                    "function": {"name": name, "arguments": json.dumps(args)},
                                }
                                for index, (name, args) in enumerate(calls)
                            ]
                        },
                        "tool_calls",
                    )
                elif "context summarization" in json.dumps(messages).lower() or "<conversation>" in json.dumps(messages):
                    self._sse({"content": "## Goal\nMOCK-SUMMARY"}, "stop")
                else:
                    self._sse({"content": "ECHO:" + text[-1500:]}, "stop")

            def _sse(self, delta, finish):
                payload = {
                    "id": "fixture",
                    "object": "chat.completion.chunk",
                    "model": "fixture",
                    "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
                    "usage": {"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110},
                }
                data = b"data: " + json.dumps(payload).encode() + b"\n\ndata: [DONE]\n\n"
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Connection", "close")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.base_url = f"http://127.0.0.1:{self.server.server_port}/v1"

    def clear(self):
        self.requests.clear()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def last_text(message):
    content = message.get("content", "")
    if isinstance(content, str):
        return content
    return "".join(part.get("text", "") for part in content or [] if isinstance(part, dict))


def write_fixture(root, agent, base_url, exercise):
    for name, content in BASE_FILES.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    if profile := exercise.get("profile"):
        (root / ".profile").write_text(profile)
    if lines := exercise.get("many_lines"):
        (root / "many.txt").write_text("".join(f"needle line {index:04}\n" for index in range(lines)))

    if exercise.get("github"):
        subprocess.run(["git", "init", "-q"], cwd=root, check=True)
        subprocess.run(
            ["git", "remote", "add", "origin", "https://github.com/example/fixture.git"],
            cwd=root,
            check=True,
        )
        bin_dir = root / "bin"
        bin_dir.mkdir()
        gh = bin_dir / "gh"
        gh.write_text(
            "#!/bin/sh\n"
            'printf "%s\\n" "$*" > "$(dirname "$0")/gh-calls.txt"\n'
            'printf \'[{"number":7,"title":"Issue Seven","state":"OPEN"}]\'\n'
        )
        gh.chmod(0o755)

    (agent / "bin").mkdir(exist_ok=True)
    rg = shutil.which("rg")
    if rg:
        shutil.copy(rg, agent / "bin" / "rg")

    models = {
        "providers": {
            "mock": {
                "baseUrl": base_url,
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
            },
            "google": {
                "baseUrl": base_url,
                "api": "openai-completions",
                "apiKey": "fixture",
                "models": [
                    {
                        "id": "gemini-2.5-flash",
                        "name": "Gemini Flash",
                        "contextWindow": 100000,
                        "maxTokens": 8192,
                    }
                ],
            },
        }
    }
    (agent / "models.json").write_text(json.dumps(models))
    settings = {"defaultProvider": "mock", "defaultModel": "mock-model"}
    if exercise.get("mode") == "rpc-compact":
        settings["compaction"] = {"enabled": False, "keepRecentTokens": 1, "reserveTokens": 10}
    (agent / "settings.json").write_text(json.dumps(settings))


def base_env(work, agent):
    env = dict(
        _inherited(),
        HOME=str(work),
        PI_CODING_AGENT_DIR=str(agent),
        PI_OFFLINE="1",
        PI_SKIP_VERSION_CHECK="1",
        NO_COLOR="1",
        PATH=str(work / "bin") + os.pathsep + os.environ.get("PATH", ""),
    )
    for name in ("MORPH_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY"):
        env.pop(name, None)
    return env


def rpc_command(binary, example, work, env):
    request = '{"id":"commands","type":"get_commands"}\n{"id":"state","type":"get_state"}\n'
    process = subprocess.run(
        [
            str(binary),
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
            "-e",
            str(example),
        ],
        input=request,
        cwd=work,
        env=env,
        capture_output=True,
        text=True,
        timeout=40,
    )
    events = [json.loads(line) for line in process.stdout.splitlines() if line.startswith("{")]
    commands = []
    for event in events:
        if event.get("id") == "commands" and event.get("success"):
            commands = [item["name"] for item in event["data"]["commands"] if item.get("source") == "extension"]
            break
    state_ok = any(event.get("id") == "state" and event.get("success") for event in events)
    errors = [
        event
        for event in events
        if event.get("type") == "extension_error" or event.get("success") is False
    ]
    errors.extend(line for line in process.stderr.splitlines() if "failed to load extension" in line.lower())
    return {
        "state": state_ok,
        "exit": process.returncode,
        "commands": commands,
        "errors": errors,
        "stderr": process.stderr[-1200:],
    }


def json_events(binary, example, exercise, work, env):
    process = subprocess.run(
        [
            str(binary),
            "--mode",
            "json",
            "--offline",
            "--no-session",
            "--no-skills",
            "--no-context-files",
            "--provider",
            "mock",
            "--model",
            "mock-model",
            "-e",
            str(example),
            exercise["prompt"],
        ],
        cwd=work,
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=60,
    )
    events = [json.loads(line) for line in process.stdout.splitlines() if line.startswith("{")]
    results = []
    for event in events:
        if event.get("type") != "message_end":
            continue
        message = event.get("message", {})
        if message.get("role") == "toolResult":
            results.append(
                {
                    "toolCallId": message.get("toolCallId"),
                    "toolName": message.get("toolName"),
                    "isError": message.get("isError"),
                    "content": message.get("content"),
                    "details": message.get("details"),
                }
            )
    errors = [event for event in events if event.get("type") == "extension_error"]
    return {
        "results": sorted(results, key=lambda item: item.get("toolCallId") or ""),
        "extensionErrors": errors,
        "exit": process.returncode,
        "stderr": process.stderr[-1200:],
    }


def rpc_compact(binary, example, work, env):
    process = subprocess.Popen(
        [
            str(binary),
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
            "-e",
            str(example),
        ],
        cwd=work,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    collected = []

    def send(message):
        process.stdin.write(json.dumps(message) + "\n")
        process.stdin.flush()

    def read_until(predicate, timeout):
        deadline = time.time() + timeout
        while time.time() < deadline:
            ready, _, _ = select.select([process.stdout], [], [], 1)
            if not ready:
                continue
            line = process.stdout.readline()
            if not line:
                break
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                continue
            collected.append(event)
            if predicate(event):
                return True
        return False

    send({"id": "seed", "type": "prompt", "message": "seed hello"})
    read_until(lambda event: event.get("type") == "agent_end", 30)
    send({"id": "compact", "type": "compact", "customInstructions": "make summary"})
    compacted = read_until(
        lambda event: event.get("type") in ("compaction_end", "extension_error"),
        40,
    )
    try:
        process.stdin.close()
    except OSError:
        pass
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)
    stderr = process.stderr.read()
    compaction = next(
        (event for event in collected if event.get("type") == "compaction_end"),
        None,
    )
    if compaction:
        result = compaction.get("result") or {}
        compaction = {
            key: compaction.get(key)
            for key in ("type", "reason", "aborted", "willRetry", "errorMessage")
        }
        compaction["result"] = {
            key: result.get(key) for key in ("summary", "tokensBefore", "usage")
        }
    notifications = [
        event.get("message")
        for event in collected
        if event.get("type") == "extension_ui_request" and event.get("method") == "notify"
    ]
    return {
        "compacted": compacted,
        "compaction": compaction,
        "notifications": notifications,
        "extensionErrors": [event for event in collected if event.get("type") == "extension_error"],
        "exit": process.returncode,
        "stderr": stderr[-1200:],
    }


def normalize(value, root, agent):
    if isinstance(value, dict):
        return {key: normalize(item, root, agent) for key, item in value.items()}
    if isinstance(value, list):
        return [normalize(item, root, agent) for item in value]
    if not isinstance(value, str):
        return value
    for path, marker in ((str(agent.resolve()), "<agent>"), (str(root.resolve()), "<root>"), (str(root), "<root>")):
        value = value.replace(path, marker)
    value = re.sub(r"/[^\s\]\n]*pi-rg-[A-Za-z0-9]+", "<rg-temp>", value)
    value = re.sub(r"/[^\s\]\n]*pi-bash-[0-9a-fA-F]+\.log", "<bash-log>", value)
    value = re.sub(r"^\[\d{4}-\d\d-\d\dT[^\]]+\]", "[TIME]", value)
    return value


def read_case_files(root, agent, exercise):
    result = {}
    for name, expected in exercise.get("files", {}).items():
        path = root / name
        result[name] = path.read_text() if path.exists() else {"missing": True, "expected": expected}
    for name, kind in exercise.get("agent_files", {}).items():
        path = agent / name
        if not path.exists():
            result[f"agent/{name}"] = {"missing": True}
            continue
        if kind == "audit":
            # Tool calls in one assistant message may run concurrently, so the
            # read hook can append in either order. Sort by the event text, not
            # the wall-clock prefix, to compare hook decisions deterministically.
            lines = sorted(
                path.read_text().splitlines(),
                key=lambda line: re.sub(r"^\[[^\]]*\] ", "", line),
            )
            result[f"agent/{name}"] = lines
        else:
            result[f"agent/{name}"] = path.read_text()
    if exercise.get("github"):
        path = root / "bin" / "gh-calls.txt"
        result["gh-calls"] = path.read_text().splitlines() if path.exists() else {"missing": True}
    return result


def run_exercise(binary, example, exercise, base_url):
    temporary = Path(tempfile.mkdtemp(prefix="example-matrix-"))
    root = temporary / "work"
    agent = temporary / "agent"
    root.mkdir()
    agent.mkdir()
    try:
        write_fixture(root, agent, base_url, exercise)
        env = base_env(root, agent)
        if exercise.get("mode") == "rpc-compact":
            result = rpc_compact(binary, example, root, env)
        else:
            result = json_events(binary, example, exercise, root, env)
        result["files"] = read_case_files(root, agent, exercise)
        assert result["exit"] == 0 and not result["extensionErrors"], result
        if exercise.get("mode") == "rpc-compact":
            assert result["compacted"] and "MOCK-SUMMARY" in result["compaction"]["result"]["summary"], result
        elif exercise["prompt"].startswith("CALL "):
            calls = json.loads(exercise["prompt"].removeprefix("CALL "))
            assert [r["toolName"] for r in result["results"]] == [name for name, _ in calls], result
            assert all(r["isError"] is False for r in result["results"]), result
        for name, expected in exercise.get("files", {}).items():
            assert result["files"][name] == expected, result["files"]
        if exercise.get("github"):
            assert result["files"]["gh-calls"][0].startswith("issue list "), result
        if exercise.get("agent_files"):
            assert all(isinstance(result["files"]["agent/" + name], list) and result["files"]["agent/" + name]
                       for name in exercise["agent_files"]), result

        if "stderr" in result:
            result["stderr"] = "".join(line for line in result["stderr"].splitlines(keepends=True)
                                       if "ExperimentalWarning: stripTypeScriptTypes" not in line and "trace-warnings" not in line)
        return normalize(result, root, agent)
    finally:
        shutil.rmtree(temporary, ignore_errors=True)


def diff(a, b):
    return json.dumps(a, sort_keys=True) != json.dumps(b, sort_keys=True)


def run_load(binary, example, base_url, expected):
    temporary = Path(tempfile.mkdtemp(prefix="example-load-"))
    root = temporary / "work"
    agent = temporary / "agent"
    root.mkdir()
    agent.mkdir()
    try:
        write_fixture(root, agent, base_url, {})
        env = base_env(root, agent)
        result = rpc_command(binary, example, root, env)
        extension_commands = sorted(name for name in result["commands"] if name not in ("llama", "mcp"))
        result["extensionCommands"] = extension_commands
        result["expectedCommands"] = sorted(expected)
        result["valid"] = (
            result["state"]
            and result["exit"] == 0
            and extension_commands == sorted(expected)
            and not result["errors"]
        )
        return {key: result[key] for key in ("state", "exit", "extensionCommands", "expectedCommands", "valid")}
    finally:
        shutil.rmtree(temporary, ignore_errors=True)


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__.strip())
    pi_binary = Path(sys.argv[1]).resolve()
    rust_binary = Path(sys.argv[2]).resolve()
    examples_dir = Path(
        sys.argv[3]
        if len(sys.argv) > 3
        else os.environ.get("PI_EXAMPLES_DIR", "/tmp/pi-v100-darwin-reference/pi/examples/extensions")
    )
    if not examples_dir.is_dir():
        sys.exit(f"examples directory not found: {examples_dir}")

    provider = MockProvider()
    failures = 0
    load_failures = 0
    load_matches = 0
    exercise_failures = 0
    exercise_matches = 0
    load_only = 0
    exercised = 0
    try:
        # Some broken modules have no expected commands and the CLI still answers get_state.
        with tempfile.TemporaryDirectory() as tmp:
            broken = Path(tmp) / "broken.mjs"
            broken.write_text('import { missingFixtureExport } from "@earendil-works/pi-coding-agent"; export default () => missingFixtureExport();')
            for binary in (pi_binary, rust_binary):
                if run_load(binary, broken, provider.base_url, [])["valid"]:
                    raise AssertionError(f"{binary} accepted a missing export in the negative control")
        for name in FAILING_EXAMPLES:
            example = examples_dir / name
            if not example.is_file():
                print(f"DIFF load {name}: missing {example}")
                failures += 1
                continue
            expected = EXPECTED_COMMANDS[name]
            try:
                pi_load = run_load(pi_binary, example, provider.base_url, expected)
                rust_load = run_load(rust_binary, example, provider.base_url, expected)
            except Exception as error:  # noqa: BLE001
                print(f"DIFF load {name}: {error}")
                failures += 1
                continue
            if not pi_load["valid"] or not rust_load["valid"] or diff(pi_load, rust_load):
                failures += 1
                load_failures += 1
                print(f"DIFF load {name}")
                print(f"  pi:   {json.dumps(pi_load, sort_keys=True)}")
                print(f"  rust: {json.dumps(rust_load, sort_keys=True)}")
            else:
                load_matches += 1
                print(f"MATCH load {name} commands={pi_load['extensionCommands']}")

            for exercise in EXERCISES.get(name, []):
                provider.clear()
                try:
                    pi_result = run_exercise(pi_binary, example, exercise, provider.base_url)
                    pi_requests = len(provider.requests)
                    pi_models = [request.get("model") for request in provider.requests]
                    provider.clear()
                    rust_result = run_exercise(rust_binary, example, exercise, provider.base_url)
                    rust_requests = len(provider.requests)
                    rust_models = [request.get("model") for request in provider.requests]
                except Exception as error:  # noqa: BLE001
                    print(f"DIFF exercise {name}/{exercise['name']}: {error}")
                    failures += 1
                    exercise_failures += 1
                    continue
                if exercise.get("mode") == "rpc-compact":
                    pi_result["providerModels"] = pi_models
                    rust_result["providerModels"] = rust_models
                exercised += 1
                if diff(pi_result, rust_result):
                    failures += 1
                    exercise_failures += 1
                    print(f"DIFF exercise {name}/{exercise['name']}")
                    print(f"  pi requests={pi_requests}:   {json.dumps(pi_result, sort_keys=True)[:4000]}")
                    print(f"  rust requests={rust_requests}: {json.dumps(rust_result, sort_keys=True)[:4000]}")
                else:
                    exercise_matches += 1
                    print(f"MATCH exercise {name}/{exercise['name']}")

            if name in LOAD_ONLY and not EXERCISES.get(name):
                load_only += 1
                print(f"LOAD-ONLY {name}: {LOAD_ONLY[name]}")
    finally:
        provider.close()

    print(
        f"{load_matches}/{len(FAILING_EXAMPLES)} loads matched; "
        f"{exercise_matches}/{exercised} exercise cases matched; "
        f"{load_only} load-only example(s); "
        f"{load_failures} load failure(s), {exercise_failures} exercise failure(s)"
    )
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
