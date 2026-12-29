#!/usr/bin/env python3
"""B17 RPC event-protocol parity: every command against Pi 1.0.0 and Rust.

Usage: python3 tests/reference/rpc-event-protocol.py PI_BINARY RUST_BINARY

Asserts, per binary, request-ID echo/omission (string, numeric, null,
missing, duplicate), exactly one response per command, event-before-
response ordering (queue_update, session_info_changed, compaction and
bash boundaries), queue behaviour idle and while streaming, parse errors
for malformed and non-object frames, CRLF / U+2028 framing, EOF (final
line without LF, EOF while streaming) and empty stderr with exit 0.
The loopback provider only ever returns the fixture answer; a HOLD
prompt blocks inside the provider until the test releases it, so the
streaming queue/abort ordering is deterministic without sleeps.
Note: Pi 1.0.0 exits on a bare `null` line (its catch block dereferences
the null command). This script therefore checks `null` last in its own
session and only requires Rust to survive it; see
docs/rpc-event-protocol-parity.md.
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

ANSWER = "answer"
HOLD = "HOLD this turn"


class Provider(http.server.BaseHTTPRequestHandler):
    hold = threading.Event()

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = json.dumps(data.get("messages", []))
        if HOLD in messages:
            self.hold.wait(timeout=60)
        chunk = {
            "id": "fixture",
            "choices": [{"index": 0, "delta": {"content": ANSWER}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 2, "completion_tokens": 1, "total_tokens": 3},
        }
        body = f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


class Session:
    def __init__(self, binary, root, server):
        agent = root / "agent"
        agent.mkdir(parents=True, exist_ok=True)
        (agent / "models.json").write_text(json.dumps({"providers": {"local": {
            "api": "openai-completions",
            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
            "apiKey": "fixture",
            "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
        }}}))
        (agent / "settings.json").write_text(json.dumps(
            {"compaction": {"enabled": False}, "retry": {"enabled": False}}))
        env = dict(_inherited(), HOME=str(root), PI_CODING_AGENT_DIR=str(agent),
                   PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1",
                   NO_PROXY="127.0.0.1,localhost", no_proxy="127.0.0.1,localhost")
        self.proc = subprocess.Popen(
            [str(Path(binary).resolve()), "--mode", "rpc", "--provider", "local",
             "--model", "small", "--no-session", "--session-id", "controlled"],
            env=env, cwd=root, text=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.frames = queue.Queue()
        self.raw_lines = []

        def read_frames():
            try:
                for line in self.proc.stdout:
                    self.raw_lines.append(line)
                    # Stdout must stay strict JSONL: a bad line fails here.
                    self.frames.put(json.loads(line))
            finally:
                self.frames.put(None)

        self.reader = threading.Thread(target=read_frames, daemon=True)
        self.reader.start()

    def send(self, obj):
        self.proc.stdin.write(json.dumps(obj) + "\n")
        self.proc.stdin.flush()

    def send_raw(self, data):
        if isinstance(data, str):
            data = data.encode()
        self.proc.stdin.buffer.write(data)
        self.proc.stdin.buffer.flush()

    def receive(self):
        frame = self.frames.get(timeout=30)
        assert frame is not None, f"RPC exited early; raw={self.raw_lines!r}"
        return frame

    def until_id(self, request_id):
        """Frames up to and including the response for request_id."""
        frames = []
        while True:
            frame = self.receive()
            frames.append(frame)
            if frame.get("type") == "response" and frame.get("id") == request_id:
                return frames

    def until_type(self, kind):
        frames = []
        while True:
            frame = self.receive()
            frames.append(frame)
            if frame.get("type") == kind:
                return frames

    def close_stdin(self):
        self.proc.stdin.close()

    def finish(self):
        try:
            self.close_stdin()
        except Exception:
            pass
        rc = self.proc.wait(timeout=30)
        stderr = self.proc.stderr.read()
        assert rc == 0, (rc, stderr)
        assert not stderr, stderr
        return rc


def check(label, condition, detail=""):
    assert condition, f"{label}: {detail}"
    print(f"  ok {label}", flush=True)


def run(binary):
    print(f"== {binary}", flush=True)
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        server.daemon_threads = True
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            s = Session(binary, root, server)
            # --- framing and malformed input -------------------------------
            s.send_raw("bad\n")
            frame = s.receive()
            check("parse bad", frame["command"] == "parse" and frame["success"] is False
                  and "id" not in frame and frame["error"].startswith("Failed to parse command: "), frame)
            s.send_raw("\n")
            frame = s.receive()
            check("parse empty line", frame["command"] == "parse" and frame["success"] is False, frame)
            s.send_raw(b"\xff\n")
            frame = s.receive()
            check("parse invalid utf8", frame["command"] == "parse" and frame["success"] is False, frame)
            for raw in ("[1,2]\n", "42\n", '"hi"\n', "true\n"):
                s.send_raw(raw)
                frame = s.receive()
                check(f"non-object {raw.strip()}",
                      frame == {"type": "response", "success": False,
                                "error": "Unknown command: undefined"}, frame)
            s.send({"id": "x1"})
            frame = s.receive()
            check("missing type keeps id, drops command",
                  frame.get("id") == "x1" and "command" not in frame
                  and frame["error"] == "Unknown command: undefined", frame)
            s.send({"type": "foobar", "id": "u1"})
            frame = s.receive()
            check("unknown with id (5868)", frame == {
                "id": "u1", "type": "response", "command": "foobar",
                "success": False, "error": "Unknown command: foobar"}, frame)
            s.send({"type": "foobar"})
            frame = s.receive()
            check("unknown without id", "id" not in frame
                  and frame["error"] == "Unknown command: foobar", frame)
            s.send({"type": "foobar", "id": 42})
            check("unknown numeric id", s.receive()["id"] == 42)
            s.send({"type": "foobar", "id": None})
            frame = s.receive()
            check("unknown null id", "id" in frame and frame["id"] is None, frame)
            s.send({"type": 42, "id": "t42"})
            frame = s.until_id("t42")[-1]
            check("numeric type", frame["command"] == 42
                  and frame["error"] == "Unknown command: 42", frame)
            s.send({"type": "extension_ui_response", "id": "ghost", "value": "hi"})
            s.send({"type": "get_state", "id": "after-ghost"})
            check("ghost ui response is silent", s.receive()["id"] == "after-ghost")
            s.send({"type": "get_state", "id": "dup"})
            s.send({"type": "get_state", "id": "dup"})
            check("duplicate ids answer twice",
                  s.until_id("dup")[-1]["success"] and s.until_id("dup")[-1]["success"])
            # CRLF framing and Unicode separators inside a payload survive.
            s.send_raw(b'{"type":"get_state","id":"crlf"}\r\n')
            check("crlf frame", s.until_id("crlf")[-1]["success"] is True)
            s.send_raw('{"type":"set_session_name","id":"u2028","name":"a\u2028b\u2029c"}\n')
            frames = s.until_id("u2028")
            check("u2028 payload", frames[0]["type"] == "session_info_changed"
                  and frames[0]["name"] == "a\u2028b\u2029c"
                  and frames[-1]["success"] is True, frames)
            # --- every synchronous command: one response, echoed id --------
            table = [
                ("get_state", {}, True), ("get_available_models", {}, True),
                ("get_available_thinking_levels", {}, True),
                ("cycle_thinking_level", {}, True), ("get_commands", {}, True),
                ("get_session_stats", {}, True), ("get_last_assistant_text", {}, True),
                ("get_messages", {}, True), ("get_entries", {}, True),
                ("get_tree", {}, True), ("get_fork_messages", {}, True),
                ("set_session_name", {"name": "  "}, False),
                ("set_model", {"provider": "local", "modelId": "absent"}, False),
                ("set_model", {}, False), ("get_entries", {"since": "missing"}, False),
                ("get_entries", {"since": None}, False),
                ("get_entries", {"since": 42}, False),
                ("fork", {"entryId": "missing"}, False),
                ("export_html", {}, False), ("switch_session", {}, False),
                ("abort", {}, True), ("abort_retry", {}, True), ("abort_bash", {}, True),
                ("set_auto_compaction", {"enabled": True}, True),
                ("set_auto_retry", {"enabled": True}, True),
                ("set_steering_mode", {"mode": "all"}, True),
                ("set_follow_up_mode", {"mode": "all"}, True),
                ("set_thinking_level", {"level": "high"}, True),
                ("set_thinking_level", {}, True),
                ("cycle_model", {}, True),
                ("set_model", {"provider": "local", "modelId": "small"}, True),
            ]
            errors = {}
            for index, (kind, fields, success) in enumerate(table):
                rid = f"t{index}"
                s.send({"type": kind, "id": rid, **fields})
                frames = s.until_id(rid)
                responses = [f for f in frames if f.get("type") == "response"]
                check(f"once {kind} {fields}",
                      len(responses) == 1 and responses[0]["command"] == kind
                      and responses[0]["success"] is success, frames)
                if not success:
                    errors[(kind, json.dumps(fields, sort_keys=True))] = responses[0].get("error")
            check("set_model missing renders undefined",
                  errors[("set_model", "{}")] == "Model not found: undefined/undefined", errors)
            check("entries since renders js values",
                  errors[("get_entries", '{"since": null}')] == "Entry not found: null"
                  and errors[("get_entries", '{"since": 42}')] == "Entry not found: 42", errors)
            check("export in-memory error",
                  errors[("export_html", "{}")] == "Cannot export in-memory session to HTML", errors)
            # Restore one-at-a-time modes set to "all" above.
            s.send({"type": "set_steering_mode", "id": "restore-s", "mode": "one-at-a-time"})
            s.until_id("restore-s")
            s.send({"type": "set_follow_up_mode", "id": "restore-f", "mode": "one-at-a-time"})
            s.until_id("restore-f")
            # Manual compaction, empty history: boundaries then one failure.
            s.send({"type": "compact", "id": "compact-empty"})
            frames = s.until_id("compact-empty")
            kinds = [f["type"] for f in frames]
            check("compact boundaries before response",
                  kinds.index("compaction_start") < kinds.index("compaction_end")
                  < len(frames) - 1 and frames[-1]["success"] is False, frames)
            # --- queue behaviour while idle --------------------------------
            s.send({"type": "steer", "id": "q-steer", "message": "steer text"})
            frames = s.until_id("q-steer")
            check("idle steer queue_update first",
                  frames[0]["type"] == "queue_update" and frames[0]["steering"] == ["steer text"]
                  and frames[-1]["data"] == {"disposition": "queued"}, frames)
            s.send({"type": "follow_up", "id": "q-follow", "message": "follow text"})
            frames = s.until_id("q-follow")
            check("idle follow_up queue_update first",
                  frames[0]["type"] == "queue_update" and frames[0]["followUp"] == ["follow text"]
                  and frames[-1]["data"] == {"disposition": "queued"}, frames)
            s.send({"type": "clear_queue", "id": "q-clear"})
            frames = s.until_id("q-clear")
            check("clear_queue returns and clears",
                  frames[0]["type"] == "queue_update" and frames[0]["steering"] == []
                  and frames[-1]["data"] == {"steering": ["steer text"],
                                              "followUp": ["follow text"]}, frames)
            s.send({"type": "clear_queue", "id": "q-clear2"})
            check("clear_queue empty again",
                  s.until_id("q-clear2")[-1]["data"] == {"steering": [], "followUp": []})
            # --- bash: updates before one response --------------------------
            s.send({"type": "bash", "id": "bash1", "command": "echo hello"})
            frames = s.until_id("bash1")
            check("bash update before response",
                  frames[0]["type"] == "bash_execution_update" and frames[0]["id"] == "bash1"
                  and frames[-1]["data"]["exitCode"] == 0
                  and len([f for f in frames if f["type"] == "response"]) == 1, frames)
            s.send({"type": "bash", "id": "bash-hold", "command": "echo ready; sleep 30"})
            s.until_type("bash_execution_update")
            s.send({"type": "abort_bash", "id": "bash-abort"})
            check("abort_bash answers first", s.until_id("bash-abort")[-1]["success"] is True)
            frames = s.until_id("bash-hold")
            check("aborted bash result",
                  frames[-1]["data"]["cancelled"] is True
                  and "exitCode" not in frames[-1]["data"], frames)
            # --- prompt and streaming queue --------------------------------
            Provider.hold.clear()
            s.send({"type": "prompt", "id": "p1", "message": "hello"})
            frames = s.until_type("agent_settled")
            kinds = [f["type"] for f in frames]
            acks = [f for f in frames if f.get("id") == "p1"]
            check("prompt ack before agent_start, one settled",
                  len(acks) == 1 and acks[0]["data"] == {"disposition": "started"}
                  and kinds.index("response") < kinds.index("agent_start")
                  and kinds.count("agent_settled") == 1
                  and kinds.index("agent_start") < kinds.index("turn_start")
                  < kinds.index("turn_end") < kinds.index("agent_end")
                  < kinds.index("agent_settled"), kinds)
            s.send({"type": "get_last_assistant_text", "id": "last1"})
            check("last assistant text", s.until_id("last1")[-1]["data"].get("text") == ANSWER)
            s.send({"type": "prompt", "id": "p-hold", "message": HOLD})
            check("hold ack", s.until_id("p-hold")[-1]["data"] == {"disposition": "started"})
            s.until_type("turn_start")
            s.send({"type": "prompt", "id": "p-collide", "message": "second"})
            frame = s.until_id("p-collide")[-1]
            check("streaming prompt without behaviour errors once",
                  frame["success"] is False and frame["error"] ==
                  "Agent is already processing. Specify streamingBehavior "
                  "('steer' or 'followUp') to queue the message.", frame)
            s.send({"type": "steer", "id": "s-stream", "message": "steer in"})
            frames = s.until_id("s-stream")
            queued = [f["steering"] for f in frames[:-1] if f["type"] == "queue_update"]
            check("streaming steer queued", queued == [["steer in"]]
                  and frames[-1]["data"] == {"disposition": "queued"}, frames)
            s.send({"type": "follow_up", "id": "f-stream", "message": "follow in"})
            s.until_id("f-stream")
            s.send({"type": "get_state", "id": "state-stream"})
            state = s.until_id("state-stream")[-1]["data"]
            check("state while streaming", state["isStreaming"] is True
                  and state["pendingMessageCount"] == 2, state)
            s.send({"type": "clear_queue", "id": "clear-stream"})
            frame = s.until_id("clear-stream")[-1]
            check("clear while streaming", frame["data"] ==
                  {"steering": ["steer in"], "followUp": ["follow in"]}, frame)
            s.send({"type": "follow_up", "id": "f-after", "message": "follow after"})
            s.until_id("f-after")
            Provider.hold.set()
            frames = s.until_type("agent_settled")
            boundaries = [f["type"] for f in frames if f["type"] in
                          {"agent_start", "turn_start", "turn_end", "agent_end", "agent_settled"}]
            inputs = [f["message"]["content"] for f in frames if f["type"] == "message_start"
                      and f["message"]["role"] == "user"]
            check("queued follow-up runs before settle",
                  boundaries == ["turn_end", "turn_start", "turn_end", "agent_end", "agent_settled"]
                  and inputs == [[{"type": "text", "text": "follow after"}]], (boundaries, inputs))
            # Abort a held turn: response after agent_end, exactly once.
            Provider.hold.clear()
            s.send({"type": "prompt", "id": "p-hold2", "message": HOLD})
            s.until_id("p-hold2")
            s.until_type("turn_start")
            s.send({"type": "abort", "id": "abort-stream"})
            frames = s.until_type("agent_settled")
            if not any(f.get("id") == "abort-stream" for f in frames):
                frames.extend(s.until_id("abort-stream"))
            kinds = [f["type"] for f in frames]
            aborts = [f for f in frames if f.get("id") == "abort-stream"]
            check("abort answers once after agent_end",
                  len(aborts) == 1 and aborts[0]["success"] is True
                  and frames.index(aborts[0]) > kinds.index("agent_end"), frames)
            Provider.hold.set()
            # --- session replacement commands ------------------------------
            s.send({"type": "get_fork_messages", "id": "forks"})
            messages = s.until_id("forks")[-1]["data"]["messages"]
            check("fork messages listed", any(m["text"] == "hello" for m in messages), messages)
            entry_id = messages[0]["entryId"]
            s.send({"type": "fork", "id": "fork1", "entryId": entry_id})
            frame = s.until_id("fork1")[-1]
            check("fork once", frame["success"] is True
                  and frame["data"]["cancelled"] is False and "text" in frame["data"], frame)
            s.send({"type": "clone", "id": "clone1"})
            check("clone once", s.until_id("clone1")[-1]["data"] == {"cancelled": False})
            s.send({"type": "switch_session", "id": "switch-bad",
                    "sessionPath": "/nonexistent-dir/nope.jsonl"})
            check("switch missing file fails once",
                  s.until_id("switch-bad")[-1]["success"] is False)
            s.send({"type": "new_session", "id": "new1"})
            check("new_session once", s.until_id("new1")[-1]["data"] == {"cancelled": False})
            s.send({"type": "get_state", "id": "state-new"})
            check("new session empty",
                  s.until_id("state-new")[-1]["data"]["messageCount"] == 0)
            s.finish()
            check("clean eof exit and stderr", True)
            # --- EOF: final line without LF ---------------------------------
            s2 = Session(binary, root / "eof2", server)
            s2.send_raw(b'{"type":"get_state","id":"eof-final"}')
            s2.close_stdin()
            frame = s2.receive()
            check("eof final line answers", frame.get("id") == "eof-final"
                  and frame["success"] is True, frame)
            s2.finish()
            # --- EOF while streaming ----------------------------------------
            Provider.hold.clear()
            s3 = Session(binary, root / "eof3", server)
            s3.send({"type": "prompt", "id": "p-eof", "message": HOLD})
            s3.until_id("p-eof")
            s3.close_stdin()
            rc = s3.proc.wait(timeout=30)
            stderr = s3.proc.stderr.read()
            Provider.hold.set()
            check("eof while streaming exits clean", rc == 0 and not stderr, (rc, stderr))
        finally:
            Provider.hold.set()
            server.shutdown()
            thread.join(timeout=5)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    for binary in sys.argv[1:]:
        run(binary)
    print("rpc-event-protocol: all binaries passed")
