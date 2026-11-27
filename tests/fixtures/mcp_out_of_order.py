"""MCP stdio peer that completes the second call before the first."""
import json
import os
import sys


def send(value):
    print(json.dumps(value), flush=True)

pending = []
for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    if method == "initialize":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{
            "protocolVersion":"2025-11-25", "capabilities":{"tools":{}}, "serverInfo":{"name":"fixture", "version":"1"}}})
    elif method == "tools/list":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{"tools":[{
            "name":"probe", "description":"out of order", "inputSchema":{"type":"object", "properties":{"label":{"type":"string"}}, "required":["label"]}}]}})
    elif method == "tools/call":
        if os.environ.get("MCP_BATCH_DISCONNECT") == "before-results":
            sys.exit(0)
        pending.append(request)
        if len(pending) == 2 and not os.environ.get("MCP_BATCH_HOLD"):
            if os.environ.get("MCP_BATCH_NOISE"):
                print("fixture diagnostic", flush=True)
                send({"jsonrpc": "1.0", "id": pending[0]["id"], "result": {}})
                send({"jsonrpc": "2.0", "id": pending[1]["id"], "error": {"code": -32603}})
            for call in reversed(pending):
                label = call["params"].get("arguments", {}).get("label", call["params"]["name"])
                send({"jsonrpc":"2.0", "method":"notifications/progress", "params":{
                    "progressToken":call["params"]["_meta"]["progressToken"], "progress":1,
                    "message":label}})
                send({"jsonrpc":"2.0", "id":call["id"], "result":{
                    "content":[{"type":"text", "text":label}]}})
                if os.environ.get("MCP_BATCH_DISCONNECT") == "after-result":
                    sys.exit(0)
    elif method == "ping":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{}})
