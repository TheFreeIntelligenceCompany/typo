#!/usr/bin/env python3
"""Exercise the HTTP transport at the curl process boundary without a network listener."""
import json
import os
from pathlib import Path
import sys
import time

config = sys.stdin.read()
args = sys.argv[1:]
lines = [line.split(" = ", 1) for line in config.splitlines()]
options = {k: json.loads(v) for k, v in lines}
body = json.loads(options["data-binary"]) if "data-binary" in options else None
if "--include" not in args:
    Path("request").write_text(config)
    if body["messages"][-1]["role"] == "tool":
        msg = {"role": "assistant", "content": "done"}
    else:
        msg = {"role": "assistant", "content": None, "tool_calls": [
            {"id": "remote-call", "type": "function", "function": {
                "name": "mcp__docs__lookup", "arguments": '{"query":"hello"}'}}]}
    for index, call in enumerate(msg.get("tool_calls", [])):
        call["index"] = index
    print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
    sys.exit()

assert options["url"] == "https://mcp.invalid/rpc"
headers = dict(json.loads(v).split(": ", 1) for k, v in lines if k == "header")
assert headers["authorization"] == "Bearer fixture"
assert "Bearer fixture" not in args
verb = args[args.index("--request") + 1]
method = body.get("method", "response") if body else verb
with open("http-log", "a") as log:
    log.write(method + "\n")
if method != "initialize":
    assert headers["mcp-session-id"] == "fixture/session"
    assert headers["mcp-protocol-version"] == "2025-06-18"
def wait_for(path):
    end = time.monotonic() + 5
    while not Path(path).exists():
        assert time.monotonic() < end, path
        time.sleep(0.005)

standalone = Path("enable-listener").exists()
if verb == "GET":
    assert headers["accept"] == "text/event-stream"
    if headers.get("last-event-id") == "list-page-1":
        print("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r")
        print("data: " + Path("pending-response").read_text() + "\n", flush=True)
        Path("list-resumed").touch()
        sys.exit()
    if not standalone:
        print("HTTP/1.1 405 Method Not Allowed\r\n\r")
        sys.exit()
    print("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r", flush=True)
    if "last-event-id" not in headers:
        print("id: server-event-1\nretry: 5\ndata: " +
              json.dumps({"jsonrpc": "2.0", "method": "ping", "id": "standalone-ping"}) + "\n", flush=True)
        sys.exit()
    assert headers["last-event-id"] == "server-event-1"
    Path("get-pid").write_text(str(os.getpid()))
    # This standalone stream is owned and terminated by the client. Model
    # latency before the first tool call has no bearing on its lifetime.
    while not Path("tool-updated").exists():
        time.sleep(0.01)
    print("id: server-event-2\ndata: " +
          json.dumps({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}) + "\n", flush=True)
    Path("get-sent").touch()
    time.sleep(30)
    sys.exit()
if method == "response" and body["id"] == "standalone-ping":
    assert body["result"] == {}
    Path("standalone-pong").touch()
if verb == "DELETE" and standalone:
    try:
        os.kill(int(Path("get-pid").read_text()), 0)
    except ProcessLookupError:
        Path("listener-closed").touch()
if verb == "DELETE" or method in ("notifications/initialized", "response"):
    print("HTTP/1.1 202 Accepted\r\n\r")
    sys.exit()
assert headers["accept"] == "application/json, text/event-stream"
assert headers["content-type"] == "application/json"
if method == "initialize":
    assert "mcp-session-id" not in headers and "mcp-protocol-version" not in headers
    if not Path("transient-tested").exists():
        Path("transient-tested").touch()
        print("HTTP/1.1 503 Unavailable\r\nContent-Type: text/plain\r\n\r\ntemporarily unavailable")
        sys.exit()
    result = {"serverInfo":{"name":"fixture","version":"1"},"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}}
elif method == "tools/list":
    description = "Find a revised document" if Path("tool-updated").exists() else "Find a document"
    result = {"tools": [{"name": "lookup", "description": description,
                         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}}}]}
elif method == "tools/call":
    assert body["params"]["arguments"] == {"query": "hello"}
    Path("tool-updated").touch()
    if standalone:
        wait_for("get-sent")
    result = {"content": [{"type": "text", "text": "HTTP tool replied"}]}
else:
    raise AssertionError(method)
reply = {"jsonrpc": "2.0", "id": body["id"], "result": result}
if method == "tools/list":
    print("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\n\r")
    print(": heartbeat\n")
    print("event: message\ndata: " + json.dumps({"jsonrpc": "2.0", "method": "ping", "id": "from-server"}) + "\n")
    if standalone and not Path("pending-response").exists():
        Path("pending-response").write_text(json.dumps(reply))
        print("id: list-page-1\nretry: 5\n\n", end="")
        # Drop the connection halfway through the next frame. Resume must
        # use list-page-1 so this reply can be delivered in full.
        print('id: incomplete\ndata: {"jsonrpc":', end="", flush=True)
    else:
        print("data: " + json.dumps(reply) + "\n")
else:
    print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: application/json\r\n\r")
    changed = {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}
    print(json.dumps([changed, reply] if method == "tools/call" and not standalone else reply))
