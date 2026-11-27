#!/usr/bin/env python3
"""Compare RPC abort: pass Pi and Rust binary paths and optionally 'execution'."""
import http.server
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading


def run(binary, execution=False):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agent = root / "agent"
        agent.mkdir()

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers["Content-Length"]))
                calls = [{"index": i, "id": call_id, "type": "function", "function": {
                    "name": "bash", "arguments": json.dumps({"command": ("printf ready; sleep 10; " if execution else "") + "touch " + call_id})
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
        extension.write_text('export default pi => {};' if execution else 'export default pi => pi.on("tool_call", async e => { if(e.toolCallId === "first") await new Promise(r => setTimeout(r,700)); });')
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
            ready = set()
            while True:
                frame = output.get(timeout=15)
                frames.append(frame)
                if execution and frame.get("type") == "tool_execution_update":
                    content = frame.get("partialResult", {}).get("content") or []
                    if content and content[0].get("text") == "ready":
                        ready.add(frame.get("toolCallId"))
                if (execution and len(ready) == 2) or (not execution and frame.get("type") == "tool_execution_start"):
                    break
            send({"type": "abort", "id": "abort"})
            acknowledged = ended = False
            while not (acknowledged and ended):
                frame = output.get(timeout=15)
                frames.append(frame)
                acknowledged |= frame.get("id") == "abort" and frame.get("success") is True
                ended |= frame.get("type") == "agent_end"
            if execution:
                starts = [frame.get("toolCallId") for frame in frames if frame.get("type") == "tool_execution_start"]
                results = [(frame["message"].get("toolCallId"), frame["message"].get("isError"), frame["message"].get("content"))
                           for frame in frames if frame.get("type") == "message_end" and frame.get("message", {}).get("role") == "toolResult"]
                ends = sorted((frame.get("toolCallId"), frame.get("isError"), frame.get("result", {}).get("content"))
                              for frame in frames if frame.get("type") == "tool_execution_end")
                return (starts, results, ends), [(root / name).exists() for name in ("first", "second")]
            events = [(frame.get("type"), frame.get("toolCallId"), frame.get("isError"), frame.get("message", {}).get("toolCallId"))
                      for frame in frames if frame.get("type") in ("tool_execution_start", "tool_execution_end", "message_end")]
            return events, [(root / name).exists() for name in ("first", "second")]
        finally:
            process.stdin.close()
            process.wait(timeout=10)
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] != "execution"):
        sys.exit(__doc__)
    reference, candidate = (run(path, len(sys.argv) == 4) for path in sys.argv[1:3])
    print("Pi:", reference)
    print("Rust:", candidate)
    if reference != candidate:
        sys.exit("Cancellation behavior differs")
