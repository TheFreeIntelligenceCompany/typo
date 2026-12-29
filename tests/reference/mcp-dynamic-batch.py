#!/usr/bin/env python3
"""Compare MCP tool replacement while tool calls are in flight.

Usage: python3 tests/reference/mcp-dynamic-batch.py PI_BINARY RUST_BINARY [immediate|before-result|after-request|http-before-result|http-after-request|http-single-held]
"""
import http.server
import json
import os
from pathlib import Path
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


def run(binary, scenario):
    http_mcp = scenario.startswith("http-")
    scenario = scenario.removeprefix("http-")
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        requests = []
        provider_requested = threading.Event()
        refresh_replied = threading.Event()
        second_refresh = threading.Event()
        refresh_while_held = False
        session_ended = threading.Event()
        discovery_started = False

        class Provider(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if self.path == "/mcp":
                    self.mcp(data)
                    return
                assert not session_ended.is_set(), "MCP session ended during the model turn"
                requests.append(data)
                if len(requests) == 1:
                    calls = [{"index": i, "id": str(i), "type": "function", "function": {
                        "name": "mcp__peer__old", "arguments": json.dumps({"count": i})
                    }} for i in ((1,) if scenario == "single-held" else (1, 2))]
                    delta, reason = {"tool_calls": calls}, "tool_calls"
                elif len(requests) == 2 and scenario == "after-request":
                    (root / "provider-requested").touch()
                    provider_requested.set()
                    deadline = time.monotonic() + 3
                    while not (root / "refresh-reply-sent").exists() and time.monotonic() < deadline:
                        time.sleep(0.005)
                    delta, reason = {"tool_calls": [{
                        "index": 0, "id": "read-refresh", "type": "function",
                        "function": {"name": "read", "arguments": json.dumps({"path": "refresh-reply-sent"})},
                    }]}, "tool_calls"
                else:
                    delta, reason = {"content": "done"}, "stop"
                body = ("data: " + json.dumps({"choices": [{"index": 0, "delta": delta, "finish_reason": reason}]}) + "\n\ndata: [DONE]\n\n").encode()
                self.reply(200, "text/event-stream", body)

            def reply(self, status, content_type, body, session=None):
                self.send_response(status)
                if session:
                    self.send_header("Mcp-Session-Id", session)
                self.send_header("Content-Type", content_type)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                self.send_error(405)

            def do_DELETE(self):
                assert self.headers.get("Mcp-Session-Id") == "fixture-session"
                session_ended.set()
                self.reply(204, "application/json", b"")

            def mcp(self, request):
                nonlocal discovery_started, refresh_while_held
                method = request["method"]
                if method != "initialize":
                    assert self.headers.get("Mcp-Session-Id") == "fixture-session", request
                if "id" not in request:
                    self.reply(202, "application/json", b"")
                    return
                if method == "initialize":
                    result = {
                        "protocolVersion": "2025-11-25", "capabilities": {"tools": {"listChanged": True}},
                        "serverInfo": {"name": "fixture", "version": "1"},
                    }
                elif method == "tools/list":
                    cursor = request.get("params", {}).get("cursor")
                    if not discovery_started:
                        discovery_started = True
                        name = "old"
                        result = {}
                    elif not cursor:
                        if refresh_replied.is_set():
                            second_refresh.set()
                        result = {"nextCursor": "replacement"}
                        name = None
                    else:
                        assert cursor == "replacement", request
                        if scenario == "after-request":
                            provider_requested.wait(timeout=3)
                        name = "new"
                        result = {}
                    result["tools"] = [] if name is None else [{
                        "name": name, "description": "Test tool catalog refresh",
                        "inputSchema": {"type": "object", "properties": {"count": {"type": "number"}}},
                    }]
                elif method == "tools/call":
                    count = request["params"]["arguments"]["count"]
                    if count == 2 and scenario == "before-result" and refresh_replied.wait(timeout=3):
                        (root / "refresh-before-last-result").touch()
                        time.sleep(0.08)
                    result = {"content": [{"type": "text", "text": str(count)}]}
                else:
                    self.send_error(400)
                    return
                message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                if method == "tools/call" and count == 1:
                    notify = {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}
                    if scenario == "single-held":
                        self.send_response(200)
                        self.send_header("Content-Type", "text/event-stream")
                        self.end_headers()
                        def send_event(frame):
                            self.wfile.write(("data: " + json.dumps(frame) + "\n\n").encode())
                            self.wfile.flush()
                        send_event(notify)
                        if refresh_replied.wait(4):
                            send_event(notify)
                            refresh_while_held = second_refresh.wait(4)
                        send_event(message)
                        return
                    body = "".join(f"data: {json.dumps(frame)}\n\n" for frame in (notify, message))
                    self.reply(200, "text/event-stream", body.encode())
                else:
                    session = "fixture-session" if method == "initialize" else None
                    self.reply(200, "application/json", json.dumps(message).encode(), session)
                if method == "tools/list" and cursor == "replacement":
                    (root / "refresh-reply-sent").touch()
                    refresh_replied.set()
            def log_message(self, *_args):
                pass
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            (agent / "models.json").write_text(json.dumps({"providers": {"local": {
                "api": "openai-completions", "baseUrl": f"http://127.0.0.1:{server.server_port}/v1", "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}]}}}))
            peer = Path(__file__).resolve().parents[1] / "fixtures" / "mcp_dynamic_concurrency.py"
            transport = {"url": f"http://127.0.0.1:{server.server_port}/mcp"} if http_mcp else {
                "command": sys.executable, "args": [str(peer)],
                "env": {"MCP_DYNAMIC_REFRESH": scenario},
            }
            (agent / "mcp.json").write_text(json.dumps({"mcpServers": {"peer": {
                **transport, "exposure": "direct",
            }}}))
            env = dict(_inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            tools = [] if scenario == "after-request" else ["--no-builtin-tools"]
            process = subprocess.run([str(Path(binary).resolve()), "--mode", "json", "--no-session", *tools, "--provider", "local", "--model", "test", "hello"],
                cwd=root, env=env, capture_output=True, text=True, timeout=20, check=True)
            events = [json.loads(line) for line in process.stdout.splitlines()]
            results = sorted((event["toolCallId"], event["isError"], event["result"]["content"][0]["text"])
                             for event in events if event.get("type") == "tool_execution_end")
            definitions = [[tool["function"]["name"] for tool in request.get("tools", [])
                            if tool["function"]["name"].startswith("mcp__peer__")] for request in requests]
            if scenario == "single-held":
                return results, definitions, refresh_while_held
            if scenario == "before-result":
                return results, definitions, (root / "refresh-before-last-result").exists()
            return results, definitions
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    controlled = ("before-result", "after-request", "http-before-result", "http-after-request", "http-single-held")
    scenarios = sys.argv[3:] or controlled
    if any(scenario not in (*controlled, "immediate") for scenario in scenarios):
        sys.exit(__doc__)
    differences = []
    for scenario in scenarios:
        reference, candidate = (run(path, scenario) for path in sys.argv[1:3])
        print(scenario, "Pi:", reference)
        print(scenario, "Rust:", candidate)
        if reference != candidate:
            differences.append(scenario)
        elif scenario == "http-single-held":
            assert reference == ([("1", False, "1")], [["mcp__peer__old"], ["mcp__peer__new"]], True), reference
        elif scenario.endswith("before-result"):
            assert reference[1:] == ([["mcp__peer__old"], ["mcp__peer__new"]], True), reference
        elif scenario.endswith("after-request"):
            assert reference[1] == [["mcp__peer__old"], ["mcp__peer__old"], ["mcp__peer__new"]], reference
    if differences:
        sys.exit("Dynamic MCP behavior differs")
