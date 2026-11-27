#!/usr/bin/env python3
"""MCP stdio fixture covering startup, framing, progress, concurrency, crashes and shutdown.

The mode and state directory are supplied through MCP_LIFECYCLE_MODE and
MCP_LIFECYCLE_DIR so each CLI run stays isolated.
"""
import json
import os
from pathlib import Path
import sys
import threading
import time

ROOT = Path(os.environ.get("MCP_LIFECYCLE_DIR", "."))
MODE = os.environ.get("MCP_LIFECYCLE_MODE", "framing")
START_FILE = ROOT / "peer-starts"
EVENTS = ROOT / "peer-events.jsonl"


def record(**event):
    with EVENTS.open("a") as stream:
        stream.write(json.dumps(event, sort_keys=True) + "\n")


with START_FILE.open("a") as stream:
    stream.write(f"{os.getpid()}\n")
STARTS = len(START_FILE.read_text().splitlines())
record(event="start", pid=os.getpid(), starts=STARTS, mode=MODE)
if MODE == "framing":
    print("lifecycle startup warning", file=sys.stderr, flush=True)
if MODE == "auth":
    (ROOT / "auth-seen.json").write_text(json.dumps({
        "token": os.environ.get("MCP_LIFECYCLE_TOKEN"),
        "command": os.environ.get("MCP_LIFECYCLE_COMMAND"),
    }))

lock = threading.Lock()
catalog = "probe" if MODE != "crash-restart" or STARTS == 1 else "revived"
pending = {}


def send(message, *, noisy=False, crlf=False):
    text = json.dumps(message)
    if noisy:
        sys.stdout.write("\nnot-json\n" + text + "\r\n")
    else:
        sys.stdout.write(text + ("\r\n" if crlf else "\n"))
    sys.stdout.flush()


def result(request, value):
    send({"jsonrpc": "2.0", "id": request["id"], "result": value})


def error(request, code, message):
    send({"jsonrpc": "2.0", "id": request["id"], "error": {"code": code, "message": message}})


def tools():
    description = "Restarted catalog probe" if catalog == "revived" else "Lifecycle probe"
    return [{
        "name": catalog,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": {"label": {"type": "string"}, "delay": {"type": "number"}},
        },
    }]


def send_call_result(request, label):
    text = f"ok:{label}" if MODE != "framing" else f"framed:{label}"
    result(request, {"content": [{"type": "text", "text": text}]})


def complete_call(request, label):
    global catalog
    record(event="call", label=label, starts=STARTS)
    if MODE == "crash-restart" and label == "crash" and STARTS == 1:
        (ROOT / "crashed").write_text("1")
        print("lifecycle crash", file=sys.stderr, flush=True)
        os._exit(17)
    if MODE == "progress" and label == "progress":
        token = request["params"].get("_meta", {}).get("progressToken")
        send({"jsonrpc": "2.0", "method": "notifications/progress", "params": {
            "progressToken": "wrong-token", "progress": 9, "message": "ignored"}})
        send({"jsonrpc": "2.0", "method": "notifications/progress", "params": {
            "progressToken": token, "progress": "not-a-number", "message": "invalid"}})
        send({"jsonrpc": "2.0", "method": "notifications/progress", "params": {
            "progressToken": token, "progress": 1, "total": 3, "message": "first"}})
        send({"jsonrpc": "2.0", "method": "notifications/progress", "params": {
            "progressToken": token, "progress": 2, "total": 3, "message": "second"}})
    send_call_result(request, label)


def finish_concurrent():
    for label in ("fast", "slow"):
        request = pending.pop(label, None)
        if request is not None:
            complete_call(request, label)


def handle_call(request):
    label = request.get("params", {}).get("arguments", {}).get("label")
    if MODE == "concurrent" and label in ("slow", "fast"):
        with lock:
            pending[label] = request
            if len(pending) == 2:
                finish_concurrent()
        return
    complete_call(request, label)


for line in sys.stdin:
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    if method is None:
        if "id" in message:
            with (ROOT / "peer-responses.jsonl").open("a") as stream:
                stream.write(json.dumps(message, sort_keys=True) + "\n")
        continue
    if method == "initialize":
        result(message, {
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {"listChanged": True}},
            "serverInfo": {"name": "lifecycle-peer", "version": "1"},
            "instructions": "Lifecycle fixture instructions",
        })
        if MODE == "framing":
            send({"jsonrpc": "2.0", "id": "roots-1", "method": "roots/list"})
            send({"jsonrpc": "2.0", "id": "ping-1", "method": "ping"})
    elif method == "tools/list":
        if MODE == "framing":
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"tools": tools()}},
                 noisy=True, crlf=True)
        else:
            result(message, {"tools": tools()})
    elif method == "tools/call":
        handle_call(message)
    elif method == "ping":
        result(message, {})
    elif method == "roots/list":
        result(message, {"roots": []})
    elif method.startswith("notifications/"):
        record(event="notification", method=method)
    elif "id" in message:
        error(message, -32601, f"unsupported method {method}")

record(event="eof", starts=STARTS)
(ROOT / "peer-closed").write_text("closed")
