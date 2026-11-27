#!/usr/bin/env python3
"""Compare RPC abort during tool preparation: pass Pi and Rust binary paths."""
import http.server
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading


def run(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers["Content-Length"]))
                calls = [{"index": i, "id": call_id, "type": "function", "function": {
                    "name": "bash", "arguments": json.dumps({"command": "touch " + call_id})
                }} for i, call_id in enumerate(("first", "second"))]
                body = ("data: " + json.dumps({"choices": [{"index": 0, "delta": {"tool_calls": calls}, "finish_reason": "tool_calls"}]}) + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        (agent / "models.json").write_text(json.dumps({"providers": {"local": {
            "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "apiKey": "fixture",
            "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
        }}}))
        extension = root / "hook.mjs"
        extension.write_text('export default pi => pi.on("tool_call", async e => { if(e.toolCallId === "first") await new Promise(r => setTimeout(r,700)); });')
        env = dict(os.environ, HOME=tmp, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
        process = subprocess.Popen([str(Path(binary).resolve()), "--mode", "rpc", "--no-session", "--provider", "local", "--model", "test", "-e", str(extension)],
            cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        output = queue.Queue()
        def read_frames():
            for line in process.stdout:
                output.put(json.loads(line))
        threading.Thread(target=read_frames, daemon=True).start()
        def send(message):
            process.stdin.write(json.dumps(message) + "\n")
            process.stdin.flush()
        try:
            frames = []
            send({"type": "prompt", "message": "go", "id": "prompt"})
            while True:
                frame = output.get(timeout=15)
                frames.append(frame)
                if frame.get("type") == "tool_execution_start":
                    break
            send({"type": "abort", "id": "abort"})
            acknowledged = ended = False
            while not (acknowledged and ended):
                frame = output.get(timeout=15)
                frames.append(frame)
                acknowledged |= frame.get("id") == "abort" and frame.get("success") is True
                ended |= frame.get("type") == "agent_end"
            events = [(frame.get("type"), frame.get("toolCallId"), frame.get("isError"), frame.get("message", {}).get("toolCallId"))
                      for frame in frames if frame.get("type") in ("tool_execution_start", "tool_execution_end", "message_end")]
            return events, [(root / name).exists() for name in ("first", "second")]
        finally:
            process.stdin.close()
            process.wait(timeout=10)
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    reference, candidate = (run(path) for path in sys.argv[1:])
    print("Pi:", reference)
    print("Rust:", candidate)
    if reference != candidate:
        sys.exit("Cancellation behavior differs")
