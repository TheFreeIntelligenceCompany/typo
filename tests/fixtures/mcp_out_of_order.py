"""MCP stdio peer that completes the second call before the first."""
import json
import sys


def send(value):
    print(json.dumps(value), flush=True)

pending = []
for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    if method == "initialize":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{
            "protocolVersion":"2025-11-25", "capabilities":{}, "serverInfo":{"name":"fixture", "version":"1"}}})
    elif method == "tools/call":
        pending.append(request)
        if len(pending) == 2:
            for call in reversed(pending):
                send({"jsonrpc":"2.0", "method":"notifications/progress", "params":{
                    "progressToken":call["params"]["_meta"]["progressToken"], "progress":1,
                    "message":call["params"]["name"]}})
                send({"jsonrpc":"2.0", "id":call["id"], "result":{
                    "content":[{"type":"text", "text":call["params"]["name"]}]}})
    elif method == "ping":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{}})
