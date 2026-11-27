"""MCP stdio peer for CLI integration tests."""
import json
import os
from pathlib import Path
from urllib.parse import urlparse, unquote
import sys
import threading
import time

def send(message):
    print("")
    print(json.dumps(dict(jsonrpc="2.0", **message)), flush=True)

current_tool = os.environ["MCP_FIXTURE_NAME"]
replacement_tool = os.environ.get("MCP_REPLACE_WITH")
replacement_listed = False
withdrawn_calls = []

def publish_from_idle():
    global current_tool
    # The provider fixture bounds its wait after requesting publication.
    # The peer stays alive until the harness closes stdin.
    while not Path("publish-tool").exists():
        time.sleep(0.005)
    current_tool = "arrived"
    send({"method": "notifications/tools/list_changed"})
    Path("published-tool").touch()

if os.environ.get("MCP_START_EMPTY"):
    current_tool = None
    threading.Thread(target=publish_from_idle, daemon=True).start()

for line in sys.stdin:
    req = json.loads(line)
    method = req.get("method")
    if method == "initialize":
        assert req["params"]["clientInfo"]["name"] == "pi-port"
        assert req["params"]["capabilities"]["roots"] == {}
        send({"method": "roots/list", "id": "workspace"})
        roots = json.loads(sys.stdin.readline())
        assert roots["id"] == "workspace"
        root, = roots["result"]["roots"]
        path = Path(os.environ.get("MCP_EXPECT_ROOT", os.getcwd())).resolve()
        assert root["name"] == path.name
        assert Path(unquote(urlparse(root["uri"]).path)) == path
        result = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}, "resources": {}},
                  "serverInfo": {"name": "fixture", "version": "1"}}
        if os.environ.get("MCP_START_EMPTY") or replacement_tool:
            del result["capabilities"]["resources"]
    elif method == "notifications/initialized":
        continue
    elif method == "tools/list":
        assert "progressToken" not in req.get("params", {}).get("_meta", {})
        if current_tool is None:
            result = {"tools": []}
        elif not req["params"].get("cursor"):
            send({"method": "ping", "id": "server-ping"})
            pong = json.loads(sys.stdin.readline())
            assert pong["id"] == "server-ping" and pong["result"] == {}
            result = {"tools": [{"name": current_tool, "description": "Echo the count",
                                 "annotations": {"readOnlyHint": True, "destructiveHint": False, "title": "Echo"},
                                 "inputSchema": {"type": "object", "properties": {"count": {"type": "integer"}}, "required": ["count"]}}], "nextCursor": "page2"}
        else:
            result = {"tools": [{"name": "edit", "inputSchema":{"type":"object"}}]}
        if os.environ.get("MCP_VALIDATE_ARGS") and result["tools"] and result["tools"][0]["name"] == current_tool:
            schema=result["tools"][0]["inputSchema"]
            schema["properties"]["count"]["minimum"]=1
            schema["properties"]["flags"]={"type":"object","additionalProperties":{"type":"boolean"}}
            schema["required"].append("flags")
    elif method == "tools/call":
        if os.environ.get("MCP_VALIDATE_ARGS"):
            assert req["params"]["arguments"]["flags"] == {"ok":True}
            assert req["params"]["arguments"]["count"] >= 1
        send({"method": "notifications/message", "params": {"level": "debug",
              "logger": "fixture", "data": "counting\r\nitems"}})
        token = req["params"]["_meta"]["progressToken"]
        for progress in [{"progressToken": "unrelated", "progress": 0},
                         {"progressToken": token, "progress": "bad"},
                         {"progressToken": token, "progress": 1, "total": 3},
                         {"progressToken": token, "progress": 2, "message": "Finishing"}]:
            send({"method": "notifications/progress", "params": progress})
        if req["params"]["name"] != current_tool:
            error = {"id": req["id"], "error": {"code": -32601,
                     "message": "Tool mcp__peer__" + req["params"]["name"] + " not found"}}
            if replacement_tool and current_tool == replacement_tool and not replacement_listed:
                # Hold the stale call until the replacement list is sent so the
                # next provider request observes the new catalog under load.
                withdrawn_calls.append(error)
            else:
                send(error)
            continue
        count = req["params"]["arguments"]["count"]
        assert type(count) is int
        if replacement_tool and replacement_tool != current_tool:
            current_tool = replacement_tool
            send({"method": "notifications/tools/list_changed"})
        result = {"content": [{"type": "text", "text": f"count={count}"}],
                  "structuredContent": {"count": count}, "_meta": {"fixture": "internal"}}
    elif method == "resources/list":
        if os.environ.get("MCP_FAIL_LIST"):
            send({"id": req["id"], "error": {"code": -32000, "message": "offline catalog"}})
            continue
        if req["params"].get("cursor") == "second":
            result = {"resources": [{"uri": "fixture://two", "name": "two"}]}
        else:
            result = {"resources": [{"uri": "fixture://one", "_meta": {"x": 1}, "icons": []},
                                    {"uri": "ui://hidden", "name": "app"},
                                    {"uri": "fixture://app", "mimeType": "text/html; profile=mcp-app"}]}
            if os.environ.get("MCP_TWO_PAGES"):
                result["nextCursor"] = "second"
    elif method == "resources/read":
        assert req["params"]["uri"] == "fixture://two"
        result = {"contents": [{"uri": "fixture://two", "text": "the resource body", "_meta": {"x": 1}}]}
    elif method == "resources/templates/list" and os.environ.get("MCP_TEMPLATES"):
        result = {"resourceTemplates": [{"name": "document", "uriTemplate": "fixture://doc/{id}",
                                         "_meta": {"x": 1}, "icons": []},
                                        {"name": "view", "uriTemplate": "ui://doc/{id}"}]}
    elif method == "resources/templates/list":
        send({"id": req["id"], "error": {"code": -32601, "message": "Method not found"}})
        continue
    else:
        raise AssertionError(method)
    send({"id": req["id"], "result": result})
    if method == "tools/list" and req["params"].get("cursor") == "page2" and current_tool == replacement_tool:
        replacement_listed = True
        for error in withdrawn_calls:
            send(error)
        withdrawn_calls.clear()

if os.environ.get("MCP_CLOSE_MARKER"):
    Path(os.environ["MCP_CLOSE_MARKER"]).write_text("closed")
