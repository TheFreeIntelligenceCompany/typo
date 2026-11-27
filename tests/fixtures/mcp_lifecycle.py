"""MCP stdio peer for connection-lifecycle tests (reconnect, shutdown, discovery).

State lives in the directory named by MCP_STATE so a test can count
handshakes across process restarts:
  inits      - one line per initialize handshake
  shutdown   - written when stdin reaches EOF (graceful shutdown observed)

MCP_EXIT_AFTER=<label>: reply to the tools/call with that label, then exit.
MCP_FAIL_INIT=1: exit during initialize without replying.
"""
import json
import os
from pathlib import Path
import sys

state = Path(os.environ["MCP_STATE"])
state.mkdir(parents=True, exist_ok=True)


def send(message):
    print(json.dumps(dict(jsonrpc="2.0", **message)), flush=True)


def bump(name):
    path = state / name
    path.write_text((path.read_text() if path.exists() else "") + "x\n")


try:
    for line in sys.stdin:
        request = json.loads(line)
        method = request.get("method")
        if method == "initialize":
            bump("inits")
            if os.environ.get("MCP_FAIL_INIT"):
                sys.exit(4)
            send({"id": request["id"], "result": {
                "protocolVersion": "2025-11-25",
                "capabilities": {"tools": {}, "resources": {}},
                "serverInfo": {"name": "lifecycle", "version": "1"}}})
        elif method == "tools/list":
            send({"id": request["id"], "result": {"tools": [{
                "name": "probe", "description": "Lifecycle probe",
                "inputSchema": {"type": "object",
                                "properties": {"label": {"type": "string"}},
                                "required": ["label"]}}]}})
        elif method == "resources/list":
            send({"id": request["id"], "result": {
                "resources": [{"uri": "docs://a", "name": "Doc A"}]}})
        elif method == "resources/templates/list":
            send({"id": request["id"], "result": {"resourceTemplates": []}})
        elif method == "resources/read":
            send({"id": request["id"], "result": {"contents": [{
                "uri": request["params"]["uri"], "text": "doc body"}]}})
        elif method == "tools/call":
            label = request["params"]["arguments"]["label"]
            send({"id": request["id"], "result": {
                "content": [{"type": "text", "text": label}]}})
            if label == os.environ.get("MCP_EXIT_AFTER"):
                sys.exit(3)
        elif method == "ping":
            send({"id": request["id"], "result": {}})
        elif "id" in request:
            send({"id": request["id"], "error": {"code": -32601, "message": "Method not found"}})
finally:
    (state / "shutdown").write_text("eof\n")
