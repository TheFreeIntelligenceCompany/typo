#!/usr/bin/env python3
"""Compare default tool concurrency in Pi 1.0 and the Rust CLI.

Usage: python3 tests/reference/parallel-tool-comparison.py PI_BINARY RUST_BINARY
Both binary paths must be absolute. The loopback provider sends two Bash calls;
the first sleeps so the second should finish first when execution is parallel.
"""

import http.server
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading


def run(binary):
    with tempfile.TemporaryDirectory() as temporary:
        root = pathlib.Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        requests = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                if len(requests) == 1:
                    calls = [
                        {
                            "index": index,
                            "id": call_id,
                            "type": "function",
                            "function": {"name": "bash", "arguments": json.dumps({"command": command})},
                        }
                        for index, (call_id, command) in enumerate(
                            [("slow", "sleep 0.7; printf slow"), ("fast", "printf fast")]
                        )
                    ]
                    chunk = {"choices": [{"index": 0, "delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}]}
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

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            model = {"providers": {"local": {
                "api": "openai-completions",
                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
            }}}
            (agent / "models.json").write_text(json.dumps(model))
            env = dict(os.environ, HOME=temporary, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local", "--model", "test", "hello"],
                cwd=root, env=env, capture_output=True, text=True, timeout=20, check=True,
            )
            events = [json.loads(line) for line in process.stdout.splitlines()]
            execution = [(event["type"], event["toolCallId"]) for event in events
                         if event["type"] in ("tool_execution_start", "tool_execution_end")]
            results = [event["message"]["toolCallId"] for event in events
                       if event["type"] == "message_end" and event["message"].get("role") == "toolResult"]
            if len(requests) != 2:
                raise RuntimeError(f"expected two provider requests, got {len(requests)}")
            return execution, results
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    reference, candidate = (run(str(pathlib.Path(path).resolve())) for path in sys.argv[1:])
    print("Pi:", reference)
    print("Rust:", candidate)
    if reference != candidate:
        sys.exit("Tool execution behavior differs")
