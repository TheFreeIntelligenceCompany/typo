"""Fixture MCP server for the agent-session-mcp suite prototype."""
import json
import os
import sys
import time

TINY_PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg=="

MODE = os.environ.get("FIXTURE_MODE", "direct")
RESOURCES = os.environ.get("FIXTURE_RESOURCES") == "1"
INSTRUCTIONS = os.environ.get("FIXTURE_INSTRUCTIONS")
INIT_DELAY = float(os.environ.get("FIXTURE_INIT_DELAY", "0"))
INIT_GATE = os.environ.get("FIXTURE_INIT_GATE")
NAME = os.environ.get("FIXTURE_NAME", "docs")
CALLS = os.environ.get("FIXTURE_CALLS")
EXTRA = os.environ.get("FIXTURE_EXTRA")
PHASE = os.environ.get("FIXTURE_PHASE")
READY = os.environ.get("FIXTURE_READY")
DASH = os.environ.get("FIXTURE_DASH") == "1"

TOOLS = [
    {"name": "search", "description": "Search the docs.",
     "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]},
     "outputSchema": {"type": "object", "properties": {"hits": {"type": "array", "items": {"type": "string"}}}, "required": ["hits"]}},
    {"name": "fail", "description": "Always fails.", "inputSchema": {"type": "object", "properties": {}},
     "annotations": {"title": "Fail", "destructiveHint": True, "readOnlyHint": False, "idempotentHint": "yes"}},
    {"name": "shot", "description": "Returns an image.", "inputSchema": {"type": "object", "properties": {}}},
]
ONLY = os.environ.get("FIXTURE_ONLY")

if DASH:
    extra_tools = [
        {"name": "read-file", "description": "dashed", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "read_file", "description": "underscored", "inputSchema": {"type": "object", "properties": {}}},
    ]
    if os.environ.get("FIXTURE_REVERSE") == "1":
        extra_tools.reverse()
    TOOLS = extra_tools + TOOLS


if ONLY:
    FEED = {"name": "feed", "description": "A feed only the replacement offers.",
            "inputSchema": {"type": "object", "properties": {"topic": {"type": "string"}}}}
    TOOLS = [tool for tool in TOOLS + [FEED] if tool["name"] in ONLY.split(",")]


def send(message):
    print(json.dumps(dict(jsonrpc="2.0", **message)), flush=True)


def log_call(text):
    if CALLS:
        with open(CALLS, "a") as f:
            f.write(text + "\n")


if PHASE:
    import threading
    def watch():
        last = open(PHASE).read() if os.path.exists(PHASE) else None
        while True:
            time.sleep(0.03)
            now = open(PHASE).read() if os.path.exists(PHASE) else None
            if now != last:
                last = now
                send({"method": "notifications/tools/list_changed"})
    threading.Thread(target=watch, daemon=True).start()

for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    if method == "initialize":
        if os.environ.get("FIXTURE_INIT_FAIL"):
            sys.exit(3)
        if INIT_DELAY < 0:
            time.sleep(3600)
        elif INIT_GATE:
            while True:
                try:
                    with open(INIT_GATE) as gate:
                        if gate.read().strip() != "hold":
                            break
                except FileNotFoundError:
                    pass
                time.sleep(0.01)
        elif INIT_DELAY:
            time.sleep(INIT_DELAY)
        result = {"protocolVersion": "2025-11-25",
                  "capabilities": {"tools": {}, **({"resources": {}} if RESOURCES else {})},
                  "serverInfo": {"name": NAME, "version": "1.0.0"}}
        if INSTRUCTIONS:
            result["instructions"] = INSTRUCTIONS
        send({"id": request["id"], "result": result})
    elif method == "tools/list":
        tools = TOOLS
        if PHASE and os.path.exists(PHASE) and open(PHASE).read().strip() == "no-fail":
            tools = [tool for tool in TOOLS if tool["name"] != "fail"]
        send({"id": request["id"], "result": {"tools": tools}})
        if READY:
            with open(READY, "w") as ready:
                ready.write("ready")
    elif method == "resources/list":
        send({"id": request["id"], "result": {"resources": [
            {"uri": "docs://intro", "name": "intro", "mimeType": "text/markdown", "_meta": {"x": 1}},
            {"uri": "ui://docs/viewer", "name": "viewer", "mimeType": "text/html;profile=mcp-app"},
        ]}})
    elif method == "resources/templates/list":
        send({"id": request["id"], "result": {"resourceTemplates": [
            {"uriTemplate": "docs://pages/{slug}", "name": "page",
             "icons": [{"src": "data:image/png;base64,AAAA"}]},
        ]}})
    elif method == "resources/read":
        uri = request["params"]["uri"]
        log_call("read:" + uri)
        send({"id": request["id"], "result": {"contents": [
            {"uri": uri, "mimeType": "text/markdown", "text": "# " + uri}]}})
    elif method == "tools/call":
        params = request["params"]
        name = params["name"]
        arguments = params.get("arguments") or {}
        log_call(name + ":" + json.dumps(arguments, separators=(",", ":"), sort_keys=True))
        if name == "search":
            query = arguments.get("query")
            hits = [query + " guide", query + " faq"]
            send({"id": request["id"], "result": {"content": [{"type": "text", "text": "\n".join(hits)}],
                                                   "structuredContent": {"hits": hits}}})
        elif name == "feed":
            send({"id": request["id"], "result": {"content": [
                {"type": "text", "text": "feed:" + str(arguments.get("topic"))}]}})
        elif name == "shot":
            send({"id": request["id"], "result": {"content": [
                {"type": "image", "data": TINY_PNG, "mimeType": "image/png"}]}})
        elif name in ("read-file", "read_file"):
            send({"id": request["id"], "result": {"content": [{"type": "text", "text": name}]}})
        else:
            send({"id": request["id"], "result": {"content": [{"type": "text", "text": "server exploded"}],
                                                  "isError": True}})
    elif method == "ping":
        send({"id": request["id"], "result": {}})
    elif "id" in request:
        send({"id": request["id"], "error": {"code": -32601, "message": "Method not found"}})
