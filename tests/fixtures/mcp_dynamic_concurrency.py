"""Stdio peer that replaces a tool while two calls to it are in flight."""

import json
import os
from pathlib import Path
import sys
import threading
import time


scenario = os.environ.get("MCP_DYNAMIC_REFRESH", "immediate")
current = "old"
replacement_listed = threading.Event()
output_lock = threading.Lock()


def send(**message):
    with output_lock:
        print(json.dumps(dict(jsonrpc="2.0", **message)), flush=True)


def send_tools(request_id, name, cursor):
    if name == "new" and scenario == "before-result" and not cursor:
        send(id=request_id, result={"tools": [], "nextCursor": "replacement"})
        return
    if name == "new" and scenario == "after-request":
        deadline = time.monotonic() + 2
        while not Path("provider-requested").exists() and time.monotonic() < deadline:
            time.sleep(0.005)
    send(id=request_id, result={"tools": [{
        "name": name,
        "description": "fixture",
        "inputSchema": {
            "type": "object",
            "properties": {"count": {"type": "number"}},
            "required": ["count"],
        },
    }]})
    if name == "new":
        replacement_listed.set()
        if scenario == "after-request":
            Path("refresh-reply-sent").write_text("refresh completed\n")


def send_removed(request_id):
    if scenario == "before-result":
        if replacement_listed.wait(timeout=2):
            Path("refresh-before-last-result").touch()
            # Let the client process the list before the remaining call settles.
            time.sleep(0.1)
    send(id=request_id, error={"code": -32601, "message": "old tool removed"})


for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    if method == "initialize":
        send(id=request["id"], result={
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {"listChanged": True}},
            "serverInfo": {"name": "test", "version": "1"},
        })
    elif method == "tools/list":
        cursor = request.get("params", {}).get("cursor")
        threading.Thread(target=send_tools, args=(request["id"], current, cursor), daemon=True).start()
    elif method == "tools/call":
        if request["params"]["name"] != current:
            threading.Thread(target=send_removed, args=(request["id"],), daemon=True).start()
            continue
        current = "new"
        send(method="notifications/tools/list_changed", params={})
        send(id=request["id"], result={"content": [{"type": "text", "text": "ok"}]})
