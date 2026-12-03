#!/usr/bin/env python3
"""Everything a client might send while an extension-started summary is running.

    rpc_summary_stress.py PI RUST [name ...]

`ctx.navigateTree` starts a summary that the provider holds open (or answers 503
so the CLI waits to retry). Each scenario sends RPC commands during the wait and
records the replies, extension notices, provider requests and saved session.
Official Pi and the other build must produce the same record. Needs
branch-summaries.py (on main).
"""
import importlib.util
import json
import os
from pathlib import Path
import queue
import signal
import subprocess
import sys
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
SOURCE = Path(os.environ.get("BRANCH_SUMMARIES",
              HERE.parents[2] / "tests/reference/branch-summaries.py"))
spec = importlib.util.spec_from_file_location("summaries", SOURCE)
b = importlib.util.module_from_spec(spec)
spec.loader.exec_module(b)

HOLD = 6
normal = b.completions


def held(reply, body):
    # Only the summary request waits; any other request is answered at once.
    if "<conversation>" in json.dumps(body):
        time.sleep(HOLD)
    yield from normal("text", body)


def completions(reply, body):
    return held(reply, body) if reply == "held" else normal(reply, body)


b.completions = completions


class Client:
    def __init__(self, box):
        self.proc = subprocess.Popen([*box.command, "--mode", "rpc"], cwd=box.project, env=box.env,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.DEVNULL, text=True)
        self.lines, self.responses, self.notes, self.count = queue.Queue(), {}, [], 0
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.proc.stdout:
            self.lines.put((time.monotonic(), json.loads(line)))

    def send(self, command):
        self.count += 1
        identifier = f"c{self.count}"
        sent = time.monotonic()
        self.proc.stdin.write(json.dumps(dict(command, id=identifier)) + "\n")
        self.proc.stdin.flush()
        return identifier, sent

    def pump(self, until, timeout):
        end = time.monotonic() + timeout
        while time.monotonic() < end and not until():
            try:
                at, value = self.lines.get(timeout=0.1)
            except queue.Empty:
                continue
            if value.get("type") == "response" and value.get("id"):
                self.responses[value["id"]] = (at, value)
            if value.get("method") == "notify":
                self.notes.append(value.get("message"))
        return until()

    def ask(self, command, timeout=HOLD + 10):
        """Send one command and describe its reply."""
        identifier, sent = self.send(command)
        if not self.pump(lambda: identifier in self.responses, timeout):
            return {"reply": "none"}
        at, value = self.responses[identifier]
        result = {"success": value.get("success"), "prompt_reply": at - sent < HOLD / 2}
        if value.get("error"):
            result["error"] = value["error"]
        data = value.get("data") or {}
        if command["type"] == "get_state":
            result.update({k: data.get(k) for k in
                           ("isStreaming", "isCompacting", "messageCount", "pendingMessageCount")})
        if command["type"] == "get_messages":
            result["messages"] = [m.get("role") for m in data.get("messages", [])]
        if command["type"] == "get_session_stats":
            result["tokens"] = data.get("tokens")
        if command["type"] in ("new_session", "switch_session", "fork", "clone", "bash"):
            result["data"] = {k: data.get(k) for k in ("cancelled", "exitCode", "output") if k in data}
        return result


def jumps(client):
    return [n for n in client.notes if str(n).startswith("JUMP")]


def scenario(binary, root, provider, name):
    source = b.extension_source().replace('pi.on("session_before_tree", () => (', 'void (() => (')
    box = b.Box(root, binary, provider, extension=source)
    retrying = name.startswith("retry_")
    if retrying:
        settings = json.loads((box.agent / "settings.json").read_text())
        settings["retry"] = {"baseDelayMs": 20000}
        (box.agent / "settings.json").write_text(json.dumps(settings))
    provider.reply = "error503" if retrying else "held"
    if retrying:
        provider.reply = "flaky"
    other = root / "other.jsonl"
    other.write_text(box.session.read_text().replace("branch-session", "other-session"))
    client = Client(box)
    record = {}
    try:
        client.send({"type": "prompt", "message": "/jump u1"})
        assert client.pump(lambda: bool(provider.requests), 20), "no summary request"
        time.sleep(0.6)
        before = box.session.read_bytes()
        started = time.monotonic()
        during = {
            "state": [{"type": "get_state"}],
            "messages": [{"type": "get_messages"}],
            "stats": [{"type": "get_session_stats"}],
            "abort": [{"type": "abort"}],
            "abort_twice": [{"type": "abort"}, {"type": "abort"}],
            "second_jump": [{"type": "prompt", "message": "/jump a1"}],
            "plain_prompt": [{"type": "prompt", "message": "while-summarising"}],
            "steer": [{"type": "steer", "message": "steer-while-summarising"}],
            "compact": [{"type": "compact"}],
            "new_session": [{"type": "new_session"}],
            "bash": [{"type": "bash", "command": "echo during-summary"}],
            "switch_session": [{"type": "switch_session", "sessionPath": str(other)}],
            "fork": [{"type": "fork", "entryId": "u2"}],
            "clone": [{"type": "clone"}],
            "thinking": [{"type": "set_thinking_level", "level": "off"}],
            "session_name": [{"type": "set_session_name", "name": "named-during"}],
            "retry_state": [{"type": "get_state"}],
            "retry_abort": [{"type": "abort"}],
            "retry_abort_retry": [{"type": "abort_retry"}],
        }.get(name, [])
        record["replies"] = [client.ask(command, 10) for command in during]
        if name in ("sigterm", "eof"):
            if name == "sigterm":
                client.proc.send_signal(signal.SIGTERM)
            else:
                client.proc.stdin.close()
            try:
                code = client.proc.wait(HOLD + 10)
            except subprocess.TimeoutExpired:
                code = "still running"
            record.update(exit=code, exited_before_reply=time.monotonic() - started < HOLD / 2)
            record["summaries"] = len(box.summaries())
            return record
        wait = 8 if retrying else HOLD + 6
        record["jump_finished"] = client.pump(lambda: bool(jumps(client)), wait)
        client.pump(lambda: False, 2.0)
        record["notes"] = sorted(str(n) for n in client.notes)
        record["summaries"] = len(box.summaries())
        record["requests"] = len(provider.requests)
        if name.startswith(("abort", "retry_abort")) and name != "retry_abort_retry":
            record["session_unchanged"] = box.session.read_bytes() == before
            # The same process must still be able to summarise afterwards.
            provider.reply = "text"
            client.notes.clear()
            client.ask({"type": "prompt", "message": "/jump u1"})
            client.pump(lambda: bool(jumps(client)), 15)
            client.pump(lambda: False, 1.0)
            record["after_abort"] = {"notes": [str(n) for n in client.notes], "summaries": len(box.summaries())}
        record["final_state"] = client.ask({"type": "get_state"}, 10)
        record["final_state"].pop("prompt_reply", None)
        return record
    finally:
        client.proc.kill()
        client.proc.wait()


SCENARIOS = ["state", "messages", "stats", "abort", "abort_twice", "second_jump", "plain_prompt", "steer",
             "compact", "new_session", "switch_session", "fork", "clone", "bash", "thinking", "session_name", "retry_state", "retry_abort",
             "retry_abort_retry", "sigterm", "eof"]


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    binaries = [str(Path(p).resolve(strict=True)) for p in sys.argv[1:3]]
    provider = b.Provider()
    failed = 0
    names = sys.argv[3:] or SCENARIOS
    with tempfile.TemporaryDirectory() as directory:
        for name in names:
            outcomes = []
            for label, binary in zip(("pi", "rust"), binaries):
                try:
                    outcomes.append(scenario(binary, Path(directory).resolve() / f"{name}-{label}", provider, name))
                except (AssertionError, BrokenPipeError) as error:
                    outcomes.append({"error": f"{type(error).__name__}: {error}"})
            same = outcomes[0] == outcomes[1] and "error" not in outcomes[0]
            failed += not same
            print("MATCH " if same else "DIFFER", name, flush=True)
            if same:
                print("   ", json.dumps(outcomes[0])[:300])
            else:
                print("    pi  ", json.dumps(outcomes[0]))
                print("    rust", json.dumps(outcomes[1]))
    print(f"{len(names) - failed} of {len(names)} scenarios match")
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
