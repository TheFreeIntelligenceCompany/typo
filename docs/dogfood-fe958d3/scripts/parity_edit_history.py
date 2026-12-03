#!/usr/bin/env python3
"""Differential: Pi's in-place edit `prepareArguments` history contract.

    parity_edit_history.py PI RUST [case-filter ...]

For each argument shape this runs both binaries against the deterministic mock
provider, once with a persisted session and once resuming that session, and
compares every observable surface:

  * `message_end` assistant tool call (must stay raw)
  * `tool_execution_start` args (must stay raw)
  * persisted session assistant message (must stay raw)
  * first provider request after resume (replays the raw session message)
  * `turn_end` / `agent_end` assistant tool call and the next live provider
    request (carry Pi's in-place preparation: only edits string/single-object
    rewrites mutate the shared object; the legacy top-level shape returns a
    replacement and leaves history raw)

Nothing is an explicit expectation: a case fails when Pi and pi-port differ or
when a binary breaks the raw/prepared split above.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "fixtures"))
sys.dont_write_bytecode = True
import mock_llm  # noqa: E402

PORT = mock_llm.start()
URL = f"http://127.0.0.1:{PORT}"

# `in_place` marks shapes whose `edits` conversion Pi mutates on the caller's
# object. The legacy top-level rewrite returns a new object, except for the
# `edits` conversion that may already have happened in place alongside it.
CASES = {
    "native_array": ({"path": "f", "edits": [{"oldText": "alpha", "newText": "beta"}]}, False),
    "json_string": ({"path": "f", "edits": '[{"oldText":"alpha","newText":"beta"}]'}, True),
    "json_string_single": ({"path": "f", "edits": '{"oldText":"alpha","newText":"beta"}'}, True),
    "single_object": ({"path": "f", "edits": {"oldText": "alpha", "newText": "beta"}}, True),
    "legacy_top": ({"path": "f", "oldText": "alpha", "newText": "beta"}, False),
    "legacy_plus_array": (
        {"path": "f", "edits": [{"oldText": "alpha", "newText": "beta"}],
         "oldText": "gamma", "newText": "delta"}, False),
    "legacy_plus_string": (
        {"path": "f", "edits": '[{"oldText":"alpha","newText":"beta"}]',
         "oldText": "gamma", "newText": "delta"}, True),
    "invalid_items": ({"path": "f", "edits": "[1]"}, True),
    "not_json": ({"path": "f", "edits": "not json"}, False),
    "number": ({"path": "f", "edits": 7}, False),
    "empty_array": ({"path": "f", "edits": []}, False),
    "invalid_edit_shape": ({"path": "f", "edits": [{"oldText": 1, "newText": "b"}]}, False),
}


def setup(root):
    project, agent, home = root / "project", root / "agent", root / "home"
    for path in (project, agent, home):
        path.mkdir(parents=True)
    (project / "f").write_text("alpha\nbeta\ngamma\n")
    (agent / "models.json").write_text(json.dumps({"providers": {"mock": {
        "baseUrl": URL + "/v1", "api": "openai-completions", "apiKey": "mock-key",
        "models": [{"id": "echo", "contextWindow": 200000, "maxTokens": 4096}]}}}))
    (agent / "settings.json").write_text(json.dumps(
        {"defaultProvider": "mock", "defaultModel": "echo", "retry": {"enabled": False}}))
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin:" + os.path.dirname(shutil.which("node")),
           "HOME": str(home), "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1",
           "LANG": "en_US.UTF-8", "TMPDIR": os.environ.get("TMPDIR", "/tmp")}
    return project, agent, env


def tool_call_args(message):
    return [c.get("arguments") for c in message.get("content", [])
            if isinstance(c, dict) and c.get("type") == "toolCall"]


def first_tool_message(agent_end):
    for message in agent_end.get("messages", []):
        if isinstance(message, dict) and message.get("role") == "assistant" and tool_call_args(message):
            return tool_call_args(message)
    return None


def events(out):
    messages, turns, starts, ends, agent_ends = [], [], [], [], []
    for line in out.decode("utf-8", "backslashreplace").splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        event = json.loads(line)
        kind = event.get("type")
        if kind == "message_end" and isinstance(event.get("message"), dict):
            message = event["message"]
            if message.get("role") == "assistant" and tool_call_args(message):
                messages.append(tool_call_args(message))
        elif kind == "tool_execution_start":
            starts.append(event.get("args"))
        elif kind == "tool_execution_end":
            ends.append(bool(event.get("isError")))
        elif kind == "turn_end":
            calls = tool_call_args(event.get("message") or {})
            if calls:
                turns.append(calls)
        elif kind == "agent_end":
            calls = first_tool_message(event)
            if calls:
                agent_ends.append(calls)
    return {"message_end": messages, "turns": turns, "starts": starts, "errors": ends,
            "agent_ends": agent_ends}


def request_args():
    bodies = [entry["body"] for entry in mock_llm.LOG if "body" in entry]
    for body in reversed(bodies):
        for message in body.get("messages", []):
            if message.get("role") == "assistant" and message.get("tool_calls"):
                return [json.loads(call["function"]["arguments"]) for call in message["tool_calls"]]
    return None


def session_file(agent):
    for path in sorted(agent.glob("sessions/*/*.jsonl")):
        return path
    return None


def stored_tool_args(path):
    for line in path.read_text().splitlines():
        entry = json.loads(line)
        message = entry.get("message") or {}
        if message.get("role") == "assistant" and tool_call_args(message):
            return tool_call_args(message)
    return None


def run(binary, arguments):
    root = Path(tempfile.mkdtemp(prefix="parity-edit-history-"))
    project, agent, env = setup(root)
    base = [binary, "--offline", "--approve", "-t", "edit"]
    prompt = "CALL " + json.dumps([["edit", arguments]])
    mock_llm.LOG.clear()
    mock_llm.HITS.clear()
    first = subprocess.run(base + ["--mode", "json", "-p", prompt], cwd=project, env=env,
                           input=b"", capture_output=True, timeout=60)
    live = request_args()
    record = {"exit": first.returncode, "events": events(first.stdout),
              "live": live, "file": (project / "f").read_text()}
    saved = session_file(agent)
    record["stored"] = stored_tool_args(saved) if saved else None
    if saved:
        mock_llm.LOG.clear()
        mock_llm.HITS.clear()
        second = subprocess.run(base + ["--session", str(saved), "-p", "AFTER RESUME"],
                                cwd=project, env=env, input=b"", capture_output=True, timeout=60)
        record["resume_exit"] = second.returncode
        record["resume"] = request_args()
    else:
        record["resume_exit"] = None
        record["resume"] = None
    shutil.rmtree(root, ignore_errors=True)
    return record


def check(name, arguments, in_place, pi, rust):
    failures = []

    def expect(label, condition, detail):
        if not condition:
            failures.append(f"{label}: {detail}")

    expect("differential", pi == rust,
           f"pi={json.dumps(pi, sort_keys=True)} rust={json.dumps(rust, sort_keys=True)}")
    for label, record in (("pi", pi), ("rust", rust)):
        ev = record["events"]
        raw = [arguments]
        expect(f"{label} exit", record["exit"] == 0 and record["resume_exit"] == 0,
               f"exit={record['exit']} resume_exit={record['resume_exit']}")
        expect(f"{label} message_end", ev["message_end"] == [raw], ev["message_end"])
        expect(f"{label} tool_start", ev["starts"] == raw, ev["starts"])
        expect(f"{label} stored", record["stored"] == raw, record["stored"])
        expect(f"{label} resume", record["resume"] == raw, record["resume"])
        expect(f"{label} turn_end", ev["turns"] == [record["live"]] if record["live"] else False,
               f"turn={ev['turns']} live={record['live']}")
        expect(f"{label} agent_end", ev["agent_ends"] == [record["live"]] if record["live"] else False,
               f"agent_end={ev['agent_ends']} live={record['live']}")
        if in_place:
            expect(f"{label} prepared differs from raw", record["stored"] != record["live"],
                   f"live={record['live']}")
        else:
            expect(f"{label} raw matches live", record["stored"] == record["live"],
                   f"stored={record['stored']} live={record['live']}")
    return failures


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    pi_binary, rust_binary, *filters = sys.argv[1:3] + sys.argv[3:]
    cases = [name for name in CASES
             if not filters or any(item in name for item in filters)]
    different = 0
    for name in cases:
        arguments, in_place = CASES[name]
        pi = run(str(Path(pi_binary).resolve()), arguments)
        rust = run(str(Path(rust_binary).resolve()), arguments)
        failures = check(name, arguments, in_place, pi, rust)
        if failures:
            different += 1
            print("DIFFER", name, flush=True)
            for failure in failures:
                print("   ", failure)
        else:
            print("same  ", name, "in_place=" + str(in_place), flush=True)
    print(f"{len(cases) - different} same, {different} different of {len(cases)}")
    return int(bool(different))


if __name__ == "__main__":
    sys.exit(main())
