"""Approval dialog in `ask` mode: the hint names Esc as deny at every width, and a
denied call reaches the model as the stop-and-ask text."""
import fcntl
import http.server
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time

def _inherited():
    """The developer's own credentials and settings must not reach this fixture.
    `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` these fixtures set
    (`resources::agent_dir`) and `TYPO_OFFLINE` is honoured beside `PI_OFFLINE`
    (`resources::offline`), so both are dropped rather than pinned. Names are matched by
    shape, not listed: thirty key-shaped variables exist today. Tracked in #140."""
    import os as _os
    return {k: v for k, v in _os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}




def run(cols, rows, hint):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        seen = []

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if body["messages"][-1]["role"] == "tool":
                    seen.append(body["messages"][-1]["content"])
                    delta, reason = dict(content="stopped as asked"), "stop"
                else:
                    call = dict(index=0, id="c1", type="function",
                                function=dict(name="bash", arguments=json.dumps({"command": "echo hi"})))
                    delta, reason = dict(tool_calls=[call]), "tool_calls"
                out = ("data: " + json.dumps(dict(choices=[dict(delta=delta, finish_reason=reason)])) + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(out)))
                self.end_headers()
                self.wfile.write(out)

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        (root / "models.json").write_text(json.dumps({"providers": {"local": {
            "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "apiKey": "fixture",
            "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}}}))
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        proc = subprocess.Popen(
            [sys.argv[1], "--no-session", "--offline", "--no-extensions", "--provider", "local", "--model", "test",
             "--permission-mode", "ask"],
            cwd=root, env=dict(_inherited(), TERM="xterm-256color", NO_COLOR="1", PI_CODING_AGENT_DIR=tmp, PI_OFFLINE="1"),
            stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        output = bytearray()

        def wait_for(marker):
            deadline = time.monotonic() + 20
            while marker not in output:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (cols, marker, output[-1500:], proc.poll())
                output.extend(os.read(master, 32768))

        try:
            wait_for(b"\x1b[?2004h")
            os.write(master, b"run it\r")
            wait_for(b"Allow")
            wait_for(hint.encode())
            os.write(master, b"\x1b")
            deadline = time.monotonic() + 20
            while not seen:
                assert time.monotonic() < deadline, (cols, "no follow-up request", output[-1500:])
                if select.select([master], [], [], 0.1)[0]:
                    output.extend(os.read(master, 32768))
            assert "The user denied this `bash` call, so it did not run." in seen[0], seen
        finally:
            proc.kill()
            proc.wait()
            os.close(master)
            server.shutdown()


run(100, 30, "Enter choose   Ctrl+C stop the reply   Esc deny")
run(30, 10, "Enter choose   Esc deny")
