#!/usr/bin/env python3
"""Exercise the HTTP MCP transport at the curl process boundary without a network listener.

Two catalog-refresh orderings are served deterministically, for both delivery
paths (a standalone GET event stream, or the tool call's own POST stream):

* ``before-result``: the call that publishes ``tools/list_changed`` keeps its own
  reply back until the client starts the *next* catalog request. That second
  refresh request is only sent after the first refresh's pages were received, so
  the replacement is published at the next request boundary.
* ``after-request``: the publishing call is made by the request *after* the one
  whose declaration is checked, so that request carries the old catalog and the
  following one the replacement.

Every notification is published by one call of a two-call batch: a lone tool call
is executed without the polling batch, so its notifications would only be read at
the next request boundary.

The second catalog request is the acknowledgement barrier. The client queues two
``tools/list_changed`` notifications, starts one refresh, and only starts the
following one after accepting the first. Waiting for it therefore proves the
first refresh was consumed before the triggering call is allowed to reply; the
ordering does not depend on how fast either side runs.
"""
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


def call(number, query):
    return {"id": f"lookup-{number}", "type": "function", "function": {
        "name": "mcp__docs__lookup", "arguments": json.dumps({"query": query})}}


if "--include" not in args:
    Path("request").write_text(config)
    number = 1 + len(list(Path(".").glob("provider-request-*")))
    Path(f"provider-request-{number}").write_text(config)
    ordering = Path("ordering").read_text().strip()
    last = body["messages"][-1]
    if last["role"] == "user":
        calls = [call(1, "hello")]
        if ordering == "before-result":
            calls.append(call(2, "revised"))
    elif ordering == "after-request" and last.get("tool_call_id") == "lookup-1":
        # The notification is published by the first of two calls, so the client keeps
        # polling its batch while that call holds its reply.
        calls = [call(3, "third"), call(4, "fourth")]
    else:
        calls = []
    if calls:
        msg = {"role": "assistant", "content": None, "tool_calls": calls}
    else:
        msg = {"role": "assistant", "content": "done"}
    for index, entry in enumerate(msg.get("tool_calls", [])):
        entry["index"] = index
    print("data: " + json.dumps({"choices": [{"delta": msg, "finish_reason": "tool_calls" if calls else "stop"}]}) + "\n")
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

standalone = Path("enable-listener").exists()
ordering = Path("ordering").read_text().strip()


def wait_for(path):
    end = time.monotonic() + 4
    while not Path(path).exists():
        assert time.monotonic() < end, path
        time.sleep(0.005)


def frame(message):
    return "data: " + json.dumps(message) + "\n"


changed = {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}

if verb == "GET":
    assert headers["accept"] == "text/event-stream"
    if headers.get("last-event-id") == "incomplete":
        print("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r")
        # The client can close curl as soon as it receives the matching reply.
        # Record the resumed GET while the server still owns the response.
        reply = Path("pending-response").read_text()
        Path("list-resumed").touch()
        print("data: " + reply + "\n", flush=True)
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
    # The standalone stream stays open until the client shuts the session down.
    # Notifications are only published once the triggering call asks for them.
    wait_for("notify-now")
    for event in ("server-event-2", "server-event-3"):
        print(f"id: {event}\n" + frame(changed), flush=True)
    Path("get-sent").touch()
    time.sleep(30)
    sys.exit()

if method == "response":
    if body["id"] == "standalone-ping":
        assert body["result"] == {}
        Path("standalone-pong").touch()
    print("HTTP/1.1 202 Accepted\r\n\r")
    sys.exit()

if verb == "DELETE":
    if standalone:
        try:
            os.kill(int(Path("get-pid").read_text()), 0)
        except ProcessLookupError:
            Path("listener-closed").touch()
    print("HTTP/1.1 202 Accepted\r\n\r")
    sys.exit()

if method == "notifications/initialized":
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
    result = {"serverInfo": {"name": "fixture", "version": "1"},
              "protocolVersion": "2025-06-18", "capabilities": {"tools": {}}}
    print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: application/json\r\n\r")
    print(json.dumps({"jsonrpc": "2.0", "id": body["id"], "result": result}))
    sys.exit()

if method == "tools/list":
    description = "Find a revised document" if Path("tool-updated").exists() else "Find a document"
    result = {"tools": [{"name": "lookup", "description": description,
                         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}}}]}
    reply = {"jsonrpc": "2.0", "id": body["id"], "result": result}
    if not Path("list-count").exists():
        # Startup discovery is a single page delivered on an event stream.
        Path("list-count").touch()
        print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: text/event-stream; charset=utf-8\r\n\r")
        print(": heartbeat\n")
        print(frame({"jsonrpc": "2.0", "method": "ping", "id": "from-server"}))
        print(frame(reply))
        sys.exit()
    ping = None
    if not Path("refresh-one").exists():
        Path("refresh-one").touch()
        ping = frame({"jsonrpc": "2.0", "method": "ping", "id": "from-server"})
        if standalone and not Path("pending-response").exists():
            # Interrupt the first refresh page so the client resumes it with GET.
            Path("pending-response").write_text(json.dumps(reply))
            print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: text/event-stream; charset=utf-8\r\n\r")
            print(": heartbeat\n")
            print(ping)
            print("id: list-page-1\nretry: 5\n\n", end="")
            print('id: incomplete\ndata: {"jsonrpc":', end="", flush=True)
            sys.exit()
    else:
        # A second refresh cycle started, which means the first one was accepted.
        Path("refresh-consumed").touch()
    print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: text/event-stream; charset=utf-8\r\n\r")
    print(": heartbeat\n")
    if ping:
        print(ping)
    print(frame(reply))
    sys.exit()

assert method == "tools/call", method
query = body["params"]["arguments"]["query"]
reply = {"jsonrpc": "2.0", "id": body["id"],
         "result": {"content": [{"type": "text", "text": "HTTP tool replied"}]}}
trigger = query == ("hello" if ordering == "before-result" else "third")
if not trigger:
    print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: application/json\r\n\r")
    print(json.dumps(reply))
    sys.exit()
Path("tool-updated").touch()
Path("notify-now").touch()
if standalone:
    wait_for("get-sent")
    wait_for("refresh-consumed")
    print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: application/json\r\n\r")
    print(json.dumps(reply))
    sys.exit()
print("HTTP/1.1 200 OK\r\nMcp-Session-Id: fixture/session\r\nContent-Type: text/event-stream\r\n\r", flush=True)
for _ in range(2):
    print(frame(changed), flush=True)
wait_for("refresh-consumed")
print(frame(reply), flush=True)
