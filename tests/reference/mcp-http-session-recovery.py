#!/usr/bin/env python3
"""Compare HTTP MCP stale-POST session recovery in Pi 1.0 and the Rust CLI.

Usage: python3 tests/reference/mcp-http-session-recovery.py PI_BINARY RUST_BINARY
Add an optional scenario name to compare only that case.
Both binary paths must be absolute.

Upstream `McpServerConnection.withClient` retries a request once when the
transport reports `McpSessionExpiredError` (a POST answered 404 while a
session was established), because the server did not run it. Concurrent
siblings detach the old client without closing it and share one fresh
session: only one extra `initialize` happens. A 404 without a session is an
ordinary HTTP error and is not retried, and a second expiry is not retried.
"""

import http.server
import json
import os
import pathlib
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


def run(binary, scenario):
    with tempfile.TemporaryDirectory() as temporary:
        root = pathlib.Path(temporary)
        agent = root / "agent"
        agent.mkdir()
        provider_requests = []
        initialize_count = 0
        tools_list_count = 0
        tool_posts = []  # (label, session header or None), in arrival order
        fast_finished = threading.Event()
        anonymous = scenario == "anonymous-404"
        always_expire = scenario == "stale-twice"
        parallel = scenario in ("stale-parallel", "simultaneous-expiry")
        stale_requests = threading.Barrier(2) if scenario == "simultaneous-expiry" else None

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                if self.path == "/mcp":
                    self.do_mcp(request)
                    return
                provider_requests.append(request)
                if len(provider_requests) == 1:
                    labels = [("slow", "slow"), ("fast", "fast")] if parallel else [("slow", "slow")]
                    calls = [
                        {"index": index, "id": call_id, "type": "function", "function": {
                            "name": "mcp__docs__probe",
                            "arguments": json.dumps({"label": label})}}
                        for index, (call_id, label) in enumerate(labels)
                    ]
                    chunk = {"choices": [{"index": 0, "delta": {"tool_calls": calls},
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
                # Neither CLI's server-to-client GET stream is used here.
                self.send_error(405)

            def do_DELETE(self):
                self.send_response(204)
                self.end_headers()

            def reply(self, content_type, body, session=None):
                self.send_response(200)
                self.send_header("Content-Type", content_type)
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
                nonlocal initialize_count, tools_list_count
                method = request.get("method")
                if "id" not in request:
                    self.send_response(202)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                session = self.headers.get("Mcp-Session-Id")
                if method == "initialize":
                    initialize_count += 1
                    result = {"protocolVersion": "2025-11-25",
                              "capabilities": {"tools": {}},
                              "serverInfo": {"name": "fixture", "version": "1"}}
                    issued = None if anonymous else (
                        "stale-fixture" if initialize_count == 1 else "fresh-fixture")
                    message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                    self.reply("application/json", json.dumps(message).encode(), issued)
                    return
                if method == "tools/list":
                    tools_list_count += 1
                    result = {"tools": [{"name": "probe", "description": "Probe",
                                         "inputSchema": {"type": "object", "required": ["label"],
                                                         "properties": {"label": {"type": "string"}}}}]}
                    message = {"jsonrpc": "2.0", "id": request["id"], "result": result}
                    self.reply("application/json", json.dumps(message).encode())
                    return
                if method == "tools/call":
                    label = request["params"]["arguments"]["label"]
                    tool_posts.append((label, session))
                    if anonymous:
                        self.fail(404, "fixture anonymous failure")
                        return
                    if session == "stale-fixture" or (always_expire and session == "fresh-fixture"):
                        if stale_requests is not None:
                            stale_requests.wait(timeout=5)
                        self.fail(404, "gone")
                        return
                    if label == "fast":
                        message = {"jsonrpc": "2.0", "id": request["id"],
                                   "result": {"content": [{"type": "text", "text": "fast"}]}}
                        self.reply("application/json", json.dumps(message).encode())
                        fast_finished.set()
                        return
                    # Fresh slow call: report progress, finish after its sibling.
                    if parallel:
                        assert fast_finished.wait(timeout=3)
                    import time
                    time.sleep(0.15)
                    progress = {"jsonrpc": "2.0", "method": "notifications/progress", "params": {
                        "progressToken": request["params"]["_meta"]["progressToken"],
                        "progress": 1, "message": "recovered"}}
                    message = {"jsonrpc": "2.0", "id": request["id"],
                               "result": {"content": [{"type": "text", "text": "slow"}]}}
                    body = "".join(f"data: {json.dumps(frame)}\n\n"
                                   for frame in (progress, message)).encode()
                    self.reply("text/event-stream", body)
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
                "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
            }}}
            (agent / "models.json").write_text(json.dumps(model))
            servers = {"docs": {"url": f"http://127.0.0.1:{server.server_port}/mcp",
                                "exposure": "direct"}}
            (agent / "mcp.json").write_text(json.dumps({"mcpServers": servers}))
            env = dict(_inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent),
                       PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local",
                 "--model", "test", "hello"],
                cwd=root, env=env, capture_output=True, text=True, timeout=20, check=True,
            )
            events = [json.loads(line) for line in process.stdout.splitlines()]
            execution = [(event["type"], event["toolCallId"]) for event in events
                         if event["type"] in ("tool_execution_start", "tool_execution_end")]
            results = [(event["message"]["toolCallId"], event["message"]["isError"],
                        event["message"]["content"][0]["text"])
                       for event in events if event["type"] == "message_end"
                       and event["message"].get("role") == "toolResult"]
            updates = [(event["toolCallId"],
                        (event.get("partialResult", {}).get("content") or [{}])[0].get("text"))
                       for event in events if event["type"] == "tool_execution_update"]
            counters = (initialize_count, tools_list_count, tuple(sorted(tool_posts)),
                        len(provider_requests))
            if scenario == "stale-single":
                assert counters == (2, 2, (("slow", "fresh-fixture"),
                                            ("slow", "stale-fixture")), 2), counters
                assert results == [("slow", False, "slow")], results
                assert updates == [("slow", "recovered")], updates
            elif parallel:
                assert counters == (2, 2, (("fast", "fresh-fixture"), ("fast", "stale-fixture"),
                                            ("slow", "fresh-fixture"), ("slow", "stale-fixture")), 2), counters
                # Completion is fast-then-slow; the transcript keeps call order.
                ends = [call_id for kind, call_id in execution if kind == "tool_execution_end"]
                assert ends == ["fast", "slow"], execution
                assert results == [("slow", False, "slow"), ("fast", False, "fast")], results
                assert updates == [("slow", "recovered")], updates
            elif scenario == "stale-twice":
                assert counters == (2, 2, (("slow", "fresh-fixture"),
                                            ("slow", "stale-fixture")), 2), counters
                assert results == [("slow", True, "MCP session expired")], results
                assert updates == [], updates
            elif scenario == "anonymous-404":
                assert counters == (1, 1, (("slow", None),), 2), counters
                assert results == [("slow", True,
                                    "MCP HTTP request failed with status 404: fixture anonymous failure")], results
                assert updates == [], updates
            return execution, results, updates, counters
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    reference_path, candidate_path = (str(pathlib.Path(path).resolve()) for path in sys.argv[1:3])
    differences = []
    scenarios = sys.argv[3:] or ("stale-single", "stale-parallel", "simultaneous-expiry",
                                 "stale-twice", "anonymous-404")
    for scenario in scenarios:
        reference = run(reference_path, scenario)
        candidate = run(candidate_path, scenario)
        print(scenario, "Pi:", reference)
        print(scenario, "Rust:", candidate)
        if reference != candidate:
            differences.append(scenario)
    if differences:
        sys.exit("MCP HTTP session recovery differs")
