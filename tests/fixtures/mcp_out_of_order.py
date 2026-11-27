"""MCP stdio peer that completes the second call before the first."""
import json
import os
from pathlib import Path
import sys
import time


def send(value):
    print(json.dumps(value), flush=True)


def finish(call, label):
    send({"jsonrpc": "2.0", "method": "notifications/progress", "params": {
        "progressToken": call["params"]["_meta"]["progressToken"], "progress": 1, "message": label}})
    send({"jsonrpc": "2.0", "id": call["id"], "result": {
        "content": [{"type": "text", "text": label}]}})


peer = os.environ.get("MCP_BATCH_PEER")
wait_for_nested_cancellation = os.environ.get("MCP_NESTED_CANCEL")
resource_batch = os.environ.get("MCP_RESOURCE_BATCH")
resource_reply = None
pending = []
timed_out = None
saw_timeout_cancel = False

def finish_resource_batch():
    global resource_reply
    if pending and resource_reply is not None:
        finish(pending.pop(0), "fast")
        time.sleep(0.15)
        send(resource_reply)
        resource_reply = None


for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    if method == "initialize":
        capabilities = {"tools": {}}
        if resource_batch:
            capabilities["resources"] = {}
        send({"jsonrpc":"2.0", "id":request["id"], "result":{
            "protocolVersion":"2025-11-25", "capabilities":capabilities, "serverInfo":{"name":"fixture", "version":"1"}}})
    elif method == "tools/list":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{"tools":[{
            "name":"probe", "description":"out of order", "inputSchema":{"type":"object", "properties":{"label":{"type":"string"}}, "required":["label"]}}]}})
    elif method == "tools/call":
        if os.environ.get("MCP_BATCH_DISCONNECT") == "before-results":
            sys.exit(0)
        label = request["params"].get("arguments", {}).get("label")
        if peer == "fast":
            Path("fast-called").touch()
            if os.environ.get("MCP_BATCH_PEER_DISCONNECT"):
                sys.exit(0)
            finish(request, label)
            continue
        if peer == "slow":
            deadline = time.monotonic() + 2
            while not Path("fast-called").exists() and time.monotonic() < deadline:
                time.sleep(0.005)
            if Path("fast-called").exists():
                time.sleep(0.15)
            else:
                label = "sibling was not dispatched concurrently"
            finish(request, label)
            continue
        if label == "recovery" and os.environ.get("MCP_BATCH_TIMEOUT"):
            assert saw_timeout_cancel
            send({"jsonrpc":"2.0", "id":request["id"], "result":{"content":[{"type":"text", "text":label}]}})
            continue
        pending.append(request)
        if resource_batch:
            finish_resource_batch()
            continue
        if wait_for_nested_cancellation:
            continue
        if len(pending) == 2 and not os.environ.get("MCP_BATCH_HOLD"):
            if os.environ.get("MCP_BATCH_NOISE"):
                print("fixture diagnostic", flush=True)
                send({"jsonrpc": "1.0", "id": pending[0]["id"], "result": {}})
                send({"jsonrpc": "2.0", "id": pending[1]["id"], "error": {"code": -32603}})
            for call in reversed(pending):
                label = call["params"].get("arguments", {}).get("label", call["params"]["name"])
                if label == "slow" and os.environ.get("MCP_BATCH_STAGGER"):
                    time.sleep(0.3)
                if label == "slow" and os.environ.get("MCP_BATCH_TIMEOUT"):
                    timed_out = call["id"]
                    continue
                finish(call, label)
                if os.environ.get("MCP_BATCH_DISCONNECT") == "after-result":
                    sys.exit(0)
    elif method == "resources/read" and resource_batch:
        assert "progressToken" not in request["params"].get("_meta", {})
        resource_reply = {"jsonrpc": "2.0", "id": request["id"], "result": {"contents": [{
            "uri": request["params"]["uri"], "text": "overlapped",
        }]}}
        finish_resource_batch()
    elif method == "resources/list" and resource_batch:
        params = request.get("params", {})
        assert "progressToken" not in params.get("_meta", {})
        second = params.get("cursor") == "second"
        name = "second" if second else "first"
        result = {"resources": [{"uri": f"fixture://{name}", "name": name}]}
        if resource_batch == "pages" and pending and second:
            resource_reply = {"jsonrpc": "2.0", "id": request["id"], "result": result}
            finish_resource_batch()
        else:
            if resource_batch == "pages" and pending:
                result["nextCursor"] = "second"
            send({"jsonrpc": "2.0", "id": request["id"], "result": result})
    elif method == "resources/templates/list" and resource_batch:
        send({"jsonrpc": "2.0", "id": request["id"], "result": {"resourceTemplates": []}})
    elif method == "notifications/cancelled" and wait_for_nested_cancellation:
        calls = {call["params"]["arguments"]["label"]: call for call in pending}
        assert request["params"]["requestId"] == calls["slow"]["id"]
        finish(calls["fast"], "fast survived nested cancellation")
        pending.clear()
    elif method == "notifications/cancelled" and timed_out is not None:
        assert request["params"] == {"requestId": timed_out, "reason": "Request timed out"}
        send({"jsonrpc":"2.0", "id":timed_out, "result":{"content":[{"type":"text", "text":"late reply"}]}})
        timed_out = None
        saw_timeout_cancel = True
    elif method == "ping":
        send({"jsonrpc":"2.0", "id":request["id"], "result":{}})
