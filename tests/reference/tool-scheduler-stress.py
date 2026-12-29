#!/usr/bin/env python3
"""Stress Pi and Rust parallel tool scheduling with deterministic file barriers.

Usage: python3 tests/reference/tool-scheduler-stress.py PI_BINARY RUST_BINARY [SCENARIO]

Scenarios: many-out-of-order, error-out-of-order, simultaneous-errors,
cancel-after-start, cancel-during-preparation, cancel-after-partial.
With no scenario, every scenario runs.
"""
import http.server
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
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

FIXTURE = Path(__file__).resolve().parent.parent / "fixtures" / "tool_scheduler_stress.mjs"
SCENARIOS = (
    "many-out-of-order",
    "error-out-of-order",
    "simultaneous-errors",
    "cancel-after-start",
    "cancel-during-preparation",
    "cancel-after-partial",
)
ERRORS = {"w1", "w4", "w7", "w10"}


def call(index, call_id, args):
    return {
        "index": index,
        "id": call_id,
        "type": "function",
        "function": {"name": "stress", "arguments": json.dumps(args)},
    }


def worker(root, label, *, release=True, mode=None, delay=10, announce_start=False):
    return {
        "label": label,
        "ready": str(root / f"ready-{label}"),
        "release": str(root / f"release-{label}") if release else None,
        "mode": mode,
        "delay": delay,
        "announceStart": announce_start,
    }


def gate(root, labels, releases, *, each_end=False, all_ends=False, hold_abort=False):
    return {
        "label": "gate",
        "waitFor": [str(root / f"ready-{label}") for label in labels],
        "releases": [str(root / f"release-{label}") for label in releases],
        "awaitEachEnd": each_end,
        "awaitAllEnds": all_ends,
        "holdAbort": hold_abort,
    }


def json_case(root, scenario):
    labels = [f"w{i}" for i in range(12)]
    if scenario == "many-out-of-order":
        order = ["w9", "w2", "w11", "w0", "w5", "w8", "w1", "w10", "w3", "w7", "w4", "w6"]
        calls = [call(0, "gate", gate(root, labels, order, each_end=True))]
        calls += [call(i + 1, label, worker(root, label)) for i, label in enumerate(labels)]
        return calls, order, set()
    if scenario == "error-out-of-order":
        order = ["w4", "w9", "w1", "w11", "w7", "w0", "w10", "w3", "w6", "w2", "w8", "w5"]
        calls = [call(0, "gate", gate(root, labels, order, each_end=True))]
        calls += [
            call(i + 1, label, worker(root, label, mode="error" if label in ERRORS else None, delay=15))
            for i, label in enumerate(labels)
        ]
        return calls, order, ERRORS
    if scenario == "simultaneous-errors":
        labels = [f"w{i}" for i in range(10)]
        calls = [call(0, "gate", gate(root, labels, labels, all_ends=True))]
        calls += [call(i + 1, label, worker(root, label, mode="error", delay=0)) for i, label in enumerate(labels)]
        return calls, labels, set(labels)
    raise ValueError(scenario)


class Provider(http.server.BaseHTTPRequestHandler):
    calls = []
    count = 0

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        Provider.count += 1
        if Provider.count == 1:
            chunk = {"choices": [{"index": 0, "delta": {"tool_calls": Provider.calls}, "finish_reason": "tool_calls"}]}
        else:
            chunk = {"choices": [{"index": 0, "delta": {"content": "done"}, "finish_reason": "stop"}]}
        body = ("data: " + json.dumps(chunk) + "\n\ndata: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


def start_provider(root, calls):
    Provider.calls = calls
    Provider.count = 0
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    agent = root / "agent"
    agent.mkdir()
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {
        "api": "openai-completions",
        "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
        "apiKey": "fixture",
        "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
    }}}))
    return server


def environment(root):
    return dict(
        _inherited(),
        HOME=str(root),
        PI_CODING_AGENT_DIR=str(root / "agent"),
        PI_OFFLINE="1",
        PI_SKIP_VERSION_CHECK="1",
    )


def text_of(content):
    content = content or []
    return content[0].get("text", "") if content else ""


def collect(frames):
    starts, updates, ends, results = [], [], [], []
    for frame in frames:
        kind = frame.get("type")
        if kind == "tool_execution_start":
            starts.append(frame["toolCallId"])
        elif kind == "tool_execution_update":
            updates.append((frame["toolCallId"], text_of(frame.get("partialResult", {}).get("content"))))
        elif kind == "tool_execution_end":
            ends.append((frame["toolCallId"], frame.get("isError", False),
                         text_of(frame.get("result", {}).get("content"))))
        elif kind == "message_end" and frame.get("message", {}).get("role") == "toolResult":
            message = frame["message"]
            results.append((message["toolCallId"], message.get("isError", False),
                            text_of(message.get("content"))))
    return {"starts": starts, "updates": updates, "ends": ends, "results": results}


def run_json(binary, scenario):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        calls, order, errors = json_case(root, scenario)
        server = start_provider(root, calls)
        try:
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local", "--model", "test",
                 "-e", str(FIXTURE), "hello"],
                cwd=root, env=environment(root), capture_output=True, text=True, timeout=60,
            )
        finally:
            server.shutdown()
            server.server_close()
        if process.returncode != 0:
            raise RuntimeError(f"JSON process failed ({process.returncode}): {process.stderr[:2000]}")
        frames = [json.loads(line) for line in process.stdout.splitlines() if line.strip()]
        observed = collect(frames)
        labels = [frame["id"] for frame in calls[1:]]

        if scenario == "many-out-of-order":
            expected_ends = [(label, False, f"done:{label}") for label in order] + [("gate", False, "gate")]
            expected_updates = [(label, f"unlocked:{label}") for label in order]
            expected_results = [("gate", False, "gate")] + [(label, False, f"done:{label}") for label in labels]
            assert observed == {
                "starts": ["gate"] + labels,
                "updates": expected_updates,
                "ends": expected_ends,
                "results": expected_results,
            }, observed
        elif scenario == "error-out-of-order":
            expected_ends = [
                (label, label in errors, f"stress failure: {label}" if label in errors else f"done:{label}")
                for label in order
            ] + [("gate", False, "gate")]
            expected_results = [("gate", False, "gate")] + [
                (label, label in errors, f"stress failure: {label}" if label in errors else f"done:{label}")
                for label in labels
            ]
            assert observed["starts"] == ["gate"] + labels, observed
            assert observed["updates"] == [(label, f"unlocked:{label}") for label in order], observed
            assert observed["ends"] == expected_ends, observed
            assert observed["results"] == expected_results, observed
        else:
            gate_finished_last = observed["ends"][-1][0] == "gate"
            observed["updates"] = sorted(observed["updates"])
            observed["ends"] = sorted(observed["ends"])
            assert observed["starts"] == ["gate"] + labels, observed
            assert observed["updates"] == sorted((label, f"unlocked:{label}") for label in labels), observed
            assert gate_finished_last, observed
            assert sorted(observed["ends"]) == sorted(
                [(label, True, f"stress failure: {label}") for label in labels] + [("gate", False, "gate")]
            ), observed
            assert observed["results"] == [("gate", False, "gate")] + [
                (label, True, f"stress failure: {label}") for label in labels
            ], observed
        return observed


def rpc_calls(root, scenario):
    labels = [f"w{i}" for i in range(8)]
    if scenario == "cancel-after-start":
        calls = [call(0, "gate", gate(root, labels, [], hold_abort=True))]
        calls += [call(i + 1, label, worker(root, label, release=False, announce_start=True))
                  for i, label in enumerate(labels)]
        return calls, labels
    if scenario == "cancel-during-preparation":
        calls = []
        for index, label in enumerate(["w0", "w1"]):
            calls.append(call(index, label, {}))
        for index, label in enumerate(["w2", "w3"], start=2):
            calls.append(call(index, label, worker(root, label, release=False)))
        calls.append(call(4, "hold", {"label": "hold", "prep": str(root / "prep-hold")}))
        for index, label in enumerate(["w6", "w7"], start=5):
            calls.append(call(index, label, worker(root, label, release=False)))
        return calls, labels
    if scenario == "cancel-after-partial":
        calls = [call(0, "gate", gate(root, labels, ["w2", "w5"], each_end=True, hold_abort=True))]
        calls += [call(i + 1, label, worker(root, label, announce_start=True))
                  for i, label in enumerate(labels)]
        return calls, labels
    raise ValueError(scenario)


def run_rpc(binary, scenario):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        calls, labels = rpc_calls(root, scenario)
        server = start_provider(root, calls)
        process = subprocess.Popen(
            [binary, "--mode", "rpc", "--no-session", "--provider", "local", "--model", "test",
             "-e", str(FIXTURE)],
            cwd=root, env=environment(root), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, text=True,
        )
        output = queue.Queue()

        def read_frames():
            for line in process.stdout:
                output.put(json.loads(line))

        threading.Thread(target=read_frames, daemon=True).start()

        def send(message):
            process.stdin.write(json.dumps(message) + "\n")
            process.stdin.flush()

        frames = []
        try:
            send({"type": "prompt", "message": "go", "id": "prompt"})
            ids = [frame["id"] for frame in calls]
            if scenario == "cancel-after-start":
                while True:
                    frame = output.get(timeout=20)
                    frames.append(frame)
                    if (sum(1 for f in frames if f.get("type") == "tool_execution_start") == len(ids)
                            and sum(1 for f in frames if f.get("type") == "tool_execution_update"
                                    and text_of(f.get("partialResult", {}).get("content")).startswith("started:")) == len(labels)):
                        break
                send({"type": "abort", "id": "abort"})
            elif scenario == "cancel-during-preparation":
                while True:
                    frame = output.get(timeout=20)
                    frames.append(frame)
                    if frame.get("type") == "tool_execution_start" and frame.get("toolCallId") == "hold":
                        break
                deadline = time.monotonic() + 10
                while not (root / "prep-hold").exists():
                    if time.monotonic() >= deadline:
                        raise RuntimeError("tool_call preparation hook did not start")
                    time.sleep(0.01)
                time.sleep(0.1)
                send({"type": "abort", "id": "abort"})
            else:
                ended = set()
                while not {"w2", "w5"}.issubset(ended):
                    frame = output.get(timeout=20)
                    frames.append(frame)
                    if frame.get("type") == "tool_execution_end":
                        ended.add(frame.get("toolCallId"))
                send({"type": "abort", "id": "abort"})

            acknowledged = ended_agent = False
            while not (acknowledged and ended_agent):
                frame = output.get(timeout=20)
                frames.append(frame)
                if frame.get("id") == "abort":
                    assert frame.get("success") is True, frame
                    acknowledged = True
                if frame.get("type") == "agent_end":
                    ended_agent = True
        finally:
            process.stdin.close()
            process.wait(timeout=20)
            server.shutdown()
            server.server_close()
        if process.returncode != 0:
            raise RuntimeError(f"RPC process failed ({process.returncode}): {process.stderr.read()[:2000]}")
        observed = collect(frames)
        observed["updates"] = sorted(observed["updates"])
        observed["ends"] = sorted(observed["ends"])
        ids = [frame["id"] for frame in calls]
        if scenario == "cancel-after-start":
            assert observed["starts"] == ids, observed
            assert observed["updates"] == sorted((label, f"started:{label}") for label in ids[1:]), observed
            assert observed["ends"] == sorted((label, True, "stress aborted") for label in ids), observed
            assert observed["results"] == [(label, True, "stress aborted") for label in ids], observed
        elif scenario == "cancel-during-preparation":
            assert observed["starts"] == ["w0", "w1", "w2", "w3", "hold"], observed
            assert observed["updates"] == [], observed
            validation = (
                'Validation failed for tool "stress":\n'
                "  - label: must have required properties label\n\n"
                "Received arguments:\n{}"
            )
            expected = [
                ("w0", True, validation),
                ("w1", True, validation),
                ("w2", True, "Operation aborted"),
                ("w3", True, "Operation aborted"),
                ("hold", True, "Operation aborted"),
            ]
            assert observed["ends"] == sorted(expected), observed
            assert observed["results"] == expected, observed
            assert not (root / "ready-w6").exists(), observed
            assert not (root / "ready-w7").exists(), observed
        else:
            succeeded = {"w2", "w5"}
            assert observed["starts"] == ids, observed
            expected_updates = [(label, f"started:{label}") for label in ids[1:]]
            expected_updates += [(label, f"unlocked:{label}") for label in succeeded]
            assert observed["updates"] == sorted(expected_updates), observed
            expected_ends = [
                (label, label not in succeeded, f"done:{label}" if label in succeeded else "stress aborted")
                for label in ids
            ]
            assert observed["ends"] == sorted(expected_ends), observed
            assert observed["results"] == expected_ends, observed
        return observed


def run(binary, scenario):
    return run_json(binary, scenario) if scenario in SCENARIOS[:3] else run_rpc(binary, scenario)


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] not in SCENARIOS):
        sys.exit(__doc__)
    selected = [sys.argv[3]] if len(sys.argv) == 4 else list(SCENARIOS)
    for scenario in selected:
        reference = run(sys.argv[1], scenario)
        candidate = run(sys.argv[2], scenario)
        if reference != candidate:
            print(f"Pi ({scenario}): {reference}")
            print(f"Rust ({scenario}): {candidate}")
            sys.exit(f"Scheduler stress mismatch: {scenario}")
        print(f"PASS {scenario}")
