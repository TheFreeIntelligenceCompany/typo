#!/usr/bin/env python3
"""Compare MCP tool replacement while two calls are in flight.

Usage: python3 tests/reference/mcp-dynamic-batch.py PI_BINARY RUST_BINARY [immediate|before-result|after-request]
"""
import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


def run(binary, scenario):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        requests = []
        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                if len(requests) == 1:
                    calls = [{"index": i, "id": str(i), "type": "function", "function": {
                        "name": "mcp__peer__old", "arguments": json.dumps({"count": i})
                    }} for i in (1, 2)]
                    delta, reason = {"tool_calls": calls}, "tool_calls"
                else:
                    (root / "provider-requested").touch()
                    delta, reason = {"content": "done"}, "stop"
                body = ("data: " + json.dumps({"choices": [{"index": 0, "delta": delta, "finish_reason": reason}]}) + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            def log_message(self, *_args):
                pass
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            (agent / "models.json").write_text(json.dumps({"providers": {"local": {
                "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}}}))
            peer = Path(__file__).resolve().parents[1] / "fixtures" / "mcp_dynamic_concurrency.py"
            (agent / "mcp.json").write_text(json.dumps({"mcpServers": {"peer": {
                "command": sys.executable, "args": [str(peer)], "exposure": "direct",
                "env": {"MCP_DYNAMIC_REFRESH": scenario}}}}))
            env = dict(os.environ, HOME=temporary, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            process = subprocess.run([str(Path(binary).resolve()), "--mode", "json", "--no-session", "--no-builtin-tools", "--provider", "local", "--model", "test", "hello"],
                cwd=root, env=env, capture_output=True, text=True, timeout=20, check=True)
            events = [json.loads(line) for line in process.stdout.splitlines()]
            results = sorted((event["toolCallId"], event["isError"], event["result"]["content"][0]["text"])
                             for event in events if event.get("type") == "tool_execution_end")
            definitions = [[tool["function"]["name"] for tool in request.get("tools", [])] for request in requests]
            if scenario == "before-result":
                return results, definitions, (root / "refresh-before-last-result").exists()
            return results, definitions
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    scenario = sys.argv[3] if len(sys.argv) == 4 else "immediate"
    if scenario not in ("immediate", "before-result", "after-request"):
        sys.exit(__doc__)
    reference, candidate = (run(path, scenario) for path in sys.argv[1:3])
    print("Pi:", reference)
    print("Rust:", candidate)
    if reference != candidate:
        sys.exit("Dynamic MCP behavior differs")
