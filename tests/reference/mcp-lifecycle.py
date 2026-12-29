#!/usr/bin/env python3
"""Compare MCP connection-lifecycle behavior in Pi 1.0 and the Rust CLI.

Usage: python3 tests/reference/mcp-lifecycle.py PI_BINARY RUST_BINARY [scenario]
Both binary paths must be absolute. Scenarios:

  stdio-reconnect           Peer exits after a successful reply. The provider waits
                            for its exit before issuing the next call.
  stdio-drop-in-call        Peer exits during a call. The CLI reports that error,
                            opens a new transport for the next call, and stops cleanly.
  http-discovery-retry      Initialize answers 503 twice, then succeeds:
                            three handshakes, one session DELETE at exit.
  http-discovery-exhausted  Initialize always answers 503: three handshakes,
                            the session continues without MCP tools.
  http-header-auth-call     A 401 on tools/call with a configured
                            Authorization header names the auth failure.
  http-provider-auth-call   A 401 on tools/call with auth.provider asks for
                            that provider's sign-in.
  http-readonly-retry       resources/read answers 502 once, then succeeds:
                            read-only requests retry once.
  http-tool-no-retry        tools/call answers 502: tool calls never retry.

Upstream contract: McpServerConnection.open retries transient HTTP connect
failures after 250ms and 1000ms; withClient retries read-only requests once
after a transient HTTP error, retries an expired session once on a fresh
session, and converts a rejected request into the sign-in message; a dropped
transport marks the connection disconnected and the next call reconnects.
"""

import http.server
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import time
import socket
import errno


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
    with tempfile.TemporaryDirectory() as temporary:
        root = pathlib.Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        state = root / "mcp-state"
        state.mkdir()
        provider_requests = []
        counters = {"initialize": 0, "tools_call": 0, "resources_read": 0,
                    "delete": 0}
        http_scenario = scenario.startswith("http-")

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if self.path == "/mcp":
                    self.do_mcp(request)
                    return
                provider_requests.append(request)
                calls = {
                    "stdio-reconnect": [
                        [("first", {"label": "first"})],
                        [("second", {"label": "second"})],
                        [("third", {"label": "third"})],
                    ],
                    "http-readonly-retry": [
                        [("read", {"server": "docs", "uri": "docs://a"})],
                    ],
                }.get("stdio-reconnect" if scenario == "stdio-drop-in-call" else scenario, [[("call", {"label": "work"})]])
                index = len(provider_requests) - 1
                if scenario == "stdio-reconnect" and index == 1:
                    # Submit the second call only after the first peer has exited.
                    # A drop while a call is pending has its own scenario.
                    address = ("127.0.0.1", int((state / "lifetime-port").read_text()))
                    deadline = time.monotonic() + 3
                    with socket.socket() as probe:
                        while True:
                            try:
                                probe.bind(address)
                                break
                            except OSError as error:
                                if error.errno != errno.EADDRINUSE or time.monotonic() >= deadline:
                                    raise
                                time.sleep(0.01)
                if index < len(calls):
                    tool_calls = [
                        {"index": i, "id": call_id, "type": "function", "function": {
                            "name": ("read_mcp_resource" if scenario == "http-readonly-retry"
                                     else "mcp__docs__probe"),
                            "arguments": json.dumps(arguments)}}
                        for i, (call_id, arguments) in enumerate(calls[index])
                    ]
                    chunk = {"choices": [{"index": 0, "delta": {"tool_calls": tool_calls},
                                          "finish_reason": "tool_calls"}]}
                else:
                    chunk = {"choices": [{"index": 0, "delta": {"content": "done"},
                                          "finish_reason": "stop"}]}
                body = ("data: " + json.dumps(chunk) + "\n\ndata: [DONE]\n\n").encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                self.send_error(405)

            def do_DELETE(self):
                counters["delete"] += 1
                self.send_response(204)
                self.end_headers()

            def reply(self, body, session=None):
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                if session:
                    self.send_header("Mcp-Session-Id", session)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def fail(self, status, body):
                data = body.encode()
                self.send_response(status)
                self.send_header("Content-Type", "text/plain")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def do_mcp(self, request):
                method = request.get("method")
                if "id" not in request:
                    self.send_response(202)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                if method == "initialize":
                    counters["initialize"] += 1
                    if scenario == "http-discovery-retry" and counters["initialize"] < 3:
                        self.fail(503, "temporarily unavailable")
                        return
                    if scenario == "http-discovery-exhausted":
                        self.fail(503, "temporarily unavailable")
                        return
                    if scenario == "http-provider-auth-call" and \
                            self.headers.get("Authorization") != "Bearer fixture-token":
                        self.fail(401, "missing provider token")
                        return
                    result = {"protocolVersion": "2025-11-25",
                              "capabilities": {"tools": {}, "resources": {}},
                              "serverInfo": {"name": "fixture", "version": "1"}}
                    message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                    self.reply(json.dumps(message).encode(), "fixture-session")
                    return
                if method == "tools/list":
                    result = {"tools": [{"name": "probe", "description": "Probe",
                                         "inputSchema": {"type": "object", "required": ["label"],
                                                         "properties": {"label": {"type": "string"}}}}]}
                    message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                    self.reply(json.dumps(message).encode())
                    return
                if method == "resources/templates/list":
                    self.reply(json.dumps({"jsonrpc": "2.0", "id": request["id"],
                                           "result": {"resourceTemplates": []}}).encode())
                    return
                if method == "resources/list":
                    result = {"resources": [{"uri": "docs://a", "name": "Doc A"}]}
                    message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                    self.reply(json.dumps(message).encode())
                    return
                if method == "resources/read":
                    counters["resources_read"] += 1
                    if scenario == "http-readonly-retry" and counters["resources_read"] == 1:
                        self.fail(502, "bad gateway")
                        return
                    result = {"contents": [{"uri": request["params"]["uri"],
                                            "text": "doc body"}]}
                    message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                    self.reply(json.dumps(message).encode())
                    return
                if method == "tools/call":
                    counters["tools_call"] += 1
                    if scenario in ("http-header-auth-call", "http-provider-auth-call"):
                        self.fail(401, "token rejected")
                        return
                    if scenario == "http-tool-no-retry" and counters["tools_call"] == 1:
                        self.fail(502, "bad gateway")
                        return
                    label = request["params"]["arguments"]["label"]
                    message = {"jsonrpc": "2.0", "id": request["id"],
                               "result": {"content": [{"type": "text", "text": label}]}}
                    self.reply(json.dumps(message).encode())
                    return
                self.send_error(400)

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            model = {"providers": {"local": {
                "api": "openai-completions",
                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture-token",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
            }}}
            (agent / "models.json").write_text(json.dumps(model))
            if scenario in ("stdio-reconnect", "stdio-drop-in-call"):
                fixture = pathlib.Path(__file__).resolve().parents[1] / "fixtures" / "mcp_lifecycle.py"
                docs = {"command": sys.executable, "args": [str(fixture)],
                        "env": {"MCP_STATE": str(state), **({"MCP_EXIT_DURING": "second"} if scenario == "stdio-drop-in-call" else {"MCP_EXIT_AFTER":"first","MCP_WATCH_EXIT":"1"})},
                        "exposure": "direct"}
            elif scenario == "http-header-auth-call":
                docs = {"url": f"http://127.0.0.1:{server.server_port}/mcp",
                        "headers": {"Authorization": "Bearer fixture"},
                        "exposure": "direct"}
            elif scenario == "http-provider-auth-call":
                docs = {"url": f"http://127.0.0.1:{server.server_port}/mcp",
                        "auth": {"provider": "local"}, "exposure": "direct"}
            else:
                docs = {"url": f"http://127.0.0.1:{server.server_port}/mcp",
                        "exposure": "direct"}
            (agent / "mcp.json").write_text(json.dumps({"mcpServers": {"docs": docs}}))
            env = dict(_inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent),
                       PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local",
                 "--model", "test", "hello"],
                cwd=root, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30, check=True,
            )
            events = [json.loads(line) for line in process.stdout.splitlines()]
            results = [(event["message"]["toolCallId"], event["message"]["isError"],
                        event["message"]["content"][0]["text"])
                       for event in events if event["type"] == "message_end"
                       and event["message"].get("role") == "toolResult"]
            provider_tools = sorted(
                tool["function"]["name"]
                for request in provider_requests for tool in request.get("tools", [])
                if tool["function"]["name"].startswith("mcp__"))
            outcome = (results, provider_tools, len(provider_requests),
                       tuple(sorted(counters.items())))
            if scenario in ("stdio-reconnect", "stdio-drop-in-call"):
                inits = len((state / "inits").read_text().splitlines())
                outcome += ((inits, (state / "shutdown").exists()),)
                assert results == [("first", False, "first"),
                                   ("second", True, "MCP connection closed") if scenario == "stdio-drop-in-call" else ("second", False, "second"),
                                   ("third", False, "third")], results
                assert outcome[-1] == (2, True), outcome
                if scenario == "stdio-drop-in-call":
                    assert (state / "calls").read_text().splitlines() == ["first","second","third"]
            elif scenario == "http-discovery-retry":
                assert counters == {"initialize": 3, "tools_call": 1,
                                    "resources_read": 0, "delete": 1}, counters
                assert results == [("call", False, "work")], results
            elif scenario == "http-discovery-exhausted":
                assert counters["initialize"] == 3, counters
                assert provider_tools == [], provider_tools
                assert results == [("call", True, "Tool mcp__docs__probe not found")], results
            elif scenario == "http-header-auth-call":
                assert results == [("call", True,
                                    "MCP server requires authentication")], results
            elif scenario == "http-provider-auth-call":
                assert results == [("call", True,
                                    'MCP server "docs" requires sign-in. '
                                    "Run /login local to sign in.")], results
            elif scenario == "http-readonly-retry":
                assert counters["resources_read"] == 2, counters
                assert len(results) == 1 and not results[0][1], results
                assert "doc body" in results[0][2], results
            elif scenario == "http-tool-no-retry":
                assert counters["tools_call"] == 1, counters
                assert results == [("call", True,
                                    "MCP HTTP request failed with status 502: bad gateway")], results
            return outcome
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    reference_path, candidate_path = (str(pathlib.Path(path).resolve()) for path in sys.argv[1:3])
    differences = []
    scenarios = sys.argv[3:] or (
        "stdio-reconnect", "stdio-drop-in-call", "http-discovery-retry", "http-discovery-exhausted",
        "http-header-auth-call", "http-provider-auth-call", "http-readonly-retry",
        "http-tool-no-retry")
    for scenario in scenarios:
        reference = run(reference_path, scenario)
        candidate = run(candidate_path, scenario)
        print(scenario, "Pi:", reference)
        print(scenario, "Rust:", candidate)
        if reference != candidate:
            differences.append(scenario)
    if differences:
        sys.exit("MCP lifecycle behavior differs")
